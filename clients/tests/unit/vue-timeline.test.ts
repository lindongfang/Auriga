import { expect, it } from "vitest";
import { TimelineIndex } from "@auriga/contract-client";
import { parseMarkdownDocument, streamingMarkdown } from "../../apps/desktop-workbench/markdown/parser";
import { bindWindow } from "../../apps/desktop-workbench/vue/features/timeline/window";
import { sessionActions } from "../../apps/desktop-workbench/vue/actions/management";
import { createFeed, windowStreams } from "../../apps/desktop-workbench/vue/actions/streams";
import { setup, row, second, side, tick } from "../support/session-bridge";

it("大型流式 Markdown 仅重解析未闭合的尾部，替换前缀后完整恢复", () => {
  const prefix = "**stable** paragraph 0123456789\n\n".repeat(4096);
  const sizes: number[] = [];
  const stream = streamingMarkdown(text => {
    sizes.push(text.length);
    return parseMarkdownDocument(text);
  });
  const initial = stream(prefix);
  expect(initial).toHaveLength(4096);
  sizes.length = 0;
  let tail = "";
  for (let i = 1; i <= 100; i++) {
    tail += "abcdefghij";
    const next = stream(prefix + tail);
    expect(next?.[4095]).toBe(initial?.[4095]);
    expect(sizes.at(-1)).toBe(tail.length);
  }
  expect(sizes.reduce((a, b) => a + b, 0)).toBe(50500);
  expect(stream("replacement")).toEqual(parseMarkdownDocument("replacement"));
});

it("VTLM-001 流式围栏、稳定块、危险链接和失败回退", () => {
  const input = "# Hello\r\n\r\nA|B\n---|---\na|b\n\n```ts\nlet x = 1;\n\nlet y = 2;\n```\n\n[x](javascript:bad) https://example.org";
  const ranges: string[] = [];
  const stream = streamingMarkdown(text => { ranges.push(text); return parseMarkdownDocument(text); });
  let first;
  for (let i = 0; i <= input.length; i++) {
    const text = input.slice(0, i);
    const blocks = stream(text);
    expect(blocks).toEqual(parseMarkdownDocument(text));
    if (i === 14) first = blocks?.[0];
    if (i > 14) expect(blocks?.[0]).toBe(first);
  }
  expect(ranges.at(-1)).not.toContain("Hello");
  expect(stream("changed")).toEqual(parseMarkdownDocument("changed"));
  expect(stream("")).toEqual([]);
  for (const sample of ["sh\ncurl https://example.org/#id # text", "css\ncolor: #abc", "python\nimport sys",
    "rust\nfn f() {}", "ts\nconst x = 2"]) {
    const raw = "```" + sample;
    expect(stream(raw)).toEqual(parseMarkdownDocument(raw));
  }
  const fallback = streamingMarkdown(() => { throw Error(); });
  expect(fallback("broken")).toBeNull();
  expect(stream("# ok")).toEqual(parseMarkdownDocument("# ok"));
});

const page = (start: number, end: number, gen = "g", cursor: number | null = null) => ({
  sessionId: "s", generation: gen, persistedWatermarkSeq: end, boundarySeq: end, firstTurnComplete: true, lastTurnComplete: true, nextCursorTurn: cursor, hasWriteGap: false,
  items: Array.from({ length: end - start + 1 }, (_, i) => {
    const n = start + i;
    return { itemKey: "key" + n, kind: "assistant_message", turnIndex: n, text: String(n),
      stamp: { generation: gen, eventSeq: n, anchorSeq: n } };
  }),
});
const delta = (n: number, key = 5, gen = "g", replace = false) => ({
  streamId: "s", stamp: { generation: gen, eventSeq: n, anchorSeq: key }, mergeMode: replace ? "replace" : "append",
  delta: { itemKey: "key" + key, kind: "assistant_message", turnIndex: key, isComplete: false, textDelta: "!" },
});

async function fixture() {
  const f = await setup(true);
  const streams = () => f.frames.filter(x => x.id === "R").map(x => x.frame)
    .filter(x => x.type === "subscribe" && x.target.kind === "cursor_stream");
  const send = (type: string, data: object, i = -1) => f.deliver({ type, subscriptionId: streams().at(i)!.subscriptionId, ...data });
  const first = async (n = 5, auto = true, start = 1) => {
    const item = { ...row, generation: "g", isRunning: auto };
    f.push([item, second]);
    const loading = f.actions.read(item);
    expect(streams()).toHaveLength(0);
    f.reply("session_history_page", page(start, n, "g", start));
    f.reply("session_subagents_list", side);
    await loading;
    return item;
  };
  return { ...f, streams, send, first };
}

