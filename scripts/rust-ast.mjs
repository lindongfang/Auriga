import { existsSync, mkdtempSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';

const requireFromHere = createRequire(import.meta.url);

/**
 * 跨平台解析 `@ast-grep/cli` 原生二进制可执行文件路径（Windows 使用 `ast-grep.exe`，其余平台使用 `ast-grep`）。
 * @returns {string}
 */
function resolveAstGrepBinary() {
  const pkgJsonPath = requireFromHere.resolve('@ast-grep/cli/package.json');
  const pkgDir = dirname(pkgJsonPath);
  const binName = process.platform === 'win32' ? 'ast-grep.exe' : 'ast-grep';
  const binPath = join(pkgDir, binName);
  if (!existsSync(binPath)) {
    throw new Error(`@ast-grep/cli binary not found at ${binPath}`);
  }
  return binPath;
}

const AST_GREP_BIN = resolveAstGrepBinary();

/**
 * 统一 Rust Tree-sitter AST 提取规则集：
 * - 全部目标节点直接按 Tree-sitter AST 提取；
 * - 借助 `cfg-test-candidates` / `const-cfg-candidates` 将命中的 `#[cfg(...)]` 原始属性作为 secondary labels 返回，
 *   由 JS 层去注释后做真正括号平衡的布尔条件解析（彻底根治 R4-F4 生产恒真 `#[cfg(all(any(windows, test)))]` / 注释绕过与假阳性）；
 * - `all-unsafe` 完整覆盖 Rust 2024 `#[unsafe(...)]` 属性与带空白/注释的 `unsafe trait`/`unsafe impl`（R4-F5 修复）；
 * - `prod-path-attr` 捕获 `#[path = "..."]` 跨层挂载属性（R4-F6 修复）；
 * - `prod-string` 同时覆盖普通串、原始串、字节串与 C 串（R4-F8 修复）。
 */
const RUST_FACTS_INLINE_RULES = `
id: all-unsafe
language: Rust
rule:
  any:
    - kind: unsafe_block
    - kind: function_modifiers
      regex: '\\bunsafe\\b'
    - kind: function_type
      regex: '\\bunsafe\\b'
    - kind: trait_item
      regex: '\\bunsafe\\b'
    - kind: impl_item
      regex: '\\bunsafe\\b'
    - kind: foreign_mod_item
      regex: '\\bunsafe\\b'
    - kind: attribute_item
      regex: '\\bunsafe\\b'
---
id: rust-use
language: Rust
rule:
  kind: use_declaration
---
id: rust-extern-crate
language: Rust
rule:
  kind: extern_crate_declaration
---
id: rust-scoped-path
language: Rust
rule:
  all:
    - any:
        - kind: scoped_identifier
        - kind: scoped_type_identifier
    - not:
        inside:
          any:
            - kind: scoped_identifier
            - kind: scoped_type_identifier
          stopBy: neighbor
    - not:
        inside:
          kind: use_declaration
          stopBy: end
---
id: rust-string
language: Rust
rule:
  all:
    - any:
        - kind: string_literal
        - kind: raw_string_literal
    - not:
        inside:
          kind: attribute_item
          stopBy: end
---
id: rust-ident
language: Rust
rule:
  any:
    - kind: identifier
      regex: '^(?:r#)?(?:system_prompt|switch_session|switchSession|auriga_plugin_codex|auriga_plugin_pi)$'
    - kind: field_identifier
      regex: '^(?:r#)?(?:system_prompt|switch_session|switchSession)$'
---
id: rust-path-attr
language: Rust
rule:
  kind: attribute_item
  regex: '\\bpath\\b'
---
id: rust-top-const
language: Rust
rule:
  kind: const_item
  inside:
    kind: source_file
    stopBy: neighbor
---
id: cfg-test-spans
language: Rust
utils:
  test-cfg-attr:
    all:
      - kind: attribute_item
      - regex: '^#\\s*\\[\\s*cfg\\b'
      - regex: '\\btest\\b'
  has-test-cfg:
    any:
      - follows:
          matches: test-cfg-attr
          stopBy:
            not:
              any:
                - kind: attribute_item
                - kind: line_comment
                - kind: block_comment
      - all:
          - any:
              - kind: field_initializer
              - kind: shorthand_field_initializer
              - kind: base_field_initializer
              - kind: match_arm
          - has:
              matches: test-cfg-attr
              stopBy: neighbor
rule:
  all:
    - any:
        - kind: mod_item
        - kind: function_item
        - kind: function_signature_item
        - kind: struct_item
        - kind: enum_item
        - kind: union_item
        - kind: trait_item
        - kind: impl_item
        - kind: type_item
        - kind: const_item
        - kind: static_item
        - kind: use_declaration
        - kind: extern_crate_declaration
        - kind: foreign_mod_item
        - kind: macro_definition
        - kind: macro_invocation
        - kind: field_declaration
        - kind: enum_variant
        - kind: parameter
        - kind: self_parameter
        - kind: field_initializer
        - kind: shorthand_field_initializer
        - kind: base_field_initializer
        - kind: match_arm
        - kind: let_declaration
        - kind: expression_statement
        - kind: block
        - kind: attribute_item
        - kind: primitive_type
        - kind: type_identifier
        - kind: scoped_type_identifier
        - kind: reference_type
        - kind: generic_type
        - kind: tuple_type
        - kind: array_type
        - kind: string_literal
        - kind: raw_string_literal
        - kind: scoped_identifier
        - kind: call_expression
        - kind: struct_expression
        - kind: identifier
    - matches: has-test-cfg
---
id: top-const-cfg-candidates
language: Rust
utils:
  any-cfg-attr:
    kind: attribute_item
    regex: '^#\\s*\\[\\s*cfg\\b'
rule:
  kind: const_item
  inside:
    kind: source_file
    stopBy: neighbor
  follows:
    matches: any-cfg-attr
    stopBy:
      not:
        any:
          - kind: attribute_item
          - kind: line_comment
          - kind: block_comment
`;

/**
 * @typedef {{
 *   hasUnsafe: boolean,
 *   hasPathAttribute: boolean,
 *   prodUses: string[],
 *   prodExternCrates: string[],
 *   prodScopedPaths: string[],
 *   prodStrings: string[],
 *   prodForbiddenIdents: string[],
 *   topLevelPubConstStrs: Map<string, string | null>,
 * }} RustAstFacts
 */

/**
 * 创建空的 Rust AST 事实容器。
 * @returns {RustAstFacts}
 */
function createEmptyFacts() {
  return {
    hasUnsafe: false,
    hasPathAttribute: false,
    prodUses: [],
    prodExternCrates: [],
    prodScopedPaths: [],
    prodStrings: [],
    prodForbiddenIdents: [],
    topLevelPubConstStrs: new Map(),
  };
}

/**
 * 去除纯 Rust 路径、属性或 `use` 树中的行注释与嵌套块注释。
 * @param {string} text
 * @returns {string}
 */
export function stripCommentsInRustPath(text) {
  let out = '';
  let i = 0;
  while (i < text.length) {
    if (text[i] === '/' && text[i + 1] === '/') {
      i += 2;
      while (i < text.length && text[i] !== '\n') i += 1;
      out += ' ';
      continue;
    }
    if (text[i] === '/' && text[i + 1] === '*') {
      let depth = 1;
      i += 2;
      while (i < text.length && depth > 0) {
        if (text[i] === '/' && text[i + 1] === '*') {
          depth += 1;
          i += 2;
        } else if (text[i] === '*' && text[i + 1] === '/') {
          depth -= 1;
          i += 2;
        } else {
          i += 1;
        }
      }
      out += ' ';
      continue;
    }
    out += text[i] ?? '';
    i += 1;
  }
  return out;
}

/**
 * 按括号深度 0 拆分逗号参数列表（用于精确解析 Rust `#[cfg(...)]` 条件树）。
 * @param {string} expr
 * @returns {string[]}
 */
function splitCfgTopLevelArgs(expr) {
  /** @type {string[]} */
  const args = [];
  let depth = 0;
  let inString = false;
  let start = 0;
  for (let i = 0; i < expr.length; i += 1) {
    const ch = expr[i];
    if (inString) {
      if (ch === '\\') {
        i += 1;
      } else if (ch === '"') {
        inString = false;
      }
      continue;
    }
    if (ch === '"') {
      inString = true;
    } else if (ch === '(') {
      depth += 1;
    } else if (ch === ')' && depth > 0) {
      depth -= 1;
    } else if (ch === ',' && depth === 0) {
      const part = expr.slice(start, i).trim();
      if (part) args.push(part);
      start = i + 1;
    }
  }
  const tail = expr.slice(start).trim();
  if (tail) args.push(tail);
  return args;
}

/**
 * 解析外层 `#[cfg(<inner>)]` 的 `<inner>` 表达式（先剥除全部行/块注释，防止属性内注释伪造 `, test` 绕过）。
 * @param {string} attrText
 * @returns {string | null}
 */
function extractCfgInnerExpr(attrText) {
  const cleaned = stripCommentsInRustPath(attrText).trim();
  const outer = /^#\s*\[\s*([\s\S]+?)\s*\]$/.exec(cleaned);
  if (!outer?.[1]) return null;
  const cfgMatch = /^cfg\s*\(([\s\S]*)\)$/.exec(outer[1].trim());
  return cfgMatch ? (cfgMatch[1] ?? '').trim() : null;
}

/**
 * 递归判定 Rust `cfg(...)` 条件表达式是否保证仅在 `#[cfg(test)]` 测试构建下激活（R4-F4 修复）：
 * - `test` -> true；
 * - `all(a, b, ...)` -> 任一顶层合取子项保证仅测试激活 -> true；
 * - `any(...)` / `all()` / `test_flag` / `all(any(windows, test))` -> false（绝不豁免生产代码）。
 * @param {string} expr
 * @returns {boolean}
 */
function isGuaranteedTestCfgExpr(expr) {
  const trimmed = expr.trim();
  if (trimmed === 'test') return true;
  const allMatch = /^all\s*\(([\s\S]*)\)$/.exec(trimmed);
  if (allMatch) {
    const args = splitCfgTopLevelArgs(allMatch[1] ?? '');
    return args.length > 0 && args.some((arg) => isGuaranteedTestCfgExpr(arg));
  }
  return false;
}

/**
 * 判定单个 `#[cfg(...)]` 属性是否保证仅在测试模式下激活。
 * @param {string} attrText
 * @returns {boolean}
 */
export function isGuaranteedTestCfgAttribute(attrText) {
  const inner = extractCfgInnerExpr(attrText);
  return inner !== null && isGuaranteedTestCfgExpr(inner);
}

/**
 * 递归判定 `cfg(...)` 在当前 Windows 生产目标下是否必定永假（用于排除 `#[cfg(any())]` / `#[cfg(not(windows))]` 死分支，R4-F7 修复）。
 * @param {string} expr
 * @returns {boolean}
 */
function isDeadWindowsProdCfgExpr(expr) {
  const trimmed = expr.trim();
  if (trimmed === 'test' || trimmed === 'unix') return true;
  const anyMatch = /^any\s*\(([\s\S]*)\)$/.exec(trimmed);
  if (anyMatch) {
    const args = splitCfgTopLevelArgs(anyMatch[1] ?? '');
    return args.length === 0 || args.every((arg) => isDeadWindowsProdCfgExpr(arg));
  }
  const allMatch = /^all\s*\(([\s\S]*)\)$/.exec(trimmed);
  if (allMatch) {
    const args = splitCfgTopLevelArgs(allMatch[1] ?? '');
    return args.some((arg) => isDeadWindowsProdCfgExpr(arg));
  }
  const notMatch = /^not\s*\(([\s\S]*)\)$/.exec(trimmed);
  if (notMatch) {
    const inner = (notMatch[1] ?? '').trim();
    if (inner === 'windows') return true;
    const innerAll = /^all\s*\(([\s\S]*)\)$/.exec(inner);
    if (innerAll && splitCfgTopLevelArgs(innerAll[1] ?? '').length === 0) return true;
  }
  return false;
}

/**
 * 判定单个 `#[cfg(...)]` 属性在 Windows 生产构建下是否恒为死分支。
 * @param {string} attrText
 * @returns {boolean}
 */
function isDeadWindowsProdCfgAttribute(attrText) {
  const inner = extractCfgInnerExpr(attrText);
  return inner !== null && isDeadWindowsProdCfgExpr(inner);
}

/**
 * 解码 Rust 普通字符串、原始字符串、字节串与 C 串字面量（完整解码 `\xNN`、`\u{...}` 与 `\` 续行符，R4-F8 修复）。
 * @param {string} rawLiteral
 * @returns {string | null}
 */
export function decodeRustStringLiteral(rawLiteral) {
  const trimmed = rawLiteral.trim();
  const rawMatch = /^(?:b|c)?r(#*)"([\s\S]*)"\1$/.exec(trimmed);
  if (rawMatch) return rawMatch[2] ?? '';

  const normalMatch = /^(?:b|c)?"([\s\S]*)"$/.exec(trimmed);
  if (!normalMatch) return null;
  const body = normalMatch[1] ?? '';

  let out = '';
  for (let i = 0; i < body.length; i += 1) {
    const ch = body[i];
    if (ch !== '\\') {
      out += ch ?? '';
      continue;
    }
    const next = body[i + 1];
    if (next === undefined) break;
    // 行续接：`\` 后紧跟换行（LF 或 CRLF）及前导空白全部忽略
    if (next === '\n' || (next === '\r' && body[i + 2] === '\n')) {
      i += next === '\r' ? 2 : 1;
      while (i + 1 < body.length && (body[i + 1] === ' ' || body[i + 1] === '\t' || body[i + 1] === '\n' || body[i + 1] === '\r')) {
        i += 1;
      }
      continue;
    }
    if (next === 'n') {
      out += '\n';
      i += 1;
    } else if (next === 'r') {
      out += '\r';
      i += 1;
    } else if (next === 't') {
      out += '\t';
      i += 1;
    } else if (next === '0') {
      out += '\0';
      i += 1;
    } else if (next === '"' || next === '\'' || next === '\\') {
      out += next;
      i += 1;
    } else if (next === 'x' && i + 3 < body.length) {
      const hex = body.slice(i + 2, i + 4);
      if (/^[0-9a-fA-F]{2}$/.test(hex)) {
        out += String.fromCharCode(Number.parseInt(hex, 16));
        i += 3;
      } else {
        out += next;
        i += 1;
      }
    } else if (next === 'u' && body[i + 2] === '{') {
      const closeBrace = body.indexOf('}', i + 3);
      if (closeBrace !== -1) {
        const hex = body.slice(i + 3, closeBrace).replace(/_/g, '');
        if (/^[0-9a-fA-F]{1,6}$/.test(hex)) {
          const cp = Number.parseInt(hex, 16);
          if (cp <= 0x10ffff) {
            out += String.fromCodePoint(cp);
            i = closeBrace;
            continue;
          }
        }
      }
      out += next;
      i += 1;
    } else {
      out += next;
      i += 1;
    }
  }
  return out;
}

/**
 * 判断 `all-unsafe` 候选 AST 节点是否真正包含 Rust `unsafe` 语法（兼容 Rust 2024 `#[unsafe(...)]`
 * 及含空白或块注释修饰的 `unsafe trait`，R4-F5 修复）。
 * @param {string} nodeText
 * @returns {boolean}
 */
function isRealRustUnsafeNode(nodeText) {
  const trimmed = nodeText.trim();
  // 1. 属性节点：去注释后必须精确匹配 Rust 2024 `#[unsafe(...)]`（排除 `#[doc = "unsafe"]` 与 `#![forbid(unsafe_code)]`）
  if (trimmed.startsWith('#')) {
    const cleaned = stripCommentsInRustPath(trimmed).trim();
    return /^#\s*\[\s*unsafe\s*\(/.test(cleaned);
  }
  // 2. trait / impl / extern 块：仅检查头部 `{` 之前（去注释后含 `\bunsafe\b`，不误判体内字符串/注释）
  const braceIdx = trimmed.indexOf('{');
  const head = braceIdx !== -1 ? trimmed.slice(0, braceIdx) : trimmed;
  if (/^(?:pub\b|unsafe\b|async\b|const\b|extern\b|trait\b|impl\b|fn\b)/.test(head)) {
    return /\bunsafe\b/.test(stripCommentsInRustPath(head));
  }
  return true;
}

/**
 * 从 `=` 右侧表达式中剥除前导与尾随的空白/行注释/嵌套块注释，提取干净的字符串字面量（R4-F7 修复）。
 * @param {string} rawRhs
 * @returns {string}
 */
function extractRhsLiteralExpression(rawRhs) {
  let i = 0;
  const len = rawRhs.length;
  // 跳过前导空白与注释
  while (i < len) {
    if (/\s/.test(rawRhs[i] ?? '')) {
      i += 1;
      continue;
    }
    if (rawRhs[i] === '/' && rawRhs[i + 1] === '/') {
      i += 2;
      while (i < len && rawRhs[i] !== '\n') i += 1;
      continue;
    }
    if (rawRhs[i] === '/' && rawRhs[i + 1] === '*') {
      let depth = 1;
      i += 2;
      while (i < len && depth > 0) {
        if (rawRhs[i] === '/' && rawRhs[i + 1] === '*') {
          depth += 1;
          i += 2;
        } else if (rawRhs[i] === '*' && rawRhs[i + 1] === '/') {
          depth -= 1;
          i += 2;
        } else {
          i += 1;
        }
      }
      continue;
    }
    break;
  }

  const rest = rawRhs.slice(i);
  // 原始字符串 `r#"..."#`
  const rawPrefix = /^(?:b|c)?r(#*)"/.exec(rest);
  if (rawPrefix) {
    const closingDelimiter = '"' + (rawPrefix[1] ?? '');
    const closeIdx = rest.indexOf(closingDelimiter, rawPrefix[0].length);
    if (closeIdx !== -1) {
      return rest.slice(0, closeIdx + closingDelimiter.length);
    }
  }
  // 普通字符串 `"..."`
  const normalPrefix = /^(?:b|c)?"/.exec(rest);
  if (normalPrefix) {
    let j = normalPrefix[0].length;
    while (j < rest.length) {
      if (rest[j] === '\\') {
        j += 2;
        continue;
      }
      if (rest[j] === '"') {
        return rest.slice(0, j + 1);
      }
      j += 1;
    }
  }
  return rest.replace(/;\s*$/, '').trim();
}

/**
 * 解析顶层 `pub const <NAME>: &[ 'static ] str = <string>;` 节点并写入常量表；
 * 若同一常量在活跃生产视角下存在多个不同取值，标为 `null` 以拒绝静默遮蔽漂移（R4-F7 修复）。
 * @param {string} constItemText
 * @param {Map<string, string | null>} outMap
 */
function recordTopLevelPubConstStr(constItemText, outMap) {
  const eqIdx = constItemText.indexOf('=');
  if (eqIdx === -1) return;
  const lhs = stripCommentsInRustPath(constItemText.slice(0, eqIdx)).trim();
  const rhs = extractRhsLiteralExpression(constItemText.slice(eqIdx + 1));
  const m = /^pub\s+const\s+(?:r#)?([A-Za-z_][A-Za-z0-9_]*)\s*:\s*&\s*(?:'static\s+)?str$/.exec(
    lhs
  );
  if (!m?.[1]) return;
  const decoded = decodeRustStringLiteral(rhs);
  if (decoded === null) return;
  if (!outMap.has(m[1])) {
    outMap.set(m[1], decoded);
  } else if (outMap.get(m[1]) !== decoded) {
    // 多个活跃同名顶层常量值冲突时显式置 null，防止假绿
    outMap.set(m[1], null);
  }
}

/**
 * @typedef {{
 *   ruleId: string,
 *   text: string,
 *   file?: string,
 *   range?: { byteOffset?: { start: number, end: number } },
 *   labels?: Array<{ style?: string, text?: string }>,
 * }} AstGrepMatch
 */

/**
 * 根据单份文件的 `ast-grep` 全量匹配记录构造去除了真实 `#[cfg(test)]` 项的 `RustAstFacts`。
 * @param {AstGrepMatch[]} matches
 * @returns {RustAstFacts}
 */
function buildFactsFromMatches(matches) {
  const facts = createEmptyFacts();

  // 第 1 步：收集经括号平衡解析确认为真测试代码（`isGuaranteedTestCfgAttribute`）的宿主节点字节区间 `[start, end]`
  /** @type {Array<[number, number]>} */
  const confirmedTestSpans = [];
  /** @type {Set<string>} */
  const deadConstNodeKeys = new Set();

  for (const m of matches) {
    const start = m.range?.byteOffset?.start;
    const end = m.range?.byteOffset?.end;
    if (start === undefined || end === undefined) continue;
    const posKey = `${start}:${end}`;

    if (m.ruleId === 'cfg-test-spans') {
      const attrs = (m.labels ?? [])
        .filter((l) => l.style === 'secondary' && typeof l.text === 'string')
        .map((l) => l.text ?? '');
      if (attrs.some((attr) => isGuaranteedTestCfgAttribute(attr))) {
        confirmedTestSpans.push([start, end]);
      }
    } else if (m.ruleId === 'top-const-cfg-candidates') {
      const attrs = (m.labels ?? [])
        .filter((l) => l.style === 'secondary' && typeof l.text === 'string')
        .map((l) => l.text ?? '');
      if (attrs.some((attr) => isDeadWindowsProdCfgAttribute(attr))) {
        deadConstNodeKeys.add(posKey);
      }
    }
  }

  // 第 2 步：按规则归类有效生产 AST 事实
  for (const m of matches) {
    const start = m.range?.byteOffset?.start;
    const end = m.range?.byteOffset?.end;
    const posKey = start !== undefined && end !== undefined ? `${start}:${end}` : '';

    if (m.ruleId === 'all-unsafe') {
      if (isRealRustUnsafeNode(m.text)) {
        facts.hasUnsafe = true;
      }
      continue;
    }

    if (
      start !== undefined &&
      end !== undefined &&
      confirmedTestSpans.some(([spanStart, spanEnd]) => start >= spanStart && end <= spanEnd)
    ) {
      continue;
    }

    switch (m.ruleId) {
      case 'rust-use':
        facts.prodUses.push(m.text);
        break;
      case 'rust-extern-crate':
        facts.prodExternCrates.push(m.text);
        break;
      case 'rust-scoped-path':
        facts.prodScopedPaths.push(m.text);
        break;
      case 'rust-string': {
        const decoded = decodeRustStringLiteral(m.text);
        facts.prodStrings.push(decoded ?? m.text);
        break;
      }
      case 'rust-ident':
        facts.prodForbiddenIdents.push(m.text.replace(/^r#/, ''));
        break;
      case 'rust-path-attr': {
        const cleaned = stripCommentsInRustPath(m.text).trim();
        if (/^#\s*\[\s*path\s*=/.test(cleaned)) {
          facts.hasPathAttribute = true;
        }
        break;
      }
      case 'rust-top-const':
        if (!deadConstNodeKeys.has(posKey)) {
          recordTopLevelPubConstStr(m.text, facts.topLevelPubConstStrs);
        }
        break;
      default:
        break;
    }
  }

  return facts;
}

/**
 * 使用 `ast-grep` Tree-sitter Rust 解析单段内存源码并返回结构化 AST 事实。
 * @param {string} rustSource
 * @returns {RustAstFacts}
 */
export function analyzeRustSource(rustSource) {
  if (!rustSource.trim()) return createEmptyFacts();

  const result = spawnSync(
    AST_GREP_BIN,
    ['scan', '--inline-rules', RUST_FACTS_INLINE_RULES, '--stdin', '--json=compact'],
    {
      input: rustSource,
      encoding: 'utf8',
      maxBuffer: 32 * 1024 * 1024,
    }
  );

  if (result.status !== 0 && result.status !== 1) {
    throw new Error(
      `ast-grep Rust scan failed (exit ${result.status}, signal ${result.signal ?? 'none'}, error ${result.error?.message ?? 'none'}): ${(result.stderr ?? '').trim()}`
    );
  }

  const parsed = /** @type {AstGrepMatch[]} */ (JSON.parse(result.stdout.trim() || '[]'));
  return buildFactsFromMatches(parsed);
}

/**
 * 批量分析多份 Rust 源码（单次 `ast-grep` 子进程调用完成全部文件解析）。
 * @param {Array<{ relPath: string, content: string }>} files
 * @returns {Map<string, RustAstFacts>}
 */
export function analyzeRustFilesBatch(files) {
  /** @type {Map<string, RustAstFacts>} */
  const factsByKey = new Map();
  if (files.length === 0) return factsByKey;

  const tmpRoot = mkdtempSync(join(tmpdir(), 'auriga-rs-ast-'));
  /** @type {Map<string, string>} */
  const absToKey = new Map();
  /** @type {Map<string, AstGrepMatch[]>} */
  const matchesByKey = new Map();

  try {
    for (let i = 0; i < files.length; i += 1) {
      const file = files[i];
      if (!file) continue;
      const key = `${i}:${file.relPath.replace(/\\/g, '/')}`;
      matchesByKey.set(key, []);
      const tmpFile = join(tmpRoot, `f_${i}.rs`);
      mkdirSync(dirname(tmpFile), { recursive: true });
      writeFileSync(tmpFile, file.content, 'utf8');
      absToKey.set(resolve(tmpFile).replace(/\\/g, '/').toLowerCase(), key);
    }

    const result = spawnSync(
      AST_GREP_BIN,
      [
        'scan',
        '--inline-rules',
        RUST_FACTS_INLINE_RULES,
        '--no-ignore=hidden',
        '--no-ignore=vcs',
        '--json=compact',
        tmpRoot,
      ],
      {
        encoding: 'utf8',
        maxBuffer: 64 * 1024 * 1024,
      }
    );

    if (result.status !== 0 && result.status !== 1) {
      throw new Error(
        `ast-grep Rust batch scan failed (exit ${result.status}, signal ${result.signal ?? 'none'}, error ${result.error?.message ?? 'none'}): ${(result.stderr ?? '').trim()}`
      );
    }

    const parsed = /** @type {AstGrepMatch[]} */ (JSON.parse(result.stdout.trim() || '[]'));
    for (const match of parsed) {
      if (!match.file) continue;
      const normPath = resolve(match.file).replace(/\\/g, '/').toLowerCase();
      const key = absToKey.get(normPath);
      const bucket = key ? matchesByKey.get(key) : undefined;
      if (bucket) bucket.push(match);
    }

    for (const [key, bucket] of matchesByKey.entries()) {
      factsByKey.set(key, buildFactsFromMatches(bucket));
    }
  } finally {
    rmSync(tmpRoot, { recursive: true, force: true });
  }

  return factsByKey;
}

/**
 * 将由 Tree-sitter 提取出的合法 Rust `use_declaration` 展开为归一化扁平路径列表
 * （自动剥离注释、`r#` 原始标识符与规范化 `::` 空白，支持任意深度嵌套分组）。
 * @param {string} useDeclText
 * @returns {string[]}
 */
export function expandRustUseDeclaration(useDeclText) {
  const stripped = stripCommentsInRustPath(useDeclText)
    .trim()
    .replace(/^(?:pub(?:\s*\([^)]*\))?\s+)?use\s+/, '')
    .replace(/;\s*$/, '')
    .replace(/\br#([A-Za-z_][A-Za-z0-9_]*)/g, '$1')
    .replace(/\s*::\s*/g, '::')
    .replace(/\s+/g, ' ')
    .trim();
  if (!stripped) return [];

  /** @param {string} text */
  function splitTopLevelCommas(text) {
    /** @type {string[]} */
    const items = [];
    let depth = 0;
    let start = 0;
    for (let i = 0; i < text.length; i += 1) {
      const ch = text[i];
      if (ch === '{') depth += 1;
      else if (ch === '}' && depth > 0) depth -= 1;
      else if (ch === ',' && depth === 0) {
        items.push(text.slice(start, i));
        start = i + 1;
      }
    }
    items.push(text.slice(start));
    return items.map((s) => s.trim()).filter(Boolean);
  }

  /**
   * @param {string} prefix
   * @param {string} segment
   */
  function joinRustPath(prefix, segment) {
    if (!prefix) return segment;
    if (!segment) return prefix;
    if (prefix === '::') return `::${segment.replace(/^::/, '')}`;
    return `${prefix.replace(/::$/, '')}::${segment.replace(/^::/, '')}`;
  }

  /** @type {string[]} */
  const expanded = [];

  /**
   * @param {string} nodeText
   * @param {string} prefix
   */
  function walk(nodeText, prefix) {
    for (const item of splitTopLevelCommas(nodeText)) {
      const openIdx = item.indexOf('{');
      if (openIdx !== -1) {
        let depth = 0;
        let closeIdx = -1;
        for (let i = openIdx; i < item.length; i += 1) {
          if (item[i] === '{') depth += 1;
          else if (item[i] === '}') {
            depth -= 1;
            if (depth === 0) {
              closeIdx = i;
              break;
            }
          }
        }
        if (closeIdx !== -1) {
          const head = item.slice(0, openIdx).trim();
          const inner = item.slice(openIdx + 1, closeIdx);
          walk(inner, joinRustPath(prefix, head));
          continue;
        }
      }
      expanded.push(joinRustPath(prefix, item));
    }
  }

  walk(stripped, '');
  return expanded;
}
