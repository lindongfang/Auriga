import { describe, expect, it } from "vitest";
import {
  TimelineIndex, applyHistoryPage, applyStreamDelta, applySubagentsList, collectSessionTreePendingGates,
  createEmptySessionTimeline, type CursorStreamFrame, type SessionHistoryPageResult,
  type SessionSubagentsListResult, type TimelineDelta, type TimelineGenerationToken,
  type TimelineHistoryItem, type TimelineNotice,
} from "@auriga/contract-client";

const gen = "g1" as TimelineGenerationToken;
const next = "g2" as TimelineGenerationToken;
const make = () => new TimelineIndex("A", "1", gen);
function frame(seq: number, key: string, patch: Partial<TimelineDelta> = {}, anchor = seq): CursorStreamFrame<TimelineDelta> {
  return {
    streamId: "1", stamp: { generation: gen, eventSeq: seq, anchorSeq: anchor }, coalesced: false, mergeMode: "append",
    delta: { itemKey: key, kind: "assistant_message", textDelta: "x", turnIndex: 1, isComplete: false, ...patch },
  };
}
function history(seq: number, key: string, patch: Partial<TimelineHistoryItem> = {}, anchor = seq): TimelineHistoryItem {
  return { stamp: frame(seq, key, {}, anchor).stamp, itemKey: key, kind: "assistant_message", text: "history",
    mergeMode: "append", turnIndex: 1, isComplete: true, ...patch };
}
function page(items: TimelineHistoryItem[], scope: string | null = null): SessionHistoryPageResult {
  return { sessionId: "1", generation: gen, items, nextCursorTurn: 2, subagentSessionId: scope,
    firstTurnComplete: true, lastTurnComplete: true, boundarySeq: items.at(-1)?.stamp.eventSeq ?? 0,
    persistedWatermarkSeq: items.at(-1)?.stamp.eventSeq ?? 0, hasWriteGap: false };
}
function approval(status: "approved" | "pending") {
  return { kind: "approval_card" as const, approvalCard: { approvalId: "p", status, options: [], toolCallId: "tc",
    selectedOptionId: null, toolName: "read" } };
}
function ask(status: "pending" | "submitted" | "cancelled") {
  return { kind: "elicitation_card" as const, elicitationCard: {
    elicitationId: "q", status, allowCustomInput: true, mode: "form" as const, submittedAnswer: null,
    questions: ["1","2"].map(id => ({ id, shortStem: id, prompt: id, multiSelect: false, options: [] })),
  } };
}

function replay() {
  const index = make();
  let state = createEmptySessionTimeline("A", "1", gen);
  function check() {
    expect(index.snapshot()).toEqual(state);
    expect(index.gates).toEqual(collectSessionTreePendingGates(state));
    for (const scope of [null, ...Object.keys(state.subagentTimelines)]) {
      const rows = scope === null ? state.mainItems : state.subagentTimelines[scope]!.items;
      expect(index.range(scope, 0, 100)).toEqual({ version: index.version, total: rows.length, items: rows });
      for (const row of rows) expect(index.read(scope, row.itemKey, row.anchorSeq)).toEqual({ version: index.version, item: row });
    }
  }
  index.subscribe(({ version }) => {
    expect(version).toBe(index.version);
    check();
  });
  return {
    index,
    stream(value: CursorStreamFrame<TimelineDelta>) {
      state = applyStreamDelta(state, value);
      index.apply(value);
      check();
    },
    history(value: SessionHistoryPageResult) {
      state = applyHistoryPage(state, value);
      expect(index.complete(index.begin({ kind: "history", scope: value.subagentSessionId ?? null }), value)).toBe(true);
      check();
    },
    parent(parent: string, child = "grand") {
      const result: SessionSubagentsListResult = { sessionId: "1", generation: gen, subagents: [{
        delegationId: child, subagentSessionId: child, parentSessionId: parent, parentAnchorSeq: 1,
        parentTurnIndex: 1, title: child, status: "running", hasHistory: true,
      }] };
      state = applySubagentsList(state, result);
      index.complete(index.begin({ kind: "subagents" }), result);
      check();
    },
  };
}

