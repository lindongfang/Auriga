import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";

/** 前端工作区根目录（`clients/`）。 */
export const CLIENTS_ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..");

/** 纳入扫描的源码扩展名。 */
const SOURCE_FILE_RE = /\.(?:[cm]?[jt]sx?|html|vue)$/;

/** 扫描时跳过的目录名。 */
const SKIPPED_DIRS = new Set(["node_modules", "dist", ".turbo", "coverage"]);

/**
 * 会把字符串按 HTML 解析并注入 DOM 的危险接口。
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

/** 桌面工作台禁止使用的原生分裂外观表单控件（统一改用 受控 Vue 控件）。 */
export const FORBIDDEN_NATIVE_SELECT = Object.freeze([
  { name: "native <select>", re: /<select(?:\s|>)/i },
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
