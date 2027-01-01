import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { spawn } from 'node:child_process';
import { Duplex } from 'node:stream';
import WebSocket from 'ws';
import { once, on } from 'node:events';
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { withDrivers } from '../../../crates/auriga-node/tests/driver-fixture.mjs';
import { start, subscribed } from '../../../crates/auriga-node/tests/node-fixture.mjs';

const approval = process.argv.includes('--approval');
const release = Promise.withResolvers();
let childResponse, childId;
const calls = [];

async function respond(req, res) {
  if (!req.url.endsWith('/responses')) return res.writeHead(404).end();
  req.setEncoding('utf8');
  let body = '';
  for await (const chunk of req) body += chunk;
  const last = JSON.parse(body).input.at(-1);
  const first = calls.length === 0;
  const child = last?.role === 'user' && last.content[0].text === 'child-probe';
  const phase = first ? 'spawn' : child ? 'child' : 'parent';
  calls.push(phase);
  const afterSpawn = last?.type === 'function_call_output' && last.call_id === 'call_1';
  if (afterSpawn) childId = JSON.parse(last.output).agent_id;
  const id = 'resp_' + calls.length;
  const send = data => res.write('data: ' + JSON.stringify(data) + '\n\n');
  res.writeHead(200, { 'Content-Type': 'text/event-stream' });
  send({ type: 'response.created', response: { id, status: 'in_progress' } });
  if (child) {
    childResponse = res;
    if (!approval) await release.promise;
  }
  const tool = (name, args) => ({
    type: 'function_call', id: 'fc_' + calls.length, call_id: 'call_' + calls.length, name,
    ...(name === 'exec_command' ? {} : { namespace: 'multi_agent_v1' }),
    arguments: JSON.stringify(args),
  });
  let item = { type: 'message', role: 'assistant', id: 'msg_' + id, content: [] };
  if (first) item = tool('spawn_agent', { message: 'child-probe' });
  if (approval && child) item = tool('exec_command', { cmd: 'Get-Location', login: false });
  if (approval && afterSpawn) item = tool('wait_agent', { targets: [childId], timeout_ms: 30000 });
  send({ type: 'response.output_item.added', item, output_index: 0 });
  if (item.type === 'message') {
    const text = phase + '-answer';
    send({ type: 'response.output_text.delta', delta: text, output_index: 0, content_index: 0, item_id: item.id });
    item.content.push({ type: 'output_text', text, annotations: [] });
  }
  send({ type: 'response.output_item.done', item, output_index: 0 });
  send({ type: 'response.completed', response: {
    id, status: 'completed', output: [item], usage: { input_tokens: 12, output_tokens: 5, total_tokens: 17 },
  } });
  res.end();
}

async function waitFor(label, ready) {
  const deadline = Date.now() + 15_000;
  while (Date.now() < deadline) {
    if (await ready()) return;
    await sleep(60);
  }
  throw new Error('Timeout waiting for ' + label + ' after ' + calls.join(','));
}

async function inspectPending(env, parentId, sample) {
  const sock = join(env.CODEX_HOME, 'app-server-control', 'app-server-control.sock');
  const proxy = spawn('codex.exe', ['app-server', 'proxy', '--sock', sock], { env, windowsHide: true });
  const ws = new WebSocket('ws://localhost/', {
    createConnection: () => Duplex.from({ readable: proxy.stdout, writable: proxy.stdin }),
    handshakeTimeout: 5000,
  });
  const messages = on(ws, 'message', { close: ['close'], signal: AbortSignal.timeout(8000) });
  async function rpc(id, method, params) {
    ws.send(JSON.stringify({ id, method, params }));
    for (;;) {
      const msg = await messages.next();
      assert.ok(!msg.done, 'Fixture daemon closed');
      const reply = JSON.parse(msg.value[0]);
      if (reply.id !== id || reply.method) continue;
      assert.ok(!reply.error, method + ' failed');
      return reply.result;
    }
  }
  try {
    await once(ws, 'open');
    await rpc(1, 'initialize', { clientInfo: { name: 'auriga_probe', title: 'Probe', version: '1' } });
    ws.send(JSON.stringify({ method: 'initialized' }));
    async function childStatus(id) {
      const { thread } = await rpc(id, 'thread/read', { threadId: childId, includeTurns: false });
      assert.equal(thread.id, childId);
      assert.equal(thread.parentThreadId, parentId);
      assert.equal(thread.turns.length, 0);
      return thread.status;
    }
    const before = await childStatus(2);
    try {
      await sample('between-native-reads');
      const after = await childStatus(3);
      console.log(JSON.stringify({ before, after }));
      assert.ok([before, after].every(status => status.activeFlags?.includes('waitingOnApproval')),
        'Native approval not reproduced');
    } finally {
      if (before.type === 'active') {
        await rpc(4, 'turn/interrupt', { threadId: childId, turnId: started(env.CODEX_HOME, childId) });
      }
      await rpc(5, 'turn/interrupt', { threadId: parentId, turnId: started(env.CODEX_HOME, parentId) });
    }
  } finally {
    ws.terminate();
    await messages.return();
    proxy.stdin.end();
  }
}

