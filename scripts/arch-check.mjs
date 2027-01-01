import { existsSync } from 'node:fs';
import { readdir, readFile } from 'node:fs/promises';
import { spawnSync } from 'node:child_process';
import { basename, dirname, extname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { runInNewContext } from 'node:vm';
import { parse as parseHtml } from 'parse5';
import ts from 'typescript';
import {
  discoverWorkspaceDirs,
  findMissingWorkspaceTsconfigReferences,
} from './dependency-check.mjs';
import {
  analyzeRustFilesBatch,
  analyzeRustSource,
  expandRustUseDeclaration,
  stripCommentsInRustPath,
} from './rust-ast.mjs';

const ignoredDirs = new Set(['node_modules', 'dist', 'target', '.git']);

/** 覆盖 Tauri 1 与 Tauri 2 WebView 注入的包名与运行时全局对象（R3-F12 修复）。 */
export const TAURI_FORBIDDEN_PATTERN = /@tauri-apps\/|__TAURI(?:_[A-Z0-9_]+)?__/;

/**
 * 使用 TypeScript 词法扫描器去除 JS/TS 注释并保留字符串字面量，避免 URL `//` 或字符串内 `/*` 破坏词法边界。
 * @param {string} source
 * @returns {string}
 */
export function stripJsComments(source) {
  const scanner = ts.createScanner(
    ts.ScriptTarget.Latest,
    false,
    ts.LanguageVariant.Standard,
    source
  );
  /** @type {string[]} */
  const out = [];
  while (true) {
    const token = scanner.scan();
    if (token === ts.SyntaxKind.EndOfFileToken) break;
    if (
      token === ts.SyntaxKind.SingleLineCommentTrivia ||
      token === ts.SyntaxKind.MultiLineCommentTrivia
    ) {
      out.push(' ');
      continue;
    }
    out.push(scanner.getTokenText());
  }
  return out.join('');
}

/**
 * 解析 Cargo.toml 中所有依赖段（含 `[target.'cfg(...)'.dependencies]`、build/dev 依赖）的依赖包名。
 * 保留供静态单测使用；正式门禁以 `cargo metadata --locked` 真实成员图为权威来源。
 * @param {string} tomlContent
 * @returns {string[]}
 */
export function parseCargoDependencies(tomlContent) {
  const lines = tomlContent.split(/\r?\n/);
  let inDeps = false;
  /** @type {Set<string>} */
  const deps = new Set();
  for (const rawLine of lines) {
    const line = rawLine.replace(/#.*$/, '').trim();
    if (!line) continue;
    if (line.startsWith('[')) {
      inDeps =
        /^\[(?:(?:build-|dev-)?dependencies|target\.[^\]]+\.(?:build-|dev-)?dependencies)\]$/.test(
          line
        );
      continue;
    }
    if (!inDeps) continue;
    const pkgRename = /\bpackage\s*=\s*"([A-Za-z0-9_-]+)"/.exec(line);
    if (pkgRename?.[1]) {
      deps.add(pkgRename[1]);
      continue;
    }
    const match = /^([A-Za-z0-9_-]+)\s*=/.exec(line);
    if (match?.[1]) deps.add(match[1]);
  }
  return [...deps];
}

/**
 * 校验单个 Rust crate 的依赖是否违反允许或禁止边界。
 * @param {string} crateName
 * @param {string[]} actualDeps
 * @param {{ allowedInternal: string[], forbiddenCrates: string[] }} policy
 * @param {Set<string>} [internalMemberNames]
 * @returns {string[]}
 */
export function validateCrateDependencies(crateName, actualDeps, policy, internalMemberNames) {
  /** @type {string[]} */
  const violations = [];
  for (const dep of actualDeps) {
    const isInternal = internalMemberNames
      ? internalMemberNames.has(dep)
      : dep.startsWith('auriga-');
    if (isInternal && !policy.allowedInternal.includes(dep)) {
      violations.push(`${crateName}: disallowed internal dependency "${dep}"`);
    }
    if (policy.forbiddenCrates.includes(dep)) {
      violations.push(`${crateName}: forbidden dependency "${dep}"`);
    }
  }
  return violations;
}

/**
 * 基于 `cargo metadata` 真实 workspace 成员 ID 与目标包身份校验全部成员依赖边，
 * 并拒绝任何未显式配置架构策略的新 workspace 成员。
 * @param {{
 *   workspace_root?: string,
 *   workspace_members?: string[],
 *   packages?: Array<{
 *     id: string,
 *     name: string,
 *     dependencies?: Array<{ name: string, path?: string | null, target?: string | null, kind?: string | null }>
 *   }>,
 *   resolve?: { nodes?: Array<{ id: string, deps?: Array<{ name: string, pkg: string }> }> } | null
 * }} metadata
 * @param {Record<string, { allowedInternal: string[], forbiddenCrates: string[] }>} policies
 * @returns {string[]}
 */
export function validateCargoMetadataDependencies(metadata, policies) {
  /** @type {string[]} */
  const violations = [];
  const memberIds = new Set(metadata.workspace_members ?? []);
  const allPackages = metadata.packages ?? [];
  /** @type {Map<string, { id: string, name: string }>} */
  const packageById = new Map();
  for (const pkg of allPackages) {
    packageById.set(pkg.id, pkg);
  }

  const workspacePackages = allPackages.filter((pkg) => memberIds.has(pkg.id));
  const internalMemberNames = new Set(workspacePackages.map((pkg) => pkg.name));
  const normalizedWorkspaceRoot = metadata.workspace_root
    ? resolve(metadata.workspace_root).replace(/\\/g, '/').toLowerCase()
    : null;

  /** @type {Map<string, Set<string>>} */
  const resolvedInternalByPkgId = new Map();
  for (const node of metadata.resolve?.nodes ?? []) {
    if (!memberIds.has(node.id)) continue;
    /** @type {Set<string>} */
    const internalTargets = new Set();
    for (const dep of node.deps ?? []) {
      if (memberIds.has(dep.pkg)) {
        const targetPkg = packageById.get(dep.pkg);
        if (targetPkg) internalTargets.add(targetPkg.name);
      }
    }
    resolvedInternalByPkgId.set(node.id, internalTargets);
  }

  const seenNames = new Set();
  for (const pkg of workspacePackages) {
    seenNames.add(pkg.name);
    const policy = policies[pkg.name];
    if (!policy) {
      violations.push(
        `unconfigured Rust workspace member "${pkg.name}" must declare an explicit dependency policy in scripts/arch-check.mjs`
      );
      continue;
    }

    /** @type {Set<string>} */
    const packageInternalDeps = new Set(resolvedInternalByPkgId.get(pkg.id) ?? []);
    /** @type {Set<string>} */
    const allDepNames = new Set(packageInternalDeps);
    for (const dep of pkg.dependencies ?? []) {
      allDepNames.add(dep.name);
      if (internalMemberNames.has(dep.name)) {
        packageInternalDeps.add(dep.name);
      } else if (dep.path && normalizedWorkspaceRoot) {
        const normalizedDepPath = resolve(dep.path).replace(/\\/g, '/').toLowerCase();
        if (
          normalizedDepPath === normalizedWorkspaceRoot ||
          normalizedDepPath.startsWith(`${normalizedWorkspaceRoot}/`)
        ) {
          packageInternalDeps.add(dep.name);
        }
      }
    }

    violations.push(
      ...validateCrateDependencies(pkg.name, [...allDepNames], policy, packageInternalDeps)
    );
  }

  for (const expectedName of Object.keys(policies)) {
    if (!seenNames.has(expectedName)) {
      violations.push(`missing Rust workspace member "${expectedName}" in cargo metadata`);
    }
  }
  return violations;
}

/**
 * 规范化 Tree-sitter 提取出的 Rust 路径切片（去注释、剥离 `r#`、折叠 `::` 周围空白）。
 * @param {string} rawPath
 * @returns {string}
 */
function normalizeRustPath(rawPath) {
  return stripCommentsInRustPath(rawPath)
    .replace(/\br#([A-Za-z_][A-Za-z0-9_]*)/g, '$1')
    .replace(/\s*::\s*/g, '::')
    .replace(/\s+/g, ' ')
    .trim();
}

/**
 * 去除 Rust 路径前导的 `::` 与任意个 `self::`，返回分段数组。
 * @param {string} pathText
 * @returns {string[]}
 */
function splitRustPathSegments(pathText) {
  const withoutAlias = pathText.split(/\s+as\s+/)[0]?.trim() ?? '';
  let cleaned = withoutAlias.replace(/^::/, '');
  while (cleaned.startsWith('self::')) {
    cleaned = cleaned.slice('self::'.length);
  }
  return cleaned.split('::').filter(Boolean);
}

/**
 * 基于 Tree-sitter Rust AST 事实判断是否引用指定外部 crate（覆盖 `use ::{...}`、嵌套分组、`r#`、`extern crate` 与直接路径）。
 * @param {import('./rust-ast.mjs').RustAstFacts} facts
 * @param {string[]} crateNames
 * @returns {boolean}
 */
function rustFactsReferenceCrate(facts, crateNames) {
  const targetSet = new Set(crateNames);

  for (const useDecl of facts.prodUses) {
    for (const leaf of expandRustUseDeclaration(useDecl)) {
      const segs = splitRustPathSegments(leaf);
      if (targetSet.has(segs[0] ?? '')) return true;
    }
  }

  for (const extDecl of facts.prodExternCrates) {
    const norm = normalizeRustPath(extDecl);
    const m = /\bextern\s+crate\s+([A-Za-z_][A-Za-z0-9_]*)\b/.exec(norm);
    if (m?.[1] && targetSet.has(m[1])) return true;
  }

  for (const scoped of facts.prodScopedPaths) {
    const segs = splitRustPathSegments(normalizeRustPath(scoped));
    if (targetSet.has(segs[0] ?? '')) return true;
  }

  return false;
}

/**
 * 基于 Tree-sitter Rust AST 检查源码是否包含任何 `unsafe` 代码（天然忽略注释、字符串与 `#![forbid(unsafe_code)]`）。
 * @param {string} rustSource
 * @returns {boolean}
 */
export function containsUnsafeUsage(rustSource) {
  return analyzeRustSource(rustSource).hasUnsafe;
}

/** 仅限 `gateway/` 使用的 HTTP / WebSocket Rust crate 标识清单（F8 补齐 `http`/`http_body`/`tungstenite`/`axum_core`）。 */
const HTTP_WS_FORBIDDEN_RUST_CRATES = [
  'axum',
  'axum_core',
  'tower_http',
  'hyper',
  'http',
  'http_body',
  'tokio_tungstenite',
  'tungstenite',
];

/** 对应 Cargo 包名清单（用于 `cargo metadata` 依赖策略与 `dep.rename` 别名提取）。 */
const HTTP_WS_FORBIDDEN_CARGO_PKGS = [
  'axum',
  'axum-core',
  'tower-http',
  'hyper',
  'http',
  'http-body',
  'tokio-tungstenite',
  'tungstenite',
];

/**
 * 基于 Tree-sitter Rust AST 检查源码是否引用 HTTP/WebSocket 框架及核心传输类型（限 `gateway/` 使用）。
 * @param {string} rustSource
 * @returns {boolean}
 */
export function containsForbiddenHttpUsage(rustSource) {
  return rustFactsReferenceCrate(analyzeRustSource(rustSource), HTTP_WS_FORBIDDEN_RUST_CRATES);
}

/**
 * 基于 Tree-sitter Rust AST 检查源码是否直接引用 `rusqlite`（仅 `kernel/store/` 允许）。
 * @param {string} rustSource
 * @returns {boolean}
 */
export function containsForbiddenRusqliteUsage(rustSource) {
  return rustFactsReferenceCrate(analyzeRustSource(rustSource), ['rusqlite']);
}

/**
 * 计算 `auriga-node/src/` 下某 Rust 文件相对 crate 根的模块嵌套深度（用于判定 `super::*` 是否触达 crate 根）。
 * @param {string} relPath
 * @returns {number}
 */
function getNodeModuleDepth(relPath) {
  const prefix = 'crates/auriga-node/src/';
  const normalized = relPath.replace(/\\/g, '/');
  if (!normalized.startsWith(prefix)) return 1;
  const sub = normalized.slice(prefix.length);
  const parts = sub.split('/');
  if (parts.length <= 1) {
    const lower = basename(sub).toLowerCase();
    // `lib.rs` / `main.rs` 位于 crate 根（深度 0），单文件顶层模块如 `kernel.rs` / `domains.rs` 深度为 1
    return lower === 'lib.rs' || lower === 'main.rs' ? 0 : 1;
  }
  // `gateway/mod.rs` 深度为 1，`kernel/session/mod.rs` 深度为 2，`kernel/session/sub.rs` 深度为 3
  return basename(sub).toLowerCase() === 'mod.rs' ? parts.length - 1 : parts.length;
}

/**
 * 基于 Tree-sitter Rust AST 事实检查 `auriga-node` 内部模块是否越层引用禁止目标模块：
 * 完整覆盖嵌套 `use crate::{...}`、`r#` 原始标识符、`self::super::` 前缀、`extern crate self as` /
 * `use (self::)?super::... as root` 别名与根通配导入 `use crate::*;` / `use super::super::*;`（R2-F6 / R3-F4 / R3-F5 修复）。
 * @param {import('./rust-ast.mjs').RustAstFacts} facts
 * @param {string} relPath
 * @param {string[]} forbiddenModules
 * @returns {boolean}
 */
function rustFactsReferenceForbiddenNodeModule(facts, relPath, forbiddenModules) {
  const forbiddenSet = new Set(forbiddenModules);
  const moduleDepth = getNodeModuleDepth(relPath);
  /** @type {string[]} */
  const expandedUses = [];
  for (const useDecl of facts.prodUses) {
    expandedUses.push(...expandRustUseDeclaration(useDecl));
  }

  // 收集同文件内指向 crate 根或上级模块的别名（支持 `self::super::super as root` 与 `extern crate self as root`）
  /** @type {Set<string>} */
  const rootAliases = new Set();
  for (const extDecl of facts.prodExternCrates) {
    const norm = normalizeRustPath(extDecl);
    const m = /\bextern\s+crate\s+self\s+as\s+([A-Za-z_][A-Za-z0-9_]*)\b/.exec(norm);
    if (m?.[1]) rootAliases.add(m[1]);
  }
  let added = true;
  while (added) {
    added = false;
    for (const usePath of expandedUses) {
      const aliasMatch = /^(.+?)\s+as\s+([A-Za-z_][A-Za-z0-9_]*)$/.exec(usePath);
      if (!aliasMatch?.[1] || !aliasMatch[2]) continue;
      let lhs = aliasMatch[1].replace(/^::/, '').trim();
      while (lhs.startsWith('self::')) lhs = lhs.slice('self::'.length);
      const alias = aliasMatch[2];
      const isRootTarget =
        /^(?:crate|(?:super::)*super)(?:::self)?$/.test(lhs) ||
        rootAliases.has(lhs.replace(/::self$/, ''));
      if (isRootTarget && !rootAliases.has(alias)) {
        rootAliases.add(alias);
        added = true;
      }
    }
  }

  let hasAncestorGlob = false;

  for (const usePath of expandedUses) {
    const segs = splitRustPathSegments(usePath);
    if (segs.length < 2) continue;
    const head = segs[0] ?? '';
    if (head === 'crate' || rootAliases.has(head)) {
      if (segs[1] === '*') return true;
      if (forbiddenSet.has(segs[1] ?? '')) return true;
    } else if (head === 'super') {
      let superCount = 0;
      while (superCount < segs.length && segs[superCount] === 'super') superCount += 1;
      const nextSeg = segs[superCount] ?? '';
      if (nextSeg === '*') {
        if (superCount >= moduleDepth) return true;
        hasAncestorGlob = true;
      } else if (forbiddenSet.has(nextSeg)) {
        return true;
      }
    }
  }

  for (const scoped of facts.prodScopedPaths) {
    const segs = splitRustPathSegments(normalizeRustPath(scoped));
    if (segs.length < 2) continue;
    const head = segs[0] ?? '';
    if (head === 'crate' || rootAliases.has(head)) {
      if (forbiddenSet.has(segs[1] ?? '')) return true;
    } else if (head === 'super') {
      let k = 0;
      while (k < segs.length && segs[k] === 'super') k += 1;
      if (forbiddenSet.has(segs[k] ?? '')) return true;
    } else if (hasAncestorGlob && forbiddenSet.has(head)) {
      return true;
    }
  }

  return false;
}

/**
 * 从 `cargo metadata` 中提取 `auriga-node` 对受限依赖（HTTP 框架、`rusqlite`、内置插件）配置的
 * `dep.rename` 别名，防止通过 `Cargo.toml` 重命名绕过节点内部四层边界（R4-F6 修复）。
 * @param {{
 *   workspace_members?: string[],
 *   packages?: Array<{
 *     id: string,
 *     name: string,
 *     dependencies?: Array<{ name: string, rename?: string | null }>
 *   }>
 * }} metadata
 * @returns {{ http: string[], rusqlite: string[], builtinPlugins: string[] }}
 */
export function extractNodeRenamedCrateAliases(metadata) {
  /** @type {{ http: Set<string>, rusqlite: Set<string>, builtinPlugins: Set<string> }} */
  const groups = {
    http: new Set(),
    rusqlite: new Set(),
    builtinPlugins: new Set(),
  };
  const memberIds = new Set(metadata.workspace_members ?? []);
  const nodePkg = (metadata.packages ?? []).find(
    (pkg) => memberIds.has(pkg.id) && pkg.name === 'auriga-node'
  );
  const httpPkgs = new Set(HTTP_WS_FORBIDDEN_CARGO_PKGS);
  const builtinPkgs = new Set(['auriga-plugin-codex', 'auriga-plugin-pi']);

  for (const dep of nodePkg?.dependencies ?? []) {
    if (!dep.rename) continue;
    const rustIdent = dep.rename.replace(/-/g, '_');
    if (httpPkgs.has(dep.name)) groups.http.add(rustIdent);
    if (dep.name === 'rusqlite') groups.rusqlite.add(rustIdent);
    if (builtinPkgs.has(dep.name)) groups.builtinPlugins.add(rustIdent);
  }
  return {
    http: [...groups.http],
    rusqlite: [...groups.rusqlite],
    builtinPlugins: [...groups.builtinPlugins],
  };
}

/**
 * 校验 `auriga-node` 内部四层单向依赖、单写入者存储边界与全仓内置插件零特权规则（Tree-sitter 真 AST）。
 * 支持叠加 `Cargo.toml` `dep.rename` 别名并禁止跨层 `#[path = "..."]` 挂载（R4-F6 修复）。
 * @param {Array<{ relPath: string, content: string }>} nodeRustFiles
 * @param {Array<{ relPath: string, content: string }>} [harnessRustFiles]
 * @param {{ http?: string[], rusqlite?: string[], builtinPlugins?: string[] }} [renamedAliases]
 * @returns {string[]}
 */
export function validateNodeInternalLayering(
  nodeRustFiles,
  harnessRustFiles = [],
  renamedAliases = {}
) {
  /** @type {string[]} */
  const violations = [];
  const allFiles = [...nodeRustFiles, ...harnessRustFiles];
  const factsMap = analyzeRustFilesBatch(allFiles);

  const httpCrates = [...HTTP_WS_FORBIDDEN_RUST_CRATES, ...(renamedAliases.http ?? [])];
  const sqliteCrates = ['rusqlite', ...(renamedAliases.rusqlite ?? [])];
  const builtinCrates = [
    'auriga_plugin_codex',
    'auriga_plugin_pi',
    ...(renamedAliases.builtinPlugins ?? []),
  ];

  for (let i = 0; i < nodeRustFiles.length; i += 1) {
    const file = nodeRustFiles[i];
    if (!file) continue;
    const normalized = file.relPath.replace(/\\/g, '/');
    const facts = factsMap.get(`${i}:${normalized}`);
    if (!facts) continue;

    const isCrateRoot = normalized === 'crates/auriga-node/src/lib.rs';
    const isGateway =
      normalized === 'crates/auriga-node/src/gateway.rs' ||
      normalized.startsWith('crates/auriga-node/src/gateway/');
    const isKernel =
      normalized === 'crates/auriga-node/src/kernel.rs' ||
      normalized.startsWith('crates/auriga-node/src/kernel/');
    const isKernelStore =
      normalized === 'crates/auriga-node/src/kernel/store.rs' ||
      normalized.startsWith('crates/auriga-node/src/kernel/store/');
    const isDomains =
      normalized === 'crates/auriga-node/src/domains.rs' ||
      normalized.startsWith('crates/auriga-node/src/domains/');
    const isBootstrapPlugins =
      normalized === 'crates/auriga-node/src/bootstrap/plugins.rs' ||
      normalized === 'crates/auriga-node/src/bootstrap/plugins/mod.rs';

    // 审查 #7 修复：禁止 crate 根（lib.rs）通过 `pub use` 重导出上层模块成员，切断 `kernel -> crate::ReexportedGatewayType` 绕道
    if (isCrateRoot) {
      const reexportedLayers = new Set(['gateway', 'domains', 'bootstrap']);
      let hasForbiddenRootReexport = false;
      for (const useDecl of facts.prodUses) {
        if (!/^pub(?:\s*\([^)]*\))?\s+use\b/.test(useDecl.trim())) continue;
        for (const leaf of expandRustUseDeclaration(useDecl)) {
          const segs = splitRustPathSegments(leaf);
          const first = segs[0] === 'crate' ? (segs[1] ?? '') : (segs[0] ?? '');
          if (reexportedLayers.has(first)) {
            hasForbiddenRootReexport = true;
            break;
          }
        }
        if (hasForbiddenRootReexport) break;
      }
      if (hasForbiddenRootReexport) {
        violations.push(
          `${normalized}: crate root must not pub-reexport gateway, domains, or bootstrap items`
        );
      }
    }

    if ((isKernel || isDomains || isGateway) && facts.hasPathAttribute) {
      violations.push(
        `${normalized}: #[path = "..."] module remounting is forbidden inside layered auriga-node modules`
      );
    }

    if (!isGateway && rustFactsReferenceCrate(facts, httpCrates)) {
      violations.push(
        `${normalized}: HTTP framework usage is restricted to crates/auriga-node/src/gateway/`
      );
    }

    if (!isKernelStore && rustFactsReferenceCrate(facts, sqliteCrates)) {
      violations.push(
        `${normalized}: rusqlite usage is restricted to crates/auriga-node/src/kernel/store/`
      );
    }

    if (
      isKernel &&
      rustFactsReferenceForbiddenNodeModule(facts, normalized, ['domains', 'gateway', 'bootstrap'])
    ) {
      violations.push(
        `${normalized}: kernel modules must not depend on domains, gateway, or bootstrap`
      );
    }

    if (
      isDomains &&
      rustFactsReferenceForbiddenNodeModule(facts, normalized, ['gateway', 'bootstrap'])
    ) {
      violations.push(`${normalized}: domain modules must not depend on gateway or bootstrap`);
    }

    if (isGateway && rustFactsReferenceForbiddenNodeModule(facts, normalized, ['bootstrap'])) {
      violations.push(`${normalized}: gateway modules must not depend on bootstrap`);
    }

    if (!isBootstrapPlugins) {
      if (
        rustFactsReferenceCrate(facts, builtinCrates) ||
        facts.prodForbiddenIdents.some((id) => builtinCrates.includes(id))
      ) {
        violations.push(
          `${normalized}: concrete builtin plugin crate imports are restricted to crates/auriga-node/src/bootstrap/plugins.rs`
        );
      }
      if (facts.prodStrings.some((s) => s === 'builtin.codex' || s === 'builtin.pi')) {
        violations.push(
          `${normalized}: hardcoded builtin driver branching is forbidden outside bootstrap/plugins.rs`
        );
      }
    }
  }

  for (let j = 0; j < harnessRustFiles.length; j += 1) {
    const file = harnessRustFiles[j];
    if (!file) continue;
    const normalized = file.relPath.replace(/\\/g, '/');
    const facts = factsMap.get(`${nodeRustFiles.length + j}:${normalized}`);
    if (!facts) continue;

    if (
      rustFactsReferenceCrate(facts, ['auriga_plugin_codex', 'auriga_plugin_pi']) ||
      facts.prodForbiddenIdents.some(
        (id) => id === 'auriga_plugin_codex' || id === 'auriga_plugin_pi'
      )
    ) {
      violations.push(`${normalized}: auriga-harness must not import concrete builtin plugins`);
    }
    if (facts.prodStrings.some((s) => s === 'builtin.codex' || s === 'builtin.pi')) {
      violations.push(
        `${normalized}: auriga-harness must remain brand-agnostic without hardcoded builtin driver IDs`
      );
    }
  }

  return violations;
}

/**
 * 剥离括号、类型断言、非空断言与 `await` 包装，还原底层 AST 表达式（并报告是否含非空断言 `!`）。
 * @param {ts.Expression} expr
 * @returns {{ unwrapped: ts.Expression, hasNonNullAssertion: boolean }}
 */
function unwrapTsExpressionInfo(expr) {
  let current = expr;
  let hasNonNullAssertion = false;
  while (
    ts.isParenthesizedExpression(current) ||
    ts.isAsExpression(current) ||
    ts.isSatisfiesExpression(current) ||
    ts.isTypeAssertionExpression(current) ||
    ts.isNonNullExpression(current)
  ) {
    if (ts.isNonNullExpression(current)) hasNonNullAssertion = true;
    current = current.expression;
  }
  return { unwrapped: current, hasNonNullAssertion };
}

/**
 * 提取字符串或无插值模板字面量的静态文本值。
 * @param {ts.Expression | undefined} expr
 * @returns {string | null}
 */
function getStaticStringValue(expr) {
  if (!expr) return null;
  const { unwrapped } = unwrapTsExpressionInfo(expr);
  if (ts.isStringLiteral(unwrapped) || ts.isNoSubstitutionTemplateLiteral(unwrapped)) {
    return unwrapped.text;
  }
  return null;
}

/**
 * 提取对象属性名（支持标识符、字符串字面量、无插值模板字面量与静态计算属性名 `['locks']`）。
 * @param {ts.PropertyName | undefined} nameNode
 * @returns {string | null}
 */
function getPropertyNameText(nameNode) {
  if (!nameNode) return null;
  if (
    ts.isIdentifier(nameNode) ||
    ts.isStringLiteral(nameNode) ||
    ts.isNoSubstitutionTemplateLiteral(nameNode)
  ) {
    return nameNode.text;
  }
  if (ts.isComputedPropertyName(nameNode)) {
    return getStaticStringValue(nameNode.expression);
  }
  return null;
}

/**
 * 按文件扩展名选择 TypeScript 解析器 ScriptKind（支持 `.cjs` 与大小写不敏感扩展名，R3-F10 修复）。
 * @param {string} relPath
 * @returns {ts.ScriptKind}
 */
function getScriptKind(relPath) {
  const ext = extname(relPath).toLowerCase();
  if (ext === '.tsx') return ts.ScriptKind.TSX;
  if (ext === '.ts' || ext === '.mts' || ext === '.cts') return ts.ScriptKind.TS;
  if (ext === '.jsx') return ts.ScriptKind.JSX;
  return ts.ScriptKind.JS;
}

/**
 * 提取 JS/TS/CJS 源码中的全部模块导入/导出/动态 `import()`/`require()`/`createRequire` 说明符字符串：
 * 完整覆盖 `process.getBuiltinModule('node:module')`、`await import('node:module')`、对象解构
 * `const { createRequire: mk } = mod`、先声明后赋值与二次别名 `const r2 = r1`（R2-F10 / R3-F11 修复）。
 * @param {string} relPath
 * @param {string} content
 * @returns {string[]}
 */
function extractJsModuleSpecifiers(relPath, content) {
  const sourceFile = ts.createSourceFile(
    relPath,
    content,
    ts.ScriptTarget.Latest,
    true,
    getScriptKind(relPath)
  );
  /** @type {Set<string>} */
  const moduleNamespaceIds = new Set();
  /** @type {Set<string>} */
  const createRequireFactories = new Set(['createRequire']);
  /** @type {Set<string>} */
  const requireAliases = new Set(['require']);

  /**
   * 剥离 `await` 与括号断言。
   * @param {ts.Expression} expr
   * @returns {ts.Expression}
   */
  function unwrapValueExpr(expr) {
    let cur = unwrapTsExpressionInfo(expr).unwrapped;
    while (ts.isAwaitExpression(cur)) {
      cur = unwrapTsExpressionInfo(cur.expression).unwrapped;
    }
    return cur;
  }

  /**
   * 判断表达式是否解析为 Node 内置 `module` / `node:module` 命名空间。
   * @param {ts.Expression} expr
   * @returns {boolean}
   */
  function isNodeModuleNamespaceExpr(expr) {
    const cur = unwrapValueExpr(expr);
    if (ts.isIdentifier(cur)) {
      return moduleNamespaceIds.has(cur.text);
    }
    if (ts.isCallExpression(cur) && cur.arguments.length >= 1) {
      const arg0 = getStaticStringValue(cur.arguments[0]);
      if (arg0 !== 'module' && arg0 !== 'node:module') return false;
      if (cur.expression.kind === ts.SyntaxKind.ImportKeyword) return true;
      const callee = unwrapTsExpressionInfo(cur.expression).unwrapped;
      if (ts.isIdentifier(callee) && requireAliases.has(callee.text)) return true;
      if (
        ts.isPropertyAccessExpression(callee) &&
        callee.name.text === 'getBuiltinModule' &&
        ts.isIdentifier(unwrapTsExpressionInfo(callee.expression).unwrapped)
      ) {
        return true;
      }
    }
    return false;
  }

  /**
   * 判断表达式是否指向 `createRequire` 工厂函数本身（未调用）。
   * @param {ts.Expression} expr
   * @returns {boolean}
   */
  function isCreateRequireFactoryExpr(expr) {
    const cur = unwrapValueExpr(expr);
    if (ts.isIdentifier(cur)) return createRequireFactories.has(cur.text);
    if (
      ts.isPropertyAccessExpression(cur) &&
      cur.name.text === 'createRequire' &&
      isNodeModuleNamespaceExpr(cur.expression)
    ) {
      return true;
    }
    if (
      ts.isElementAccessExpression(cur) &&
      getStaticStringValue(cur.argumentExpression) === 'createRequire' &&
      isNodeModuleNamespaceExpr(cur.expression)
    ) {
      return true;
    }
    return false;
  }

  /**
   * 判断表达式是否为 `createRequire(...)` 或 `<moduleNs>.createRequire(...)` 调用结果（返回 require 函数）。
   * @param {ts.Expression} expr
   * @returns {boolean}
   */
  function isCreateRequireCall(expr) {
    const cur = unwrapValueExpr(expr);
    if (!ts.isCallExpression(cur)) return false;
    const callee = unwrapTsExpressionInfo(cur.expression).unwrapped;
    if (isCreateRequireFactoryExpr(callee)) return true;
    if (ts.isPropertyAccessExpression(callee) && callee.name.text === 'createRequire') {
      return true;
    }
    if (
      ts.isElementAccessExpression(callee) &&
      getStaticStringValue(callee.argumentExpression) === 'createRequire'
    ) {
      return true;
    }
    return false;
  }

  /**
   * 从 `import` 声明收集初始绑定。
   * @param {ts.Node} node
   */
  function collectImports(node) {
    if (ts.isImportDeclaration(node) && node.importClause) {
      const modSpec = getStaticStringValue(node.moduleSpecifier);
      if (modSpec === 'module' || modSpec === 'node:module') {
        if (node.importClause.name) moduleNamespaceIds.add(node.importClause.name.text);
        const named = node.importClause.namedBindings;
        if (named && ts.isNamespaceImport(named)) {
          moduleNamespaceIds.add(named.name.text);
        } else if (named && ts.isNamedImports(named)) {
          for (const elem of named.elements) {
            const importedName = elem.propertyName ? elem.propertyName.text : elem.name.text;
            if (importedName === 'createRequire') {
              createRequireFactories.add(elem.name.text);
            }
          }
        }
      }
    }
    ts.forEachChild(node, collectImports);
  }
  collectImports(sourceFile);

  // 迭代收敛追踪赋值、解构与二次别名（`let r; r = ...`, `const { createRequire: mk } = mod`, `const r2 = r1`）
  let changed = true;
  let guardIter = 0;
  while (changed && guardIter < 8) {
    changed = false;
    guardIter += 1;

    /**
     * @param {ts.BindingName | ts.Expression} lhs
     * @param {ts.Expression} rhs
     */
    function propagateBinding(lhs, rhs) {
      const unwrappedRhs = unwrapValueExpr(rhs);
      if (ts.isIdentifier(lhs)) {
        const id = lhs.text;
        if (isNodeModuleNamespaceExpr(unwrappedRhs) && !moduleNamespaceIds.has(id)) {
          moduleNamespaceIds.add(id);
          changed = true;
        }
        if (isCreateRequireFactoryExpr(unwrappedRhs) && !createRequireFactories.has(id)) {
          createRequireFactories.add(id);
          changed = true;
        }
        const isReqVal =
          isCreateRequireCall(unwrappedRhs) ||
          (ts.isIdentifier(unwrappedRhs) && requireAliases.has(unwrappedRhs.text));
        if (isReqVal && !requireAliases.has(id)) {
          requireAliases.add(id);
          changed = true;
        }
      } else if (ts.isObjectBindingPattern(lhs) && isNodeModuleNamespaceExpr(unwrappedRhs)) {
        for (const elem of lhs.elements) {
          const propName = elem.propertyName
            ? getPropertyNameText(elem.propertyName)
            : ts.isIdentifier(elem.name)
              ? elem.name.text
              : null;
          if (propName === 'createRequire' && ts.isIdentifier(elem.name)) {
            if (!createRequireFactories.has(elem.name.text)) {
              createRequireFactories.add(elem.name.text);
              changed = true;
            }
          }
        }
      }
    }

    /** @param {ts.Node} node */
    function walkAliases(node) {
      if (ts.isVariableDeclaration(node) && node.initializer) {
        propagateBinding(node.name, node.initializer);
      } else if (
        ts.isBinaryExpression(node) &&
        node.operatorToken.kind === ts.SyntaxKind.EqualsToken
      ) {
        propagateBinding(node.left, node.right);
      }
      ts.forEachChild(node, walkAliases);
    }
    walkAliases(sourceFile);
  }

  /** @type {string[]} */
  const specifiers = [];

  /** @param {ts.Node} node */
  function visit(node) {
    if (
      (ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) &&
      node.moduleSpecifier
    ) {
      const value = getStaticStringValue(node.moduleSpecifier);
      if (value !== null) specifiers.push(value);
    } else if (ts.isCallExpression(node) && node.arguments.length >= 1) {
      const isDynamicImport = node.expression.kind === ts.SyntaxKind.ImportKeyword;
      const callee = unwrapTsExpressionInfo(node.expression).unwrapped;
      const isRequireAliasCall = ts.isIdentifier(callee) && requireAliases.has(callee.text);
      const isChainedCreateRequire = isCreateRequireCall(callee);
      if (isDynamicImport || isRequireAliasCall || isChainedCreateRequire) {
        const value = getStaticStringValue(node.arguments[0]);
        if (value !== null) specifiers.push(value);
      }
    }
    ts.forEachChild(node, visit);
  }

  visit(sourceFile);
  return specifiers;
}

/**
 * 校验 Harness 安全与 Prompt Cache 静态护栏（基于 Tree-sitter Rust AST 与 TS AST）：
 * - `auriga-plugin-spi` 严禁引入 `system_prompt` 注入类字段；
 * - Pi 插件、私有宿主与节点源码严禁出现 `switch_session` 或 Pi SDK 驼峰 `switchSession`；
 * - Pi 私有宿主（含 `.mjs`/`.js`/`.cjs`）严禁经包名、子路径、相对路径或 `createRequire` 导入前端/React/Tauri。
 * @param {Array<{ relPath: string, content: string }>} spiSources
 * @param {Array<{ relPath: string, content: string }>} piAndNodeSources
 * @param {Array<{ relPath: string, content: string }>} piHostScripts
 * @param {string} [rootDir]
 * @returns {string[]}
 */
export function validateHarnessSafetyAndCacheGuards(
  spiSources,
  piAndNodeSources,
  piHostScripts,
  rootDir = process.cwd()
) {
  /** @type {string[]} */
  const violations = [];

  const rustPiAndNode = piAndNodeSources.filter((f) => extname(f.relPath).toLowerCase() === '.rs');
  const jsPiAndNode = piAndNodeSources.filter((f) => extname(f.relPath).toLowerCase() !== '.rs');
  const batchFiles = [...spiSources, ...rustPiAndNode];
  const factsMap = analyzeRustFilesBatch(batchFiles);

  for (let i = 0; i < spiSources.length; i += 1) {
    const file = spiSources[i];
    if (!file) continue;
    const facts = factsMap.get(`${i}:${file.relPath.replace(/\\/g, '/')}`);
    if (facts?.prodForbiddenIdents.includes('system_prompt')) {
      violations.push(
        `${file.relPath}: auriga-plugin-spi must not expose system_prompt injection fields`
      );
    }
  }

  for (let j = 0; j < rustPiAndNode.length; j += 1) {
    const file = rustPiAndNode[j];
    if (!file) continue;
    const facts = factsMap.get(`${spiSources.length + j}:${file.relPath.replace(/\\/g, '/')}`);
    if (!facts) continue;
    const hasSwitchIdent = facts.prodForbiddenIdents.some(
      (id) => id === 'switch_session' || id === 'switchSession'
    );
    const hasSwitchString = facts.prodStrings.some((s) =>
      /\bswitch_session\b|\bswitchSession\b/.test(s)
    );
    if (hasSwitchIdent || hasSwitchString) {
      violations.push(`${file.relPath}: forbidden Pi switch_session / switchSession usage`);
    }
  }

  for (const file of jsPiAndNode) {
    const noComments = stripJsComments(file.content);
    if (/\bswitch_session\b|\bswitchSession\b/.test(noComments)) {
      violations.push(`${file.relPath}: forbidden Pi switch_session / switchSession usage`);
    }
  }

  const normalizedRoot = resolve(rootDir).replace(/\\/g, '/').toLowerCase();
  for (const file of piHostScripts) {
    const specifiers = extractJsModuleSpecifiers(file.relPath, file.content);
    for (const spec of specifiers) {
      if (
        spec.startsWith('@auriga/') ||
        spec.startsWith('@tauri-apps/') ||
        spec === 'react' ||
        spec.startsWith('react/') ||
        spec === 'react-dom' ||
        spec.startsWith('react-dom/') ||
        /(?:^|\/)(?:packages|apps)\//.test(spec)
      ) {
        violations.push(
          `${file.relPath}: Pi private host must stay Node-only without frontend/React/Tauri imports (${spec})`
        );
        continue;
      }
      if (spec.startsWith('.')) {
        const resolvedAbs = resolve(dirname(join(rootDir, file.relPath)), spec)
          .replace(/\\/g, '/')
          .toLowerCase();
        if (
          resolvedAbs.startsWith(`${normalizedRoot}/packages/`) ||
          resolvedAbs.startsWith(`${normalizedRoot}/apps/`)
        ) {
          violations.push(
            `${file.relPath}: Pi private host must not import frontend workspace files via relative path (${spec})`
          );
        }
      }
    }
  }

  return violations;
}

/**
 * 使用 TypeScript AST 校验前端源码：严禁对 `'builtin.codex'` / `'builtin.pi'` 编写条件硬编码分支，
 * 同时严禁通过静态 `import`、动态 `import()`、`require()` 或 `createRequire` 导入 `crates/plugins/` 下私有宿主脚本。
 * @param {Array<{ relPath: string, content: string }>} files
 * @param {string} [rootDir]
 * @returns {string[]}
 */
export function validateNoFrontendBrandHardcoding(files, rootDir = process.cwd()) {
  /** @type {string[]} */
  const violations = [];
  const forbiddenBrandLiterals = new Set(['builtin.codex', 'builtin.pi']);
  const normalizedRoot = resolve(rootDir).replace(/\\/g, '/').toLowerCase();

  for (const file of files) {
    const normalized = file.relPath.replace(/\\/g, '/');
    const sourceFile = ts.createSourceFile(
      normalized,
      file.content,
      ts.ScriptTarget.Latest,
      true,
      getScriptKind(normalized)
    );
    let reportedBrand = false;

    /** @param {ts.Node} node */
    function visit(node) {
      if (
        !reportedBrand &&
        (ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node)) &&
        forbiddenBrandLiterals.has(node.text)
      ) {
        reportedBrand = true;
        violations.push(
          `${normalized}: frontend must render capabilities from DriverCapabilities instead of hardcoding "${node.text}"`
        );
      }
      ts.forEachChild(node, visit);
    }
    visit(sourceFile);

    const specifiers = extractJsModuleSpecifiers(normalized, file.content);
    for (const spec of specifiers) {
      let forbidden = /crates\/plugins\/|auriga-pi-host/.test(spec);
      if (!forbidden && spec.startsWith('.')) {
        const resolvedAbs = resolve(dirname(join(rootDir, normalized)), spec)
          .replace(/\\/g, '/')
          .toLowerCase();
        if (resolvedAbs.startsWith(`${normalizedRoot}/crates/plugins/`)) {
          forbidden = true;
        }
      }
      if (forbidden) {
        violations.push(
          `${normalized}: frontend must not import backend plugin host scripts (${spec})`
        );
      }
    }
  }

  return violations;
}

