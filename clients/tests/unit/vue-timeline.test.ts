import { isStream } from "../support/session-bridge";
import { describe, expect, it, onTestFinished } from "vitest";
import { TimelineIndex, type TimelineGenerationToken } from "@auriga/contract-client";
import { parseMarkdownDocument, streamingMarkdown } from "../../apps/desktop/markdown/parser";
import { bindWindow } from "../../apps/desktop/vue/features/timeline/window";
import { sessionActions } from "../../apps/desktop/vue/actions/management";
import { windowTurns } from "../../apps/desktop/vue/actions/turn";
import { createFeed, windowStreams } from "../../apps/desktop/vue/actions/streams";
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
  sessionId: "s", generation: gen, boundarySeq: end, persistedWatermarkSeq: end, nextCursorTurn: cursor, hasWriteGap: false,
  firstTurn: end >= start ? start : null, lastTurn: end >= start ? end : null,
  firstTurnComplete: true, lastTurnComplete: true, nextContinuation: null,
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
    .filter(isStream);
  const send = (type: string, data: object, i = -1) => f.deliver({ type, subscriptionId: streams().at(i)!.subscriptionId, ...data });
  const first = async (n = 5, auto = true) => {
    const item = { ...row, generation: "summary", isRunning: auto };
    f.push([item, second]);
    const loading = f.actions.read(item);
    expect(streams()).toHaveLength(0);
    f.reply("session_history_page", { ...page(1, n, "g", 0), persistedWatermarkSeq: n + 12 });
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
  f.reply("session_history_page", { ...page(0, 0), boundarySeq: 97, persistedWatermarkSeq: 99 });
  await older;
  expect(index.snapshot().lastEventSeq).toBe(11);
  f.send("stream_delta", { frame: delta(12, 5, "g", true) });
  expect(index.read(null, "key5").item?.text).toBe("!");
  f.actions.toggle();
  f.actions.toggle();
  expect(f.streams()[1]?.target.resumeCursor?.lastEventSeq).toBe(12);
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

it("VTLM-002 归档会话不可跟随且运行会话延迟返回异代首屏时按历史代际续接", async () => {
  const f = await fixture();
  // 1) 归档会话：即便摘要含 isRunning: true 也不得自动或手动跟随
  const archivedRow = { ...row, sessionId: "arch-1", generation: "g-arch", isRunning: true, archived: true };
  const listing = f.actions.list(true);
  f.reply("session_list", { sessions: [archivedRow] });
  await listing;
  expect(f.streams()).toHaveLength(0);
  const readArchived = f.actions.read(archivedRow);
  f.reply("session_history_page", { ...page(1, 3, "g-arch"), sessionId: "arch-1" });
  f.reply("session_subagents_list", { ...side, sessionId: "arch-1", generation: "g-arch", subagents: [] });
  await readArchived;
  expect(f.streams()).toHaveLength(0);
  f.actions.toggle();
  expect(f.streams()).toHaveLength(0);

  // 2) 返回活动列表，选择运行会话：首屏延迟期间绝不提前订阅；首屏历史代际与摘要代际不同，应用完整后以历史代际水位续接一次
  const back = f.actions.list(false);
  f.reply("session_list", { sessions: [{ ...row, generation: "summary-placeholder", isRunning: true }] });
  await back;
  const active = f.node().sessions[0]!;
  const pending = f.actions.read(active);
  expect(f.streams()).toHaveLength(0);
  f.reply("session_history_page", page(1, 10, "history-g1", 0));
  f.reply("session_subagents_list", { ...side, generation: "history-g1" });
  await pending;
  expect(f.streams()).toHaveLength(1);
  expect(f.streams()[0]?.target).toEqual({
    kind: "cursor_stream",
    streamId: "s",
    resumeCursor: { generation: "history-g1", lastEventSeq: 10 },
  });
  f.dispose();
});

it.each(["switch", "dispose"])("VTLM-003 迟到首屏不能改写当前订阅 %s", async kind => {
  const f = await fixture();
  const feeds = new Map<string, ReturnType<typeof createFeed>>();
  const rows = [row, second].map(item => ({ ...item, isRunning: true }));
  const actions = sessionActions("R", f.directory.sessions("R", f.node().epoch)!, () => rows, feeds);
  const pending = actions.read(rows[0]!);
  const firstFeed = feeds.get("s");
  if (kind === "switch") {
    const next = actions.read(rows[1]!);
    f.reply("session_history_page", { ...page(1, 4), sessionId: "b" });
    f.reply("session_subagents_list", { ...side, sessionId: "b", subagents: [] });
    await next;
  } else {
    actions.dispose();
    for (const feed of feeds.values()) feed.dispose();
  }
  f.reply("session_history_page", page(1, 3), false, 0);
  f.reply("session_subagents_list", side, false, 0);
  await pending;
  expect(feeds.get("s")).toBe(firstFeed);
  if (kind === "switch") {
    expect(feeds.get("b")?.row.sessionId).toBe("b");
    expect(feeds.get("b")).not.toBe(firstFeed);
    expect(f.streams().map(frame => frame.target.streamId)).toEqual(["b", "s"]);
    actions.dispose();
    for (const feed of feeds.values()) feed.dispose();
  } else expect(f.streams()).toHaveLength(0);
  f.dispose();
});

it.each(["disconnect", "missing", "restricted", "deleted", "stop"])("VTLM-003 恢复意图 %s", async kind => {
  const f = await fixture();
  const pool = windowStreams();
  const sync = () => pool.sync(f.node(), f.directory.sessions("R", f.node().epoch));
  const feeds = sync()!;
  const { createFeed } = await import("../../apps/desktop/vue/actions/streams");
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
    expect(f.streams()[1]?.target.resumeCursor).toEqual({ generation: "g", lastEventSeq: 8 });
    f.send("stream_delta", { frame: delta(10) }, 0);
    const index = sync()!.get("s")!.model.index;
    for (const n of [6, 7, 8]) f.send("stream_delta", { frame: delta(n) }, 1);
    expect(index.read(null, "key5").item?.text).toBe("5");
    for (const n of [9, 9]) f.send("stream_delta", { frame: delta(n) }, 1);
    expect(index.read(null, "key5").item?.text).toBe("5!");
    expect(index.snapshot().lastEventSeq).toBe(9);
  } else expect(f.commands().filter(c => c.command.action === "session_history_page")).toHaveLength(1);
  pool.dispose();
  pool.dispose();
  f.dispose();
  expect(f.handlers.size).toBe(0);
});