function started(home, id) {
  const record = records(home, id).find(line => line.payload?.type === 'task_started');
  assert.ok(record?.payload.turn_id, 'Missing fixture turn');
  return record.payload.turn_id;
}

function records(home, id) {
  const sessions = join(home, 'sessions');
  const log = readdirSync(sessions, { recursive: true }).find(x => x.endsWith(id + '.jsonl'));
  if (!log) return [];
  const lines = readFileSync(join(sessions, log), 'utf8').split('\n').slice(0, -1);
  return lines.map(line => JSON.parse(line));
}

function nativeComplete(home, id, expected) {
  return records(home, id).some(({ type, payload }) => {
    return type === 'event_msg' && payload?.type === 'task_complete' && payload.last_agent_message === expected;
  });
}

await withDrivers(async fixture => {
  const server = createServer((req, res) => respond(req, res).catch(() => res.destroy()));
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  try {
    const home = fixture.env.CODEX_HOME;
    const path = join(home, 'config.toml');
    const local = /^base_url = "http:\/\/127\.0\.0\.1:\d+\/v1"$/m;
    const config = readFileSync(path, 'utf8');
    assert.match(config, local);
    writeFileSync(path, config.replace(local, 'base_url = "http://127.0.0.1:' + server.address().port + '/v1"'));
    const node = await start(fixture, join(fixture.temp, 'probe'));
    const device = await node.pair('observer');
    const api = (path, body) => node.api(path, body, device.access_token);
    const { workspace_id } = (await api('snapshot')).workspaces[0];
    const { session_id } = await api('sessions', {
      workspace_id, driver_id: 'builtin.codex', idempotency_key: randomUUID(),
    });
    const session = snap => snap.sessions.find(s => s.session_id === session_id);
    const { cursor } = await api('snapshot');
    await subscribed(node, device, cursor, async ({ read, send }) => {
      assert.equal((await read()).type, 'events');
      send({ type: 'events.view', session_id });
      let through = cursor.node_sequence;
      async function sample(phase) {
        const snap = await api('snapshot');
        const events = [];
        while (through < snap.cursor.node_sequence) {
          const batch = await read();
          assert.equal(batch.type, 'events');
          assert.equal(batch.history_required, false);
          events.push(...batch.events.map(e => e.data));
          through = batch.events.at(-1)?.cursor.node_sequence ?? through;
        }
        const stream = events.filter(e => e.type === 'stream').map(e => e.text).join('');
        const tools = events.filter(e => e.type === 'extension').map(e => {
          const { item } = JSON.parse(e.payload_json);
          return [e.event_type, item?.tool, item?.status, item?.agentsStates?.[childId]?.status];
        });
        console.log(JSON.stringify({ phase, state: session(snap).state, approvals: snap.approvals.length,
          eventTypes: events.map(e => e.type),
          tools, parentText: stream.includes('parent-answer'), childText: stream.includes('child-answer') }));
      }
      await api('turns', { session_id, lease_epoch: 0, text: 'parent-probe', idempotency_key: randomUUID() });
      const { native_ref } = session(await api('snapshot'));
      assert.ok(native_ref);
      if (approval) {
        try {
          await waitFor('child command', () => childResponse && childId);
          let approvals = 0;
          for (let i = 0; i < 30; i++) {
            await sleep(250);
            if ((await api('snapshot')).approvals.length) approvals++;
            if (i === 2 || i === 29) await sample('waiting-' + (i + 1));
          }
          console.log('samples with approvals', approvals, 'of 30');
        } finally {
          if (childId) await inspectPending(fixture.env, native_ref, sample);
        }
        return;
      }
      await waitFor('parent native task_complete', () =>
        childResponse && nativeComplete(home, native_ref, 'parent-answer'));
      await sleep(250);
      assert.ok(childId && !childResponse.destroyed && !childResponse.writableEnded);
      await sample('child-response-held');
      assert.ok(!childResponse.destroyed);
      release.resolve();
      await waitFor('child native task_complete', () => nativeComplete(home, childId, 'child-answer'));
      await sleep(250);
      await sample('child-native-complete');
      assert.deepEqual([...calls].sort(), ['child', 'parent', 'spawn']);
      console.log('provider', calls.join(','));
    });
  } finally {
    release.resolve();
    server.closeAllConnections();
    server.close();
  }
});
