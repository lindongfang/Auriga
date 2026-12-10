/**
 * 外部原生会话只读预览的纯 TypeScript 映射与操作状态模型（可在纯 Node Vitest 中无 DOM 测试）。
 *
 * 严格遵守 `styles -> components -> workbench` 单向分层，零 `innerHTML`、零反向导入。
 */

import type { TimelineItemKind } from "@auriga/contract-client";
import type { IconName } from "./ui/icon-paths.js";

/** 外部预览正文渲染形态：消息与思考类走受控 Markdown，工具/变更/用量/未知事件走等宽代码块。 */
export type ExternalPreviewRenderMode = "markdown" | "code";

/** 外部预览条目语义色调分类。 */
export type ExternalPreviewTone =
  | "user"
  | "assistant"
  | "reasoning"
  | "tool"
  | "diff"
  | "subagent"
  | "approval"
  | "plan"
  | "elicitation"
  | "meta";

/** 外部预览条目的中文角色标签、图标、渲染模式与样式类元信息。 */
export interface ExternalPreviewItemMeta {
  readonly label: string;
  readonly renderMode: ExternalPreviewRenderMode;
  readonly tone: ExternalPreviewTone;
  readonly icon: IconName | null;
  readonly cardClass: string;
  readonly badgeClass: string;
}

/** 顶部只读预览横幅操作状态判定输入。 */
export interface ExternalPreviewActionStateInput {
  readonly canWrite: boolean;
  readonly nodeConnected: boolean;
  readonly registerBusy: boolean;
  readonly hasRegisterHandler: boolean;
}

/** 顶部只读预览横幅操作状态判定结果。 */
export interface ExternalPreviewActionState {
  readonly showRegisterButton: boolean;
  readonly registerDisabled: boolean;
  readonly registerLabel: string;
  readonly readOnlyBadgeLabel: string | null;
}

/**
 * 将底层协议 `TimelineItemKind` 映射为规范可读的中文角色/事件标签与渲染策略，
 * 杜绝向界面裸露原始英文协议枚举。
 */
export function resolveExternalPreviewItemMeta(
  kind: TimelineItemKind | string,
): ExternalPreviewItemMeta {
  switch (kind) {
    case "user_prompt":
      return {
        label: "用户提问",
        renderMode: "markdown",
        tone: "user",
        icon: "pencil",
        cardClass: "tl-card ext-preview-card ext-preview-card-user",
        badgeClass: "ext-preview-badge ext-preview-badge-user",
      };
    case "assistant_message":
      return {
        label: "助手回复",
        renderMode: "markdown",
        tone: "assistant",
        icon: "sparkles",
        cardClass: "tl-card ext-preview-card ext-preview-card-assistant",
        badgeClass: "ext-preview-badge ext-preview-badge-assistant",
      };
    case "reasoning_block":
      return {
        label: "思考过程",
        renderMode: "markdown",
        tone: "reasoning",
        icon: "brain",
        cardClass: "tl-card ext-preview-card ext-preview-card-reasoning",
        badgeClass: "ext-preview-badge ext-preview-badge-reasoning",
      };
    case "tool_call":
      return {
        label: "工具调用",
        renderMode: "code",
        tone: "tool",
        icon: "terminal",
        cardClass: "tl-card ext-preview-card ext-preview-card-tool",
        badgeClass: "ext-preview-badge ext-preview-badge-tool",
      };
    case "file_diff":
      return {
        label: "文件变更",
        renderMode: "code",
        tone: "diff",
        icon: "file-diff",
        cardClass: "tl-card ext-preview-card ext-preview-card-code",
        badgeClass: "ext-preview-badge ext-preview-badge-code",
      };
    case "subagent_delegation":
      return {
        label: "子代理委派",
        renderMode: "markdown",
        tone: "subagent",
        icon: "layers",
        cardClass: "tl-card ext-preview-card ext-preview-card-subagent",
        badgeClass: "ext-preview-badge ext-preview-badge-subagent",
      };
    case "approval_card":
      return {
        label: "权限审批",
        renderMode: "markdown",
        tone: "approval",
        icon: "shield-alert",
        cardClass: "tl-card ext-preview-card ext-preview-card-approval",
        badgeClass: "ext-preview-badge ext-preview-badge-approval",
      };
    case "plan_checklist":
      return {
        label: "任务清单",
        renderMode: "markdown",
        tone: "plan",
        icon: "list-todo",
        cardClass: "tl-card ext-preview-card ext-preview-card-plan",
        badgeClass: "ext-preview-badge ext-preview-badge-plan",
      };
    case "elicitation_card":
      return {
        label: "结构化提问",
        renderMode: "markdown",
        tone: "elicitation",
        icon: "message-circle-question",
        cardClass: "tl-card ext-preview-card ext-preview-card-elicitation",
        badgeClass: "ext-preview-badge ext-preview-badge-elicitation",
      };
    case "diagnostic_notice":
      return {
        label: "诊断提示",
        renderMode: "code",
        tone: "meta",
        icon: "alert-triangle",
        cardClass: "tl-card ext-preview-card ext-preview-card-meta",
        badgeClass: "ext-preview-badge ext-preview-badge-meta",
      };
    case "turn_usage":
      return {
        label: "轮次用量",
        renderMode: "code",
        tone: "meta",
        icon: "activity",
        cardClass: "tl-card ext-preview-card ext-preview-card-meta",
        badgeClass: "ext-preview-badge ext-preview-badge-meta",
      };
    case "unknown":
    default:
      return {
        label: "协议事件",
        renderMode: "code",
        tone: "meta",
        icon: "info",
        cardClass: "tl-card ext-preview-card ext-preview-card-meta",
        badgeClass: "ext-preview-badge ext-preview-badge-meta",
      };
  }
}

/**
 * 解析外部只读预览横幅「登记并接管」按钮显隐、禁用态与只读状态提示。
 * 无写权限时自动隐藏「登记并接管」按钮；节点离线或提交中时保持禁用。
 */
export function resolveExternalPreviewActionState(
  input: ExternalPreviewActionStateInput,
): ExternalPreviewActionState {
  const showRegisterButton = input.canWrite && input.hasRegisterHandler;
  const registerDisabled =
    !input.canWrite || !input.nodeConnected || input.registerBusy;
  const registerLabel = input.registerBusy
    ? "登记接管中…"
    : !input.nodeConnected
      ? "节点离线"
      : "登记并接管";
  const readOnlyBadgeLabel = !input.canWrite
    ? "只读权限 · 不可接管"
    : !input.nodeConnected
      ? "节点离线"
      : null;

  return {
    showRegisterButton,
    registerDisabled,
    registerLabel,
    readOnlyBadgeLabel,
  };
}

/** 规范化外部原生会话所属驱动的展示名称。 */
export function formatExternalPreviewDriverLabel(harnessId: string): string {
  const normalized = harnessId.trim().toLowerCase();
  switch (normalized) {
    case "codex":
      return "Codex";
    case "agy":
      return "AGY";
    case "pi":
      return "Pi";
    case "claude":
      return "Claude";
    default: {
      const trimmed = harnessId.trim();
      return trimmed.length > 0 ? trimmed : "外部驱动";
    }
  }
}
