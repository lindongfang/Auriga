/**
 * 时间线组件的纯 TypeScript 安全渲染辅助模型与状态机（可在纯 Node Vitest 中无 DOM 实测）。
 *
 * 严格遵守 `styles -> components -> workbench` 单向分层，零 `innerHTML`、零反向导入。
 */

import {
  extractBlobReferences,
  extractToolName,
  isReadOnlyToolItem,
  parseStructuredDiff,
  summarizeLargeOutput,
  type LargeOutputSummary,
  type PermissionOptionWire,
  type ProjectedTimelineItem,
  type StructuredDiffBlock,
  type SubagentStatus,
  type TurnUsagePayload,
} from "@auriga/contract-client";
import type { ChatDisplayMode } from "./density.js";

/** 单次按 HTTP Range 拉取大输出的分片上限（64 KiB）与浏览器内存安全展示总上限（256 KiB）。 */
export const BLOB_CHUNK_BYTES = 64 * 1024;
export const MAX_INLINE_BLOB_BYTES = 256 * 1024;

/** 可注入的受鉴权 Blob Range 分片读取结果。 */
export interface BlobRangeChunk {
  readonly text: string;
  readonly contentRange: string | null;
  readonly status: number;
}

/** 注入至时间线与工具卡的大载荷 Range 读取端口（Tauri 走 `auriga-blob://`，测试走同源 `/__mock_blobs/`）。 */
export type BlobRangeLoader = (
  blobId: string,
  start: number,
  endInclusive: number,
) => Promise<BlobRangeChunk>;

/** 解析后的 HTTP `Content-Range` 区间信息。 */
export interface ParsedContentRange {
  readonly start: number;
  readonly endInclusive: number;
  readonly total: number | null;
}

const CONTENT_RANGE_RE = /^bytes\s+(\d+)-(\d+)\/(\d+|\*)$/i;

/** 解析 `Content-Range: bytes <start>-<end>/<total|*>`。 */
export function parseContentRange(contentRange: string | null): ParsedContentRange | null {
  if (!contentRange) {
    return null;
  }
  const trimmed = contentRange.trim();
  const match = CONTENT_RANGE_RE.exec(trimmed);
  if (match) {
    const start = Number.parseInt(match[1] ?? "0", 10);
    const endInclusive = Number.parseInt(match[2] ?? "0", 10);
    const totalRaw = match[3] ?? "*";
    const total =
      totalRaw === "*" ? null : Number.parseInt(totalRaw, 10);
    if (
      Number.isFinite(start) &&
      Number.isFinite(endInclusive) &&
      start >= 0 &&
      endInclusive >= start &&
      (total === null || (Number.isFinite(total) && total >= 0))
    ) {
      return { start, endInclusive, total };
    }
  }
  return null;
}

/** 从 `Content-Range: bytes start-end/total` 中提取总字节数。 */
export function parseContentRangeTotalBytes(contentRange: string | null): number | null {
  if (!contentRange) {
    return null;
  }
  const slashIdx = contentRange.lastIndexOf("/");
  if (slashIdx < 0) {
    return null;
  }
  const totalRaw = contentRange.slice(slashIdx + 1).trim();
  if (!totalRaw || totalRaw === "*") {
    return null;
  }
  const total = Number.parseInt(totalRaw, 10);
  return Number.isFinite(total) && total >= 0 ? total : null;
}

/** 安全内联片段：危险协议链接一律降级为 `kind: "text"`，绝不生成可点击危险 `href`。 */
export type InlineSegment =
  | { readonly kind: "text"; readonly text: string }
  | { readonly kind: "link"; readonly label: string; readonly href: string };