it("VTLM-002 实际游标、旧分页、局部应用、后台隔离和停止", async () => {
  const f = await fixture();
  const item = await f.first(10, false);
  expect(f.streams()).toHaveLength(0);
  f.actions.toggle();
  expect(f.streams()[0]?.target.resumeCursor).toEqual({ generation: "g", lastEventSeq: 10 });
  const index = f.s.timeline!.index;
  for (const n of [10, 11, 11]) f.send("stream_delta", { frame: delta(n) });
  expect(index.read(null, "key5").item?.text).toBe("5!");
  const older = f.actions.read(item, true);
  f.reply("session_history_page", { ...page(0, 0), persistedWatermarkSeq: 99 });
  await older;
  f.send("stream_delta", { frame: delta(12, 5, "g", true) });
  expect(index.read(null, "key5").item?.text).toBe("!");
  f.actions.toggle();
  f.actions.toggle();
  expect(f.streams()[1]?.target.resumeCursor.lastEventSeq).toBe(12);
  void f.actions.read(second);
  f.send("stream_delta", { frame: delta(13) });
  expect(f.s.timeline!.index).not.toBe(index);
  await f.actions.read(item);
  expect(f.s.timeline!.index).toBe(index);
  expect(index.read(null, "key5").item?.text).toBe("!!");
  expect(f.streams()).toHaveLength(2);
  f.dispose();
});

it.each(["empty", "scope", "root", "fail"])("VTLM-002 首屏 %s", async kind => {
  const f = await fixture();
  const pending = f.actions.read({ ...row, isRunning: true });
  const empty = kind === "empty";
  f.reply("session_history_page", empty ? { ...page(1, 0), generation: null } :
    { ...page(1, 2), sessionId: kind === "root" ? "wrong" : "s", subagentSessionId: kind === "scope" ? "child" : null }, kind === "fail");
  f.reply("session_subagents_list", empty ? { sessionId: "s", generation: null, subagents: [] } : side);
  await pending;
  expect(f.streams()).toHaveLength(empty ? 1 : 0);
  if (empty) expect(f.streams()[0]?.target.resumeCursor).toBeNull();
  f.dispose();
});

it.each(["disconnect", "missing", "restricted", "deleted", "stop"])("VTLM-003 恢复意图 %s", async kind => {
  const f = await fixture();
  const pool = windowStreams();
  const sync = () => pool.sync(f.node(), f.directory.sessions("R", f.node().epoch));
  const feeds = sync()!;
  const { createFeed } = await import("../../apps/desktop-workbench/vue/actions/streams");
  const feed = createFeed("R", row, f.directory.sessions("R", f.node().epoch)!);
  feeds.set("s", feed);
  const start = feed.load(true);
  f.reply("session_history_page", page(1, 5));
  f.reply("session_subagents_list", side);
  await start;
  if (kind === "stop") feed.stop();
  if (kind === "deleted") { f.push([]); sync(); }
  if (kind === "restricted") pool.sync({ ...f.node(), status: "restricted" });
  f.fire("remote-node-state", { ...f.snapshot, status: "disconnected" });
  sync();
  expect(feed.model.history).toBeNull();
  f.fire("remote-node-state", { ...f.snapshot, connectionGeneration: 2 });
  sync();
  await tick();
  expect(f.commands().filter(c => c.command.action === "session_history_page")).toHaveLength(1);
  f.reply("session_list", { sessions: kind === "missing" ? [] : [row] });
  await tick();
  sync();
  if (kind === "disconnect") {
    f.reply("session_history_page", page(1, 8));
    f.reply("session_subagents_list", side);
    await tick();
    expect(f.streams()[1]?.target.resumeCursor.lastEventSeq).toBe(8);
    f.send("stream_delta", { frame: delta(10) }, 0);
    expect(sync()!.get("s")!.model.index.read(null, "key5").item?.text).toBe("5");
  } else expect(f.commands().filter(c => c.command.action === "session_history_page")).toHaveLength(1);
  pool.dispose();
  pool.dispose();
  f.dispose();
  expect(f.handlers.size).toBe(0);
});

