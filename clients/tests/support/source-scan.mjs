import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, relative, sep } from "node:path";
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
 * 按标识符匹配，也拦截先读取危险属性再调用的写法。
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

const DIRECT_VENDOR_IDENTITY_RE = /(?:^|\.)(?:harness|driver|vendor|provider|model)(?:\??\.?(?:id|name)|_(?:id|name))?$/i;
const DESTRUCTURED_VENDOR_KEY_RE = /^(?:harness|driver|vendor|provider|model)(?:id|name|_(?:id|name))?$/i;
const DERIVED_STRING_METHODS = new Set([
  "trim", "trimStart", "trimEnd", "toLowerCase", "toUpperCase",
  "toLocaleLowerCase", "toLocaleUpperCase", "split", "slice", "substring",
  "substr", "replace", "replaceAll", "normalize", "at", "toString",
  "valueOf", "concat", "padStart", "padEnd",
]);
const KNOWN_VENDOR_KEY_RE = /^(?:codex|agy|antigravity|claude(?:-code)?|gemini(?:-cli)?|opencode)$/i;
const KNOWN_VENDOR_PREFIX_RE = /^(?:codex|agy|antigravity|claude(?:-code)?|gemini(?:-cli)?|opencode)(?::|$)/i;
const KNOWN_DRIVER_KEY_RE = /^(?:codex|agy|antigravity|claude(?:-code)?|gemini(?:-cli)?|opencode|pi)$/i;
const VENDOR_REGEX_RE = /(?:codex|antigravity|\bagy\b|claude|gemini|opencode)/i;
const RECORD_KEY_PROPS = new Set(["id", "key", "harness", "harnessId", "driver", "driverId", "vendor", "match"]);
const RECORD_VALUE_PROPS = new Set(["label", "name", "title", "displayName", "value", "text"]);

function isKnownVendorLiteral(value) {
  return typeof value === "string" && KNOWN_VENDOR_KEY_RE.test(value);
}

function isKnownVendorPrefix(value) {
  return typeof value === "string" && KNOWN_VENDOR_PREFIX_RE.test(value);
}

function unwrapExpr(expr) {
  let current = expr;
  while (current) {
    if (ts.isParenthesizedExpression(current) || ts.isAsExpression(current) ||
        ts.isTypeAssertionExpression(current) || ts.isNonNullExpression(current) ||
        (typeof ts.isSatisfiesExpression === "function" && ts.isSatisfiesExpression(current))) {
      current = current.expression;
      continue;
    }
    break;
  }
  return current;
}

function unwrapFreeze(expr) {
  const current = unwrapExpr(expr);
  if (current && ts.isCallExpression(current) && ts.isPropertyAccessExpression(current.expression) &&
      current.expression.expression.getText() === "Object" && current.expression.name.text === "freeze" &&
      current.arguments.length === 1) {
    return unwrapExpr(current.arguments[0]);
  }
  return current;
}

function lookupScope(scopes, kind, name) {
  for (let i = scopes.length - 1; i >= 0; i -= 1) {
    const scope = scopes[i];
    if (scope.shadowed.has(name) && !scope[kind].has(name)) return undefined;
    if (scope[kind].has(name)) return scope[kind].get(name);
  }
  return undefined;
}

function staticStringValue(expr, scopes) {
  const node = unwrapExpr(expr);
  if (!node) return undefined;
  if (ts.isStringLiteralLike(node)) return node.text;
  if (ts.isIdentifier(node)) return lookupScope(scopes, "strings", node.text);
  return undefined;
}

function staticPropertyKey(name, scopes) {
  if (ts.isIdentifier(name) || ts.isStringLiteralLike(name)) return name.text;
  if (ts.isComputedPropertyName(name)) return staticStringValue(name.expression, scopes);
  return undefined;
}

