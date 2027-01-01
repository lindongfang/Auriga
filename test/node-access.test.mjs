import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, symlinkSync, unlinkSync } from 'node:fs';
import { request } from 'node:http';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import test, { before } from 'node:test';
import WebSocket from 'ws';

/** @type {string} */
let binary;
before(() => {
  const messages = execFileSync('cargo', [
    'build', '--locked', '--quiet', '--bin', 'auriga-node', '--message-format=json-render-diagnostics',
  ], { encoding: 'utf8', maxBuffer: 16 * 1024 * 1024 });
  binary = messages.trim().split('\n').map((line) => JSON.parse(line))
    .find((artifact) => artifact.target?.name === 'auriga-node' && artifact.executable)?.executable;
  assert.ok(binary, 'Cargo did not report the auriga-node executable');
});

/** @param {import('node:test').TestContext} t */
function fixture(t) {
  mkdirSync('target', { recursive: true });
  const root = mkdtempSync(resolve('target/node-access-'));
  const data = join(root, 'data');
  const workspace = join(root, '我的项目');
  mkdirSync(workspace);
  /** @type {() => Promise<void>} */
  let stop = async () => {};
  t.after(async () => {
    await stop();
    rmSync(root, { recursive: true, maxRetries: 3 });
  });

  /** @param {string[]} args */
  async function start(...args) {
    await stop();
    const child = spawn(binary, [
      '--bind', '127.0.0.1:0', '--no-web', '--data-dir', data, ...args,
    ], { windowsHide: true, stdio: ['pipe', 'pipe', 'ignore'] });
    const closed = once(child, 'close');
    stop = async () => {
      if (child.exitCode === null && child.signalCode === null) child.kill();
      await closed;
    };
    let origin = '';
    let code = '';
    const deadline = setTimeout(() => child.kill(), 10_000);
    try {
      for await (const line of createInterface({ input: child.stdout })) {
        if (line.startsWith('LISTENING ')) origin = new URL(line.slice(10)).origin;
        if (line.startsWith('PAIR ')) {
          const url = new URL(line.slice(5));
          code = new URLSearchParams(url.hash.slice(1)).get('pair') ?? '';
        }
        if (origin && code) break;
      }
    } finally {
      clearTimeout(deadline);
    }
    assert.match(origin, /^http:\/\/127\.0\.0\.1:[1-9]\d*$/, 'node must listen on a local port');
    assert.ok(code, 'expected a pairing link with a code in its fragment');

    /**
     * @param {string} path
     * @param {{body?: object, access?: string, headers?: Record<string, string>}} [options]
     */
    async function api(path, { body, access, headers } = {}) {
      const req = request(origin + '/api/v1/' + path, {
        method: body ? 'POST' : 'GET',
        headers: {
          origin,
          ...(access && { authorization: 'Bearer ' + access }),
          ...(body && { 'content-type': 'application/json' }),
          ...headers,
        },
        signal: AbortSignal.timeout(5000),
        agent: false,
      });
      const pending = once(req, 'response');
      req.end(JSON.stringify(body));
      /** @type {import('node:http').IncomingMessage} */
      const res = (await pending)[0];
      res.setEncoding('utf8');
      let text = '';
      for await (const chunk of res) text += chunk;
      return {
        status: res.statusCode,
        headers: res.headers,
        json() {
          assert.equal(res.statusCode, 200, path);
          return JSON.parse(text);
        },
      };
    }
    return { origin, api, code, stdin: child.stdin, stop };
  }
  return { start, workspace, data };
}

/** @param {number | undefined} status */
function denied(status) {
  assert.ok(status === 401 || status === 403, `expected 401/403, got ${status}`);
}

