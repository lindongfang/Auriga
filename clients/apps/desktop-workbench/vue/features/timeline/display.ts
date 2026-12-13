import { buildTimelineDisplayEntries, isRunningOrErrorTimelineItem, type ChatDisplayMode, type TimelineDisplayEntry } from "../../../code/density";
import type { Message, Timeline } from "../../models";

export function display(items: readonly Message[], mode: ChatDisplayMode, gates: Timeline["index"]["gates"],
  history: Timeline["history"]) {
  const entries = buildTimelineDisplayEntries(items, mode, {
    pendingGates: gates, subagentTimelines: history?.subagentTimelines,
  });
  return entries.flatMap<TimelineDisplayEntry>(entry => entry.kind === "readonly_tool_group" &&
    (mode === "expanded" || entry.items.some(isRunningOrErrorTimelineItem))
    ? entry.items.map(item => ({ kind: "item" as const, key: item.itemKey, item }))
    : [entry]);
}