function pairEntries(arrayExpr, scopes) {
  const arr = unwrapFreeze(arrayExpr);
  if (!arr || !ts.isArrayLiteralExpression(arr)) return undefined;
  const entries = [];
  for (const el of arr.elements) {
    const pair = unwrapExpr(el);
    if (!pair || !ts.isArrayLiteralExpression(pair) || pair.elements.length < 1) continue;
    const key = staticStringValue(pair.elements[0], scopes);
    if (!key) continue;
    const val = pair.elements.length >= 2 ? staticStringValue(pair.elements[1], scopes) : undefined;
    entries.push({ key, stringValue: val });
  }
  return entries.length ? entries : undefined;
}

function recordEntries(arrayExpr, scopes) {
  const arr = unwrapFreeze(arrayExpr);
  if (!arr || !ts.isArrayLiteralExpression(arr)) return undefined;
  const entries = [];
  for (const el of arr.elements) {
    const obj = unwrapFreeze(el);
    if (!obj || !ts.isObjectLiteralExpression(obj)) continue;
    let key;
    let stringValue;
    for (const prop of obj.properties) {
      if (!ts.isPropertyAssignment(prop)) continue;
      const propName = staticPropertyKey(prop.name, scopes);
      if (!propName) continue;
      const val = staticStringValue(prop.initializer, scopes);
      if (typeof val !== "string" || !val) continue;
      if (!key && RECORD_KEY_PROPS.has(propName)) key = val;
      else if (!stringValue && RECORD_VALUE_PROPS.has(propName)) stringValue = val;
    }
    if (key) entries.push({ key, stringValue });
  }
  return entries.length ? entries : undefined;
}

function inspectStaticCollection(expr, scopes) {
  const node = unwrapFreeze(expr);
  if (!node) return undefined;
  if (ts.isObjectLiteralExpression(node)) {
    const entries = [];
    for (const prop of node.properties) {
      if (!ts.isPropertyAssignment(prop)) continue;
      const key = staticPropertyKey(prop.name, scopes);
      if (!key) continue;
      entries.push({ key, stringValue: staticStringValue(prop.initializer, scopes) });
    }
    return entries.length ? { kind: "object", entries } : undefined;
  }
  if (ts.isArrayLiteralExpression(node)) {
    const pairs = pairEntries(node, scopes);
    if (pairs) return { kind: "pairs", entries: pairs };
    const records = recordEntries(node, scopes);
    if (records) return { kind: "records", entries: records };
    const keys = [];
    for (const el of node.elements) {
      const text = staticStringValue(el, scopes);
      if (text) keys.push(text);
    }
    return keys.length ? { kind: "array", entries: keys.map((key) => ({ key })) } : undefined;
  }
  if (ts.isCallExpression(node) && ts.isPropertyAccessExpression(node.expression) &&
      node.expression.expression.getText() === "Object" && node.expression.name.text === "fromEntries" &&
      node.arguments.length >= 1) {
    const entries = pairEntries(node.arguments[0], scopes);
    return entries ? { kind: "object", entries } : undefined;
  }
  if (ts.isNewExpression(node) && ts.isIdentifier(node.expression) && node.arguments?.length) {
    if (node.expression.text === "Map") {
      const entries = pairEntries(node.arguments[0], scopes);
      return entries ? { kind: "map", entries } : undefined;
    }
    if (node.expression.text === "Set") {
      const arr = unwrapFreeze(node.arguments[0]);
      if (!arr || !ts.isArrayLiteralExpression(arr)) return undefined;
      const keys = [];
      for (const el of arr.elements) {
        const text = staticStringValue(el, scopes);
        if (text) keys.push(text);
      }
      return keys.length ? { kind: "set", entries: keys.map((key) => ({ key })) } : undefined;
    }
  }
  return undefined;
}

function resolveStaticCollection(expr, scopes, externalTables) {
  const direct = inspectStaticCollection(expr, scopes);
  if (direct) return direct;
  const node = unwrapExpr(expr);
  if (node && ts.isIdentifier(node)) {
    const local = lookupScope(scopes, "tables", node.text);
    if (local) return local;
    const ext = externalTables?.get(node.text);
    if (ext) return ext;
  }
  return undefined;
}

