// node docs/verification/probes/codex-cache.mjs after building both nodes.
// off = 5c8ef73 executable, on = current executable. Neither build exposes a tracking switch.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { setTimeout as sleep } from 'node:timers/promises';
import { withDrivers } from '../../../crates/auriga-node/tests/driver-fixture.mjs';
import { start, subscribed, testRoot } from '../../../crates/auriga-node/tests/node-fixture.mjs';

const baseline = join(testRoot(), 'cache-baseline', 'auriga-node.exe');
assert.ok(existsSync(baseline), 'Build the pre-activity node (5c8ef73) first');
const hash = value => createHash('sha256').update(JSON.stringify(value)).digest('hex');

async function wait(label, ready) {
  const until = Date.now() + 18000;
  while (Date.now() < until) {
    if (await ready()) return;
    await sleep(90);
  }
  throw Error('Timeout waiting for ' + label);
}

// Compare wire bytes only when re-encoding the parsed JSON exactly reproduces every received byte.
function capture(raw, trial) {
  const body = JSON.parse(raw.toString());
  assert.ok(raw.equals(Buffer.from(JSON.stringify(body))), 'Non-identical JSON roundtrip, cannot certify bytes');
  const { model, instructions, tools, input, prompt_cache_key: key } = body;
  assert.equal(model, 'gpt-5.4');
  const last = input.at(-1);
  const phase = last.type === 'function_call_output' ? 'parent' : last.content[0].text;
  assert.ok(['first', 'second', 'spawn', 'child', 'parent'].includes(phase));
  assert.ok(!trial.requests[phase], 'Extra model request');
  const messages = input.filter(x => x.type === 'message');
  const system = messages.filter(x => ['system', 'developer'].includes(x.role));
  assert.ok((instructions || system.length) && messages.length && tools.length && key);
  if (phase === 'first' || phase === 'spawn') trial.prefix = { input, key };
  if (phase === 'second' || phase === 'parent') {
    const { input: previous, key: priorKey } = trial.prefix;
    assert.equal(key, priorKey, 'Prompt cache key changed within the parent thread');
    assert.equal(hash(input.slice(0, previous.length)), hash(previous), 'Prior wire input changed in the same thread');
    if (phase === 'second') assert.equal(input.at(-2).content[0].text, 'answer-first');
  }
  if (phase === 'parent') {
    trial.spawn = JSON.parse(last.output);
    assert.deepEqual(Object.keys(trial.spawn).sort(), ['agent_id', 'nickname']);
    assert.equal(JSON.stringify(trial.spawn), last.output);
  }
  trial.inputs.set(phase, input);
  trial.requests[phase] = {
    model, tools: hash(tools), instructions: hash(instructions ?? null),
    system: hash(system.map(x => x.content)), messages: hash(messages.map(x => [x.role, x.content])),
    rawInput: hash(input), rawSystem: hash(system),
  };
  return phase;
}

async function respond(req, res, trial) {
  if (!req.url.endsWith('/responses')) return res.writeHead(404).end();
  const chunks = [];
  for await (const chunk of req) chunks.push(chunk);
  const phase = capture(Buffer.concat(chunks), trial);
  const id = 'resp_' + phase;
  res.writeHead(200, { 'content-type': 'text/event-stream' });
  const send = data => res.write('data: ' + JSON.stringify(data) + '\n\n');
  send({ type: 'response.created', response: { id, status: 'in_progress' } });
  if (phase === 'child') {
    await trial.release.promise;
    assert.ok(!res.destroyed, 'Child disconnected early');
  }
  const item = phase === 'spawn'
    ? { type: 'function_call', id: 'fc_spawn', call_id: 'call_spawn', name: 'spawn_agent',
      namespace: 'multi_agent_v1', arguments: JSON.stringify({ message: 'child' }) }
    : { type: 'message', role: 'assistant', id: 'msg_' + id, content: [] };
  send({ type: 'response.output_item.added', item, output_index: 0 });
  if (item.type === 'message') {
    const text = 'answer-' + phase;
    send({ type: 'response.output_text.delta', delta: text, output_index: 0, content_index: 0, item_id: item.id });
    item.content.push({ type: 'output_text', text, annotations: [] });
  }
  send({ type: 'response.output_item.done', item, output_index: 0 });
  send({ type: 'response.completed', response: {
    id, status: 'completed', output: [item], usage: { input_tokens: 12, output_tokens: 5, total_tokens: 17 },
  } });
  res.end();
}

function sessions(dir) {
  return new Map((existsSync(dir) ? readdirSync(dir, { recursive: true }) : [])
    .filter(p => p.endsWith('.jsonl')).map(p => [p, readFileSync(join(dir, p))]));
}

