/**
 * Rank 2 纯 TypeScript 代码/Diff 核心算法与行号引用坐标工具（零 DOM、零 `workbench/*` 导入）。
 *
 * 包含：
 * - CRLF 归一化与 `WorkspaceFileChangeKind` / `FileDiffChangeKind` 枚举统一；
 * - 公共前后缀裁剪 + `1_500_000` DP 预算防 OOM/卡死降级的行级 Diff 引擎；
 * - Split 双栏配对、行内词级差异拆分、>5 行未修改上下文折叠与作用域签名提取；
 * - Unified Diff 解析为不可变快照模型（严格保留 Hunk 头部解析出的真实 `newLineNumber`）；
 * - 严格新版正整数行号闭区间 `@relative/path:Lstart-Lend` 格式化与解析校验。
 */

import type {
  FileDiffChangeKind,
  WorkspaceFileChangeKind,
} from "@auriga/contract-client";

/** 归一化后的代码文件变更状态。 */
export type NormalizedChangeKind = "added" | "modified" | "deleted" | null;

/** 单行代码表示（实时模式为 `1..N`，快照 Hunk 保留真实 `newLineNumber`）。 */
export interface SourceCodeLine {
  readonly lineNumber: number;
  readonly text: string;
}

/** 行级 Diff 条目类型。 */
export type LineDiffRowType = "ctx" | "add" | "del";

/** 单条行级 Diff 结构。 */
export interface LineDiffRow {
  readonly type: LineDiffRowType;
  readonly oldLineNumber: number | null;
  readonly newLineNumber: number | null;
  readonly text: string;
}

/** 行内词级高亮片段分类。 */
export type DiffWordSegmentKind = "same" | "add" | "del";

/** 单行词级差异片段。 */
export interface DiffTextSegment {
  readonly kind: DiffWordSegmentKind;
  readonly text: string;
}

/** `Split` 视图中的一对左右行（`left` 旧版基线、`right` 新版工作树）。 */
export interface SplitDiffPair {
  readonly left: LineDiffRow | null;
  readonly right: LineDiffRow | null;
  readonly changeBlockIdx: number | null;
  readonly leftWordSegments: readonly DiffTextSegment[] | null;
  readonly rightWordSegments: readonly DiffTextSegment[] | null;
}

/** `Split` 视图折叠或展开的上下文区间标记。 */
export interface SplitContextFoldMarker {
  readonly kind: "hunk_fold";
  readonly key: string;
  readonly expanded: boolean;
  readonly hiddenCount: number;
  readonly scopeSignature: string;
}

/** `Split` 视图行项目（普通对比行或折叠上下文条）。 */
export type SplitViewSegment =
  | { readonly kind: "pair"; readonly pair: SplitDiffPair }
  | SplitContextFoldMarker;

/** Unified Diff 解析结果（供不可变历史轮次快照复用）。 */
export interface ParsedUnifiedDiffModel {
  readonly diffRows: readonly LineDiffRow[];
  readonly splitPairs: readonly SplitDiffPair[];
  readonly newLines: readonly SourceCodeLine[];
  readonly additions: number;
  readonly deletions: number;
  readonly isFallbackPreview: boolean;
}

/** 解析后的新版行号区间引用规格。 */
export interface ParsedLineRefSpec {
  readonly path: string;
  readonly start: number | null;
  readonly end: number | null;
  readonly suffix: string;
  readonly formatted: string;
}

/** 行级 LCS 精确动态规划单元格硬预算，防止大文件（最高 512 KiB）引发 OOM 或主线程卡死。 */
export const MAX_LCS_DP_CELLS = 1_500_000;

/** 统一折叠超过该行数的连续未修改上下文（保留首尾各 2 行）。 */
export const DEFAULT_CONTEXT_FOLD_THRESHOLD = 5;

/** 将 Windows CRLF 与孤立 CR 统一归一化为 LF（`\n`）。 */
export function normalizeLineEndings(text: string): string {
  return text.replace(/\r\n?/g, "\n");
}