function hasKnownVendorCollection(collection) {
  if (!collection) return false;
  let driverKeyCount = 0;
  for (const { key } of collection.entries) {
    if (KNOWN_VENDOR_KEY_RE.test(key)) return true;
    if (KNOWN_DRIVER_KEY_RE.test(key)) driverKeyCount += 1;
  }
  return driverKeyCount >= 2;
}

function isFixedVendorBrandTable(collection) {
  if (!collection || !["object", "map", "pairs", "records"].includes(collection.kind)) return false;
  let driverKeyCount = 0;
  let strongVendorLabel = false;
  for (const { key, stringValue } of collection.entries) {
    if (KNOWN_DRIVER_KEY_RE.test(key)) driverKeyCount += 1;
    if (KNOWN_VENDOR_KEY_RE.test(key) && typeof stringValue === "string" && stringValue.trim().length > 0) {
      strongVendorLabel = true;
    }
  }
  return driverKeyCount >= 2 || strongVendorLabel;
}

function isDirectVendorIdentity(expr) {
  const node = unwrapExpr(expr);
  if (!node || (!ts.isIdentifier(node) && !ts.isPropertyAccessExpression(node))) return false;
  return DIRECT_VENDOR_IDENTITY_RE.test(node.getText().replace(/\s+/g, ""));
}

function isVendorIdentityExpr(expr, scopes) {
  const node = unwrapExpr(expr);
  if (!node) return false;
  if (isDirectVendorIdentity(node)) return true;
  if (ts.isIdentifier(node)) return lookupScope(scopes, "tainted", node.text) === true;
  if (ts.isBinaryExpression(node) &&
      (node.operatorToken.kind === ts.SyntaxKind.QuestionQuestionToken ||
       node.operatorToken.kind === ts.SyntaxKind.BarBarToken)) {
    return isVendorIdentityExpr(node.left, scopes) || isVendorIdentityExpr(node.right, scopes);
  }
  if (ts.isConditionalExpression(node)) {
    return isVendorIdentityExpr(node.whenTrue, scopes) || isVendorIdentityExpr(node.whenFalse, scopes);
  }
  if (ts.isElementAccessExpression(node)) {
    return isVendorIdentityExpr(node.expression, scopes);
  }
  if (ts.isCallExpression(node)) {
    if (ts.isPropertyAccessExpression(node.expression) &&
        DERIVED_STRING_METHODS.has(node.expression.name.text)) {
      return isVendorIdentityExpr(node.expression.expression, scopes);
    }
    if (ts.isIdentifier(node.expression) && node.arguments.length >= 1) {
      if (node.expression.text === "String") return isVendorIdentityExpr(node.arguments[0], scopes);
      if (lookupScope(scopes, "passthroughFns", node.expression.text) === true) {
        return isVendorIdentityExpr(node.arguments[0], scopes);
      }
    }
  }
  return false;
}

function isPassthroughFunction(fnNode, scopes) {
  if (!fnNode || !fnNode.parameters?.length) return false;
  const first = fnNode.parameters[0];
  if (!ts.isIdentifier(first.name)) return false;
  const probeScope = {
    shadowed: new Set([first.name.text]),
    tainted: new Map([[first.name.text, true]]),
    tables: new Map(),
    strings: new Map(),
    passthroughFns: new Map(),
  };
  const probeScopes = [...scopes, probeScope];
  if (!ts.isBlock(fnNode.body)) {
    return isVendorIdentityExpr(fnNode.body, probeScopes);
  }
  if (fnNode.body.statements.length === 0 || fnNode.body.statements.length > 4) return false;
  for (const stmt of fnNode.body.statements) {
    if (ts.isVariableStatement(stmt)) {
      for (const decl of stmt.declarationList.declarations) {
        if (ts.isIdentifier(decl.name) && decl.initializer) {
          probeScope.shadowed.add(decl.name.text);
          if (isVendorIdentityExpr(decl.initializer, probeScopes)) probeScope.tainted.set(decl.name.text, true);
        }
      }
      continue;
    }
    if (ts.isReturnStatement(stmt) && stmt.expression) {
      return isVendorIdentityExpr(stmt.expression, probeScopes);
    }
    return false;
  }
  return false;
}