it.each(["ok", "short", "gap", "wrong", "scope", "side", "fail", "disjoint", "dispose"])("VTLM-004 补齐 %s", async kind => {
  const f = await fixture();
  await f.first();
  const index = f.s.timeline!.index;
  f.send("stream_lagged", { notice: { generation: "g", watermarkEventSeq: 15 } });
  const count = f.commands().length;
  if (kind === "dispose") f.actions.dispose();
  const group = { recoveryId: "group", boundarySeq: 15, requiredScopes: [{ requiredFromTurn: 6, requiredThroughTurn: 15 }] };
  f.reply("session_history_page", { ...page(11, kind === "short" ? 14 : 15), ...group,
    firstTurn: 11, lastTurn: 15, nextContinuation: "earlier" }, kind === "fail");
  await tick();
  if (kind === "dispose") expect(f.commands()).toHaveLength(count);
  else if (kind !== "fail") {
    f.reply("session_history_page", { ...page(kind === "disjoint" ? 9 : 6, 10), persistedWatermarkSeq: 19, ...group, firstTurn: 6, lastTurn: 10, firstTurnComplete: true, lastTurnComplete: true,
      hasWriteGap: kind === "gap",
      sessionId: kind === "wrong" ? "other" : "s", subagentSessionId: kind === "scope" ? "child" : null });
    await tick();
    f.reply("session_subagents_list", { ...side, generation: kind === "side" ? "wrong" : "g" });
    await tick();
  }
  if (kind === "ok") {
    expect(f.streams()[1]?.target.resumeCursor).toEqual({ generation: "g", lastEventSeq: 15 });
    f.send("stream_delta", { frame: delta(16, 15) });
    expect(index.read(null, "key15").item?.text).toBe("15!");
    expect(index.range(null, 0, 1).total).toBe(15);
  } else {
    expect(f.streams()).toHaveLength(1);
    expect(index.range(null, 0, 1).total).toBe(5);
    if (kind !== "dispose") expect(["interrupted", "gap"]).toContain(f.s.timeline!.mode);
  }
  f.dispose();
});

it.each(["ok", "gap", "truncated", "omitted", "wrong", "stale", "watermark"])(
  "VAGT-001 恢复子审批终态并丢弃滞后前在途的子页 %s", async issue => {
    const f = await fixture();
    await f.first();
    const model = f.s.timeline!;
    const early = f.actions.review.child("y", new AbortController().signal);
    const gate = { itemKey: "gate", subagentSessionId: "x", kind: "approval_card", turnIndex: 1,
      text: "", approvalCard: { status: "pending", approvalId: "id", options: [{ optionId: "yes" }] } };
    const pending = f.actions.review.child("x", new AbortController().signal);
    f.reply("session_history_page", { ...page(1, 5), subagentSessionId: "x",
      items: [{ ...gate, stamp: { generation: "g", eventSeq: 4, anchorSeq: 4 } }] });
    expect(await pending).toBe(true);
    expect(model.index.gates.pendingApprovals).toHaveLength(1);
    f.send("stream_lagged", { notice: { generation: "g", watermarkEventSeq: 10 } });
    const group = { recoveryId: "group", boundarySeq: 10, requiredScopes: [
      { requiredFromTurn: 6, requiredThroughTurn: 10 }, { subagentSessionId: "x", requiredFromTurn: 1, requiredThroughTurn: 1 },
    ] };
    f.reply("session_history_page", { ...page(6, 10), ...group, firstTurn: 6, lastTurn: 10 });
    await tick();
    expect(f.commands().at(-1)?.command.payload).toMatchObject({ subagentSessionId: "x", direction: "forward_from_first" });
    f.reply("session_history_page", { ...page(1, 10), subagentSessionId: "x", hasWriteGap: issue === "gap",
      nextCursorTurn: issue === "truncated" ? 3 : null, persistedWatermarkSeq: issue === "watermark" ? 8 : 10, ...group, firstTurn: 1, lastTurn: 1, firstTurnComplete: true, lastTurnComplete: true,
      items: issue === "omitted" ? [] : [{ ...gate, approvalCard: { ...gate.approvalCard, status: "approved" },
        subagentSessionId: issue === "wrong" ? "y" : "x",
        stamp: { generation: "g", eventSeq: issue === "stale" ? 3 : 8, anchorSeq: 4 } }] });
    await tick();
    if (issue === "ok" || issue === "stale") {
      f.reply("session_subagents_list", side);
      await tick();
    }
    f.reply("session_history_page", { ...page(1, 5), subagentSessionId: "y", items: [] }, false, 1);
    expect(await early).toBe(false);
    expect(model.mode).toBe(issue === "ok" ? "following" : "gap");
    expect(f.streams()).toHaveLength(issue === "ok" ? 2 : 1);
    if (issue === "ok") expect(model.index.gates.pendingApprovals).toHaveLength(0);
    expect(model.history?.subagentTimelines.y).toBeUndefined();
    f.dispose();
  });

