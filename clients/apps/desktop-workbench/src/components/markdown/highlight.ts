/**
 * 受控单行词法着色器（纯 TypeScript Token 产出，零 HTML 字符串拼接）。
 *
 * 支持四大语言族与安全兜底：
 * - `shell`（sh / bash / zsh / shell / powershell / ps1）：字符串优先，仅行首或空白后的 `#` 为注释（URL `#fragment` 不误染注释）；
 * - `css`（css / scss / less）：注释、字符串、`--css-var`、`#hex` 色值（着色为 `num`，绝不误判为注释）、关键字与数值单位；
 * - `python`（py / python）：`#` 注释、三引号与单双引号字符串、关键字、PascalCase 类型、函数调用与数值；
 * - `c-family`（ts / tsx / js / jsx / rust / rs / json / c / cpp / go / java）：单行与行内块注释、字符串/反引号、关键字、类型、函数调用与数值；
 * - `markdown` / `plain`：基础标题/列表前缀或纯文本兜底。
 */

/** 语法词素分类，映射到 `tokens.css` 与 `timeline.css` 的 `.tok-*` 语义类。 */
export type SyntaxTokenKind =
  | "plain"
  | "kw"
  | "str"
  | "cmt"
  | "typ"
  | "fn"
  | "num"
  | "prop";

/** 单个不可变词法词素。 */
export interface SyntaxToken {
  readonly kind: SyntaxTokenKind;
  readonly text: string;
}

/** 词法着色语言族分类。 */
export type CodeLanguageFamily =
  | "shell"
  | "css"
  | "python"
  | "c-family"
  | "markdown"
  | "plain";

/** 将代码围栏或文件扩展名归一化为词法语言族。 */
export function normalizeFenceLanguage(rawLang: string): CodeLanguageFamily {
  const lower = rawLang.trim().toLowerCase();
  if (!lower) {
    return "plain";
  }
  const clean = lower.startsWith(".") ? lower.slice(1) : lower;
  if (
    clean === "sh" ||
    clean === "bash" ||
    clean === "zsh" ||
    clean === "shell" ||
    clean === "powershell" ||
    clean === "ps1"
  ) {
    return "shell";
  }
  if (clean === "css" || clean === "scss" || clean === "less") {
    return "css";
  }
  if (clean === "py" || clean === "python") {
    return "python";
  }
  if (clean === "md" || clean === "markdown") {
    return "markdown";
  }
  if (
    clean === "ts" ||
    clean === "tsx" ||
    clean === "js" ||
    clean === "jsx" ||
    clean === "mts" ||
    clean === "mjs" ||
    clean === "cjs" ||
    clean === "rs" ||
    clean === "rust" ||
    clean === "json" ||
    clean === "c" ||
    clean === "cpp" ||
    clean === "cc" ||
    clean === "h" ||
    clean === "hpp" ||
    clean === "go" ||
    clean === "java"
  ) {
    return "c-family";
  }
  return "plain";
}

function pushToken(
  tokens: SyntaxToken[],
  kind: SyntaxTokenKind,
  text: string,
): void {
  if (!text) {
    return;
  }
  const prev = tokens[tokens.length - 1];
  if (prev && prev.kind === kind) {
    tokens[tokens.length - 1] = { kind, text: prev.text + text };
    return;
  }
  tokens.push({ kind, text });
}

