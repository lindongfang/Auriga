import type { IconName } from "../ui/icon-paths.js";
import type { ChatDisplayMode } from "../../../code/density.js";
export * from "../../../code/density.js";

/** 展示密度选项元信息。 */
export interface ChatDisplayModeMeta {
  readonly id: ChatDisplayMode;
  readonly shortLabel: string;
  readonly label: string;
  readonly description: string;
  readonly icon: IconName;
}

/** 与封板原型一致的四档过程展示模式定义。 */
export const CHAT_DISPLAY_MODES: readonly ChatDisplayModeMeta[] = [
  {
    id: "expanded",
    shortLabel: "全展开",
    label: "全展开轨迹",
    description: "默认展开思考过程、只读检索组、任务清单、工具输出与子代理详情。",
    icon: "chevrons-up-down",
  },
  {
    id: "all",
    shortLabel: "标准",
    label: "显示全部",
    description: "默认视图：保留完整过程卡片，思考过程与连续只读检索默认折叠为单行摘要。",
    icon: "layers",
  },
  {
    id: "compact",
    shortLabel: "精简",
    label: "隐藏工具调用",
    description: "将连续思考与已完成常规工具收敛为「已执行 N 步工作流」折叠条。",
    icon: "chevrons-down-up",
  },
  {
    id: "zen",
    shortLabel: "专注 Zen",
    label: "专注对话模式",
    description: "隐藏中间过程与过渡消息；待审批、待提问、运行中与错误条目永不隐藏。",
    icon: "sparkles",
  },
] as const;

export function getChatDisplayModeMeta(mode: ChatDisplayMode): ChatDisplayModeMeta {
  return CHAT_DISPLAY_MODES.find((m) => m.id === mode) ?? CHAT_DISPLAY_MODES[1]!;
}