test('headless node pairs once, enforces origins and only exposes authorized workspace IDs', async (t) => {
  const { start, workspace } = fixture(t);
  const allowed = 'https://client.test';
  const { api, origin, code } = await start('--workspace', workspace, '--allow-origin', allowed);
  assert.equal((await fetch(origin)).status, 404);
  denied((await api('workspaces')).status);
  const pair = { code, device_name: '手机' };
  const blocked = await api('auth/pair', { body: pair, headers: { origin: allowed + '.invalid' } });
  denied(blocked.status);
  assert.equal(blocked.headers['access-control-allow-origin'], undefined);
  const preflight = await fetch(origin + '/api/v1/auth/pair', {
    method: 'OPTIONS',
    headers: { origin: allowed, 'access-control-request-method': 'POST', 'access-control-request-headers': 'content-type' },
  });
  assert.ok(preflight.ok);
  assert.equal(preflight.headers.get('access-control-allow-origin'), allowed);
  const [first, second] = await Promise.all([1, 2].map(() =>
    api('auth/pair', { body: pair, headers: { origin: allowed } })));
  const [accepted, reused] = first.status === 200 ? [first, second] : [second, first];
  denied(reused.status);
  assert.equal(accepted.headers['access-control-allow-origin'], allowed);
  const csp = accepted.headers['content-security-policy'];
  assert.ok(csp);
  assert.ok(csp.includes("connect-src 'self' https://client.test wss://client.test"));
  assert.ok(!csp.includes('*'));
  assert.ok(!accepted.headers['set-cookie']);
  const { access_token: access, refresh_token, node_id } = accepted.json();
  assert.ok(access && refresh_token && access !== refresh_token);
  assert.equal(node_id, (await api('node')).json().node_id);
  const { workspaces } = (await api('workspaces', { access })).json();
  assert.equal(workspaces.length, 1);
  const id = workspaces[0].workspace_id;
  assert.ok(id && !/[\\/:]/.test(id));
  assert.deepEqual(workspaces[0], { workspace_id: id, name: '我的项目' });
  assert.deepEqual((await api('workspaces/' + id, { access })).json(), workspaces[0]);
  for (const invalid of ['unknown', workspace, '..\\outside', id + ':stream']) {
    assert.equal((await api('workspaces/' + encodeURIComponent(invalid), { access })).status, 403);
  }
  const restarted = await start();
  const renewed = (await restarted.api('auth/refresh', { body: { refresh_token } })).json();
  assert.equal(renewed.node_id, node_id);
  assert.deepEqual((await restarted.api('workspaces', { access: renewed.access_token })).json(), { workspaces });
  const latest = (await restarted.api('auth/refresh', {
    body: { refresh_token: renewed.refresh_token },
  })).json();
  assert.equal((await restarted.api('workspaces', { access: latest.access_token })).status, 200);
  denied((await restarted.api('auth/refresh', { body: { refresh_token } })).status);
  denied((await restarted.api('workspaces', { access: latest.access_token })).status);
});

test('workspace authorization ignores redirected roots and can be cleared without removing files', async (t) => {
  const { start, workspace } = fixture(t);
  const node = await start('--workspace', workspace);
  const { access_token: access } = (await node.api('auth/pair', {
    body: { code: node.code, device_name: '工作站' },
  })).json();
  const [item] = (await node.api('workspaces', { access })).json().workspaces;
  const saved = workspace + '-original';
  const other = workspace + '-other';
  mkdirSync(other);
  renameSync(workspace, saved);
  symlinkSync(other, workspace, 'junction');
  try {
    assert.deepEqual((await node.api('workspaces', { access })).json().workspaces, []);
    denied((await node.api('workspaces/' + item.workspace_id, { access })).status);
  } finally {
    unlinkSync(workspace);
    renameSync(saved, workspace);
  }
  const cleared = await start('--clear-workspaces');
  assert.deepEqual((await cleared.api('workspaces', { access })).json().workspaces, []);
  denied((await cleared.api('workspaces/' + item.workspace_id, { access })).status);
  assert.ok(existsSync(workspace));
});