const SAFE_EXTERNAL_URL_RE = /^https?:\/\/[^\s<>"'`]+$/i;
const MARKDOWN_LINK_OR_URL_RE =
  /\[([^\]]+)\]\(([^)\s]+)\)|(https?:\/\/[^\s<>"')]+|javascript:[^\s<>"')]+|data:[^\s<>"')]+|vbscript:[^\s<>"')]+|file:[^\s<>"')]+)/gi;

/** 判断 URL 是否属于允许点击的安全协议（仅 `http:` / `https:`）。 */
export function isSafeClickHref(rawUrl: string): boolean {
  const trimmed = rawUrl.trim();
  return SAFE_EXTERNAL_URL_RE.test(trimmed);
}

/**
 * 将单行文本拆分为受控纯文本与安全外链片段：
 * - 合法 `http(s)://` 链接保留为受控外链（渲染时附 `rel="noopener noreferrer"`）；
 * - `javascript:` / `data:` / `vbscript:` / `file:` 等危险协议一律剥离链接语义降级为纯文本。
 */
export function parseSafeInlineSegments(line: string): readonly InlineSegment[] {
  const segments: InlineSegment[] = [];
  let cursor = 0;

  for (const match of line.matchAll(MARKDOWN_LINK_OR_URL_RE)) {
    const start = match.index ?? 0;
    if (start > cursor) {
      segments.push({ kind: "text", text: line.slice(cursor, start) });
    }

    const mdLabel = match[1];
    const mdTarget = match[2];
    const bareUrl = match[3];

    if (mdLabel !== undefined && mdTarget !== undefined) {
      if (isSafeClickHref(mdTarget)) {
        segments.push({ kind: "link", label: mdLabel, href: mdTarget.trim() });
      } else {
        segments.push({
          kind: "text",
          text: `${mdLabel} (${mdTarget.trim()})`,
        });
      }
    } else if (bareUrl !== undefined) {
      if (isSafeClickHref(bareUrl)) {
        segments.push({ kind: "link", label: bareUrl, href: bareUrl.trim() });
      } else {
        segments.push({ kind: "text", text: bareUrl });
      }
    }

    cursor = start + match[0].length;
  }

  if (cursor < line.length) {
    segments.push({ kind: "text", text: line.slice(cursor) });
  }
  if (segments.length === 0) {
    segments.push({ kind: "text", text: "" });
  }
  return segments;
}

/** 消息块结构（段落或 fenced 代码块）。 */
export type MessageContentBlock =
  | { readonly kind: "paragraph"; readonly lines: readonly (readonly InlineSegment[])[] }
  | { readonly kind: "code"; readonly language: string; readonly code: string };

/** 将消息正文解析为纯受控结构化段落与代码块（零 HTML）。 */
export function parseMessageBlocks(text: string): readonly MessageContentBlock[] {
  const blocks: MessageContentBlock[] = [];
  const rawLines = text.split("\n");
  let i = 0;

  while (i < rawLines.length) {
    const cur = rawLines[i] ?? "";
    if (cur.trimStart().startsWith("```")) {
      const lang = cur.trimStart().slice(3).trim();
      const codeLines: string[] = [];
      i += 1;
      while (i < rawLines.length && !(rawLines[i] ?? "").trimStart().startsWith("```")) {
        codeLines.push(rawLines[i] ?? "");
        i += 1;
      }
      blocks.push({ kind: "code", language: lang, code: codeLines.join("\n") });
      i += 1;
      continue;
    }

    const paraLines: (readonly InlineSegment[])[] = [];
    while (i < rawLines.length) {
      const line = rawLines[i] ?? "";
      if (line.trimStart().startsWith("```")) {
        break;
      }
      if (line.trim() === "") {
        i += 1;
        if (paraLines.length > 0) {
          break;
        }
        continue;
      }
      paraLines.push(parseSafeInlineSegments(line));
      i += 1;
    }
    if (paraLines.length > 0) {
      blocks.push({ kind: "paragraph", lines: paraLines });
    }
  }

  return blocks;
}

/** 工具调用类别（用于决定卡片头部语义图标与视觉呈现）。 */
export type ToolCardCategory = "shell" | "read" | "search" | "edit" | "other";

/** 工具调用执行状态。 */
export type ToolCardStatus = "running" | "error" | "completed";

/** 工具输出体量分层。 */
export type ToolOutputTier = "none" | "short" | "medium" | "long";

/** 解析后的工具耗时信息。 */
export interface ParsedToolDuration {
  readonly label: string;
  readonly seconds: number;
}

/** 从工具调用首行拆解出的命令摘要、耗时与正文模型。 */
export interface ToolHeaderMeta {
  readonly toolName: string;
  readonly commandSummary: string;
  readonly durationLabel: string | null;
  readonly durationSeconds: number | null;
  readonly bodyText: string;
}

/** 工具卡纯展示模型。 */
export interface ToolCardDisplayModel {
  readonly toolName: string;
  readonly summary: LargeOutputSummary;
  readonly diffBlocks: readonly StructuredDiffBlock[];
  readonly blobIds: readonly string[];
  readonly commandSummary: string;
  readonly durationLabel: string | null;
  readonly durationSeconds: number | null;
  readonly category: ToolCardCategory;
  readonly status: ToolCardStatus;
  readonly isReadOnly: boolean;
  readonly outputText: string;
  readonly outputSummary: LargeOutputSummary;
  readonly outputTier: ToolOutputTier;
  readonly needsLogCap: boolean;
  readonly hasRenderableOutput: boolean;
}

const TOOL_ERROR_RE =
  /(?:^|\b)(?:error|failed|failure|exception|panic|aborted|timed?\s*out)(?:\b|$)|失败|报错|异常|超时/i;
const DURATION_MIN_SEC_RE = /^(?:耗时[:：]?\s*)?(\d+)\s*m(?:\s*(\d+(?:\.\d+)?)\s*s)?$/i;
const DURATION_MS_RE = /^(?:耗时[:：]?\s*)?(\d+(?:\.\d+)?)\s*ms$/i;
const DURATION_SEC_RE = /^(?:耗时[:：]?\s*)?(\d+(?:\.\d+)?)\s*s(?:ec(?:onds?)?)?$/i;
const TRAILING_PAREN_DURATION_RE = /\s*[（(]([^()（）]+)[)）]\s*$/;
const TRAILING_SEP_DURATION_RE = /\s+(?:[·|•\-–—])\s+([^\s·|•][^·|•]*?)\s*$/;
const FENCED_DIFF_BLOCK_RE = /```diff[^\n]*\n[\s\S]*?(?:```|$)/g;

