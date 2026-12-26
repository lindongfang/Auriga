import { rowKey } from "../../shared/row";
import { shallowReactive } from "vue";
import type { Timeline, Message } from "../../models";

export function projectStage(index: Timeline["index"], inspect?: string) {
  const view = shallowReactive({
    agents: index.delegations, plan: null as Message["planChecklist"], currentPlanKey: null as string | null,
    get currentPlan(): Message["planChecklist"] { return this.currentPlanKey === null ? null : this.plan; },
    diffs: [] as Message[], item: undefined as Message | undefined,
  });
  const entries = new Map<string, Message>();
  let latestTurn = -1;
  function update(item: Message) {
    if (item.turnIndex > latestTurn) {
      latestTurn = item.turnIndex;
      view.currentPlanKey = null;
    }
    if (inspect === rowKey(item)) view.item = item;
    if (!item.planChecklist && !item.fileDiff) return entries.delete(rowKey(item));
    entries.set(rowKey(item), item);
    return true;
  }
  const dispose = index.subscribe(change => {
    view.agents = index.delegations;
    if (change.kind === "reset") {
      entries.clear();
      latestTurn = -1;
      view.item = undefined;
      const count = index.range(null, 0, 0).total;
      for (let i = 0; i < count; i += 128) index.range(null, i, 128).items.forEach(update);
    } else {
      if (change.scope !== null) return;
      const item = index.read(null, change.key, change.anchorSeq).item;
      if (!item || !update(item)) return;
    }
    const ordered = [...entries.values()].sort((a, b) =>
      (index.position(null, a.itemKey, a.anchorSeq) ?? 0) - (index.position(null, b.itemKey, b.anchorSeq) ?? 0));
    const latestPlan = ordered.findLast(item => item.planChecklist);
    view.plan = latestPlan?.planChecklist ?? null;
    view.currentPlanKey = latestPlan?.turnIndex === latestTurn
      ? JSON.stringify([index.generation, latestTurn, rowKey(latestPlan)]) : null;
    view.diffs = ordered.filter(item => item.fileDiff);
  });
  return { view, dispose };
}
