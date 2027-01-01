// Windows, from the repository root after cargo build --locked -p auriga-node:
// node crates/auriga-node/tests/phase-one.mjs
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { existsSync, readdirSync, readFileSync, realpathSync, renameSync, utimesSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { checkDirectory, withDrivers } from './driver-fixture.mjs';
import { approvalSeconds, start, subscribed } from './node-fixture.mjs';

const timeout = 30_000;
const unicode = 'one\u2028two\u2029three';
const key = () => ({ idempotency_key: randomUUID() });

async function waitFor(label, read) {
  const deadline = Date.now() + timeout;
  do {
    const value = await read();
    if (value) return value;
    await sleep(90);
  } while (Date.now() < deadline);
  throw new Error('Timed out waiting for ' + label);
}

async function missingWorkspace(fixture) {
  const { temp, piFixture: { dir, cwd, model } } = fixture;
  checkDirectory(dir, temp, /^pi-roundtrip-[a-zA-Z0-9]{6}$/);
  const parent = join(dir, 'app');
  const moved = join(parent, 'away');
  const node = await start({
    ...fixture, workspace: cwd, env: { ...fixture.env, AURIGA_PI_TEST_CWD: cwd },
  }, join(temp, 'offline'));
  const device = await node.pair('offline');
  const api = (path, body, status) => node.api(path, body, device.access_token, status);
  const { workspace_id } = (await api('snapshot')).workspaces[0];
  const { session_id } = await api('sessions', { workspace_id, driver_id: 'builtin.pi', ...key() });
  const state = name => waitFor(name, async () =>
    (await api('snapshot')).sessions.find(s => s.session_id === session_id && s.state === name));
  const turn = (lease_epoch, text, status) =>
    api('turns', { session_id, lease_epoch, text, config: { model }, ...key() }, status);
  const history = () => api('history?session_id=' + session_id);
  const list = 'files?workspace_id=' + workspace_id;
  await turn(0, 'offline-history');
  const first = await state('completed');
  const original = await history();
  assert.ok(original.entries.some(e => e.role === 'user' && e.text.includes('offline-history')));
  await api(list);
  await turn(first.lease_epoch, '/dialog');
  const pending = await waitFor('offline confirmation', async () =>
    (await api('snapshot')).approvals.find(p => p.session_id === session_id && p.kind === 'confirm'));
  checkDirectory(cwd, parent, /^one$/);
  assert.equal(existsSync(moved), false);
  renameSync(cwd, moved);
  try {
    assert.equal(existsSync(cwd), false);
    await api('interrupt', { session_id, lease_epoch: pending.lease_epoch, ...key() });
    assert.deepEqual(await history(), original);
    await api(list, undefined, 403);
    await turn(pending.lease_epoch, 'must not run', 403);
    assert.equal(existsSync(cwd), false);
  } finally {
    checkDirectory(moved, parent, /^away$/);
    assert.equal(existsSync(cwd), false);
    renameSync(moved, cwd);
  }
  const cancelled = await state('cancelled');
  assert.equal(cancelled.lease_epoch, pending.lease_epoch);
  await api(list);
  await turn(cancelled.lease_epoch, 'back online');
  await state('completed');
  await node.stop();
  console.log('PASS Pi history and interrupt with missing workspace, file and turn denial, restoration');
}

async function run(fixture) {
  const { workspace, temp, piFixture } = fixture;
  const aDir = join(temp, 'a');
  let a = await start(fixture, aDir);
  const desktop = await a.pair('desktop');
  const phone = await a.pair('phone', true);
  const b = await start(fixture, join(temp, 'b'));
  const other = await b.pair('other');
  assert.notEqual(desktop.node_id, other.node_id);

  const api = (path, body, status) => a.api(path, body, desktop.access_token, status);
  const mobile = (path, body, status) => a.api(path, body, phone.access_token, status);
  const snap = () => mobile('snapshot');
  const status = (id, state) => waitFor(state + ' session ' + id, async () =>
    (await snap()).sessions.find(s => s.session_id === id && s.state === state));
  const pending = id => waitFor('approval for ' + id, async () =>
    (await snap()).approvals.find(q => q.session_id === id));
  async function send(session_id, text, config = {}) {
    const { lease_epoch } = (await snap()).sessions.find(s => s.session_id === session_id);
    return api('turns', { session_id, lease_epoch, text, config, ...key() });
  }
  const history = async id => (await mobile('history?session_id=' + id)).entries;
  const decision = ({ approval_id, lease_epoch }, decision, value) => ({
    approval_id, lease_epoch, decision, value, ...key(),
  });

  const { workspace_id } = (await snap()).workspaces[0];
  await b.api('snapshot', undefined, desktop.access_token, 401);
  await b.api('drivers?workspace_id=' + workspace_id, undefined, other.access_token, 403);
  const { drivers } = await api('drivers?workspace_id=' + workspace_id);
  assert.equal(drivers.length, 2);
  const sessions = new Map();
  for (const { driver_id } of drivers) {
    const list = await api('catalog?workspace_id=' + workspace_id + '&driver_id=' + driver_id);
    assert.ok(list.models.length);
    assert.ok(list.skills.length);
    const create = { workspace_id, driver_id, ...key() };
    const { session_id } = await api('sessions', create);
    assert.equal((await api('sessions', create)).session_id, session_id);
    sessions.set(driver_id, session_id);
    console.log('PASS', driver_id, list.models.length, 'models,', list.skills.length, 'skills, idempotent creation');
  }
  const codex = sessions.get('builtin.codex');
  const pi = sessions.get('builtin.pi');
  assert.ok(pi && codex);
  await api('turns', { session_id: codex, text: 'missing epoch', ...key() }, 422);
  const badTurn = { session_id: codex, lease_epoch: 0, text: 'invalid compact', config: { action: 'thread/compact/start' }, ...key() };
  await api('turns', badTurn, 502);
  await api('turns', badTurn, 502);
  assert.equal((await status(codex, 'failed')).lease_epoch, 1);
  console.log('PASS same-key failure replays HTTP 502 without another lease');

  const from = (await snap()).cursor;
  await send(codex, 'unicode');
  const first = await status(codex, 'completed');
  const through = (await snap()).cursor;
  await subscribed(a, phone, from, async ({ read }) => {
    const frames = [];
    do {
      const batch = await read();
      assert.equal(batch.type, 'events');
      assert.equal(batch.history_required, false);
      frames.push(...batch.events);
    } while (!frames.length || frames.at(-1).cursor.node_sequence < through.node_sequence);
    assert.ok(frames.some(e => e.data.text?.includes(unicode)));
    frames.forEach(({ cursor }, i) => {
      assert.equal(cursor.node_boot_id, from.node_boot_id);
      assert.equal(cursor.node_sequence, from.node_sequence + i + 1);
    });
  });
  const entries = await history(codex);
  assert.ok(entries.some(e => e.role === 'user' && e.text.includes('unicode')));
  assert.ok(entries.some(e => e.text.includes(unicode)));
  await api('turns', { session_id: codex, lease_epoch: 1, text: 'delayed turn', ...key() }, 409);
  assert.equal((await status(codex, 'completed')).lease_epoch, first.lease_epoch);
  await send(codex, 'second');
  const second = await status(codex, 'completed');
  for (const session of [first, second]) assert.deepEqual([session.input_tokens, session.output_tokens], [23, 9]);
  console.log('PASS Codex short reconnect, ordered Unicode frames, native history and per-turn usage');

  await send(pi, 'pi-body-marker', { model: piFixture.model });
  await status(pi, 'completed');
  const piHistory = await history(pi);
  assert.ok(piHistory.some(e => e.role === 'user' && e.text.includes('pi-body-marker')));
  assert.ok(piHistory.some(e => e.text.includes('answer')));
  await subscribed(a, phone, (await snap()).cursor, async ({ read, send }) => {
    assert.equal((await read()).type, 'events');
    send({ type: 'events.view', session_id: pi });
    const logs = readdirSync(piFixture.agent, { recursive: true }).filter(name => name.endsWith('.jsonl'));
    assert.equal(logs.length, 1);
    const file = join(piFixture.agent, logs[0]);
    assert.equal(realpathSync.native(file), file);
    // Advance only this fixture's mtime until the asynchronous watcher has attached.
    const touching = setInterval(() => utimesSync(file, new Date(), new Date()), 300);
    try {
      for (;;) {
        const batch = await read();
        assert.equal(batch.type, 'events');
        if (batch.events.some(({ data }) => data.type === 'external' && data.session_id === pi)) break;
      }
    } finally {
      clearInterval(touching);
    }
    send({ type: 'events.view', session_id: null });
    send({ type: 'auth.renew', access_token: phone.access_token });
    let reply;
    do {
      reply = await read();
    } while (reply.type === 'events');
    assert.equal(reply.type, 'auth.renewed');

    // Allow the view change to drain, then advance mtime across two 500 ms poll intervals.
    await sleep(700);
    const detached = (await snap()).cursor;
    utimesSync(file, new Date(), new Date());
    await sleep(1200);
    assert.deepEqual((await snap()).cursor, detached, 'idle Pi session still emits updates');
  });
  console.log('PASS Pi native history, events.view external update and clear');

  await send(pi, '/dialog');
  const confirm = await pending(pi);
  assert.equal(confirm.kind, 'confirm');
  await mobile('approvals', decision(confirm, 'approve'));
  const editor = await pending(pi);
  assert.equal(editor.kind, 'editor');
  const beforeInput = (await snap()).cursor;
  await mobile('approvals', decision(editor, 'input', 'fixture editor text'));
  await status(pi, 'completed');
  const afterInput = (await snap()).cursor;
  await subscribed(a, phone, beforeInput, async ({ read }) => {
    const notices = [];
    let batch;
    do {
      batch = await read();
      assert.equal(batch.type, 'events');
      for (const { data } of batch.events) {
        if (data.session_id === pi && data.type === 'extension' && data.event_type === 'notify') {
          notices.push(JSON.parse(data.payload_json)[0]);
        }
      }
    } while (batch.cursor.node_sequence < afterInput.node_sequence);
    assert.deepEqual(notices, ['fixture editor text']);
  });
  console.log('PASS mobile Pi confirmation and editor input');

  await send(codex, 'decline');
  const refusal = await pending(codex);
  const deny = decision(refusal, 'deny');
  const rejected = await mobile('approvals', deny);
  assert.deepEqual(await mobile('approvals', deny), rejected);
  await api('approvals', decision(refusal, 'approve'), 409);
  const denied = await status(codex, 'completed');
  assert.deepEqual([denied.input_tokens, denied.output_tokens], [46, 18]);
  assert.ok(!existsSync(join(workspace, 'decline.txt')));
  console.log('PASS denied command, retry, conflicting decision and two model calls in one turn');

  await send(codex, 'edit');
  const edit = await pending(codex);
  await mobile('approvals', decision(edit, 'approve'));
  const approved = await status(codex, 'completed');
  assert.deepEqual([approved.input_tokens, approved.output_tokens], [46, 18]);
  assert.equal(readFileSync(join(workspace, 'tracked.txt'), 'utf8').trim(), 'changed');
  assert.match((await mobile('diff?workspace_id=' + workspace_id)).diff, /\+changed/);
  console.log('PASS mobile file approval and Git diff');

  await send(codex, 'decline');
  const unattended = await pending(codex);
  assert.equal(unattended.kind, 'tool_call');
  await status(codex, 'completed');
  assert.ok(Math.floor(Date.now() / 1000) >= unattended.expires_at);
  await mobile('approvals', decision(unattended, 'approve'), 409);
  assert.ok(!existsSync(join(workspace, 'decline.txt')));
  console.log('PASS unanswered Codex command denied without writing a file');

  await send(codex, 'decline');
  const race = await pending(codex);
  const results = await Promise.all([
    api('approvals', decision(race, 'deny'), null),
    mobile('approvals', decision(race, 'approve'), null),
  ]);
  assert.deepEqual(results.sort(), [200, 409]);
  await status(codex, 'completed');
  console.log('PASS exactly one concurrent decision wins');

  await send(pi, '/dialog');
  const expiring = await pending(pi);
  assert.ok(expiring.expires_at <= Math.floor(Date.now() / 1000) + approvalSeconds);
  await status(pi, 'completed');
  await mobile('approvals', decision(expiring, 'approve'), 409);
  console.log('PASS approval timeout and stale decision rejection');

  await send(pi, '/dialog');
  const old = await pending(pi);
  const isolated = await b.api('snapshot', undefined, other.access_token);
  assert.equal(isolated.sessions.length, 0);
  assert.equal(isolated.approvals.length, 0);
  console.log('PASS node isolation for access, workspaces, sessions and pending approvals');

  await send(codex, 'parallel');
  await status(codex, 'running');
  const oldCursor = (await snap()).cursor;
  await a.stop();
  a = await start(fixture, aDir);
  await status(pi, 'interrupted');
  await status(codex, 'interrupted');
  await mobile('approvals', decision(old, 'approve'), 409);
  await subscribed(a, phone, oldCursor, async ({ read }) => {
    const reset = await read();
    assert.equal(reset.type, 'RESET_REQUIRED');
    assert.notEqual(reset.cursor.node_boot_id, oldCursor.node_boot_id);
  });
  await send(pi, 'post-recovery', { model: piFixture.model });
  await status(pi, 'completed');
  // The shared daemon can finish the old turn after the node has died.
  await waitFor('native Codex completion after restart', async () => {
    const entries = await history(codex);
    const index = entries.findLastIndex(e => e.role === 'user' && e.text.includes('parallel'));
    return index >= 0 && entries.slice(index + 1).some(e => e.text.includes('auriga-live'));
  });
  await send(codex, 'post-recovery');
  await status(codex, 'completed');
  for (const session of [pi, codex]) {
    assert.ok((await history(session)).some(e => e.role === 'user' && e.text.includes('post-recovery')));
  }
  console.log('PASS crash, interrupted states, stale lease, cursor reset and native resume');

  await a.stop();
  const files = readdirSync(aDir).filter(name => name.startsWith('node.db'));
  assert.ok(files.includes('node.db'));
  for (const name of files) {
    const data = readFileSync(join(aDir, name));
    for (const marker of ['pi-body-marker', unicode, 'fixture editor text', 'post-recovery']) {
      assert.ok(!data.includes(marker), 'Conversation marker found in ' + name);
    }
  }
  console.log('PASS conversation markers absent from node.db and sidecars');
  await missingWorkspace(fixture);
}

await withDrivers(run);
if (!process.exitCode) console.log('PASS phase one and fixture cleanup');