function recovery(boundarySeq = 15, expanded = false) {
  return {
    boundarySeq, persistedWatermarkSeq: boundarySeq + 4, recoveryId: "group",
    requiredScopes: [
      { subagentSessionId: null, requiredFromTurn: 6, requiredThroughTurn: boundarySeq },
      ...(expanded ? [{ subagentSessionId: "x", requiredFromTurn: 1, requiredThroughTurn: 1 }] : []),
    ],
  };
}

it.each(["ok", "short", "gap", "wrong", "scope", "side", "fail", "disjoint", "dispose",
  "drift", "range", "id", "token", "cursor", "order", "wait", "lower", "stop"])("VTLM-004 补齐 %s", async kind => {
  const f = await fixture();
  await f.first();
  const model = f.s.timeline!;
  const index = model.index;
  const expanded = kind === "side";
  if (expanded) model.expandedScopes.add("x");
  f.send("stream_lagged", { notice: { generation: "g", watermarkEventSeq: 15 } });
  const count = f.commands().length;
  const request = f.commands().at(-1)!;
  expect(request.command.payload).toMatchObject({ direction: "backward_from_latest",
    recoveryAfterSeq: 5, expandedScopes: expanded ? ["x"] : [], targetSeq: 15 });
  expect(model.mode).toBe("recovering");
  if (kind === "dispose") f.actions.dispose();
  if (kind === "stop") f.actions.toggle();
  const group = recovery(15, expanded);
  if (kind === "wait") {
    f.deliver({ type: "command_result", requestId: request.requestId, outcome: {
      status: "err", category: "internal_unavailable", message: "history_wait_timeout" } });
  } else {
    f.reply("session_history_page", { ...page(11, kind === "short" ? 14 : 15), ...group,
      nextContinuation: "position" }, kind === "fail");
  }
  await tick();
  if (["dispose", "fail", "short", "wait", "stop"].includes(kind)) {
    expect(f.commands()).toHaveLength(count);
    if (kind === "wait") expect(model.recoveryNotice).toContain("超时");
  } else {
    expect(f.commands().at(-1)?.command.payload).toMatchObject({ recoveryId: "group", continuation: "position" });
    expect(f.commands().at(-1)?.command.payload).not.toHaveProperty("cursorTurn");
    expect(index.snapshot().lastEventSeq).toBe(5);
    const older = page(kind === "disjoint" ? 9 : 6, 10);
    f.reply("session_history_page", { ...older, ...group,
      ...(kind === "drift" && { boundarySeq: 16 }), ...(kind === "id" && { recoveryId: "other" }),
      ...(kind === "range" && { requiredScopes: [] }), ...(kind === "order" && { items: older.items.reverse() }),
      ...(kind === "lower" && { persistedWatermarkSeq: 14 }),
      ...(kind === "token" && { nextContinuation: "position" }), ...(kind === "cursor" && { nextCursorTurn: 1 }),
      hasWriteGap: kind === "gap", sessionId: kind === "wrong" ? "other" : "s",
      subagentSessionId: kind === "scope" ? "child" : null });
    await tick();
    if (expanded) {
      f.reply("session_history_page", { ...page(1, 1), ...group, subagentSessionId: "x",
        items: page(1, 1).items.map(item => ({ ...item, subagentSessionId: "x" })) });
      await tick();
      f.reply("session_subagents_list", { ...side, generation: "wrong" });
      await tick();
    }
  }
  if (kind === "ok") {
    expect(f.streams()[1]?.target.resumeCursor).toEqual({ generation: "g", lastEventSeq: 15 });
    expect(f.commands().filter(c => c.command.action === "session_subagents_list")).toHaveLength(1);
    f.send("stream_delta", { frame: delta(16, 15) });
    expect(index.read(null, "key15").item?.text).toBe("15!");
    expect(index.range(null, 0, 1).total).toBe(15);
    expect(model.history?.mainNextCursorTurn).toBe(0);
  } else {
    expect(f.streams()).toHaveLength(1);
    expect(index.range(null, 0, 1).total).toBe(5);
    if (kind !== "dispose" && kind !== "stop") expect(["interrupted", "gap"]).toContain(model.mode);
  }
  f.dispose();
});

for (const scope of [null, "child"]) {
  it.each(["adjacent", "sparse", "implicit", "skipped"])(
    "IVW-009 " + (scope ? "子正序" : "主倒序") + " 固定补齐以令牌取页并核实明确的下一轮 %s", async issue => {
      const f = await fixture();
      await f.first();
      const model = f.s.timeline!;
      if (scope) model.expandedScopes.add(scope);
      const { index } = model;
      const version = index.version;
      const group = recovery();
      if (scope) group.requiredScopes.push({ subagentSessionId: scope, requiredFromTurn: 1, requiredThroughTurn: 6 });
      f.send("stream_lagged", { notice: { generation: "g", watermarkEventSeq: 15 } });
      const send = async (start: number, end: number, subagentSessionId: string | null, position = {}) => {
        const p = page(start, end);
        f.reply("session_history_page", { ...p, ...group, ...position, subagentSessionId,
          items: p.items.map(item => ({ ...item, subagentSessionId })) });
        await tick();
      };
      if (scope) await send(6, 15, null);
      const adjacent = scope ? 4 : 10;
      const sparse = scope ? 5 : 9;
      await send(scope ? 1 : 11, scope ? 3 : 15, scope, {
        nextContinuation: "fixed", nextCursorTurn: issue === "implicit" ? null : issue === "sparse" ? sparse : adjacent,
      });
      const request = f.commands().at(-1)!.command.payload;
      expect(request).toMatchObject({ subagentSessionId: scope, continuation: "fixed", recoveryId: "group" });
      expect(request).not.toHaveProperty("cursorTurn");
      expect(index.version).toBe(version);
      const next = issue === "adjacent" ? adjacent : sparse;
      await send(scope ? next : 6, scope ? 6 : next, scope);
      if (f.commands().at(-1)?.command.action === "session_subagents_list") {
        f.reply("session_subagents_list", side);
        await tick();
      }
      if (issue === "skipped") {
        expect(model.mode).toBe("gap");
        expect(index.version).toBe(version);
        expect(index.snapshot().lastEventSeq).toBe(5);
        expect(f.streams()).toHaveLength(1);
        const reload = f.actions.reload();
        f.reply("session_history_page", page(1, 16));
        f.reply("session_subagents_list", side);
        await reload;
      } else {
        expect(index.version).toBe(version + 1);
        expect(index.snapshot().lastEventSeq).toBe(15);
        expect(index.range(scope, 0, 16).total).toBe((scope ? 6 : 15) - Number(issue !== "adjacent"));
      }
      expect(model.mode).toBe("following");
      expect(f.streams()).toHaveLength(2);
      expect(f.streams()[1]?.target.resumeCursor).toEqual({ generation: "g", lastEventSeq: issue === "skipped" ? 16 : 15 });
      f.dispose();
    });
}