test('a device renews in place, then revocation disconnects its sockets and invalidates credentials', async (t) => {
  const { start, data } = fixture(t);
  const { api, origin, code, stdin } = await start();
  const { access_token: access, refresh_token, node_id, device_id } =
    (await api('auth/pair', { body: { code, device_name: 'tablet' } })).json();
  const ticket = async () => (await api('auth/ws-ticket', { body: { node_id }, access })).json().ticket;
  /** @param {string} value @param {string} [source] */
  function connect(value, source = origin) {
    const url = origin.replace('http:', 'ws:') + '/api/v1/events/ws?ticket=' + encodeURIComponent(value);
    const ws = new WebSocket(url, { origin: source, handshakeTimeout: 3000 });
    t.after(() => ws.terminate());
    return ws;
  }
  /** @param {WebSocket} ws */
  async function message(ws) {
    const [frame] = await once(ws, 'message', { signal: AbortSignal.timeout(3000) });
    return JSON.parse(frame.toString());
  }
  denied((await api('auth/ws-ticket', { body: { node_id } })).status);
  denied((await api('auth/ws-ticket', { body: { node_id: node_id + '-other' }, access })).status);
  const missing = connect(await ticket(), '');
  await assert.rejects(once(missing, 'open'), /Unexpected server response: 40[13]/);
  const blocked = connect(await ticket(), 'https://denied.test');
  await assert.rejects(once(blocked, 'open'), /Unexpected server response: 40[13]/);
  const singleUse = await ticket();
  const ws = connect(singleUse);
  assert.deepEqual(await message(ws), { type: 'ready', device_id });
  await assert.rejects(once(connect(singleUse), 'open'), /Unexpected server response: 40[13]/);
  const other = connect(await ticket());
  assert.equal((await message(other)).device_id, device_id);

  const [a, b] = await Promise.all([1, 2].map(() => api('auth/refresh', { body: { refresh_token } })));
  const next = a.json();
  const duplicate = b.json();
  assert.ok(next.access_token && next.access_token !== access);
  assert.ok(next.refresh_token && next.refresh_token !== refresh_token);
  assert.ok(next.access_token === duplicate.access_token && next.refresh_token === duplicate.refresh_token);
  ws.send(JSON.stringify({ type: 'auth.renew', access_token: next.access_token }));
  assert.deepEqual(await message(ws), { type: 'auth.renewed', expires_at: next.expires_at });

  const pending = await ticket();
  const closed = [ws, other].map((socket) => once(socket, 'close', { signal: AbortSignal.timeout(3000) }));
  stdin.write(`revoke ${device_id}\n`);
  for (const [status] of await Promise.all(closed)) assert.equal(status, 4003);
  denied((await api('workspaces', { access: next.access_token })).status);
  denied((await api('auth/refresh', { body: { refresh_token: next.refresh_token } })).status);
  await assert.rejects(once(connect(pending), 'open'), /Unexpected server response: 40[13]/);
  const restarted = await start();
  denied((await restarted.api('auth/refresh', { body: { refresh_token: next.refresh_token } })).status);
  await restarted.stop();
  const files = readdirSync(data).filter((file) => file.startsWith('node.db'));
  assert.ok(files.includes('node.db'));
  for (const file of files) {
    const bytes = readFileSync(join(data, file));
    for (const value of [access, refresh_token, next.access_token, next.refresh_token, singleUse]) {
      assert.ok(!bytes.includes(value), 'SQLite must not contain plaintext credentials');
    }
  }
});

test('same-origin HTTPS proxy keeps rolling refresh credentials in an HttpOnly cookie', async (t) => {
  const { start } = fixture(t);
  const origin = 'https://node.test';
  const { api, code } = await start('--public-url', origin);
  const headers = { origin, host: 'node.test', 'x-forwarded-proto': 'https' };
  denied((await api('auth/pair', {
    body: { code, device_name: 'web' }, headers: { host: headers.host, origin },
  })).status);
  const pair = await api('auth/pair', { body: { code, device_name: 'web' }, headers });
  const device = pair.json();
  assert.equal('refresh_token' in device, false);
  const cookie = pair.headers['set-cookie']?.[0];
  assert.ok(cookie && cookie.startsWith(`__Host-auriga-${device.node_id}=`));
  assert.ok(/;\s*Max-Age=[1-9]\d*/i.test(cookie));
  for (const field of ['httponly', 'secure', 'samesite=strict', 'path=/']) {
    assert.ok(cookie.toLowerCase().split(/;\s*/).includes(field), field);
  }
  denied((await api('auth/refresh', {
    body: { refresh_token: cookie.split(';')[0].split('=')[1] }, headers,
  })).status);
  const renewed = await api('auth/refresh', {
    body: {}, headers: { ...headers, cookie: cookie.split(';')[0] },
  });
  assert.equal(renewed.json().device_id, device.device_id);
  assert.equal('refresh_token' in renewed.json(), false);
  const rotated = renewed.headers['set-cookie']?.[0];
  assert.ok(rotated && rotated.split(';')[0] !== cookie.split(';')[0]);
});