/**
 * 解析工具首行尾部的耗时表达（如 `0.14s`、`1.42s`、`320ms`、`1m 12s`），
 * 不匹配或非正数/非法数值返回 `null`。
 */
export function parseToolDuration(raw: string): ParsedToolDuration | null {
  const trimmed = raw.trim();
  if (!trimmed) {
    return null;
  }

  const msMatch = DURATION_MS_RE.exec(trimmed);
  if (msMatch) {
    const ms = Number.parseFloat(msMatch[1] ?? "");
    if (!Number.isFinite(ms) || ms < 0) {
      return null;
    }
    const labelNum = Number.isInteger(ms) ? String(ms) : ms.toFixed(1).replace(/\.0$/, "");
    return {
      label: `${labelNum}ms`,
      seconds: ms / 1000,
    };
  }

  const minSecMatch = DURATION_MIN_SEC_RE.exec(trimmed);
  if (minSecMatch) {
    const mins = Number.parseInt(minSecMatch[1] ?? "0", 10);
    const secs = minSecMatch[2] ? Number.parseFloat(minSecMatch[2]) : 0;
    if (!Number.isFinite(mins) || !Number.isFinite(secs) || mins < 0 || secs < 0) {
      return null;
    }
    const secLabel = Number.isInteger(secs) ? String(secs) : secs.toFixed(1).replace(/\.0$/, "");
    return {
      label: secs > 0 ? `${mins}m ${secLabel}s` : `${mins}m`,
      seconds: mins * 60 + secs,
    };
  }

  const secMatch = DURATION_SEC_RE.exec(trimmed);
  if (secMatch) {
    const secs = Number.parseFloat(secMatch[1] ?? "");
    if (!Number.isFinite(secs) || secs < 0) {
      return null;
    }
    const rawNum = secMatch[1] ?? String(secs);
    return {
      label: `${rawNum}s`,
      seconds: secs,
    };
  }

  return null;
}

/** 从工具调用文本中拆解首行工具名、精简命令/路径摘要、可选耗时与剩余正文。 */
export function extractToolHeaderMeta(text: string): ToolHeaderMeta {
  const normalized = text.replace(/\r\n/g, "\n");
  const allLines = normalized.split("\n");
  let firstIdx = 0;
  while (firstIdx < allLines.length && (allLines[firstIdx] ?? "").trim() === "") {
    firstIdx += 1;
  }

  const firstLine = (allLines[firstIdx] ?? "").trim();
  const restRaw = allLines.slice(firstIdx + 1).join("\n").replace(/[\s\u00A0]+$/g, "");
  let toolName = extractToolName(firstLine || normalized);

  let afterName = "";
  if (firstLine.startsWith("[")) {
    const endIdx = firstLine.indexOf("]");
    if (endIdx > 1) {
      afterName = firstLine.slice(endIdx + 1).trim();
    }
  } else {
    const colonIdx = firstLine.indexOf(":");
    if (colonIdx > 0 && colonIdx < 48) {
      afterName = firstLine.slice(colonIdx + 1).trim();
    } else {
      const spaceIdx = firstLine.indexOf(" ");
      const parenIdx = firstLine.indexOf("(");
      if (
        parenIdx > 0 &&
        (spaceIdx < 0 || parenIdx < spaceIdx) &&
        firstLine.endsWith(")")
      ) {
        toolName = firstLine.slice(0, parenIdx).trim();
        afterName = firstLine.slice(parenIdx + 1, -1).trim();
      } else if (spaceIdx > 0) {
        afterName = firstLine.slice(spaceIdx + 1).trim();
      }
    }
  }

  let durationLabel: string | null = null;
  let durationSeconds: number | null = null;
  let cmdCandidate = afterName;

  if (cmdCandidate) {
    const parenDuration = TRAILING_PAREN_DURATION_RE.exec(cmdCandidate);
    if (parenDuration?.[1]) {
      const parsed = parseToolDuration(parenDuration[1]);
      if (parsed) {
        durationLabel = parsed.label;
        durationSeconds = parsed.seconds;
        cmdCandidate = cmdCandidate.slice(0, parenDuration.index).trim();
      }
    }

    if (durationLabel === null) {
      const sepDuration = TRAILING_SEP_DURATION_RE.exec(cmdCandidate);
      if (sepDuration?.[1]) {
        const parsed = parseToolDuration(sepDuration[1]);
        if (parsed) {
          durationLabel = parsed.label;
          durationSeconds = parsed.seconds;
          cmdCandidate = cmdCandidate.slice(0, sepDuration.index).trim();
        }
      }
    }
  }

  const commandSummary = cmdCandidate.replace(/\s+/g, " ").trim();

  return {
    toolName,
    commandSummary,
    durationLabel,
    durationSeconds,
    bodyText: restRaw,
  };
}

