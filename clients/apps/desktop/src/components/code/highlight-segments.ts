/**
 * 零 `innerHTML` 三层代码片段合成器（Rank 2）：
 * 将 `tokenizeCodeLine` 词法着色、行内词级 Diff 标记（`same | add | del`）
 * 与大小写不敏感页内搜索命中切分为平铺结构化 `RenderedCodeSegment[]`。
 *
 * 严格遵守 `styles -> components -> workbench` 单向分层与零 HTML 字符串拼接铁律。
 */

import {
  tokenizeCodeLine,
  type SyntaxTokenKind,
} from "../markdown/highlight.js";
import type { DiffTextSegment, DiffWordSegmentKind } from "./diff-engine.js";

/** 单个可直接交由 SolidJS `<For>` 安全渲染的平铺代码文本片段。 */
export interface RenderedCodeSegment {
  readonly text: string;
  readonly syntaxKind: SyntaxTokenKind;
  readonly wordDiffKind: DiffWordSegmentKind;
  readonly searchHitIndex: number | null;
}

/** 从文件路径提取语言标识并适配 `tokenizeCodeLine`。 */
export function inferHighlightLanguage(filePath: string): string {
  const clean = filePath.trim().toLowerCase();
  const baseName = clean.slice(clean.lastIndexOf("/") + 1);
  const dotIdx = baseName.lastIndexOf(".");
  if (dotIdx <= 0) {
    return "plain";
  }
  return baseName.slice(dotIdx + 1);
}

/** 返回对用户展示的语言名称标签。 */
export function getFileLanguageLabel(filePath: string): string {
  const ext = inferHighlightLanguage(filePath);
  switch (ext) {
    case "tsx":
      return "TypeScript React";
    case "ts":
    case "mts":
      return "TypeScript";
    case "jsx":
      return "JavaScript React";
    case "js":
    case "mjs":
    case "cjs":
      return "JavaScript";
    case "rs":
      return "Rust";
    case "css":
    case "scss":
    case "less":
      return "CSS";
    case "py":
      return "Python";
    case "sh":
    case "bash":
    case "zsh":
    case "ps1":
      return "Shell";
    case "json":
      return "JSON";
    case "md":
      return "Markdown";
    default:
      return "Plain Text";
  }
}

interface BoundarySpan<T> {
  readonly start: number;
  readonly end: number;
  readonly value: T;
}

function buildSyntaxSpans(
  line: string,
  filePath: string,
): readonly BoundarySpan<SyntaxTokenKind>[] {
  const tokens = tokenizeCodeLine(line, inferHighlightLanguage(filePath));
  const spans: BoundarySpan<SyntaxTokenKind>[] = [];
  let offset = 0;
  for (const tok of tokens) {
    const nextOffset = offset + tok.text.length;
    if (nextOffset > offset) {
      spans.push({ start: offset, end: nextOffset, value: tok.kind });
    }
    offset = nextOffset;
  }
  if (offset < line.length) {
    spans.push({ start: offset, end: line.length, value: "plain" });
  }
  return spans;
}

function buildWordDiffSpans(
  lineLength: number,
  wordSegments: readonly DiffTextSegment[] | null | undefined,
): readonly BoundarySpan<DiffWordSegmentKind>[] {
  if (!wordSegments || wordSegments.length === 0) {
    return [{ start: 0, end: lineLength, value: "same" }];
  }
  const spans: BoundarySpan<DiffWordSegmentKind>[] = [];
  let offset = 0;
  for (const seg of wordSegments) {
    const nextOffset = Math.min(lineLength, offset + seg.text.length);
    if (nextOffset > offset) {
      spans.push({ start: offset, end: nextOffset, value: seg.kind });
    }
    offset = nextOffset;
  }
  if (offset < lineLength) {
    spans.push({ start: offset, end: lineLength, value: "same" });
  }
  return spans;
}

