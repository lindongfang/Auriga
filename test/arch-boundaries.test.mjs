import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { relative, resolve } from 'node:path';

import {
  containsForbiddenHttpUsage,
  containsUnsafeUsage,
  isWebAppManifestJson,
  parseCargoDependencies,
  runArchitectureCheck,
  validateCargoMetadataDependencies,
  validateCrateDependencies,
  validateDesktopNoPwa,
  validateForbidUnsafeTargets,
  validateNoRawNavigatorLocks,
  validateServiceWorkerBehavior,
  validateWebNoTauriBoundary,
} from '../scripts/arch-check.mjs';
import {
  findMissingWorkspaceTsconfigReferences,
  validateNpmWorkspaceLock,
} from '../scripts/dependency-check.mjs';
import { discoverNodeTests } from '../scripts/test.mjs';

test('crate dependency guard catches Windows target deps, non-prefixed internal crates, and unconfigured members', () => {
  const deps = parseCargoDependencies(`
[package]
name = "auriga-protocol"

[target.'cfg(windows)'.dependencies]
plat = { package = "auriga-platform", path = "../auriga-platform" }
axum = "0.8"
`);
  const tomlViolations = validateCrateDependencies('auriga-protocol', deps, {
    allowedInternal: [],
    forbiddenCrates: ['axum', 'rusqlite'],
  });
  assert.equal(tomlViolations.length, 2);

  // 非 auriga- 前缀的内部 workspace 成员也必须被 Cargo 成员 ID 精准识别，且未配置策略的新成员必报错
  const metaViolations = validateCargoMetadataDependencies(
    {
      workspace_members: ['auriga-protocol#0.1.0', 'control-types#0.1.0'],
      packages: [
        {
          id: 'auriga-protocol#0.1.0',
          name: 'auriga-protocol',
          dependencies: [
            { name: 'control-types', target: 'cfg(windows)', kind: null },
          ],
        },
        {
          id: 'control-types#0.1.0',
          name: 'control-types',
          dependencies: [],
        },
      ],
      resolve: {
        nodes: [
          {
            id: 'auriga-protocol#0.1.0',
            deps: [{ name: 'control_types', pkg: 'control-types#0.1.0' }],
          },
          { id: 'control-types#0.1.0', deps: [] },
        ],
      },
    },
    {
      'auriga-protocol': { allowedInternal: [], forbiddenCrates: ['axum'] },
    }
  );
  assert.equal(metaViolations.length, 2);
  assert.ok(metaViolations.some((v) => v.includes('disallowed internal dependency "control-types"')));
  assert.ok(metaViolations.some((v) => v.includes('unconfigured Rust workspace member "control-types"')));
});

test('unsafe and non-gateway HTTP guards ignore comments/strings and catch real usages', () => {
  assert.equal(
    containsUnsafeUsage('#![forbid(unsafe_code)]\n// 注释中的 unsafe 不应误报\npub fn ok() {}'),
    false
  );
  assert.equal(
    containsUnsafeUsage(
      '#![forbid(unsafe_code)]\npub fn bad() { unsafe { std::hint::unreachable_unchecked() } }'
    ),
    true
  );

  // 注释或字符串中的 axum::Router 不应误报，真实引用必须拦截
  assert.equal(
    containsForbiddenHttpUsage('// Keep axum::Router in the gateway module.\npub const NOTE: &str = "axum::Router";\n'),
    false
  );
  assert.equal(containsForbiddenHttpUsage('use axum::Router;\n'), true);
  assert.equal(containsForbiddenHttpUsage('pub fn x() { let _ = tower_http::trace::TraceLayer::new(); }\n'), true);

  const targetViolations = validateForbidUnsafeTargets([
    {
      crateName: 'auriga-node',
      targetName: 'review_probe',
      kind: ['bin'],
      srcPath: 'crates/auriga-node/src/bin/review_probe.rs',
      content: 'fn main() {}\n',
    },
    {
      crateName: 'auriga-platform',
      targetName: 'auriga-platform',
      kind: ['lib'],
      srcPath: 'crates/auriga-platform/src/lib.rs',
      content: 'pub fn ok() {}\n',
    },
  ]);
  assert.equal(targetViolations.length, 1);
  assert.match(targetViolations[0] ?? '', /review_probe\.rs/);
});

