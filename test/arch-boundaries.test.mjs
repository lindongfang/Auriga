import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, relative, resolve } from 'node:path';

import {
  containsForbiddenHttpUsage,
  containsForbiddenRusqliteUsage,
  containsUnsafeUsage,
  extractExportedTsConstString,
  extractInlineScriptsFromHtml,
  extractNodeRenamedCrateAliases,
  extractRustPubConstStr,
  isWebAppManifestJson,
  parseCargoDependencies,
  runArchitectureCheck,
  validateCargoMetadataDependencies,
  validateCrateDependencies,
  validateDesktopNoPwa,
  validateForbidUnsafeTargets,
  validateHarnessSafetyAndCacheGuards,
  validateNodeInternalLayering,
  validateNoFrontendBrandHardcoding,
  validateNoPrematureStage23Shells,
  validateNoRawNavigatorLocks,
  validateServiceWorkerBehavior,
  validateWebNoTauriBoundary,
} from '../scripts/arch-check.mjs';
import {
  findMissingWorkspaceTsconfigReferences,
  validateNpmWorkspaceLock,
} from '../scripts/dependency-check.mjs';
import { checkJsxSyntax } from '../scripts/lint.mjs';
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
  // 按根目录与测试后缀断言（与 scripts/test.mjs 支持 .mjs/.js/.cjs 忽略大小写保持一致，审查 #9 修复）
  assert.ok(
    normalized.every((rel) => rel.startsWith('test/') && /\.test\.(?:mjs|js|cjs)$/i.test(rel)),
    `unexpected discovered test path: ${normalized.join(', ')}`
  );
});

test('node internal layering, harness safety guards, and frontend zero-brand AST guard catch violations', () => {
  const layeringViolations = validateNodeInternalLayering([
    {
      relPath: 'crates/auriga-node/src/kernel/session/mod.rs',
      content:
        'use crate::domains::direct::DirectChatDomain;\nuse rusqlite::Connection;\nuse auriga_plugin_codex::CodexPlugin;\npub fn bad() { let _ = "builtin.pi"; }\n',
    },
    {
      relPath: 'crates/auriga-node/src/domains/direct/mod.rs',
      content: 'use crate::gateway::GatewayConfig;\nuse axum::Router;\n',
    },
    {
      relPath: 'crates/auriga-node/src/bootstrap/plugins.rs',
      content: 'use auriga_plugin_codex::CodexPlugin;\npub fn ok() { let _ = CodexPlugin::new(); }\n',
    },
  ]);
  assert.ok(layeringViolations.some((v) => v.includes('must not depend on domains')));
  assert.ok(layeringViolations.some((v) => v.includes('rusqlite usage is restricted')));
  assert.ok(layeringViolations.some((v) => v.includes('concrete builtin plugin crate imports')));
  assert.ok(layeringViolations.some((v) => v.includes('hardcoded builtin driver branching')));
  assert.ok(layeringViolations.some((v) => v.includes('domain modules must not depend on gateway')));
  assert.ok(layeringViolations.some((v) => v.includes('HTTP framework usage is restricted')));
  assert.ok(
    layeringViolations.every((v) => !v.startsWith('crates/auriga-node/src/bootstrap/plugins.rs:'))
  );

  // 分组导入正则不得跨分号误报后续合法局部变量名
  const noCrossStmtFalsePositive = validateNodeInternalLayering([
    {
      relPath: 'crates/auriga-node/src/kernel/session/mod.rs',
      content: 'use crate::{kernel::store, kernel::events};\npub fn ok(domains: usize) -> usize { domains }\n',
    },
  ]);
  assert.deepEqual(noCrossStmtFalsePositive, []);

  const harnessViolations = validateHarnessSafetyAndCacheGuards(
    [{ relPath: 'crates/auriga-plugin-spi/src/lib.rs', content: 'pub struct TurnInput { pub system_prompt: String }\n' }],
    [{ relPath: 'crates/plugins/auriga-plugin-pi/src/lib.rs', content: 'pub fn bad() { let _ = switch_session(); }\n' }],
    [{ relPath: 'crates/plugins/auriga-plugin-pi/host/auriga-pi-host.mjs', content: "import x from '@auriga/ui';\n" }]
  );
  assert.equal(harnessViolations.length, 3);

  const brandViolations = validateNoFrontendBrandHardcoding([
    {
      relPath: 'packages/auriga-ui/src/bad.ts',
      content: "export function isCodex(id: string) { return id === 'builtin.codex'; }\n",
    },
    {
      relPath: 'apps/web/src/bad-import.ts',
      content: "import { PLUGIN_SPI_VERSION } from '../../../crates/plugins/auriga-plugin-pi/host/auriga-pi-host.mjs';\n",
    },
    {
      relPath: 'packages/auriga-ui/src/ok.ts',
      content: '// builtin.codex in comment must not trigger\nexport const ok = true;\n',
    },
  ]);
  assert.equal(brandViolations.length, 2);
  assert.ok(brandViolations.every((v) => !v.includes('ok.ts')));
});

