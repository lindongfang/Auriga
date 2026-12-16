import type {
  CursorStreamFrame, SessionHistoryPageResult, SessionSubagentsListResult,
  TimelineDelta, TimelineGenerationToken,
} from "./generated/contract.js";
import type { RecoverLaggedStreamResult } from "./recovery.js";
import {
  applyInitialHistory, applyHistoryPage, applySubagentsList, collectSessionTreePendingGates,
  compareProjectedItems, createEmptySessionTimeline, mergeProjectedItem,
  type ProjectedTimelineItem as Row, type SessionTimelineState, type SessionTreePendingGates,
  type SubagentTimelineState,
} from "./timeline.js";

type Scope = string | null;
type Frame = CursorStreamFrame<TimelineDelta>;
type Change =
  | { readonly kind: "reset" }
  | { readonly kind: "update" | "insert"; readonly scope: Scope; readonly key: string; readonly anchorSeq: number; readonly index: number };
export type TimelineNotice = Change & { readonly version: number };
type Reader = (notice: TimelineNotice) => void;

function counters() {
  return { fullReads: 0, rebuilds: 0, fullSorts: 0, shifted: 0, gatePasses: 0, changedRows: 0, notifications: 0 };
}
type Costs = ReturnType<typeof counters>;

function relevant(row: Row) {
  return row.kind === "approval_card" || row.kind === "elicitation_card" || row.kind === "subagent_delegation";
}

function identity(key: string, anchor: number) { return String(anchor) + ":" + key; }

/** 位置表只在内部可变。范围读取返回独立数组，已有条目始终替换引用。 */
class OrderedRows {
  private readonly uniqueAnchors = new Map<string, number | null>();
  private readonly positions = new Map<string, number>();
  private readonly gateKeys = new Set<string>();
  private readonly rows: Row[];
  private inversions = 0;

  constructor(items: readonly Row[] = []) {
    this.rows = items.slice();
    this.rows.forEach((row, i) => {
      this.inversions += this.invertedAt(i);
      const id = this.record(row);
      this.positions.set(id, i);
      if (relevant(row)) this.gateKeys.add(id);
    });
  }

  get size() { return this.rows.length; }
  // 没有锚点的兼容查询只接受唯一命中，拒绝猜测同键的执行。
  private record(row: Row) {
    const prior = this.uniqueAnchors.get(row.itemKey);
    this.uniqueAnchors.set(row.itemKey, prior === undefined || prior === row.anchorSeq ? row.anchorSeq : null);
    return identity(row.itemKey, row.anchorSeq);
  }

  position(key: string, anchorSeq?: number) {
    const anchor = anchorSeq ?? this.uniqueAnchors.get(key);
    return anchor == null ? undefined : this.positions.get(identity(key, anchor));
  }

  private invertedAt(right: number) {
    const a = this.rows[right - 1];
    const b = this.rows[right];
    return a && b && compareProjectedItems(a, b) > 0 ? 1 : 0;
  }

  read(key: string, anchorSeq?: number) {
    const index = this.position(key, anchorSeq);
    return index === undefined ? undefined : this.rows[index];
  }

  range(start: number, count: number): readonly Row[] {
    return this.rows.slice(start, start + count);
  }

  gateRows(): readonly Row[] {
    return Array.from(this.gateKeys, key => this.positions.get(key)!)
      .sort((a, b) => a - b).map(index => this.rows[index]!);
  }