test('opening a third LAN tab during a delayed refresh keeps all three tabs authorized', async (t) => {
  const { discoverNode, NodeConnection } = await import('../packages/auriga-client/dist/index.js');
  const { origin, code } = await fixture(t).start();
  const scope = await discoverNode(origin);
  const socketDescriptor = Object.getOwnPropertyDescriptor(globalThis, 'WebSocket');
  assert.ok(socketDescriptor);
  class BrowserSocket extends WebSocket {
    /** @param {URL | string} url */
    constructor(url) {
      super(url, { origin });
    }
  }
  Object.defineProperty(globalThis, 'WebSocket', { configurable: true, value: BrowserSocket });
  t.after(() => { Object.defineProperty(globalThis, 'WebSocket', socketDescriptor); });
  /** @type {Map<string, string>} */
  const entries = new Map();
  /** @type {Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>} */
  const storage = {
    getItem: (key) => entries.get(key) ?? null,
    setItem: (key, value) => entries.set(key, value),
    removeItem: (key) => entries.delete(key),
  };
  function tab() {
    const events = new EventTarget();
    /** @type {string[]} */
    const states = [];
    const client = new NodeConnection(scope, storage, (state) => {
      states.push(state.status);
      if (state.status === 'online' || state.status === 'revoked') events.dispatchEvent(new Event('settled'));
    });
    t.after(() => client.close());
    return { client, states, settled: once(events, 'settled', { signal: AbortSignal.timeout(6000) }) };
  }

  const original = tab();
  await original.client.pair(code, '浏览器');
  await original.settled;
  assert.equal(original.states.at(-1), 'online');
  original.client.close();

  const release = new AbortController();
  const realFetch = globalThis.fetch;
  /** @type {typeof fetch} */
  const delayFirstRefresh = async (input, init) => {
    if (String(input).endsWith('/auth/refresh') && !release.signal.aborted) {
      await once(AbortSignal.any([release.signal, AbortSignal.timeout(1500)]), 'abort');
    }
    return realFetch(input, init);
  };
  t.mock.method(globalThis, 'fetch', delayFirstRefresh, { times: 1 });
  const first = tab();
  const second = tab();
  const opening = Promise.all([first.client.connect(), second.client.connect()]);
  await Promise.race([first.settled, second.settled]);
  const third = tab();
  await third.client.connect();
  await third.settled;
  release.abort();
  await Promise.all([opening, first.settled, second.settled]);
  for (const { states } of [first, second, third]) {
    assert.equal(states.at(-1), 'online');
    assert.ok(!states.includes('revoked'));
  }
  assert.equal(entries.size, 1);
});

test('a sleeping desktop window re-reads credentials rotated by a window that closed', async (t) => {
  const { discoverNode, NodeConnection } = await import('../packages/auriga-client/dist/index.js');
  const { origin, api, code } = await fixture(t).start();
  const scope = await discoverNode(origin);
  const initial = (await api('auth/pair', { body: { code, device_name: 'desktop' } })).json();
  const first = (await api('auth/refresh', { body: { refresh_token: initial.refresh_token } })).json();
  const second = (await api('auth/refresh', { body: { refresh_token: first.refresh_token } })).json();
  const deviceId = initial.device_id;
  let saved = JSON.stringify({ deviceId, refreshToken: second.refresh_token });
  let cache = JSON.stringify({ deviceId, refreshToken: initial.refresh_token });
  let syncs = 0;
  const socketDescriptor = Object.getOwnPropertyDescriptor(globalThis, 'WebSocket');
  assert.ok(socketDescriptor);
  class DesktopSocket extends WebSocket {
    /** @param {URL | string} url */
    constructor(url) {
      super(url, { origin });
    }
  }
  Object.defineProperty(globalThis, 'WebSocket', { configurable: true, value: DesktopSocket });
  t.after(() => { Object.defineProperty(globalThis, 'WebSocket', socketDescriptor); });
  const ready = new EventTarget();
  const settled = once(ready, 'online', { signal: AbortSignal.timeout(6000) });
  const client = new NodeConnection(scope, {
    getItem: () => cache,
    setItem: (_key, value) => { saved = value; },
    removeItem: () => { saved = ''; },
    async sync() { syncs++; cache = saved; },
  }, ({ status }) => ready.dispatchEvent(new Event(status)));
  t.after(() => client.close());
  await client.connect();
  await settled;
  assert.ok(syncs >= 2);
  assert.ok(cache === saved && JSON.parse(saved).refreshToken !== second.refresh_token);
});