/** 切分文本为规范化行列表（空串返回 `[]`，非空按 `\n` 拆分并去除尾部单行空尾换行）。 */
export function splitNormalizedLines(text: string): string[] {
  const norm = normalizeLineEndings(text);
  if (norm.length === 0) {
    return [];
  }
  const lines = norm.split("\n");
  if (lines.length > 1 && lines[lines.length - 1] === "") {
    lines.pop();
  }
  return lines;
}

/** 构造带 `1..N` 连续行号的全量源码行列表。 */
export function toSourceCodeLines(text: string): readonly SourceCodeLine[] {
  const lines = splitNormalizedLines(text);
  return lines.map((lineText, idx) => ({
    lineNumber: idx + 1,
    text: lineText,
  }));
}

/** 统一归一化 `WorkspaceFileChangeKind` 与 `FileDiffChangeKind` 两种协议枚举。 */
export function normalizeFileChangeKind(
  kind: WorkspaceFileChangeKind | FileDiffChangeKind | NormalizedChangeKind | undefined,
): NormalizedChangeKind {
  switch (kind) {
    case "added":
    case "add":
      return "added";
    case "deleted":
    case "delete":
      return "deleted";
    case "modified":
    case "update":
      return "modified";
    case "unknown":
    case null:
    case undefined:
    default:
      return null;
  }
}

/**
 * 格式化新版工作区相对路径与闭区间为 `@relative/path:Lstart` 或 `@relative/path:Lstart-Lend`。
 * 严禁传入 `<= 0` 或非整数坐标（旧版删除行坐标禁止作为当前引用）。
 */
export function formatLineRangeRef(
  path: string,
  startLine: number,
  endLine: number = startLine,
): string {
  const cleanPath = path.trim();
  if (!cleanPath) {
    throw new Error("文件路径不能为空");
  }
  if (
    !Number.isInteger(startLine) ||
    !Number.isInteger(endLine) ||
    startLine < 1 ||
    endLine < 1
  ) {
    throw new Error(
      `行号坐标必须为 >= 1 的正整数（禁止旧版或非法坐标）：${startLine}-${endLine}`,
    );
  }
  const lo = Math.min(startLine, endLine);
  const hi = Math.max(startLine, endLine);
  const suffix = lo === hi ? `:L${lo}` : `:L${lo}-L${hi}`;
  return `@${cleanPath}${suffix}`;
}

const LINE_REF_RE = /^(?:@)?(.+?)(?::L(\d+)(?:-L?(\d+))?)?$/;

/**
 * 解析 `@relative/path:Lstart-Lend` 或 `relative/path:Lstart`；
 * 若显式带有 `:L...` 但坐标非法（如 `L0`、负数或旧版 `old:` 前缀），返回 `null` 拒绝接纳。
 */
export function parseLineRefSpec(raw: string): ParsedLineRefSpec | null {
  const trimmed = raw.trim();
  if (!trimmed || /\bold:/i.test(trimmed)) {
    return null;
  }
  const colonIdx = trimmed.lastIndexOf(":");
  if (colonIdx !== -1) {
    const afterColon = trimmed.slice(colonIdx + 1);
    if (!/^L\d+(?:-L?\d+)?$/.test(afterColon)) {
      return null;
    }
  }
  const m = LINE_REF_RE.exec(trimmed);
  if (!m) {
    return null;
  }
  const path = (m[1] ?? "").trim();
  if (!path) {
    return null;
  }
  if (!m[2]) {
    return {
      path,
      start: null,
      end: null,
      suffix: "",
      formatted: `@${path}`,
    };
  }
  const a = Number.parseInt(m[2], 10);
  const b = m[3] ? Number.parseInt(m[3], 10) : a;
  if (!Number.isInteger(a) || !Number.isInteger(b) || a < 1 || b < 1) {
    return null;
  }
  const start = Math.min(a, b);
  const end = Math.max(a, b);
  const suffix = start === end ? `:L${start}` : `:L${start}-L${end}`;
  return {
    path,
    start,
    end,
    suffix,
    formatted: `@${path}${suffix}`,
  };
}