function callbackComparesVendorIdentity(callbackExpr, scopes) {
  const fn = unwrapExpr(callbackExpr);
  if (!fn || (!ts.isArrowFunction(fn) && !ts.isFunctionExpression(fn))) return false;
  let found = false;
  function walk(node) {
    if (found) return;
    if (ts.isBinaryExpression(node) && /^(?:===?|!==?)$/.test(node.operatorToken.getText())) {
      if (isVendorIdentityExpr(node.left, scopes) || isVendorIdentityExpr(node.right, scopes)) {
        found = true;
        return;
      }
    }
    ts.forEachChild(node, walk);
  }
  walk(fn.body);
  return found;
}

function hasVendorRegex(expr) {
  const node = unwrapExpr(expr);
  if (!node) return false;
  if (ts.isRegularExpressionLiteral(node)) return VENDOR_REGEX_RE.test(node.text);
  if (ts.isNewExpression(node) && ts.isIdentifier(node.expression) &&
      node.expression.text === "RegExp" && node.arguments?.[0] &&
      ts.isStringLiteralLike(node.arguments[0])) {
    return VENDOR_REGEX_RE.test(node.arguments[0].text);
  }
  return false;
}

function branchesOnVendorWithScopes(node, scopes, externalTables) {
  if (ts.isBinaryExpression(node)) {
    const op = node.operatorToken.getText();
    if (/^(?:===?|!==?)$/.test(op)) {
      const leftStr = staticStringValue(node.left, scopes);
      const rightStr = staticStringValue(node.right, scopes);
      if ((isVendorIdentityExpr(node.left, scopes) && typeof rightStr === "string" && rightStr.length > 0) ||
          (isVendorIdentityExpr(node.right, scopes) && typeof leftStr === "string" && leftStr.length > 0)) {
        return true;
      }
      // 不依赖特定形参/变量名：非图标生产代码中任何运行时值与已知驱动厂商标识字面量比较均视为特判。
      return (isKnownVendorLiteral(rightStr) && typeof leftStr !== "string") ||
        (isKnownVendorLiteral(leftStr) && typeof rightStr !== "string");
    }
    if (node.operatorToken.kind === ts.SyntaxKind.InKeyword) {
      const table = resolveStaticCollection(node.right, scopes, externalTables);
      return table?.kind === "object" && (isVendorIdentityExpr(node.left, scopes) || hasKnownVendorCollection(table));
    }
    return false;
  }
  if (ts.isCaseClause(node)) {
    const caseStr = staticStringValue(node.expression, scopes);
    if (typeof caseStr !== "string" || caseStr.length === 0) return false;
    return isVendorIdentityExpr(node.parent.parent.expression, scopes) || isKnownVendorLiteral(caseStr);
  }
  if (ts.isElementAccessExpression(node) && node.argumentExpression) {
    const table = resolveStaticCollection(node.expression, scopes, externalTables);
    return table?.kind === "object" &&
      (isVendorIdentityExpr(node.argumentExpression, scopes) || hasKnownVendorCollection(table));
  }
  if (!ts.isCallExpression(node) || !ts.isPropertyAccessExpression(node.expression)) return false;
  const { expression, name } = node.expression;
  const arg0 = node.arguments[0];
  if (!arg0) return false;
  if (/^(?:startsWith|endsWith|includes)$/.test(name.text)) {
    const argStr = staticStringValue(arg0, scopes);
    if (typeof argStr === "string" && argStr.length > 0) {
      if (isVendorIdentityExpr(expression, scopes)) return true;
      if (isKnownVendorPrefix(argStr) && typeof staticStringValue(expression, scopes) !== "string") return true;
    }
  }
  if (name.text === "includes") {
    const list = resolveStaticCollection(expression, scopes, externalTables);
    if (list?.kind === "array" && (isVendorIdentityExpr(arg0, scopes) || hasKnownVendorCollection(list))) return true;
  }
  if (name.text === "has" || name.text === "get") {
    const col = resolveStaticCollection(expression, scopes, externalTables);
    if (col && ((name.text === "has" && (col.kind === "set" || col.kind === "map")) ||
        (name.text === "get" && col.kind === "map")) &&
        (isVendorIdentityExpr(arg0, scopes) || hasKnownVendorCollection(col))) {
      return true;
    }
  }
  if (name.text === "find" || name.text === "some" || name.text === "filter") {
    const col = resolveStaticCollection(expression, scopes, externalTables);
    if (col && ["pairs", "records", "array"].includes(col.kind) &&
        (hasKnownVendorCollection(col) || callbackComparesVendorIdentity(arg0, scopes))) {
      return true;
    }
  }
  if (name.text === "hasOwn" && unwrapExpr(expression)?.getText() === "Object" && node.arguments.length >= 2) {
    const table = resolveStaticCollection(arg0, scopes, externalTables);
    if (table?.kind === "object" &&
        (isVendorIdentityExpr(node.arguments[1], scopes) || hasKnownVendorCollection(table))) return true;
  }
  if (name.text === "call" && node.arguments.length >= 2 &&
      ts.isPropertyAccessExpression(expression) && expression.name.text === "hasOwnProperty") {
    const table = resolveStaticCollection(arg0, scopes, externalTables);
    if (table?.kind === "object" &&
        (isVendorIdentityExpr(node.arguments[1], scopes) || hasKnownVendorCollection(table))) return true;
  }
  if ((name.text === "test" || name.text === "exec") && hasVendorRegex(expression)) return true;
  if (name.text === "match" && hasVendorRegex(arg0)) return true;
  return false;
}