// Durable JSONL deltas after each test. A batch may contain several entries per OS write.
function recordsAdded(dir, before, spawned) {
  const files = sessions(dir);
  for (const [file, original] of before) {
    assert.ok(files.get(file)?.equals(original), 'Earlier session was rewritten');
    files.delete(file);
  }
  return [...files.values()].map(raw => {
    const entries = raw.toString().trimEnd().split('\n').map(JSON.parse);
    const types = entries.map(row => row.type + '/' + (row.payload.type ?? ''));
    const answers = entries.filter(x => x.payload.type === 'task_complete').map(x => x.payload.last_agent_message);
    if (answers[0] === 'answer-child') {
      const meta = entries.find(row => row.type === 'session_meta').payload;
      assert.equal(spawned.agent_id, meta.id);
      assert.equal(spawned.nickname, meta.agent_nickname);
    }
    return { entries: types.length, bytes: raw.length, types: hash(types), answers };
  }).sort((a, b) => a.answers[0].localeCompare(b.answers[0]));
}

async function measure(fixture, host, rpc, trial, variant, mode) {
  const tracking = variant === 'on';
  const background = mode === 'background';
  const binary = tracking ? fixture.binary : baseline;
  const node = await start({ ...fixture, binary }, join(fixture.temp, variant + '-' + mode));
  const folder = join(fixture.env.CODEX_HOME, 'sessions');
  const before = sessions(folder);
  const from = rpc.size;
  let methods, revisit;
  try {
    const device = await node.pair('cache-check');
    const api = (path, body) => node.api(path, body, device.access_token);
    const { workspace_id } = (await api('snapshot')).workspaces[0];
    const { session_id } = await api('sessions', { workspace_id, driver_id: 'builtin.codex', idempotency_key: randomUUID() });
    const session = async () => (await api('snapshot')).sessions.find(s => s.session_id === session_id);
    const { cursor } = await api('snapshot');
    await subscribed(node, device, cursor, async ({ read, send }) => {
      assert.equal((await read()).type, 'events');
      send({ type: 'events.view', session_id });
      for (const text of background ? ['spawn'] : ['first', 'second']) {
        const { lease_epoch } = await session();
        await api('turns', { session_id, lease_epoch, text, idempotency_key: randomUUID() });
        await wait(text, async () => {
          if (trial.error) throw trial.error;
          return (await session()).state === 'completed' && (!background || trial.requests.child);
        });
        const { activity } = await session();
        if (tracking) assert.equal(activity.status, background ? 'running' : 'idle');
        else assert.equal(activity, undefined);
      }
      trial.release.resolve();
      await wait('native task_complete', async () => {
        if (trial.error) throw trial.error;
        if (tracking && (await session()).activity.status !== 'idle') return false;
        const files = sessions(folder);
        const end = background ? 'answer-child' : 'answer-second';
        return [...files].some(([path, raw]) => !before.has(path) && raw.includes('"last_agent_message":"' + end + '"'));
      });
    });
    // The only viewer disconnected. Wait for the async detach, then view the bound,
    // idle parent over a fresh WebSocket without issuing any turn or history command.
    await sleep(450);
    const bound = await session();
    assert.ok(bound.native_ref && bound.state === 'completed');
    const files = sessions(folder);
    const calls = Object.keys(trial.requests).length;
    const offset = rpc.size;
    methods = [...rpc.values()].slice(from, offset);
    const newMethods = () => [...rpc.values()].slice(offset);
    const next = await api('snapshot');
    await subscribed(node, device, next.cursor, async ({ read, send }) => {
      assert.equal((await read()).type, 'events');
      send({ type: 'events.view', session_id });
      await wait('idle reattach', () => newMethods().includes('thread/resume'));
      await sleep(500);
      const current = await session();
      assert.equal(current.native_ref, bound.native_ref);
      assert.equal(current.state, 'completed');
      if (tracking) assert.equal(current.activity.status, 'idle');
    });
    await sleep(350);
    const latest = sessions(folder);
    const unchanged = latest.size === files.size && [...files].every(([path, data]) => latest.get(path)?.equals(data));
    revisit = { methods: newMethods(), calls: Object.keys(trial.requests).length - calls, unchanged };
    assert.deepEqual(revisit, { methods: ['initialize', 'thread/read', 'thread/resume'], calls: 0, unchanged: true });
  } finally {
    trial.release.resolve();
    await node.stop();
  }
  await sleep(500);
  if (trial.error) throw trial.error;
  assert.equal(host.exitCode, null);
  assert.equal(host.signalCode, null);
  const records = recordsAdded(folder, before, trial.spawn);
  assert.equal(rpc.size, from + methods.length + revisit.methods.length, 'late RPC after unobserve');
  const phases = Object.keys(trial.requests).sort();
  console.log(JSON.stringify({ variant, mode, pid: host.pid, phases, methods, records, revisit }));
  assert.deepEqual(phases, background ? ['child', 'parent', 'spawn'] : ['first', 'second']);
  assert.deepEqual(records.map(r => r.answers), background
    ? [['answer-child'], ['answer-parent']] : [['answer-first', 'answer-second']]);
  assert.equal(methods.filter(m => m === 'thread/start').length, 1);
  assert.equal(methods.filter(m => m === 'thread/resume').length, background ? 0 : 1);
  assert.equal(methods.filter(m => m === 'turn/start').length, background ? 1 : 2);
  return { requests: trial.requests, inputs: trial.inputs, methods, records: records.map(r => r.types), revisit };
}