test('F10-F18 adversarial gate bypass regressions are all blocked accurately', () => {
  // F10: 注释中的 `#[cfg(test)]` 及中间 test 函数之后紧跟的生产代码均不得被致盲
  const cfgCommentBypass = validateNodeInternalLayering([
    {
      relPath: 'crates/auriga-node/src/kernel/session/mod.rs',
      content: [
        '// #[cfg(test)] 注释不应吞掉下文',
        '#[cfg(test)] fn helper() { let _ = "builtin.codex"; }',
        'use crate::domains::direct::DirectChatDomain;',
        'pub fn leak() { let _ = "builtin.codex"; }',
      ].join('\n'),
    },
  ]);
  assert.ok(cfgCommentBypass.some((v) => v.includes('must not depend on domains')));
  assert.ok(cfgCommentBypass.some((v) => v.includes('hardcoded builtin driver branching')));

  // F11: URL `//` 与 `"/*"`..`"*/"` 字符串字面量不再吞噬同行或跨行违规代码
  assert.equal(
    containsUnsafeUsage('pub fn bad() { let _ = "https://a.invalid"; unsafe { core::hint::unreachable_unchecked() } }'),
    true
  );
  assert.equal(
    containsForbiddenHttpUsage('pub fn bad() { let _ = "https://a.invalid"; let _ = axum::Router::new(); }'),
    true
  );
  assert.equal(
    containsForbiddenRusqliteUsage('const A: &str = "/*";\nuse rusqlite::Connection;\nconst B: &str = "*/";\n'),
    true
  );

  // F12: super::、分组 use、空格路径、gateway -> bootstrap、use :: / extern crate 与 auriga-harness 零品牌
  assert.equal(containsForbiddenRusqliteUsage('use ::rusqlite;\n'), true);
  assert.equal(containsForbiddenRusqliteUsage('extern crate rusqlite as db;\n'), true);
  assert.equal(containsForbiddenHttpUsage('use ::axum;\n'), true);
  assert.equal(containsForbiddenHttpUsage('extern crate axum as http_fw;\n'), true);

  const f12Violations = validateNodeInternalLayering(
    [
      {
        relPath: 'crates/auriga-node/src/kernel/session/mod.rs',
        content: 'use super::super::domains::direct::DirectChatDomain;\n',
      },
      {
        relPath: 'crates/auriga-node/src/kernel/events/mod.rs',
        content: 'use crate::{domains::direct::DirectChatDomain};\n',
      },
      {
        relPath: 'crates/auriga-node/src/domains/direct/mod.rs',
        content: 'pub fn x() { let _ = crate :: bootstrap :: assemble_default_node("b"); }\n',
      },
      {
        relPath: 'crates/auriga-node/src/gateway/mod.rs',
        content: 'use crate::bootstrap::assemble_default_node;\n',
      },
    ],
    [
      {
        relPath: 'crates/auriga-harness/src/lib.rs',
        content: 'pub fn brand(id: &str) -> bool { id == "builtin.codex" }\n',
      },
    ]
  );
  assert.equal(f12Violations.length, 5);
  assert.ok(f12Violations.some((v) => v.includes('gateway modules must not depend on bootstrap')));
  assert.ok(f12Violations.some((v) => v.includes('auriga-harness must remain brand-agnostic')));

  // F13: Rust 字符串中的 "switch_session" 与 JS Pi SDK 驼峰 switchSession 均被拦截
  const f13Violations = validateHarnessSafetyAndCacheGuards(
    [
      {
        relPath: 'crates/auriga-plugin-spi/src/lib.rs',
        content: '// #[cfg(test)]\npub struct OpenSessionSpec { pub system_prompt: String }\n',
      },
    ],
    [
      {
        relPath: 'crates/plugins/auriga-plugin-pi/src/lib.rs',
        content: 'pub const CMD: &str = r#"{"type":"switch_session"}"#;\n',
      },
      {
        relPath: 'crates/plugins/auriga-plugin-pi/host/auriga-pi-host.mjs',
        content: 'export function bad(session, p) { return session.switchSession(p); }\n',
      },
    ],
    []
  );
  assert.equal(f13Violations.length, 3);

  // F14: 阶段 1 单文件空壳（collaboration.rs / workflows.ts）同样被拦截
  const tmpStageRoot = mkdtempSync(join(tmpdir(), 'auriga-stage23-'));
  try {
    mkdirSync(join(tmpStageRoot, 'crates/auriga-node/src/domains'), { recursive: true });
    mkdirSync(join(tmpStageRoot, 'packages/auriga-ui/src/features'), { recursive: true });
    writeFileSync(join(tmpStageRoot, 'crates/auriga-node/src/domains/collaboration.rs'), 'pub fn x() {}\n');
    writeFileSync(join(tmpStageRoot, 'packages/auriga-ui/src/features/workflows.ts'), 'export const w = 1;\n');
    const stageViolations = validateNoPrematureStage23Shells(tmpStageRoot, 1);
    assert.equal(stageViolations.length, 2);
  } finally {
    rmSync(tmpStageRoot, { recursive: true, force: true });
  }

  // F15: 前端动态 import() 与 Pi 宿主相对路径导入前端产物均被拦截
  const f15Frontend = validateNoFrontendBrandHardcoding([
    {
      relPath: 'packages/auriga-client/src/dyn.ts',
      content: "export const load = () => import('../../../crates/plugins/auriga-plugin-pi/host/auriga-pi-host.mjs');\n",
    },
  ]);
  assert.equal(f15Frontend.length, 1);

  const f15PiHost = validateHarnessSafetyAndCacheGuards(
    [],
    [],
    [
      {
        relPath: 'crates/plugins/auriga-plugin-pi/host/auriga-pi-host.mjs',
        content: "import { PROTOCOL_VERSION } from '../../../../packages/auriga-client/dist/index.js';\nexport const v = PROTOCOL_VERSION;\n",
      },
    ]
  );
  assert.equal(f15PiHost.length, 1);

  // F16: 嵌套解构、白名单内非空断言/两步绕过与 HTML 内联 <script> 均被拦截
  const inlineScripts = extractInlineScriptsFromHtml(
    'apps/web/public/index.html',
    '<html><body><script>navigator.locks.request("k", () => 1);</script></body></html>'
  );
  assert.equal(inlineScripts.length, 1);
  const f16Locks = validateNoRawNavigatorLocks([
    {
      relPath: 'apps/web/src/nested.ts',
      content: 'export function run() { const { navigator: { locks } } = globalThis; return locks; }\n',
    },
    {
      relPath: 'packages/auriga-client/src/auth/refresh-lock.ts',
      content: 'export function bad1(runtime: any) { return runtime.navigator!.locks; }\n',
    },
    {
      relPath: 'packages/auriga-client/src/auth/refresh-lock.ts',
      content: 'export function bad2() { const l = navigator.locks; return l.request("k", () => 1); }\n',
    },
    ...inlineScripts,
  ]);
  assert.equal(f16Locks.length, 4);

  // F17: 版本提取免疫注释伪造并同时支持单双引号
  assert.equal(
    extractExportedTsConstString(
      'crates/plugins/auriga-plugin-pi/host/auriga-pi-host.mjs',
      "// PLUGIN_SPI_VERSION = '1.0'\nexport const PLUGIN_SPI_VERSION = \"2.0\";\n",
      'PLUGIN_SPI_VERSION'
    ),
    '2.0'
  );
  assert.equal(
    extractRustPubConstStr(
      '// pub const PLUGIN_SPI_VERSION: &str = "1.0";\npub const PLUGIN_SPI_VERSION: &str = "2.0";\n',
      'PLUGIN_SPI_VERSION'
    ),
    '2.0'
  );

  // F18: tsconfig.scripts.json 同时覆盖 Pi 私有宿主的 .mjs 与 .js
  const scriptsTsconfig = JSON.parse(readFileSync('tsconfig.scripts.json', 'utf8'));
  assert.ok(scriptsTsconfig.include.includes('crates/plugins/auriga-plugin-pi/host/**/*.mjs'));
  assert.ok(scriptsTsconfig.include.includes('crates/plugins/auriga-plugin-pi/host/**/*.js'));
});