/** 能力与展示名来自所属节点声明。除获准图标映射外，禁止按驱动/厂商/模型名特判或维护固定名称映射表。 */
export function branchesOnVendor(node) {
  return branchesOnVendorWithScopes(node, [{
    shadowed: new Set(), tainted: new Map(), tables: new Map(), strings: new Map(), passthroughFns: new Map(),
  }]);
}

/**
 * 扫描单个脚本/表达式 AST 中的厂商特判、局部别名拆分比较、辅助函数透传及等价固定名称映射表。
 * 返回 `{ lines, tables }`，其中 `tables` 可传递给同一 SFC 的模板表达式继续检查跨块静态表索引。
 */
export function scanVendorBranches(ast, externalTables) {
  const lines = [];
  const reported = new Set();
  const topTables = new Map();
  const createScope = () => ({
    shadowed: new Set(), tainted: new Map(), tables: new Map(), strings: new Map(), passthroughFns: new Map(),
  });
  const scopes = [createScope()];

  function recordLine(node) {
    const line = ast.getLineAndCharacterOfPosition(node.getStart()).line + 1;
    if (!reported.has(line)) {
      reported.add(line);
      lines.push(line);
    }
  }

  function bindName(scope, nameNode, init, isConst) {
    if (ts.isIdentifier(nameNode)) {
      const id = nameNode.text;
      scope.shadowed.add(id);
      if (init && isVendorIdentityExpr(init, scopes)) scope.tainted.set(id, true);
      const col = init ? inspectStaticCollection(init, scopes) : undefined;
      if (col) {
        scope.tables.set(id, col);
        if (scopes.length === 1) topTables.set(id, col);
      }
      const fnInit = init ? unwrapExpr(init) : undefined;
      if (fnInit && (ts.isArrowFunction(fnInit) || ts.isFunctionExpression(fnInit)) &&
          isPassthroughFunction(fnInit, scopes)) {
        scope.passthroughFns.set(id, true);
      }
      if (isConst && init) {
        const str = staticStringValue(init, scopes);
        if (typeof str === "string" && str.length > 0) scope.strings.set(id, str);
      }
      return;
    }
    if (ts.isObjectBindingPattern(nameNode)) {
      for (const el of nameNode.elements) {
        if (!ts.isIdentifier(el.name)) continue;
        const prop = el.propertyName ? staticPropertyKey(el.propertyName, scopes) : el.name.text;
        scope.shadowed.add(el.name.text);
        if (prop && DESTRUCTURED_VENDOR_KEY_RE.test(prop)) scope.tainted.set(el.name.text, true);
      }
      return;
    }
    if (ts.isArrayBindingPattern(nameNode)) {
      const derived = init ? isVendorIdentityExpr(init, scopes) : false;
      for (const el of nameNode.elements) {
        if (ts.isOmittedExpression(el)) continue;
        if (ts.isIdentifier(el.name)) {
          scope.shadowed.add(el.name.text);
          if (derived) scope.tainted.set(el.name.text, true);
        }
      }
    }
  }

  function createsLexicalScope(node) {
    return ts.isBlock(node) || ts.isFunctionLike(node) || ts.isForStatement(node) ||
      ts.isForInStatement(node) || ts.isForOfStatement(node) || ts.isCatchClause(node);
  }

  function visit(node) {
    const parentScope = scopes[scopes.length - 1];
    if (ts.isFunctionDeclaration(node) && node.name && isPassthroughFunction(node, scopes)) {
      parentScope.shadowed.add(node.name.text);
      parentScope.passthroughFns.set(node.name.text, true);
    }
    const pushed = createsLexicalScope(node);
    if (pushed) {
      const next = createScope();
      scopes.push(next);
      if (ts.isFunctionLike(node)) {
        for (const param of node.parameters) {
          if (ts.isIdentifier(param.name)) {
            next.shadowed.add(param.name.text);
            if (isDirectVendorIdentity(param.name)) next.tainted.set(param.name.text, true);
          } else {
            bindName(next, param.name, undefined, false);
          }
        }
      }
    }
    const scope = scopes[scopes.length - 1];
    if (ts.isVariableDeclaration(node)) {
      const isConst = Boolean(node.parent && ts.isVariableDeclarationList(node.parent) &&
        (node.parent.flags & ts.NodeFlags.Const));
      bindName(scope, node.name, node.initializer, isConst);
    } else if (ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.EqualsToken &&
               ts.isIdentifier(node.left)) {
      const id = node.left.text;
      if (isVendorIdentityExpr(node.right, scopes)) scope.tainted.set(id, true);
      const col = inspectStaticCollection(node.right, scopes);
      if (col) scope.tables.set(id, col);
    }

    if (branchesOnVendorWithScopes(node, scopes, externalTables)) {
      recordLine(node);
    } else if (ts.isObjectLiteralExpression(node) ||
               ts.isArrayLiteralExpression(node) ||
               (ts.isNewExpression(node) && ts.isIdentifier(node.expression) && node.expression.text === "Map") ||
               (ts.isCallExpression(node) && ts.isPropertyAccessExpression(node.expression) &&
                node.expression.expression.getText() === "Object" && node.expression.name.text === "fromEntries")) {
      const col = inspectStaticCollection(node, scopes);
      if (isFixedVendorBrandTable(col)) recordLine(node);
    }

    ts.forEachChild(node, visit);
    if (pushed) scopes.pop();
  }

  visit(ast);
  return { lines, tables: topTables };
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
    ts.forEachChild(node, visit);
  }
  visit(ast);
  if (onVendor) {
    for (const line of scanVendorBranches(ast).lines) onVendor(line);
  }
  return specs;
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