/** 将工具名映射为 5 类语义图标分组。 */
export function classifyToolCategory(toolName: string): ToolCardCategory {
  const lower = toolName.trim().toLowerCase();
  if (!lower) {
    return "other";
  }
  if (
    lower === "read" ||
    lower === "read_file" ||
    lower === "cat" ||
    lower === "view" ||
    lower === "inspect" ||
    lower === "open_file" ||
    lower.startsWith("read_")
  ) {
    return "read";
  }
  if (
    lower === "grep" ||
    lower === "glob" ||
    lower === "search" ||
    lower === "find" ||
    lower === "list" ||
    lower === "ls" ||
    lower === "web_search" ||
    lower.includes("list_files") ||
    lower.includes("search") ||
    lower.includes("网络检索")
  ) {
    return "search";
  }
  if (
    lower === "edit" ||
    lower === "write" ||
    lower === "patch" ||
    lower === "apply" ||
    lower === "create" ||
    lower === "delete" ||
    lower === "remove" ||
    lower.startsWith("edit_") ||
    lower.startsWith("write_") ||
    lower.startsWith("apply_") ||
    lower.includes("文件变更")
  ) {
    return "edit";
  }
  if (
    lower === "bash" ||
    lower === "shell" ||
    lower === "exec" ||
    lower === "run_command" ||
    lower === "terminal" ||
    lower.includes("终端命令")
  ) {
    return "shell";
  }
  return "other";
}

/** 判定工具调用当前展示状态（运行中 / 失败 / 已完成）。 */
export function resolveToolCardStatus(item: ProjectedTimelineItem): ToolCardStatus {
  if (!item.isComplete) {
    return "running";
  }
  if (TOOL_ERROR_RE.test(item.text)) {
    return "error";
  }
  return "completed";
}

const EMPTY_OUTPUT_SUMMARY: LargeOutputSummary = {
  isTruncated: false,
  previewText: "",
  fullText: "",
  totalLines: 0,
  totalChars: 0,
};

/** 构造工具调用卡纯数据模型（头部分解 + 大输出分层 + Diff 解析 + 合法 Blob 提取）。 */
export function buildToolCardDisplay(item: ProjectedTimelineItem): ToolCardDisplayModel {
  const headerMeta = extractToolHeaderMeta(item.text);
  const summary = summarizeLargeOutput(item.text);
  const diffBlocks = parseStructuredDiff(item.text);
  const blobIds = extractBlobReferences(item.text);
  const bodyWithoutDiff =
    diffBlocks.length > 0
      ? headerMeta.bodyText.replace(FENCED_DIFF_BLOCK_RE, "").trim()
      : headerMeta.bodyText.trim();
  const hasRenderableOutput =
    headerMeta.bodyText.trim().length > 0 &&
    (diffBlocks.length === 0 || bodyWithoutDiff.length > 0);
  const outputText = hasRenderableOutput ? headerMeta.bodyText : "";
  const outputSummary = hasRenderableOutput
    ? summarizeLargeOutput(outputText)
    : EMPTY_OUTPUT_SUMMARY;

  let outputTier: ToolOutputTier = "none";
  if (hasRenderableOutput) {
    if (
      outputSummary.totalLines <= 3 &&
      outputSummary.totalChars <= 240 &&
      !outputSummary.isTruncated
    ) {
      outputTier = "short";
    } else if (outputSummary.totalLines <= 7 && !outputSummary.isTruncated) {
      outputTier = "medium";
    } else {
      outputTier = "long";
    }
  }

  const needsLogCap =
    hasRenderableOutput && (outputSummary.isTruncated || outputSummary.totalLines > 7);

  return {
    toolName: headerMeta.toolName,
    summary,
    diffBlocks,
    blobIds,
    commandSummary: headerMeta.commandSummary,
    durationLabel: headerMeta.durationLabel,
    durationSeconds: headerMeta.durationSeconds,
    category: classifyToolCategory(headerMeta.toolName),
    status: resolveToolCardStatus(item),
    isReadOnly: isReadOnlyToolItem(item),
    outputText,
    outputSummary,
    outputTier,
    needsLogCap,
    hasRenderableOutput,
  };
}

/** 聚合只读探索工具组内可解析到的总耗时；无任何耗时数据时返回 `null`。 */
export function formatReadOnlyGroupDuration(
  items: readonly ProjectedTimelineItem[],
): string | null {
  let totalSeconds = 0;
  let hasDuration = false;
  for (const item of items) {
    const meta = extractToolHeaderMeta(item.text);
    if (meta.durationSeconds !== null) {
      totalSeconds += meta.durationSeconds;
      hasDuration = true;
    }
  }
  if (!hasDuration) {
    return null;
  }
  if (totalSeconds >= 60) {
    const mins = Math.floor(totalSeconds / 60);
    const secs = totalSeconds - mins * 60;
    const secStr = secs.toFixed(1).replace(/\.0$/, "");
    return Number(secStr) > 0 ? `${mins}m ${secStr}s` : `${mins}m`;
  }
  if (totalSeconds < 1) {
    return `${totalSeconds.toFixed(2)}s`;
  }
  return `${totalSeconds.toFixed(2).replace(/\.00$/, "")}s`;
}

