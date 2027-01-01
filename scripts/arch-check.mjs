import { existsSync } from 'node:fs';
import { readdir, readFile } from 'node:fs/promises';
import { spawnSync } from 'node:child_process';
import { basename, dirname, extname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { runInNewContext } from 'node:vm';
import ts from 'typescript';
import {
  discoverWorkspaceDirs,
  findMissingWorkspaceTsconfigReferences,
} from './dependency-check.mjs';

const ignoredDirs = new Set(['node_modules', 'dist', 'target', '.git']);

/**
 * 去除 JS/TS 块注释与行注释，避免边界说明注释触发代码扫描误报。
 * @param {string} source
 * @returns {string}
 */
export function stripJsComments(source) {
  return source
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .replace(/(^|[^:\\])\/\/.*$/gm, '$1');
}

/**
 * 去除 Rust 注释与字符串字面量，供 `unsafe` 与非 `gateway/` HTTP 引用扫描复用，避免注释误报。
 * @param {string} rustSource
 * @returns {string}
 */
export function stripRustCommentsAndStrings(rustSource) {
  const withoutBlockComments = rustSource.replace(/\/\*[\s\S]*?\*\//g, '');
  const lines = withoutBlockComments.split(/\r?\n/);
  /** @type {string[]} */
  const cleaned = [];
  for (const rawLine of lines) {
    const trimmed = rawLine.trim();
    if (trimmed.startsWith('#![forbid(unsafe_code)]')) continue;
    const withoutComment = trimmed.replace(/\/\/.*$/, '');
    const withoutRawStrings = withoutComment.replace(/r#+"[\s\S]*?"#+/g, '""');
    const withoutStrings = withoutRawStrings.replace(/"(?:\\.|[^"\\])*"/g, '""');
    cleaned.push(withoutStrings);
  }
  return cleaned.join('\n');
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
 * 基于 `cargo metadata` 真实 workspace 成员 ID 与目标包身份（不依赖包名前缀）校验全部成员依赖边，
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
 * 去除 Rust 注释与字符串字面量后检查是否包含 `unsafe` 关键字。
 * @param {string} rustSource
 * @returns {boolean}
 */
export function containsUnsafeUsage(rustSource) {
  return /\bunsafe\b/.test(stripRustCommentsAndStrings(rustSource));
}

/**
 * 去除 Rust 注释与字符串字面量后检查是否引用 HTTP/WebSocket 框架（限 `gateway/` 使用）。
 * @param {string} rustSource
 * @returns {boolean}
 */
export function containsForbiddenHttpUsage(rustSource) {
  const codeOnly = stripRustCommentsAndStrings(rustSource);
  return /\b(?:axum|tower_http|hyper)\s*::|\buse\s+(?:axum|tower_http|hyper)\b/.test(codeOnly);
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
 * 校验纯净 Web 包是否违规引入 Tauri 依赖或导入。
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
    for (const depName of Object.keys(record)) {
      if (depName.startsWith('@tauri-apps/')) {
        violations.push(`${packageLabel}: forbidden Tauri dependency "${depName}" in ${field}`);
      }
    }
  }
  for (const file of sourceFiles) {
    const codeOnly = stripJsComments(file.content);
    if (/@tauri-apps\/|__TAURI__/.test(codeOnly)) {
      violations.push(`${file.path}: forbidden Tauri reference in pure web/shared package`);
    }
  }
  return violations;
}

/**
 * 真实在沙箱 VM 中执行 Service Worker 脚本，按注册顺序运行全部 `fetch` 监听器，
 * 验证 `/api/` 与非 GET 请求绝不触发任意监听器的 `respondWith`。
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
  const selfMock = {
    /**
     * @param {string} type
     * @param {(event: any) => void} cb
     */
    addEventListener(type, cb) {
      if (type === 'fetch') fetchHandlers.push(cb);
    },
  };

  try {
    runInNewContext(swSource, { self: selfMock, URL, Response });
  } catch (error) {
    violations.push(`${label}: failed to evaluate Service Worker script (${String(error)})`);
    return violations;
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
 * 依据 W3C Web App Manifest 内容特征判断任意 JSON 文件是否为 PWA 清单，
 * 既拦截改名清单（如 `app.json`），又不误报普通构建索引（如只含 `files` 映射的 `asset-manifest.json`）。
 * @param {string} jsonContent
 * @returns {boolean}
 */
export function isWebAppManifestJson(jsonContent) {
  /** @type {unknown} */
  let parsed;
  try {
    parsed = JSON.parse(jsonContent);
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
 * 校验桌面包静态源或构建目录不含任何 PWA manifest（含改名清单与 HTML 引用）或 Service Worker，
 * 同时避免把普通资源索引（如 `asset-manifest.json`）误报为 PWA 清单。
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

    if (ext === '.json' && isWebAppManifestJson(file.content)) {
      violations.push(
        `${normalized}: desktop artifact contains a Web App Manifest JSON payload`
      );
    }

    if (ext === '.html' || ext === '.htm') {
      if (/<link\b[^>]*\brel\s*=\s*["']?manifest["']?/i.test(file.content)) {
        violations.push(`${normalized}: desktop HTML must not link a PWA manifest`);
      }
    }

    if (ext === '.js' || ext === '.mjs' || ext === '.ts' || ext === '.tsx') {
      const codeOnly = stripJsComments(file.content);
      if (/\bnavigator\s*\??\.\s*serviceWorker\b/.test(codeOnly)) {
        violations.push(`${normalized}: desktop code must not access navigator.serviceWorker`);
      }
      if (/self\.addEventListener\s*\(\s*['"]fetch['"]/.test(codeOnly)) {
        violations.push(`${normalized}: desktop code must not register Service Worker fetch handler`);
      }
    }
  }
  return violations;
}

/**
 * 剥离括号、类型断言与非空断言包装，还原底层 AST 表达式。
 * @param {ts.Expression} expr
 * @returns {ts.Expression}
 */
function unwrapTsExpression(expr) {
  let current = expr;
  while (
    ts.isParenthesizedExpression(current) ||
    ts.isAsExpression(current) ||
    ts.isSatisfiesExpression(current) ||
    ts.isTypeAssertionExpression(current) ||
    ts.isNonNullExpression(current)
  ) {
    current = current.expression;
  }
  return current;
}

/**
 * 提取字符串或无插值模板字面量的静态文本值。
 * @param {ts.Expression | undefined} expr
 * @returns {string | null}
 */
function getStaticStringValue(expr) {
  if (!expr) return null;
  const unwrapped = unwrapTsExpression(expr);
  if (ts.isStringLiteral(unwrapped) || ts.isNoSubstitutionTemplateLiteral(unwrapped)) {
    return unwrapped.text;
  }
  return null;
}

/**
 * 判断 AST 表达式是否指向浏览器全局 `navigator`（含 `globalThis`/`window`/`self` 前缀与可选链）。
 * @param {ts.Expression} expr
 * @returns {boolean}
 */
function isNavigatorTarget(expr) {
  const unwrapped = unwrapTsExpression(expr);
  if (ts.isIdentifier(unwrapped)) {
    return unwrapped.text === 'navigator';
  }
  if (ts.isPropertyAccessExpression(unwrapped) && unwrapped.name.text === 'navigator') {
    const base = unwrapTsExpression(unwrapped.expression);
    return (
      ts.isIdentifier(base) &&
      (base.text === 'globalThis' || base.text === 'window' || base.text === 'self')
    );
  }
  if (
    ts.isElementAccessExpression(unwrapped) &&
    getStaticStringValue(unwrapped.argumentExpression) === 'navigator'
  ) {
    const base = unwrapTsExpression(unwrapped.expression);
    return (
      ts.isIdentifier(base) &&
      (base.text === 'globalThis' || base.text === 'window' || base.text === 'self')
    );
  }
  return false;
}

/**
 * 按文件扩展名选择 TypeScript 解析器 ScriptKind。
 * @param {string} relPath
 * @returns {ts.ScriptKind}
 */
function getScriptKind(relPath) {
  const ext = extname(relPath).toLowerCase();
  if (ext === '.tsx') return ts.ScriptKind.TSX;
  if (ext === '.ts') return ts.ScriptKind.TS;
  if (ext === '.jsx') return ts.ScriptKind.JSX;
  return ts.ScriptKind.JS;
}

/**
 * 使用 TypeScript 官方 AST 校验前端源码：
 * 禁止在唯一受控封装文件之外以任何形式（含跨行、括号、类型断言、下标、解构）访问 `navigator.locks`；
 * 受控封装文件内同样禁止缺少可选链的直接 `navigator.locks.request(...)` 调用。
 * @param {Array<{ relPath: string, content: string }>} files
 * @param {string[]} allowedWrapperPaths
 * @returns {string[]}
 */
export function validateNoRawNavigatorLocks(
  files,
  allowedWrapperPaths = ['packages/auriga-client/src/index.ts']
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
    let reportedDisallowed = false;
    let reportedRawInWrapper = false;

    /** @param {ts.Node} node */
    function visit(node) {
      let matchedLocksAccess = false;
      let isOptionalAccess = false;

      if (
        ts.isPropertyAccessExpression(node) &&
        node.name.text === 'locks' &&
        isNavigatorTarget(node.expression)
      ) {
        matchedLocksAccess = true;
        isOptionalAccess = Boolean(node.questionDotToken);
      } else if (
        ts.isElementAccessExpression(node) &&
        getStaticStringValue(node.argumentExpression) === 'locks' &&
        isNavigatorTarget(node.expression)
      ) {
        matchedLocksAccess = true;
        isOptionalAccess = Boolean(node.questionDotToken);
      } else if (
        ts.isVariableDeclaration(node) &&
        ts.isObjectBindingPattern(node.name) &&
        node.initializer &&
        isNavigatorTarget(node.initializer)
      ) {
        for (const elem of node.name.elements) {
          const propName = elem.propertyName
            ? ts.isIdentifier(elem.propertyName) || ts.isStringLiteral(elem.propertyName)
              ? elem.propertyName.text
              : null
            : ts.isIdentifier(elem.name)
              ? elem.name.text
              : null;
          if (propName === 'locks') {
            matchedLocksAccess = true;
            break;
          }
        }
      } else if (
        ts.isBinaryExpression(node) &&
        node.operatorToken.kind === ts.SyntaxKind.EqualsToken &&
        ts.isObjectLiteralExpression(node.left) &&
        isNavigatorTarget(node.right)
      ) {
        for (const prop of node.left.properties) {
          const nameNode =
            ts.isShorthandPropertyAssignment(prop) || ts.isPropertyAssignment(prop)
              ? prop.name
              : null;
          if (
            nameNode &&
            (ts.isIdentifier(nameNode) || ts.isStringLiteral(nameNode)) &&
            nameNode.text === 'locks'
          ) {
            matchedLocksAccess = true;
            break;
          }
        }
      }

      if (matchedLocksAccess) {
        if (!isAllowedWrapper && !reportedDisallowed) {
          reportedDisallowed = true;
          violations.push(
            `${normalized}: direct navigator.locks usage is forbidden; use withTokenRefreshLock from @auriga/client`
          );
        } else if (isAllowedWrapper && !isOptionalAccess && !reportedRawInWrapper) {
          const parent = node.parent;
          if (
            parent &&
            ts.isPropertyAccessExpression(parent) &&
            parent.name.text === 'request' &&
            !parent.questionDotToken
          ) {
            reportedRawInWrapper = true;
            violations.push(
              `${normalized}: raw navigator.locks.request call without optional-chaining/feature guard is forbidden`
            );
          }
        }
      }

      ts.forEachChild(node, visit);
    }

    visit(sourceFile);
  }
  return violations;
}

/**
 * 递归列出目录下匹配扩展名的文件（`extensions` 为 null 时返回全部文件）。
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
 * 执行全仓架构边界、安全红线与文档链接校验。
 * @param {string} rootDir
 * @returns {Promise<{ violations: string[], checkedMarkdownFiles: number, checkedLocalLinks: number }>}
 */
export async function runArchitectureCheck(rootDir = process.cwd()) {
  /** @type {string[]} */
  const violations = [];

  // 1 & 2. 读取 `cargo metadata --locked` 校验全部真实依赖边（含非前缀内部包与未配置新成员）及全部 target `#![forbid(unsafe_code)]`
  const cratePolicies = {
    'auriga-protocol': {
      allowedInternal: [],
      forbiddenCrates: ['axum', 'rusqlite', 'sqlx', 'tauri'],
    },
    'auriga-platform': {
      allowedInternal: [],
      forbiddenCrates: ['axum', 'rusqlite', 'sqlx', 'tauri'],
    },
    'auriga-harness': {
      allowedInternal: ['auriga-platform'],
      forbiddenCrates: ['axum', 'rusqlite', 'sqlx', 'tauri'],
    },
    'auriga-node': {
      allowedInternal: ['auriga-protocol', 'auriga-platform', 'auriga-harness'],
      forbiddenCrates: ['tauri'],
    },
    'auriga-desktop': {
      allowedInternal: ['auriga-protocol', 'auriga-platform'],
      forbiddenCrates: ['axum', 'rusqlite', 'sqlx'],
    },
  };

  const cargoMetaRun = spawnSync('cargo', ['metadata', '--locked', '--format-version', '1'], {
    cwd: rootDir,
    encoding: 'utf8',
  });
  if (cargoMetaRun.status !== 0) {
    violations.push(`cargo metadata --locked failed: ${cargoMetaRun.stderr.trim()}`);
  } else {
    const metadata = JSON.parse(cargoMetaRun.stdout);
    violations.push(...validateCargoMetadataDependencies(metadata, cratePolicies));

    const memberIds = new Set(metadata.workspace_members ?? []);
    const workspacePackages = (metadata.packages ?? []).filter((/** @type {any} */ p) =>
      memberIds.has(p.id)
    );

    /** @type {Array<{ crateName: string, targetName: string, kind: string[], srcPath: string, content: string }>} */
    const targetEntries = [];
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
        const content = await readFile(rsFile, 'utf8');
        if (containsUnsafeUsage(content)) {
          violations.push(
            `${relative(rootDir, rsFile).replace(/\\/g, '/')}: unsafe keyword is only permitted inside crates/auriga-platform`
          );
        }
      }
    }

    violations.push(...validateForbidUnsafeTargets(targetEntries));
  }

  // 3. `auriga-node` 非 gateway 内部模块禁止依赖 HTTP/Axum 框架（剥离注释与字符串避免误报）
  const nonGatewayModules = ['session', 'store', 'workspace', 'collaboration', 'workflow'];
  for (const modName of nonGatewayModules) {
    const modDir = join(rootDir, 'crates/auriga-node/src', modName);
    const rsFiles = await collectFiles(modDir, new Set(['.rs']));
    for (const rsFile of rsFiles) {
      const content = await readFile(rsFile, 'utf8');
      if (containsForbiddenHttpUsage(content)) {
        violations.push(
          `${relative(rootDir, rsFile).replace(/\\/g, '/')}: HTTP framework usage is restricted to crates/auriga-node/src/gateway`
        );
      }
    }
  }

  // 4. 动态发现全部 npm workspaces，核对 tsconfig references、零 Tauri、多 SW 监听器、桌面零 PWA 与 AST 级 navigator.locks 守卫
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
    const srcFiles = await collectFiles(
      join(rootDir, pkgRel, 'src'),
      new Set(['.ts', '.tsx', '.js', '.mjs'])
    );
    const publicScriptFiles = await collectFiles(
      join(rootDir, pkgRel, 'public'),
      new Set(['.js', '.mjs'])
    );
    const loaded = await Promise.all(
      [...srcFiles, ...publicScriptFiles].map(async (filePath) => ({
        path: relative(rootDir, filePath).replace(/\\/g, '/'),
        relPath: relative(rootDir, filePath).replace(/\\/g, '/'),
        content: await readFile(filePath, 'utf8'),
      }))
    );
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
  const desktopSrcFiles = await collectFiles(
    join(rootDir, 'apps/desktop/src'),
    new Set(['.ts', '.tsx', '.js', '.mjs'])
  );
  const loadedDesktopFiles = await Promise.all(
    [...desktopPublicFiles, ...desktopSrcFiles].map(async (filePath) => ({
      relPath: relative(rootDir, filePath).replace(/\\/g, '/'),
      content: await readFile(filePath, 'utf8'),
    }))
  );
  violations.push(...validateDesktopNoPwa(loadedDesktopFiles));

  for (const file of loadedDesktopFiles) {
    if (/\.(?:ts|tsx|js|mjs)$/i.test(file.relPath)) {
      allFrontendSources.push(file);
    }
  }
  violations.push(...validateNoRawNavigatorLocks(allFrontendSources));

  // 5. Rust 与前端协议版本号同步校验
  const rustProto = await readFile(join(rootDir, 'crates/auriga-protocol/src/lib.rs'), 'utf8');
  const tsClient = await readFile(join(rootDir, 'packages/auriga-client/src/index.ts'), 'utf8');
  const rustVer = /PROTOCOL_VERSION:\s*&str\s*=\s*"([^"]+)"/.exec(rustProto)?.[1];
  const tsVer = /PROTOCOL_VERSION\s*=\s*'([^']+)'/.exec(tsClient)?.[1];
  if (!rustVer || !tsVer || rustVer !== tsVer) {
    violations.push(`PROTOCOL_VERSION mismatch: rust=${rustVer ?? 'missing'} ts=${tsVer ?? 'missing'}`);
  }

  // 6. AGENTS.md 高风险目录存在性对齐校验
  const agentsPath = join(rootDir, 'AGENTS.md');
  if (existsSync(agentsPath)) {
    const requiredHighRiskDirs = [
      '.github/workflows/',
      'crates/auriga-platform/',
      'crates/auriga-node/src/gateway/',
      'crates/auriga-node/src/workspace/',
      'crates/auriga-harness/',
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
      `architecture boundary check passed (cargo metadata deps + unsafe targets + AST locks + web/desktop isolation + ${result.checkedMarkdownFiles} docs / ${result.checkedLocalLinks} links)`
    );
  }
}