it.each(["before", "during", "after"])("VTLM-005 跟随中的摘要换代 %s", async order => {
  const f = await fixture();
  const pool = windowStreams();
  const api = f.directory.sessions("R", f.node().epoch)!;
  const sync = () => pool.sync(f.node(), api)!;
  const feeds = sync();
  const actions = sessionActions("R", api, () => f.node().sessions, feeds);
  const active = { ...row, isRunning: true };
  f.push([active]);
  const ready = actions.read(active);
  f.reply("session_history_page", page(1, 5));
  f.reply("session_subagents_list", side);
  await ready;
  await actions.edit("rename");
  const change = () => {
    f.push([{ ...active, generation: "new" }]);
    sync();
    actions.reconcile();
    expect(actions.state.editor).toBeNull();
    expect(actions.state.selected?.generation).toBe("new");
  };
  if (order === "before") change();
  f.send("stream_reset", { generation: "new" });
  if (order === "during") change();
  f.reply("session_history_page", page(1, 3, "new"));
  f.reply("session_subagents_list", { ...side, generation: "new" });
  await tick();
  if (order === "after") change();
  expect(f.streams()).toHaveLength(2);
  f.send("stream_delta", { frame: delta(4, 3, "new") });
  expect(actions.state.timeline!.index.read(null, "key3").item?.text).toBe("3!");
  actions.dispose();
  pool.dispose();
  f.dispose();
});

it.each(["reset", "fail", "subscription_closed", "subscription_rejected"])("VTLM-005 重置与失败 %s", async kind => {
  const f = await fixture();
  const item = await f.first();
  if (kind.startsWith("subscription")) {
    f.send(kind, { reason: "unknown", category: "unauthorized", message: "private-marker" });
  } else {
    const old = f.actions.read(item, true);
    f.send("stream_reset", { generation: "new" });
    expect(f.s.history).toBeNull();
    f.reply("session_history_page", page(0, 0), false, 1);
    await old;
    f.send("stream_delta", { frame: delta(6) });
    f.reply("session_history_page", page(1, 3, "new"), kind === "fail");
    f.reply("session_subagents_list", { ...side, generation: "new" });
    await tick();
  }
  if (kind === "reset") {
    expect(f.streams()[1]?.target.resumeCursor).toEqual({ generation: "new", lastEventSeq: 3 });
    for (const n of [4, 4, 5]) f.send("stream_delta", { frame: delta(n, 3, "new") });
    expect(f.s.timeline!.index.read(null, "key3").item?.text).toBe("3!!");
  } else {
    expect(f.s.timeline!.mode).toBe("interrupted");
    const retry = f.actions.reload();
    f.reply("session_history_page", page(1, 6));
    f.reply("session_subagents_list", side);
    await retry;
    expect(f.s.timeline!.mode).toBe("following");
  }
  f.dispose();
});

it("持续跟随时空历史只绑定本次读取的摘要代际", async () => {
  const f = await setup(true);
  const api = f.directory.sessions("R", f.node().epoch)!;
  const streams = windowStreams();
  const feeds = streams.sync(f.node(), api)!;
  const feed = createFeed("R", row, api);
  feeds.set("s", feed);
  const complete = () => {
    f.reply("session_history_page", { ...page(1, 0), generation: null });
    f.reply("session_subagents_list", { ...side, generation: null, subagents: [] });
  };
  const first = feed.load(true);
  complete();
  await first;
  expect(feed.model.displayGeneration).toBe("g");
  f.push([{ ...row, generation: "g2" }]);
  streams.sync(f.node(), api);
  const next = feed.load(true);
  f.push([{ ...row, generation: "g3" }]);
  streams.sync(f.node(), api);
  complete();
  await next;
  expect(feed.model.displayGeneration).toBe("g2");
  expect(feed.model.index.generation).toBeNull();
  streams.dispose();
  f.dispose();
});