function changedFields(previous, current) {
  assert.equal(current.length, previous.length);
  const fields = new Set();
  for (const [i, left] of previous.entries()) {
    const right = current[i];
    for (const key of Object.keys({ ...left, ...right })) {
      if (JSON.stringify(left[key]) === JSON.stringify(right[key])) continue;
      if (left.type === 'function_call_output' && key === 'output') {
        const a = JSON.parse(left.output), b = JSON.parse(right.output);
        for (const field of Object.keys(a)) {
          if (a[field] !== b[field]) fields.add('function_call_output.output.' + field);
        }
      } else fields.add(left.type + '.' + key);
    }
  }
  return [...fields].sort();
}

await withDrivers(async fixture => {
  let trial;
  const server = createServer((req, res) => {
    const current = trial;
    respond(req, res, current).catch(err => { current.error = err; res.destroy(); });
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  fixture.stops.add(() => { server.closeAllConnections(); server.close(); });
  const file = join(fixture.env.CODEX_HOME, 'config.toml');
  const config = readFileSync(file, 'utf8');
  const local = /^base_url = "http:\/\/127\.0\.0\.1:\d+\/v1"$/m;
  assert.match(config, local);
  writeFileSync(file, config.replace(local, 'base_url = "http://127.0.0.1:' + server.address().port + '/v1"'));

  // Pre-start one official foreground app-server shared by all six trials. This measures
  // real AF_UNIX requests on that host, not daemon-manager launches or all OS processes.
  const host = spawn('codex.exe', ['app-server', '--listen', 'unix://'], {
    env: { ...fixture.env, RUST_LOG: 'codex_app_server=trace' }, cwd: fixture.workspace,
    windowsHide: true, stdio: ['ignore', 'ignore', 'pipe'],
  });
  const exited = once(host, 'exit');
  fixture.stops.add(async () => { host.kill(); await exited; });
  const rpc = new Map();
  let ready = false;
  createInterface({ input: host.stderr }).on('line', line => {
    if (line.includes('app-server control socket listening')) ready = true;
    const match = /rpc.method="([^"]+)" .*rpc.request_id=(\d+) app_server.connection_id=(\d+)/.exec(line);
    if (match) rpc.set(match[3] + '/' + match[2], match[1]);
  });
  await wait('AF_UNIX', () => ready);
  for (const mode of ['two-turn', 'background']) {
    let control;
    for (const variant of ['off', 'repeat-off', 'on']) {
      trial = { requests: {}, inputs: new Map(), release: Promise.withResolvers() };
      const sample = await measure(fixture, host, rpc, trial, variant, mode);
      if (!control) {
        control = sample;
        continue;
      }
      assert.deepEqual(sample.methods, control.methods);
      assert.deepEqual(sample.records, control.records);
      assert.deepEqual(sample.revisit, control.revisit);
      for (const [phase, row] of Object.entries(control.requests)) {
        const same = Object.fromEntries(Object.keys(row).map(k => [k, row[k] === sample.requests[phase][k]]));
        const changes = changedFields(control.inputs.get(phase), sample.inputs.get(phase));
        console.log(JSON.stringify({ mode, variant, phase, same, changes }));
        assert.ok(same.model && same.tools && same.instructions && same.system && same.messages);
        // Surface all raw differences. New differences beyond generated IDs and the
        // spawn result (which carries a fresh agent ID) require fresh inspection.
        assert.ok(changes.every(key => key === 'message.id' || (phase === 'parent' &&
          ['function_call_output.id', 'function_call_output.output.agent_id', 'function_call_output.output.nickname'].includes(key))));
      }
    }
  }
});
