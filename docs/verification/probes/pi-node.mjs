import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { copyFileSync, existsSync, readdirSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { basename, dirname, join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { start, subscribed, testRoot } from '../../../crates/auriga-node/tests/node-fixture.mjs';
import { createPiFixture } from '../../../crates/plugins/auriga-plugin-pi/host/fixture.mjs';
import { configure, environment, readJson } from './pi-profile.mjs';

const release = Promise.withResolvers();
const releaseWake = Promise.withResolvers();
const calls = [];
const retry = process.argv.includes('--retry');
const toolResults = [];
if (retry) assert.ok(!process.argv.some(flag => ['--ui', '--wake-tree', '--wake-input'].includes(flag)),
  'The foreground retry probe runs separately from background wake checks');
let child, wake, parent, missingEntry;

async function respond(req, res) {
  let body = '';
  req.setEncoding('utf8');
  for await (const chunk of req) body += chunk;
  const { tools, messages } = JSON.parse(body);
  const main = tools.some(t => t.function.name === 'subagent');
  const role = messages.at(-1).role;
  let phase = !main ? 'child' : !calls.length ? 'launch' : role === 'tool' ? 'return' : 'wake';
  if (retry) {
    if (phase === 'child' && calls.length === 1) {
      calls.push('fail');
      res.writeHead(400, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ error: { type: 'invalid_request_error', message: 'fixture-child-error' } }));
      return;
    }
    if (phase === 'return') {
      toolResults.push(messages.at(-1));
      phase = toolResults.length === 1 ? 'retry' : 'success';
    }
  }
  calls.push(phase);
  if (phase === 'return') {
    const result = JSON.stringify(messages.at(-1).content);
    missingEntry = result.match(/Background children require the host npm package .*?, but (\d+), which Pi started from/)?.[1];
  }
  if (phase === 'wake') {
    const last = messages.at(-1);
    wake = { role: last.role, hasChildResult: JSON.stringify(last.content).includes('child-done') };
  }
  const id = 'fixture-' + calls.length;
  res.writeHead(200, { 'Content-Type': 'text/event-stream' });
  if (phase === 'child') {
    child = res;
    await release.promise;
  } else if (phase === 'wake' || phase === 'retry') {
    parent = res;
    await releaseWake.promise;
  }
  const launch = phase === 'launch' || phase === 'retry';
  const args = {
    agent: 'scout', task: 'report fixture', async: !retry, output: false, model: 'loopback/fixture', timeoutMs: 18000,
  };
  const toolId = phase === 'retry' ? 'fixture-retry' : 'fixture-call';
  const tool = { index: 0, id: toolId, type: 'function', function: { name: 'subagent', arguments: JSON.stringify(args) } };
  const payload = launch ? { tool_calls: [tool] } : { content: phase + '-done' };
  const chunks = [{ role: 'assistant', ...payload }, {}];
  for (const [i, delta] of chunks.entries()) {
    const choices = [{ index: 0, delta, finish_reason: i === 0 ? null : launch ? 'tool_calls' : 'stop' }];
    res.write('data: ' + JSON.stringify({ id, object: 'chat.completion.chunk', model: 'fixture', created: 1, choices }) + '\n\n');
  }
  res.end('data: [DONE]\n\n');
}

async function wait(label, check) {
  const deadline = Date.now() + 18000;
  while (Date.now() < deadline) {
    if (await check()) return;
    await sleep(80);
  }
  throw Error('Timeout: ' + label + ' (' + calls.join(',') + ')');
}