it("连续第三次重置中断跟随并立即移除旧检查来源", async () => {
  const f = await fixture();
  await f.first();
  for (const generation of ["g2", "g3"]) {
    f.send("stream_reset", { generation });
    f.reply("session_history_page", page(1, 3, generation));
    f.reply("session_subagents_list", { ...side, generation });
    await tick();
    expect(f.s.timeline!.mode).toBe("following");
  }
  const index = f.s.timeline!.index;
  f.send("stream_reset", { generation: "g4" });
  expect(f.s.timeline!.mode).toBe("interrupted");
  expect(f.s.timeline!.index).not.toBe(index);
  expect(f.s.timeline!.displayGeneration).toBeNull();
  expect(f.s.history).toBeNull();
  expect(f.streams()).toHaveLength(3);
  f.dispose();
});

it("VTLM-006 一万行局部刷新和即时插入", () => {
  const index = new TimelineIndex("R", "s");
  index.complete(index.begin({ kind: "history", scope: null }), page(1, 10000) as never);
  const frames: Array<() => void> = [];
  const window = bindWindow(index, flush => { frames.push(flush); return () => {}; }, () => ({ bottom: true }), () => {});
  const first = window.state.cells[5]!;
  const original = first.item.value;
  const last = window.state.cells.at(-1)!;
  let updates = 0;
  const release = index.subscribe(() => updates++);
  const metrics = index.metrics;
  const background = new TimelineIndex("other", "s");
  const parse = streamingMarkdown();
  const stable = parse("# Stable\n\n10000")![0];
  for (let i = 1; i <= 100; i++) index.apply(delta(10000 + i, 10000) as never);
  background.apply(delta(1, 1) as never);
  expect(frames).toHaveLength(1);
  expect(last.item.value.text).toBe("10000");
  frames[0]!();
  expect(last.item.value.text).toBe("10000" + "!".repeat(100));
  expect(parse("# Stable\n\n" + last.item.value.text)?.[0]).toBe(stable);
  expect(window.state.cells.filter(c => c.item.value.text.includes("!"))).toHaveLength(1);
  expect(first.item.value).toBe(original);
  expect(updates).toBe(101);
  expect(index.metrics.fullReads).toBe(metrics.fullReads);
  expect(index.metrics.rebuilds).toBe(metrics.rebuilds);
  index.apply(delta(10101, 10000) as never);
  const prompt = delta(10102, 10101);
  index.apply({ ...prompt, delta: { ...prompt.delta, kind: "approval_card",
    approvalCard: { approvalId: "approve", status: "pending" } } } as never);
  expect(window.state.cells.at(-1)?.key).toBe("key10101");
  expect(window.state.gates.pendingApprovals).toHaveLength(1);
  index.apply(delta(10103, 10000, "g", true) as never);
  frames[1]!();
  expect(last.item.value.text).toBe("!");
  expect(index.snapshot().lastEventSeq).toBe(10103);
  expect(window.state.cells).toHaveLength(80);
  release();
  window.dispose();
});

for (const reopen of [false, true]) for (const tail of [false, true]) {
  it("VQA-01 慢流打断已展开的子首读 " + [reopen, tail], async () => {
    const f = await fixture();
    await f.first(5, true, 4);
    const model = f.s.timeline!;
    const leave = f.actions.review.expand("x");
    const read = () => f.actions.review.child("x", new AbortController().signal);
    const initial = read();
    const entry = (n: number) => ({ ...page(n, n).items[0], subagentSessionId: "x" });
    f.send("stream_lagged", { notice: { generation: "g", watermarkEventSeq: 10 } });
    const turn = tail ? 9 : null;
    const group = { recoveryId: "group", boundarySeq: 10, requiredScopes: [
      { requiredFromTurn: 6, requiredThroughTurn: 10 }, { subagentSessionId: "x", requiredFromTurn: turn, requiredThroughTurn: turn },
    ] };
    f.reply("session_history_page", { ...page(6, 10), ...group, firstTurn: 6, lastTurn: 10,
      items: page(6, 10).items.filter(item => !turn || item.turnIndex !== 9) });
    await tick();
    const child = { ...page(1, 10), subagentSessionId: "x" };
    f.reply("session_history_page", { ...child, ...group, firstTurn: turn, lastTurn: turn, items: tail ? [entry(9)] : [] });
    await tick();
    f.reply("session_subagents_list", side);
    await tick();
    f.reply("session_history_page", { ...child, items: [entry(2)] }, false, 1);
    expect(await initial).toBe(false);
    expect(model.mode).toBe("following");
    expect(model.history?.subagentTimelines.x?.hasLoadedHistory).toBe(false);
    if (reopen) { leave(); f.actions.review.expand("x"); }
    const next = read();
    expect(f.commands().at(-1)?.command.payload).toMatchObject({ subagentSessionId: "x", cursorTurn: null });
    f.reply("session_history_page", { ...child, items: [entry(1)] });
    expect(await next).toBe(true);
    expect(model.index.range("x", 0, 5).items.map(i => i.text)).toEqual(tail ? ["1", "9"] : ["1"]);
    expect(model.history?.subagentTimelines.x?.hasLoadedHistory).toBe(true);
    expect(model.history?.lastEventSeq).toBe(10);
    f.dispose();
  });
}