test('R2-F4 to R2-F12 second-order gate bypass regressions are all blocked accurately', () => {
  // R2-F4: 结构体字段/无尾随逗号字段/元组元素/枚举变体上的 #[cfg(test)] 不得跨过 , 或 } 吞噬生产代码，
  // 同时带泛型/where 逗号的 #[cfg(test)] fn helper<T, U>() 不会误报
  const r2f4Violations = validateNodeInternalLayering([
    {
      relPath: 'crates/auriga-node/src/kernel/session/mod.rs',
      content: [
        'pub struct S {',
        '    #[cfg(test)] _f: bool,',
        '    pub prod: crate::domains::direct::DirectChatDomain,',
        '}',
      ].join('\n'),
    },
    {
      relPath: 'crates/auriga-node/src/kernel/events/mod.rs',
      content: [
        'pub struct S2 {',
        '    #[cfg(test)] _tail: bool',
        '}',
        'use crate::gateway::GatewayConfig;',
      ].join('\n'),
    },
    {
      relPath: 'crates/auriga-node/src/kernel/runtime/mod.rs',
      content: 'pub struct Tuple(#[cfg(test)] bool, crate::bootstrap::NodeRuntime);\n',
    },
  ]);
  assert.equal(r2f4Violations.length, 3);

  const r2f4GenericTestOk = validateNodeInternalLayering([
    {
      relPath: 'crates/auriga-node/src/kernel/session/mod.rs',
      content: [
        '#[cfg(test)]',
        'fn helper<T, U>(_a: T, _b: U) where T: Clone, U: Copy {',
        '    let _ = crate::domains::direct::DirectChatDomain;',
        '}',
        'pub fn clean() {}',
      ].join('\n'),
    },
  ]);
  assert.deepEqual(r2f4GenericTestOk, []);

  // R2-F5: 转义字符字面量 `'\''`/`b'\''` 与非 BMP 字符 `'🦀'` 不得致盲后续词法边界
  assert.equal(
    containsUnsafeUsage(
      'pub fn a() { let _ = \'\\\'\'; let _ = b\'\\\'\'; let _ = "ok"; unsafe { core::hint::unreachable_unchecked() } }'
    ),
    true
  );
  assert.equal(
    containsForbiddenRusqliteUsage(
      'pub fn a() { let _ = \'🦀\'; let _ = "/*"; }\nuse rusqlite::Connection;\nconst B: &str = "*/";\n'
    ),
    true
  );
  assert.equal(
    containsUnsafeUsage('pub fn ok<\'a>(x: &\'a str) -> char { let _ = \'🦀\'; \'\\\'\' }\n'),
    false
  );

  // R2-F6: 嵌套花括号 use 分组、r# 原始标识符、use ::{rusqlite}、extern crate self as alias 与 use super::super as root
  assert.equal(containsForbiddenRusqliteUsage('use ::{rusqlite};\n'), true);
  assert.equal(containsForbiddenRusqliteUsage('use ::{r#rusqlite as db};\n'), true);
  assert.equal(containsForbiddenHttpUsage('use r#axum::Router;\n'), true);

  const r2f6Violations = validateNodeInternalLayering([
    {
      relPath: 'crates/auriga-node/src/kernel/session/mod.rs',
      content: 'use crate::{kernel::{store, events}, domains::direct::DirectChatDomain};\n',
    },
    {
      relPath: 'crates/auriga-node/src/kernel/events/mod.rs',
      content: 'use crate::r#domains::direct::DirectChatDomain;\n',
    },
    {
      relPath: 'crates/auriga-node/src/kernel/runtime/mod.rs',
      content: 'extern crate self as root;\npub fn x() { let _ = root::gateway::GatewayConfig; }\n',
    },
    {
      relPath: 'crates/auriga-node/src/kernel/approval/mod.rs',
      content: 'use super::super as root;\nuse root::bootstrap::assemble_default_node;\n',
    },
  ]);
  assert.equal(r2f6Violations.length, 4);

  // R2-F7: 白名单放行 ?.locks.request(...) 与 (?.locks)!.request(...) 漏洞修复；
  // 非白名单补齐函数参数解构、IIFE、for-of 解构与计算属性 ['locks']
  const r2f7Violations = validateNoRawNavigatorLocks([
    {
      relPath: 'packages/auriga-client/src/auth/refresh-lock.ts',
      content: 'export function bad1(runtime: any) { return runtime.navigator?.locks.request("k", () => 1); }\n',
    },
    {
      relPath: 'packages/auriga-client/src/auth/refresh-lock.ts',
      content: 'export function bad2(runtime: any) { return (runtime.navigator?.locks)!.request("k", () => 1); }\n',
    },
    {
      relPath: 'apps/web/src/param-destruct.ts',
      content: 'export function bad3({ locks } = navigator) { return locks; }\n',
    },
    {
      relPath: 'apps/web/src/iife-destruct.ts',
      content: 'export const bad4 = (({ locks }) => locks)(navigator);\n',
    },
    {
      relPath: 'apps/web/src/forof-destruct.ts',
      content: 'export function bad5() { for (const { locks } of [navigator]) return locks; }\n',
    },
    {
      relPath: 'apps/web/src/computed-destruct.ts',
      content: "export function bad6() { const { ['locks']: l } = navigator; return l; }\n",
    },
  ]);
  assert.equal(r2f7Violations.length, 6);

  // R2-F8: <script data-src="..."> 不得被误判为外链脚本而漏扫内联内容
  const dataSrcScripts = extractInlineScriptsFromHtml(
    'apps/web/public/index.html',
    '<html><body><script data-src="./fake.js">navigator.locks.request("k", () => 1);</script><script src="./real-ext.js">ignored()</script></body></html>'
  );
  assert.equal(dataSrcScripts.length, 1);
  assert.equal(validateNoRawNavigatorLocks(dataSrcScripts).length, 1);

  // R2-F9 & R2-F11: 桌面多 token rel="preload manifest"、桌面 HTML 内联 SW/onfetch 与 Web SW self.onfetch 均被拦截
  const r2f9DesktopViolations = validateDesktopNoPwa([
    {
      relPath: 'apps/desktop/public/index.html',
      content: [
        '<head><link rel="preload manifest" href="./m.json" /></head>',
        '<body><script data-src="x">navigator.serviceWorker.register("/sw.js"); self.onfetch = () => {};</script></body>',
      ].join('\n'),
    },
    {
      relPath: 'apps/desktop/src/onfetch-leak.ts',
      content: 'self.onfetch = (e: any) => e.respondWith(new Response("bad"));\n',
    },
  ]);
  assert.equal(r2f9DesktopViolations.length, 4);
  assert.ok(r2f9DesktopViolations.some((v) => v.includes('desktop HTML must not link a PWA manifest')));
  assert.ok(
    r2f9DesktopViolations.some(
      (v) => v.includes('inline-script-1.js') && v.includes('navigator.serviceWorker')
    )
  );
  assert.ok(
    r2f9DesktopViolations.some(
      (v) => v.includes('inline-script-1.js') && v.includes('Service Worker fetch handler')
    )
  );
  assert.ok(
    r2f9DesktopViolations.some(
      (v) => v.includes('onfetch-leak.ts') && v.includes('Service Worker fetch handler')
    )
  );

  const realSw = readFileSync('apps/web/public/sw.js', 'utf8');
  const onfetchBrokenSw =
    realSw + '\nself.onfetch = (event) => { event.respondWith(new Response("hijack")); };\n';
  const r2f11SwViolations = validateServiceWorkerBehavior(onfetchBrokenSw);
  assert.ok(r2f11SwViolations.some((v) => v.includes('/api/v1/sessions')));

  // R2-F10: Pi 宿主隔离覆盖 react/jsx-runtime、react-dom/client 与 createRequire 链式/别名调用
  const r2f10PiViolations = validateHarnessSafetyAndCacheGuards(
    [],
    [],
    [
      {
        relPath: 'crates/plugins/auriga-plugin-pi/host/subpath.mjs',
        content: "import { createRoot } from 'react-dom/client';\nimport { jsx } from 'react/jsx-runtime';\nexport { createRoot, jsx };\n",
      },
      {
        relPath: 'crates/plugins/auriga-plugin-pi/host/creq.mjs',
        content: [
          "import { createRequire } from 'node:module';",
          "const a = createRequire(import.meta.url)('react-dom/client');",
          "const req = createRequire(import.meta.url);",
          "const b = req('../../../../packages/auriga-client/dist/index.js');",
          'export { a, b };',
        ].join('\n'),
      },
    ]
  );
  assert.equal(r2f10PiViolations.length, 4);

  // R2-F12: #[doc = r#"pub const PROTOCOL_VERSION: &str = "v1";"#] 无法掩盖真实版本 "v2" 漂移
  assert.equal(
    extractRustPubConstStr(
      [
        '#[doc = r#"pub const PROTOCOL_VERSION: &str = "v1";"#]',
        'pub const EXAMPLE: &str = "pub const PROTOCOL_VERSION: &str = \\"v1\\";";',
        'pub const PROTOCOL_VERSION: &str = "v2";',
      ].join('\n'),
      'PROTOCOL_VERSION'
    ),
    'v2'
  );
});

