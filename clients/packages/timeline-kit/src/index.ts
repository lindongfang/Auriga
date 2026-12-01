/**
 * Auriga 跨端唯一共享的结构化会话时间线与审批原子原语包（@auriga/timeline-kit）。
 *
 * 严格约束：
 * 1. 不包含任何应用级路由、多栏外框布局或本机宿主管理界面；
 * 2. 严禁使用 innerHTML 渲染任何 ACP 消息、Diff、工具输出或子 Agent 内容；
 * 3. 工具晚完成时仅在首次位置原位更新状态，不重排后续消息顺序。
 */

/** 时间线条目原子类型枚举。 */
export type TimelineItemKind =
  | "user_prompt"
  | "assistant_message"
  | "reasoning_block"
  | "tool_call"
  | "subagent_delegation"
  | "approval_card";

/** 单条结构化对话条目投影契约。 */
export interface TimelineItemModel {
  readonly itemId: string;
  readonly turnIndex: number;
  readonly kind: TimelineItemKind;
  readonly isComplete: boolean;
}

/** 校验条目渲染是否遵守纯文本/受控组件安全边界。 */
export const ALLOW_RAW_HTML_INJECTION = false as const;