/** 依据输出体量、执行状态与展示密度决定工具卡正文区是否默认展开。 */
export function resolveToolCardDefaultBodyOpen(
  display: ToolCardDisplayModel,
  displayMode: ChatDisplayMode,
  defaultExpanded?: boolean,
): boolean {
  const hasAnyBody =
    display.hasRenderableOutput ||
    display.diffBlocks.length > 0 ||
    display.blobIds.length > 0;
  if (!hasAnyBody) {
    return false;
  }
  if (defaultExpanded === true || displayMode === "expanded") {
    return true;
  }
  if (display.status === "running" || display.status === "error") {
    return true;
  }
  if (displayMode === "compact") {
    return false;
  }
  if (
    display.isReadOnly &&
    display.outputTier === "short" &&
    display.diffBlocks.length === 0 &&
    display.blobIds.length === 0
  ) {
    return false;
  }
  return true;
}

/** 规范化渲染后的权限候选按钮描述符。 */
export interface FormattedPermissionOption {
  readonly optionId: string;
  readonly label: string;
  readonly kind: string | null;
  readonly optionIdRawJson: string;
}

/** 经排位后的权限候选按钮描述符（附带语义色阶分类）。 */
export interface LaidOutPermissionOption extends FormattedPermissionOption {
  readonly tone: PermissionOptionTone;
}

/** 根据协议 `kind` 返回兜底中文标签（仅当底层未提供可读 `label` 时使用）。 */
export function resolvePermissionOptionDefaultLabel(
  kind: string | null | undefined,
  optionId: string,
): string {
  switch (resolvePermissionOptionTone(kind)) {
    case "allow_once":
      return "仅本次允许";
    case "allow_always":
      return "始终允许";
    case "reject_once":
      return "本次拒绝";
    case "reject_always":
      return "永久拒绝";
    case "neutral":
    default: {
      const trimmedId = optionId.trim();
      return trimmedId.length > 0 ? trimmedId : "选择该项";
    }
  }
}

/** 原样映射 `PermissionOptionWire` 候选按钮文案与元数据（仅 `label` 为空时按 `kind` 补中文默认文案，绝不压扁或截断选项）。 */
export function formatPermissionOption(
  opt: PermissionOptionWire,
): FormattedPermissionOption {
  const rawLabel = opt.label?.trim() ?? "";
  return {
    optionId: opt.optionId,
    label: rawLabel.length > 0 ? rawLabel : resolvePermissionOptionDefaultLabel(opt.kind, opt.optionId),
    kind: opt.kind,
    optionIdRawJson: opt.optionIdRawJson,
  };
}

/** 权限候选按钮语义色阶分类（禁止直接裸露协议枚举文案给普通用户）。 */
export type PermissionOptionTone =
  | "allow_once"
  | "allow_always"
  | "reject_once"
  | "reject_always"
  | "neutral";

/** 根据控制面下发的 `PermissionOptionWire.kind` 映射安全分层视觉语义。 */
export function resolvePermissionOptionTone(
  kind: string | null | undefined,
): PermissionOptionTone {
  const normalized = kind?.trim().toLowerCase() ?? "";
  switch (normalized) {
    case "allow_once":
      return "allow_once";
    case "allow_always":
      return "allow_always";
    case "reject_once":
      return "reject_once";
    case "reject_always":
      return "reject_always";
    default:
      return "neutral";
  }
}

/** 返回审批选项按 `kind` 的统一左右排位优先级（数值越小越靠左）。 */
export function resolvePermissionOptionSortRank(
  kind: string | null | undefined,
): number {
  switch (resolvePermissionOptionTone(kind)) {
    case "allow_once":
      return 0;
    case "allow_always":
      return 1;
    case "neutral":
      return 2;
    case "reject_once":
      return 3;
    case "reject_always":
      return 4;
  }
}

/** 审批卡片按 `kind` 排序与多选项收纳后的布局模型（100% 保留全部选项，绝不截断丢弃）。 */
export interface ApprovalOptionLayout {
  readonly ordered: readonly LaidOutPermissionOption[];
  /** 主栏位于「更多允许 ▾」之前的选项（含 `allow_once` 及直接保留的 `allow_always`）。 */
  readonly primaryBeforeMore: readonly LaidOutPermissionOption[];
  /** 收纳到「更多允许 ▾」展开菜单中的额外 `allow_always` 变体选项。 */
  readonly overflowAllowAlways: readonly LaidOutPermissionOption[];
  /** 主栏位于「更多允许 ▾」之后的选项（含未知兜底 `neutral`、`reject_once`、`reject_always`）。 */
  readonly primaryAfterMore: readonly LaidOutPermissionOption[];
}

