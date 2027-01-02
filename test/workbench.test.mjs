import assert from 'node:assert/strict';
import { test } from 'node:test';
import { savedNodes, rememberNode, nodeAddress, pairingCode } from '../packages/auriga-ui/dist/features/nodes/address.js';
import { active, commandKey, present, security, snapshot, statuses } from '../packages/auriga-ui/dist/query/direct.js';
import { mergeHistory } from '../packages/auriga-ui/dist/features/sessions/timeline.js';
import { turnFields } from '../packages/auriga-ui/dist/features/sessions/options.js';
import { Commands } from '../packages/auriga-ui/dist/query/commands.js';
import { toolDetails } from '../packages/auriga-ui/dist/features/approvals/tool.js';
import { Workbench } from '../packages/auriga-ui/dist/shell/workbench.js';
import { setImmediate as flush } from 'node:timers/promises';

test('pairing links stay bound to the selected node and never enter the saved address', () => {
  const code = 'A'.repeat(32);
  const url = 'https://Example.org:443/#pair=' + code;
  assert.deepEqual(nodeAddress(url), { origin: 'https://example.org', code });
  assert.equal(pairingCode(url, 'https://example.org'), code.toLowerCase());
  assert.throws(() => pairingCode(url, 'https://example.org:8443'));
  assert.throws(() => pairingCode('abc', 'https://example.org'));
  for (const origin of ['file:///bad', 'https://bad.example@node/', 'https://node/?pair=test',
    'https://node/project', 'http://node:0', 'https://node/#pair=short']) {
    assert.throws(() => nodeAddress(origin));
  }
});

test('pending turns show as active, interrupted turns do not and invalid approval records fail closed', () => {
  const session = {
    session_id: 's', workspace_id: 'w', driver_id: 'plugin.test.driver',
    lease_epoch: 2, state: 'waiting_input', input_tokens: 12, output_tokens: 3,
  };
  const approval = {
    approval_id: 'choice', session_id: 's', lease_epoch: 2, options: ['ok'],
    kind: 'select', title: 'Select', detail_json: '{}', expires_at: 2_000_000_000,
  };
  const result = snapshot({ sessions: [session], approvals: [approval] });
  assert.equal(active(result.sessions[0]), true);
  assert.equal(active(snapshot({ sessions: [{ ...session, state: 'interrupted' }], approvals: [] }).sessions[0]), false);
  for (const invalid of [{ lease_epoch: 'old' }, { options: [{}] }, { kind: 'unknown' }]) {
    assert.throws(() => snapshot({ sessions: [session], approvals: [{ ...approval, ...invalid }] }));
  }
});

const completed = {
  session_id: 's', workspace_id: 'w', driver_id: 'plugin.test.driver',
  lease_epoch: 2, state: 'completed', input_tokens: 12, output_tokens: 3,
};
const activity = { scope: 'tasks', sync: 'current', status: 'running' };

// Hold each HTTP response while unrelated WebSocket changes arrive. Keep the
// production workbench's scheduling and replay logic, without a browser clock.
function delayedWorkbench() {
  const approval = {
    approval_id: 'command', session_id: 's', lease_epoch: 2, options: [],
    kind: 'tool_call', title: 'Review', detail_json: '{}', expires_at: 4_000_000_000,
  };
  const sessions = [completed, { ...completed, session_id: 'other' }];
  /** @type {Array<() => void>} */
  const responses = [];
  const connection = {
    api() {
      const cursor = { node_boot_id: 'boot', node_sequence: responses.length ? 23 : 8 };
      return new Promise(resolve => responses.push(() => resolve({ sessions, approvals: [approval], cursor })));
    },
    /** @param {{node_sequence:number}} cursor */
    async waitForSnapshot(cursor) { return { nodeBootId: 'boot', nodeSequence: cursor.node_sequence }; },
  };
  const view = Object.assign(Object.create(Workbench.prototype), {
    connection, visible: true, selected: 's', firstLoad: false, phase: 'syncing',
    historyVersion: 0, state: { sessions, approvals: [] },
    paint() {}, notice: assert.fail,
  });
  return { view, responses, shown: () => present(view.state, view.phase) };
}

