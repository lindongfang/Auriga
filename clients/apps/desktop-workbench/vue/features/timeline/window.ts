import { shallowReactive, shallowRef, type ShallowRef } from "vue";
import type { Timeline, Message } from "../../models";

export const WINDOW_SIZE = 80;
export interface Cell { key: string; item: ShallowRef<Message> }

export function bindWindow(index: Timeline["index"], schedule: (flush: () => void) => () => void,
  before: () => { bottom: boolean; key?: string | undefined }, after: () => void) {
  const state = shallowReactive({ cells: [] as Cell[], total: 0, start: 0, gates: index.gates,
    children: [] as Message[] });
  function refreshChildren() {
    const { pendingApprovals, pendingElicitations } = index.gates;
    const active: Message[] = [];
    for (const entry of [...pendingApprovals, ...pendingElicitations]) {
      const scope = entry.subagentSessionId;
      if (!scope) continue;
      const item = index.read(scope, entry.itemKey).item;
      if (item && ("approvalCard" in entry ? item.approvalCard === entry.approvalCard :
          item.elicitationCard === entry.elicitationCard)) active.push(item);
    }
    // 主时间线只附带子会话待办及最近一次终态，避免重复挂载整棵子树。
    const resolved = state.children.map(item => index.read(item.subagentSessionId, item.itemKey).item)
      .filter((item): item is Message => !!item && (item.approvalCard ?? item.elicitationCard)?.status !== "pending")
      .sort((a, b) => b.lastItemEventSeq - a.lastItemEventSeq)[0];
    state.children = resolved ? [...active, resolved] : active;
  }
  let version = -1;
  const pending = new Set<Cell>();
  let cancel: (() => void) | undefined;
  let disposed = false;

  function show(start: number) {
    state.total = index.range(null, 0, 0).total;
    state.start = Math.max(0, Math.min(start, state.total - WINDOW_SIZE));
    const previous = new Map(state.cells.map(cell => [cell.item.value.anchorSeq + ":" + cell.key, cell]));
    state.cells = index.range(null, state.start, WINDOW_SIZE).items.map(item => {
      const cell = previous.get(item.anchorSeq + ":" + item.itemKey) ?? { key: item.itemKey, item: shallowRef(item) };
      cell.item.value = item;
      return cell;
    });
    state.gates = index.gates;
  }

  function flush() {
    cancel = undefined;
    if (disposed) return;
    before();
    for (const cell of pending) {
      const item = index.read(null, cell.key, cell.item.value.anchorSeq).item;
      if (cell && item) cell.item.value = item;
    }
    pending.clear();
    after();
  }

  const stop = index.subscribe(change => {
    const gap = version + 1 !== change.version;
    if (version === -1 || state.gates !== index.gates) refreshChildren();
    version = change.version;
    state.gates = index.gates;
    if (!gap && change.kind !== "reset" && change.scope !== null) return;
    if (gap || change.kind !== "update") {
      const anchor = before();
      const position = anchor.key ? index.position(null, anchor.key) : undefined;
      const start = position === undefined ? state.start : Math.max(state.start, position - WINDOW_SIZE + 8);
      show(anchor.bottom || !state.cells.length ? Infinity : start);
      after();
      return;
    }
    const cell = state.cells[change.index - state.start];
    if (!cell) return;
    const item = index.read(null, change.key, cell.item.value.anchorSeq).item;
    if (item && (item.approvalCard || item.elicitationCard || item.isComplete)) {
      before();
      cell.item.value = item;
      after();
    } else {
      pending.add(cell);
      cancel ??= schedule(flush);
    }
  });

  return { state, show, dispose() {
    disposed = true;
    stop();
    cancel?.();
    pending.clear();
  } };
}