/** 计算两行之间的公共前后缀词级差异，零 HTML 注入。 */
export function computeIntralineWordDiff(
  oldText: string,
  newText: string,
): {
  readonly oldSegments: readonly DiffTextSegment[];
  readonly newSegments: readonly DiffTextSegment[];
} {
  if (oldText === newText) {
    return {
      oldSegments: oldText ? [{ kind: "same", text: oldText }] : [],
      newSegments: newText ? [{ kind: "same", text: newText }] : [],
    };
  }
  const minLen = Math.min(oldText.length, newText.length);
  let prefixLen = 0;
  while (
    prefixLen < minLen &&
    oldText.charCodeAt(prefixLen) === newText.charCodeAt(prefixLen)
  ) {
    prefixLen += 1;
  }
  let suffixLen = 0;
  while (
    suffixLen < minLen - prefixLen &&
    oldText.charCodeAt(oldText.length - 1 - suffixLen) ===
      newText.charCodeAt(newText.length - 1 - suffixLen)
  ) {
    suffixLen += 1;
  }

  // 若完全无公共前后缀（整行替换），退化为纯同色文本避免整行碎裂高亮。
  if (prefixLen === 0 && suffixLen === 0) {
    return {
      oldSegments: oldText ? [{ kind: "same", text: oldText }] : [],
      newSegments: newText ? [{ kind: "same", text: newText }] : [],
    };
  }

  const head = oldText.slice(0, prefixLen);
  const tail = suffixLen > 0 ? oldText.slice(oldText.length - suffixLen) : "";
  const oldMid = oldText.slice(prefixLen, oldText.length - suffixLen);
  const newMid = newText.slice(prefixLen, newText.length - suffixLen);

  const oldSegments: DiffTextSegment[] = [];
  if (head) oldSegments.push({ kind: "same", text: head });
  if (oldMid) oldSegments.push({ kind: "del", text: oldMid });
  if (tail) oldSegments.push({ kind: "same", text: tail });

  const newSegments: DiffTextSegment[] = [];
  if (head) newSegments.push({ kind: "same", text: head });
  if (newMid) newSegments.push({ kind: "add", text: newMid });
  if (tail) newSegments.push({ kind: "same", text: tail });

  return { oldSegments, newSegments };
}

/** 超预算时使用锚点匹配 + 线性序列输出，避免大文件 OOM 或卡死。 */
function diffLargeWindowWithAnchors(
  midA: readonly string[],
  midB: readonly string[],
  oldOffset: number,
  newOffset: number,
): LineDiffRow[] {
  const bFirstPos = new Map<string, number>();
  const bCounts = new Map<string, number>();
  for (let j = 0; j < midB.length; j += 1) {
    const line = midB[j] ?? "";
    const count = (bCounts.get(line) ?? 0) + 1;
    bCounts.set(line, count);
    if (count === 1) {
      bFirstPos.set(line, j);
    } else {
      bFirstPos.delete(line);
    }
  }

  const aCounts = new Map<string, number>();
  for (const line of midA) {
    aCounts.set(line, (aCounts.get(line) ?? 0) + 1);
  }

  const anchors: Array<{ readonly i: number; readonly j: number }> = [];
  let lastJ = -1;
  for (let i = 0; i < midA.length; i += 1) {
    const line = midA[i] ?? "";
    if (aCounts.get(line) !== 1) continue;
    const j = bFirstPos.get(line);
    if (j !== undefined && j > lastJ) {
      anchors.push({ i, j });
      lastJ = j;
    }
  }

  const rows: LineDiffRow[] = [];
  let curI = 0;
  let curJ = 0;
  for (const anchor of [...anchors, { i: midA.length, j: midB.length }]) {
    while (curI < anchor.i) {
      rows.push({
        type: "del",
        oldLineNumber: oldOffset + curI + 1,
        newLineNumber: null,
        text: midA[curI] ?? "",
      });
      curI += 1;
    }
    while (curJ < anchor.j) {
      rows.push({
        type: "add",
        oldLineNumber: null,
        newLineNumber: newOffset + curJ + 1,
        text: midB[curJ] ?? "",
      });
      curJ += 1;
    }
    if (anchor.i < midA.length && anchor.j < midB.length) {
      rows.push({
        type: "ctx",
        oldLineNumber: oldOffset + anchor.i + 1,
        newLineNumber: newOffset + anchor.j + 1,
        text: midA[anchor.i] ?? "",
      });
      curI += 1;
      curJ += 1;
    }
  }
  return rows;
}