/**
 * 阶段 1 零阶段 2/3 空壳防线（同时拦截目录与任意 `.rs`/`.ts`/`.tsx`/`.js`/`.mjs`/`.cjs`/`.jsx`/`.mts`/`.cts` 单文件空壳，R3-F10 修复）。
 * @param {string} rootDir
 * @param {1 | 2 | 3} [activeStage]
 * @returns {string[]}
 */
export function validateNoPrematureStage23Shells(rootDir, activeStage = 1) {
  /** @type {string[]} */
  const violations = [];
  const stage2Ext = ['', '.ts', '.tsx', '.js', '.mjs', '.cjs', '.jsx', '.mts', '.cts'];
  const checks = [];
  if (activeStage < 2) {
    checks.push(
      { rel: 'crates/auriga-node/src/domains/collaboration', stage: 'stage 2' },
      { rel: 'crates/auriga-node/src/domains/collaboration.rs', stage: 'stage 2' },
      ...stage2Ext.map((ext) => ({
        rel: `packages/auriga-ui/src/features/rooms${ext}`,
        stage: 'stage 2',
      }))
    );
  }
  if (activeStage < 3) {
    checks.push(
      { rel: 'crates/auriga-node/src/domains/workflow', stage: 'stage 3' },
      { rel: 'crates/auriga-node/src/domains/workflow.rs', stage: 'stage 3' },
      ...stage2Ext.map((ext) => ({
        rel: `packages/auriga-ui/src/features/workflows${ext}`,
        stage: 'stage 3',
      }))
    );
  }
  for (const item of checks) {
    if (existsSync(join(rootDir, item.rel))) {
      violations.push(
        `${item.rel}: premature ${item.stage} shell is forbidden during stage ${activeStage}`
      );
    }
  }
  return violations;
}

