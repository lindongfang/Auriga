import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';

import {
  PROTOCOL_VERSION,
  buildNodeApiUrl,
  selectTokenRefreshStrategy,
  withTokenRefreshLock,
} from '../packages/auriga-client/dist/index.js';
import { STAGE1_WORKSPACE_SECTIONS } from '../packages/auriga-ui/dist/index.js';
import { bootstrapWebApp, shouldBypassServiceWorker } from '../apps/web/dist/index.js';
import { bootstrapDesktopApp } from '../apps/desktop/dist/index.js';

/**
 * 在 VM 中加载并按注册顺序执行全部 `fetch` 监听器，断言目标请求均不被拦截。
 * @param {string} swSource
 * @param {string} label
 */
function assertAllSwFetchListenersBypass(swSource, label) {
  /** @type {Array<(event: any) => void>} */
  const fetchListeners = [];
  const selfMock = {
    /**
     * @param {string} type
     * @param {(event: any) => void} cb
     */
    addEventListener(type, cb) {
      if (type === 'fetch') fetchListeners.push(cb);
    },
  };
  runInNewContext(swSource, { self: selfMock, URL, Response });
  assert.ok(fetchListeners.length > 0, `${label} 必须注册至少一个 fetch 监听器`);

  for (const [method, path] of [
    ['GET', '/api/v1/sessions'],
    ['POST', '/submit'],
    ['PUT', '/api/v1/approvals/1'],
  ]) {
    for (let i = 0; i < fetchListeners.length; i += 1) {
      const handler = fetchListeners[i];
      if (!handler) continue;
      let intercepted = false;
      handler({
        request: { method, url: `https://example.invalid${path}` },
        respondWith() {
          intercepted = true;
        },
      });
      assert.equal(intercepted, false, `${label} 第 ${i + 1} 个监听器必须放行 ${method} ${path}`);
    }
  }
}

test('auriga-client normalizes URL slashes and selects token refresh strategy safely', () => {
  assert.equal(selectTokenRefreshStrategy(true, true), 'web-locks+broadcast');
  assert.equal(selectTokenRefreshStrategy(false, false), 'broadcast+server-grace');
  assert.equal(selectTokenRefreshStrategy(true, false), 'broadcast+server-grace');

  const endpoint = {
    nodeId: 'node-a',
    baseUrl: 'https://node-a.ts.net///',
    displayName: 'Node A',
  };
  assert.equal(
    buildNodeApiUrl(endpoint, 'sessions'),
    `https://node-a.ts.net/api/${PROTOCOL_VERSION}/sessions`
  );
  assert.equal(
    buildNodeApiUrl(endpoint, '/sessions'),
    `https://node-a.ts.net/api/${PROTOCOL_VERSION}/sessions`
  );
  assert.equal(
    buildNodeApiUrl(endpoint, '///sessions'),
    `https://node-a.ts.net/api/${PROTOCOL_VERSION}/sessions`
  );
  assert.equal(
    buildNodeApiUrl(endpoint, '///'),
    `https://node-a.ts.net/api/${PROTOCOL_VERSION}`
  );
});

test('withTokenRefreshLock uses Web Locks on secure context and degrades without TypeError on LAN HTTP', async () => {
  /** @type {string[]} */
  const acquiredLocks = [];
  const secureResult = await withTokenRefreshLock(
    'node-a',
    () => 'refreshed-secure',
    {
      isSecureContext: true,
      navigator: {
        locks: {
          async request(name, cb) {
            acquiredLocks.push(name);
            return await cb();
          },
        },
      },
    }
  );
  assert.equal(secureResult.strategy, 'web-locks+broadcast');
  assert.equal(secureResult.value, 'refreshed-secure');
  assert.deepEqual(acquiredLocks, ['auriga:refresh:node-a']);

  // 模拟局域网明文 HTTP：isSecureContext 为 false 且 navigator.locks 为 undefined
  const lanResult = await withTokenRefreshLock(
    'node-a',
    () => 'refreshed-lan',
    {
      isSecureContext: false,
      navigator: {},
    }
  );
  assert.equal(lanResult.strategy, 'broadcast+server-grace');
  assert.equal(lanResult.value, 'refreshed-lan');
});

test('apps/web degrades cleanly on LAN plain HTTP and actual sw.js bypasses /api/ and non-GET requests', () => {
  const httpsApp = bootstrapWebApp(true, true);
  assert.equal(httpsApp.target, 'web');
  assert.equal(httpsApp.pwaEnabled, true);
  assert.equal(httpsApp.supportsServiceWorker, true);
  assert.equal(httpsApp.refreshStrategy, 'web-locks+broadcast');
  assert.deepEqual(httpsApp.sections, STAGE1_WORKSPACE_SECTIONS);

  const lanHttpApp = bootstrapWebApp(false, false);
  assert.equal(lanHttpApp.pwaEnabled, false);
  assert.equal(lanHttpApp.supportsServiceWorker, false);
  assert.equal(lanHttpApp.refreshStrategy, 'broadcast+server-grace');

  assert.equal(shouldBypassServiceWorker('GET', '/api/v1/sessions'), true);
  assert.equal(shouldBypassServiceWorker('POST', '/submit'), true);
  assert.equal(shouldBypassServiceWorker('GET', '/assets/app.js'), false);

  const sourceSw = readFileSync('apps/web/public/sw.js', 'utf8');
  assertAllSwFetchListenersBypass(sourceSw, 'apps/web/public/sw.js');
});

test('apps/desktop uses OS keyring storage and never enables Service Worker', () => {
  const desktop = bootstrapDesktopApp();
  assert.equal(desktop.target, 'desktop');
  assert.equal(desktop.storageMode, 'os-keyring');
  assert.equal(desktop.supportsServiceWorker, false);
  assert.equal(desktop.protocolVersion, PROTOCOL_VERSION);
});