/**
 * 计算基线与当前文本的行级 Diff：
 * 1. 先剥离首尾相同行前缀/后缀，大幅缩小矩阵；
 * 2. 预算内（`midA.length * midB.length <= MAX_LCS_DP_CELLS`）使用 `Int32Array` 精确 LCS；
 * 3. 超出预算平滑降级为唯一行锚点线性算法，保证不抛异常、不卡死、不丢行。
 */
export function computeLineDiff(
  baseText: string,
  currentText: string,
  changeKind?:
    | WorkspaceFileChangeKind
    | FileDiffChangeKind
    | NormalizedChangeKind
    | undefined,
): readonly LineDiffRow[] {
  const normalizedKind = normalizeFileChangeKind(changeKind);
  const oldLines = splitNormalizedLines(baseText);
  const newLines = splitNormalizedLines(currentText);

  if (normalizedKind === "added") {
    return newLines.map((text, idx) => ({
      type: "add",
      oldLineNumber: null,
      newLineNumber: idx + 1,
      text,
    }));
  }
  if (normalizedKind === "deleted") {
    return oldLines.map((text, idx) => ({
      type: "del",
      oldLineNumber: idx + 1,
      newLineNumber: null,
      text,
    }));
  }

  let prefix = 0;
  const minLen = Math.min(oldLines.length, newLines.length);
  while (prefix < minLen && oldLines[prefix] === newLines[prefix]) {
    prefix += 1;
  }

  let suffix = 0;
  while (
    suffix < minLen - prefix &&
    oldLines[oldLines.length - 1 - suffix] ===
      newLines[newLines.length - 1 - suffix]
  ) {
    suffix += 1;
  }

  const out: LineDiffRow[] = [];
  for (let k = 0; k < prefix; k += 1) {
    out.push({
      type: "ctx",
      oldLineNumber: k + 1,
      newLineNumber: k + 1,
      text: oldLines[k] ?? "",
    });
  }

  const midA = oldLines.slice(prefix, oldLines.length - suffix);
  const midB = newLines.slice(prefix, newLines.length - suffix);
  const m = midA.length;
  const n = midB.length;

  if (m === 0 && n > 0) {
    for (let j = 0; j < n; j += 1) {
      out.push({
        type: "add",
        oldLineNumber: null,
        newLineNumber: prefix + j + 1,
        text: midB[j] ?? "",
      });
    }
  } else if (n === 0 && m > 0) {
    for (let i = 0; i < m; i += 1) {
      out.push({
        type: "del",
        oldLineNumber: prefix + i + 1,
        newLineNumber: null,
        text: midA[i] ?? "",
      });
    }
  } else if (m > 0 && n > 0) {
    if (m * n > MAX_LCS_DP_CELLS) {
      out.push(...diffLargeWindowWithAnchors(midA, midB, prefix, prefix));
    } else {
      const cols = n + 1;
      const dp = new Int32Array((m + 1) * cols);
      for (let i = m - 1; i >= 0; i -= 1) {
        const lineA = midA[i];
        const rowOffset = i * cols;
        const nextRowOffset = (i + 1) * cols;
        for (let j = n - 1; j >= 0; j -= 1) {
          if (lineA === midB[j]) {
            dp[rowOffset + j] = (dp[nextRowOffset + j + 1] ?? 0) + 1;
          } else {
            const down = dp[nextRowOffset + j] ?? 0;
            const right = dp[rowOffset + j + 1] ?? 0;
            dp[rowOffset + j] = down >= right ? down : right;
          }
        }
      }

      let i = 0;
      let j = 0;
      while (i < m && j < n) {
        if (midA[i] === midB[j]) {
          out.push({
            type: "ctx",
            oldLineNumber: prefix + i + 1,
            newLineNumber: prefix + j + 1,
            text: midA[i] ?? "",
          });
          i += 1;
          j += 1;
        } else {
          const down = dp[(i + 1) * cols + j] ?? 0;
          const right = dp[i * cols + j + 1] ?? 0;
          if (down >= right) {
            out.push({
              type: "del",
              oldLineNumber: prefix + i + 1,
              newLineNumber: null,
              text: midA[i] ?? "",
            });
            i += 1;
          } else {
            out.push({
              type: "add",
              oldLineNumber: null,
              newLineNumber: prefix + j + 1,
              text: midB[j] ?? "",
            });
            j += 1;
          }
        }
      }
      while (i < m) {
        out.push({
          type: "del",
          oldLineNumber: prefix + i + 1,
          newLineNumber: null,
          text: midA[i] ?? "",
        });
        i += 1;
      }
      while (j < n) {
        out.push({
          type: "add",
          oldLineNumber: null,
          newLineNumber: prefix + j + 1,
          text: midB[j] ?? "",
        });
        j += 1;
      }
    }
  }

  for (let k = 0; k < suffix; k += 1) {
    const oldIdx = oldLines.length - suffix + k;
    const newIdx = newLines.length - suffix + k;
    out.push({
      type: "ctx",
      oldLineNumber: oldIdx + 1,
      newLineNumber: newIdx + 1,
      text: oldLines[oldIdx] ?? "",
    });
  }

  return out;
}