/**
 * 深度遍历 `parse5` 标准 HTML5 DOM 树并对每个元素节点执行回调（免疫引号内 `>`、`</script >` 与 `data-src`，R3-F7 修复）。
 * @param {any} node
 * @param {(el: { nodeName: string, attrs?: Array<{ name: string, value: string }>, childNodes?: any[] }) => void} visitor
 */
function walkHtmlTree(node, visitor) {
  if (!node || typeof node !== 'object') return;
  if (typeof node.nodeName === 'string' && !node.nodeName.startsWith('#')) {
    visitor(node);
  }
  if (Array.isArray(node.childNodes)) {
    for (const child of node.childNodes) {
      walkHtmlTree(child, visitor);
    }
  }
  if (node.content) {
    walkHtmlTree(node.content, visitor);
  }
}

/**
 * 使用 WHATWG HTML5 标准解析器 `parse5` 从 HTML 中提取全部无 `src` 属性的内联 `<script>` 内容（F16 / R2-F8 / R3-F7 修复）。
 * @param {string} htmlRelPath
 * @param {string} htmlContent
 * @returns {Array<{ relPath: string, content: string }>}
 */
export function extractInlineScriptsFromHtml(htmlRelPath, htmlContent) {
  const document = parseHtml(htmlContent);
  /** @type {Array<{ relPath: string, content: string }>} */
  const scripts = [];
  let index = 0;

  walkHtmlTree(document, (el) => {
    if (el.nodeName.toLowerCase() !== 'script') return;
    const hasSrc = (el.attrs ?? []).some((attr) => attr.name.toLowerCase() === 'src');
    if (hasSrc) return;
    const body = (el.childNodes ?? [])
      .filter((child) => child?.nodeName === '#text' && typeof child.value === 'string')
      .map((child) => child.value)
      .join('')
      .trim();
    if (!body) return;
    index += 1;
    scripts.push({
      relPath: `${htmlRelPath.replace(/\\/g, '/')}#inline-script-${index}.js`,
      content: body,
    });
  });

  return scripts;
}