it.each(["ok", "gap", "truncated", "omitted", "wrong", "stale", "watermark"])(
  "VAGT-001 恢复子审批终态并丢弃滞后前在途的子页 %s", async issue => {
    const f = await fixture();
    await f.first();
    const model = f.s.timeline!;
    const early = f.actions.review.child("y", new AbortController().signal);
    const gate = { itemKey: "gate", subagentSessionId: "x", kind: "approval_card", turnIndex: 1,
      text: "", approvalCard: { status: "pending", approvalId: "id", options: [{ optionId: "yes" }] } };
    model.expandedScopes.add("x");
    const pending = f.actions.review.child("x", new AbortController().signal);
    f.reply("session_history_page", { ...page(1, 1), boundarySeq: 5, persistedWatermarkSeq: 5, subagentSessionId: "x",
      items: [{ ...gate, stamp: { generation: "g", eventSeq: 4, anchorSeq: 4 } }] });
    expect(await pending).toBe(true);
    expect(model.index.gates.pendingApprovals).toHaveLength(1);
    f.send("stream_lagged", { notice: { generation: "g", watermarkEventSeq: 10 } });
    const group = recovery(10, true);
    f.reply("session_history_page", { ...page(6, 10), ...group });
    await tick();
    expect(f.commands().at(-1)?.command.payload).toMatchObject({ subagentSessionId: "x",
      recoveryId: "group", direction: "forward_from_first" });
    f.reply("session_history_page", { ...page(1, 1), ...group, subagentSessionId: "x", hasWriteGap: issue === "gap",
      nextCursorTurn: issue === "truncated" ? 3 : null, persistedWatermarkSeq: issue === "watermark" ? 8 : 10,
      items: issue === "omitted" ? [] : [{ ...gate, approvalCard: { ...gate.approvalCard, status: "approved" },
        subagentSessionId: issue === "wrong" ? "y" : "x",
        stamp: { generation: "g", eventSeq: issue === "stale" ? 3 : 8, anchorSeq: 4 } }] });
    await tick();
    if (f.commands().at(-1)?.command.action === "session_subagents_list") {
      f.reply("session_subagents_list", side);
      await tick();
    }
    f.reply("session_history_page", { ...page(1, 0), subagentSessionId: "y", items: [] }, false, 1);
    expect(await early).toBe(false);
    expect(model.mode).toBe(issue === "ok" ? "following" : "gap");
    expect(f.streams()).toHaveLength(issue === "ok" ? 2 : 1);
    expect(model.index.gates.pendingApprovals).toHaveLength(issue === "ok" ? 0 : 1);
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

it.each(["page", "restart", "probe", "late", "failure", "stop", "budget"])(
  "IVW-009 退订补齐时新代摘要先到，旧响应不能清空选区或重订 %s", async issue => {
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
    const model = actions.state.timeline!;
    const old = model.index;
    const update = (generation: string) => {
      f.push([{ ...active, generation }]);
      sync();
      actions.reconcile();
      expect(actions.state.selected?.generation).toBe(generation);
      expect(actions.state.timeline).toBe(model);
      expect(model.history).toBeNull();
      expect(model.index).not.toBe(old);
    };
    const histories = () => f.commands().filter(c => c.command.action === "session_history_page");
    f.send("stream_lagged", { notice: { generation: "g", watermarkEventSeq: 15 } });
    expect(histories().at(-1)?.command.payload).toMatchObject({ recoveryAfterSeq: 5, targetSeq: 15 });
    const rejectOld = () => f.deliver({ type: "command_result", requestId: histories()[1]!.requestId,
      outcome: { status: "err", category: "internal_unavailable", message: "history_restart_required" } });
    if (issue === "probe") {
      rejectOld();
      await tick();
      expect(histories().at(-1)?.command.payload).toMatchObject({ generation: null, turnsPerPage: 1 });
    }
    const stale = histories().at(-1)!;
    const release = () => {
      if (issue === "restart") rejectOld();
      else f.deliver({ type: "command_result", requestId: stale.requestId, outcome: { status: "ok", response: {
        action: "session_history_page", data: issue === "probe" ? page(15, 15) : { ...page(6, 15), ...recovery() },
      } } });
    };
    update("new");
    expect(feeds.get("s")?.following).toBe(true);
    expect(histories().at(-1)?.command.payload).toMatchObject({ generation: "new", cursorTurn: null });
    expect(histories().at(-1)?.command.payload).not.toHaveProperty("recoveryAfterSeq");
    expect(f.streams()).toHaveLength(1);
    if (issue === "stop") actions.toggle();
    if (issue === "budget") {
      update("third");
      expect(histories().at(-1)?.command.payload).toMatchObject({ generation: "third" });
      update("fourth");
      expect(model.mode).toBe("interrupted");
      expect(histories()).toHaveLength(4);
    }
    const count = f.commands().length;
    if (issue !== "late") release();
    f.reply("session_history_page", page(1, 3, "new"), issue === "failure", issue === "budget" ? -2 : -1);
    f.reply("session_subagents_list", { ...side, generation: "new" }, false, issue === "budget" ? -2 : -1);
    if (issue === "budget") {
      f.reply("session_history_page", page(1, 5, "third"));
      f.reply("session_subagents_list", { ...side, generation: "third" });
    }
    await tick();
    if (issue === "late") { release(); await tick(); }
    expect(f.commands()).toHaveLength(count);
    expect(old.snapshot().lastEventSeq).toBe(5);
    expect(actions.state.selected?.generation).toBe(issue === "budget" ? "fourth" : "new");
    if (issue === "failure" || issue === "budget") {
      expect(model.mode).toBe("interrupted");
      expect(model.history).toBeNull();
      expect(f.streams()).toHaveLength(1);
      const generation = actions.state.selected!.generation!;
      const retry = actions.reload();
      f.reply("session_history_page", page(1, 3, generation));
      f.reply("session_subagents_list", { ...side, generation });
      await retry;
    }
    if (issue === "stop") {
      expect(f.streams()).toHaveLength(1);
      expect(model.history).toBeNull();
      expect(model.mode).toBe("snapshot");
    } else {
      const generation = actions.state.selected!.generation!;
      expect(model.mode).toBe("following");
      expect(f.streams()).toHaveLength(2);
      expect(f.streams()[1]?.target.resumeCursor).toEqual({ generation, lastEventSeq: 3 });
      f.send("stream_delta", { frame: delta(16, 3) }, 0);
      for (const n of [3, 4, 4]) f.send("stream_delta", { frame: delta(n, 3, generation) });
      expect(model.index.read(null, "key3").item?.text).toBe("3!");
      expect(model.index.snapshot().lastEventSeq).toBe(4);
      expect(model.index.range(null, 0, 5).total).toBe(3);
    }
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
  expect(feed.model.displayGeneration).toBeNull();
  expect(feed.model.history).toBeNull();
  expect(feed.model.readError).toBe(true);
  expect(feed.model.mode).toBe("interrupted");
  expect(f.frames.filter(x => x.frame.type === "subscribe" && x.frame.target.kind === "cursor_stream")).toHaveLength(1);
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

it("冷历史会话落盘代际与控制面启动占位代际不同时仍绑定本次摘要代际，并在实时流到达后切回流代际", async () => {
  const f = await setup(true);
  const api = f.directory.sessions("R", f.node().epoch)!;
  const coldRow = { ...row, generation: "tg1_boot2_0", isRunning: false };
  const feed = createFeed("R", coldRow, api);
  const loading = feed.load(false);
  f.reply("session_history_page", page(1, 3, "tg1_boot1_1"));
  f.reply("session_subagents_list", { sessionId: "s", generation: "tg1_boot1_1", subagents: [] });
  await loading;
  expect(feed.model.index.generation).toBe("tg1_boot1_1");
  expect(feed.model.displayGeneration).toBe("tg1_boot2_0");
  feed.start();
  const sub = f.frames.filter(x => x.id === "R").map(x => x.frame)
    .findLast(isStream)!;
  expect(sub.target.resumeCursor).toEqual({ generation: "tg1_boot1_1", lastEventSeq: 3 });
  f.deliver({ type: "stream_delta", subscriptionId: sub.subscriptionId, frame: delta(4, 3, "tg1_boot1_1") });
  expect(feed.model.displayGeneration).toBe("tg1_boot1_1");
  feed.dispose();
  f.dispose();
});

describe("VI-093 冷会话跟随", () => {
  const boot = "summary-A";
  const stored = "history-B";
  const text = "cold-test";

  async function cold(earlier = false) {
    const f = await setup();
    const streams = windowStreams();
    const turns = windowTurns();
    const api = f.directory.sessions("L", f.node().epoch)!;
    const feeds = streams.sync(f.node(), api)!;
    const actions = sessionActions("L", api, () => f.node().sessions, feeds, turns.sync(f.node(), api, feeds));
    onTestFinished(() => {
      actions.dispose();
      turns.dispose();
      streams.dispose();
      f.dispose(true);
    });
    function summary(generation: string) {
      f.push([{ ...row, generation }, second]);
      turns.sync(f.node(), api, streams.sync(f.node(), api));
      actions.reconcile();
    }
    const subscriptions = () => f.frames.filter(x => x.id === "L").map(x => x.frame).filter(isStream);
    const cursors = () => subscriptions().map(x => x.target.resumeCursor);
    const prompts = () => f.commands().filter(x => x.command.action === "session_prompt");
    const main = (boundarySeq: number, generation = stored) => ({
      ...page(2, 11, generation, 1), boundarySeq, persistedWatermarkSeq: 51,
    });
    const children = { sessionId: "s", generation: stored, subagents: [] };

    summary(boot);
    const initial = actions.read(f.node().sessions[0]!);
    f.reply("session_subagents_list", children);
    f.reply("session_history_page", main(17));
    await initial;
    if (earlier) {
      const previous = actions.read(actions.state.selected!, true);
      f.reply("session_history_page", { ...page(0, 1, stored), boundarySeq: 79, persistedWatermarkSeq: 81 });
      await previous;
    }
    expect(actions.state.history?.mainItems).toHaveLength(earlier ? 12 : 10);
    expect(subscriptions()).toHaveLength(0);
    actions.toggle();
    expect(subscriptions().map(x => x.target.streamId)).toEqual(["s"]);
    expect(cursors()).toEqual([{ generation: stored, lastEventSeq: 17 }]);
    summary(stored);
    const turn = actions.turn!;
    turn.edit(text);

    async function submitOnce() {
      expect(actions.state.selected).toMatchObject({ sessionId: "s", generation: stored });
      expect(actions.state.timeline?.mode).toBe("following");
      expect(turn.state.text).toBe(text);
      expect(prompts()).toHaveLength(0);
      const sent = turn.submit();
      expect(prompts()).toHaveLength(1);
      expect(prompts()[0]?.command.payload).toStrictEqual({ sessionId: "s", text, attachmentBlobIds: [] });
      expect(turn.state.text).toBe(text);
      f.reply("session_prompt", { sessionId: "s", runId: "run" });
      await sent;
      expect(turn.state.text).toBe("");
      expect(prompts()).toHaveLength(1);
    }

    return { ...f, actions, turn, main, children, summary, subscriptions, cursors, prompts, submitOnce };
  }

  it.each([false, true])("摘要对齐后无增量也能提交一次，上翻=%s", async earlier => {
    const f = await cold(earlier);
    await f.submitOnce();
    expect(f.cursors()).toEqual([{ generation: stored, lastEventSeq: 17 }]);
  });

  it("主动重读时摘要先回到启动代际，侧表与首页随后返回，按新应用边界续订", async () => {
    const f = await cold(true);
    const boundaries = [17];
    for (const boundary of [19, 23]) {
      const old = f.subscriptions().at(-1)!;
      const loading = f.actions.reload();
      expect(f.frames.some(x => x.frame.type === "unsubscribe" && x.frame.subscriptionId === old.subscriptionId)).toBe(true);
      f.deliver({ type: "subscription_closed", subscriptionId: old.subscriptionId, reason: "unsubscribed" });
      f.summary(boot);
      f.reply("session_subagents_list", f.children);
      expect(f.actions.state.history).toBeNull();
      expect(f.subscriptions()).toHaveLength(boundaries.length);
      f.reply("session_history_page", f.main(boundary));
      await loading;
      expect(f.actions.state.readError).toBe(false);
      boundaries.push(boundary);
      expect(f.cursors()).toEqual(boundaries.map(lastEventSeq => ({ generation: stored, lastEventSeq })));
      expect(f.actions.state.selected?.generation).toBe(boot);
      const blocked = f.turn.submit();
      expect(f.prompts()).toHaveLength(0);
      await blocked;
      f.summary(stored);
      expect(f.turn.state.text).toBe(text);
      expect(f.prompts()).toHaveLength(0);
    }
    await f.submitOnce();
  });

  it.each(["摘要换代", "历史换代", "侧表冲突", "非法边界"])("重读时%s，不得借用冷态绑定续订或写入", async kind => {
    const f = await cold();
    const loading = f.actions.reload();
    f.summary(kind === "摘要换代" ? "new-C" : boot);
    const generation = kind === "历史换代" ? "new-C" : stored;
    f.reply("session_subagents_list", { ...f.children, generation: kind === "侧表冲突" ? "new-C" : generation });
    const main = f.main(19, generation);
    const unsafe = Number.MAX_SAFE_INTEGER + 1;
    f.reply("session_history_page", kind === "非法边界" ? { ...main, boundarySeq: unsafe, persistedWatermarkSeq: unsafe } : main);
    await loading;
    const blocked = f.turn.submit();
    expect(f.prompts()).toHaveLength(0);
    await blocked;
    expect(f.turn.state.text).toBe(text);
    expect(f.cursors()).toEqual([{ generation: stored, lastEventSeq: 17 }]);
  });

  it("重读途中新代摘要又回到旧占位，迟到的原代历史不得发布、重订或发送", async () => {
    const f = await cold();
    const loading = f.actions.reload();
    const issued = f.commands().length;
    f.summary("new-C");
    f.summary(boot);
    f.reply("session_subagents_list", f.children);
    f.reply("session_history_page", f.main(19));
    await loading;
    expect(f.actions.state.history).toBeNull();
    expect(f.cursors()).toEqual([{ generation: stored, lastEventSeq: 17 }]);
    const blocked = f.turn.submit();
    expect(f.commands()).toHaveLength(issued);
    await blocked;
    expect(f.turn.state.text).toBe(text);
  });

  it.each([false, true])("较早的重读迟到不覆盖新快照或重订，旧请求失败=%s", async failed => {
    const f = await cold();
    const stale = f.actions.reload();
    const fresh = f.actions.reload();
    f.reply("session_subagents_list", f.children);
    f.reply("session_history_page", f.main(23));
    await fresh;
    f.reply("session_subagents_list", f.children, failed, -2);
    f.reply("session_history_page", f.main(49), failed, -2);
    await stale;
    expect(f.actions.state.readError).toBe(false);
    expect(f.actions.state.history?.lastEventSeq).toBe(23);
    expect(f.cursors()).toEqual([17, 23].map(lastEventSeq => ({ generation: stored, lastEventSeq })));
    await f.submitOnce();
  });

  it("切换会话后后台重读返回，原草稿与当前会话隔离", async () => {
    const f = await cold();
    const loading = f.actions.reload();
    const next = f.actions.read(second);
    f.reply("session_subagents_list", { sessionId: "b", generation: second.generation, subagents: [] });
    f.reply("session_history_page", { ...page(1, 3), sessionId: "b" });
    await next;
    const current = f.actions.turn!;
    current.edit("second");
    f.reply("session_subagents_list", f.children, false, -2);
    f.reply("session_history_page", f.main(19), false, -2);
    await loading;
    await f.turn.submit();
    expect(f.prompts()).toHaveLength(0);
    expect(f.actions.state.history).toMatchObject({ sessionId: "b", generation: second.generation, lastEventSeq: 3 });
    expect(current.state.text).toBe("second");
    expect(f.turn.state.text).toBe(text);
    expect(f.subscriptions().map(x => x.target.streamId)).toEqual(["s", "s"]);
  });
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
  expect(window.state.cells.at(-1)?.key).toBe("10101:key10101");
  expect(window.state.gates.pendingApprovals).toHaveLength(1);
  index.apply(delta(10103, 10000, "g", true) as never);
  frames[1]!();
  expect(last.item.value.text).toBe("!");
  expect(index.snapshot().lastEventSeq).toBe(10103);
  expect(window.state.cells).toHaveLength(80);
  release();
  window.dispose();
});

it("VTLM-006 同一作用域内的同名行按锚点独立复用和刷新", () => {
  const index = new TimelineIndex("R", "s");
  function append(seq: number, anchor: number, text: string) {
    const frame = delta(seq, anchor);
    index.apply({ ...frame, delta: { ...frame.delta, itemKey: "same", textDelta: text } } as never);
  }
  append(1, 1, "A");
  append(2, 2, "B");
  const tasks: Array<() => void> = [];
  const window = bindWindow(index, flush => { tasks.push(flush); return () => {}; },
    () => ({ bottom: false, key: "2:same" }), () => {});
  const cells = [...window.state.cells];
  expect(cells.map(c => c.key)).toEqual(["1:same", "2:same"]);
  append(3, 2, "b");
  append(4, 1, "a");
  tasks.shift()!();
  expect(cells.map(c => c.item.value.text)).toEqual(["Aa", "Bb"]);
  append(5, 3, "C");
  expect(window.state.cells[0]).toBe(cells[0]);
  expect(window.state.cells[1]).toBe(cells[1]);
  expect(window.state.cells.map(c => c.item.value.text)).toEqual(["Aa", "Bb", "C"]);
  window.dispose();
});

it("VTLM-006 子窗口隔离同键双锚，结构不等正文帧，换代和销毁释放旧行", () => {
  const index = new TimelineIndex("R", "s");
  const history = page(1, 10000);
  const items = history.items.map((item, i) => ({
    ...item, subagentSessionId: "child", itemKey: i >= 9998 ? "same" : item.itemKey,
  }));
  expect(index.complete(index.begin({ kind: "history", scope: "child" }),
    { ...history, subagentSessionId: "child", items } as never)).toBe(true);
  const frames: Array<() => void> = [];
  let cancelled = 0;
  const view = bindWindow(index, flush => {
    frames.push(flush);
    return () => { cancelled++; };
  }, () => ({ bottom: true }), () => {}, "child");
  const { state } = view;
  expect([state.start, state.cells.length]).toEqual([9920, 80]);
  view.showEarlier();
  expect([state.start, state.cells.length]).toEqual([9840, 160]);
  const peer = state.cells.at(-2)!;
  const original = peer.item.value;
  const target = state.cells.at(-1)!;
  const initial = state.cells;
  const before = index.metrics;
  function apply(seq: number, scope: string | null, key: string, anchor: number, replace = false) {
    const frame = delta(seq, anchor, "g", replace);
    index.apply({ ...frame, delta: { ...frame.delta, itemKey: key, subagentSessionId: scope } } as never);
  }
  apply(10001, null, "same", 10000);
  apply(10002, "sibling", "same", 10000);
  expect(frames).toHaveLength(0);
  expect(state.cells).toBe(initial);
  for (let seq = 10003; seq <= 10102; seq++) apply(seq, "child", "same", 10000);
  expect(frames).toHaveLength(1);
  expect(target.item.value.text).toBe("10000");
  frames.shift()!();
  expect(state.cells).toBe(initial);
  expect(target.item.value.text).toBe("10000" + "!".repeat(100));
  apply(10103, "child", "same", 10000, true);
  apply(10104, "child", "insert", 10104);
  expect(state.cells.at(-1)?.key).toBe("10104:insert");
  expect(state.cells.at(-2)).toBe(target);
  expect(state.cells.at(-3)).toBe(peer);
  expect(peer.item.value).toBe(original);
  const approval = delta(10105, 10105);
  index.apply({ ...approval, delta: { ...approval.delta, subagentSessionId: "child", kind: "approval_card",
    approvalCard: { approvalId: "target", status: "pending" } } } as never);
  expect(state.cells.at(-1)?.item.value.approvalCard?.status).toBe("pending");
  expect(state.gates.pendingApprovals).toHaveLength(1);
  expect(frames).toHaveLength(1);
  frames.shift()!();
  expect(target.item.value.text).toBe("!");
  expect(peer.item.value).toBe(original);
  expect(index.metrics.fullReads).toBe(before.fullReads);
  expect(index.metrics.rebuilds).toBe(before.rebuilds);
  apply(10106, "child", "same", 10000);
  index.reset("g2" as TimelineGenerationToken);
  expect(state.cells).toHaveLength(0);
  expect(state.gates.pendingApprovals).toHaveLength(0);
  view.dispose();
  expect(cancelled).toBe(1);
  const next = delta(1, 1, "g2");
  index.apply({ ...next, delta: { ...next.delta, subagentSessionId: "child" } } as never);
  expect(index.range("child", 0, 1).total).toBe(1);
  frames.shift()!();
  expect(state.cells).toHaveLength(0);
  expect(target.item.value.text).toBe("!");
});

it.each(["ok", "seam", "bound", "repeat", "gap", "missing", "side"])(
  "IVW-008 首轮被截断时完整拼合后才提交并订阅 %s", async issue => {
    const f = await fixture();
    const loading = f.actions.read({ ...row, isRunning: true });
    const first = { ...page(4, 4), boundarySeq: 5, persistedWatermarkSeq: 12, firstTurnComplete: false,
      nextContinuation: issue === "missing" ? null : "pos", hasWriteGap: issue === "gap" };
    f.reply("session_history_page", first);
    f.reply("session_subagents_list", { ...side, generation: issue === "side" ? "other" : "g" });
    await tick();
    expect(f.streams()).toHaveLength(0);
    if (issue !== "missing" && issue !== "gap") {
      const request = f.commands().at(-1)!.command.payload;
      expect(request).toMatchObject({ generation: "g", continuation: "pos", direction: "backward_from_latest" });
      expect(request).not.toHaveProperty("cursorTurn");
      expect(f.s.timeline?.history).toBeNull();
      f.reply("session_history_page", { ...page(3, 3), boundarySeq: issue === "bound" ? 6 : 5,
        persistedWatermarkSeq: 12, firstTurn: 4, lastTurn: 4, lastTurnComplete: false, nextCursorTurn: 3,
        items: page(issue === "seam" ? 4 : 3, issue === "seam" ? 4 : 3).items.map(item => ({
          ...item, turnIndex: 4, itemKey: "key4",
        })), nextContinuation: issue === "repeat" ? "pos" : null });
    }
    await loading;
    if (issue === "ok") {
      expect(f.streams()[0]?.target.resumeCursor?.lastEventSeq).toBe(5);
      expect(f.s.history?.mainItems.map(item => [item.itemKey, item.anchorSeq])).toEqual([["key4", 3], ["key4", 4]]);
      expect(f.s.history?.mainNextCursorTurn).toBe(3);
    } else {
      expect(f.streams()).toHaveLength(0);
      if (issue === "gap") {
        expect(f.s.history?.hasWriteGap).toBe(true);
        expect(f.s.history?.lastEventSeq).toBe(0);
        expect(f.s.timeline?.mode).toBe("gap");
      } else expect(f.s.history).toBeNull();
    }
    f.dispose();
  });

it.each([3, 4, 7])("IVW-008 主子合计 %i 页，冻结展开域并统一发布后再从共同边界续订", async total => {
  const f = await fixture();
  await f.first(4);
  const model = f.s.timeline!;
  const index = model.index;
  const versions: number[] = [];
  const stop = index.subscribe(event => versions.push(event.version));
  model.expandedScopes.add("x").add("y");
  const requiredScopes = [
    { subagentSessionId: null, requiredFromTurn: 5, requiredThroughTurn: 5 },
    { subagentSessionId: "x", requiredFromTurn: 1, requiredThroughTurn: 1 },
    { subagentSessionId: "y", requiredFromTurn: null, requiredThroughTurn: null },
  ];
  const group = { boundarySeq: 18, persistedWatermarkSeq: 22, recoveryId: "group", requiredScopes };
  f.send("stream_lagged", { notice: { generation: "g", watermarkEventSeq: 15 } });
  expect(f.commands().at(-1)?.command.payload).toMatchObject({
    recoveryAfterSeq: 4, targetSeq: 15, expandedScopes: ["x", "y"],
  });
  model.expandedScopes.delete("x");
  f.reply("session_history_page", { ...page(5, 5), ...group });
  await tick();
  for (let i = 0; i < total - 2; i++) {
    expect(f.commands().at(-1)?.command.payload).toMatchObject({ recoveryId: "group",
      direction: "forward_from_first", subagentSessionId: "x", ...(i && { continuation: "next" + i }) });
    const n = i + 6;
    f.reply("session_history_page", { ...page(1, 1), ...group, subagentSessionId: "x",
      firstTurnComplete: i === 0, lastTurnComplete: i === total - 3,
      nextContinuation: i === total - 3 ? null : "next" + (i + 1),
      items: page(n, n).items.map(item => ({ ...item, itemKey: "same", subagentSessionId: "x", turnIndex: 1 })) });
    await tick();
    if ((i + 2) % 3 === 0) {
      expect(model.recoveryBatches).toBe((i + 2) / 3);
      expect(model.mode).toBe("recovering");
      await tick();
    }
    expect(versions).toHaveLength(1);
    expect(index.snapshot().lastEventSeq).toBe(4);
  }
  expect(f.commands().at(-1)?.command.payload).toMatchObject({ subagentSessionId: "y", recoveryId: "group" });
  f.reply("session_history_page", { ...page(1, 0), ...group, subagentSessionId: "y" });
  await tick();
  expect(f.commands().at(-1)?.command.action).toBe("session_subagents_list");
  expect(versions).toHaveLength(1);
  f.reply("session_subagents_list", side);
  await tick();
  expect(versions).toHaveLength(2);
  expect(index.range("x", 0, total).total).toBe(total - 2);
  expect(f.streams()[1]?.target.resumeCursor?.lastEventSeq).toBe(18);
  for (const n of [18, 19, 19]) f.send("stream_delta", { frame: delta(n, 5) });
  expect(index.read(null, "key5", 5).item?.text).toBe("5!");
  expect(index.snapshot().lastEventSeq).toBe(19);
  stop();
  f.dispose();
});

it.each(["history_position_invalid", "history_restart_required"])(
  "IVW-009 %s 只从原位置重建一次并保留冻结域", async message => {
    const f = await fixture();
    await f.first();
    f.send("stream_lagged", { notice: { generation: "g", watermarkEventSeq: 15 } });
    const error = () => f.deliver({ type: "command_result", requestId: f.commands().at(-1)!.requestId, outcome: {
      status: "err", category: message === "history_position_invalid" ? "invalid_request" : "internal_unavailable", message,
    } });
    const original = f.commands().at(-1)!.command.payload;
    f.s.timeline!.expandedScopes.add("later");
    error();
    await tick();
    if (message === "history_restart_required") {
      expect(f.commands().at(-1)?.command.payload).toMatchObject({ generation: null, turnsPerPage: 1 });
      f.reply("session_history_page", page(15, 15));
      await tick();
    }
    expect(f.commands().at(-1)!.command.payload).toEqual(original);
    const count = f.commands().length;
    error();
    await tick();
    expect(f.commands()).toHaveLength(count);
    expect(f.streams()).toHaveLength(1);
    expect(f.s.timeline?.mode).toBe("interrupted");
    expect(f.s.timeline?.index.snapshot().lastEventSeq).toBe(5);
    f.dispose();
  });

// 主域 11..15 → 6..8，子域 1 → 4。第 3 页声明的下一轮要跨过预算暂停核对。
async function fourPageRecovery() {
  const f = await fixture();
  const pool = windowStreams();
  const api = () => f.directory.sessions("R", f.node().epoch);
  const sync = () => pool.sync(f.node(), api());
  const feeds = sync()!;
  async function follow(session: typeof row) {
    const feed = createFeed("R", session, api()!);
    feeds.set(session.sessionId, feed);
    const loading = feed.load(true);
    f.reply("session_history_page", { ...page(1, 5), sessionId: session.sessionId });
    f.reply("session_subagents_list", session === row ? side : { ...side, sessionId: session.sessionId, subagents: [] });
    await loading;
    return feed;
  }
  const other = await follow(second);
  const feed = await follow(row);
  const { model } = feed;
  const { index } = model;
  const version = index.version;
  const group = { ...recovery(), boundarySeq: 18 };
  group.requiredScopes.push({ subagentSessionId: "child", requiredFromTurn: 1, requiredThroughTurn: 4 });
  const child = (turnIndex: number, seq: number) => ({
    ...page(turnIndex, turnIndex), ...group, subagentSessionId: "child",
    items: page(seq, seq).items.map(item => ({ ...item, turnIndex, subagentSessionId: "child" })),
  });
  const pages = [
    { ...page(11, 15), ...group, nextCursorTurn: 8, nextContinuation: "older" },
    { ...page(6, 8), ...group },
    { ...child(1, 16), nextCursorTurn: 4, nextContinuation: "later" },
    child(4, 18),
  ];
  const start = f.commands().length;
  const requests = () => f.commands().slice(start);
  const previous = f.streams()[1]!;
  expect(previous.target).toMatchObject({ streamId: "s", resumeCursor: { generation: "g", lastEventSeq: 5 } });
  model.expandedScopes.add("child");
  f.send("stream_lagged", { notice: { generation: "g", watermarkEventSeq: 15 } }, 1);

  function unchanged() {
    expect(index.version).toBe(version);
    expect(index.snapshot().lastEventSeq).toBe(5);
    expect(index.range("child", 0, 4).total).toBe(0);
  }
  function checkPage(n: number) {
    expect(requests()).toHaveLength(n);
    const request = requests().at(-1)!;
    expect(request.command.action).toBe("session_history_page");
    expect(request.command.payload).toMatchObject({
      sessionId: "s", generation: "g", subagentSessionId: n <= 2 ? null : "child",
      direction: n <= 2 ? "backward_from_latest" : "forward_from_first",
      ...(n === 1 ? { recoveryAfterSeq: 5, targetSeq: 15, expandedScopes: ["child"] } : { recoveryId: "group" }),
    });
    expect(request.command.payload).not.toHaveProperty("cursorTurn");
    if (n === 2 || n === 4) expect(request.command.payload).toMatchObject({ continuation: n === 2 ? "older" : "later" });
    else expect(request.command.payload).not.toHaveProperty("continuation");
    return request.requestId;
  }
  async function respond(n: number, patch = {}) {
    checkPage(n);
    // 先排入观察任务，在恢复器让出执行时检查第 4 页尚未派发。
    const checkpoint = tick();
    f.reply("session_history_page", { ...pages[n - 1], ...patch });
    await checkpoint;
    unchanged();
    if (n === 3) {
      expect(model.mode).toBe("recovering");
      expect(model.recoveryBatches).toBe(1);
      expect(requests()).toHaveLength(3);
    }
  }
  function advanceOther(n: number) {
    f.send("stream_delta", { frame: { ...delta(n), streamId: second.sessionId } }, 0);
    expect(other.model.index.snapshot().lastEventSeq).toBe(n);
    expect(other.model.mode).toBe("following");
  }
  function finish() {
    pool.dispose();
    f.dispose();
    expect(f.frames.filter(({ frame }) => frame.type === "unsubscribe" &&
      frame.subscriptionId === previous.subscriptionId)).toHaveLength(1);
    expect(f.commands().every(c => ["session_list", "session_history_page", "session_subagents_list"]
      .includes(c.command.action))).toBe(true);
  }
  return { ...f, feed, model, pool, sync, requests, respond, checkPage, unchanged, advanceOther, finish, last: pages[3]! };
}

it.each([
  { label: "首个主域位置", at: 1, patch: { nextCursorTurn: 10 }, end: 2 },
  { label: "暂停前的子域位置", at: 3, patch: { nextCursorTurn: 3 }, end: 4 },
  { label: "末页多余轮游标", at: 4, patch: { nextCursorTurn: 5 }, end: 4 },
  { label: "末页重复主域令牌", at: 4, patch: { nextContinuation: "older" }, end: 4 },
  { label: "稀疏轮号吻合", at: 0, patch: {}, end: 4 },
])("IVW-009 多页补齐核对显式位置，$label", async ({ at, patch, end }) => {
  const f = await fourPageRecovery();
  for (let n = 1; n <= end; n++) {
    if (n === 4) await tick();
    await f.respond(n, n === at ? patch : {});
  }
  f.advanceOther(6);
  if (at) {
    expect(f.model.mode).toBe("gap");
    expect(f.requests()).toHaveLength(end);
    expect(f.streams()).toHaveLength(2);
    f.unchanged();
  } else {
    expect(f.requests().at(-1)?.command.action).toBe("session_subagents_list");
    f.reply("session_subagents_list", side);
    await tick();
    expect(f.model.mode).toBe("following");
    expect(f.model.index.range("child", 0, 4).items.map(item => item.turnIndex)).toEqual([1, 4]);
    expect(f.streams()[2]?.target.resumeCursor).toEqual({ generation: "g", lastEventSeq: 18 });
  }
  f.finish();
});

for (const { label, inFlight, restart } of [
  { label: "三页预算暂停", inFlight: false, restart: false },
  { label: "第 4 页成功迟到", inFlight: true, restart: false },
  { label: "第 4 页重读错误迟到", inFlight: true, restart: true },
]) {
  it.each(["stop", "disconnect", "revoke", "dispose", "generation"])(
    "IVW-009 " + label + "，%s 后旧恢复不能续读、提交或重订", async issue => {
      const f = await fourPageRecovery();
      for (let n = 1; n <= 3; n++) await f.respond(n);
      f.advanceOther(6);
      if (inFlight) await tick();
      const stale = inFlight ? f.checkPage(4) : null;
      const count = f.commands().length;
      if (issue === "stop") f.feed.stop();
      if (issue === "dispose") {
        f.pool.dispose();
        f.dispose();
        expect(f.handlers.size).toBe(0);
      }
      if (issue === "generation") {
        f.push([{ ...row, generation: "new" }, second]);
        f.sync();
        expect(f.model.history).toBeNull();
        expect(f.requests().at(-2)?.command.payload).toMatchObject({ generation: "new", cursorTurn: null });
      }
      if (issue === "disconnect" || issue === "revoke") {
        f.fire("remote-node-state", { ...f.snapshot, status: "disconnected", grantedScope: null,
          disconnectCategory: issue === "revoke" ? "auth_rejected" : "network_unreachable" });
        f.sync();
        expect(f.feed.disposed).toBe(true);
        expect(f.model.history).toBeNull();
      }
      await tick();
      expect(f.commands()).toHaveLength(count + (issue === "generation" ? 2 : 0));
      expect(f.streams()).toHaveLength(2);
      let current = f.feed;
      if (issue === "disconnect" || issue === "revoke") {
        f.fire("remote-node-state", { ...f.snapshot, connectionGeneration: 2 });
        await tick();
        f.reply("session_list", { sessions: [row] });
        await tick();
        const restored = f.sync()!;
        if (issue === "revoke") {
          expect(restored.has("s")).toBe(false);
          expect(f.commands()).toHaveLength(count + 1);
        } else {
          expect(f.commands()).toHaveLength(count + 3);
          current = restored.get("s")!;
          expect(current).not.toBe(f.feed);
        }
      }
      const fresh = issue === "generation" || issue === "disconnect";
      const generation = issue === "generation" ? "new" : "g";
      const replay = delta(4, 3, generation);
      if (fresh) {
        f.reply("session_history_page", page(1, 3, generation));
        f.reply("session_subagents_list", { ...side, generation });
        await tick();
        expect(f.streams()[2]?.target.resumeCursor).toEqual({ generation, lastEventSeq: 3 });
      }
      const before = f.commands().length;
      const { index } = current.model;
      const version = index.version;
      if (stale) f.deliver({ type: "command_result", requestId: stale, outcome: restart
        ? { status: "err", category: "internal_unavailable", message: "history_restart_required" }
        : { status: "ok", response: { action: "session_history_page", data: f.last } } });
      f.send("stream_delta", { frame: delta(19) }, 1);
      await tick();
      expect(f.commands()).toHaveLength(before);
      expect(f.streams()).toHaveLength(fresh ? 3 : 2);
      f.unchanged();
      expect(current.model.index).toBe(index);
      expect(index.version).toBe(version);
      if (issue === "stop" || issue === "generation") f.advanceOther(7);
      if (issue === "stop") expect(f.model.mode).toBe("snapshot");
      if (fresh) {
        expect(index.snapshot().lastEventSeq).toBe(3);
        for (let i = 0; i < 2; i++) f.send("stream_delta", { frame: replay }, 2);
        expect(current.model.mode).toBe("following");
        expect(index.read(null, "key3").item?.text).toBe("3!");
        expect(index.snapshot().lastEventSeq).toBe(4);
        for (const n of [5, 5, 6]) f.send("stream_delta", { frame: delta(n, 3, generation) }, 2);
        expect(index.read(null, "key3").item?.text).toBe("3!!!");
        expect(index.snapshot().lastEventSeq).toBe(6);
      }
      f.finish();
    });
}
