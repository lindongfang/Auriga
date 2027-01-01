// Windows, managed Pi. Run from repository root after building the node.
// node crates/auriga-node/tests/stream-replay.mjs
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import {
  copyFileSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync,
} from 'node:fs';
import { basename, dirname, join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { createPiFixture } from '../../plugins/auriga-plugin-pi/host/fixture.mjs';
import { source, start, subscribed, testRoot } from './node-fixture.mjs';

const marker = 'transient-' + randomUUID();
const final = 'result-' + randomUUID();
const separator = '\u2028\u2029';
const counts = new Map([['short', 24], ['overflow', 160]]);
const size = 64 * 1024;
const chunk = 'X'.repeat(size);
const key = () => ({ idempotency_key: randomUUID() });

function modelResponse(request) {
  const message = request.messages.at(-1);
  if (message.role !== 'user') return;
  const name = Array.isArray(message.content) ? message.content[0].text : message.content;
  if (!counts.has(name) || !request.tools.some(t => t.function.name === 'emit_fixture')) return;
  const call = { index: 0, id: 'call_' + name, type: 'function',
    function: { name: 'emit_fixture', arguments: JSON.stringify({ name, count: counts.get(name) }) } };
  return [
    { choices: [{ index: 0, delta: { role: 'assistant', tool_calls: [call] }, finish_reason: null }] },
    { choices: [{ index: 0, delta: {}, finish_reason: 'tool_calls' }] },
    { choices: [], usage: { prompt_tokens: 23, completion_tokens: 2, total_tokens: 25 } },
  ];
}

function fixtureTool(pi) {
  writeFileSync(join(pi.agent, 'extensions', 'output.ts'), [
    'export default function(pi) {',
    '  pi.registerTool({',
    '    name: "emit_fixture", label: "output", description: "Produce local test output",',
    '    parameters: { type: "object", properties: { name: { type: "string" }, count: { type: "integer" } },',
    '      required: ["name", "count"] },',
    '    async execute(id, { name, count }, signal, update) {',
    '      const text = value => ({ content: [{ type: "text", text: value }], details: {} });',
    '      const chunk = "X".repeat(' + size + ');',
    '      for (let i = 0; i < count; i++) {',
    '        update(text("' + marker + '" + i + "\\u2028\\u2029" + chunk));',
    '      }',
    '      return text("' + final + '" + name + "\\u2028\\u2029" + chunk.repeat(3));',
    '    }',
    '  });',
    '}',
  ].join('\n'));
}

async function expectCaughtUp(node, viewer, cursor) {
  await subscribed(node, viewer, cursor, async ({ read }) => {
    const idle = await read();
    assert.equal(idle.type, 'events');
    assert.equal(idle.history_required, false);
    assert.deepEqual(idle.cursor, cursor);
    assert.deepEqual(idle.events, []);
  });
}

async function run(node, pi) {
  const sender = await node.pair('sender');
  const viewer = await node.pair('viewer', true);
  const api = (path, body) => node.api(path, body, sender.access_token);
  const { workspace_id } = (await api('snapshot')).workspaces[0];
  for (const [name, count] of counts) {
    const { session_id, lease_epoch } = await api('sessions', { workspace_id, driver_id: 'builtin.pi', ...key() });
    const from = (await api('snapshot')).cursor;
    await expectCaughtUp(node, viewer, from);
    const send = { session_id, lease_epoch, text: name, config: { model: pi.model }, ...key() };
    const receipt = await api('turns', send);
    const deadline = Date.now() + 30_000;
    let until;
    while (!until) {
      const snapshot = await api('snapshot');
      const session = snapshot.sessions.find(row => row.session_id === session_id);
      if (session.state === 'completed') until = snapshot.cursor;
      else {
        assert.equal(session.state, 'running');
        assert.ok(Date.now() < deadline, 'Waiting for tool result');
        await sleep(80);
      }
    }
    assert.deepEqual(await api('turns', send), receipt);
    assert.deepEqual((await api('snapshot')).cursor, until);
    assert.ok(until.node_sequence - from.node_sequence >= count, 'Tool updates did not enter the stream');
    const result = final + name + separator + chunk.repeat(3);
    await subscribed(node, viewer, from, async ({ read }) => {
      let cursor = from;
      let chunks = 0;
      let batches = 0;
      let results = 0;
      do {
        const batch = await read();
        assert.equal(batch.type, 'events');
        batches++;
        assert.equal(batch.history_required, name === 'overflow');
        assert.equal(batch.cursor.node_boot_id, from.node_boot_id);
        for (const { data, cursor: next } of batch.events) {
          assert.equal(next.node_boot_id, from.node_boot_id);
          if (name === 'short') assert.equal(next.node_sequence, cursor.node_sequence + 1);
          else assert.ok(next.node_sequence > cursor.node_sequence);
          cursor = next;
          if (data.role !== 'tool' || data.session_id !== session_id) continue;
          if (data.text.startsWith(marker)) {
            assert.ok(data.text === marker + chunks + separator + chunk, 'Corrupt or reordered tool output');
            chunks++;
          } else if (data.text === result) results++;
        }
        if (name === 'short') assert.deepEqual(batch.cursor, cursor);
        cursor = batch.cursor;
      } while (cursor.node_sequence < until.node_sequence);
      assert.deepEqual(cursor, until);
      if (name === 'short') {
        assert.ok(batches > 1);
        assert.equal(chunks, count);
        assert.equal(results, 1);
      }
      console.log('PASS', name, { batches, replayedChunks: chunks, historyRequired: name === 'overflow' });
    });
    const { entries } = await node.api('history?session_id=' + session_id, undefined, viewer.access_token);
    assert.equal(entries.filter(e => e.text === result).length, 1);
    assert.ok(entries.some(e => e.role === 'assistant' && e.text === 'answer' + separator));
    await expectCaughtUp(node, viewer, until);
    console.log('PASS', name, 'exact native result and no duplicates after reconnect');
  }
}

const target = testRoot();
const root = mkdtempSync(join(target, 'auriga-replay-'));
const data = join(root, 'node');
const stops = new Set();
let pi;
try {
  pi = await createPiFixture({ base: root, onRequest: modelResponse });
  pi.env.TEMP = pi.env.TMP = root;
  fixtureTool(pi);
  const binary = join(root, 'auriga-node.exe');
  copyFileSync(source, binary);
  const node = await start({ binary, env: pi.env, workspace: pi.cwd, stops }, data);
  await run(node, pi);
  await node.stop();
  const files = readdirSync(data).filter(file => file.startsWith('node.db'));
  assert.ok(files.includes('node.db'));
  for (const file of files) {
    const bytes = readFileSync(join(data, file));
    assert.ok(!bytes.includes(marker) && !bytes.includes(final));
  }
  console.log('PASS no tool text markers in database or sidecars');
} finally {
  for (const stop of stops) await stop();
  if (pi) {
    assert.equal(realpathSync.native(pi.dir), pi.dir);
    assert.equal(dirname(pi.dir), root);
    assert.match(basename(pi.dir), /^pi-roundtrip-[a-zA-Z0-9]{6}$/);
    pi.close();
  }
  assert.equal(realpathSync.native(root), root);
  assert.equal(dirname(root), target);
  assert.match(basename(root), /^auriga-replay-[a-zA-Z0-9]{6}$/);
  rmSync(root, { recursive: true, maxRetries: 5 });
}
