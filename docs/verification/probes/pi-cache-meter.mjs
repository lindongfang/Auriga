// Loaded only by the isolated probe and the Node children it launches.
import assert from 'node:assert/strict';
import { subscribe } from 'node:diagnostics_channel';
import fs from 'node:fs';
import { syncBuiltinESMExports } from 'node:module';
import { basename, join, relative, resolve, sep } from 'node:path';

const root = process.env.AURIGA_PI_PROBE;
assert.ok(root && root === process.env.USERPROFILE && /^pi-roundtrip-[\da-z]{6}$/i.test(basename(root)));
const file = join(root, 'meter.log');
const append = fs.appendFileSync;
const emit = fields => append(file, JSON.stringify([process.pid, ...fields]) + '\n');
emit(['launch', process.ppid]);

subscribe('child_process', ({ process: child }) => {
  child.once('spawn', () => emit(['spawn', child.pid, basename(child.spawnfile).toLowerCase()]));
});

// The SDK writes the first batch to an exclusive descriptor and appends later
// entries by name. Track the descriptor until close so reuse can't leak across trials.
const tracked = new Map();
let inside = false;
const target = path => typeof path === 'string' && path.endsWith('.jsonl') && resolve(path).startsWith(root + sep);
const { openSync, closeSync } = fs;
fs.openSync = function(path, flags, ...args) {
  const fd = openSync.call(this, path, flags, ...args);
  if (target(path)) {
    tracked.set(fd, path);
    if (!inside && flags !== 'r') emit(['open', flags, relative(root, path)]);
  }
  return fd;
};
fs.closeSync = function(fd) {
  tracked.delete(fd);
  return closeSync.call(this, fd);
};

// Count successful calls at the public fs boundary. appendFileSync can delegate
// to writeFileSync, so don't charge for both layers of the same operation.
for (const name of ['appendFileSync', 'writeFileSync']) {
  const write = fs[name];
  fs[name] = function(path, ...args) {
    const dest = tracked.get(path) ?? path;
    if (inside || !target(dest)) {
      return write.call(this, path, ...args);
    }
    inside = true;
    try {
      const result = write.call(this, path, ...args);
      emit(['write', name, relative(root, dest), Buffer.byteLength(args[0])]);
      return result;
    } finally {
      inside = false;
    }
  };
}
syncBuiltinESMExports();

export function samples() {
  return fs.readFileSync(file, 'utf8').trimEnd().split('\n').map(line => JSON.parse(line));
}

// Compare native sessions, not plugin transcripts or progress events. Validate
// the write meter independently against the entire on-disk contents.
export function measure(events, main) {
  const children = events.filter(([, event]) => event === 'launch');
  const spawns = events.filter(([, event, , executable]) => event === 'spawn' && /^node(\.exe)?$/.test(executable));
  assert.deepEqual(children.map(([pid]) => pid).sort(), spawns.map(([, , pid]) => pid).sort());
  const files = new Map();
  for (const [pid, event, op, path, bytes] of events) {
    if (!['open', 'write'].includes(event) || !path.startsWith(join('agent', 'sessions') + sep) ||
        path.includes(sep + 'subagent-artifacts' + sep)) continue;
    if (!files.has(path)) files.set(path, { pid, opens: [], writes: [], bytes: 0 });
    const file = files.get(path);
    assert.equal(file.pid, pid);
    if (event === 'open') file.opens.push(op);
    else {
      file.writes.push(op);
      file.bytes += bytes;
    }
  }
  const sessions = {};
  for (const [path, file] of files) {
    const role = resolve(root, path) === main ? 'main' : 'child';
    assert.ok(!sessions[role]);
    const content = fs.readFileSync(join(root, path));
    assert.equal(file.bytes, content.length, 'incomplete write coverage for ' + role);
    assert.deepEqual(file.opens, ['wx']);
    const entries = content.toString().trimEnd().split('\n').map(line => JSON.parse(line).type);
    assert.equal(entries[0], 'session');
    assert.equal(file.writes.length, entries.length);
    const writer = role === 'main' || !children.length ? process.pid : children[0][0];
    assert.equal(file.pid, writer);
    sessions[role] = { entries, writes: file.writes };
  }
  return { runners: children.length, sessions };
}
