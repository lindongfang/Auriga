// Compare two unmodified auriga-node binaries, with the same installed extension and loopback model.
import assert from 'node:assert/strict';
import { createHash, randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { basename, join, relative, resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { start, subscribed, testRoot } from '../../../crates/auriga-node/tests/node-fixture.mjs';
import { createPiFixture } from '../../../crates/plugins/auriga-plugin-pi/host/fixture.mjs';
import { configure, discovery, environment, readJson } from './pi-profile.mjs';

assert.ok(!discovery, 'Both binaries need the same explicit SDK path');
const target = testRoot();
const before = resolve(process.argv[2] ?? join(target, 'cache-baseline', 'auriga-node.exe'));
const after = resolve(process.argv[3] ?? join(target, 'debug', 'auriga-node.exe'));
const hash = data => createHash('sha256').update(data).digest('hex');
const versions = [before, after].map(file => hash(readFileSync(file)));
assert.notEqual(versions[0], versions[1]);
console.log(JSON.stringify({ versions }));

async function until(label, check) {
  const deadline = Date.now() + 20000;
  do {
    const result = await check();
    if (result) return result;
    await delay(80);
  } while (Date.now() < deadline);
  throw Error('Timeout: ' + label);
}

// Compare slices only when the serializer reproduces the exact wire request.
function digest(bytes, request) {
  const { messages, tools, ...other } = request;
  assert.ok(bytes.equals(Buffer.from(JSON.stringify(request))), 'noncanonical wire encoding');
  const history = JSON.stringify(messages);
  const end = messages.findIndex(m => m.role === 'tool');
  const prefix = end < 0 ? history : JSON.stringify(messages.slice(0, end)).slice(0, -1);
  assert.ok(history.startsWith(prefix));
  return {
    fields: { system: hash(JSON.stringify(messages[0])), tools: hash(JSON.stringify(tools)),
      other: hash(JSON.stringify(other)), prefix: hash(prefix), history: hash(history), body: hash(bytes) },
    messages: messages.map(m => [m.role, hash(JSON.stringify(m))]),
  };
}

async function respond(trial, req, res) {
  const chunks = [];
  for await (const chunk of req) chunks.push(chunk);
  const bytes = Buffer.concat(chunks);
  const request = JSON.parse(bytes.toString('utf8'));
  const { messages, tools } = request;
  const last = messages.at(-1);
  const phase = trial.seed ? 'resume' : !tools.some(t => t.function.name === 'subagent') ? 'child'
    : !trial.requests.size ? 'plain' : last.role === 'tool' ? 'return' :
      JSON.stringify(last).includes('child-done') ? 'wake' : 'launch';
  assert.ok(!trial.requests.has(phase), 'duplicate request ' + phase);
  if (phase === 'launch' || phase === 'resume') {
    assert.ok(messages.some(m => m.role === 'assistant' && JSON.stringify(m).includes('plain-done')));
    if (phase === 'resume') {
      assert.ok(messages.some(m => m.role === 'tool'));
      assert.ok(messages.some(m => m.role === 'assistant' && JSON.stringify(m).includes('wake-done')));
    }
  }
  trial.requests.set(phase, digest(bytes, request));
  res.writeHead(200, { 'Content-Type': 'text/event-stream' });
  if (phase === 'child') await trial.release.promise;
  const args = { agent: 'scout', task: 'Return probe-only', async: true, output: false,
    model: 'loopback/fixture', timeoutMs: 25000 };
  const tool = { index: 0, id: 'fixture-call', type: 'function', function: { name: 'subagent', arguments: JSON.stringify(args) } };
  const launch = phase === 'launch';
  const payload = launch ? { tool_calls: [tool] } : { content: phase + '-done' };
  for (const [i, delta] of [{ role: 'assistant', ...payload }, {}].entries()) {
    const choices = [{ index: 0, delta, finish_reason: i === 0 ? null : launch ? 'tool_calls' : 'stop' }];
    res.write('data: ' + JSON.stringify({ id: 'cache-' + phase, object: 'chat.completion.chunk', model: 'fixture',
      created: 1, choices }) + '\n\n');
  }
  res.end('data: [DONE]\n\n');
}

const fixture = await createPiFixture({ base: join(target, 'tmp') });
const { dir, agent, cwd } = fixture;
let active;
const server = createServer((req, res) => respond(active, req, res).catch(e => {
  active.error = e;
  res.destroy();
}));
const meter = join(dir, 'meter.log');
const records = () => existsSync(meter) ? readFileSync(meter, 'utf8').trimEnd().split('\n').map(s => JSON.parse(s)) : [];

function ledger(log, path, previous = 0) {
  const writes = log.filter(([, event,, name]) => event === 'write' && name === relative(dir, path));
  const bytes = writes.reduce((sum, record) => sum + record[4], 0);
  assert.ok(bytes > 0);
  assert.equal(bytes, statSync(path).size - previous, 'session writes do not cover file growth');
  const entries = readFileSync(path, 'utf8').trimEnd().split('\n').map(s => JSON.parse(s));
  return { writes: writes.length, entries: entries.map(r => r.message?.role ?? r.type) };
}

async function run(label, binary, tracking, seed) {
  const trial = active = { label, requests: new Map(), seed, release: Promise.withResolvers() };
  const stops = new Set();
  const line = records().length;
  const sessions = join(dir, label);
  mkdirSync(sessions);
  if (seed) copyFileSync(seed.path, join(sessions, basename(seed.path)));
  const env = { ...environment(fixture), PI_CODING_AGENT_SESSION_DIR: sessions,
    AURIGA_PI_PROBE: dir, NODE_OPTIONS: '--import=' + new URL('./pi-cache-meter.mjs', import.meta.url).href };
  try {
    const node = await start({ binary, env, workspace: cwd, stops }, join(dir, 'db-' + label));
    const paired = await node.pair('cache');
    const api = (path, body) => node.api(path, body, paired.access_token);
    const { workspace_id } = (await api('snapshot')).workspaces[0];
    const { session_id } = await api('sessions', { workspace_id, driver_id: 'builtin.pi',
      native_ref: seed?.id, idempotency_key: randomUUID() });
    async function current() {
      if (trial.error) throw trial.error;
      const s = (await api('snapshot')).sessions.find(s => s.session_id === session_id);
      assert.ok(!['failed', 'interrupted', 'cancelled'].includes(s.state), 'turn ended: ' + s.state);
      return s;
    }
    async function turn(text) {
      const { lease_epoch } = await current();
      await api('turns', { text, session_id, lease_epoch, idempotency_key: randomUUID() });
      return until(text, async () => {
        const s = await current();
        return s.state === 'completed' && s.lease_epoch > lease_epoch && s;
      });
    }
    async function history() {
      return (await api('history?session_id=' + encodeURIComponent(session_id))).entries;
    }
    const { cursor } = await api('snapshot');
    await subscribed(node, paired, cursor, async ({ read, send }) => {
      assert.equal((await read()).type, 'events');
      send({ type: 'events.view', session_id });
      const first = await turn(seed ? 'continue from recorded history' : 'first exchange');
      assert.equal(!!first.activity, tracking);
      if (seed) {
        assert.equal(first.native_ref, seed.id);
        assert.ok((await history()).some(e => e.text === 'resume-done'));
      } else {
        const held = await turn('use the background tool');
        await until('child', () => trial.requests.has('child'));
        if (tracking) assert.equal(held.activity.status, 'running');
        trial.release.resolve();
        await until('wake', () => trial.requests.has('wake'));
        await until('persisted wake', async () => (await history()).some(e => e.text === 'wake-done'));
        if (tracking) await until('idle', async () => (await current()).activity.status === 'idle');
      }
      await delay(600);
      const baseline = records().length;
      const count = trial.requests.size;
      for (let i = 0; i < 3; i++) {
        await current();
        await history();
        await delay(400);
      }
      assert.equal(records().length, baseline, 'new process or session write while reading');
      assert.equal(trial.requests.size, count, 'extra model call while reading');
    });
    const s = await current();
    const files = readdirSync(sessions).filter(f => f.endsWith('.jsonl'));
    assert.equal(files.length, 1);
    const path = join(sessions, files[0]);
    const log = records().slice(line);
    const children = readdirSync(sessions, { recursive: true }).filter(p => basename(p) === 'session.jsonl');
    assert.equal(children.length, seed ? 0 : 1);
    const measures = {
      requests: [...trial.requests.keys()].sort(),
      launches: log.filter(r => r[1] === 'launch').length,
      main: ledger(log, path, seed ? statSync(seed.path).size : 0),
      child: children.map(name => ledger(log, join(sessions, name))),
    };
    console.log(JSON.stringify({ label, ...measures }));
    assert.equal(measures.launches, seed ? 1 : 2);
    assert.deepEqual(measures.requests, seed ? ['resume'] : ['child', 'launch', 'plain', 'return', 'wake']);
    return { measures, requests: trial.requests, path, id: s.native_ref };
  } finally {
    trial.release.resolve();
    for (const stop of stops) await stop();
  }
}

function compare(a, b, pair) {
  assert.deepEqual(a.measures, b.measures);
  for (const [phase, request] of a.requests) {
    const other = b.requests.get(phase);
    const diff = Object.keys(request.fields).filter(field => request.fields[field] !== other.fields[field]);
    assert.equal(other.messages.length, request.messages.length);
    const changed = [];
    request.messages.forEach(([role, content], i) => {
      assert.equal(other.messages[i][0], role);
      if (content !== other.messages[i][1]) changed.push(i === request.messages.length - 1 ? 'last-' + role : role);
    });
    console.log(JSON.stringify({ pair, phase, diff, changed }));
    if (['return', 'wake'].includes(phase)) {
      assert.ok(diff.every(k => k === 'history' || k === 'body'));
      const dynamic = phase === 'return' ? ['last-tool'] : ['tool', 'last-user'];
      assert.ok(changed.every(name => dynamic.includes(name)), 'changed message outside the tool result or wake');
      assert.equal(diff.includes('body'), changed.length > 0);
    } else assert.deepEqual(diff, []);
  }
}

try {
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  configure(agent, true);
  const file = join(agent, 'models.json');
  const models = readJson(file);
  models.providers.loopback.baseUrl = 'http://127.0.0.1:' + server.address().port + '/v1';
  writeFileSync(file, JSON.stringify(models));
  const a = await run('baseline', before, false);
  const b = await run('tracked', after, true);
  const control = await run('control', before, false);
  const repeat = await run('repeat', after, true);
  compare(a, control, 'old-old');
  compare(a, b, 'old-new');
  compare(control, repeat, 'old-new-repeat');
  compare(b, repeat, 'new-new');
  const x = await run('resume-old', before, false, a);
  const y = await run('resume-new', after, true, a);
  compare(x, y, 'same-native-history');
} finally {
  server.closeAllConnections();
  server.close();
  await delay(550);
  fixture.close();
}