/**
 * 对底层下发的审批候选选项执行稳定排序与超 4 项优雅收纳：
 * - 统一排位：`allow_once` → `allow_always` → 未知/空 `kind` → `reject_once` → `reject_always`；
 * - 总选项数 `<= 4` 时全部单排/自然换行平铺展示；
 * - 总选项数 `> 4` 且存在多个 `allow_always` 变体时，保留主允许与拒绝在主栏，将多余 `allow_always` 变体收纳至「更多允许 ▾」展开菜单（保证菜单至少 2 项、零选项丢失）。
 */
export function layoutApprovalOptions(
  options: readonly PermissionOptionWire[],
): ApprovalOptionLayout {
  const indexed = options.map((opt, idx) => ({
    idx,
    rank: resolvePermissionOptionSortRank(opt.kind),
    item: {
      ...formatPermissionOption(opt),
      tone: resolvePermissionOptionTone(opt.kind),
    } satisfies LaidOutPermissionOption,
  }));
  indexed.sort((a, b) => (a.rank !== b.rank ? a.rank - b.rank : a.idx - b.idx));
  const ordered = indexed.map((entry) => entry.item);

  if (ordered.length <= 4) {
    return {
      ordered,
      primaryBeforeMore: ordered,
      overflowAllowAlways: [],
      primaryAfterMore: [],
    };
  }

  const allowOnceOpts = ordered.filter((opt) => opt.tone === "allow_once");
  const allowAlwaysOpts = ordered.filter((opt) => opt.tone === "allow_always");
  const afterOpts = ordered.filter(
    (opt) => opt.tone !== "allow_once" && opt.tone !== "allow_always",
  );

  if (allowAlwaysOpts.length < 2) {
    return {
      ordered,
      primaryBeforeMore: ordered,
      overflowAllowAlways: [],
      primaryAfterMore: [],
    };
  }

  const otherCount = allowOnceOpts.length + afterOpts.length;
  const rawKeep = Math.max(0, 3 - otherCount);
  const keepInline = allowAlwaysOpts.length - rawKeep < 2 ? 0 : rawKeep;

  const keptAllowAlways = allowAlwaysOpts.slice(0, keepInline);
  const overflowAllowAlways = allowAlwaysOpts.slice(keepInline);

  return {
    ordered,
    primaryBeforeMore: [...allowOnceOpts, ...keptAllowAlways],
    overflowAllowAlways,
    primaryAfterMore: afterOpts,
  };
}

/** 将协议 `kind` 转为面向用户的中文辅助说明（用于 `title` 悬停提示，不平铺英文枚举）。 */
export function resolvePermissionOptionHint(
  kind: string | null | undefined,
): string | null {
  switch (resolvePermissionOptionTone(kind)) {
    case "allow_once":
      return "仅对本次操作放行";
    case "allow_always":
      return "后续同类操作将自动放行，请审慎确认";
    case "reject_once":
      return "仅拒绝本次调用";
    case "reject_always":
      return "后续同类操作将自动拒绝";
    default:
      return null;
  }
}

/** 审批卡片防重提交守卫（纯函数状态控制，防止网络延迟期重复提交）。 */
export interface ApprovalSubmitGuard {
  tryBegin(): boolean;
  finish(): void;
  isSubmitting(): boolean;
}

export function createApprovalSubmitGuard(): ApprovalSubmitGuard {
  let submitting = false;
  return {
    tryBegin() {
      if (submitting) {
        return false;
      }
      submitting = true;
      return true;
    },
    finish() {
      submitting = false;
    },
    isSubmitting() {
      return submitting;
    },
  };
}

/** 将内部驱动标识格式化为面向用户展示的标准驱动名称。 */
export function formatCanonicalHarnessName(
  providerId: string | null | undefined,
): string {
  const raw = providerId?.trim() ?? "";
  if (!raw) {
    return "助手";
  }
  const base = raw.split(":")[0]?.trim().toLowerCase() ?? "";
  if (base === "codex") {
    return "Codex";
  }
  if (base === "agy" || base === "antigravity") {
    return "Antigravity";
  }
  if (base === "pi") {
    return "Pi";
  }
  return raw;
}

/** 从用户消息中安全提取的工作区文件引用芯片结构。 */
export interface ParsedUserFileRef {
  readonly raw: string;
  readonly path: string;
  readonly startLine: number | null;
  readonly endLine: number | null;
  readonly displayLabel: string;
}

/** 用户消息拆解结果（前置工作区引用芯片列表 + 剩余 Markdown 正文）。 */
export interface ParsedUserPrompt {
  readonly fileRefs: readonly ParsedUserFileRef[];
  readonly bodyText: string;
}

