import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';

import {
  PROTOCOL_VERSION,
  buildNodeApiUrl,
  createNodeQueryKey,
  createNodeScope,
  selectTokenRefreshStrategy,
  withTokenRefreshLock,
} from '../packages/auriga-client/dist/index.js';
import {
  STAGE1_WORKSPACE_SECTIONS,
  buildHarnessUiRenderPlan,
  createStage1WorkbenchRegistry,
} from '../packages/auriga-ui/dist/index.js';
import {
  PLUGIN_SPI_VERSION,
  StrictLfFrameDecoder,
  describePiHostHandshake,
} from '../crates/plugins/auriga-plugin-pi/host/auriga-pi-host.mjs';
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
  /** @type {any} */
  const swGlobal = {
    URL,
    Response,
    onfetch: null,
    fetch: () => Promise.resolve(new Response('')),
    caches: {
      open: () =>
        Promise.resolve({
          match: () => Promise.resolve(undefined),
          put: () => Promise.resolve(),
        }),
      match: () => Promise.resolve(undefined),
    },
    /**
     * @param {string} type
     * @param {(event: any) => void} cb
     */
    addEventListener(type, cb) {
      if (type === 'fetch') fetchListeners.push(cb);
    },
  };
  swGlobal.self = swGlobal;
  swGlobal.globalThis = swGlobal;
  runInNewContext(swSource, swGlobal);
  if (typeof swGlobal.onfetch === 'function') {
    fetchListeners.push(swGlobal.onfetch);
  }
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