test('web, multi-listener SW, desktop manifest content, and AST navigator.locks guards work accurately', () => {
  const cleanComments = validateWebNoTauriBoundary('apps/web', {}, [
    { path: 'apps/web/src/index.ts', content: '/** 严禁依赖 @tauri-apps/* */\nexport const ok = true;\n' },
  ]);
  assert.deepEqual(cleanComments, []);

  const tauriViolations = validateWebNoTauriBoundary(
    'apps/web',
    { dependencies: { '@tauri-apps/api': '2.0.0' } },
    [{ path: 'apps/web/src/index.ts', content: 'import { invoke } from "@tauri-apps/api/core";' }]
  );
  assert.equal(tauriViolations.length, 2);

  // 真实 SW 通过；前置恶意监听器 + 原安全监听器（多监听器）必须被拦截
  const realSw = readFileSync('apps/web/public/sw.js', 'utf8');
  assert.deepEqual(validateServiceWorkerBehavior(realSw), []);
  const multiListenerBrokenSw =
    "self.addEventListener('fetch', (event) => { if (event.request.method === 'GET') event.respondWith(new Response('asset')); });\n" +
    realSw;
  const multiSwViolations = validateServiceWorkerBehavior(multiListenerBrokenSw);
  assert.ok(multiSwViolations.some((v) => v.includes('listener #1') && v.includes('/api/v1/sessions')));

  // 桌面 PWA 判定：拦截改名 app.json（真 Web App Manifest）与 HTML <link rel="manifest">，放行普通 asset-manifest.json
  const webManifestPayload = readFileSync('apps/web/public/manifest.webmanifest', 'utf8');
  assert.equal(isWebAppManifestJson(webManifestPayload), true);
  assert.equal(isWebAppManifestJson('{"files":{"main.js":"main.hash.js"}}'), false);

  const desktopViolations = validateDesktopNoPwa([
    { relPath: 'apps/desktop/public/app.json', content: webManifestPayload },
    { relPath: 'apps/desktop/public/asset-manifest.json', content: '{"files":{"main.js":"main.hash.js"}}' },
    {
      relPath: 'apps/desktop/public/index.html',
      content: '<head><link rel="manifest" href="./app.json" /></head>',
    },
  ]);
  assert.equal(desktopViolations.length, 2);
  assert.ok(desktopViolations.every((v) => !v.includes('asset-manifest.json')));

  // AST 级 navigator.locks 检查：覆盖跨行、括号断言、下标与解构，且注释/字符串不误报
  const lockViolations = validateNoRawNavigatorLocks([
    {
      relPath: 'apps/web/src/multiline.ts',
      content: 'export function run() { return navigator\n  .locks.request("k", () => 1); }',
    },
    {
      relPath: 'apps/web/src/cast.ts',
      content: 'export function run() { return (navigator as any)\n  .locks.request("k", () => 1); }',
    },
    {
      relPath: 'apps/web/src/index-access.ts',
      content: 'export function run() { return globalThis.navigator["locks"]; }',
    },
    {
      relPath: 'packages/auriga-ui/src/destruct.ts',
      content: 'export function run() { const {\n  locks\n} = window.navigator; return locks; }',
    },
    {
      relPath: 'apps/web/public/refresh.js',
      content: 'navigator.locks.request("refresh", () => true);\n',
    },
    {
      relPath: 'apps/web/src/safe-comment.ts',
      content: '// navigator.locks should not trigger in comments\nexport const doc = "navigator.locks";\n',
    },
  ]);
  assert.equal(lockViolations.length, 5);
  assert.ok(lockViolations.some((v) => v.includes('apps/web/public/refresh.js')));
  assert.ok(lockViolations.every((v) => !v.includes('safe-comment.ts')));
});