const SHELL_TOKEN_RE =
  /("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*')|(#.*$)|(\$\{?[A-Za-z_][A-Za-z0-9_]*\}?|--[a-zA-Z0-9-]+)|\b(set|if|then|elif|else|fi|for|in|do|done|case|esac|while|function|return|export|local|echo|exit|true|false|curl|git|npm|cargo)\b|\b(\d+(?:\.\d+)?(?:ms|s|m|h|%)?)\b/g;

function tokenizeShellLine(line: string): readonly SyntaxToken[] {
  const tokens: SyntaxToken[] = [];
  let lastIdx = 0;
  SHELL_TOKEN_RE.lastIndex = 0;
  let m: RegExpExecArray | null;
  while ((m = SHELL_TOKEN_RE.exec(line)) !== null) {
    if (m[2] !== undefined) {
      const hashPos = m.index;
      const before = hashPos > 0 ? line[hashPos - 1] ?? "" : "";
      if (hashPos > 0 && !/\s/.test(before)) {
        // 位于 URL 或单词内部（如 `https://example.com#frag`）的 `#` 不是 Shell 注释。
        pushToken(tokens, "plain", line.slice(lastIdx, hashPos + 1));
        SHELL_TOKEN_RE.lastIndex = hashPos + 1;
        lastIdx = hashPos + 1;
        continue;
      }
    }
    if (m.index > lastIdx) {
      pushToken(tokens, "plain", line.slice(lastIdx, m.index));
    }
    const tok = m[0];
    if (m[1] !== undefined) {
      pushToken(tokens, "str", tok);
    } else if (m[2] !== undefined) {
      pushToken(tokens, "cmt", tok);
    } else if (m[3] !== undefined) {
      pushToken(tokens, "prop", tok);
    } else if (m[4] !== undefined) {
      pushToken(tokens, "kw", tok);
    } else if (m[5] !== undefined) {
      pushToken(tokens, "num", tok);
    } else {
      pushToken(tokens, "plain", tok);
    }
    lastIdx = SHELL_TOKEN_RE.lastIndex;
  }
  if (lastIdx < line.length) {
    pushToken(tokens, "plain", line.slice(lastIdx));
  }
  return tokens.length > 0 ? tokens : [{ kind: "plain", text: line }];
}

const CSS_TOKEN_RE =
  /(\/\*[\s\S]*?\*\/)|("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*')|(--[a-zA-Z0-9-]+)|(#[0-9a-fA-F]{3,8}\b)|(:root|@[a-zA-Z-]+|\b(?:var|rgba|rgb|hsl|calc|min|max|clamp|linear-gradient)\b)|\b(\d+(?:\.\d+)?(?:px|rem|em|ms|s|%|vh|vw|dvh|deg)?)\b/g;

function tokenizeCssLine(line: string): readonly SyntaxToken[] {
  const tokens: SyntaxToken[] = [];
  let lastIdx = 0;
  CSS_TOKEN_RE.lastIndex = 0;
  let m: RegExpExecArray | null;
  while ((m = CSS_TOKEN_RE.exec(line)) !== null) {
    if (m.index > lastIdx) {
      pushToken(tokens, "plain", line.slice(lastIdx, m.index));
    }
    const tok = m[0];
    if (m[1] !== undefined) {
      pushToken(tokens, "cmt", tok);
    } else if (m[2] !== undefined) {
      pushToken(tokens, "str", tok);
    } else if (m[3] !== undefined) {
      pushToken(tokens, "prop", tok);
    } else if (m[4] !== undefined) {
      // `#hex` 颜色字面量着色为 `num`，避免与 Shell/Python 注释混淆。
      pushToken(tokens, "num", tok);
    } else if (m[5] !== undefined) {
      pushToken(tokens, "kw", tok);
    } else if (m[6] !== undefined) {
      pushToken(tokens, "num", tok);
    } else {
      pushToken(tokens, "plain", tok);
    }
    lastIdx = CSS_TOKEN_RE.lastIndex;
  }
  if (lastIdx < line.length) {
    pushToken(tokens, "plain", line.slice(lastIdx));
  }
  return tokens.length > 0 ? tokens : [{ kind: "plain", text: line }];
}

const PY_TOKEN_RE =
  /(#.*$)|("""[\s\S]*?"""|'''[\s\S]*?'''|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*')|\b(import|from|def|class|return|if|elif|else|for|while|in|not|and|or|is|None|True|False|with|as|try|except|finally|raise|yield|async|await|pass|break|continue)\b|\b([A-Z][A-Za-z0-9_]*)\b|\b([a-z_][a-zA-Z0-9_]*)(?=\s*\()|\b(\d+(?:\.\d+)?)\b/g;

function tokenizePythonLine(line: string): readonly SyntaxToken[] {
  const tokens: SyntaxToken[] = [];
  let lastIdx = 0;
  PY_TOKEN_RE.lastIndex = 0;
  let m: RegExpExecArray | null;
  while ((m = PY_TOKEN_RE.exec(line)) !== null) {
    if (m.index > lastIdx) {
      pushToken(tokens, "plain", line.slice(lastIdx, m.index));
    }
    const tok = m[0];
    if (m[1] !== undefined) {
      pushToken(tokens, "cmt", tok);
    } else if (m[2] !== undefined) {
      pushToken(tokens, "str", tok);
    } else if (m[3] !== undefined) {
      pushToken(tokens, "kw", tok);
    } else if (m[4] !== undefined) {
      pushToken(tokens, "typ", tok);
    } else if (m[5] !== undefined) {
      pushToken(tokens, "fn", tok);
    } else if (m[6] !== undefined) {
      pushToken(tokens, "num", tok);
    } else {
      pushToken(tokens, "plain", tok);
    }
    lastIdx = PY_TOKEN_RE.lastIndex;
  }
  if (lastIdx < line.length) {
    pushToken(tokens, "plain", line.slice(lastIdx));
  }
  return tokens.length > 0 ? tokens : [{ kind: "plain", text: line }];
}

const CFAMILY_TOKEN_RE =
  /(\/\/.*$|\/\*[\s\S]*?\*\/)|("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\])*`)|\b(import|export|from|const|let|var|function|async|await|return|if|else|for|while|switch|case|default|break|continue|throw|try|catch|finally|class|interface|type|enum|extends|implements|new|typeof|readonly|fn|pub|struct|impl|trait|match|mod|use|crate|mut|ref|where|true|false|null|undefined|Some|None|Ok|Err|Self|self)\b|\b([A-Z][A-Za-z0-9_]*)\b|\b([a-z_][a-zA-Z0-9_]*)(?=\s*[!(])|\b(\d+(?:\.\d+)?)\b/g;

function tokenizeCFamilyLine(line: string): readonly SyntaxToken[] {
  const tokens: SyntaxToken[] = [];
  let lastIdx = 0;
  CFAMILY_TOKEN_RE.lastIndex = 0;
  let m: RegExpExecArray | null;
  while ((m = CFAMILY_TOKEN_RE.exec(line)) !== null) {
    if (m.index > lastIdx) {
      pushToken(tokens, "plain", line.slice(lastIdx, m.index));
    }
    const tok = m[0];
    if (m[1] !== undefined) {
      pushToken(tokens, "cmt", tok);
    } else if (m[2] !== undefined) {
      pushToken(tokens, "str", tok);
    } else if (m[3] !== undefined) {
      pushToken(tokens, "kw", tok);
    } else if (m[4] !== undefined) {
      pushToken(tokens, "typ", tok);
    } else if (m[5] !== undefined) {
      pushToken(tokens, "fn", tok);
    } else if (m[6] !== undefined) {
      pushToken(tokens, "num", tok);
    } else {
      pushToken(tokens, "plain", tok);
    }
    lastIdx = CFAMILY_TOKEN_RE.lastIndex;
  }
  if (lastIdx < line.length) {
    pushToken(tokens, "plain", line.slice(lastIdx));
  }
  return tokens.length > 0 ? tokens : [{ kind: "plain", text: line }];
}

function tokenizeMarkdownLine(line: string): readonly SyntaxToken[] {
  if (/^\s*#+\s/.test(line)) {
    return [{ kind: "kw", text: line }];
  }
  const bullet = /^(\s*(?:[-*+]|\d+\.)\s+)(.*)$/.exec(line);
  if (bullet) {
    return [
      { kind: "prop", text: bullet[1] ?? "" },
      { kind: "plain", text: bullet[2] ?? "" },
    ];
  }
  return [{ kind: "plain", text: line }];
}

/** 对单行代码按指定围栏语言做无 HTML 注入的词法分词。 */
export function tokenizeCodeLine(
  rawLine: string,
  rawLang: string,
): readonly SyntaxToken[] {
  const family = normalizeFenceLanguage(rawLang);
  switch (family) {
    case "shell":
      return tokenizeShellLine(rawLine);
    case "css":
      return tokenizeCssLine(rawLine);
    case "python":
      return tokenizePythonLine(rawLine);
    case "c-family":
      return tokenizeCFamilyLine(rawLine);
    case "markdown":
      return tokenizeMarkdownLine(rawLine);
    case "plain":
    default:
      return [{ kind: "plain", text: rawLine }];
  }
}
