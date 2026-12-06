/**
 * 零 `innerHTML` 的块级 Markdown 与流式未闭合围栏 AST 解析器。
 *
 * 严格遵循安全边界：
 * - 所有输入首先归一化 CRLF（`\r\n` / `\r` -> `\n`）；
 * - 支持标题、无序/有序列表、引用块、段落与流式未闭合 fenced 代码块（`unclosed: true`）；
 * - 危险协议（`javascript:` / `data:` / `vbscript:` / `file:` 等）一律降级为纯文本节点，绝不产出链接节点。
 */

import { isSafeClickHref } from "../timeline/helpers.js";
import { tokenizeCodeLine, type SyntaxToken } from "./highlight.js";

/** 行内 AST 节点联合类型。 */
export type MarkdownInlineNode =
  | { readonly kind: "text"; readonly text: string }
  | { readonly kind: "code"; readonly text: string }
  | { readonly kind: "strong"; readonly text: string }
  | { readonly kind: "em"; readonly text: string }
  | { readonly kind: "link"; readonly label: string; readonly href: string };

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

    const paraLines: (readonly MarkdownInlineNode[])[] = [];
    while (i < lines.length) {
      const line = lines[i] ?? "";
      if (
        line.trim() === "" ||
        HEADING_RE.test(line) ||
        BLOCKQUOTE_RE.test(line) ||
        UNORDERED_LIST_RE.test(line) ||
        ORDERED_LIST_RE.test(line)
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