for (const turn of [null, 2, 1]) it("VQA-02 子域未决门禁按必要范围核验 " + turn, async () => {
  const f = await fixture();
  await f.first(5, true, 4);
  const model = f.s.timeline!;
  const read = f.actions.review.child("x", new AbortController().signal);
  const item = (n: number) => ({ ...page(n, n).items[0], turnIndex: 1, subagentSessionId: "x" });
  f.reply("session_history_page", { ...page(1, 5), subagentSessionId: "x", items: [
    { ...item(2), kind: "approval_card", approvalCard: { approvalId: "a", status: "pending", options: [] } },
    { ...item(3), kind: "elicitation_card", elicitationCard: { elicitationId: "q", status: "pending", questions: [] } },
  ] });
  expect(await read).toBe(true);
  f.send("stream_lagged", { notice: { generation: "g", watermarkEventSeq: 10 } });
  const group = { recoveryId: "scope", boundarySeq: 10, requiredScopes: [
    { requiredFromTurn: 6, requiredThroughTurn: 10 }, { subagentSessionId: "x", requiredFromTurn: turn, requiredThroughTurn: turn },
  ] };
  f.reply("session_history_page", { ...page(6, 10), ...group, firstTurn: 6, lastTurn: 10,
      items: page(6, 10).items.filter(item => !turn || item.turnIndex !== 9) });
  await tick();
  f.reply("session_history_page", { ...page(1, 10), ...group, subagentSessionId: "x", firstTurn: turn, lastTurn: turn,
    items: turn ? [{ ...item(9), turnIndex: turn }] : [] });
  await tick();
  f.reply("session_subagents_list", side);
  await tick();
  expect(model.mode).toBe(turn === 1 ? "gap" : "following");
  expect(f.streams()).toHaveLength(turn === 1 ? 1 : 2);
  expect(model.index.gates.pendingApprovals).toHaveLength(1);
  expect(model.index.gates.pendingElicitations).toHaveLength(1);
  f.dispose();
});

for (const scope of [null, "x"]) for (const expired of [true, false]) {
  it("VTECH-03 仅过期重置历史位置 " + [scope, expired], async () => {
    const f = await fixture();
    const row = await f.first(5, true, 4);
    const read = () => scope ? f.actions.review.child(scope, new AbortController().signal) : f.actions.read(row, true);
    const first = read();
    const base = { ...page(1, 5), subagentSessionId: scope };
    const part = (n: number) => ({ ...page(n, n).items[0], itemKey: "earlier-" + n, subagentSessionId: scope, turnIndex: 0 });
    f.reply("session_history_page", { ...base, firstTurn: 0, lastTurn: 0, items: [part(scope ? 1 : 2)],
      firstTurnComplete: !!scope, lastTurnComplete: !scope, nextContinuation: "p" });
    await first;
    const pending = read();
    const command = () => f.commands().at(-1)!;
    expect(command().command.payload).toMatchObject({ continuation: "p" });
    f.deliver({ type: "command_result", requestId: command().requestId, outcome: { status: "err",
      category: "internal_unavailable", message: expired ? "history_restart_required" : "history_wait_timeout" } });
    await pending;
    const retry = read();
    expect(command().command.payload).toMatchObject(expired ? { cursorTurn: null } : { continuation: "p" });
    f.reply("session_history_page", { ...base, firstTurn: 0, lastTurn: 0,
      items: expired ? [part(1), part(2)] : [part(scope ? 2 : 1)] });
    await retry;
    expect(f.s.timeline?.index.range(scope, 0, 10).items.filter(i => i.turnIndex === 0)).toHaveLength(2);
    expect(f.s.timeline?.index.range(null, 0, 10).items.map(i => i.text)).toEqual(scope ? ["4", "5"] : ["1", "2", "4", "5"]);
    expect(f.s.timeline?.readError).toBe(false);
    expect(f.s.timeline?.index.snapshot().lastEventSeq).toBe(5);
    f.dispose();
  });
}