const WINDOWS_DRIVE_RE = /^[A-Za-z]:/;
const FILE_REF_LINE_SUFFIX_RE = /^(.*?)(?::L?(\d+)(?:-L?(\d+))?)?$/;
const LEADING_REFS_BLOCK_RE = /^\[引用工作区文件:\s*([^\]]+)\](?:\r?\n\r?\n|\r?\n|$)/;
const LEADING_AT_REF_RE = /^@([^\s,\]]+)(?:[ \t]+|$)/;
const FILE_EXT_RE = /\.[A-Za-z0-9]{1,12}$/;

/**
 * 解析并安全校验 `path[:Lstart[-Lend]]` 工作区文件引用串。
 * 拒绝空串、绝对路径、Windows 盘符、控制字符及包含 `.` / `..` 的路径穿越片段。
 */
export function parseSafeFileRefSpec(rawSpec: string): ParsedUserFileRef | null {
  const trimmed = rawSpec.trim().replace(/^@/, "");
  if (!trimmed) {
    return null;
  }
  for (let i = 0; i < trimmed.length; i += 1) {
    const code = trimmed.charCodeAt(i);
    if (code <= 0x1f || code === 0x7f || /\s/.test(trimmed[i] ?? "")) {
      return null;
    }
  }
  const match = FILE_REF_LINE_SUFFIX_RE.exec(trimmed);
  if (!match) {
    return null;
  }
  const rawPath = (match[1] ?? "").replace(/\\/g, "/").replace(/^\.\//, "");
  if (!rawPath || rawPath.startsWith("/") || WINDOWS_DRIVE_RE.test(rawPath)) {
    return null;
  }
  const segments = rawPath.split("/");
  if (segments.some((seg) => seg === "" || seg === "." || seg === "..")) {
    return null;
  }

  const startRaw = match[2];
  const endRaw = match[3];
  let startLine: number | null = null;
  let endLine: number | null = null;
  if (startRaw !== undefined) {
    const parsedStart = Number.parseInt(startRaw, 10);
    if (!Number.isFinite(parsedStart) || parsedStart < 1) {
      return null;
    }
    startLine = parsedStart;
    if (endRaw !== undefined) {
      const parsedEnd = Number.parseInt(endRaw, 10);
      if (!Number.isFinite(parsedEnd) || parsedEnd < 1) {
        return null;
      }
      if (parsedEnd < parsedStart) {
        startLine = parsedEnd;
        endLine = parsedStart;
      } else {
        endLine = parsedEnd;
      }
    }
  }

  const lineSuffix =
    startLine !== null
      ? endLine !== null && endLine !== startLine
        ? `:L${startLine}-L${endLine}`
        : `:L${startLine}`
      : "";
  const canonical = `${rawPath}${lineSuffix}`;
  return {
    raw: canonical,
    path: rawPath,
    startLine,
    endLine,
    displayLabel: `@${canonical}`,
  };
}

/**
 * 从用户消息文本前缀安全提取结构化 `@path(:Lstart-Lend)` 文件引用与正文：
 * 1. 支持 `buildOutboundPromptPayload` 生成的 `[引用工作区文件: @a, @b]` 前置行；
 * 2. 支持消息起始处连续的手打 `@path(:Lstart-Lend)`（须含路径分隔符、文件扩展名或行号后缀，避免误提普通 `@用户名` 或邮箱）；
 * 3. 按规范化 `raw` 去重并保留顺序。
 */
export function parseUserPromptMessage(text: string): ParsedUserPrompt {
  if (!text) {
    return { fileRefs: [], bodyText: "" };
  }
  const refs: ParsedUserFileRef[] = [];
  const seen = new Set<string>();
  const pushRef = (ref: ParsedUserFileRef | null) => {
    if (!ref || seen.has(ref.raw)) {
      return;
    }
    seen.add(ref.raw);
    refs.push(ref);
  };

  let remaining = text;

  const blockMatch = LEADING_REFS_BLOCK_RE.exec(remaining);
  if (blockMatch) {
    const listText = blockMatch[1] ?? "";
    const parts = listText.split(",");
    let hasValidRef = false;
    for (const part of parts) {
      const parsed = parseSafeFileRefSpec(part);
      if (parsed) {
        hasValidRef = true;
        pushRef(parsed);
      }
    }
    if (hasValidRef) {
      remaining = remaining.slice(blockMatch[0].length);
    }
  }

  while (remaining.startsWith("@")) {
    const tokenMatch = LEADING_AT_REF_RE.exec(remaining);
    if (!tokenMatch) {
      break;
    }
    const candidate = tokenMatch[1] ?? "";
    const parsed = parseSafeFileRefSpec(candidate);
    if (!parsed) {
      break;
    }
    const looksLikeFile =
      parsed.path.includes("/") ||
      parsed.startLine !== null ||
      FILE_EXT_RE.test(parsed.path);
    if (!looksLikeFile) {
      break;
    }
    pushRef(parsed);
    remaining = remaining.slice(tokenMatch[0].length);
    if (remaining.startsWith("\r\n")) {
      remaining = remaining.slice(2);
    } else if (remaining.startsWith("\n")) {
      remaining = remaining.slice(1);
    }
  }

  return {
    fileRefs: refs,
    bodyText: refs.length > 0 ? remaining.trimStart() : text,
  };
}

/** 子 Agent 5 态语义分类（供时间线委派卡片、右栏列表与双栏协同弹窗共用）。 */
export type SubagentStatusKind =
  | "waiting"
  | "running"
  | "failed"
  | "cancelled"
  | "completed";

/** 子 Agent 5 态语义胶囊展示描述。 */
export interface SubagentStatusPresentation {
  readonly kind: SubagentStatusKind;
  readonly label: string;
  readonly pulse: boolean;
}

/**
 * 将子 Agent 协议状态与待介入门禁计数映射为统一中文语义状态。
 * 优先级：待介入（存在待审或待答门禁）> 运行中 > 失败 > 已取消 > 已完成。
 */
export function resolveSubagentStatusPresentation(
  status: SubagentStatus,
  pendingApprovals: number,
  pendingElicitations: number,
  recursiveRunning = false,
): SubagentStatusPresentation {
  if (pendingApprovals > 0 || pendingElicitations > 0) {
    return { kind: "waiting", label: "待介入", pulse: true };
  }
  if (status === "running" || recursiveRunning) {
    return { kind: "running", label: "运行中", pulse: true };
  }
  if (status === "failed") {
    return { kind: "failed", label: "失败", pulse: false };
  }
  if (status === "cancelled") {
    return { kind: "cancelled", label: "已取消", pulse: false };
  }
  return { kind: "completed", label: "已完成", pulse: false };
}

/** 将驱动标识规整为简洁可读的中文/品牌展示名。 */
export function resolveSubagentDriverLabel(driverId: string): string {
  const lower = driverId.toLowerCase();
  if (lower.includes("agy") || lower.includes("antigravity")) {
    return "Antigravity";
  }
  if (lower.includes("pi")) {
    return "Pi";
  }
  if (lower.includes("codex")) {
    return "Codex";
  }
  return driverId;
}

/** 提取子 Agent 最新一条非空对话文本并压缩为单行摘要，缺失时回退默认文案。 */
export function summarizeSubagentLatestText(
  items: readonly ProjectedTimelineItem[],
  fallbackText: string,
): string {
  for (let i = items.length - 1; i >= 0; i -= 1) {
    const it = items[i];
    if (!it) {
      continue;
    }
    if (
      (it.kind === "assistant_message" || it.kind === "user_prompt") &&
      it.text.trim().length > 0
    ) {
      return it.text.replace(/\s+/g, " ").trim().slice(0, 140);
    }
  }
  return fallbackText;
}

/** 将宿主 Unix 毫秒时间戳格式化为本地 `MM-DD HH:mm`；缺失或非法时返回 `null`。 */
export function formatMessageTimestamp(
  createdAtMs: number | null | undefined,
): string | null {
  if (
    typeof createdAtMs !== "number" ||
    !Number.isFinite(createdAtMs) ||
    createdAtMs <= 0
  ) {
    return null;
  }
  const d = new Date(createdAtMs);
  if (Number.isNaN(d.getTime())) {
    return null;
  }
  const mm = String(d.getMonth() + 1).padStart(2, "0");
  const dd = String(d.getDate()).padStart(2, "0");
  const hh = String(d.getHours()).padStart(2, "0");
  const mi = String(d.getMinutes()).padStart(2, "0");
  return `${mm}-${dd} ${hh}:${mi}`;
}

/** 将 `TurnUsagePayload` 格式化为统一的轻量化 Token 与缓存命中脚注文本。 */
export function formatTurnUsageSummary(usage: TurnUsagePayload): string {
  const last = usage.last;
  const cacheHit = last.cachedInputTokens;
  const cachePart = cacheHit > 0 ? ` · 缓存命中 ${cacheHit}` : "";
  return `Tokens ${last.totalTokens}（入 ${last.inputTokens} / 出 ${last.outputTokens}${cachePart}）`;
}

/**
 * 判定给定时间线条目是否由其自身组件内部渲染了 `inspect-raw-*` 入口，
 * 仅对专用且无内置原始载荷按钮的卡片返回 `false`，避免任何兜底或新增 `kind` 漏判导致双重按钮。
 */
export function itemHasInternalRawButton(item: ProjectedTimelineItem): boolean {
  switch (item.kind) {
    case "reasoning_block":
    case "tool_call":
      return false;
    case "plan_checklist":
      return item.planChecklist === null;
    case "file_diff":
      return item.fileDiff === null;
    case "elicitation_card":
      return item.elicitationCard === null;
    case "approval_card":
      return item.approvalCard === null;
    case "subagent_delegation":
      return item.delegation === null;
    default:
      return true;
  }
}