test('an unrelated busy session cannot keep a phone from seeing a pending approval', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  for (const phase of ['current', 'syncing']) {
    const { view, responses, shown } = delayedWorkbench();
    view.phase = phase;
    const reading = view.sync();
    for (let nodeSequence = 9; nodeSequence < 24; nodeSequence++) {
      view.consume({ type: 'changed', session_id: 'other' }, { nodeBootId: 'boot', nodeSequence });
      t.mock.timers.tick(105);
    }
    responses[0]();
    await reading;
    assert.equal(shown().activities.get('s')?.status, 'waiting_approval');
    assert.equal(shown().approvals.length, 1);
    assert.equal(shown().activities.get('other')?.status, null);
    assert.equal(responses.length, 1);
    t.mock.timers.tick(100);
    assert.equal(responses.length, 2);
    responses[1]();
    await flush();
    assert.equal(shown().activities.get('other')?.status, 'idle');
  }
});

test('first-load replay respects a selection made while another session was syncing', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  for (const selected of ['', 'other']) {
    const { view, responses, shown } = delayedWorkbench();
    Object.assign(view, {
      selected: '', firstLoad: true, prompt: { value: '' },
      /** @param {{ session_id: string }} session */
      choose(session) { view.selected = session.session_id; },
    });
    const reading = view.sync();
    view.consume({ type: 'changed', session_id: 's' }, { nodeBootId: 'boot', nodeSequence: 9 });
    responses[0]();
    await reading;
    assert.equal(view.selected, '');
    assert.equal(shown().approvals.length, 0);
    view.selected = selected;
    t.mock.timers.tick(100);
    responses[1]();
    await flush();
    assert.equal(view.selected, selected || 's');
    assert.equal(shown().approvals.length, 1);
  }
});

test('replay hides only rows newer than a snapshot and a reset cancels the entire response', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  for (const nodeSequence of [8, 9]) {
    const { view, responses, shown } = delayedWorkbench();
    const reading = view.sync();
    responses[0]();
    await Promise.resolve();
    view.consume({ type: 'changed', session_id: 's' }, { nodeBootId: 'boot', nodeSequence });
    await reading;
    assert.equal(shown().approvals.length, nodeSequence === 8 ? 1 : 0);
    assert.equal(shown().activities.get('s')?.status, nodeSequence === 8 ? 'waiting_approval' : null);
    const old = view.sync();
    view.consume({ type: 'reset' });
    responses[1]();
    await old;
    assert.equal(shown().approvals.length, 0);
    assert.equal(shown().activities.get('other')?.status, null);
  }
});

test('activity can outlive the main turn without changing command eligibility', () => {
  const state = snapshot({ sessions: [{ ...completed, activity }], approvals: [] });
  assert.equal(active(state.sessions[0]), false);
  assert.deepEqual(present(state, 'current').activities.get('s'), { status: 'running', note: '', result: '主回合已完成' });
  const done = snapshot({ sessions: [{ ...completed, activity: { ...activity, status: 'idle' } }], approvals: [] });
  assert.deepEqual(present(done, 'current').activities.get('s'), { status: 'idle', note: '', result: '主回合已完成' });
  assert.deepEqual(statuses, { idle: '空闲', running: '运行中', waiting_approval: '待审批', waiting_input: '待回复' });
  const legacy = snapshot({ sessions: [completed], approvals: [] });
  assert.deepEqual(present(legacy, 'current').activities.get('s'), { status: 'idle', note: '仅主回合', result: '主回合已完成' });
});

