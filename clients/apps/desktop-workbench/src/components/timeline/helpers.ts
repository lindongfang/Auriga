/**
 * 时间线组件的纯 TypeScript 安全渲染辅助模型与状态机（可在纯 Node Vitest 中无 DOM 实测）。
 *
 * 严格遵守 `styles -> components -> workbench` 单向分层，零 `innerHTML`、零反向导入。
 */

import {
  extractBlobReferences,
  extractToolName,
  parseStructuredDiff,
  summarizeLargeOutput,
  type LargeOutputSummary,
  type PermissionOptionWire,
  type ProjectedTimelineItem,
  type StructuredDiffBlock,
  type SubagentStatus,
} from "@auriga/contract-client";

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

/** 工具卡纯展示模型。 */
export interface ToolCardDisplayModel {
  readonly toolName: string;
  readonly summary: LargeOutputSummary;
  readonly diffBlocks: readonly StructuredDiffBlock[];
  readonly blobIds: readonly string[];
}

/** 构造工具调用卡纯数据模型（大输出摘要 + Diff 解析 + 合法 Blob 提取）。 */
export function buildToolCardDisplay(item: ProjectedTimelineItem): ToolCardDisplayModel {
  return {
    toolName: extractToolName(item.text),
    summary: summarizeLargeOutput(item.text),
    diffBlocks: parseStructuredDiff(item.text),
    blobIds: extractBlobReferences(item.text),
  };
}

/** 规范化渲染后的权限候选按钮描述符。 */
export interface FormattedPermissionOption {
  readonly optionId: string;
  readonly label: string;
  readonly kind: string | null;
  readonly optionIdRawJson: string;
}

/** 原样映射 `PermissionOptionWire` 候选按钮文案与元数据（绝不压扁为布尔开关）。 */
export function formatPermissionOption(
  opt: PermissionOptionWire,
): FormattedPermissionOption {
  return {
    optionId: opt.optionId,
    label: opt.label && opt.label.trim().length > 0 ? opt.label : opt.optionId,
    kind: opt.kind,
    optionIdRawJson: opt.optionIdRawJson,
  };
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
