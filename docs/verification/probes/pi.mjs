import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { subscribe } from 'node:diagnostics_channel';
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createHost, defaultDirectory, loadSdk } from '../../../crates/plugins/auriga-plugin-pi/host/auriga-pi-host.mjs';
import { createPiFixture } from '../../../crates/plugins/auriga-plugin-pi/host/fixture.mjs';

const base = fileURLToPath(new URL('../../../target/tmp/', import.meta.url));
const fixture = await createPiFixture({ base, onRequest });
const { agent, cwd, dir, root } = fixture;
const workspace = { cwd, trusted: true };
const sessions = defaultDirectory(agent, cwd);
const digest = value => createHash('sha256').update(JSON.stringify(value)).digest('hex');
let observation;

subscribe('http.server.request.start', ({ request }) => {
  const { bodies } = observation;
  const hash = createHash('sha256');
  request.on('data', chunk => hash.update(chunk));
  request.on('end', () => bodies.push(hash.digest('hex')));
});

function onRequest({ messages, tools }) {
  const sample = observation;
  sample.requests.push({
    system: digest(messages[0]), tools: digest(tools), history: digest(messages.slice(1)),
  });
  if (messages.at(-1).role === 'tool' && JSON.stringify(messages.at(-1)).includes('local read test')) {
    sample.readReturned = true;
  }
  if (sample.requests.length !== 1) return;
  sample.tools = tools.map(tool => tool.function.name);
  const call = { index: 0, id: 'read_fixture', type: 'function',
    function: { name: 'read', arguments: JSON.stringify({ path: 'sample.txt' }) } };
  return [
    { choices: [{ index: 0, delta: { role: 'assistant', tool_calls: [call] }, finish_reason: null }] },
    { choices: [{ index: 0, delta: {}, finish_reason: 'tool_calls' }] },
    { choices: [], usage: { prompt_tokens: 23, completion_tokens: 2, total_tokens: 25 } },
  ];
}

async function trial(sdk, track) {
  const sample = { creates: 0, opens: 0, bodies: [], requests: [], wire: [], readReturned: false };
  observation = sample;
  const session = track ? 'watch' : 'baseline';
  const raw = [];
  const keys = {};
  let expiryId, native, done;
  const dispatch = await createHost({
    ...sdk,
    SessionManager: class extends sdk.SessionManager {
      static create(...args) { sample.creates++; return sdk.SessionManager.create(...args); }
      static open(...args) { sample.opens++; return sdk.SessionManager.open(...args); }
    },
    async createAgentSessionFromServices(options) {
      const result = await sdk.createAgentSessionFromServices(options);
      if (track) result.session.subscribe(event => {
        if (event.type === 'agent_settled' || event.type === 'tool_execution_end') keys[event.type] = Object.keys(event);
        if (event.type !== 'message_update') raw.push([event.type, event.toolName].filter(Boolean).join('/'));
      });
      return result;
    },
  }, ({ event, turn }) => {
    const label = event.kind ?? event.name ?? event.timed_out;
    sample.wire.push([turn, event.type, label].filter(v => v !== undefined).join('/'));
    if (event.type === 'bound') native = event.native;
    if (event.type === 'interaction') {
      keys.interaction = Object.keys(event);
      if (turn === 'timeout') expiryId = event.request_id;
    }
    if (event.type === 'dismiss') sample.dismissed = !!expiryId && event.request_id === expiryId;
    if (event.type === 'interaction' && turn === 'dialog') {
      void dispatch({ session, command: 'respond', interaction: event.request_id, reply: false }).catch(done.reject);
    }
    if (event.type === 'finished') done.resolve(event);
  });
  try {
    for (const [turn, text] of [['tool', 'inspect'], ['dialog', '/dialog'], ['timeout', '/expire'], ['next', 'continue']]) {
      done = Promise.withResolvers();
      await dispatch({ session, turn, command: 'start', workspace, native, text, attachments: [], config: {} });
      const timer = setTimeout(() => done.reject(new Error('Pi turn timed out: ' + turn)), 30000);
      const result = await done.promise.finally(() => clearTimeout(timer));
      assert.ok(!result.error && !result.cancelled, 'Pi turn failed: ' + turn);
    }
    assert.ok(native);
    const path = sdk.SessionManager.findById(cwd, native, sessions);
    sample.entries = readFileSync(path, 'utf8').trim().split('\n').map(line => JSON.parse(line).type);
    console.log(JSON.stringify({ session, ...sample, raw, keys }));
    assert.equal(sample.requests.length, 3);
    assert.equal(sample.bodies.length, sample.requests.length);
    assert.ok(sample.readReturned && sample.wire.includes('tool/tool'));
    assert.equal(sample.creates, 1);
    assert.equal(sample.opens, 0);
    assert.ok(sample.dismissed);
    assert.deepEqual(sample.wire.filter(e => /\/(interaction|dismiss)\//.test(e)), [
      'dialog/interaction/confirm', 'timeout/interaction/confirm', 'timeout/dismiss/true',
    ]);
    if (track) assert.ok(raw.includes('tool_execution_start/read') && raw.includes('tool_execution_end/read'));
    return sample;
  } finally {
    await dispatch({ session, command: 'close' });
  }
}

try {
  for (const key of Object.keys(process.env)) {
    if (!/^(systemroot|comspec|windir|path|pathext)$/i.test(key)) delete process.env[key];
  }
  Object.assign(process.env, {
    PI_MANAGED_INSTALL_ROOT: root, PI_CODING_AGENT_DIR: agent, PI_OFFLINE: '1',
    HOME: dir, USERPROFILE: dir, TMP: dir, TEMP: dir, APPDATA: dir, LOCALAPPDATA: dir,
  });
  writeFileSync(join(cwd, 'sample.txt'), 'local read test');
  const sdk = await loadSdk();
  console.log('Pi', sdk.VERSION);
  const baseline = await trial(sdk, false);
  const observed = await trial(sdk, true);
  assert.deepEqual(observed, baseline);
  assert.equal(readdirSync(sessions).filter(file => file.endsWith('.jsonl')).length, 2);
  console.log('PASS Pi passive SDK subscription, matching request hashes, host event labels, session calls and entry types');
} finally {
  fixture.close();
}
