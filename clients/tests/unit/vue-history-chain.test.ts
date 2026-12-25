import { expect, it, vi } from "vitest";
import { childPage } from "../../apps/desktop/vue/actions/child-page";
import { createFeed } from "../../apps/desktop/vue/actions/streams";
import { history, isStream, row, setup, side, tick } from "../support/session-bridge";

const children = { ...side, subagents: side.subagents.map(entry => ({ ...entry, hasHistory: true })) };

async function fixture(scope: string | null, rootGap = false) {
  const f = await setup(true);
  const api = f.directory.sessions("R", f.node().epoch)!;
  const feed = createFeed("R", row, api);
  const { model } = feed;
  if (scope) {
    const load = feed.load(false);
    f.reply("session_history_page", { ...history(), hasWriteGap: rootGap });
    f.reply("session_subagents_list", children);
    await load;
  }
  const requests = () => f.commands().filter(c => c.command.action === "session_history_page");
  const read = async () => {
    if (scope) return childPage(api, model, scope, new AbortController().signal);
    if (!model.history) {
      const load = feed.load(false);
      f.reply("session_subagents_list", children);
      await load;
    } else await feed.earlier();
    return !model.readError;
  };
  const rows = () => model.index.range(scope, 0, 8).items.map(item => item.anchorSeq);
  const position = () => scope ? model.history?.subagentTimelines[scope]?.nextContinuation :
    model.history?.mainNextContinuation;
  const respond = (page: object, index = -1) => f.reply("session_history_page", page, false, index);
  const request = () => requests().at(-1)!.command.payload;
  const finish = () => {
    expect(f.frames.some(entry => isStream(entry.frame))).toBe(false);
    expect(f.commands().every(c => ["session_list", "session_history_page", "session_subagents_list"]
      .includes(c.command.action))).toBe(true);
    feed.dispose();
    f.dispose();
  };
  return { model, requests, read, rows, position, respond, request, finish, deliver: f.deliver, earlier: feed.earlier };
}

for (const scope of [null, "child"]) {
  const label = scope ? "子域正序" : "主域倒序";
  const direction = scope ? "forward_from_first" : "backward_from_latest";
  const cursor = scope ? 8 : 0;
  const piece = (n: number, gap = true) => {
    const turnIndex = n === 4 ? cursor : 4;
    const seq = scope ? n + 3 : 7 - n;
    const first = n === 1 || n === 4;
    const complete = n >= 3;
    return {
      sessionId: "s", generation: "g", subagentSessionId: scope, hasWriteGap: gap,
      boundarySeq: 11, persistedWatermarkSeq: 12, firstTurn: turnIndex, lastTurn: turnIndex,
      firstTurnComplete: scope ? first : complete, lastTurnComplete: scope ? complete : first,
      nextCursorTurn: n === 3 ? cursor : null, nextContinuation: n === 4 ? null : "part-" + n,
      items: [{ itemKey: "same", kind: "assistant_message", turnIndex, text: String(seq),
        isComplete: true, mergeMode: "replace", subagentSessionId: scope,
        stamp: { generation: "g", eventSeq: seq, anchorSeq: seq } }],
    };
  };

  it.each([false, true])("IVW-008 " + label + " 拆轮结束时仅使用下一轮游标，写入缺口 %s", async gap => {
    const f = await fixture(scope);
    const applied = f.model.history?.lastEventSeq ?? 0;
    let reading = f.read();
    for (let i = 1; i <= 3; i++) {
      const count = f.requests().length;
      f.respond(piece(i, gap));
      if (gap || i === 3) {
        expect(await reading).toBe(true);
        expect(f.requests()).toHaveLength(count);
        expect(f.rows()).toHaveLength(i);
        expect(f.model.history?.lastEventSeq).toBe(!scope && !gap ? 11 : applied);
      } else {
        await tick();
        expect(f.rows()).toHaveLength(0);
      }
      if (i < 3) {
        if (gap) reading = f.read();
        expect(f.request()).toMatchObject({ direction, generation: "g", continuation: "part-" + i });
        expect(f.request()).not.toHaveProperty("cursorTurn");
      }
    }
    expect(f.position()).toBeNull();
    const next = f.read();
    expect(f.request()).toMatchObject({ direction, cursorTurn: cursor });
    expect(f.request()).not.toHaveProperty("continuation");
    f.respond(piece(4, gap));
    expect(await next).toBe(true);
    expect(f.rows()).toEqual(scope ? [4, 5, 6, 7] : [3, 4, 5, 6]);
    expect(f.model.history?.lastEventSeq).toBe(!scope && !gap ? 11 : applied);
    if (gap) {
      if (scope) expect(f.model.history?.subagentTimelines[scope]?.hasWriteGap).toBe(true);
      else expect(f.model.mode).toBe("gap");
    }
    f.finish();
  });

  it.each(["first", "flag", "turn", "anchor", "boundary", "gap", "repeat", "expired"])(
    "IVW-009 " + label + " 缺口分片拒绝错位或失效的 %s，原位置可显式续读", async issue => {
      const f = await fixture(scope);
      const applied = f.model.history?.lastEventSeq ?? 0;
      const incoming = scope ? "firstTurnComplete" : "lastTurnComplete";
      const first = f.read();
      if (issue === "first") {
        f.respond({ ...piece(1), [incoming]: false });
        expect(await first).toBe(false);
        expect(f.rows()).toHaveLength(0);
        f.finish();
        return;
      }
      f.respond(piece(1));
      expect(await first).toBe(true);
      const initial = f.rows();
      const next = f.read();
      const count = f.requests().length;
      const page = piece(2);
      if (issue === "turn") page.firstTurn = page.lastTurn = page.items[0]!.turnIndex = 3;
      if (issue === "anchor") page.items[0]!.stamp = piece(1).items[0]!.stamp;
      if (issue === "flag") page[incoming] = true;
      if (issue === "boundary") page.boundarySeq = 12;
      if (issue === "gap") page.hasWriteGap = false;
      if (issue === "repeat") page.nextContinuation = "part-1";
      if (issue === "expired") f.deliver({ type: "command_result", requestId: f.requests().at(-1)!.requestId,
        outcome: { status: "err", category: "internal_unavailable", message: "history_restart_required" } });
      else f.respond(page);
      expect(await next).toBe(false);
      expect(f.requests()).toHaveLength(count);
      expect(f.rows()).toEqual(initial);
      expect(f.position()).toBe("part-1");
      const retry = f.read();
      expect(f.request()).toMatchObject({ direction, continuation: "part-1" });
      f.respond(piece(2));
      expect(await retry).toBe(true);
      expect(f.rows()).toHaveLength(2);
      expect(f.model.history?.lastEventSeq).toBe(applied);
      f.finish();
    });
}