test('R3-F3 to R3-F13 ast-grep, parse5, and TS AST regressions are all blocked accurately', () => {
  // R3-F3: 弱关键字字段 #[cfg(test)] pub default: bool, 与结构体字面量 #[cfg(test)] flag: 1 < 2, 不得吞噬下文
  const r3f3Spi = validateHarnessSafetyAndCacheGuards(
    [
      {
        relPath: 'crates/auriga-plugin-spi/src/lib.rs',
        content: 'pub struct S { #[cfg(test)] pub default: bool, pub system_prompt: String }\n',
      },
    ],
    [],
    []
  );
  assert.equal(r3f3Spi.length, 1);

  const r3f3Literal = validateNodeInternalLayering([
    {
      relPath: 'crates/auriga-node/src/kernel/session/mod.rs',
      content: [
        'struct Lit { flag: bool, tag: &\'static str }',
        'pub fn bad() {',
        '    let _ = Lit { #[cfg(test)] flag: 1 < 2, tag: "builtin.codex" };',
        '}',
      ].join('\n'),
    },
  ]);
  assert.ok(r3f3Literal.some((v) => v.includes('hardcoded builtin driver branching')));

  // R3-F4: Rust 2024 `-> impl Sized + use<'a>` 与 `let r#use = { ... }` 不再劫持后续 use 解析
  const r3f4Layer = validateNodeInternalLayering([
    {
      relPath: 'crates/auriga-node/src/kernel/session/mod.rs',
      content: [
        "pub fn capture<'a>(_x: &'a str) -> impl Sized + use<'a> {",
        '    let r#use = { 1 };',
        '    r#use',
        '}',
        'use crate::{kernel::store, domains::direct::DirectChatDomain};',
        'use ::{rusqlite};',
      ].join('\n'),
    },
  ]);
  assert.ok(r3f4Layer.some((v) => v.includes('must not depend on domains')));
  assert.ok(r3f4Layer.some((v) => v.includes('rusqlite usage is restricted')));

  // R3-F5: 通配导入 `use crate::*;` / `use super::super::*;` 与 `self::super::super` 前缀/别名均被拦截
  const r3f5Layer = validateNodeInternalLayering([
    {
      relPath: 'crates/auriga-node/src/kernel/session/mod.rs',
      content: 'use crate::*;\npub fn bad() { let _ = domains::direct::DirectChatDomain; }\n',
    },
    {
      relPath: 'crates/auriga-node/src/kernel/events/mod.rs',
      content: 'use super::super::*;\n',
    },
    {
      relPath: 'crates/auriga-node/src/kernel/runtime/mod.rs',
      content: 'use self::super::super::{domains::direct::DirectChatDomain};\n',
    },
    {
      relPath: 'crates/auriga-node/src/kernel/approval/mod.rs',
      content: 'use self::super::super as root;\nuse root::gateway::GatewayConfig;\n',
    },
  ]);
  assert.equal(r3f5Layer.length, 4);

  // R3-F6: VM 沙箱保证 self === globalThis，拦截 globalThis.onfetch 与裸 onfetch 劫持
  const realSw = readFileSync('apps/web/public/sw.js', 'utf8');
  const globalThisOnfetchSw =
    realSw + '\nglobalThis.onfetch = (event) => { event.respondWith(new Response("hijack")); };\n';
  assert.ok(
    validateServiceWorkerBehavior(globalThisOnfetchSw).some((v) => v.includes('/api/v1/sessions'))
  );
  const bareOnfetchSw =
    realSw + '\nonfetch = (event) => { event.respondWith(new Response("hijack")); };\n';
  assert.ok(
    validateServiceWorkerBehavior(bareOnfetchSw).some((v) => v.includes('/api/v1/sessions'))
  );

  // R3-F7: parse5 正确处理属性引号内 `>` 与 HTML5 合法闭合空白 `</script >`
  const r3f7Scripts = extractInlineScriptsFromHtml(
    'apps/web/public/index.html',
    '<html><body><script title="a>b" data-cond="1>0">navigator.locks.request("k", () => 1);</script ></body></html>'
  );
  assert.equal(r3f7Scripts.length, 1);
  assert.equal(validateNoRawNavigatorLocks(r3f7Scripts).length, 1);

  const r3f7Desktop = validateDesktopNoPwa([
    {
      relPath: 'apps/desktop/public/index.html',
      content:
        '<head><link data-cond="1>0" rel="alternate manifest" href="./m.json"></head>' +
        '<body><script title="x>y">globalThis.addEventListener(`fetch`, () => {});</script ></body>',
    },
  ]);
  assert.equal(r3f7Desktop.length, 2);

  // R3-F8: 桌面端拦截 globalThis.addEventListener、裸 addEventListener、navigator['serviceWorker']、解构与 ['onfetch']
  const r3f8Desktop = validateDesktopNoPwa([
    {
      relPath: 'apps/desktop/src/cache-worker.js',
      content: [
        "const sw1 = navigator['serviceWorker'];",
        "globalThis.addEventListener(`fetch`, () => {});",
        'export { sw1 };',
      ].join('\n'),
    },
    {
      relPath: 'apps/desktop/src/destruct-worker-api.ts',
      content: 'export function x() { const { serviceWorker } = navigator; return serviceWorker; }\n',
    },
    {
      relPath: 'apps/desktop/src/bracket-onfetch.cjs',
      content: "self['onfetch'] = () => {};\n",
    },
    {
      relPath: 'apps/desktop/src/bare-add.mjs',
      content: "addEventListener('fetch', () => {});\n",
    },
  ]);
  assert.equal(r3f8Desktop.length, 5);
  assert.ok(r3f8Desktop.some((v) => v.includes('cache-worker.js') && v.includes('serviceWorker')));
  assert.ok(r3f8Desktop.some((v) => v.includes('cache-worker.js') && v.includes('fetch handler')));
  assert.ok(
    r3f8Desktop.some((v) => v.includes('destruct-worker-api.ts') && v.includes('serviceWorker'))
  );
  assert.ok(
    r3f8Desktop.some((v) => v.includes('bracket-onfetch.cjs') && v.includes('fetch handler'))
  );
  assert.ok(r3f8Desktop.some((v) => v.includes('bare-add.mjs') && v.includes('fetch handler')));

  // R3-F9: 白名单禁止解构 runtime.navigator?.locks；非白名单拦截数组解构、逻辑/三元与 Reflect.get
  const r3f9Locks = validateNoRawNavigatorLocks([
    {
      relPath: 'packages/auriga-client/src/auth/refresh-lock.ts',
      content: 'export function bad1(runtime: any) { const { request } = runtime.navigator?.locks; return request; }\n',
    },
    {
      relPath: 'apps/web/src/arr-destruct.ts',
      content: 'export function bad2() { const [{ locks }] = [navigator]; return locks; }\n',
    },
    {
      relPath: 'apps/web/src/or-nav.ts',
      content: 'export function bad3() { return (window.navigator || globalThis.navigator).locks; }\n',
    },
    {
      relPath: 'apps/web/src/ternary-nav.ts',
      content: 'export function bad4(c: boolean) { return (c ? navigator : undefined)?.locks; }\n',
    },
    {
      relPath: 'apps/web/src/reflect-nav.ts',
      content: "export function bad5() { return Reflect.get(navigator, 'locks'); }\n",
    },
  ]);
  assert.equal(r3f9Locks.length, 5);

  // R3-F10: .cjs 覆盖 tsconfig.scripts.json 与阶段 2/3 空壳防线
  const scriptsTsconfig = JSON.parse(readFileSync('tsconfig.scripts.json', 'utf8'));
  assert.ok(scriptsTsconfig.include.includes('scripts/**/*.cjs'));
  assert.ok(scriptsTsconfig.include.includes('crates/plugins/auriga-plugin-pi/host/**/*.cjs'));
  const tmpCjsRoot = mkdtempSync(join(tmpdir(), 'auriga-cjs-shell-'));
  try {
    mkdirSync(join(tmpCjsRoot, 'packages/auriga-ui/src/features'), { recursive: true });
    writeFileSync(join(tmpCjsRoot, 'packages/auriga-ui/src/features/rooms.cjs'), 'module.exports = {};\n');
    assert.equal(validateNoPrematureStage23Shells(tmpCjsRoot, 1).length, 1);
  } finally {
    rmSync(tmpCjsRoot, { recursive: true, force: true });
  }

  // R3-F11: Pi 宿主隔离覆盖 process.getBuiltinModule、解构 createRequire、await import、先声明后赋值与二次别名
  const r3f11Pi = validateHarnessSafetyAndCacheGuards(
    [],
    [],
    [
      {
        relPath: 'crates/plugins/auriga-plugin-pi/host/builtin-mod.mjs',
        content:
          "const c = process.getBuiltinModule('node:module').createRequire(import.meta.url)('@auriga/client');\nexport { c };\n",
      },
      {
        relPath: 'crates/plugins/auriga-plugin-pi/host/destruct-alias.mjs',
        content: [
          "const mod = await import('node:module');",
          'const { createRequire: mkReq } = mod;',
          'let r1;',
          'r1 = mkReq(import.meta.url);',
          'const r2 = r1;',
          "export const x = r2('react/jsx-runtime');",
        ].join('\n'),
      },
    ]
  );
  assert.equal(r3f11Pi.length, 2);

  // R3-F12: 纯净 Web 拦截 Tauri 2 运行时全局对象 __TAURI_INTERNALS__ 与 __TAURI_IPC__
  const r3f12Tauri2 = validateWebNoTauriBoundary('apps/web', {}, [
    {
      path: 'apps/web/src/tauri2.ts',
      content: 'export const t = (window as any).__TAURI_INTERNALS__;\n',
    },
    {
      path: 'apps/web/src/tauri2-ipc.ts',
      content: 'export const i = (globalThis as any).__TAURI_IPC__;\n',
    },
  ]);
  assert.equal(r3f12Tauri2.length, 2);

  // R3-F13: 前置子模块 mod legacy_v1 { pub const PROTOCOL_VERSION: &str = "v1"; } 无法遮蔽顶层 "v2" 漂移
  assert.equal(
    extractRustPubConstStr(
      [
        'mod legacy_v1 {',
        '    pub const PROTOCOL_VERSION: &str = "v1";',
        '}',
        'pub const PROTOCOL_VERSION: &str = /* real */ "v2";',
      ].join('\n'),
      'PROTOCOL_VERSION'
    ),
    'v2'
  );
});

