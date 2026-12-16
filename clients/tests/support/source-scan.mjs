import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, normalize, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import postcss from "postcss";
import ts from "typescript";

/** 前端工作区根目录（`clients/`）。 */
export const CLIENTS_ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..");

/** 纳入扫描的源码扩展名。 */
const SOURCE_FILE_RE = /\.(?:[cm]?[jt]sx?|html|vue|css)$/;

/** 扫描时跳过的目录名。 */
const SKIPPED_DIRS = new Set(["node_modules", "dist", ".turbo", "coverage", "src-tauri"]);

/**
 * 会把字符串按 HTML 解析并注入 DOM 的危险接口。
 * 注意：SolidJS 的 JSX 支持 `innerHTML` 属性，因此按标识符匹配而非仅匹配属性赋值。
 */
export const FORBIDDEN_HTML_SINKS = Object.freeze([
  { name: "innerHTML", re: /\binnerHTML\b/ },
  { name: "outerHTML", re: /\bouterHTML\b/ },
  { name: "insertAdjacentHTML", re: /\binsertAdjacentHTML\b/ },
  { name: "dangerouslySetInnerHTML", re: /\bdangerouslySetInnerHTML\b/ },
  { name: "document.write", re: /\bdocument\s*\.\s*write(?:ln)?\b/ },
  { name: "createContextualFragment", re: /\bcreateContextualFragment\b/ },
  { name: "setHTMLUnsafe / parseHTMLUnsafe", re: /\b(?:setHTMLUnsafe|parseHTMLUnsafe)\b/ },
  { name: "srcdoc", re: /\bsrcdoc\b/i },
]);