  merge(frame: Frame, costs: Costs) {
    const key = frame.delta.itemKey;
    const { anchorSeq } = frame.stamp;
    const id = identity(key, anchorSeq);
    const index = this.positions.get(id);
    const previous = index === undefined ? undefined : this.rows[index];
    const row = mergeProjectedItem(previous, frame);
    if (row === previous) return;
    costs.changedRows++;
    const gatesChanged = this.gateKeys.delete(id) || relevant(row);
    if (relevant(row)) this.gateKeys.add(id);
    const scope = frame.delta.subagentSessionId ?? null;
    if (index !== undefined) {
      if (previous?.turnIndex === row.turnIndex) {
        this.rows[index] = row;
      } else {
        this.inversions -= this.invertedAt(index) + this.invertedAt(index + 1);
        this.rows[index] = row;
        this.inversions += this.invertedAt(index) + this.invertedAt(index + 1);
      }
      return { change: { kind: "update", scope, key, anchorSeq, index } as const, gatesChanged };
    }

    this.record(row);
    // 旧投影会原地修改轮次，直到出现新键才恢复排序。
    if (this.inversions > 0) {
      this.rows.push(row);
      this.rows.sort(compareProjectedItems);
      this.rows.forEach((item, i) => this.positions.set(identity(item.itemKey, item.anchorSeq), i));
      this.inversions = 0;
      costs.fullSorts++;
      costs.rebuilds++;
      return { change: { kind: "reset" } as const, gatesChanged: gatesChanged || this.gateKeys.size > 0 };
    }
    let at = this.rows.length;
    const tail = this.rows.at(-1);
    if (!tail || compareProjectedItems(tail, row) < 0) {
      this.rows.push(row);
    } else {
      let low = 0;
      while (low < at) {
        const mid = Math.floor((low + at) / 2);
        if (compareProjectedItems(this.rows[mid]!, row) < 0) low = mid + 1;
        else at = mid;
      }
      this.rows.splice(at, 0, row);
      costs.shifted += this.rows.length - at - 1;
      for (let i = at + 1; i < this.rows.length; i++) {
        const shifted = this.rows[i]!;
        this.positions.set(identity(shifted.itemKey, shifted.anchorSeq), i);
      }
    }
    this.positions.set(id, at);
    return { change: { kind: "insert", scope, key, anchorSeq, index: at } as const, gatesChanged };
  }
}

type Ticket = { readonly cancel: () => void };
type Request = { readonly kind: "history"; readonly scope: Scope } | { readonly kind: "subagents" };

export class TimelineIndex {
  private base: SessionTimelineState;
  private readonly lists = new Map<Scope, OrderedRows>();
  private requests = new WeakMap<Ticket, Request>();
  private readonly readers = new Set<Reader>();
  private revision = 0;
  private publishing = false;
  private costs = counters();
  private pending: SessionTreePendingGates;
  private delegates: readonly NonNullable<Row["delegation"]>[] = [];

  constructor(nodeId: string, sessionId: string, generation: TimelineGenerationToken | null = null) {
    this.base = createEmptySessionTimeline(nodeId, sessionId, generation);
    this.pending = collectSessionTreePendingGates(this.base);
  }

  get version() { return this.revision; }
  get generation() { return this.base.generation; }
  get gates() { return this.pending; }
  get delegations() { return this.delegates; }
  position(scope: Scope, key: string, anchorSeq?: number) { return this.lists.get(scope)?.position(key, anchorSeq); }
  get metrics() { return { ...this.costs }; }

  read(scope: Scope, key: string, anchorSeq?: number) {
    return { version: this.version, item: this.lists.get(scope)?.read(key, anchorSeq) };
  }

  range(scope: Scope, start: number, count: number) {
    if (!Number.isSafeInteger(start) || !Number.isSafeInteger(count) || start < 0 || count < 0) {
      throw new RangeError("时间线范围无效");
    }
    const rows = this.lists.get(scope);
    return { version: this.version, total: rows?.size ?? 0, items: rows?.range(start, count) ?? [] };
  }

  /** 仅用于恢复、持久化水位对照和完整读回；逐行渲染使用 read 或 range。 */
  snapshot(): SessionTimelineState {
    this.costs.fullReads++;
    const state = this.materialize(false);
    return { ...state, subagentTimelines: { ...state.subagentTimelines } };
  }