/**
 * 使用 TypeScript AST 从 JS/TS 模块中提取真实顶层 `export const <name> = "..."` 字符串字面量（免疫注释与单双引号差异）。
 * @param {string} relPath
 * @param {string} content
 * @param {string} constName
 * @returns {string | null}
 */
export function extractExportedTsConstString(relPath, content, constName) {
  const sourceFile = ts.createSourceFile(
    relPath,
    content,
    ts.ScriptTarget.Latest,
    true,
    getScriptKind(relPath)
  );
  for (const stmt of sourceFile.statements) {
    if (!ts.isVariableStatement(stmt)) continue;
    const isExported = Boolean(
      stmt.modifiers?.some((mod) => mod.kind === ts.SyntaxKind.ExportKeyword)
    );
    if (!isExported) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (ts.isIdentifier(decl.name) && decl.name.text === constName && decl.initializer) {
        return getStaticStringValue(decl.initializer);
      }
    }
  }
  return null;
}

/**
 * 基于 Tree-sitter Rust AST 仅从模块顶层（`inside: source_file`）提取 `pub const <name>: &[ 'static ] str = "..."`，
 * 彻底免疫注释、`#[doc = r#"..."#]` 与私有子模块 `mod legacy { ... }` 遮蔽（F17 / R2-F12 / R3-F13 修复）。
 * @param {string} rustSource
 * @param {string} constName
 * @returns {string | null}
 */
export function extractRustPubConstStr(rustSource, constName) {
  return analyzeRustSource(rustSource).topLevelPubConstStrs.get(constName) ?? null;
}

/**
 * 校验除 `auriga-platform` 外的全部 Cargo target 入口文件均在顶部声明 `#![forbid(unsafe_code)]`。
 * @param {Array<{ crateName: string, targetName: string, kind: string[], srcPath: string, content: string }>} targets
 * @returns {string[]}
 */
export function validateForbidUnsafeTargets(targets) {
  /** @type {string[]} */
  const violations = [];
  for (const target of targets) {
    if (target.crateName === 'auriga-platform') continue;
    if (!target.content.trimStart().startsWith('#![forbid(unsafe_code)]')) {
      violations.push(
        `${target.srcPath} (${target.crateName}/${target.targetName}): missing leading #![forbid(unsafe_code)]`
      );
    }
  }
  return violations;
}

/**
 * 校验纯净 Web 包是否违规引入 Tauri 依赖或导入（含 Tauri 2 `__TAURI_INTERNALS__`，R3-F12 修复）。
 * @param {string} packageLabel
 * @param {Record<string, unknown>} packageJson
 * @param {Array<{ path: string, content: string }>} sourceFiles
 * @returns {string[]}
 */