test('node scopes, data-driven harness UI plan, stage-1 workbench registry, and Pi private host LF framing work', () => {
  // 审查 #3 回归：构造 NodeScope 必须冻结端点快照，复用并篡改同一可变配置对象绝不污染旧作用域
  const mutableEndpoint = {
    nodeId: 'node-a',
    baseUrl: 'https://node-a.ts.net',
    displayName: 'Node A',
  };
  const scopeA = createNodeScope(mutableEndpoint);
  scopeA.cursor = { nodeBootId: 'boot-a', nodeSequence: 45 };
  mutableEndpoint.nodeId = 'node-b';
  mutableEndpoint.baseUrl = 'https://node-b.ts.net';
  mutableEndpoint.displayName = 'Node B';
  const scopeB = createNodeScope(mutableEndpoint);

  assert.equal(Object.isFrozen(scopeA.endpoint), true);
  assert.equal(scopeA.endpoint.nodeId, 'node-a');
  assert.equal(scopeA.endpoint.baseUrl, 'https://node-a.ts.net');
  assert.equal(scopeB.endpoint.nodeId, 'node-b');
  assert.equal(scopeB.endpoint.baseUrl, 'https://node-b.ts.net');
  assert.notEqual(scopeA.refreshLockName, scopeB.refreshLockName);
  assert.deepEqual(createNodeQueryKey('node-a', 'sessions', 's1'), [
    'auriga',
    'node',
    'node-a',
    'sessions',
    's1',
  ]);

  // F9 + 审查 #5/#6 回归：严格按 Rust 三环嵌套结构验证拆分后的 StandardSlots、inputSchema 与布尔 features
  const uiPlan = buildHarnessUiRenderPlan({
    driverId: 'plugin.custom.demo',
    displayName: 'Demo Agent',
    runtimeTopology: 'node_managed_shared_host',
    core: {
      resume: { state: 'supported' },
      fork: { state: 'unsupported' },
      steer: { state: 'supported' },
      followUp: { state: 'supported' },
      interrupt: { state: 'supported' },
      nativeHistoryWatch: { state: 'degraded', reason: '按需监听' },
      concurrentMultiWriter: { state: 'unsupported' },
      securityPosture: {
        isolationLevel: 'unisolated',
        approvalMediation: 'unsupported',
        securityNotes: ['直接以本机账户权限运行'],
      },
    },
    standardSlots: {
      skills: true,
      attachments: true,
      models: true,
      nativeApprovals: false,
      extensionUi: true,
      nativeSessions: true,
    },
    openExtensions: {
      configSchema: [
        { key: 'sticky', clearable: false, scope: 'session_create' },
        { key: 'thinkingLevel', clearable: true, scope: 'next_turn' },
      ],
      actions: [
        {
          kind: 'structured',
          actionId: 'review/start',
          title: '启动评审',
          inputSchema: { type: 'object', properties: { target: { type: 'string' } } },
          risk: 'read_only',
        },
        { kind: 'slash_command', command: '/help' },
      ],
      features: { 'codex.plan_stream': true, 'demo.max_depth': 4 },
    },
  });
  assert.equal(uiPlan.showUnisolatedWarning, true);
  assert.equal(uiPlan.supportsSteer, true);
  assert.equal(uiPlan.supportsConcurrentMultiWriter, false);
  assert.equal(uiPlan.showNativeApprovalControls, false);
  assert.equal(uiPlan.showExtensionUiSlot, true);
  assert.deepEqual(uiPlan.clearableConfigKeys, ['thinkingLevel']);
  assert.equal(uiPlan.structuredActionCount, 1);
  assert.equal(uiPlan.slashCommandCount, 1);
  assert.deepEqual(uiPlan.featureKeys, ['codex.plan_stream', 'demo.max_depth']);

  const registry = createStage1WorkbenchRegistry();
  assert.deepEqual(
    registry.listSections().map((s) => s.id),
    ['nodes', 'sessions', 'approvals', 'workspace']
  );

  // F2 回归：Node 侧 StrictLfFrameDecoder 覆盖 U+2028/U+2029、CRLF 精确上限、防尾段走私、同块前置保留与致命 UTF-8
  assert.equal(describePiHostHandshake().spiVersion, PLUGIN_SPI_VERSION);
  const unicodeDecoder = new StrictLfFrameDecoder(1024);
  const unicodeResults = unicodeDecoder.pushChunk(
    Buffer.from('{"line":"x\u2028y\u2029z"}\n{"ok":true}\r\n', 'utf8')
  );
  assert.deepEqual(
    unicodeResults.map((r) => (r.ok ? r.frame : null)),
    ['{"line":"x\u2028y\u2029z"}', '{"ok":true}']
  );

  const crlfDecoder = new StrictLfFrameDecoder(8);
  const crlfRes = crlfDecoder.pushChunk(Buffer.from('12345678\r\n', 'utf8'));
  assert.equal(crlfRes.length, 1);
  assert.equal(crlfRes[0]?.ok, true);
  if (crlfRes[0]?.ok) assert.equal(crlfRes[0].frame, '12345678');

  const smuggleDecoder = new StrictLfFrameDecoder(8);
  const s1 = smuggleDecoder.pushChunk(Buffer.from('123456789', 'utf8'));
  assert.equal(s1.length, 1);
  assert.equal(s1[0]?.ok, false);
  const s2 = smuggleDecoder.pushChunk(Buffer.from('{"ok":1}\n{"r":2}\n', 'utf8'));
  assert.equal(s2.length, 1);
  assert.equal(s2[0]?.ok, true);
  if (s2[0]?.ok) assert.equal(s2[0].frame, '{"r":2}');

  const oversizedBatch = new StrictLfFrameDecoder(8).pushChunk(
    Buffer.from('{"a":1}\n123456789\n{"b":2}\n', 'utf8')
  );
  assert.equal(oversizedBatch.length, 3);
  assert.equal(oversizedBatch[0]?.ok, true);
  if (oversizedBatch[0]?.ok) assert.equal(oversizedBatch[0].frame, '{"a":1}');
  assert.equal(oversizedBatch[1]?.ok, false);
  assert.equal(oversizedBatch[2]?.ok, true);
  if (oversizedBatch[2]?.ok) assert.equal(oversizedBatch[2].frame, '{"b":2}');

  const batchDecoder = new StrictLfFrameDecoder(64);
  const mixedChunk = Buffer.concat([
    Buffer.from('{"a":1}\n', 'utf8'),
    Buffer.from([0xff, 0xfe, 0x0a]),
    Buffer.from('{"c":3}\n', 'utf8'),
  ]);
  const batchRes = batchDecoder.pushChunk(mixedChunk);
  assert.equal(batchRes.length, 3);
  assert.equal(batchRes[0]?.ok, true);
  if (batchRes[0]?.ok) assert.equal(batchRes[0].frame, '{"a":1}');
  assert.equal(batchRes[1]?.ok, false);
  assert.equal(batchRes[2]?.ok, true);
  if (batchRes[2]?.ok) assert.equal(batchRes[2].frame, '{"c":3}');

  // R2-F3 回归：UTF-8 BOM (0xEF 0xBB 0xBF) 原样保留，与 Rust String::from_utf8 严格一致
  const bomDecoder = new StrictLfFrameDecoder(64);
  const bomRes = bomDecoder.pushChunk(Buffer.from([0xef, 0xbb, 0xbf, 0x7b, 0x7d, 0x0a]));
  assert.equal(bomRes.length, 1);
  assert.equal(bomRes[0]?.ok, true);
  if (bomRes[0]?.ok) assert.equal(bomRes[0].frame, '\uFEFF{}');

  // R4-F3 回归：构造函数拒绝 NaN、负数、非整数 maxFrameBytes，与 Rust usize 防 OOM 语义等价
  assert.throws(() => new StrictLfFrameDecoder(Number.NaN), RangeError);
  assert.throws(() => new StrictLfFrameDecoder(-1), RangeError);
  assert.throws(() => new StrictLfFrameDecoder(Number.POSITIVE_INFINITY), RangeError);
  assert.throws(() => new StrictLfFrameDecoder(1.5), RangeError);
});