/** 宿主容器耦合标识（纯协议内核包禁止出现）。 */
export const FORBIDDEN_TAURI_MARKERS = Object.freeze([
  { name: "@tauri-apps/*", re: /@tauri-apps\// },
  { name: "__TAURI__ / __TAURI_INTERNALS__", re: /__TAURI/ },
]);

/** 两个入口都使用受控控件。 */
export const FORBIDDEN_NATIVE_SELECT = Object.freeze([
  { name: "native <select>", re: /<select(?:\s|\/?>)/i },
]);

/** 前端生产代码禁止硬编码具体厂商模型名候选列表（严禁充当冷态兜底名单）。 */
export const FORBIDDEN_HARDCODED_MODELS = Object.freeze([
  {
    name: "hardcoded OpenAI GPT model",
    re: /["'`]gpt-(?:[345](?:\.\d+)?|4o)(?:-[a-z0-9._-]+)?["'`]/i,
  },
  {
    name: "hardcoded OpenAI o-series model",
    re: /["'`]o[134](?:-(?:mini|pro|preview|high))?["'`]/,
  },
  {
    name: "hardcoded Anthropic Claude model",
    re: /["'`]claude-(?:sonnet|opus|haiku|[34](?:\.\d+)?)(?:-[a-z0-9._-]+)?["'`]/i,
  },
  {
    name: "hardcoded Google Gemini model",
    re: /["'`]gemini-(?:[123](?:\.\d+)?|pro|flash|ultra)(?:-[a-z0-9._-]+)?["'`]/i,
  },
]);

/** 判断路径是否属于桌面工作台 Mock / 开发预览夹具文件（严禁误跳过生产组件如 ExternalPreviewList）。 */
export function isDesktopPreviewOrMockFixture(filePath) {
  const norm = normalize(filePath).split(sep).join("/");
  return /(?:^|\/)mock-transport\.ts$/.test(norm) || /(?:^|\/)[^/]*(?:Preview|PreviewApp)\.tsx$/.test(norm);
}

/**
 * 去除 JS/TS 源码中的注释，保留字符串字面量与换行（便于按行号报告）。
 */
export function stripJsComments(source) {
  let out = "";
  let i = 0;
  const n = source.length;
  while (i < n) {
    const ch = source[i];
    const next = source[i + 1];
    if (ch === "/" && next === "/") {
      while (i < n && source[i] !== "\n") i += 1;
      continue;
    }
    if (ch === "/" && next === "*") {
      i += 2;
      while (i < n && !(source[i] === "*" && source[i + 1] === "/")) {
        if (source[i] === "\n") out += "\n";
        i += 1;
      }
      i += 2;
      continue;
    }
    if (ch === '"' || ch === "'" || ch === "`") {
      const quote = ch;
      out += ch;
      i += 1;
      while (i < n && source[i] !== quote) {
        if (source[i] === "\\" && i + 1 < n) {
          out += source[i] + source[i + 1];
          i += 2;
          continue;
        }
        if (quote !== "`" && source[i] === "\n") break;
        out += source[i];
        i += 1;
      }
      if (i < n && source[i] === quote) {
        out += quote;
        i += 1;
      }
      continue;
    }
    out += ch;
    i += 1;
  }
  return out;
}

/** 去除 HTML 注释，保留换行。 */
export function stripHtmlComments(source) {
  return source.replace(/<!--[\s\S]*?-->/g, (m) => m.replace(/[^\n]/g, ""));
}

/** 按文件类型去除注释。 */
export function stripComments(source, filePath = "file.ts") {
  return filePath.endsWith(".html") ? stripHtmlComments(source) : stripJsComments(source);
}

/** 在去除注释后的源码中查找命中规则，返回 `{ rule, line }` 列表。 */
export function findViolations(source, rules, filePath = "file.ts") {
  const lines = stripComments(source, filePath).split("\n");
  const hits = [];
  lines.forEach((text, index) => {
    for (const rule of rules) {
      if (rule.re.test(text)) hits.push({ rule: rule.name, line: index + 1 });
    }
  });
  return hits;
}

/** 两套入口共用语法树，转导出和类型导入同样受限。不能静态确定的目标以 null 表示。 */
export function moduleReference(node) {
  if (ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) {
    if (!node.moduleSpecifier) return;
    const clause = node.importClause ?? node;
    const bindings = clause.namedBindings ?? node.exportClause;
    const symbols = (bindings?.elements ?? []).map((item) => ({
      name: (item.propertyName ?? item.name).text, type: item.isTypeOnly || clause.isTypeOnly,
    }));
    if (clause.name) symbols.push({ name: "default" });
    return { specifier: node.moduleSpecifier.text, symbols };
  }
  let arg;
  if (ts.isImportTypeNode(node) && ts.isLiteralTypeNode(node.argument)) arg = node.argument.literal;
  else if (ts.isExternalModuleReference(node)) arg = node.expression;
  else if (ts.isCallExpression(node)) {
    const fn = node.expression.getText();
    if (fn === "import.meta.glob") return { specifier: null };
    if (fn !== "import" && fn !== "require") return;
    arg = node.arguments[0];
  } else if (ts.isNewExpression(node) && node.expression.getText() === "URL" &&
             node.arguments?.[1]?.getText() === "import.meta.url") arg = node.arguments[0];
  else return;
  return { specifier: arg && ts.isStringLiteralLike(arg) ? arg.text : null, symbols: [] };
}

/** 能力来自声明。允许驱动标识彼此比较及只用于文案、图标的品牌名。 */
export function branchesOnVendor(node) {
  const identity = (expr) => (ts.isIdentifier(expr) || ts.isPropertyAccessExpression(expr)) &&
    /(?:^|\.)(?:harness|driver|vendor|provider|model)(?:\??\.?(?:id|name))?$/i.test(expr.getText());
  if (ts.isBinaryExpression(node) && /^(?:===?|!==?)$/.test(node.operatorToken.getText())) {
    return (identity(node.left) && ts.isStringLiteralLike(node.right) && !!node.right.text) ||
      (identity(node.right) && ts.isStringLiteralLike(node.left) && !!node.left.text);
  }
  if (ts.isCaseClause(node) && ts.isStringLiteralLike(node.expression)) return identity(node.parent.parent.expression);
  if (!ts.isCallExpression(node) || !ts.isPropertyAccessExpression(node.expression)) return false;
  const { expression, name } = node.expression;
  const arg = node.arguments[0];
  if (!arg) return false;
  return (identity(expression) && /^(?:startsWith|endsWith|includes)$/.test(name.text) && ts.isStringLiteralLike(arg)) ||
    (name.text === "includes" && ts.isArrayLiteralExpression(expression) &&
      expression.elements.some(ts.isStringLiteralLike) && identity(arg));
}

export function cssReferences(css) {
  const specs = [];
  css.walkAtRules(/^import$/i, (rule) => {
    const specifier = rule.params.match(/^(?:url\(\s*)?["']?([^"')\s]+)/i)?.[1];
    specs.push({ specifier: specifier ?? null, line: rule.source.start.line });
  });
  css.walkDecls((decl) => {
    for (const match of decl.value.matchAll(/url\(\s*["']?([^"')\s]+)/gi)) {
      if (!/^(?:data:|#)/.test(match[1])) specs.push({ specifier: match[1], line: decl.source.start.line });
    }
  });
  return specs;
}

export function extractModuleSpecifiers(source, filePath = "file.ts", onVendor) {
  if (filePath.endsWith(".css")) return cssReferences(postcss.parse(source, { from: filePath }));
  const ast = ts.createSourceFile(filePath, source, ts.ScriptTarget.Latest, true);
  const specs = [];
  function visit(node) {
    const ref = moduleReference(node);
    if (ref) specs.push({ specifier: ref.specifier, line: ast.getLineAndCharacterOfPosition(node.getStart()).line + 1 });
    if (onVendor && branchesOnVendor(node)) onVendor(ast.getLineAndCharacterOfPosition(node.getStart()).line + 1);
    ts.forEachChild(node, visit);
  }
  visit(ast);
  return specs;
}

/**
 * 判定 `desktop/src` 下的相对路径所属内部架构层：
 * 1 (`styles`) -> 2 (`components`) -> 3 (`workbench` 或入口)。
 */
export function classifyWorkbenchLayer(relFromSrc) {
  const norm = normalize(relFromSrc).split(sep).join("/");
  if (norm === "styles" || norm.startsWith("styles/")) return { rank: 1, name: "styles" };
  if (norm === "components" || norm.startsWith("components/")) {
    return { rank: 2, name: "components" };
  }
  if (norm === "workbench" || norm.startsWith("workbench/")) {
    return { rank: 3, name: "workbench" };
  }
  return { rank: 4, name: "entry" };
}

/** 扫描桌面工作台源码内部目录是否存在违反 `styles -> components -> workbench` 单向分层的反向相对导入。 */
export function findWorkbenchLayerViolations(srcRoot, filePath, source) {
  const fromRel = relative(srcRoot, filePath);
  const fromLayer = classifyWorkbenchLayer(fromRel);
  const violations = [];
  const onVendor = isDesktopPreviewOrMockFixture(filePath) ? undefined :
    line => violations.push({ line, detail: "禁止按厂商或模型推断能力" });
  for (const { specifier, line } of extractModuleSpecifiers(source, filePath, onVendor)) {
    if (!specifier) {
      violations.push({ line, detail: "禁止无法静态解析的导入" });
      continue;
    }
    if (!specifier.startsWith(".")) {
      if (!/^(?:solid-js|@kobalte\/core|@tauri-apps\/api)(?:\/|$)/.test(specifier) && specifier !== "@auriga/contract-client")
        violations.push({ line, detail: "禁止跨入口或未知别名导入 " + specifier });
      continue;
    }
    const targetAbs = resolve(dirname(filePath), specifier);
    const targetRel = relative(srcRoot, targetAbs);
    if (targetRel.startsWith("..")) {
      violations.push({
        line,
        detail: `${fromLayer.name} 不得越出 src 目录导入 "${specifier}"`,
      });
      continue;
    }
    const targetLayer = classifyWorkbenchLayer(targetRel);
    if (targetLayer.rank > fromLayer.rank) {
      violations.push({
        line,
        detail: `禁止反向导入 (${fromLayer.name} -> ${targetLayer.name}): "${specifier}"`,
      });
    }
  }
  return violations;
}

/** 递归列出目录下的源码文件（跳过构建产物与依赖目录）。 */
export function listSourceFiles(dir) {
  if (!existsSync(dir)) return [];
  const files = [];
  for (const entry of readdirSync(dir)) {
    if (SKIPPED_DIRS.has(entry)) continue;
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) files.push(...listSourceFiles(full));
    else if (SOURCE_FILE_RE.test(entry)) files.push(full);
  }
  return files;
}

/** 读取 `clients/package.json` 声明的全部工作区包。 */
export function loadWorkspaces(root = CLIENTS_ROOT) {
  const rootPkg = JSON.parse(readFileSync(join(root, "package.json"), "utf8"));
  const workspaces = new Map();
  for (const pattern of rootPkg.workspaces ?? []) {
    if (!pattern.endsWith("/*")) throw new Error(`不支持的工作区模式：${pattern}`);
    const group = pattern.slice(0, -2);
    const groupDir = join(root, group);
    if (!existsSync(groupDir)) continue;
    for (const entry of readdirSync(groupDir)) {
      const dir = join(groupDir, entry);
      const pkgPath = join(dir, "package.json");
      if (!existsSync(pkgPath)) continue;
      const pkg = JSON.parse(readFileSync(pkgPath, "utf8"));
      workspaces.set(pkg.name, { name: pkg.name, dir, group, pkg });
    }
  }
  return workspaces;
}

/** 返回包清单中声明的全部依赖名（含 dev / peer / optional）。 */
export function declaredDependencies(pkg) {
  return [
    ...Object.keys(pkg.dependencies ?? {}),
    ...Object.keys(pkg.devDependencies ?? {}),
    ...Object.keys(pkg.peerDependencies ?? {}),
    ...Object.keys(pkg.optionalDependencies ?? {}),
  ];
}

/** 将绝对路径格式化为相对 `clients/` 的正斜杠路径。 */
export function displayPath(file, root = CLIENTS_ROOT) {
  return relative(root, file).split(sep).join("/");
}
