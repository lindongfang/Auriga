import { buildTimelineDisplayEntries, isRunningOrErrorTimelineItem, type ChatDisplayMode, type TimelineDisplayEntry } from "../../../code/density";
import type { Message, Timeline } from "../../models";

export function display(items: readonly Message[], mode: ChatDisplayMode, gates: Timeline["index"]["gates"]) {
  // 索引已按祖先链汇总待办，单条正文更新无需遍历子代理历史。
  const entries = buildTimelineDisplayEntries(items, mode, { pendingGates: gates });
  return entries.flatMap<TimelineDisplayEntry>(entry => entry.kind === "item" && entry.item.kind === "turn_usage" ? [] : entry.kind === "readonly_tool_group" &&
    (mode === "expanded" || entry.items.some(isRunningOrErrorTimelineItem))
    ? entry.items.map(item => ({ kind: "item" as const, key: item.itemKey, item }))
    : [entry]);
}
