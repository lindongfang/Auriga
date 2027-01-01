// Hold a real Pi extension turn past the standard access grant's expiry. Takes approximately 15 minutes.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { copyFileSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { basename, dirname, join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import WebSocket from 'ws';
import { discoverNode, NodeConnection } from '../../../packages/auriga-client/dist/index.js';
import { createPiFixture } from '../../plugins/auriga-plugin-pi/host/fixture.mjs';
import { source, start, testRoot } from './node-fixture.mjs';

const root = testRoot();
const dir = mkdtempSync(join(root, 'auriga-renew-'));
const stops = new Set();
const original = globalThis.WebSocket;
let client;
let pi;
try {
  const binary = join(dir, 'auriga-node.exe');
  copyFileSync(source, binary);
  pi = await createPiFixture({ base: dir });
  const count = process.argv.includes('--smoke') ? 3 : 93;
  const interval = count === 3 ? 600 : 10_000;
  writeFileSync(join(pi.agent, 'extensions', 'ticker.ts'), [
    'export default function(pi) {',
    '  pi.registerCommand("ticker", { handler: async (_, ctx) => {',
    '    for (let n = 0; n < ' + count + '; n++) {',
    '      if (n) await new Promise(done => setTimeout(done, ' + interval + '));',
    '      ctx.ui.notify("pulse-" + n);',
    '    }',
    '  }});',
    '}',
  ].join('\n'));
  const node = await start({ binary, env: pi.env, workspace: pi.cwd, stops }, join(dir, 'node'));
  const grant = await node.pair('renewal');
  const { origin } = node;
  const scope = await discoverNode(origin);
  const expiresAt = [];
  let sockets = 0;
  let online = false;
  const pulses = [];
  globalThis.WebSocket = class extends WebSocket {
    constructor(url) {
      super(url, { origin });
      sockets++;
      this.on('message', data => {
        const message = JSON.parse(data.toString());
        if (message.type === 'auth.renewed') {
          expiresAt.push(message.expires_at);
          console.log('PASS in-place renewal at', new Date().toISOString());
        }
      });
    }
  };
  let saved = JSON.stringify({ deviceId: grant.device_id, refreshToken: grant.refresh_token });
  client = new NodeConnection(scope, {
    getItem: () => saved,
    setItem: (_, value) => { saved = value; },
    removeItem: () => { saved = null; },
  }, state => { online = state.status === 'online'; });
  client.subscribe(event => {
    if (event.type === 'extension' && event.event_type === 'notify') {
      const [pulse] = JSON.parse(event.payload_json);
      if (pulse.startsWith('pulse-')) pulses.push(pulse);
    }
  });
  await client.connect();
  for (let n = 0; !online && n < 100; n++) await sleep(100);
  assert.ok(online);
  const begun = Date.now();
  const { workspace_id } = (await client.api('snapshot')).workspaces[0];
  const { session_id, lease_epoch } = await client.api('sessions', {
    workspace_id, driver_id: 'builtin.pi', idempotency_key: randomUUID(),
  });
  await client.api('turns', { session_id, lease_epoch, text: '/ticker', idempotency_key: randomUUID() });
  let logged = 0;
  for (;;) {
    assert.equal(sockets, 1);
    const state = (await client.api('snapshot')).sessions.find(s => s.session_id === session_id).state;
    if (state === 'completed' && pulses.length === count) break;
    assert.ok(['completed', 'running'].includes(state), state);
    if (pulses.length > logged && (logged === 0 || pulses.length >= logged + 6)) {
      console.log(new Date().toISOString(), pulses.length, 'of', count, 'events on same socket');
      logged = pulses.length;
    }
    assert.ok(Date.now() - begun < (pulses.length ? (count - 1) * interval : 0) + 30_000, 'Missing pulse');
    await sleep(interval / 2);
  }
  assert.deepEqual(pulses, Array.from({ length: count }, (_, i) => 'pulse-' + i));
  if (count > 3) {
    assert.ok(Date.now() - begun > 900_000);
    assert.ok(expiresAt.length >= 1 && expiresAt.at(-1) > Date.now() / 1000);
    await node.api('snapshot', undefined, grant.access_token, 401);
  }
  console.log('PASS', pulses.length, 'ordered pulses,', sockets, 'socket,', expiresAt.length, 'renewals');
} finally {
  client?.close();
  globalThis.WebSocket = original;
  for (const stop of stops) await stop();
  if (pi) {
    assert.equal(realpathSync.native(pi.dir), pi.dir);
    assert.equal(dirname(pi.dir), dir);
    pi.close();
  }
  assert.equal(dirname(dir), root);
  assert.match(basename(dir), /^auriga-renew-[a-zA-Z0-9]{6}$/);
  assert.equal(realpathSync.native(dir), dir);
  rmSync(dir, { recursive: true, maxRetries: 5 });
}
