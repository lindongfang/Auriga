/**
 * L2-2 受控安全消息、子 Agent 展开与严格权限审批原语模型。
 *
 * 分层约束：
 * 1. 允许依赖 `@app/contract-client` 与 `../styles/*`，严禁反向导入 `../../workbench/*`；
 * 2. 严禁使用 innerHTML 渲染任何 ACP 消息、Diff、工具输出或子 Agent 内容；
 * 3. 工具晚完成时按稳定条目键原位更新首次 anchorSeq 位置，不重排后续消息顺序。
 */

import type { TimelineEventStamp } from "@app/contract-client";

/** 时间线条目原子类型枚举。 */
export type TimelineItemKind =
  | "user_prompt"
  | "assistant_message"
  | "reasoning_block"
  | "tool_call"
  | "subagent_delegation"
  | "approval_card";

/** 单条结构化对话条目投影模型。 */
export interface TimelineItemModel {
  readonly itemKey: string;
  readonly stamp: TimelineEventStamp;
  readonly turnIndex: number;
  readonly kind: TimelineItemKind;
  readonly isComplete: boolean;
}