export function validateWebNoTauriBoundary(packageLabel, packageJson, sourceFiles) {
  /** @type {string[]} */
  const violations = [];
  for (const field of ['dependencies', 'devDependencies', 'optionalDependencies', 'peerDependencies']) {
    const record = /** @type {Record<string, string> | undefined} */ (packageJson[field]);
    if (!record) continue;
    for (const [depName, depSpec] of Object.entries(record)) {
      if (
        depName.startsWith('@tauri-apps/') ||
        (typeof depSpec === 'string' && /^npm:@tauri-apps\//i.test(depSpec.trim()))
      ) {
        violations.push(
          `${packageLabel}: forbidden Tauri dependency "${depName}" (${depSpec}) in ${field}`
        );
      }
    }
  }
  for (const file of sourceFiles) {
    const codeOnly = stripJsComments(file.content);
    if (TAURI_FORBIDDEN_PATTERN.test(codeOnly)) {
      violations.push(`${file.path}: forbidden Tauri reference in pure web/shared package`);
    }
  }
  return violations;
}

/**
 * 在真实沙箱 VM 中执行 Service Worker 脚本（保证 `self === globalThis` 且提供标准 `caches`/`fetch`
 * 全局对象，同步捕获 `addEventListener('fetch')`、`self.onfetch`、`globalThis.onfetch` 与裸 `onfetch`），
 * 验证 `/api/` 与非 GET 请求绝不触发 `respondWith`（R2-F11 / R3-F6 / R4-F12 修复）。
 * @param {string} swSource
 * @param {string} label
 * @returns {string[]}
 */
export function validateServiceWorkerBehavior(swSource, label = 'apps/web/public/sw.js') {
  /** @type {string[]} */
  const violations = [];
  const codeOnly = stripJsComments(swSource);
  if (!codeOnly.includes("!== 'GET'") && !codeOnly.includes('!== "GET"')) {
    violations.push(`${label}: missing explicit non-GET bypass guard`);
  }
  if (!codeOnly.includes("startsWith('/api/')") && !codeOnly.includes('startsWith("/api/")')) {
    violations.push(`${label}: missing explicit /api/ bypass guard`);
  }

  /** @type {Array<(event: any) => void>} */
  const fetchHandlers = [];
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
      if (type === 'fetch') fetchHandlers.push(cb);
    },
  };
  swGlobal.self = swGlobal;
  swGlobal.globalThis = swGlobal;

  try {
    runInNewContext(swSource, swGlobal);
  } catch (error) {
    violations.push(`${label}: failed to evaluate Service Worker script (${String(error)})`);
    return violations;
  }

  if (typeof swGlobal.onfetch === 'function') {
    fetchHandlers.push(swGlobal.onfetch);
  }

  if (fetchHandlers.length === 0) {
    violations.push(`${label}: did not register a fetch event listener`);
    return violations;
  }

  const bypassCases = [
    ['GET', '/api/v1/sessions'],
    ['GET', '/api/v1/events/ws?ticket=abc'],
    ['POST', '/submit'],
    ['PUT', '/api/v1/approvals/1'],
    ['DELETE', '/assets/app.js'],
  ];

  for (const [method, reqPath] of bypassCases) {
    for (let index = 0; index < fetchHandlers.length; index += 1) {
      const handler = fetchHandlers[index];
      if (!handler) continue;
      let intercepted = false;
      try {
        handler({
          request: { method, url: `https://auriga.invalid${reqPath}` },
          respondWith() {
            intercepted = true;
          },
        });
      } catch (error) {
        violations.push(
          `${label}: fetch listener #${index + 1} threw for ${method} ${reqPath} (${String(error)})`
        );
        continue;
      }
      if (intercepted) {
        violations.push(
          `${label}: fetch listener #${index + 1} must bypass ${method} ${reqPath} without calling respondWith`
        );
      }
    }
  }

  return violations;
}

const WEB_APP_DISPLAY_MODES = new Set([
  'standalone',
  'fullscreen',
  'minimal-ui',
  'browser',
  'window-controls-overlay',
]);

/**
 * 依据 W3C Web App Manifest 内容特征判断任意 JSON 文件是否为 PWA 清单。
 * @param {string} jsonContent
 * @returns {boolean}
 */
export function isWebAppManifestJson(jsonContent) {
  /** @type {unknown} */
  let parsed;
  try {
    // R4-F10：先剥离前导 UTF-8 BOM，防止带 BOM 的合法 PWA 清单逃过 JSON.parse
    parsed = JSON.parse(jsonContent.replace(/^\uFEFF/, ''));
  } catch {
    return false;
  }
  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return false;
  const obj = /** @type {Record<string, unknown>} */ (parsed);

  if (typeof obj.start_url === 'string') return true;

  const hasDisplayMode =
    typeof obj.display === 'string' && WEB_APP_DISPLAY_MODES.has(obj.display.toLowerCase());
  const hasAppMeta =
    typeof obj.name === 'string' ||
    typeof obj.short_name === 'string' ||
    Array.isArray(obj.icons) ||
    typeof obj.scope === 'string' ||
    typeof obj.theme_color === 'string' ||
    typeof obj.background_color === 'string';
  if (hasDisplayMode && hasAppMeta) return true;

  if (
    typeof obj.short_name === 'string' &&
    (Array.isArray(obj.icons) ||
      typeof obj.theme_color === 'string' ||
      typeof obj.background_color === 'string')
  ) {
    return true;
  }

  return false;
}

/**
 * 判断 AST 表达式是否指向 `navigator`（支持同文件直接别名、`||`/`??`/`&&` 与三元表达式，R3-F9 / R4-F9 修复）。
 * @param {ts.Expression} expr
 * @param {Set<string>} [navigatorAliases]
 * @returns {boolean}
 */
function isNavigatorTarget(expr, navigatorAliases) {
  const { unwrapped } = unwrapTsExpressionInfo(expr);
  if (ts.isIdentifier(unwrapped)) {
    return unwrapped.text === 'navigator' || Boolean(navigatorAliases?.has(unwrapped.text));
  }
  if (ts.isPropertyAccessExpression(unwrapped) && unwrapped.name.text === 'navigator') {
    return true;
  }
  if (
    ts.isElementAccessExpression(unwrapped) &&
    getStaticStringValue(unwrapped.argumentExpression) === 'navigator'
  ) {
    return true;
  }
  if (
    ts.isBinaryExpression(unwrapped) &&
    (unwrapped.operatorToken.kind === ts.SyntaxKind.BarBarToken ||
      unwrapped.operatorToken.kind === ts.SyntaxKind.QuestionQuestionToken ||
      unwrapped.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken)
  ) {
    return (
      isNavigatorTarget(unwrapped.left, navigatorAliases) ||
      isNavigatorTarget(unwrapped.right, navigatorAliases)
    );
  }
  if (ts.isConditionalExpression(unwrapped)) {
    return (
      isNavigatorTarget(unwrapped.whenTrue, navigatorAliases) ||
      isNavigatorTarget(unwrapped.whenFalse, navigatorAliases)
    );
  }
  return false;
}

/**
 * 判断表达式是否为包含 `navigator` 元素的可迭代目标（如 `[navigator]`、`new Set([navigator])`）。
 * @param {ts.Expression} expr
 * @param {Set<string>} [navigatorAliases]
 * @returns {boolean}
 */
function isNavigatorIterable(expr, navigatorAliases) {
  const { unwrapped } = unwrapTsExpressionInfo(expr);
  if (ts.isArrayLiteralExpression(unwrapped)) {
    return unwrapped.elements.some(
      (el) => !ts.isOmittedExpression(el) && isNavigatorTarget(el, navigatorAliases)
    );
  }
  if (ts.isNewExpression(unwrapped) && unwrapped.arguments?.length) {
    return unwrapped.arguments.some((arg) => isNavigatorIterable(arg, navigatorAliases));
  }
  if (ts.isCallExpression(unwrapped) && unwrapped.arguments.length) {
    return unwrapped.arguments.some(
      (arg) => isNavigatorTarget(arg, navigatorAliases) || isNavigatorIterable(arg, navigatorAliases)
    );
  }
  return false;
}

/**
 * 递归检查解构绑定模式（对象/数组）是否提取了 `navigator.<targetProp>`（支持计算属性与嵌套解构，R3-F9 修复）。
 * @param {ts.BindingName} pattern
 * @param {boolean} insideNavigator
 * @param {string} targetProp
 * @returns {boolean}
 */
function bindingNameExtractsProp(pattern, insideNavigator, targetProp) {
  if (ts.isObjectBindingPattern(pattern)) {
    for (const elem of pattern.elements) {
      const propName = elem.propertyName
        ? getPropertyNameText(elem.propertyName)
        : ts.isIdentifier(elem.name)
          ? elem.name.text
          : null;
      if (insideNavigator && propName === targetProp) return true;
      if (ts.isObjectBindingPattern(elem.name) || ts.isArrayBindingPattern(elem.name)) {
        if (
          bindingNameExtractsProp(
            elem.name,
            insideNavigator || propName === 'navigator',
            targetProp
          )
        ) {
          return true;
        }
      }
    }
  } else if (ts.isArrayBindingPattern(pattern)) {
    for (const elem of pattern.elements) {
      if (ts.isOmittedExpression(elem)) continue;
      if (ts.isObjectBindingPattern(elem.name) || ts.isArrayBindingPattern(elem.name)) {
        if (bindingNameExtractsProp(elem.name, insideNavigator, targetProp)) return true;
      }
    }
  }
  return false;
}

/**
 * 递归检查解构赋值左值（对象/数组字面量）是否提取了 `navigator.<targetProp>`。
 * @param {ts.Expression} lhs
 * @param {boolean} insideNavigator
 * @param {string} targetProp
 * @returns {boolean}
 */
function assignPatternExtractsProp(lhs, insideNavigator, targetProp) {
  const { unwrapped } = unwrapTsExpressionInfo(lhs);
  if (ts.isObjectLiteralExpression(unwrapped)) {
    for (const prop of unwrapped.properties) {
      if (ts.isShorthandPropertyAssignment(prop)) {
        if (insideNavigator && prop.name.text === targetProp) return true;
      } else if (ts.isPropertyAssignment(prop)) {
        const propName = getPropertyNameText(prop.name);
        if (insideNavigator && propName === targetProp) return true;
        if (
          assignPatternExtractsProp(
            prop.initializer,
            insideNavigator || propName === 'navigator',
            targetProp
          )
        ) {
          return true;
        }
      }
    }
  } else if (ts.isArrayLiteralExpression(unwrapped)) {
    for (const elem of unwrapped.elements) {
      if (ts.isOmittedExpression(elem)) continue;
      if (assignPatternExtractsProp(elem, insideNavigator, targetProp)) return true;
    }
  }
  return false;
}

/**
 * 判断 AST 子树中是否提及指定标识符名称（用于判定 `if (... && lockManager)` 守卫条件）。
 * @param {ts.Node} root
 * @param {string} identName
 * @returns {boolean}
 */
function subtreeReferencesIdentifier(root, identName) {
  let found = false;
  /** @param {ts.Node} n */
  function scan(n) {
    if (found) return;
    if (ts.isIdentifier(n) && n.text === identName) {
      found = true;
      return;
    }
    ts.forEachChild(n, scan);
  }
  scan(root);
  return found;
}

/**
 * 判断白名单中对局部变量 `varName` 的无可选链属性访问（如 `lockManager.request(...)`）是否位于
 * 显式判空条件分支内（如 `if (strategy === '...' && lockManager)` 或 `lockManager && lockManager.request(...)`）。
 * @param {ts.Node} accessNode
 * @param {string} varName
 * @returns {boolean}
 */
function isGuardedByNullCheck(accessNode, varName) {
  let cur = accessNode;
  while (cur.parent) {
    const p = cur.parent;
    if (
      ts.isIfStatement(p) &&
      p.thenStatement === cur &&
      subtreeReferencesIdentifier(p.expression, varName)
    ) {
      return true;
    }
    if (
      ts.isBinaryExpression(p) &&
      p.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken &&
      p.right === cur &&
      subtreeReferencesIdentifier(p.left, varName)
    ) {
      return true;
    }
    if (
      ts.isConditionalExpression(p) &&
      p.whenTrue === cur &&
      subtreeReferencesIdentifier(p.condition, varName)
    ) {
      return true;
    }
    cur = p;
  }
  return false;
}

/**
 * 检查白名单内已通过 `?.locks` 访问得到的表达式外层是否紧跟非空断言 `!`、无可选链消费、
 * 解构赋值（含经 `||`/`??` 包装）或两步未判空解引用 `const l = runtime.navigator?.locks; l.request(...)`（R2-F7 / R3-F9 / R4-F9 修复）。
 * @param {ts.Node} locksNode
 * @returns {boolean}
 */