describe("TimelineIndex", () => {
  it("CTI-001 历史重叠、同锚点、变更轮次与结构化字段逐步等价", () => {
    const r = replay();
    const tokens = { inputTokens: 1, outputTokens: 1, totalTokens: 2, reasoningOutputTokens: 0,
      cacheWriteInputTokens: 0, cachedInputTokens: 0 };
    const fields = { fileDiff: { files: [], itemId: "d", totalRawBytes: 0 }, turnUsage: { last: tokens, total: tokens },
      planChecklist: { title: "steps", items: [] }, diagnosticNotice: { noticeId: "n", kind: "unknown" as const, summary: "s" },
      promptStatus: "cancelled_queued" as const };
    r.history(page([history(10, "x", { ...fields, compactedAtMs: 4, createdAtMs: 1, payloadRawBytes: 8 }, 9)]));
    r.history({ ...page([history(1, "a"), history(9, "x")]), hasWriteGap: true });
    r.history(page([history(5, "b")]));
    r.stream(frame(12, "x", {}, 9));
    r.history(page([history(11, "x", {}, 9)]));
    r.stream(frame(12, "x", {}, 9));
    expect(r.index.read(null, "x").item?.text).toBe("historyx");
    r.stream({ ...frame(13, "x", { textDelta: null, fileDiff: null, turnUsage: null, diagnosticNotice: null,
      planChecklist: null }, 9), mergeMode: "replace" });
    expect(r.index.read(null, "x").item?.diagnosticNotice).toEqual(fields.diagnosticNotice);
    r.stream({ ...frame(14, "x", { textDelta: "" }, 9), mergeMode: "replace" });
    expect(r.index.read(null, "x").item?.text).toBe("");
    r.stream(frame(15, "z", { turnIndex: 2 }, 5));
    r.stream(frame(16, "c", {}, 5));
    r.stream(frame(17, "aa", {}, 5));
    r.stream(frame(18, "b", { turnIndex: 3 }, 5));
    r.parent("parent");
    r.stream(frame(19, "tail"));
  });

  it("CTI-001 同域复用条目键时，两锚独立追加、通知并保持原快照", () => {
    for (const scope of [null, "child"]) {
      const index = make();
      index.complete(index.begin({ kind: "history", scope }),
        page([history(3, "shared"), history(5, "shared")], scope));
      const old = index.range(scope, 0, 2);
      const changes: TimelineNotice[] = [];
      index.subscribe(notice => changes.push(notice));
      for (const [seq, anchor] of [[6, 3], [7, 5], [8, 5], [8, 5]] as const)
        index.apply(frame(seq, "shared", { subagentSessionId: scope }, anchor));
      expect(index.range(scope, 0, 2).items.map(i => [i.anchorSeq, i.text]))
        .toEqual([[3, "historyx"], [5, "historyxx"]]);
      expect(index.read(scope, "shared", 3).item?.text).toBe("historyx");
      expect(index.read(scope, "shared", 5).item?.text).toBe("historyxx");
      expect(index.read(scope, "shared").item).toBeUndefined();
      expect(changes.slice(1).map(n => n.kind === "update" && [n.index, n.anchorSeq]))
        .toEqual([[0, 3], [1, 5], [1, 5]]);
      expect(old.items.map(i => i.text)).toEqual(["history", "history"]);
    }
  });

  it("CTI-002 作用域、请求、换代与旧帧隔离", () => {
    const index = make();
    const b = new TimelineIndex("B", "1", gen);
    const other = new TimelineIndex("A", "2", gen);
    for (const scope of [null, "child", "sibling"]) {
      index.apply(frame(1, "x", { subagentSessionId: scope, textDelta: scope ?? "root" }));
      b.apply(frame(1, "x", { subagentSessionId: scope, textDelta: "B" }));
      other.apply({ ...frame(1, "x", { subagentSessionId: scope, textDelta: "other" }), streamId: "2" });
      expect(index.read(scope, "x").item?.text).toBe(scope ?? "root");
      expect(b.read(scope, "x").item?.text).toBe("B");
      expect(other.read(scope, "x").item?.text).toBe("other");
    }
    const request = () => index.begin({ kind: "history", scope: null });
    const first = request(), second = request(), cancelled = request();
    cancelled.cancel();
    expect(index.complete(cancelled, page([]))).toBe(false);
    expect(b.complete(first, page([]))).toBe(false);
    expect(index.complete(second, page([history(3, "c")]))).toBe(true);
    expect(index.complete(first, page([history(2, "b")]))).toBe(true);
    expect(index.complete(first, page([]))).toBe(false);
    const child = () => index.begin({ kind: "history", scope: "child" });
    index.complete(child(), page([history(99, "y")], "child"));
    expect(index.snapshot().lastEventSeq).toBe(3);
    const old = [request(), child(), index.begin({ kind: "subagents" })];
    index.apply(frame(4, "pending", approval("pending")));
    index.reset(next);
    expect(index.snapshot()).toEqual(createEmptySessionTimeline("A", "1", next));
    expect(index.gates.pendingApprovals).toHaveLength(0);
    index.apply({ ...frame(1, "x"), stamp: { generation: next, eventSeq: 1, anchorSeq: 1 } });
    const version = index.version;
    index.apply(frame(200, "x"));
    index.apply({ ...frame(5, "x"), streamId: "2" });
    expect(index.complete(old[0]!, page([]))).toBe(false);
    expect(index.complete(old[1]!, page([], "child"))).toBe(false);
    expect(index.complete(old[2]!, { sessionId: "1", generation: gen, subagents: [] })).toBe(false);
    expect(index.complete(request(), page([]))).toBe(false);
    expect(index.version).toBe(version);
    expect(index.read(null, "x").item?.text).toBe("x");
  });

  it("CTI-003 嵌套审批、提问、换父与终态同版本可读", () => {
    const r = replay();
    r.parent("left");
    r.stream(frame(1, "p", approval("pending")));
    const card = frame(2, "p", { ...approval("pending"), subagentSessionId: "grand" });
    r.stream(card);
    r.stream(card);
    r.stream(frame(3, "q", { ...ask("pending"), subagentSessionId: "grand" }));
    r.parent("right");
    expect(r.index.gates.pendingApprovalCountBySubagent).toEqual({ grand: 1, right: 1 });
    r.parent("grand", "right");
    r.stream(frame(4, "p", { ...approval("approved"), subagentSessionId: "grand" }, 2));
    r.stream(frame(5, "q", { ...ask("submitted"), subagentSessionId: "grand" }, 3));
    r.stream(frame(6, "q", { ...ask("cancelled"), subagentSessionId: "grand" }, 3));
    r.history(page([history(2, "p", approval("pending")), history(3, "q", ask("pending"))], "grand"));
    expect(r.index.gates.pendingApprovals).toHaveLength(0);
    expect(r.index.gates.pendingElicitations).toHaveLength(0);
  });

  it("CTI-004 版本衔接、跳版重读、旧快照与释放", () => {
    const index = make();
    for (let i = 1; i <= 3; i++) index.apply(frame(i, String(i)));
    const old = index.range(null, 0, 3);
    const saved = structuredClone(old);
    const single = index.read(null, "2");
    const notices: TimelineNotice[] = [];
    let seen = 0;
    let recovered = old;
    const release = index.subscribe(n => {
      if (n.version === 5) return;
      if (seen && seen + 1 !== n.version) recovered = index.range(null, 0, 3);
      seen = n.version;
    });
    const stop = index.subscribe(n => notices.push(n));
    index.apply(frame(4, "2", {}, 2));
    expect(notices.at(-1)).toEqual({ version: 4, kind: "update", key: "2", anchorSeq: 2, scope: null, index: 1 });
    expect(index.read(null, "1").item).toBe(old.items[0]);
    index.apply(frame(5, "tail"));
    index.apply(frame(6, "mid", {}, 2));
    expect(notices.at(-1)?.kind).toBe("insert");
    expect(recovered).toEqual(index.range(null, 0, 3));
    index.complete(index.begin({ kind: "history", scope: null }), page([history(0, "before")]));
    release(); release();
    index.apply(frame(7, "2", {}, 2));
    index.reset(next);
    expect(seen).toBe(7);
    expect(notices.map(n => n.version)).toEqual([3,4,5,6,7,8,9]);
    expect(single.item).toEqual(saved.items[1]);
    expect(old).toEqual(saved);
    stop();
  });

  it.each([100, 1000, 10000])("CTI-005 普通更新与顺序追加的结构成本 %i", (n) => {
    const index = make();
    const request = () => index.begin({ kind: "history", scope: null });
    index.complete(request(), page(Array.from({ length: n }, (_, i) => history(i, String(i)))));
    index.apply(frame(n, "p", { ...approval("pending"), subagentSessionId: "child" }));
    const baseline = index.metrics;
    for (const i of [0, n / 2, n - 1]) {
      index.apply(frame(n + 1, String(i), {}, i));
      index.apply({ ...frame(n + 2, String(i), {}, i), mergeMode: "replace" });
      expect(index.read(null, String(i)).item?.text).toBe("x");
    }
    index.apply(frame(n + 3, "end"));
    expect(index.metrics).toEqual({ ...baseline, changedRows: baseline.changedRows + 7 });
    index.apply(frame(n + 4, "early", {}, 2));
    expect(index.metrics.shifted).toBeGreaterThan(0);
    index.apply(frame(n + 5, "p", { ...approval("approved"), subagentSessionId: "child" }, n));
    expect(index.metrics.gatePasses).toBeGreaterThan(baseline.gatePasses);
    index.apply(frame(n + 6, "early", { turnIndex: 0 }, 2));
    index.apply(frame(n + 7, "tail"));
    expect(index.metrics.fullSorts).toBe(1);
    index.complete(request(), page([]));
    expect(index.metrics.fullReads).toBeGreaterThan(baseline.fullReads);
    expect(index.metrics.rebuilds).toBeGreaterThan(baseline.rebuilds);
  });

  it("CTI-R1-01 修改轮次未打乱顺序或已恢复时保留追加快路径", () => {
    const index = make();
    const changes: TimelineNotice[] = [];
    const release = index.subscribe(change => changes.push(change));
    index.apply(frame(1, "x"));
    index.apply(frame(2, "y"));
    index.apply(frame(3, "x", { turnIndex: 2 }, 1));
    index.apply(frame(4, "tail", { turnIndex: 2 }));
    expect(changes.at(-1)?.kind).toBe("insert");
    index.apply(frame(5, "z", {}, 2));
    index.apply(frame(6, "y", { turnIndex: 3 }, 2));
    index.apply(frame(7, "z", { turnIndex: 4 }, 2));
    index.apply(frame(8, "last"));
    expect(changes.at(-1)?.kind).toBe("insert");
    expect(index.metrics).toMatchObject({ fullSorts: 0, rebuilds: 0 });
    release();
  });

  it("拒绝重入写入，单个订阅失败不饿死其他读取方", () => {
    const index = make();
    const versions: number[] = [];
    expect(() => index.subscribe(() => index.apply(frame(1, "bad")))).toThrow(/重入/);
    const release = index.subscribe(({ version }) => {
      if (version) throw Error("reader failed");
    });
    const stop = index.subscribe(({ version }) => versions.push(version));
    expect(() => index.apply(frame(2, "ok"))).toThrow(AggregateError);
    release();
    index.apply(frame(3, "ok", {}, 2));
    expect(index.read(null, "ok").item?.text).toBe("xx");
    expect(versions).toEqual([0, 1, 2]);
    stop();
  });
});