/** 将行级 Diff 序列配对成 `Split` 双栏条目并标注词级差异及连续变更块序号。 */
export function computeSplitDiffPairs(
  rows: readonly LineDiffRow[],
): readonly SplitDiffPair[] {
  const pairs: SplitDiffPair[] = [];
  let idx = 0;
  let changeBlockCounter = 0;

  while (idx < rows.length) {
    const cur = rows[idx];
    if (!cur) break;
    if (cur.type === "ctx") {
      pairs.push({
        left: cur,
        right: cur,
        changeBlockIdx: null,
        leftWordSegments: null,
        rightWordSegments: null,
      });
      idx += 1;
      continue;
    }

    const blockId = changeBlockCounter;
    changeBlockCounter += 1;
    const dels: LineDiffRow[] = [];
    const adds: LineDiffRow[] = [];
    while (idx < rows.length && rows[idx]?.type === "del") {
      const row = rows[idx];
      if (row) dels.push(row);
      idx += 1;
    }
    while (idx < rows.length && rows[idx]?.type === "add") {
      const row = rows[idx];
      if (row) adds.push(row);
      idx += 1;
    }

    const pairLen = Math.max(dels.length, adds.length);
    for (let k = 0; k < pairLen; k += 1) {
      const left = dels[k] ?? null;
      const right = adds[k] ?? null;
      let leftWordSegments: readonly DiffTextSegment[] | null = null;
      let rightWordSegments: readonly DiffTextSegment[] | null = null;
      if (left && right) {
        const wordDiff = computeIntralineWordDiff(left.text, right.text);
        leftWordSegments = wordDiff.oldSegments;
        rightWordSegments = wordDiff.newSegments;
      }
      pairs.push({
        left,
        right,
        changeBlockIdx: k === 0 ? blockId : null,
        leftWordSegments,
        rightWordSegments,
      });
    }
  }

  return pairs;
}

function isContextPair(pair: SplitDiffPair | undefined): boolean {
  return Boolean(
    pair &&
      pair.left &&
      pair.right &&
      pair.left.type === "ctx" &&
      pair.right.type === "ctx",
  );
}