function buildSearchHitSpans(
  line: string,
  searchQuery: string,
  startHitIndex: number,
): {
  readonly spans: readonly BoundarySpan<number | null>[];
  readonly nextHitIndex: number;
} {
  const q = searchQuery.trim();
  if (!q || line.length === 0) {
    return {
      spans: [{ start: 0, end: line.length, value: null }],
      nextHitIndex: startHitIndex,
    };
  }

  const lowerLine = line.toLowerCase();
  const lowerQuery = q.toLowerCase();
  const spans: BoundarySpan<number | null>[] = [];
  let cursor = 0;
  let hitIdx = startHitIndex;

  while (cursor < line.length) {
    const found = lowerLine.indexOf(lowerQuery, cursor);
    if (found < 0) {
      spans.push({ start: cursor, end: line.length, value: null });
      break;
    }
    if (found > cursor) {
      spans.push({ start: cursor, end: found, value: null });
    }
    const matchEnd = found + lowerQuery.length;
    spans.push({ start: found, end: matchEnd, value: hitIdx });
    hitIdx += 1;
    cursor = matchEnd;
  }

  return { spans, nextHitIndex: hitIdx };
}

function lookupSpanValue<T>(
  spans: readonly BoundarySpan<T>[],
  pos: number,
  fallback: T,
): T {
  for (const span of spans) {
    if (pos >= span.start && pos < span.end) {
      return span.value;
    }
  }
  return fallback;
}

/**
 * 将单行源码与可选词级差异、页内搜索词合成为不可变 `RenderedCodeSegment[]`：
 * 保持 `segments.map(s => s.text).join("") === line` 精确无损，并返回更新后的全局搜索计数游标。
 */
export function buildRenderedCodeSegments(options: {
  readonly line: string;
  readonly filePath: string;
  readonly wordSegments?: readonly DiffTextSegment[] | null | undefined;
  readonly searchQuery?: string | undefined;
  readonly startSearchHitIndex?: number | undefined;
}): {
  readonly segments: readonly RenderedCodeSegment[];
  readonly nextSearchHitIndex: number;
} {
  const { line, filePath, wordSegments, searchQuery = "", startSearchHitIndex = 0 } =
    options;
  if (line.length === 0) {
    return {
      segments: [],
      nextSearchHitIndex: startSearchHitIndex,
    };
  }

  const syntaxSpans = buildSyntaxSpans(line, filePath);
  const wordSpans = buildWordDiffSpans(line.length, wordSegments);
  const searchResult = buildSearchHitSpans(line, searchQuery, startSearchHitIndex);

  const breakSet = new Set<number>([0, line.length]);
  for (const s of syntaxSpans) {
    breakSet.add(s.start);
    breakSet.add(s.end);
  }
  for (const s of wordSpans) {
    breakSet.add(s.start);
    breakSet.add(s.end);
  }
  for (const s of searchResult.spans) {
    breakSet.add(s.start);
    breakSet.add(s.end);
  }

  const boundaries = [...breakSet].sort((a, b) => a - b);
  const segments: RenderedCodeSegment[] = [];

  for (let i = 0; i < boundaries.length - 1; i += 1) {
    const start = boundaries[i] ?? 0;
    const end = boundaries[i + 1] ?? start;
    if (end <= start) continue;

    const syntaxKind = lookupSpanValue(syntaxSpans, start, "plain");
    const wordDiffKind = lookupSpanValue(wordSpans, start, "same");
    const searchHitIndex = lookupSpanValue(searchResult.spans, start, null);

    segments.push({
      text: line.slice(start, end),
      syntaxKind,
      wordDiffKind,
      searchHitIndex,
    });
  }

  return {
    segments,
    nextSearchHitIndex: searchResult.nextHitIndex,
  };
}

/** 统计多行文本内的总搜索命中次数。 */
export function countSearchHitsInLines(
  lines: readonly string[],
  searchQuery: string,
): number {
  const q = searchQuery.trim().toLowerCase();
  if (!q) return 0;
  let total = 0;
  for (const line of lines) {
    const lower = line.toLowerCase();
    let idx = 0;
    while (idx < lower.length) {
      const hit = lower.indexOf(q, idx);
      if (hit < 0) break;
      total += 1;
      idx = hit + q.length;
    }
  }
  return total;
}
