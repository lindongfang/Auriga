import assert from 'node:assert/strict';
import { once } from 'node:events';
import { randomUUID } from 'node:crypto';
import { createServer } from 'node:http';
import test from 'node:test';
import { WebSocketServer } from 'ws';
import { discoverNode, NodeConnection } from '../packages/auriga-client/dist/index.js';

/** @param {import('node:test').TestContext} t */
async function nodeFixture(t) {
  const nodeId = randomUUID();
  const deviceId = randomUUID();
  const paired = randomUUID();
  const rotated = randomUUID();
  const refresh = randomUUID();
  const nextRefresh = randomUUID();
  const ticket = randomUUID();
  const authorize = { node_id: nodeId, device_id: deviceId };
  /** @type {string[]} */
  const refreshRequests = [];
  const server = createServer(async (req, res) => {
    let text = '';
    for await (const chunk of req) text += chunk;
    const body = text ? JSON.parse(text) : {};
    const now = Math.floor(Date.now() / 1000);
    res.setHeader('Content-Type', 'application/json');
    switch (req.url) {
      case '/api/v1/node':
        return res.end(JSON.stringify({ node_id: nodeId }));
      case '/api/v1/auth/pair':
        if (!body.code) return res.writeHead(401).end();
        return res.end(JSON.stringify({
          ...authorize, access_token: paired, refresh_token: refresh, expires_at: now + 63,
        }));
      case '/api/v1/auth/refresh':
        refreshRequests.push(body.refresh_token);
        if (body.refresh_token !== refresh) return res.writeHead(401).end();
        return res.end(JSON.stringify({
          ...authorize, access_token: rotated, refresh_token: nextRefresh, expires_at: now + 900,
        }));
    }
    if (![`Bearer ${paired}`, `Bearer ${rotated}`].includes(req.headers.authorization ?? '')) {
      return res.writeHead(401).end();
    }
    if (req.url === '/api/v1/auth/ws-ticket' && body.node_id === nodeId) {
      return res.end(JSON.stringify({ ticket }));
    }
    if (req.url === '/api/v1/workspaces') {
      return res.end(JSON.stringify({ workspaces: [{ workspace_id: 'w', name: '项目' }] }));
    }
    return res.writeHead(404).end();
  });
  const sockets = new WebSocketServer({ server });
  sockets.on('connection', (ws, req) => {
    assert.equal(req.url, '/api/v1/events/ws?ticket=' + ticket);
    ws.send(JSON.stringify({ type: 'ready', device_id: deviceId }));
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => {
    for (const socket of sockets.clients) socket.terminate();
    sockets.close();
    server.close();
  });
  const addr = server.address();
  assert.ok(addr && typeof addr !== 'string');
  const scope = await discoverNode('http://127.0.0.1:' + addr.port);
  assert.equal(scope.endpoint.nodeId, nodeId);
  /** @type {Map<string, string>} */
  const entries = new Map();
  /** @type {Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>} */
  const storage = {
    getItem: (key) => entries.get(key) ?? null,
    setItem: (key, value) => entries.set(key, value),
    removeItem: (key) => entries.delete(key),
  };
  function tab() {
    /** @type {import('../packages/auriga-client/dist/index.js').NodeConnectionState[]} */
    const states = [];
    const changes = new EventTarget();
    const client = new NodeConnection(scope, storage, (state) => {
      states.push(state);
      changes.dispatchEvent(new Event(state.status));
    });
    t.after(() => client.close());
    /** @param {string} status */
    async function until(status) {
      if (states.at(-1)?.status !== status) {
        await once(changes, status, { signal: AbortSignal.timeout(3000) });
      }
      return states.at(-1);
    }
    return { client, until };
  }
  return { tab, deviceId, entries, paired, rotated, refresh, nextRefresh, refreshRequests, sockets };
}

test('paired client renews on the same socket, stores no access token and clears revoked state', async (t) => {
  const f = await nodeFixture(t);
  const { client, until } = f.tab();
  await client.connect();
  await until('unpaired');
  await client.pair('', '设备');
  assert.deepEqual(await until('pair-failed'), { status: 'pair-failed', reason: 'invalid' });
  await client.pair(randomUUID(), '设备');
  assert.deepEqual(await until('online'), {
    status: 'online', deviceId: f.deviceId, workspaces: [{ workspaceId: 'w', name: '项目' }],
  });
  assert.ok(![...f.entries.values()].join('').includes(f.paired));
  const [socket] = f.sockets.clients;
  assert.ok(socket);
  const [frame] = await once(socket, 'message', { signal: AbortSignal.timeout(6000) });
  assert.deepEqual(JSON.parse(frame.toString()), { type: 'auth.renew', access_token: f.rotated });
  assert.ok(![...f.entries.values()].join('').includes(f.rotated));
  assert.ok([...f.entries.values()].join('').includes(f.nextRefresh));
  socket.send(JSON.stringify({ type: 'auth.renewed', expires_at: Math.floor(Date.now() / 1000) + 900 }));
  socket.close(4003);
  assert.deepEqual(await until('revoked'), { status: 'revoked' });
  assert.equal(f.entries.size, 0);
});

test('reopened LAN tabs share a rotated grant, then reject an expired refresh on restart', async (t) => {
  const f = await nodeFixture(t);
  const first = f.tab();
  await first.client.pair(randomUUID(), '手机');
  await first.until('online');
  first.client.close();
  const left = f.tab();
  const right = f.tab();
  await left.client.connect();
  await left.until('online');
  await right.client.connect();
  await right.until('online');
  assert.deepEqual(f.refreshRequests, [f.refresh]);
  left.client.close();
  right.client.close();
  const reopened = f.tab();
  await reopened.client.connect();
  await reopened.until('revoked');
  assert.deepEqual(f.refreshRequests, [f.refresh, f.nextRefresh]);
  assert.equal(f.entries.size, 0);
});

test('stream consumers resume in order, deduplicate and request history on eviction', async (t) => {
  const f = await nodeFixture(t);
  const { client, until } = f.tab();
  await client.pair(randomUUID(), '浏览器');
  await until('online');
  const [socket] = f.sockets.clients;
  assert.ok(socket);
  const first = once(socket, 'message', { signal: AbortSignal.timeout(3000) });
  const changes = new EventTarget();
  /** @type {unknown[]} */
  const seen = [];
  const unsubscribe = client.subscribe((data, position) => {
    if (data.type === 'changed') assert.deepEqual(position, { nodeBootId: 'boot', nodeSequence: 1 });
    if (data.type === 'reset') assert.equal(position, null);
    seen.push(data.type);
    changes.dispatchEvent(new Event('change'));
  });
  assert.deepEqual(JSON.parse((await first)[0].toString()), { type: 'events.subscribe', cursor: null });
  /** @param {number} seq */
  const cursor = (seq) => ({ node_boot_id: 'boot', node_sequence: seq });
  /** @param {object} message */
  async function deliver(message) {
    const done = once(changes, 'change', { signal: AbortSignal.timeout(2000) });
    socket.send(JSON.stringify(message));
    await done;
  }
  await deliver({ type: 'RESET_REQUIRED', cursor: cursor(0) });
  assert.deepEqual(await client.waitForSnapshot(cursor(0)), { nodeBootId: 'boot', nodeSequence: 0 });
  let ready = false;
  const replay = client.waitForSnapshot(cursor(4)).then(() => { ready = true; });
  const event = { cursor: cursor(1), data: { type: 'changed' } };
  await deliver({ type: 'events', events: [event, event], cursor: cursor(1) });
  assert.equal(ready, false);
  await deliver({ type: 'events', events: [], cursor: cursor(4), history_required: true });
  await replay;
  assert.equal(ready, true);
  await assert.rejects(client.waitForSnapshot({ ...cursor(4), node_boot_id: 'previous' }));
  assert.deepEqual(seen, ['reset', 'changed', 'reset']);
  const pending = client.waitForSnapshot(cursor(5));
  unsubscribe();
  client.close();
  await assert.rejects(pending);
});