/** 向上提取折叠位置附近的函数/类/选择器签名。 */
export function detectScopeSignature(
  pairs: readonly SplitDiffPair[],
  upToPairIdx: number,
): string {
  const limit = Math.min(upToPairIdx, pairs.length - 1);
  for (let i = limit; i >= 0; i -= 1) {
    const lineText = (pairs[i]?.right?.text ?? pairs[i]?.left?.text ?? "").trim();
    if (
      /^(export\s+)?(async\s+)?(function|class|interface|type|enum|pub\s+fn|fn|impl|def)\s+/.test(
        lineText,
      ) ||
      /^(:root|\.[a-zA-Z0-9_-]+)/.test(lineText)
    ) {
      return lineText.replace(/\s*\{\s*$/, "").slice(0, 56);
    }
  }
  return "";
}

/** 检查当前 Split 对是否存在可折叠的长上下文（连续 > 5 行未修改）。 */
export function hasFoldableSplitContext(
  pairs: readonly SplitDiffPair[],
): boolean {
  let idx = 0;
  while (idx < pairs.length) {
    if (isContextPair(pairs[idx])) {
      const start = idx;
      while (idx < pairs.length && isContextPair(pairs[idx])) idx += 1;
      const count = idx - start;
      const foldedStart = start > 0 ? start + 2 : start;
      const foldedEnd = idx < pairs.length ? idx - 2 : idx;
      if (count > DEFAULT_CONTEXT_FOLD_THRESHOLD && foldedEnd > foldedStart) {
        return true;
      }
    } else {
      idx += 1;
    }
  }
  return false;
}

/**
 * 对 Split 对比行序列应用连续未修改上下文折叠（`> 5` 行时保留首尾各 2 行）；
 * 在搜索激活态或 `expandAll === true` 时保持展开以便用户定位。
 */
export function foldSplitContext(
  pairs: readonly SplitDiffPair[],
  options: {
    readonly fileKey: string;
    readonly expandAll: boolean;
    readonly searchActive: boolean;
    readonly expandedHunkKeys: Readonly<Record<string, boolean>>;
  },
): readonly SplitViewSegment[] {
  if (options.searchActive) {
    return pairs.map((pair) => ({ kind: "pair", pair }));
  }

  const segments: SplitViewSegment[] = [];
  let idx = 0;
  while (idx < pairs.length) {
    if (!isContextPair(pairs[idx])) {
      const pair = pairs[idx];
      if (pair) segments.push({ kind: "pair", pair });
      idx += 1;
      continue;
    }

    const start = idx;
    while (idx < pairs.length && isContextPair(pairs[idx])) idx += 1;
    const count = idx - start;
    const foldedStart = start > 0 ? start + 2 : start;
    const foldedEnd = idx < pairs.length ? idx - 2 : idx;

    if (
      !options.expandAll &&
      count > DEFAULT_CONTEXT_FOLD_THRESHOLD &&
      foldedEnd > foldedStart
    ) {
      const hunkKey = `${options.fileKey}::s::${start}`;
      const expanded = Boolean(options.expandedHunkKeys[hunkKey]);
      const scopeSignature = detectScopeSignature(pairs, foldedEnd);

      if (start > 0) {
        for (let k = start; k < start + 2; k += 1) {
          const p = pairs[k];
          if (p) segments.push({ kind: "pair", pair: p });
        }
      }
      segments.push({
        kind: "hunk_fold",
        key: hunkKey,
        expanded,
        hiddenCount: foldedEnd - foldedStart,
        scopeSignature,
      });
      if (expanded) {
        for (let k = foldedStart; k < foldedEnd; k += 1) {
          const p = pairs[k];
          if (p) segments.push({ kind: "pair", pair: p });
        }
      }
      if (idx < pairs.length) {
        for (let k = foldedEnd; k < idx; k += 1) {
          const p = pairs[k];
          if (p) segments.push({ kind: "pair", pair: p });
        }
      }
    } else {
      for (let k = start; k < idx; k += 1) {
        const p = pairs[k];
        if (p) segments.push({ kind: "pair", pair: p });
      }
    }
  }

  return segments;
}

const HUNK_HEADER_RE = /^@@\s+-(\d+)(?:,\d+)?\s+\+(\d+)(?:,\d+)?\s+@@(.*)$/;

/**
 * 解析不可变历史轮次 Unified Diff 文本为 Split/源码模型：
 * - 严格从 `@@ -oldStart,oldCount +newStart,newCount @@` 解析真实行号；
 * - 若不存在标准 Hunk 头且非空，则降级按变更类型构造只读预览行（不抛异常）。
 */
export function parseUnifiedDiffToSplitModel(
  unifiedDiff: string,
  changeKind?:
    | WorkspaceFileChangeKind
    | FileDiffChangeKind
    | NormalizedChangeKind
    | undefined,
): ParsedUnifiedDiffModel {
  const normalizedKind = normalizeFileChangeKind(changeKind);
  const rawLines = splitNormalizedLines(unifiedDiff);

  const diffRows: LineDiffRow[] = [];
  const newLines: SourceCodeLine[] = [];
  let additions = 0;
  let deletions = 0;
  let inHunk = false;
  let hasHunkHeader = false;
  let oldLn = 1;
  let newLn = 1;

  for (const line of rawLines) {
    const hunkMatch = HUNK_HEADER_RE.exec(line);
    if (hunkMatch) {
      hasHunkHeader = true;
      inHunk = true;
      oldLn = Number.parseInt(hunkMatch[1] ?? "1", 10);
      newLn = Number.parseInt(hunkMatch[2] ?? "1", 10);
      continue;
    }

    if (!inHunk) {
      if (
        line.startsWith("diff --git") ||
        line.startsWith("index ") ||
        line.startsWith("--- ") ||
        line.startsWith("+++ ") ||
        line.startsWith("new file mode") ||
        line.startsWith("deleted file mode")
      ) {
        continue;
      }
      // 无 Hunk 头的裸 `+`/`-` 预览行也可容错解析。
      if (
        (line.startsWith("+") && !line.startsWith("+++")) ||
        (line.startsWith("-") && !line.startsWith("---"))
      ) {
        inHunk = true;
      } else {
        continue;
      }
    }

    if (line.startsWith("\\ No newline at end of file")) {
      continue;
    }
    if (line.startsWith("+")) {
      const text = line.slice(1);
      diffRows.push({
        type: "add",
        oldLineNumber: null,
        newLineNumber: newLn,
        text,
      });
      newLines.push({ lineNumber: newLn, text });
      newLn += 1;
      additions += 1;
    } else if (line.startsWith("-")) {
      const text = line.slice(1);
      diffRows.push({
        type: "del",
        oldLineNumber: oldLn,
        newLineNumber: null,
        text,
      });
      oldLn += 1;
      deletions += 1;
    } else if (line.startsWith(" ") || line === "") {
      const text = line.startsWith(" ") ? line.slice(1) : "";
      diffRows.push({
        type: "ctx",
        oldLineNumber: oldLn,
        newLineNumber: newLn,
        text,
      });
      newLines.push({ lineNumber: newLn, text });
      oldLn += 1;
      newLn += 1;
    }
  }

  // 若是纯摘要文本（既无标准 hunk 又无 +/- 预览前缀）且原文本非空，安全降级展示。
  if (diffRows.length === 0 && rawLines.length > 0 && !hasHunkHeader) {
    const fallbackType: LineDiffRowType =
      normalizedKind === "deleted"
        ? "del"
        : normalizedKind === "added"
          ? "add"
          : "ctx";
    rawLines.forEach((text, idx) => {
      const ln = idx + 1;
      diffRows.push({
        type: fallbackType,
        oldLineNumber: fallbackType === "add" ? null : ln,
        newLineNumber: fallbackType === "del" ? null : ln,
        text,
      });
      if (fallbackType !== "del") {
        newLines.push({ lineNumber: ln, text });
      }
      if (fallbackType === "add") additions += 1;
      if (fallbackType === "del") deletions += 1;
    });
    return {
      diffRows,
      splitPairs: computeSplitDiffPairs(diffRows),
      newLines,
      additions,
      deletions,
      isFallbackPreview: true,
    };
  }

  return {
    diffRows,
    splitPairs: computeSplitDiffPairs(diffRows),
    newLines,
    additions,
    deletions,
    isFallbackPreview: false,
  };
}

/** 5 格增删比例条单个色块语义类型。 */
export type DiffStatBlockKind = "add" | "del";

/**
 * 计算 5 格增删比例色块序列：
 * - 无增删（`additions <= 0 && deletions <= 0`）返回 `[]`；
 * - 纯新增返回 5 个 `"add"`，纯删除返回 5 个 `"del"`；
 * - 混合变更按比例分配 1..=4 个 `"add"` 与剩余 `"del"`（总计 5 格）。
 */
export function computeDiffStatBlocks(
  additions: number,
  deletions: number,
): readonly DiffStatBlockKind[] {
  const safeAdd = Math.max(0, additions);
  const safeDel = Math.max(0, deletions);
  const total = safeAdd + safeDel;
  if (total === 0) {
    return [];
  }
  if (safeAdd > 0 && safeDel === 0) {
    return ["add", "add", "add", "add", "add"];
  }
  if (safeAdd === 0 && safeDel > 0) {
    return ["del", "del", "del", "del", "del"];
  }
  const addBlocks = Math.max(1, Math.min(4, Math.round((safeAdd / total) * 5)));
  const out: DiffStatBlockKind[] = [];
  for (let i = 0; i < 5; i += 1) {
    out.push(i < addBlocks ? "add" : "del");
  }
  return out;
}

/** 根据当前选区与本次点击（含 Shift 连选与再次单击已选单行取消）计算下一步行选区状态。 */
export function computeNextLineSelection(
  currentRange: { readonly start: number | null; readonly end: number | null },
  currentAnchor: number | null,
  lineNumber: number,
  shiftKey: boolean,
): {
  readonly anchor: number | null;
  readonly range: { readonly start: number | null; readonly end: number | null };
} {
  if (!Number.isInteger(lineNumber) || lineNumber < 1) {
    return { anchor: currentAnchor, range: currentRange };
  }
  if (shiftKey && currentAnchor !== null) {
    return {
      anchor: currentAnchor,
      range: {
        start: Math.min(currentAnchor, lineNumber),
        end: Math.max(currentAnchor, lineNumber),
      },
    };
  }
  if (currentRange.start === lineNumber && currentRange.end === lineNumber) {
    return {
      anchor: null,
      range: { start: null, end: null },
    };
  }
  return {
    anchor: lineNumber,
    range: { start: lineNumber, end: lineNumber },
  };
}

/** 将外部传入的行号区间按实际文档可用行号范围规范化并钳位，避免越界或逆序。 */
export function clampLineSelectionToLines(
  range: { readonly start: number | null; readonly end: number | null } | null | undefined,
  lines: readonly SourceCodeLine[],
): { readonly start: number | null; readonly end: number | null } {
  if (!range || range.start === null || range.end === null || lines.length === 0) {
    return { start: null, end: null };
  }
  let minLn = lines[0]!.lineNumber;
  let maxLn = lines[0]!.lineNumber;
  for (let i = 1; i < lines.length; i += 1) {
    const ln = lines[i]!.lineNumber;
    if (ln < minLn) minLn = ln;
    if (ln > maxLn) maxLn = ln;
  }
  const lo = Math.min(range.start, range.end);
  const hi = Math.max(range.start, range.end);
  const clampedStart = Math.max(minLn, Math.min(maxLn, lo));
  const clampedEnd = Math.max(clampedStart, Math.min(maxLn, hi));
  return { start: clampedStart, end: clampedEnd };
}
