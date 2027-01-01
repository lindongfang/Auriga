// Windows, Edge and PowerShell 7.2+. Run from the repository root after npm run build.
// node crates/auriga-node/tests/https-edge.mjs [--http]
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { copyFileSync, mkdtempSync, realpathSync, rmSync } from 'node:fs';
import { createServer as createHttpServer, request } from 'node:http';
import { createServer, get } from 'node:https';
import { basename, dirname, join } from 'node:path';
import { createInterface } from 'node:readline';
import { source, until, web, withEdge } from './edge.mjs';
import { testRoot } from './node-fixture.mjs';

const host = '127.0.0.1';
// The certificate and key never enter the Windows certificate store.
function certificate(env) {
  const command = [
    "$ErrorActionPreference = 'Stop'",
    '$key = [System.Security.Cryptography.RSA]::Create(2048)',
    '$hash = [System.Security.Cryptography.HashAlgorithmName]::SHA256',
    '$padding = [System.Security.Cryptography.RSASignaturePadding]::Pkcs1',
    "$req = [System.Security.Cryptography.X509Certificates.CertificateRequest]::new('CN=Auriga test', $key, $hash, $padding)",
    '$san = [System.Security.Cryptography.X509Certificates.SubjectAlternativeNameBuilder]::new()',
    '$san.AddIpAddress([System.Net.IPAddress]::Loopback)',
    '$req.CertificateExtensions.Add($san.Build())',
    '$now = [DateTimeOffset]::UtcNow',
    '$cert = $req.CreateSelfSigned($now.AddMinutes(-5), $now.AddHours(1))',
    '[PSCustomObject]@{',
    '  cert = $cert.ExportCertificatePem()',
    '  key = $key.ExportPkcs8PrivateKeyPem()',
    '  spki = [Convert]::ToBase64String([System.Security.Cryptography.SHA256]::HashData($key.ExportSubjectPublicKeyInfo()))',
    '} | ConvertTo-Json -Compress',
  ].join('\n');
  return JSON.parse(execFileSync('pwsh', ['-NonInteractive', '-NoProfile', '-Command', command], {
    env, windowsHide: true, encoding: 'utf8', timeout: 15_000,
  }));
}

// Hold renewals until all three tabs try to reopen the existing binding.
function loopback(tls) {
  const stats = { pairs: 0, renewals: 0, withCookie: 0, cookies: 0, sockets: 0, rejected: 0 };
  const gate = Promise.withResolvers();
  const clients = new Set();
  let port;
  function forward(req) {
    return request({
      host, port, path: req.url, method: req.method, agent: false,
      headers: tls ? { ...req.headers, 'x-forwarded-proto': 'https' } : req.headers,
    });
  }
  const server = tls ? createServer(tls) : createHttpServer();
  server.on('request', async (req, res) => {
    if (req.url === '/api/v1/auth/pair') stats.pairs++;
    if (req.url === '/api/v1/auth/refresh') {
      stats.renewals++;
      if (req.headers.cookie?.includes('__Host-auriga-')) stats.withCookie++;
      await gate.promise;
    }
    const upstream = forward(req);
    upstream.on('error', () => res.destroy());
    upstream.on('response', reply => {
      if (req.url.startsWith('/api/v1/auth/') && reply.statusCode !== 200) stats.rejected++;
      for (const cookie of reply.headers['set-cookie'] ?? []) {
        const flags = cookie.split(/;\s*/);
        if (cookie.startsWith('__Host-auriga-') && /Max-Age=[1-9]\d*/.test(cookie) &&
            ['HttpOnly', 'Secure', 'SameSite=Strict', 'Path=/'].every(flag => flags.includes(flag))) {
          stats.cookies++;
        }
      }
      res.writeHead(reply.statusCode, reply.headers);
      reply.pipe(res);
    });
    req.pipe(upstream);
  });
  server.on('connection', socket => {
    clients.add(socket);
    socket.on('close', () => clients.delete(socket));
    socket.on('error', () => socket.destroy());
  });
  server.on('upgrade', (req, socket, head) => {
    const upstream = forward(req);
    upstream.on('error', () => socket.destroy());
    upstream.on('response', () => socket.destroy());
    upstream.on('upgrade', (reply, stream, initial) => {
      stats.sockets++;
      for (const event of ['close', 'error']) {
        stream.on(event, () => socket.destroy());
        socket.on(event, () => stream.destroy());
      }
      socket.write('HTTP/1.1 101 Switching Protocols\r\n');
      for (const [key, value] of Object.entries(reply.headers)) socket.write(key + ': ' + value + '\r\n');
      socket.write('\r\n');
      if (initial.length) socket.write(initial);
      if (head.length) stream.write(head);
      stream.pipe(socket).pipe(stream);
    });
    upstream.end();
  });
  return {
    server, stats, release: gate.resolve,
    setNode(url) { port = Number(new URL(url).port); },
    close() {
      gate.resolve();
      server.close();
      for (const socket of clients) socket.destroy();
    },
  };
}