test('only live requests on the current lease require attention, even after a main turn completes', () => {
  const confirm = {
    approval_id: 'dialog', session_id: 's', lease_epoch: 2, options: [],
    kind: 'confirm', title: 'Proceed?', detail_json: '{}', expires_at: 25,
  };
  const tool = { ...confirm, approval_id: 'command', kind: 'tool_call', expires_at: 10 };
  const state = snapshot({
    sessions: [{ ...completed, activity: { ...activity, status: 'waiting_approval' } }],
    approvals: [confirm, tool, { ...tool, session_id: 'other' }, { ...tool, lease_epoch: 1, expires_at: 100 }],
  });
  const start = present(state, 'current', 1_000);
  assert.equal(start.activities.get('s')?.status, 'waiting_approval');
  assert.deepEqual(start.approvals, [confirm, tool]);
  const later = present(state, 'current', 10_000);
  assert.equal(later.activities.get('s')?.status, 'waiting_input');
  assert.deepEqual(later.approvals, [confirm]);
  const expired = present(state, 'current', 25_000);
  assert.deepEqual(expired.approvals, []);
  assert.equal(expired.activities.get('s')?.status, null);
  for (const view of [present(state, 'syncing', 1_000), present(state, 'failed', 1_000)]) {
    assert.equal(view.activities.get('s')?.status, null);
    assert.deepEqual(view.approvals, []);
  }
});

test('replay, loss of tracking and unknown state never infer idle from a completed turn', () => {
  const idle = { ...activity, status: 'idle' };
  const state = snapshot({ sessions: [{ ...completed, activity: idle }], approvals: [] });
  assert.equal(present(state, 'syncing').activities.get('s')?.status, null);
  assert.equal(present(state, 'failed').activities.get('s')?.status, null);
  for (const report of [{ ...idle, sync: 'unknown' }, { ...idle, status: null }]) {
    const lost = snapshot({ sessions: [{ ...completed, activity: report }], approvals: [] });
    assert.deepEqual(present(lost, 'current').activities.get('s'), { status: null, note: '状态未同步', result: '主回合已完成' });
  }
  for (const invalid of [null, { ...activity, status: 'failed' }, { ...activity, sync: 'ok' }, { ...activity, scope: 'other' }]) {
    assert.throws(() => snapshot({ sessions: [{ ...completed, activity: invalid }], approvals: [] }));
  }
});

test('risk warnings use the driver posture, independent of its brand', () => {
  const driver = {
    driver_id: 'plugin.test.driver', name: 'Local Tool', notes: [], actions: [], config_keys: [],
    isolation_level: 'Unisolated', approval_mediation: 'Unsupported',
    core: { interrupt: 'Supported', steer: 'Unsupported' },
    slots: { models: false, skills: false, attachments: false, native_sessions: false },
  };
  assert.match(security(driver), /没有沙箱.*不支持原生工具审批/);
  assert.equal(security({ ...driver, isolation_level: 'OsEnforcedSandbox', approval_mediation: 'NativeCallback' }), '');
});

test('new commands get distinct keys without relying on secure-context randomUUID', () => {
  const key = commandKey();
  assert.match(key, /^[a-f0-9]{32}$/);
  assert.notEqual(key, commandKey());
});

test('uncertain retries reuse the key while an explicit driver failure allows a new attempt', async () => {
  /** @type {unknown[]} */
  const keys = [];
  /** @type {unknown[]} */
  const epochs = [];
  const commands = new Commands({
    async api(_path, body) {
      if (body && 'idempotency_key' in body) keys.push(body.idempotency_key);
      if (body && 'lease_epoch' in body) epochs.push(body.lease_epoch);
      if (keys.length === 1) throw new TypeError('offline');
      if (keys.length === 2) throw Object.assign(new Error('driver failed'), { status: 502 });
      return { outcome: 'accepted' };
    },
  });
  const retry = (epoch = 0) => commands.send('turns', { session_id: 's', lease_epoch: epoch, text: 'retry' });
  await assert.rejects(retry());
  await assert.rejects(retry(1));
  await retry(2);
  assert.deepEqual(epochs, [0, 0, 2]);
  assert.equal(keys.length, 3);
  assert.equal(keys[0], keys[1]);
  assert.notEqual(keys[1], keys[2]);
});