function hasUnsafeOuterAccessOnLocks(locksNode) {
  let current = locksNode;
  let parent = current.parent;
  while (
    parent &&
    (ts.isParenthesizedExpression(parent) ||
      ts.isAsExpression(parent) ||
      ts.isSatisfiesExpression(parent) ||
      ts.isTypeAssertionExpression(parent) ||
      (ts.isBinaryExpression(parent) &&
        (parent.operatorToken.kind === ts.SyntaxKind.BarBarToken ||
          parent.operatorToken.kind === ts.SyntaxKind.QuestionQuestionToken)))
  ) {
    current = parent;
    parent = current.parent;
  }
  if (!parent) return false;
  if (ts.isNonNullExpression(parent)) return true;
  if (
    ts.isVariableDeclaration(parent) &&
    parent.initializer === current &&
    (ts.isObjectBindingPattern(parent.name) || ts.isArrayBindingPattern(parent.name))
  ) {
    return true;
  }
  if (
    ts.isVariableDeclaration(parent) &&
    parent.initializer === current &&
    ts.isIdentifier(parent.name)
  ) {
    // 检查该局部变量在所属块/函数内是否被未判空直接消费（如 `l.request(...)`）
    const varName = parent.name.text;
    /** @type {ts.Node | undefined} */
    let scopeNode = parent.parent;
    while (
      scopeNode &&
      !ts.isBlock(scopeNode) &&
      !ts.isSourceFile(scopeNode) &&
      !ts.isFunctionLike(scopeNode)
    ) {
      scopeNode = scopeNode.parent;
    }
    if (scopeNode) {
      let foundUnsafeUse = false;
      /** @param {ts.Node} n */
      function scanUse(n) {
        if (foundUnsafeUse) return;
        if (
          (ts.isPropertyAccessExpression(n) || ts.isElementAccessExpression(n)) &&
          ts.isIdentifier(n.expression) &&
          n.expression.text === varName &&
          !n.questionDotToken &&
          !isGuardedByNullCheck(n, varName)
        ) {
          foundUnsafeUse = true;
          return;
        }
        ts.forEachChild(n, scanUse);
      }
      scanUse(scopeNode);
      if (foundUnsafeUse) return true;
    }
  }
  if (
    ts.isBinaryExpression(parent) &&
    parent.operatorToken.kind === ts.SyntaxKind.EqualsToken &&
    parent.right === current &&
    (ts.isObjectLiteralExpression(parent.left) || ts.isArrayLiteralExpression(parent.left))
  ) {
    return true;
  }
  if (
    (ts.isPropertyAccessExpression(parent) || ts.isElementAccessExpression(parent)) &&
    parent.expression === current &&
    !parent.questionDotToken
  ) {
    return true;
  }
  if (
    ts.isCallExpression(parent) &&
    parent.expression === current &&
    !parent.questionDotToken
  ) {
    return true;
  }
  return false;
}

/**
 * 统一 TS AST 检测：在源码中查找对 `navigator.<targetProp>` 的全部访问形态
 * （含直接变量别名 `const nav = navigator`、属性、下标、对象/数组/参数/IIFE/`for-of` 解构、逻辑/三元与 `Reflect.get`）（R3-F8 / R3-F9 / R4-F9 共用）。
 * @param {ts.SourceFile} sourceFile
 * @param {string} targetProp
 * @returns {Array<{ isSafeOptionalInWrapper: boolean }>}
 */
function findNavigatorPropertyAccesses(sourceFile, targetProp) {
  /** @type {Set<string>} */
  const navigatorAliases = new Set();

  // 轻量收集直接局部变量、默认参数与对象解构改名别名
  // （如 `const nav = navigator` / `const { navigator: nav } = globalThis`，审查 #8 修复）
  /** @param {ts.BindingName} pattern */
  function collectAliasesFromBinding(pattern) {
    if (ts.isObjectBindingPattern(pattern)) {
      for (const elem of pattern.elements) {
        const propName = elem.propertyName
          ? getPropertyNameText(elem.propertyName)
          : ts.isIdentifier(elem.name)
            ? elem.name.text
            : null;
        if (propName === 'navigator' && ts.isIdentifier(elem.name)) {
          navigatorAliases.add(elem.name.text);
        } else if (ts.isObjectBindingPattern(elem.name) || ts.isArrayBindingPattern(elem.name)) {
          collectAliasesFromBinding(elem.name);
        }
      }
    } else if (ts.isArrayBindingPattern(pattern)) {
      for (const elem of pattern.elements) {
        if (!ts.isOmittedExpression(elem)) {
          collectAliasesFromBinding(elem.name);
        }
      }
    }
  }

  /** @param {ts.Node} node */
  function collectNavAliases(node) {
    if (ts.isVariableDeclaration(node) || ts.isParameter(node)) {
      if (
        ts.isIdentifier(node.name) &&
        node.initializer &&
        isNavigatorTarget(node.initializer, navigatorAliases)
      ) {
        navigatorAliases.add(node.name.text);
      } else if (ts.isObjectBindingPattern(node.name) || ts.isArrayBindingPattern(node.name)) {
        collectAliasesFromBinding(node.name);
      }
    }
    ts.forEachChild(node, collectNavAliases);
  }
  collectNavAliases(sourceFile);

  /** @type {Array<{ isSafeOptionalInWrapper: boolean }>} */
  const hits = [];

  /** @param {ts.Node} node */
  function visit(node) {
    if (
      ts.isPropertyAccessExpression(node) &&
      node.name.text === targetProp &&
      isNavigatorTarget(node.expression, navigatorAliases)
    ) {
      const { hasNonNullAssertion } = unwrapTsExpressionInfo(node.expression);
      hits.push({
        isSafeOptionalInWrapper:
          Boolean(node.questionDotToken) &&
          !hasNonNullAssertion &&
          !hasUnsafeOuterAccessOnLocks(node),
      });
    } else if (
      ts.isElementAccessExpression(node) &&
      getStaticStringValue(node.argumentExpression) === targetProp &&
      isNavigatorTarget(node.expression, navigatorAliases)
    ) {
      const { hasNonNullAssertion } = unwrapTsExpressionInfo(node.expression);
      hits.push({
        isSafeOptionalInWrapper:
          Boolean(node.questionDotToken) &&
          !hasNonNullAssertion &&
          !hasUnsafeOuterAccessOnLocks(node),
      });
    } else if (
      ts.isVariableDeclaration(node) &&
      (ts.isObjectBindingPattern(node.name) || ts.isArrayBindingPattern(node.name))
    ) {
      const initNav = Boolean(
        node.initializer &&
          (isNavigatorTarget(node.initializer, navigatorAliases) ||
            isNavigatorIterable(node.initializer, navigatorAliases))
      );
      if (bindingNameExtractsProp(node.name, initNav, targetProp)) {
        hits.push({ isSafeOptionalInWrapper: false });
      }
    } else if (
      ts.isParameter(node) &&
      (ts.isObjectBindingPattern(node.name) || ts.isArrayBindingPattern(node.name))
    ) {
      const initNav = Boolean(
        node.initializer &&
          (isNavigatorTarget(node.initializer, navigatorAliases) ||
            isNavigatorIterable(node.initializer, navigatorAliases))
      );
      if (bindingNameExtractsProp(node.name, initNav, targetProp)) {
        hits.push({ isSafeOptionalInWrapper: false });
      }
    } else if (ts.isForOfStatement(node)) {
      const iterNav = isNavigatorIterable(node.expression, navigatorAliases);
      if (ts.isVariableDeclarationList(node.initializer)) {
        for (const decl of node.initializer.declarations) {
          if (
            (ts.isObjectBindingPattern(decl.name) || ts.isArrayBindingPattern(decl.name)) &&
            bindingNameExtractsProp(decl.name, iterNav, targetProp)
          ) {
            hits.push({ isSafeOptionalInWrapper: false });
            break;
          }
        }
      } else if (assignPatternExtractsProp(node.initializer, iterNav, targetProp)) {
        hits.push({ isSafeOptionalInWrapper: false });
      }
    } else if (ts.isCallExpression(node)) {
      const { unwrapped: callee } = unwrapTsExpressionInfo(node.expression);
      // 1. `Reflect.get(navigator, '<targetProp>')`
      if (
        node.arguments.length >= 2 &&
        ts.isPropertyAccessExpression(callee) &&
        ts.isIdentifier(callee.expression) &&
        callee.expression.text === 'Reflect' &&
        callee.name.text === 'get' &&
        node.arguments[0] &&
        isNavigatorTarget(node.arguments[0], navigatorAliases) &&
        getStaticStringValue(node.arguments[1]) === targetProp
      ) {
        hits.push({ isSafeOptionalInWrapper: false });
      }
      // 2. IIFE 立即调用函数参数解构 `(({ locks }) => ...)(navigator)`
      if (ts.isArrowFunction(callee) || ts.isFunctionExpression(callee)) {
        for (let i = 0; i < callee.parameters.length && i < node.arguments.length; i += 1) {
          const param = callee.parameters[i];
          const arg = node.arguments[i];
          if (
            param &&
            arg &&
            (ts.isObjectBindingPattern(param.name) || ts.isArrayBindingPattern(param.name)) &&
            (isNavigatorTarget(arg, navigatorAliases) || isNavigatorIterable(arg, navigatorAliases)) &&
            bindingNameExtractsProp(param.name, true, targetProp)
          ) {
            hits.push({ isSafeOptionalInWrapper: false });
            break;
          }
        }
      }
    } else if (
      ts.isBinaryExpression(node) &&
      node.operatorToken.kind === ts.SyntaxKind.EqualsToken &&
      (ts.isObjectLiteralExpression(node.left) || ts.isArrayLiteralExpression(node.left))
    ) {
      const rightNav =
        isNavigatorTarget(node.right, navigatorAliases) ||
        isNavigatorIterable(node.right, navigatorAliases);
      if (assignPatternExtractsProp(node.left, rightNav, targetProp)) {
        hits.push({ isSafeOptionalInWrapper: false });
      }
    }

    ts.forEachChild(node, visit);
  }

  visit(sourceFile);
  return hits;
}

/**
 * 基于 TS AST 检测桌面端脚本/内联脚本中的 Service Worker 访问与 `fetch`/`onfetch` 注册
 * （支持 `self`/`globalThis`/`window`/`this`、递归 `self.self` 及直接别名，R3-F8 / R4-F10 修复）。
 * @param {string} relPath
 * @param {string} content
 * @returns {string[]}
 */