const phase = () => document.getElementById('status')?.dataset.state;
async function verify(env, tls, proxy, origin, pairing, node) {
  if (tls) {
    const reply = await new Promise((resolve, reject) => {
      get(origin + '/api/v1/node', { ca: tls.cert, agent: false }, resolve).on('error', reject);
    });
    assert.equal(reply.statusCode, 200);
    assert.ok(reply.socket.authorized);
    console.log('PASS trusted loopback certificate', reply.socket.getProtocol());
    reply.resume();
  }
  await withEdge(env, { spki: tls?.spki }, async tab => {
    const first = await tab(pairing);
    await until(async () => await first.read(phase) === 'unpaired', 'pairing form');
    if (!tls) {
      const fallback = await first.read(() => ({
        insecure: !window.isSecureContext,
        noLocks: typeof navigator.locks === 'undefined',
        noWorker: typeof navigator.serviceWorker === 'undefined',
        noManifest: !document.querySelector('link[rel=manifest]'),
        broadcast: typeof BroadcastChannel === 'function',
        warning: document.getElementById('risk').getClientRects().length > 0,
        scrubbed: location.hash === '',
      }));
      for (const [feature, value] of Object.entries(fallback)) assert.ok(value, feature);
    }
    await first.read(() => document.getElementById('submit').click());
    await until(async () => await first.read(phase) === 'online', 'paired device');
    if (!tls) {
      assert.deepEqual(proxy.stats, { pairs: 1, renewals: 0, withCookie: 0, cookies: 0, sockets: 1, rejected: 0 });
      console.log('PASS insecure HTTP context, visible warning, no Web Locks, service worker or manifest');
      return;
    }
    const features = await first.read(async () => {
      const worker = await navigator.serviceWorker.ready;
      const manifests = document.querySelectorAll('link[rel=manifest]');
      const data = await (await fetch(manifests[0].href)).json();
      return {
        secure: isSecureContext,
        locks: typeof navigator.locks?.request === 'function',
        broadcast: typeof BroadcastChannel === 'function',
        activated: worker.active?.state === 'activated',
        standalone: manifests.length === 1 && data.display === 'standalone',
        private: !document.cookie.includes('__Host-auriga-') && !JSON.stringify(localStorage).includes('refreshToken'),
        scrubbed: location.hash === '',
      };
    });
    for (const [feature, value] of Object.entries(features)) assert.ok(value, feature);
    const { installabilityErrors } = await first.diagnostics();
    assert.deepEqual(installabilityErrors.map(error => error.errorId), []);
    assert.deepEqual(proxy.stats, { pairs: 1, renewals: 0, withCookie: 0, cookies: 1, sockets: 1, rejected: 0 });
    console.log('PASS secure context, HttpOnly pairing, service worker and installability');
  });
  await withEdge(env, { spki: tls?.spki }, async tab => {
    const tabs = await Promise.all([tab(origin), tab(origin), tab(origin)]);
    const all = async state => (await Promise.all(tabs.map(t => t.read(phase)))).every(s => s === state);
    await until(() => proxy.stats.renewals > 0, 'renewal on browser restart');
    if (tls) {
      await until(() => tabs[0].read(async () => {
        const { held, pending } = await navigator.locks.query();
        const renewal = lock => lock.name.startsWith('auriga:refresh:');
        return held.filter(renewal).length === 1 && pending.filter(renewal).length === 2;
      }), 'one held and two pending Web Locks');
    } else {
      await until(() => all('connecting'), 'three simultaneous HTTP reconnections');
    }
    proxy.release();
    await until(() => all('online'), 'three tabs online');
    if (tls) {
      for (const t of tabs) assert.ok(await t.read(() => Boolean(navigator.serviceWorker.controller)));
      assert.deepEqual(proxy.stats, { pairs: 1, renewals: 1, withCookie: 1, cookies: 2, sockets: 4, rejected: 0 });
      console.log('PASS same profile, three tabs, one cookie renewal and three WSS connections');
    } else {
      const { renewals } = proxy.stats;
      assert.ok(renewals >= 1 && renewals <= 3);
      assert.deepEqual(proxy.stats, { pairs: 1, renewals, withCookie: 0, cookies: 0, sockets: 4, rejected: 0 });
      console.log('PASS same profile, three tabs, HTTP renewals', renewals, 'and three WebSocket connections');
    }
    const id = await tabs[0].read(() => {
      const key = Object.keys(localStorage).find(k => k.startsWith('auriga:device:'));
      return JSON.parse(localStorage.getItem(key)).deviceId;
    });
    assert.match(id, /^[0-9a-f]{32}$/);
    node.stdin.write('revoke ' + id + '\n');
    await until(() => all('revoked'), 'every tab revoked');
    console.log('PASS node revoked all three tabs');
  });
}

const target = testRoot();
const temp = mkdtempSync(join(target, 'auriga-edge-'));
const env = { ...process.env, TEMP: temp, TMP: temp, POWERSHELL_TELEMETRY_OPTOUT: '1' };
try {
  const binary = join(temp, 'auriga-node.exe');
  copyFileSync(source, binary);
  const tls = process.argv.includes('--http') ? null : certificate(env);
  const proxy = loopback(tls);
  try {
    proxy.server.listen(0, host);
    await once(proxy.server, 'listening');
    const origin = (tls ? 'https://' + host : 'http://auriga.test') + ':' + proxy.server.address().port;
    const node = spawn(binary, [
      '--data-dir', join(temp, 'data'), '--web-dir', web, '--bind', host + ':0', '--public-url', origin,
    ], { env, windowsHide: true, stdio: ['pipe', 'pipe', 'ignore'] });
    const exited = once(node, 'exit');
    try {
      let pairing;
      createInterface({ input: node.stdout }).on('line', line => {
        if (line.startsWith('LISTENING ')) proxy.setNode(line.slice(10));
        if (line.startsWith('PAIR ')) pairing = line.slice(5);
      });
      await until(() => pairing, 'node pairing URL');
      assert.equal(new URL(pairing).origin, origin);
      await verify(env, tls, proxy, origin, pairing, node);
    } finally {
      node.kill();
      await exited;
    }
  } finally {
    proxy.close();
  }
} finally {
  assert.equal(dirname(temp), target);
  assert.match(basename(temp), /^auriga-edge-[A-Za-z0-9]{6}$/);
  assert.equal(realpathSync.native(temp), temp);
  rmSync(temp, { recursive: true, maxRetries: 10 });
}
console.log('PASS temporary browser profile, node data and binary removed');
