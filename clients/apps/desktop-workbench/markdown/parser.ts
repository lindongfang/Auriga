/**
 * 零 `innerHTML` 的块级 Markdown 与流式未闭合围栏 AST 解析器。
 *
 * 严格遵循安全边界：
 * - 所有输入首先归一化 CRLF（`\r\n` / `\r` -> `\n`）；
 * - 支持标题、无序/有序列表、引用块、GFM 表格（含列对齐、转义竖线与流式未闭合分隔行安全回退）、段落与流式未闭合 fenced 代码块（`unclosed: true`）；
 * - 危险协议（`javascript:` / `data:` / `vbscript:` / `file:` 等）一律降级为纯文本节点，绝不产出链接节点。
 */

const SAFE_EXTERNAL_URL_RE = /^https?:\/\/[^\s<>"'`]+$/i;
function isSafeClickHref(url: string) { return SAFE_EXTERNAL_URL_RE.test(url.trim()); }
import { tokenizeCodeLine, type SyntaxToken } from "./highlight.js";

/** 行内 AST 节点联合类型。 */
export type MarkdownInlineNode =
  | { readonly kind: "text"; readonly text: string }
  | { readonly kind: "code"; readonly text: string }
  | { readonly kind: "strong"; readonly text: string }
  | { readonly kind: "em"; readonly text: string }
  | { readonly kind: "link"; readonly label: string; readonly href: string };

/** GFM 表格列对齐方式。 */
export type MarkdownTableAlignment = "left" | "center" | "right" | null;

/** 块级 AST 节点联合类型。 */
export type MarkdownBlockNode =
  | {
      readonly kind: "heading";
      readonly level: 1 | 2 | 3 | 4 | 5 | 6;
      readonly children: readonly MarkdownInlineNode[];
    }
  | {
      readonly kind: "list";
      readonly ordered: boolean;
      readonly items: readonly (readonly MarkdownInlineNode[])[];
    }
  | {
      readonly kind: "blockquote";
      readonly lines: readonly (readonly MarkdownInlineNode[])[];
    }
  | {
      readonly kind: "table";
      readonly headers: readonly (readonly MarkdownInlineNode[])[];
      readonly alignments: readonly MarkdownTableAlignment[];
      readonly rows: readonly (readonly (readonly MarkdownInlineNode[])[])[];
    }
  | {
      readonly kind: "paragraph";
      readonly lines: readonly (readonly MarkdownInlineNode[])[];
    }
  | {
      readonly kind: "code";
      readonly language: string;
      readonly code: string;
      readonly unclosed: boolean;
      readonly tokenizedLines: readonly (readonly SyntaxToken[])[];
    };

const INLINE_TOKEN_RE =
  /(`[^`\n]+`)|(\*\*[^*\n]+\*\*)|(\*[^*\n]+\*)|\[([^\]]+)\]\(([^)\s]+)\)|(https?:\/\/[^\s<>"')]+|(?:javascript|data|vbscript|file):[^\s<>"')]+)/gi;

function pushInlineText(nodes: MarkdownInlineNode[], text: string): void {
  if (!text) {
    return;
  }
  const prev = nodes[nodes.length - 1];
  if (prev && prev.kind === "text") {
    nodes[nodes.length - 1] = { kind: "text", text: prev.text + text };
    return;
  }
  nodes.push({ kind: "text", text });
}

/** 将单行文本解析为受控行内 AST 节点列表，强制降级所有危险协议链接。 */
export function parseSafeInlineNodes(line: string): readonly MarkdownInlineNode[] {
  const nodes: MarkdownInlineNode[] = [];
  let cursor = 0;

  for (const match of line.matchAll(INLINE_TOKEN_RE)) {
    const start = match.index ?? 0;
    if (start > cursor) {
      pushInlineText(nodes, line.slice(cursor, start));
    }

    const inlineCode = match[1];
    const bold = match[2];
    const italic = match[3];
    const mdLabel = match[4];
    const mdTarget = match[5];
    const bareUrl = match[6];

    if (inlineCode !== undefined) {
      nodes.push({ kind: "code", text: inlineCode.slice(1, -1) });
    } else if (bold !== undefined) {
      nodes.push({ kind: "strong", text: bold.slice(2, -2) });
    } else if (italic !== undefined) {
      nodes.push({ kind: "em", text: italic.slice(1, -1) });
    } else if (mdLabel !== undefined && mdTarget !== undefined) {
      if (isSafeClickHref(mdTarget)) {
        nodes.push({
          kind: "link",
          label: mdLabel,
          href: mdTarget.trim(),
        });
      } else {
        pushInlineText(nodes, `${mdLabel} (${mdTarget.trim()})`);
      }
    } else if (bareUrl !== undefined) {
      if (isSafeClickHref(bareUrl)) {
        nodes.push({
          kind: "link",
          label: bareUrl.trim(),
          href: bareUrl.trim(),
        });
      } else {
        pushInlineText(nodes, bareUrl);
      }
    }

    cursor = start + match[0].length;
  }

  if (cursor < line.length) {
    pushInlineText(nodes, line.slice(cursor));
  }
  if (nodes.length === 0) {
    nodes.push({ kind: "text", text: "" });
  }
  return nodes;
}

const FENCE_OPEN_RE = /^\s*```([a-zA-Z0-9_+-]*)\s*$/;
const FENCE_CLOSE_RE = /^\s*```\s*$/;
const HEADING_RE = /^(#{1,6})\s+(.+)$/;
const UNORDERED_LIST_RE = /^\s*[-*+]\s+(.+)$/;
const ORDERED_LIST_RE = /^\s*\d+\.\s+(.+)$/;
const BLOCKQUOTE_RE = /^\s*>\s?(.*)$/;
const TABLE_DELIMITER_CELL_RE = /^:?-{1,}:?$/;

interface ParsedTableRow {
  readonly cells: readonly string[];
  readonly startsWithPipe: boolean;
  readonly endsWithPipe: boolean;
}

/** 按 GFM 管道语法拆分单行表格单元格，正确处理连续反斜杠对 `|` 的转义。 */
function splitTableRowCells(line: string): ParsedTableRow | null {
  const trimmed = line.trim();
  if (!trimmed) {
    return null;
  }

  const cells: string[] = [];
  let current = "";
  let hasUnescapedPipe = false;
  let startsWithPipe = false;
  let endsWithPipe = false;

  let idx = 0;
  while (idx < trimmed.length) {
    const ch = trimmed[idx] ?? "";
    if (ch === "\\") {
      let slashCount = 1;
      while (idx + slashCount < trimmed.length && trimmed[idx + slashCount] === "\\") {
        slashCount += 1;
      }
      if (idx + slashCount < trimmed.length && trimmed[idx + slashCount] === "|") {
        if (slashCount % 2 === 1) {
          // 奇数个反斜杠时最后一个转义 `|`，还原字面量竖线而不拆列。
          current += "\\".repeat(slashCount - 1) + "|";
          idx += slashCount + 1;
        } else {
          current += "\\".repeat(slashCount);
          idx += slashCount;
        }
      } else {
        current += "\\".repeat(slashCount);
        idx += slashCount;
      }
      continue;
    }

    if (ch === "|") {
      hasUnescapedPipe = true;
      if (idx === 0) {
        startsWithPipe = true;
      } else if (idx === trimmed.length - 1) {
        endsWithPipe = true;
        cells.push(current.trim());
        current = "";
      } else {
        cells.push(current.trim());
        current = "";
      }
      idx += 1;
      continue;
    }

    current += ch;
    idx += 1;
  }

  if (!hasUnescapedPipe) {
    return null;
  }
  if (!endsWithPipe) {
    cells.push(current.trim());
  }
  if (cells.length === 0) {
    return null;
  }

  return { cells, startsWithPipe, endsWithPipe };
}

/** 校验并解析 GFM 表格分隔行对齐方式；流式未闭合分隔行安全回退返回 `null`。 */
function parseTableDelimiterRow(
  delimiterLine: string,
  headerRow: ParsedTableRow,
  isLastLineInSegment: boolean,
): readonly MarkdownTableAlignment[] | null {
  const parsed = splitTableRowCells(delimiterLine);
  if (!parsed || parsed.cells.length !== headerRow.cells.length) {
    return null;
  }
  if (
    (headerRow.endsWithPipe || parsed.startsWithPipe) &&
    isLastLineInSegment &&
    !parsed.endsWithPipe
  ) {
    return null;
  }

  const alignments: MarkdownTableAlignment[] = [];
  for (const cell of parsed.cells) {
    if (!TABLE_DELIMITER_CELL_RE.test(cell)) {
      return null;
    }
    const left = cell.startsWith(":");
    const right = cell.endsWith(":");
    if (left && right) {
      alignments.push("center");
    } else if (left) {
      alignments.push("left");
    } else if (right) {
      alignments.push("right");
    } else {
      alignments.push(null);
    }
  }
  return alignments;
}

/** 尝试从指定行号识别 GFM 表头与分隔行。 */
function tryParseTableHeader(
  lines: readonly string[],
  startIndex: number,
): {
  readonly headerCells: readonly string[];
  readonly alignments: readonly MarkdownTableAlignment[];
} | null {
  if (startIndex + 1 >= lines.length) {
    return null;
  }
  const headerLine = lines[startIndex] ?? "";
  const delimiterLine = lines[startIndex + 1] ?? "";
  if (
    HEADING_RE.test(headerLine) ||
    BLOCKQUOTE_RE.test(headerLine) ||
    UNORDERED_LIST_RE.test(headerLine) ||
    ORDERED_LIST_RE.test(headerLine)
  ) {
    return null;
  }

  const headerRow = splitTableRowCells(headerLine);
  if (!headerRow) {
    return null;
  }

  const alignments = parseTableDelimiterRow(
    delimiterLine,
    headerRow,
    startIndex + 1 === lines.length - 1,
  );
  if (!alignments) {
    return null;
  }

  return {
    headerCells: headerRow.cells,
    alignments,
  };
}

/** 将数据行单元格对齐至表头列数，并逐个解析为受控行内 AST。 */
function normalizeTableRowCells(
  rawCells: readonly string[],
  columnCount: number,
): readonly (readonly MarkdownInlineNode[])[] {
  const row: (readonly MarkdownInlineNode[])[] = [];
  for (let c = 0; c < columnCount; c += 1) {
    row.push(parseSafeInlineNodes(rawCells[c] ?? ""));
  }
  return row;
}

function buildCodeBlock(
  language: string,
  codeLines: readonly string[],
  unclosed: boolean,
): MarkdownBlockNode {
  const code = codeLines.join("\n");
  const normalizedLang = language.trim();
  return {
    kind: "code",
    language: normalizedLang,
    code,
    unclosed,
    tokenizedLines: codeLines.map((ln) => tokenizeCodeLine(ln, normalizedLang)),
  };
}

function parseProseSegment(
  lines: readonly string[],
): readonly MarkdownBlockNode[] {
  const blocks: MarkdownBlockNode[] = [];
  let i = 0;

  while (i < lines.length) {
    const cur = lines[i] ?? "";
    if (cur.trim() === "") {
      i += 1;
      continue;
    }

    const headingMatch = HEADING_RE.exec(cur);
    if (headingMatch) {
      const hashes = headingMatch[1] ?? "#";
      const level = Math.min(6, Math.max(1, hashes.length)) as 1 | 2 | 3 | 4 | 5 | 6;
      blocks.push({
        kind: "heading",
        level,
        children: parseSafeInlineNodes(headingMatch[2] ?? ""),
      });
      i += 1;
      continue;
    }

    if (BLOCKQUOTE_RE.test(cur)) {
      const quoteLines: (readonly MarkdownInlineNode[])[] = [];
      while (i < lines.length) {
        const qm = BLOCKQUOTE_RE.exec(lines[i] ?? "");
        if (!qm) {
          break;
        }
        quoteLines.push(parseSafeInlineNodes(qm[1] ?? ""));
        i += 1;
      }
      blocks.push({ kind: "blockquote", lines: quoteLines });
      continue;
    }

    if (UNORDERED_LIST_RE.test(cur)) {
      const items: (readonly MarkdownInlineNode[])[] = [];
      while (i < lines.length) {
        const lm = UNORDERED_LIST_RE.exec(lines[i] ?? "");
        if (!lm) {
          break;
        }
        items.push(parseSafeInlineNodes(lm[1] ?? ""));
        i += 1;
      }
      blocks.push({ kind: "list", ordered: false, items });
      continue;
    }

    if (ORDERED_LIST_RE.test(cur)) {
      const items: (readonly MarkdownInlineNode[])[] = [];
      while (i < lines.length) {
        const lm = ORDERED_LIST_RE.exec(lines[i] ?? "");
        if (!lm) {
          break;
        }
        items.push(parseSafeInlineNodes(lm[1] ?? ""));
        i += 1;
      }
      blocks.push({ kind: "list", ordered: true, items });
      continue;
    }

    const tableStart = tryParseTableHeader(lines, i);
    if (tableStart) {
      const colCount = tableStart.headerCells.length;
      const headers = tableStart.headerCells.map((cell) => parseSafeInlineNodes(cell));
      i += 2;
      const rows: (readonly (readonly MarkdownInlineNode[])[])[] = [];
      while (i < lines.length) {
        const rowLine = lines[i] ?? "";
        if (
          rowLine.trim() === "" ||
          HEADING_RE.test(rowLine) ||
          BLOCKQUOTE_RE.test(rowLine) ||
          UNORDERED_LIST_RE.test(rowLine) ||
          ORDERED_LIST_RE.test(rowLine)
        ) {
          break;
        }
        const parsedRow = splitTableRowCells(rowLine);
        if (!parsedRow) {
          break;
        }
        rows.push(normalizeTableRowCells(parsedRow.cells, colCount));
        i += 1;
      }
      blocks.push({
        kind: "table",
        headers,
        alignments: tableStart.alignments,
        rows,
      });
      continue;
    }

    const paraLines: (readonly MarkdownInlineNode[])[] = [];
    while (i < lines.length) {
      const line = lines[i] ?? "";
      if (
        line.trim() === "" ||
        HEADING_RE.test(line) ||
        BLOCKQUOTE_RE.test(line) ||
        UNORDERED_LIST_RE.test(line) ||
        ORDERED_LIST_RE.test(line) ||
        (paraLines.length > 0 && tryParseTableHeader(lines, i) !== null)
      ) {
        break;
      }
      paraLines.push(parseSafeInlineNodes(line));
      i += 1;
    }
    if (paraLines.length > 0) {
      blocks.push({ kind: "paragraph", lines: paraLines });
    }
  }

  return blocks;
}

/** 只提交围栏外、已完整换行的空行之前的块。最后一行仍可能成为表头或围栏。 */
export function streamingMarkdown(parse = parseMarkdownDocument) {
  let committed = "";
  let stable: readonly MarkdownBlockNode[] = [];
  return (raw: string) => {
    const text = raw.replace(/\r\n?/g, "\n");
    if (!text.startsWith(committed)) {
      committed = "";
      stable = [];
    }
    let boundary = committed.length;
    let fenced = false;
    for (let start = boundary; start < text.length;) {
      const end = text.indexOf("\n", start);
      if (end < 0) break;
      const line = text.slice(start, end);
      if (fenced) {
        if (FENCE_CLOSE_RE.test(line)) {
          fenced = false;
          boundary = end + 1;
        }
      } else if (FENCE_OPEN_RE.test(line)) fenced = true;
      else if (!line.trim()) boundary = end + 1;
      start = end + 1;
    }
    try {
      if (boundary > committed.length) {
        stable = [...stable, ...parse(text.slice(committed.length, boundary))];
        committed = text.slice(0, boundary);
      }
      return [...stable, ...parse(text.slice(boundary))];
    } catch {
      return null;
    }
  };
}

/**
 * 将原始 Markdown 文本解析为结构化 AST 块集合：
 * - 首先归一化 CRLF (`\r\n` / `\r` -> `\n`)；
 * - 遇到未闭合围栏直接产出 `unclosed: true` 的 `code` 块以便流式增量高亮渲染。
 */
export function parseMarkdownDocument(
  rawText: string,
): readonly MarkdownBlockNode[] {
  const normalized = String(rawText ?? "").replace(/\r\n?/g, "\n");
  if (!normalized.trim()) {
    return [];
  }

  const allLines = normalized.split("\n");
  const blocks: MarkdownBlockNode[] = [];
  let inFence = false;
  let fenceLang = "";
  let fenceLines: string[] = [];
  let proseLines: string[] = [];

  for (const line of allLines) {
    if (!inFence) {
      const openMatch = FENCE_OPEN_RE.exec(line);
      if (openMatch) {
        if (proseLines.length > 0) {
          blocks.push(...parseProseSegment(proseLines));
          proseLines = [];
        }
        inFence = true;
        fenceLang = openMatch[1] ?? "";
        fenceLines = [];
      } else {
        proseLines.push(line);
      }
    } else if (FENCE_CLOSE_RE.test(line)) {
      blocks.push(buildCodeBlock(fenceLang, fenceLines, false));
      inFence = false;
      fenceLang = "";
      fenceLines = [];
    } else {
      fenceLines.push(line);
    }
  }

  if (inFence) {
    blocks.push(buildCodeBlock(fenceLang, fenceLines, true));
  } else if (proseLines.length > 0) {
    blocks.push(...parseProseSegment(proseLines));
  }

  return blocks;
}