test('approval review exposes the requested command, permission, path and exact diff', () => {
  const diff = '@@ -1 +1 @@\n-old\n+changed\n';
  const changes = [{ path: 'D:\\ws\\tracked.txt', kind: { type: 'update' }, diff }];
  const file = toolDetails({ item: { changes } }).files[0];
  assert.equal(file?.path, 'D:\\ws\\tracked.txt');
  assert.equal(file?.diff, diff);
  assert.equal(file?.action, '修改');
  const permissions = { network: { enabled: true } };
  const command = toolDetails({ item: { command: 'git status' }, additionalPermissions: permissions });
  assert.equal(command.command, 'git status');
  assert.deepEqual(command.permissions, permissions);
});

test('a stale tab reconnecting to an earlier node preserves the other tab’s new pairing', () => {
  /** @type {Record<string, string>} */
  const store = {};
  const storage = {
    /** @param {string} key @param {string} value */
    setItem(key, value) { store[key] = value; },
    /** @param {number} index */
    key(index) { return Object.keys(store)[index] ?? null; },
    get length() { return Object.keys(store).length; },
  };
  rememberNode(storage, 'https://a.test');
  const stale = savedNodes(storage);
  rememberNode(storage, 'https://b.test');
  for (const origin of stale) rememberNode(storage, origin);
  assert.deepEqual(savedNodes(storage).sort(), ['https://a.test', 'https://b.test']);
});

test('reopening a running turn retains earlier history and reconciles overlapping live deltas once', () => {
  const previous = [
    { role: 'user', text: 'older' }, { role: 'assistant', text: 'done' },
    { role: 'user', text: 'work' },
  ];
  const live = [{ role: 'assistant', text: 'live result' }, { role: 'tool', text: 'done' }];
  const expected = [...previous, { role: 'assistant', text: 'Here is live result' }, { role: 'tool', text: 'done' }];
  assert.deepEqual(mergeHistory([...previous, { role: 'assistant', text: 'Here is live' }], live), expected);
  assert.deepEqual(mergeHistory(expected, live), expected);
  assert.deepEqual(mergeHistory(previous, live), [...previous, ...live]);
  const extra = { role: 'extension', text: 'new' };
  assert.deepEqual(mergeHistory(expected, [extra, ...live]), [...expected, extra]);
  const block = 'a'.repeat(500_000);
  const tool = { role: 'tool', text: block + 'b' };
  assert.deepEqual(mergeHistory([tool], [{ role: 'tool', text: block + 'bc' }]), [{ role: 'tool', text: block + 'bc' }]);
});

test('an existing session cannot change creation-only options or clear a fixed field', () => {
  /** @type {import('../packages/auriga-ui/dist/query/direct.js').ConfigField[]} */
  const schema = [
    { key: 'fixed', clearable: false, scope: 'NextTurn' },
    { key: 'level', clearable: true, scope: 'NextTurn' },
    { key: 'start', clearable: false, scope: 'SessionCreate' },
  ];
  const patch = new Map([['fixed', null], ['level', null], ['start', 'manual']]);
  assert.deepEqual(turnFields(schema, patch, true), { start: 'manual', level: null });
  assert.deepEqual(turnFields(schema, patch, false), { level: null });
});
test('desktop retries a failed credential write without replaying a stale binding or deleting its replacement', async () => {
  const { deviceStorage } = await import('../apps/desktop/dist/device-storage.js');
  /** @type {string | null} */
  let stored = 'first';
  let unavailable = true;
  let warnings = 0;
  const storage = await deviceStorage(async () => stored, async value => {
    if (unavailable) throw new Error('not available');
    stored = value;
  }, () => warnings++);
  storage.setItem('device', 'rotated');
  await storage.sync();
  assert.equal(warnings, 1);
  assert.equal(storage.getItem(), 'rotated');
  unavailable = false;
  await storage.sync();
  assert.equal(stored, 'rotated');
  storage.removeItem();
  stored = 'replacement';
  await storage.sync();
  assert.equal(stored, 'replacement');
  assert.equal(storage.getItem(), 'replacement');
});