test('a paired device resumes missed commits once and resets after a process restart', async (t) => {
  const { start, workspace } = fixture(t);
  const first = await start('--workspace', workspace);
  const { access_token: access, node_id } = (await first.api('auth/pair', {
    body: { code: first.code, device_name: 'browser' },
  })).json();
  denied((await first.api('snapshot')).status);
  const snapshot = (await first.api('snapshot', { access })).json();
  assert.equal(snapshot.node_id, node_id);
  assert.equal(snapshot.workspaces.length, 1);
  const { cursor } = snapshot;

  /** @param {typeof first} node @param {object} from */
  async function subscribe(node, from) {
    const { ticket } = (await node.api('auth/ws-ticket', { body: { node_id }, access })).json();
    const ws = new WebSocket(node.origin.replace('http:', 'ws:') + '/api/v1/events/ws?ticket=' + ticket,
      { origin: node.origin, handshakeTimeout: 3000 });
    t.after(() => ws.terminate());
    const read = async () => JSON.parse((await once(ws, 'message', {
      signal: AbortSignal.timeout(3000),
    }))[0].toString());
    assert.equal((await read()).type, 'ready');
    ws.send(JSON.stringify({ type: 'events.subscribe', cursor: from }));
    return { ws, read };
  }

  const { ws, read } = await subscribe(first, cursor);
  const live = await read();
  assert.equal(live.type, 'events');
  assert.deepEqual(live.events, []);
  ws.terminate();
  const missed = await (await subscribe(first, { ...cursor, node_sequence: 0 })).read();
  assert.equal(missed.events.length, 1);
  assert.deepEqual(missed.events[0].cursor, cursor);
  assert.equal(missed.events[0].data.type, 'changed');
  const resumed = await (await subscribe(first, missed.cursor)).read();
  assert.deepEqual(resumed.events, []);
  const other = await start();
  const reset = await (await subscribe(other, cursor)).read();
  assert.equal(reset.type, 'RESET_REQUIRED');
  assert.notEqual(reset.cursor.node_boot_id, cursor.node_boot_id);
  const latest = (await other.api('snapshot', { access })).json();
  assert.deepEqual(latest.cursor, reset.cursor);
  const beyond = { ...latest.cursor, node_sequence: latest.cursor.node_sequence + 1 };
  assert.equal((await (await subscribe(other, beyond)).read()).type, 'RESET_REQUIRED');
});

test('workspace files and git diff stay inside the selected root', async (t) => {
  const { start, workspace } = fixture(t);
  const { api, code } = await start('--workspace', workspace);
  const { access_token: access } = (await api('auth/pair', {
    body: { code, device_name: 'diff-test' },
  })).json();
  const { workspaces: [{ workspace_id: id }] } = (await api('snapshot', { access })).json();
  const { writeFileSync } = await import('node:fs');
  const external = workspace + '-outside';
  mkdirSync(external);
  writeFileSync(join(external, 'outside.txt'), 'private');
  writeFileSync(join(workspace, 'inside.txt'), 'inside\n');
  const alias = join(workspace, 'link');
  symlinkSync(external, alias, 'junction');
  try {
    denied((await api('files?workspace_id=' + id)).status);
    denied((await api('diff?workspace_id=unknown', { access })).status);
    denied((await api('drivers?workspace_id=unknown', { access })).status);
    denied((await api('history?session_id=unknown', { access })).status);
    assert.deepEqual((await api('files?workspace_id=' + id, { access })).json().files, ['inside.txt']);
    const git = (/** @type {string[]} */ ...args) => execFileSync('git', [
      '-c', 'core.hooksPath=NUL', ...args,
    ], { cwd: workspace, windowsHide: true });
    git('init', '-q');
    git('add', 'inside.txt');
    writeFileSync(join(workspace, 'inside.txt'), 'changed\n');
    const { diff } = (await api('diff?workspace_id=' + id, { access })).json();
    assert.match(diff, /\+changed/);
    assert.match(diff, /\+inside/);
    assert.ok(!diff.includes('outside.txt'));
  } finally {
    unlinkSync(alias);
  }
});
