import { shallowReactive } from "vue";
import type { Timeline, Message } from "../../models";

export function projectStage(index: Timeline["index"], inspect?: string, anchor?: number) {
  const view = shallowReactive({
    agents: index.delegations, plan: null as Message["planChecklist"], diffs: [] as Message[], item: undefined as Message | undefined,
  });
  const entries = new Map<string, Message>();
  function update(item: Message) {
    if (inspect === item.itemKey && (anchor === undefined || item.anchorSeq === anchor)) view.item = item;
    if (!item.planChecklist && !item.fileDiff) return entries.delete(item.itemKey);
    entries.set(item.itemKey, item);
    return true;
  }
  const dispose = index.subscribe(change => {
    view.agents = index.delegations;
    if (change.kind === "reset") {
      entries.clear();
      view.item = undefined;
      const count = index.range(null, 0, 0).total;
      for (let i = 0; i < count; i += 128) index.range(null, i, 128).items.forEach(update);
    } else {
      if (change.scope !== null) return;
      const item = anchor !== undefined && inspect === change.key
        ? index.read(null, change.key, anchor).item : index.read(null, change.key).item;
      if (!item || !update(item)) return;
    }
    const ordered = [...entries.values()].sort((a, b) =>
      (index.position(null, a.itemKey) ?? 0) - (index.position(null, b.itemKey) ?? 0));
    view.plan = ordered.findLast(item => item.planChecklist)?.planChecklist ?? null;
    view.diffs = ordered.filter(item => item.fileDiff);
  });
  return { view, dispose };
}