function findDesktopPwaCodeViolations(relPath, content) {
  /** @type {string[]} */
  const violations = [];
  const sourceFile = ts.createSourceFile(
    relPath,
    content,
    ts.ScriptTarget.Latest,
    true,
    getScriptKind(relPath)
  );

  if (findNavigatorPropertyAccesses(sourceFile, 'serviceWorker').length > 0) {
    violations.push(`${relPath}: desktop code must not access navigator.serviceWorker`);
  }

  /** @type {Set<string>} */
  const swGlobalAliases = new Set(['self', 'globalThis', 'window']);

  /** @param {ts.Expression} expr @returns {boolean} */
  function isSwGlobalTarget(expr) {
    const { unwrapped } = unwrapTsExpressionInfo(expr);
    if (unwrapped.kind === ts.SyntaxKind.ThisKeyword) return true;
    if (ts.isIdentifier(unwrapped) && swGlobalAliases.has(unwrapped.text)) return true;
    if (
      ts.isPropertyAccessExpression(unwrapped) &&
      (unwrapped.name.text === 'self' ||
        unwrapped.name.text === 'globalThis' ||
        unwrapped.name.text === 'window') &&
      isSwGlobalTarget(unwrapped.expression)
    ) {
      return true;
    }
    return false;
  }

  /** @param {ts.Node} node */
  function collectSwGlobalAliases(node) {
    if (
      ts.isVariableDeclaration(node) &&
      ts.isIdentifier(node.name) &&
      node.initializer &&
      isSwGlobalTarget(node.initializer)
    ) {
      swGlobalAliases.add(node.name.text);
    }
    ts.forEachChild(node, collectSwGlobalAliases);
  }
  collectSwGlobalAliases(sourceFile);

  let reportedFetchHandler = false;

  /** @param {ts.Node} node */
  function visit(node) {
    if (reportedFetchHandler) return;

    // 1. `addEventListener('fetch', ...)` / `self.addEventListener(...)` / `this.addEventListener(...)` / `window.addEventListener(...)`
    if (ts.isCallExpression(node) && node.arguments.length >= 1) {
      const { unwrapped: callee } = unwrapTsExpressionInfo(node.expression);
      const isBareAdd = ts.isIdentifier(callee) && callee.text === 'addEventListener';
      const isMemberAdd =
        ((ts.isPropertyAccessExpression(callee) && callee.name.text === 'addEventListener') ||
          (ts.isElementAccessExpression(callee) &&
            getStaticStringValue(callee.argumentExpression) === 'addEventListener')) &&
        isSwGlobalTarget(callee.expression);
      if ((isBareAdd || isMemberAdd) && getStaticStringValue(node.arguments[0]) === 'fetch') {
        reportedFetchHandler = true;
        violations.push(
          `${relPath}: desktop code must not register Service Worker fetch handler`
        );
        return;
      }
    }

    // 2. `self.onfetch` / `globalThis.onfetch` / `window.onfetch` / `this.onfetch` / `self['onfetch']` / 裸 `onfetch = ...`
    if (
      ts.isPropertyAccessExpression(node) &&
      node.name.text === 'onfetch' &&
      isSwGlobalTarget(node.expression)
    ) {
      reportedFetchHandler = true;
      violations.push(`${relPath}: desktop code must not register Service Worker fetch handler`);
      return;
    }
    if (
      ts.isElementAccessExpression(node) &&
      getStaticStringValue(node.argumentExpression) === 'onfetch' &&
      isSwGlobalTarget(node.expression)
    ) {
      reportedFetchHandler = true;
      violations.push(`${relPath}: desktop code must not register Service Worker fetch handler`);
      return;
    }
    if (
      ts.isBinaryExpression(node) &&
      node.operatorToken.kind === ts.SyntaxKind.EqualsToken &&
      ts.isIdentifier(node.left) &&
      node.left.text === 'onfetch'
    ) {
      reportedFetchHandler = true;
      violations.push(`${relPath}: desktop code must not register Service Worker fetch handler`);
      return;
    }

    ts.forEachChild(node, visit);
  }

  visit(sourceFile);
  return violations;
}

/**
 * 校验桌面包静态源或构建目录不含任何 PWA manifest（`parse5` 真 HTML5 `<link rel>` 解析 + BOM 容错 `.json`/`.manifest` 内容识别）
 * 或 Service Worker（覆盖 `.js`/`.mjs`/`.cjs`/`.ts`/`.tsx` 及 HTML 内联 `<script>`）（R2-F9 / R3-F7 / R3-F8 / R3-F10 / R4-F10 修复）。
 * @param {Array<{ relPath: string, content: string }>} files
 * @returns {string[]}
 */
export function validateDesktopNoPwa(files) {
  /** @type {string[]} */
  const violations = [];
  for (const file of files) {
    const normalized = file.relPath.replace(/\\/g, '/');
    const name = basename(normalized);
    const ext = extname(name).toLowerCase();

    if (
      ext === '.webmanifest' ||
      /service[-_]?worker/i.test(name) ||
      /(?:^|[._-])sw(?:[._-]|$)/i.test(name)
    ) {
      violations.push(
        `${normalized}: desktop artifact must not include PWA manifest or Service Worker file`
      );
    }

    if ((ext === '.json' || ext === '.manifest') && isWebAppManifestJson(file.content)) {
      violations.push(
        `${normalized}: desktop artifact contains a Web App Manifest JSON payload`
      );
    }

    if (ext === '.html' || ext === '.htm') {
      const document = parseHtml(file.content);
      let hasManifestLink = false;
      walkHtmlTree(document, (el) => {
        if (hasManifestLink || el.nodeName.toLowerCase() !== 'link') return;
        const relAttr = (el.attrs ?? []).find((a) => a.name.toLowerCase() === 'rel');
        const tokens = (relAttr?.value ?? '')
          .trim()
          .toLowerCase()
          .split(/\s+/)
          .filter(Boolean);
        if (tokens.includes('manifest')) {
          hasManifestLink = true;
        }
      });
      if (hasManifestLink) {
        violations.push(`${normalized}: desktop HTML must not link a PWA manifest`);
      }

      for (const inline of extractInlineScriptsFromHtml(normalized, file.content)) {
        violations.push(...findDesktopPwaCodeViolations(inline.relPath, inline.content));
      }
    }

    if (
      ext === '.js' ||
      ext === '.mjs' ||
      ext === '.cjs' ||
      ext === '.ts' ||
      ext === '.tsx' ||
      ext === '.jsx' ||
      ext === '.mts' ||
      ext === '.cts'
    ) {
      violations.push(...findDesktopPwaCodeViolations(normalized, file.content));
    }
  }
  return violations;
}

/**
 * 使用 TypeScript 官方 AST 校验前端源码与内联脚本（F16 / R2-F7 / R3-F9 加固）：
 * - 非白名单文件：严禁以任何形式访问 `navigator.locks`；
 * - 唯一受控白名单文件：强制经 `?.locks` 特征检测且禁止 `!`、无可选链消费或解构 `?.locks`。
 * @param {Array<{ relPath: string, content: string }>} files
 * @param {string[]} allowedWrapperPaths
 * @returns {string[]}
 */
export function validateNoRawNavigatorLocks(
  files,
  allowedWrapperPaths = ['packages/auriga-client/src/auth/refresh-lock.ts']
) {
  const allowedSet = new Set(allowedWrapperPaths.map((p) => p.replace(/\\/g, '/')));
  /** @type {string[]} */
  const violations = [];

  for (const file of files) {
    const normalized = file.relPath.replace(/\\/g, '/');
    const sourceFile = ts.createSourceFile(
      normalized,
      file.content,
      ts.ScriptTarget.Latest,
      true,
      getScriptKind(normalized)
    );
    const isAllowedWrapper = allowedSet.has(normalized);
    const hits = findNavigatorPropertyAccesses(sourceFile, 'locks');
    if (hits.length === 0) continue;

    if (!isAllowedWrapper) {
      violations.push(
        `${normalized}: direct navigator.locks usage is forbidden; use withTokenRefreshLock from @auriga/client`
      );
    } else if (hits.some((h) => !h.isSafeOptionalInWrapper)) {
      violations.push(
        `${normalized}: unguarded navigator.locks access without optional chaining or with non-null assertion/destructuring is forbidden`
      );
    }
  }
  return violations;
}

/**
 * 递归列出目录下匹配扩展名的文件（`extensions` 为 null 时返回全部文件，扩展名比较始终小写化）。
 * @param {string} dir
 * @param {Set<string> | null} extensions
 * @returns {Promise<string[]>}
 */
async function collectFiles(dir, extensions) {
  if (!existsSync(dir)) return [];
  const entries = await readdir(dir, { withFileTypes: true });
  /** @type {string[]} */
  const files = [];
  for (const entry of entries) {
    if (ignoredDirs.has(entry.name)) continue;
    const fullPath = join(dir, entry.name);
    if (entry.isDirectory()) {
      files.push(...(await collectFiles(fullPath, extensions)));
    } else if (!extensions || extensions.has(extname(entry.name).toLowerCase())) {
      files.push(fullPath);
    }
  }
  return files;
}

/**
 * 收集单个 Rust crate 内所有非集成测试目录（排除 `tests/`）的 `.rs` 文件，
 * 覆盖 `src/`、`examples/`、`benches/` 与 `build.rs`（F7 修复）。
 * @param {string} crateDir
 * @returns {Promise<string[]>}
 */
async function collectNonTestRustFiles(crateDir) {
  const allRs = await collectFiles(crateDir, new Set(['.rs']));
  return allRs.filter((filePath) => {
    const relFromCrate = relative(crateDir, filePath).replace(/\\/g, '/');
    return !relFromCrate.startsWith('tests/');
  });
}

const JS_TS_EXTENSIONS = new Set(['.ts', '.tsx', '.js', '.mjs', '.cjs', '.jsx', '.mts', '.cts']);
const SCRIPT_EXTENSIONS = new Set(['.js', '.mjs', '.cjs']);
const HTML_EXTENSIONS = new Set(['.html', '.htm']);

/**
 * 执行全仓架构边界、安全红线与文档链接校验。
 * @param {string} rootDir
 * @returns {Promise<{ violations: string[], checkedMarkdownFiles: number, checkedLocalLinks: number }>}
 */
