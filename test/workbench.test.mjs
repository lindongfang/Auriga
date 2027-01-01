import assert from 'node:assert/strict';
import { test } from 'node:test';
import { savedNodes, rememberNode, nodeAddress, pairingCode } from '../packages/auriga-ui/dist/features/nodes/address.js';
import { active, commandKey, security, snapshot } from '../packages/auriga-ui/dist/query/direct.js';
import { mergeHistory } from '../packages/auriga-ui/dist/features/sessions/timeline.js';
import { turnFields } from '../packages/auriga-ui/dist/features/sessions/options.js';
import { Commands } from '../packages/auriga-ui/dist/query/commands.js';
import { toolDetails } from '../packages/auriga-ui/dist/features/approvals/tool.js';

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
