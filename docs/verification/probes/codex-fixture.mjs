import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { Duplex } from 'node:stream';
import WebSocket from 'ws';
import { once, on } from 'node:events';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

export async function withDaemon(env, run, experimentalApi = false) {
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
      assert.ok(!reply.error, method + ' failed: ' + reply.error?.message);
      return reply.result;
    }
  }
  try {
    await once(ws, 'open');
    await rpc(1, 'initialize', { clientInfo: { name: 'auriga_probe', title: 'Probe', version: '1' },
      capabilities: { experimentalApi } });
    ws.send(JSON.stringify({ method: 'initialized' }));
    return await run(rpc);
  } finally {
    ws.terminate();
    await messages.return();
    proxy.stdin.end();
  }
}

export function records(home, id) {
  const sessions = join(home, 'sessions');
  const log = readdirSync(sessions, { recursive: true }).find(x => x.endsWith(id + '.jsonl'));
  if (!log) return [];
  const lines = readFileSync(join(sessions, log), 'utf8').split('\n').slice(0, -1);
  return lines.map(line => JSON.parse(line));
}

export function nativeComplete(home, id, expected) {
  return records(home, id).some(({ type, payload }) => {
    return type === 'event_msg' && payload?.type === 'task_complete' && payload.last_agent_message === expected;
  });
}