export async function runArchitectureCheck(rootDir = process.cwd()) {
  /** @type {string[]} */
  const violations = [];

  // 1 & 2. 读取 `cargo metadata --locked` 校验全部真实依赖边（8 成员全覆盖）及全部非 platform target `#![forbid(unsafe_code)]`
  const cratePolicies = {
    'auriga-platform': {
      allowedInternal: [],
      forbiddenCrates: [...HTTP_WS_FORBIDDEN_CARGO_PKGS, 'rusqlite', 'sqlx', 'tauri'],
    },
    'auriga-plugin-spi': {
      allowedInternal: [],
      forbiddenCrates: [
        'tokio',
        ...HTTP_WS_FORBIDDEN_CARGO_PKGS,
        'rusqlite',
        'sqlx',
        'tauri',
        'windows-sys',
      ],
    },
    'auriga-protocol': {
      allowedInternal: ['auriga-plugin-spi'],
      forbiddenCrates: ['tokio', ...HTTP_WS_FORBIDDEN_CARGO_PKGS, 'rusqlite', 'sqlx', 'tauri'],
    },
    'auriga-harness': {
      allowedInternal: ['auriga-plugin-spi', 'auriga-platform'],
      forbiddenCrates: [...HTTP_WS_FORBIDDEN_CARGO_PKGS, 'rusqlite', 'sqlx', 'tauri'],
    },
    'auriga-plugin-codex': {
      allowedInternal: ['auriga-plugin-spi', 'auriga-platform'],
      forbiddenCrates: [...HTTP_WS_FORBIDDEN_CARGO_PKGS, 'rusqlite', 'sqlx', 'tauri'],
    },
    'auriga-plugin-pi': {
      allowedInternal: ['auriga-plugin-spi', 'auriga-platform'],
      forbiddenCrates: [...HTTP_WS_FORBIDDEN_CARGO_PKGS, 'rusqlite', 'sqlx', 'tauri'],
    },
    'auriga-node': {
      allowedInternal: [
        'auriga-protocol',
        'auriga-plugin-spi',
        'auriga-platform',
        'auriga-harness',
        'auriga-plugin-codex',
        'auriga-plugin-pi',
      ],
      forbiddenCrates: ['tauri'],
    },
    'auriga-desktop': {
      allowedInternal: ['auriga-protocol', 'auriga-platform'],
      forbiddenCrates: [...HTTP_WS_FORBIDDEN_CARGO_PKGS, 'rusqlite', 'sqlx'],
    },
  };

  /** @type {{ http?: string[], rusqlite?: string[], builtinPlugins?: string[] }} */
  let nodeRenamedAliases = {};

  const cargoMetaRun = spawnSync('cargo', ['metadata', '--locked', '--format-version', '1'], {
    cwd: rootDir,
    encoding: 'utf8',
    maxBuffer: 64 * 1024 * 1024,
  });
  if (cargoMetaRun.status !== 0) {
    violations.push(`cargo metadata --locked failed: ${cargoMetaRun.stderr.trim()}`);
  } else {
    const metadata = JSON.parse(cargoMetaRun.stdout);
    violations.push(...validateCargoMetadataDependencies(metadata, cratePolicies));
    nodeRenamedAliases = extractNodeRenamedCrateAliases(metadata);

    const memberIds = new Set(metadata.workspace_members ?? []);
    const workspacePackages = (metadata.packages ?? []).filter((/** @type {any} */ p) =>
      memberIds.has(p.id)
    );

    /** @type {Array<{ crateName: string, targetName: string, kind: string[], srcPath: string, content: string }>} */
    const targetEntries = [];
    /** @type {Array<{ relPath: string, content: string }>} */
    const nonPlatformRustFiles = [];

    for (const pkg of workspacePackages) {
      if (pkg.name === 'auriga-platform') continue;

      for (const target of pkg.targets ?? []) {
        if (existsSync(target.src_path)) {
          targetEntries.push({
            crateName: pkg.name,
            targetName: target.name,
            kind: target.kind ?? [],
            srcPath: relative(rootDir, target.src_path).replace(/\\/g, '/'),
            content: await readFile(target.src_path, 'utf8'),
          });
        }
      }

      const pkgDir = dirname(pkg.manifest_path);
      const rustFiles = await collectFiles(pkgDir, new Set(['.rs']));
      for (const rsFile of rustFiles) {
        nonPlatformRustFiles.push({
          relPath: relative(rootDir, rsFile).replace(/\\/g, '/'),
          content: await readFile(rsFile, 'utf8'),
        });
      }
    }

    const unsafeFacts = analyzeRustFilesBatch(nonPlatformRustFiles);
    for (let i = 0; i < nonPlatformRustFiles.length; i += 1) {
      const file = nonPlatformRustFiles[i];
      if (!file) continue;
      if (unsafeFacts.get(`${i}:${file.relPath}`)?.hasUnsafe) {
        violations.push(
          `${file.relPath}: unsafe keyword is only permitted inside crates/auriga-platform`
        );
      }
    }

    violations.push(...validateForbidUnsafeTargets(targetEntries));
  }

  // 3. `auriga-node` 四层单向依赖、单写入者、`auriga-harness` 零品牌硬编码与 Harness 安全/缓存静态守卫（覆盖 src/examples/benches/build.rs）
  const nodeRsPaths = await collectNonTestRustFiles(join(rootDir, 'crates/auriga-node'));
  const harnessRsPaths = await collectNonTestRustFiles(join(rootDir, 'crates/auriga-harness'));
  const loadedNodeRs = await Promise.all(
    nodeRsPaths.map(async (filePath) => ({
      relPath: relative(rootDir, filePath).replace(/\\/g, '/'),
      content: await readFile(filePath, 'utf8'),
    }))
  );
  const loadedHarnessRs = await Promise.all(
    harnessRsPaths.map(async (filePath) => ({
      relPath: relative(rootDir, filePath).replace(/\\/g, '/'),
      content: await readFile(filePath, 'utf8'),
    }))
  );
  violations.push(
    ...validateNodeInternalLayering(loadedNodeRs, loadedHarnessRs, nodeRenamedAliases)
  );

  const spiRsPaths = await collectNonTestRustFiles(join(rootDir, 'crates/auriga-plugin-spi'));
  const loadedSpiRs = await Promise.all(
    spiRsPaths.map(async (filePath) => ({
      relPath: relative(rootDir, filePath).replace(/\\/g, '/'),
      content: await readFile(filePath, 'utf8'),
    }))
  );

  const piRsPaths = await collectNonTestRustFiles(join(rootDir, 'crates/plugins/auriga-plugin-pi'));
  const piHostPaths = await collectFiles(
    join(rootDir, 'crates/plugins/auriga-plugin-pi/host'),
    SCRIPT_EXTENSIONS
  );
  const loadedPiRs = await Promise.all(
    piRsPaths.map(async (filePath) => ({
      relPath: relative(rootDir, filePath).replace(/\\/g, '/'),
      content: await readFile(filePath, 'utf8'),
    }))
  );
  const loadedPiHost = await Promise.all(
    piHostPaths.map(async (filePath) => ({
      relPath: relative(rootDir, filePath).replace(/\\/g, '/'),
      content: await readFile(filePath, 'utf8'),
    }))
  );
  violations.push(
    ...validateHarnessSafetyAndCacheGuards(
      loadedSpiRs,
      [...loadedPiRs, ...loadedPiHost, ...loadedNodeRs],
      loadedPiHost,
      rootDir
    )
  );
  violations.push(...validateNoPrematureStage23Shells(rootDir, 1));

  // 4. 动态发现全部 npm workspaces，核对 tsconfig references、零 Tauri、多 SW 监听器、桌面零 PWA、HTML 内联脚本与 AST 守卫
  const rootPkg = JSON.parse(await readFile(join(rootDir, 'package.json'), 'utf8'));
  const discoveredWorkspaces = await discoverWorkspaceDirs(
    rootDir,
    Array.isArray(rootPkg.workspaces) ? rootPkg.workspaces : []
  );

  const rootTsconfigPath = join(rootDir, 'tsconfig.json');
  if (existsSync(rootTsconfigPath)) {
    const rootTsconfig = JSON.parse(await readFile(rootTsconfigPath, 'utf8'));
    violations.push(
      ...findMissingWorkspaceTsconfigReferences(rootDir, discoveredWorkspaces, rootTsconfig)
    );
  }

  const pureWebPackages = discoveredWorkspaces.filter((ws) => ws !== 'apps/desktop');
  /** @type {Array<{ relPath: string, content: string }>} */
  const allFrontendSources = [];
  for (const pkgRel of pureWebPackages) {
    const pkgJsonPath = join(rootDir, pkgRel, 'package.json');
    const pkgJson = /** @type {Record<string, unknown>} */ (
      JSON.parse(await readFile(pkgJsonPath, 'utf8'))
    );
    const srcFiles = await collectFiles(join(rootDir, pkgRel, 'src'), JS_TS_EXTENSIONS);
    const publicScriptFiles = await collectFiles(join(rootDir, pkgRel, 'public'), SCRIPT_EXTENSIONS);
    const publicHtmlFiles = await collectFiles(join(rootDir, pkgRel, 'public'), HTML_EXTENSIONS);
    const loaded = await Promise.all(
      [...srcFiles, ...publicScriptFiles].map(async (filePath) => ({
        path: relative(rootDir, filePath).replace(/\\/g, '/'),
        relPath: relative(rootDir, filePath).replace(/\\/g, '/'),
        content: await readFile(filePath, 'utf8'),
      }))
    );
    for (const htmlFile of publicHtmlFiles) {
      const htmlRel = relative(rootDir, htmlFile).replace(/\\/g, '/');
      const inlineScripts = extractInlineScriptsFromHtml(htmlRel, await readFile(htmlFile, 'utf8'));
      for (const s of inlineScripts) {
        loaded.push({ path: s.relPath, relPath: s.relPath, content: s.content });
      }
    }
    allFrontendSources.push(...loaded);
    violations.push(...validateWebNoTauriBoundary(pkgRel, pkgJson, loaded));
  }

  const webSwPath = join(rootDir, 'apps/web/public/sw.js');
  if (!existsSync(webSwPath)) {
    violations.push('missing apps/web/public/sw.js');
  } else {
    violations.push(...validateServiceWorkerBehavior(await readFile(webSwPath, 'utf8')));
  }

  const desktopPublicFiles = await collectFiles(join(rootDir, 'apps/desktop/public'), null);
  const desktopSrcFiles = await collectFiles(join(rootDir, 'apps/desktop/src'), JS_TS_EXTENSIONS);
  const loadedDesktopFiles = await Promise.all(
    [...desktopPublicFiles, ...desktopSrcFiles].map(async (filePath) => ({
      relPath: relative(rootDir, filePath).replace(/\\/g, '/'),
      content: await readFile(filePath, 'utf8'),
    }))
  );
  violations.push(...validateDesktopNoPwa(loadedDesktopFiles));

  for (const file of loadedDesktopFiles) {
    const ext = extname(file.relPath).toLowerCase();
    if (JS_TS_EXTENSIONS.has(ext)) {
      allFrontendSources.push(file);
    } else if (HTML_EXTENSIONS.has(ext)) {
      allFrontendSources.push(...extractInlineScriptsFromHtml(file.relPath, file.content));
    }
  }
  violations.push(...validateNoRawNavigatorLocks(allFrontendSources));
  violations.push(...validateNoFrontendBrandHardcoding(allFrontendSources, rootDir));

  // 5. Tree-sitter 顶层常量与 TS AST 双版本同步校验（F17 / R2-F12 / R3-F13）
  const rustProto = await readFile(join(rootDir, 'crates/auriga-protocol/src/lib.rs'), 'utf8');
  const tsProtoVersionRel = 'packages/auriga-client/src/protocol/version.ts';
  const tsProtoVersion = await readFile(join(rootDir, tsProtoVersionRel), 'utf8');
  const rustVer = extractRustPubConstStr(rustProto, 'PROTOCOL_VERSION');
  const tsVer = extractExportedTsConstString(tsProtoVersionRel, tsProtoVersion, 'PROTOCOL_VERSION');
  if (!rustVer || !tsVer || rustVer !== tsVer) {
    violations.push(`PROTOCOL_VERSION mismatch: rust=${rustVer ?? 'missing'} ts=${tsVer ?? 'missing'}`);
  }

  const rustSpi = await readFile(join(rootDir, 'crates/auriga-plugin-spi/src/lib.rs'), 'utf8');
  const piHostRel = 'crates/plugins/auriga-plugin-pi/host/auriga-pi-host.mjs';
  const piHostFile = join(rootDir, piHostRel);
  const piHostSrc = existsSync(piHostFile) ? await readFile(piHostFile, 'utf8') : '';
  const rustSpiVer = extractRustPubConstStr(rustSpi, 'PLUGIN_SPI_VERSION');
  const piHostSpiVer = piHostSrc
    ? extractExportedTsConstString(piHostRel, piHostSrc, 'PLUGIN_SPI_VERSION')
    : null;
  if (!rustSpiVer || !piHostSpiVer || rustSpiVer !== piHostSpiVer) {
    violations.push(
      `PLUGIN_SPI_VERSION mismatch: rust=${rustSpiVer ?? 'missing'} pi-host=${piHostSpiVer ?? 'missing'}`
    );
  }

  // 6. AGENTS.md 高风险目录存在性对齐校验
  const agentsPath = join(rootDir, 'AGENTS.md');
  if (existsSync(agentsPath)) {
    const requiredHighRiskDirs = [
      '.github/workflows/',
      'crates/auriga-platform/',
      'crates/auriga-plugin-spi/',
      'crates/auriga-harness/',
      'crates/plugins/',
      'crates/auriga-node/src/gateway/',
      'crates/auriga-node/src/kernel/workspace/',
    ];
    const agentsContent = await readFile(agentsPath, 'utf8');
    for (const dirRel of requiredHighRiskDirs) {
      if (!agentsContent.includes(`\`${dirRel}\``)) {
        violations.push(`AGENTS.md: missing high-risk directory entry "${dirRel}"`);
      }
      if (!existsSync(join(rootDir, dirRel))) {
        violations.push(`high-risk directory does not exist in repo: ${dirRel}`);
      }
    }
  }

  // 7. 全仓 Markdown 本地相对链接校验
  const docFiles = [
    join(rootDir, 'README.md'),
    join(rootDir, 'AGENTS.md'),
    ...(await collectFiles(join(rootDir, 'docs'), new Set(['.md']))),
  ].filter((file) => existsSync(file));

  let checkedLocalLinks = 0;
  for (const mdFile of docFiles) {
    const content = await readFile(mdFile, 'utf8');
    for (const match of content.matchAll(/\]\(([^)\s#]+)(?:#[^)]*)?\)/g)) {
      const target = match[1];
      if (!target || /^\w+:/.test(target)) continue;
      checkedLocalLinks += 1;
      const resolvedTarget = resolve(dirname(mdFile), decodeURIComponent(target));
      if (!existsSync(resolvedTarget)) {
        violations.push(`${relative(rootDir, mdFile).replace(/\\/g, '/')}: broken local link -> ${target}`);
      }
    }
  }

  return {
    violations,
    checkedMarkdownFiles: docFiles.length,
    checkedLocalLinks,
  };
}

const isMain = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  const result = await runArchitectureCheck(process.cwd());
  if (result.violations.length > 0) {
    console.error('architecture boundary check failed:\n' + result.violations.join('\n'));
    process.exitCode = 1;
  } else {
    console.log(
      `architecture boundary check passed (cargo metadata deps + ast-grep Rust AST + parse5 HTML5 + TS AST locks + web/desktop isolation + ${result.checkedMarkdownFiles} docs / ${result.checkedLocalLinks} links)`
    );
  }
}