  private materialize(onlyGates: boolean): SessionTimelineState {
    const rows = (list: OrderedRows) => onlyGates ? list.gateRows() : list.range(0, list.size);
    const main = this.lists.get(null);
    const subs: Record<string, SubagentTimelineState> = Object.create(null);
    for (const [scope, list] of this.lists) {
      if (scope === null) continue;
      const metadata = Object.hasOwn(this.base.subagentTimelines, scope) ? this.base.subagentTimelines[scope] : undefined;
      subs[scope] = {
        subagentSessionId: scope, nextCursorTurn: null, hasLoadedHistory: false,
        hasWriteGap: false, ...metadata, items: rows(list),
      };
    }
    return { ...this.base, mainItems: main ? rows(main) : [], subagentTimelines: subs };
  }

  subscribe(reader: Reader): () => void {
    this.assertWritable();
    const notify: Reader = (notice) => reader(notice);
    this.readers.add(notify);
    this.publishing = true;
    try {
      notify({ kind: "reset", version: this.version });
    } catch (error) {
      this.readers.delete(notify);
      throw error;
    } finally {
      this.publishing = false;
    }
    return () => { this.readers.delete(notify); };
  }

  private assertWritable() {
    if (this.publishing) throw new Error("时间线通知期间不能重入写入或订阅");
  }

  private publish(change: Change) {
    const notice = { ...change, version: ++this.revision };
    this.publishing = true;
    const errors: unknown[] = [];
    try {
      for (const reader of this.readers) {
        this.costs.notifications++;
        try { reader(notice); } catch (error) { errors.push(error); }
      }
    } finally {
      this.publishing = false;
    }
    if (errors.length) throw new AggregateError(errors, "时间线已更新，订阅读取失败");
  }

  private refreshGates() {
    this.costs.gatePasses++;
    const state = this.materialize(true);
    this.pending = collectSessionTreePendingGates(state);
    const entries: NonNullable<Row["delegation"]>[] = [];
    const collect = (item: Row) => {
      if (item.kind === "subagent_delegation" && item.delegation) entries.push(item.delegation);
    };
    state.mainItems.forEach(collect);
    for (const child of Object.values(state.subagentTimelines)) child.items.forEach(collect);
    this.delegates = entries;
  }

  apply(frame: Frame) {
    this.assertWritable();
    const { generation, sessionId, lastEventSeq } = this.base;
    if (frame.streamId !== sessionId || (generation !== null && generation !== frame.stamp.generation)) return;
    const scope = frame.delta.subagentSessionId ?? null;
    let list = this.lists.get(scope);
    if (!list) {
      list = new OrderedRows();
      this.lists.set(scope, list);
    }
    const result = list.merge(frame, this.costs);
    const nextSeq = Math.max(lastEventSeq, frame.stamp.eventSeq);
    if (!result && lastEventSeq === nextSeq) return;
    this.base = { ...this.base, generation: frame.stamp.generation, lastEventSeq: nextSeq };
    if (result?.gatesChanged) this.refreshGates();
    this.publish(result?.change ?? { kind: "reset" });
  }

  begin(request: Request): Ticket {
    const ticket: Ticket = { cancel: () => { this.requests.delete(ticket); } };
    this.requests.set(ticket, { ...request });
    return ticket;
  }

  /** 只有完整首屏提交可以初始化主游标。读到写缺口的投影仅供查阅。 */
  initialize(pages: readonly SessionHistoryPageResult[], side: SessionSubagentsListResult) {
    this.assertWritable();
    const first = pages[0];
    if (!first || first.sessionId !== this.base.sessionId || side.sessionId !== first.sessionId ||
        (side.generation ?? null) !== (first.generation ?? null) ||
        (this.generation !== null && first.generation !== this.generation)) return false;
    const next = first.hasWriteGap
      ? applyHistoryPage(this.snapshot(), first, { historicalOnly: true })
      : applyInitialHistory(this.snapshot(), pages);
    if (!next) return false;
    this.requests = new WeakMap();
    this.replace(applySubagentsList(next, side));
    return true;
  }

