/**
 * 纯 ES2023 时间线原始载荷只读序列化与摘要辅助（零 DOM 绑定，供 Vitest Node 与 `RawInspectorDrawer` 复用）。
 */

import type { ProjectedTimelineItem } from "@auriga/contract-client";

export interface TimelineInspectorSummary {
  readonly key: string;
  readonly kind: string;
  readonly turnIndex: number;
  readonly anchorSeq: number;
  readonly lastItemEventSeq: number;
  readonly isComplete: boolean;
  readonly textLength: number;
  readonly fieldCount: number;
}

/** 将投影时间线条目按稳定字段序规范化为带 2 空格缩进的纯文本 JSON。 */
export function formatTimelineItemRawJson(item: ProjectedTimelineItem): string {
  const normalized = {
    itemKey: item.itemKey,
    anchorSeq: item.anchorSeq,
    lastItemEventSeq: item.lastItemEventSeq,
    turnIndex: item.turnIndex,
    kind: item.kind,
    isComplete: item.isComplete,
    subagentSessionId: item.subagentSessionId ?? null,
    delegation: item.delegation ?? null,
    approvalCard: item.approvalCard ?? null,
    elicitationCard: item.elicitationCard ?? null,
    fileDiff: item.fileDiff ?? null,
    planChecklist: item.planChecklist ?? null,
    turnUsage: item.turnUsage ?? null,
    promptStatus: item.promptStatus ?? null,
    compactedAtMs: item.compactedAtMs ?? null,
    createdAtMs: item.createdAtMs ?? null,
    payloadRawBytes: item.payloadRawBytes ?? null,
    text: item.text,
  };
  return JSON.stringify(normalized, null, 2);
}

/** 统计单条时间线条目的紧凑只读元信息。 */
export function summarizeTimelineItemInspector(
  item: ProjectedTimelineItem,
): TimelineInspectorSummary {
  const nullableFields: readonly unknown[] = [
    item.subagentSessionId,
    item.delegation,
    item.approvalCard,
    item.elicitationCard,
    item.fileDiff,
    item.planChecklist,
    item.turnUsage,
    item.promptStatus,
    item.compactedAtMs,
    item.createdAtMs,
    item.payloadRawBytes,
  ];
  let fieldCount = 7;
  for (const field of nullableFields) {
    if (field !== null && field !== undefined) {
      fieldCount += 1;
    }
  }
  return {
    key: item.itemKey,
    kind: item.kind,
    turnIndex: item.turnIndex,
    anchorSeq: item.anchorSeq,
    lastItemEventSeq: item.lastItemEventSeq,
    isComplete: item.isComplete,
    textLength: item.text.length,
    fieldCount,
  };
}