const stops = new Set();
const server = createServer((req, res) => respond(req, res).catch(() => res.destroy()));
const { root, dir, agent, cwd, close } = await createPiFixture({ base: join(testRoot(), 'tmp') });
try {
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const env = environment({ root, dir, agent });
  configure(agent, true);
  const models = readJson(join(agent, 'models.json'));
  models.providers.loopback.baseUrl = 'http://127.0.0.1:' + server.address().port + '/v1';
  writeFileSync(join(agent, 'models.json'), JSON.stringify(models));
  const binary = join(dir, 'auriga-node.exe');
  copyFileSync(join(testRoot(), 'debug', 'auriga-node.exe'), binary);
  const ui = process.argv.includes('--ui') ? await import('./activity-ui.mjs') : undefined;
  const node = await start({ binary, env, workspace: cwd, stops, web: ui?.web }, join(dir, 'data'));
  const device = await node.pair('pi-observer');
  const api = (path, body) => node.api(path, body, device.access_token);
  const { workspace_id } = (await api('snapshot')).workspaces[0];
  const { session_id, lease_epoch } = await api('sessions', {
    workspace_id, driver_id: 'builtin.pi', idempotency_key: randomUUID(),
  });
  const { cursor } = await api('snapshot');
  const run = check => subscribed(node, device, cursor, async ({ read, send }) => {
    assert.equal((await read()).type, 'events');
    send({ type: 'events.view', session_id });
    let through = cursor.node_sequence;
    async function sample(phase, run, status) {
      const snap = await api('snapshot');
      const events = [];
      while (through < snap.cursor.node_sequence) {
        const batch = await read();
        assert.equal(batch.type, 'events');
        assert.equal(batch.history_required, false);
        events.push(...batch.events.map(e => e.data));
        through = batch.events.at(-1)?.cursor.node_sequence ?? through;
      }
      const widgets = [];
      for (const e of events) {
        if (!run || e.type !== 'extension' || e.event_type !== 'setWidget') continue;
        const [key, lines] = JSON.parse(e.payload_json);
        if (key !== 'subagent-async' || !lines?.[0]?.startsWith('PI_SUBAGENT_ASYNC_JSON:')) continue;
        const { runs } = JSON.parse(lines[0].slice('PI_SUBAGENT_ASYNC_JSON:'.length));
        widgets.push(...runs.filter(r => r.id === run.runId).map(r => r.state));
      }
      const session = snap.sessions.find(s => s.session_id === session_id);
      console.log(JSON.stringify({ phase, native: run?.state, node: session.state, activity: session.activity, widgets, calls,
        events: events.map(e => e.event_type ?? e.type), approvals: snap.approvals.length }));
      assert.equal(session.state, retry && status === 'running' ? 'running' : 'completed');
      assert.deepEqual(session.activity, { status, scope: 'tasks', sync: 'current' });
      assert.equal(snap.approvals.length, 0);
      if (check) await check(phase, status);
      return events;
    }
    await api('turns', { session_id, lease_epoch, text: 'Start fixture', idempotency_key: randomUUID() });
    if (retry) {
      await wait('failure result', () => parent);
      const [first] = toolResults;
      assert.equal(first.tool_call_id, 'fixture-call');
      assert.ok(first.content.includes('fixture-child-error') && first.content.includes('(failed)'));
      await sample('main deciding retry after HTTP 400', undefined, 'running');
      assert.ok(!parent.destroyed && !parent.writableEnded);
      releaseWake.resolve();
      await wait('second child request', () => child);
      await sample('retry child held', undefined, 'running');
      assert.ok(!child.destroyed && !child.writableEnded);
      release.resolve();
      await wait('second child result', () => toolResults.length === 2);
      const second = toolResults[1];
      assert.equal(second.tool_call_id, 'fixture-retry');
      assert.ok(second.content.includes('child-done') && second.content.includes('(completed)'));
      await wait('main completed', async () =>
        (await api('snapshot')).sessions.some(s => s.session_id === session_id && s.state === 'completed'));
      const settled = await sample('retry succeeded', undefined, 'idle');
      const live = settled.filter(e => e.type === 'stream' && e.role === 'assistant').map(e => e.text).join('');
      assert.ok(live.includes('success-done'));
      assert.deepEqual(calls, ['launch', 'fail', 'retry', 'child', 'success']);
      return;
    }
    await wait('child request', () => missingEntry || (child && calls.includes('return')));
    await sleep(350);
    assert.ok(!missingEntry, 'plugin mistook the embedded host length for the SDK path');
    const paths = readdirSync(dir, { recursive: true }).filter(p => basename(p) === 'status.json');
    assert.equal(paths.length, 1);
    const file = join(dir, paths[0]);
    const held = readJson(file);
    assert.ok(held.runId);
    assert.equal(held.state, 'running');
    await sample('held', held, 'running');
    assert.ok(!child.destroyed && !child.writableEnded);
    release.resolve();
    const proof = join(dirname(file), 'process-terminal.json');
    await wait('runner exit', () => existsSync(proof) && readJson(proof).state === 'observed');
    const terminal = readJson(proof);
    const runner = terminal.instances.find(i => i.kind === 'runner');
    assert.equal(terminal.runId, held.runId);
    assert.equal(runner.processInstanceId, terminal.runnerProcessInstanceId);
    assert.equal(runner.exitCode, 0);
    await wait('wake request', () => parent);
    const done = readJson(file);
    assert.equal(done.runId, held.runId);
    assert.equal(done.state, 'complete');
    assert.ok(wake.hasChildResult);
    await sample('parent wake held', done, 'running');
    if (process.argv.includes('--wake-tree')) {
      const prior = (await api('snapshot')).sessions.find(s => s.session_id === session_id);
      await api('turns', { session_id, lease_epoch: prior.lease_epoch, text: '',
        config: { action: 'get_tree' }, idempotency_key: randomUUID() });
      await sleep(350);
      const events = await sample('tree while waking', done, 'running');
      assert.ok(events.some(e => e.event_type === 'session_tree'));
    }
    if (process.argv.includes('--wake-input')) {
      const prior = (await api('snapshot')).sessions.find(s => s.session_id === session_id);
      await node.api('turns', { session_id, lease_epoch: prior.lease_epoch, text: 'second writer',
        idempotency_key: randomUUID() }, device.access_token, 409);
      const after = (await api('snapshot')).sessions.find(s => s.session_id === session_id);
      assert.equal(after.lease_epoch, prior.lease_epoch);
      await sample('write during wake', done, 'running');
      assert.equal(calls.length, 4);
    }
    assert.ok(!parent.destroyed && !parent.writableEnded);
    releaseWake.resolve();
    await sleep(2000);
    const answer = await sample('after parent wake', readJson(file), 'idle');
    const live = answer.filter(e => e.type === 'stream' && e.role === 'assistant').map(e => e.text).join('');
    assert.ok(live.includes('wake-done'), 'the live client did not receive the parent continuation');
    const { entries } = await api('history?session_id=' + encodeURIComponent(session_id));
    const historyHasParentAnswer = entries.some(e => e.role === 'assistant' && e.text.includes('return-done'));
    const historyHasWakeAnswer = entries.some(e => e.role === 'assistant' && e.text.includes('wake-done'));
    console.log(JSON.stringify({ runnerExit: runner.exitCode, wake, historyHasParentAnswer, historyHasWakeAnswer }));
    assert.ok(historyHasParentAnswer && historyHasWakeAnswer);
    assert.equal(calls.length, 4);
  });
  if (ui) await ui.clients(node, dir, run);
  else await run();
} finally {
  release.resolve();
  releaseWake.resolve();
  for (const stop of stops) await stop();
  server.closeAllConnections();
  server.close();
  close();
}
