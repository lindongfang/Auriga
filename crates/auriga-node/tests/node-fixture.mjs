import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once, on } from 'node:events';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { mkdirSync, realpathSync } from 'node:fs';
import WebSocket from 'ws';

export const source = resolve(process.env.TEST_NODE || process.env.AURIGA_NODE_EXE ||
  join(process.env.CARGO_TARGET_DIR || 'target', 'debug', 'auriga-node.exe'));

// A shared Cargo output directory may be outside this repository. Fixtures stay local.
export function testRoot() {
  const dir = join(realpathSync.native(process.cwd()), 'target');
  mkdirSync(dir, { recursive: true });
  assert.equal(realpathSync.native(dir), dir);
  return dir;
}

const timeout = 30_000;
export const approvalSeconds = 5;

export async function start({ binary, env, workspace, stops, web }, dir) {
  const proc = spawn(binary, [
    ...(web ? ['--web-dir', web] : ['--no-web']), '--bind', '127.0.0.1:0', '--data-dir', dir,
    '--workspace', workspace, '--trusted-workspace', workspace,
    ...(web ? [] : ['--approval-timeout', String(approvalSeconds)]),
  ], { windowsHide: true, env, stdio: ['pipe', 'pipe', 'ignore'] });
  const exited = once(proc, 'exit');
  const lines = createInterface({ input: proc.stdout })[Symbol.asyncIterator]();
  async function stop() {
    if (proc.exitCode === null && proc.signalCode === null) proc.kill();
    await exited;
    // The independent Codex daemon may still own an inherited pipe handle.
    proc.stdout.destroy();
    stops.delete(stop);
  }
  stops.add(stop);
  async function next(prefix) {
    const timer = setTimeout(() => proc.kill(), 15_000);
    try {
      for (;;) {
        const line = await lines.next();
        assert.ok(!line.done, 'Node exited before ' + prefix);
        if (line.value.startsWith(prefix)) return line.value.slice(prefix.length);
      }
    } finally {
      clearTimeout(timer);
    }
  }
  const origin = await next('LISTENING ');
  async function api(path, body, access, expected = 200) {
    const response = await fetch(origin + '/api/v1/' + path, {
      headers: {
        origin,
        ...(access && { authorization: 'Bearer ' + access }),
        ...(body && { 'content-type': 'application/json' }),
      },
      ...(body && { method: 'POST', body: JSON.stringify(body) }),
      signal: AbortSignal.timeout(timeout),
    });
    const text = await response.text();
    if (expected === null) return response.status;
    assert.equal(response.status, expected, path + ' returned ' + response.status);
    return text ? JSON.parse(text) : undefined;
  }
  async function pairing(again = false) {
    if (again) proc.stdin.write('pair\n');
    return next('PAIR ');
  }
  async function pair(name, again = false) {
    const link = new URL(await pairing(again));
    const code = new URLSearchParams(link.hash.slice(1)).get('pair');
    return api('auth/pair', { code, device_name: name });
  }
  return { origin, api, pair, pairing, stop };
}

export async function subscribed(node, phone, cursor, test) {
  const { ticket } = await node.api('auth/ws-ticket', { node_id: phone.node_id }, phone.access_token);
  const url = new URL('/api/v1/events/ws', node.origin);
  url.protocol = 'ws:';
  url.searchParams.set('ticket', ticket);
  const ws = new WebSocket(url, { origin: node.origin });
  const messages = on(ws, 'message', { close: ['close'], signal: AbortSignal.timeout(timeout) });
  const send = value => ws.send(JSON.stringify(value));
  async function read() {
    const message = await messages.next();
    assert.ok(!message.done, 'Node closed the WebSocket');
    return JSON.parse(message.value[0].toString());
  }
  try {
    assert.equal((await read()).type, 'ready');
    send({ type: 'events.subscribe', cursor });
    await test({ read, send });
  } finally {
    ws.terminate();
    await messages.return();
  }
}
