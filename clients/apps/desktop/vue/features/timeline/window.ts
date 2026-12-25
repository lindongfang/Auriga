import { rowKey } from "../../shared/row";
import { shallowReactive, shallowRef, type ShallowRef } from "vue";
import type { Timeline, Message } from "../../models";

export const WINDOW_SIZE = 80;
export interface Cell { key: string; item: ShallowRef<Message> }

export function bindWindow(index: Timeline["index"], schedule: (flush: () => void) => () => void,
  before: () => { bottom: boolean; key?: string | undefined }, after: () => void, scope: string | null = null) {
  let limit = WINDOW_SIZE;
  const state = shallowReactive({ cells: [] as Cell[], total: 0, start: 0, gates: index.gates,
    children: [] as Message[] });
  function refreshChildren() {
    const { pendingApprovals, pendingElicitations } = index.gates;
    const active: Message[] = [];
    for (const entry of [...pendingApprovals, ...pendingElicitations]) {
      const scope = entry.subagentSessionId;
      if (!scope) continue;
      const item = index.read(scope, entry.itemKey, entry.anchorSeq).item;
      if (item && ("approvalCard" in entry ? item.approvalCard === entry.approvalCard :
          item.elicitationCard === entry.elicitationCard)) active.push(item);
    }
    // 主时间线只附带子会话待办及最近一次终态，避免重复挂载整棵子树。
    const resolved = state.children.map(item => index.read(item.subagentSessionId, item.itemKey, item.anchorSeq).item)
      .filter((item): item is Message => !!item && (item.approvalCard ?? item.elicitationCard)?.status !== "pending")
      .sort((a, b) => b.lastItemEventSeq - a.lastItemEventSeq)[0];
    state.children = resolved ? [...active, resolved] : active;
  }
  let version = -1;
  const pending = new Set<string>();
  let cancel: (() => void) | undefined;
  let disposed = false;

  function show(start: number) {
    state.total = index.range(scope, 0, 0).total;
    state.start = Math.max(0, Math.min(start, state.total - limit));
    const previous = new Map(state.cells.map(cell => [cell.key, cell]));
    state.cells = index.range(scope, state.start, limit).items.map(item => {
      const key = rowKey(item);
      const cell = previous.get(key) ?? { key, item: shallowRef(item) };
      cell.item.value = item;
      return cell;
    });
    state.gates = index.gates;
  }

  function flush() {
    cancel = undefined;
    if (disposed) return;
    before();
    for (const key of pending) {
      const cell = state.cells.find(c => c.key === key);
      if (!cell) continue;
      const row = cell.item.value;
      const item = index.read(scope, row.itemKey, row.anchorSeq).item;
      if (item) cell.item.value = item;
    }
    pending.clear();
    after();
  }

  const stop = index.subscribe(change => {
    const gap = version + 1 !== change.version;
    if (scope === null && (version === -1 || state.gates !== index.gates)) refreshChildren();
    version = change.version;
    state.gates = index.gates;
    if (!gap && change.kind !== "reset" && change.scope !== scope) return;
    if (gap || change.kind !== "update") {
      const anchor = before();
      const pinned = state.cells.find(cell => cell.key === anchor.key)?.item.value;
      const position = pinned ? index.position(scope, pinned.itemKey, pinned.anchorSeq) : undefined;
      const start = position === undefined ? state.start : Math.max(state.start, position - limit + 8);
      show(anchor.bottom || !state.cells.length ? Infinity : start);
      after();
      return;
    }
    const cell = state.cells[change.index - state.start];
    if (!cell) return;
    const item = index.read(scope, change.key, change.anchorSeq).item;
    if (item && (item.approvalCard || item.elicitationCard || item.isComplete)) {
      before();
      cell.item.value = item;
      after();
    } else {
      pending.add(cell.key);
      cancel ??= schedule(flush);
    }
  });

  function showEarlier() {
    limit += WINDOW_SIZE;
    show(Infinity);
  }

  return { state, show, showEarlier, dispose() {
    disposed = true;
    stop();
    cancel?.();
    pending.clear();
  } };
}