test('workspace lock validator checks version/peerDependencies and test discovery checks test/ root accurately', async () => {
  const lockErrors = validateNpmWorkspaceLock(
    { name: 'auriga', version: '0.1.0', devDependencies: {} },
    {
      lockfileVersion: 3,
      packages: {
        '': { name: 'auriga', version: '0.1.0', devDependencies: {} },
        'apps/web': { name: '@auriga/web', version: '0.1.0', dependencies: {} },
        'packages/auriga-ui': { name: '@auriga/ui', version: '0.1.0', dependencies: {} },
      },
    },
    [
      { dir: 'apps/web', manifest: { name: '@auriga/web', version: '0.1.1', dependencies: {} } },
      {
        dir: 'packages/auriga-ui',
        manifest: {
          name: '@auriga/ui',
          version: '0.1.0',
          dependencies: {},
          peerDependencies: { typescript: '^5.9.3' },
        },
      },
    ]
  );
  assert.equal(lockErrors.length, 2);
  assert.ok(lockErrors.some((e) => e.includes('0.1.1')));
  assert.ok(lockErrors.some((e) => e.includes('peerDependencies')));

  // npm lockfile v3 为与目录同名的非作用域包省略 name 时，结合 workspace link 应通过；指向错误目录须拒绝
  const omittedNamePass = validateNpmWorkspaceLock(
    { name: 'auriga', version: '0.1.0', devDependencies: {} },
    {
      lockfileVersion: 3,
      packages: {
        '': { name: 'auriga', version: '0.1.0', devDependencies: {} },
        'packages/auriga-review': { version: '1.0.0' },
        'node_modules/auriga-review': { resolved: 'packages/auriga-review', link: true },
      },
    },
    [{ dir: 'packages/auriga-review', manifest: { name: 'auriga-review', version: '1.0.0' } }]
  );
  assert.deepEqual(omittedNamePass, []);

  const omittedNameBadLink = validateNpmWorkspaceLock(
    { name: 'auriga', version: '0.1.0', devDependencies: {} },
    {
      lockfileVersion: 3,
      packages: {
        '': { name: 'auriga', version: '0.1.0', devDependencies: {} },
        'packages/auriga-review': { version: '1.0.0' },
        'node_modules/auriga-review': { resolved: 'packages/other-dir', link: true },
      },
    },
    [{ dir: 'packages/auriga-review', manifest: { name: 'auriga-review', version: '1.0.0' } }]
  );
  assert.equal(omittedNameBadLink.length, 1);

  // tsconfig references 应同时接受目录路径和直接指向 tsconfig.json 的配置文件路径
  const rootDir = resolve('.');
  const refOk = findMissingWorkspaceTsconfigReferences(
    rootDir,
    ['apps/web', 'apps/desktop'],
    { references: [{ path: './apps/web/tsconfig.json' }, { path: './apps/desktop' }] },
    () => true
  );
  assert.deepEqual(refOk, []);
  const refMissing = findMissingWorkspaceTsconfigReferences(
    rootDir,
    ['apps/web', 'packages/auriga-review'],
    { references: [{ path: './apps/web/tsconfig.json' }] },
    () => true
  );
  assert.equal(refMissing.length, 1);
  assert.match(refMissing[0] ?? '', /packages\/auriga-review/);

  const discovered = await discoverNodeTests('test');
  const normalized = discovered.map((p) => relative(rootDir, resolve(p)).replace(/\\/g, '/'));
  assert.ok(normalized.includes('test/frontend-foundation.test.mjs'));
  assert.ok(normalized.includes('test/arch-boundaries.test.mjs'));
  // 按根目录与测试后缀断言，确保不误伤未来类似 test/scripts/format.test.mjs 的嵌套测试文件
  assert.ok(
    normalized.every((rel) => rel.startsWith('test/') && /\.test\.(?:mjs|js)$/.test(rel)),
    `unexpected discovered test path: ${normalized.join(', ')}`
  );
});

test('current repository passes full architecture boundary check', async () => {
  const result = await runArchitectureCheck(process.cwd());
  assert.deepEqual(result.violations, []);
  assert.ok(result.checkedMarkdownFiles >= 36);
  assert.ok(result.checkedLocalLinks >= 150);
});