it("VAGT-001 主历史有写入缺口时仍能显式读取子页，主域和子域的进度互不影响", async () => {
  const f = await fixture("child", true);
  const previous = f.requests().length;
  const read = f.read();
  expect(f.requests()).toHaveLength(previous + 1);
  expect(f.request()).toMatchObject({ subagentSessionId: "child", direction: "forward_from_first", cursorTurn: null });
  const page = history("child", null);
  f.respond({ ...page, subagentSessionId: "child", items: page.items.map(item => ({ ...item, subagentSessionId: "child" })) });
  expect(await read).toBe(true);
  expect(f.rows()).toEqual([1]);
  expect(f.model.history).toMatchObject({ mainNextCursorTurn: 8, hasWriteGap: true, lastEventSeq: 0 });
  expect(f.model.mode).toBe("gap");
  f.finish();
});

it("VAGT-001 已暂停同步时，主域翻页不使同时读取的子页失效", async () => {
  const f = await fixture("child", true);
  const child = f.read();
  const older = f.earlier();
  expect(f.request()).toMatchObject({ cursorTurn: 8, direction: "backward_from_latest" });
  f.respond({ ...history("first", null), hasWriteGap: true });
  await older;
  const page = history("child", null);
  f.respond({ ...page, hasWriteGap: true, subagentSessionId: "child",
    items: page.items.map(item => ({ ...item, subagentSessionId: "child" })) }, -2);
  expect(await child).toBe(true);
  expect(f.model.history?.mainItems.map(item => item.anchorSeq)).toEqual([1, 2]);
  expect(f.rows()).toEqual([1]);
  expect(f.model.history).toMatchObject({ mainNextCursorTurn: null, hasWriteGap: true, lastEventSeq: 0 });
  expect(f.model.mode).toBe("gap");
  f.finish();
});

for (const scope of [null, "child"] as const) {
  it("VSMS-004/VSMS-005 " + (scope ? "子域正序" : "主域倒序") + " 完整轮同时带游标与令牌后逾 30 秒仍仅用游标翻页", async () => {
    const f = await fixture(scope);
    const direction = scope ? "forward_from_first" : "backward_from_latest";
    const cursor = scope ? 8 : 0;
    const first = f.read();
    f.respond({
      sessionId: "s", generation: "g", subagentSessionId: scope, hasWriteGap: false,
      boundarySeq: 11, persistedWatermarkSeq: 12, firstTurn: 4, lastTurn: 4,
      firstTurnComplete: true, lastTurnComplete: true,
      nextCursorTurn: cursor, nextContinuation: "ephemeral-30s-token",
      items: [{
        itemKey: "t4", kind: "assistant_message", turnIndex: 4, text: "complete-turn",
        isComplete: true, mergeMode: "replace", subagentSessionId: scope,
        stamp: { generation: "g", eventSeq: 5, anchorSeq: 5 },
      }],
    });
    expect(await first).toBe(true);
    expect(f.position()).toBeNull();

    // 推进时钟超过 30 秒短期令牌 TTL 后点击下一页：只传 nextCursorTurn，不传已过期的 continuation
    vi.useFakeTimers({ toFake: ["Date"] });
    try {
      vi.advanceTimersByTime(31_000);
      const next = f.read();
      expect(f.request()).toMatchObject({ direction, cursorTurn: cursor });
      expect(f.request()).not.toHaveProperty("continuation");
      f.respond({
        sessionId: "s", generation: "g", subagentSessionId: scope, hasWriteGap: false,
        boundarySeq: 11, persistedWatermarkSeq: 12, firstTurn: cursor, lastTurn: cursor,
        firstTurnComplete: true, lastTurnComplete: true,
        nextCursorTurn: null, nextContinuation: null,
        items: [{
          itemKey: "t-next", kind: "assistant_message", turnIndex: cursor, text: "after-30s",
          isComplete: true, mergeMode: "replace", subagentSessionId: scope,
          stamp: { generation: "g", eventSeq: scope ? 7 : 3, anchorSeq: scope ? 7 : 3 },
        }],
      });
      expect(await next).toBe(true);
      expect(f.rows()).toEqual(scope ? [5, 7] : [3, 5]);
    } finally {
      vi.useRealTimers();
    }
    f.finish();
  });
}