  /** 恢复协调器已验证页链和范围。主子域全部暂存完成后仅发布一次。 */
  recover(result: Extract<RecoverLaggedStreamResult, { outcome: "recovered" }>, expanded: readonly string[]) {
    this.assertWritable();
    const { generation, resumeEventSeq, subagentIndexResult: side } = result;
    if (result.hasWriteGap || (this.generation !== null && generation !== this.generation) ||
        !Number.isSafeInteger(resumeEventSeq) || resumeEventSeq < this.base.lastEventSeq ||
        (!!expanded.length !== !!side) ||
        (side && (side.sessionId !== this.base.sessionId || side.generation !== generation))) return false;
    const groups = new Map<Scope, SessionHistoryPageResult[]>([ [null, []] ]);
    for (const id of expanded) groups.set(id, []);
    for (const page of [...result.pagesChronological, ...result.subagentPages]) {
      const scope = page.subagentSessionId ?? null;
      const group = groups.get(scope);
      if (!group || page.generation !== generation || page.sessionId !== this.base.sessionId ||
          page.hasWriteGap || page.boundarySeq !== resumeEventSeq) return false;
      group.push(page);
    }
    let next = this.snapshot();
    for (const [scope, pages] of groups) {
      const first = pages[0];
      if (!first) return false;
      const items = pages.flatMap(p => p.items);
      // 不能用旧快照覆盖当前待决卡的终态或把它当作已恢复。
      for (const item of items) {
        const row = this.lists.get(scope)?.read(item.itemKey, item.stamp.anchorSeq);
        if (row && item.stamp.eventSeq < row.lastItemEventSeq) return false;
      }
      next = applyHistoryPage(next, { ...first, items }, { updateCursorTurn: false, historicalOnly: true });
    }
    if (side) next = applySubagentsList(next, side);
    const subagentTimelines = { ...next.subagentTimelines };
    for (const [id, sub] of Object.entries(subagentTimelines)) {
      if (!groups.has(id)) subagentTimelines[id] = {
        ...sub, hasLoadedHistory: false, nextCursorTurn: null, nextContinuation: null,
      };
    }
    this.requests = new WeakMap();
    this.replace({ ...next, subagentTimelines, generation, lastEventSeq: resumeEventSeq });
    return true;
  }

  complete(ticket: Ticket, page: SessionHistoryPageResult | SessionSubagentsListResult, updateCursorTurn = true,
    historicalOnly = false) {
    this.assertWritable();
    const request = this.requests.get(ticket);
    if (!request) return false;
    this.requests.delete(ticket);
    if (page.sessionId !== this.base.sessionId ||
        (this.base.generation !== null && page.generation != null && page.generation !== this.base.generation)) return false;
    if ("items" in page) {
      if (request.kind !== "history" || request.scope !== (page.subagentSessionId ?? null)) return false;
      this.costs.fullReads++;
      this.replace(applyHistoryPage(this.materialize(false), page, { updateCursorTurn, historicalOnly }));
    } else {
      if (request.kind !== "subagents") return false;
      this.replace(applySubagentsList(this.snapshot(), page));
    }
    return true;
  }

  reset(generation: TimelineGenerationToken) {
    this.assertWritable();
    this.requests = new WeakMap();
    this.replace(createEmptySessionTimeline(this.base.nodeId, this.base.sessionId, generation));
  }

  private replace(state: SessionTimelineState) {
    this.costs.rebuilds++;
    this.lists.clear();
    this.lists.set(null, new OrderedRows(state.mainItems));
    const metadata: Record<string, SubagentTimelineState> = Object.create(null);
    for (const [scope, sub] of Object.entries(state.subagentTimelines)) {
      this.lists.set(scope, new OrderedRows(sub.items));
      metadata[scope] = { ...sub, items: [] };
    }
    this.base = { ...state, mainItems: [], subagentTimelines: metadata };
    this.refreshGates();
    this.publish({ kind: "reset" });
  }
}
