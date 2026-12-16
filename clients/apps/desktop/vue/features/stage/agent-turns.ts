import type { Message, Timeline } from "../../models";

type Agent = {
  delegationId?: string | null;
  subagentSessionId?: string | null;
  parentAnchorSeq?: number | null;
};
type Listener = Parameters<Timeline["index"]["subscribe"]>[0];
type Entry = { seq: number; key: string; turn: number; id: string; scope: string };

function lowerBound(rows: readonly Entry[], matches: (entry: Entry) => boolean) {
  let start = 0;
  let end = rows.length;
  while (start < end) {
    const middle = Math.floor((start + end) / 2);
    if (matches(rows[middle]!)) end = middle;
    else start = middle + 1;
  }
  return start;
}

export function agentTurns(index: Timeline["index"]) {
  // 每个主域位置只保存标签需要的元数据，不持有消息或正文。
  const rows: Entry[] = [];
  const links = new Map<string, Entry[]>();
  let version = -1;

  // 同一子会话可被多次委派。保持时间线顺序，移除或改写末次委派后仍能命中前一次。
  function link(name: string, at: number, entry?: Entry) {
    const group = links.get(name) ?? [];
    if (entry && at === rows.length - 1) group.push(entry);
    else {
      const offset = lowerBound(group, row => index.position(null, row.key, row.seq)! >= at);
      if (entry) group.splice(offset, 0, entry);
      else group.splice(offset, 1);
    }
    if (group.length) links.set(name, group);
    else links.delete(name);
  }

  function record(row: Message, at: number, insert: boolean) {
    const old = insert ? undefined : rows[at];
    const turn = typeof row.turnIndex === "number" && row.turnIndex > 0 ? row.turnIndex : 1;
    const agent = row.kind === "subagent_delegation" ? row.delegation : null;
    const id = agent?.delegationId ?? "";
    const scope = agent?.subagentSessionId ?? "";
    if (old?.turn === turn && old.id === id && old.scope === scope) return false;
    if (old?.id) link("d:" + old.id, at);
    if (old?.scope) link("s:" + old.scope, at);
    const entry = { seq: row.anchorSeq, key: row.itemKey, turn, id, scope };
    if (!insert) rows[at] = entry;
    else if (at === rows.length) rows.push(entry);
    else rows.splice(at, 0, entry);
    if (id) link("d:" + id, at, entry);
    if (scope) link("s:" + scope, at, entry);
    return !!(id || scope || old?.id || old?.scope) || turn !== (old?.turn ?? rows[at - 1]?.turn ?? 1);
  }

  function update(change: Parameters<Listener>[0]) {
    const missed = version + 1 !== change.version;
    version = change.version;
    if (change.kind === "reset" || missed) {
      rows.length = 0;
      links.clear();
      for (let start = 0; ; start += 128) {
        const page = index.range(null, start, 128);
        for (const item of page.items) record(item, rows.length, true);
        if (rows.length >= page.total) break;
      }
      return true;
    }
    if (change.scope !== null) return false;
    const item = index.read(null, change.key, change.anchorSeq).item;
    return !!item && record(item, change.index, change.kind === "insert");
  }

  function turn(item: Agent) {
    const byId = item.delegationId && links.get("d:" + item.delegationId)?.at(-1);
    if (byId) return byId.turn;
    const byScope = item.subagentSessionId && links.get("s:" + item.subagentSessionId)?.at(-1);
    if (byScope) return byScope.turn;
    const parent = item.parentAnchorSeq;
    if (typeof parent !== "number" || Number.isNaN(parent)) return 1;
    const after = lowerBound(rows, row => row.seq > parent);
    return rows[after - 1]?.turn ?? 1;
  }
  return { update, turn };
}