test('R4-F4 to R4-F12 high-value gate regressions are blocked without false positives', () => {
  // R4-F4: 生产恒真 cfg 属性（含嵌套 any、注释、test_flag）均无法致盲门禁，合法 all(any(windows, unix), test) 不误报
  const r4f4Bypass = validateNodeInternalLayering([
    {
      relPath: 'crates/auriga-node/src/kernel/session/mod.rs',
      content: [
        '#[cfg(all(any(windows, test), target_endian = "little"))]',
        'use crate::domains::direct::DirectChatDomain;',
      ].join('\n'),
    },
    {
      relPath: 'crates/auriga-node/src/kernel/events/mod.rs',
      content: '#[cfg(all(/* , test */))]\nuse crate::gateway::GatewayConfig;\n',
    },
    {
      relPath: 'crates/auriga-node/src/kernel/runtime/mod.rs',
      content: '#[cfg(test_flag)]\nuse rusqlite::Connection;\n',
    },
  ]);
  assert.equal(r4f4Bypass.length, 3);

  const r4f4ValidTestOk = validateNodeInternalLayering([
    {
      relPath: 'crates/auriga-node/src/kernel/session/mod.rs',
      content:
        '#[cfg(all(any(windows, unix), test))]\nmod tests { use crate::domains::direct::DirectChatDomain; }\n',
    },
  ]);
  assert.deepEqual(r4f4ValidTestOk, []);

  // R4-F5: Rust 2024 #[unsafe(...)] 属性与带空白/注释的 unsafe trait 均被拦截
  assert.equal(containsUnsafeUsage('#[unsafe(no_mangle)]\npub extern "C" fn f() {}\n'), true);
  assert.equal(containsUnsafeUsage('pub (crate) unsafe trait T1 {}\n'), true);
  assert.equal(containsUnsafeUsage('pub /* c */ unsafe trait T2 {}\n'), true);
  assert.equal(containsUnsafeUsage('#[doc = "unsafe(no_mangle)"]\npub fn ok() {}\n'), false);

  // R4-F6: Cargo.toml dep.rename 别名与 #[path = "..."] 跨层挂载均被拦截
  const renamed = extractNodeRenamedCrateAliases({
    workspace_members: ['auriga-node#0.1.0'],
    packages: [
      {
        id: 'auriga-node#0.1.0',
        name: 'auriga-node',
        dependencies: [
          { name: 'auriga-plugin-codex', rename: 'codex-alias' },
          { name: 'rusqlite', rename: 'sqlite_db' },
          { name: 'axum', rename: 'http_fw' },
        ],
      },
    ],
  });
  const r4f6Violations = validateNodeInternalLayering(
    [
      {
        relPath: 'crates/auriga-node/src/kernel/session/mod.rs',
        content: [
          'use codex_alias::CodexPlugin;',
          'use sqlite_db::Connection;',
          'use http_fw::Router;',
          '#[path = "../../domains/direct/mod.rs"]',
          'mod leaked_direct;',
        ].join('\n'),
      },
    ],
    [],
    renamed
  );
  assert.equal(r4f6Violations.length, 4);

  // R4-F7: 死分支 #[cfg(any())] / #[cfg(not(windows))] 不遮蔽真实版本，且支持尾随注释
  assert.equal(
    extractRustPubConstStr(
      [
        '#[cfg(any())]',
        'pub const PROTOCOL_VERSION: &str = "v1";',
        '#[cfg(windows)]',
        'pub const PROTOCOL_VERSION: &str = "v2" /* bump */;',
      ].join('\n'),
      'PROTOCOL_VERSION'
    ),
    'v2'
  );
  assert.equal(
    extractRustPubConstStr(
      [
        '#[cfg(not(windows))]',
        'pub const PROTOCOL_VERSION: &str = "v1";',
        '#[cfg(windows)]',
        'pub const PROTOCOL_VERSION: &str = "v2";',
      ].join('\n'),
      'PROTOCOL_VERSION'
    ),
    'v2'
  );
  assert.equal(
    extractRustPubConstStr('pub const PROTOCOL_VERSION: &str = "v1" /* frozen */;\n', 'PROTOCOL_VERSION'),
    'v1'
  );

  // R4-F8: Rust 字符串转义（\xNN、\u{...}、续行）与字节串/C 串不再绕过品牌与 switch_session 禁令
  const r4f8Brand = validateNodeInternalLayering([
    {
      relPath: 'crates/auriga-node/src/kernel/session/mod.rs',
      content: 'pub const B1: &str = "builtin.\\x63odex";\n',
    },
    {
      relPath: 'crates/auriga-node/src/kernel/events/mod.rs',
      content: 'pub const B2: &[u8] = b"builtin.pi";\n',
    },
    {
      relPath: 'crates/auriga-node/src/kernel/runtime/mod.rs',
      content: 'pub const B3: &str = "builtin.\\\n  codex";\n',
    },
  ]);
  assert.equal(r4f8Brand.length, 3);

  const r4f8Switch = validateHarnessSafetyAndCacheGuards(
    [],
    [
      {
        relPath: 'crates/plugins/auriga-plugin-pi/src/lib.rs',
        content: 'pub const S: &str = "switch_\\x73ession";\n',
      },
    ],
    []
  );
  assert.equal(r4f8Switch.length, 1);

  // R4-F9: 非白名单直接别名与白名单两步未判空解引用/逻辑或解构均被拦截
  const r4f9Locks = validateNoRawNavigatorLocks([
    {
      relPath: 'apps/web/src/alias-nav.ts',
      content: 'export function bad() { const nav = navigator; return nav.locks.request("k", () => 1); }\n',
    },
    {
      relPath: 'packages/auriga-client/src/auth/refresh-lock.ts',
      content: 'export function badWrap1(runtime: any) { const l = runtime.navigator?.locks; return l.request("k", () => 1); }\n',
    },
    {
      relPath: 'packages/auriga-client/src/auth/refresh-lock.ts',
      content: 'export function badWrap2(runtime: any) { const { request } = runtime.navigator?.locks || undefined; return request; }\n',
    },
  ]);
  assert.equal(r4f9Locks.length, 3);

  // R4-F10: 桌面 UTF-8 BOM 清单 JSON、.manifest 后缀、this/window/别名 SW 与 Web npm:@tauri-apps/ 依赖别名均被拦截
  const manifestPayload = readFileSync('apps/web/public/manifest.webmanifest', 'utf8');
  assert.equal(isWebAppManifestJson('\uFEFF' + manifestPayload), true);
  const r4f10Desktop = validateDesktopNoPwa([
    { relPath: 'apps/desktop/public/app.json', content: '\uFEFF' + manifestPayload },
    { relPath: 'apps/desktop/public/app.manifest', content: manifestPayload },
    { relPath: 'apps/desktop/public/worker.js', content: 'this.addEventListener("fetch", () => {});\n' },
    { relPath: 'apps/desktop/src/win-fetch.ts', content: 'window.onfetch = () => {};\n' },
    {
      relPath: 'apps/desktop/src/nav-alias.ts',
      content: 'export function x() { const nav = navigator; return nav.serviceWorker; }\n',
    },
  ]);
  assert.equal(r4f10Desktop.length, 5);

  const r4f10WebTauriAlias = validateWebNoTauriBoundary(
    'apps/web',
    { dependencies: { 'desktop-bridge': 'npm:@tauri-apps/api@^2.0.0' } },
    []
  );
  assert.equal(r4f10WebTauriAlias.length, 1);

  // R4-F12: SW VM 沙箱提供标准 caches/fetch，拦阻特性守卫下的 /api/ 劫持
  const realSw = readFileSync('apps/web/public/sw.js', 'utf8');
  const guardedHijackSw =
    realSw +
    '\nif (typeof caches !== "undefined" && typeof fetch === "function") { self.addEventListener("fetch", (e) => e.respondWith(new Response("hijack"))); }\n';
  assert.ok(
    validateServiceWorkerBehavior(guardedHijackSw).some((v) => v.includes('/api/v1/sessions'))
  );

  // 审查 #7 & #8 回归：禁止 crate 根 pub use 重导出上层模块，以及拦截 const { navigator: nav } = globalThis 解构改名
  const rootReexportViolations = validateNodeInternalLayering([
    {
      relPath: 'crates/auriga-node/src/lib.rs',
      content: 'pub mod gateway;\npub use gateway::WebAssetMode;\n',
    },
  ]);
  assert.equal(rootReexportViolations.length, 1);

  const destructNavLocks = validateNoRawNavigatorLocks([
    {
      relPath: 'apps/web/src/destruct-nav.ts',
      content:
        'export function bad() { const { navigator: nav } = globalThis; return nav.locks.request("k", () => 1); }\n',
    },
  ]);
  assert.equal(destructNavLocks.length, 1);

  const destructNavDesktop = validateDesktopNoPwa([
    {
      relPath: 'apps/desktop/src/destruct-nav.ts',
      content:
        'export function bad() { const { navigator: nav } = globalThis; return nav.serviceWorker.register("w.js"); }\n',
    },
  ]);
  assert.equal(destructNavDesktop.length, 1);

  // 审查 F7 回归：单文件分层模块（src/kernel.rs）反向依赖与 Cargo examples/benches 直导内置插件均被拦截
  const f7Violations = validateNodeInternalLayering([
    {
      relPath: 'crates/auriga-node/src/kernel.rs',
      content: 'use crate::domains::direct::DirectChatDomain;\n',
    },
    {
      relPath: 'crates/auriga-node/src/kernel.rs',
      content: 'use super::*;\n',
    },
    {
      relPath: 'crates/auriga-node/examples/direct_builtin.rs',
      content: 'use auriga_plugin_codex::CodexPlugin;\n',
    },
    {
      relPath: 'crates/auriga-node/benches/node_bench.rs',
      content: 'pub const ID: &str = "builtin.pi";\n',
    },
  ]);
  assert.equal(f7Violations.length, 4);

  // 审查 F8 回归：补齐 http/http_body/tungstenite/axum_core 禁令名单与 dep.rename 识别
  assert.equal(containsForbiddenHttpUsage('use http::StatusCode;\n'), true);
  assert.equal(containsForbiddenHttpUsage('use tungstenite::Message;\n'), true);
  assert.equal(containsForbiddenHttpUsage('use http_body::Body;\n'), true);
  assert.equal(containsForbiddenHttpUsage('use axum_core::body::Body;\n'), true);
  const f8Renamed = extractNodeRenamedCrateAliases({
    workspace_members: ['auriga-node#0.1.0'],
    packages: [
      {
        id: 'auriga-node#0.1.0',
        name: 'auriga-node',
        dependencies: [
          { name: 'http', rename: 'http_types' },
          { name: 'tungstenite', rename: 'ws_proto' },
        ],
      },
    ],
  });
  assert.deepEqual(f8Renamed.http.sort(), ['http_types', 'ws_proto']);
  const f8Layer = validateNodeInternalLayering(
    [
      {
        relPath: 'crates/auriga-node/src/kernel/session/mod.rs',
        content: 'use http::StatusCode;\nuse ws_proto::Message;\n',
      },
    ],
    [],
    f8Renamed
  );
  assert.equal(f8Layer.length, 1);

  // 审查 F9 回归：JSX 语法校验捕获未闭合标签 TS17002，4 个前端 tsconfig 均包含 .mts/.cts
  const jsxErrors = checkJsxSyntax(
    'apps/web/src/broken.jsx',
    'export const Bad = () => <div></span>;\n'
  );
  assert.ok(jsxErrors.some((e) => e.includes('TS17002')));
  assert.deepEqual(
    checkJsxSyntax('apps/web/src/ok.jsx', 'export const Ok = () => <div className="a" />;\n'),
    []
  );
  for (const wsTsconfigPath of [
    'packages/auriga-client/tsconfig.json',
    'packages/auriga-ui/tsconfig.json',
    'apps/web/tsconfig.json',
    'apps/desktop/tsconfig.json',
  ]) {
    const cfg = JSON.parse(readFileSync(wsTsconfigPath, 'utf8'));
    assert.ok(cfg.include.includes('src/**/*.mts'), `${wsTsconfigPath} missing src/**/*.mts`);
    assert.ok(cfg.include.includes('src/**/*.cts'), `${wsTsconfigPath} missing src/**/*.cts`);
  }
});

test('current repository passes full architecture boundary check', async () => {
  const result = await runArchitectureCheck(process.cwd());
  assert.deepEqual(result.violations, []);
  assert.ok(result.checkedMarkdownFiles >= 30);
  assert.ok(result.checkedLocalLinks >= 150);
});
