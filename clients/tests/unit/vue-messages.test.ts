import { expect, it } from "vitest";
import { fixture } from "../support/turn";
import type { ClientFrame } from "@auriga/contract-client";
import { isStream, row, second, side as childIndex, tick } from "../support/session-bridge";
import { editable, messageTime } from "../../apps/desktop/vue/shared/messages";

const supports = { supportsRevert: true, supportsEffort: true, supportedEfforts: ["deep"] };
const reply = { sessionId: "s", generation: "new", revertedToTurnIndex: 2, filesystemUnchanged: true };
function page(generation: string, gap = false, pending = false) {
  const prior = { itemKey: "prior", kind: "assistant_message", text: "retained", turnIndex: 1, isComplete: true, mergeMode: "replace",
    stamp: { generation, anchorSeq: 1, eventSeq: 1 } };
  const item = { itemKey: "a", kind: "user_prompt", text: "input", turnIndex: 2, isComplete: true, mergeMode: "replace",
    stamp: { generation, anchorSeq: 2, eventSeq: 2 } };
  const question = { ...item, kind: "elicitation_card", itemKey: "q", stamp: { generation, anchorSeq: 3, eventSeq: 3 },
    elicitationCard: { elicitationId: "q", status: "pending", questions: [] } };
  const items = generation !== "g" ? [prior] : pending ? [prior, item, question] : [prior, item];
  return { generation, sessionId: "s", nextCursorTurn: null, nextContinuation: null, items,
    boundarySeq: items.length, persistedWatermarkSeq: items.length, hasWriteGap: gap,
    firstTurn: 1, lastTurn: items.at(-1)!.turnIndex, firstTurnComplete: true, lastTurnComplete: true };
}
async function setup(gap = false, pending = false) {
  const f = await fixture();
  f.update({ capabilities: supports });
  const load = f.feed.load(false);
  f.reply("session_history_page", page("g", gap, pending));
  f.reply("session_subagents_list", { sessionId: "s", generation: "g", subagents: [] });
  await load;
  const original = f.feed.model.index.read(null, "a").item!;
  const send = () => f.turn.revision.send(original, "g", "edit");
  return { ...f, original, send };
}

it("VMSG-001 本地时间和缺失值", () => {
  expect(messageTime(new Date(2026, 0, 3, 4, 5).getTime())).toBe("01-03 04:05");
  expect(messageTime(null)).toBe("");
  expect(messageTime(NaN)).toBe("");
});

it("VMSG-002 权限、轮次、忙碌和原消息复核", async () => {
  const f = await setup();
  expect(editable(f.original)).toBe(true);
  for (const bad of [{ turnIndex: -1 }, { turnIndex: 0.5 }, { promptStatus: "cancelled_queued" },
    { promptStatus: "unknown" }, { subagentSessionId: "child" }, { kind: "assistant_message" }]) {
    expect(editable({ ...f.original, ...bad })).toBe(false);
  }
  expect(await f.turn.revision.send({ ...f.original }, "g", "new")).toBe(false);
  for (const change of [{ isRunning: true }, { queuedInputs: 1 }, { pendingApprovals: 1 },
    { generation: "changed" }, { capabilities: {} }]) {
    f.update({ capabilities: supports, ...change });
    expect(await f.send()).toBe(false);
  }
  f.update({ capabilities: supports });
  f.turn.unbind();
  expect(await f.send()).toBe(false);
  expect(f.commands("session_revert")).toHaveLength(0);
  f.finish();
});

for (const reason of ["gap", "question"]) it("VMSG-002 阻止回退 " + reason, async () => {
  const f = await setup(reason === "gap", reason === "question");
  expect(await f.send()).toBe(false);
  expect(f.commands("session_revert")).toHaveLength(0);
  f.finish();
});

for (const test of ["session", "generation", "disk", "turn", "reject", "leave", "disconnect"]) {
  it("VMSG-003 回退异常与切换 " + test, async () => {
    const f = await setup();
    const result = f.send();
    if (test === "leave") {
      f.turn.unbind();
      const other = f.open("b");
      await other.ready;
      other.turn.edit("other");
    }
    if (test === "disconnect") f.turns.sync({ ...f.node(), status: "disconnected" });
    f.reply("session_revert", {
      sessionId: test === "session" ? "b" : "s", generation: test === "generation" ? "g" : "new",
      revertedToTurnIndex: test === "turn" ? 1 : 2, filesystemUnchanged: test !== "disk",
    }, test === "reject");
    await tick();
    expect(f.commands("session_list")).toHaveLength(1);
    await result;
    expect(f.commands("session_prompt")).toHaveLength(0);
    if (test !== "disconnect") {
      expect(f.state.uncertain).toBe(test !== "reject");
      expect(f.state.revisionText).toBe("edit");
    }
    f.finish();
  });
}

it("VMSG-003 先收到在线重置，迟到旧读取不覆盖重发", async () => {
  const f = await setup();
  f.feed.start();
  const sub = f.frames.map(x => x.frame).find(x => x.type === "subscribe" && x.target.kind === "cursor_stream");
  if (sub?.type !== "subscribe") throw Error();
  const done = f.send();
  f.deliver({ type: "stream_reset", subscriptionId: sub.subscriptionId, generation: "new" });
  f.update({ generation: "new", capabilities: supports });
  f.reply("session_revert", reply);
  await tick();
  f.reply("session_list", { sessions: [{ ...row, generation: "new", capabilities: supports }, second] });
  f.reply("session_history_page", page("new"));
  f.reply("session_subagents_list", { sessionId: "s", generation: "new", subagents: [] });
  await tick();
  expect(f.commands("session_prompt")).toHaveLength(0);
  expect(f.commands("session_subagents_list")).toHaveLength(5);
  f.reply("session_subagents_list", { sessionId: "s", generation: "new", subagents: [] });
  await tick();
  expect(f.commands("session_prompt")).toHaveLength(1);
  f.reply("session_prompt", { sessionId: "s", runId: "run" });
  await done;
  f.reply("session_history_page", page("g"), false, -2);
  f.reply("session_subagents_list", { sessionId: "s", generation: "g", subagents: [] }, false, -3);
  await tick();
  expect(f.feed.model.index.generation).toBe("new");
  expect(f.feed.model.index.range(null, 0, 10).items.map(item => item.text)).toEqual(["retained"]);
  expect(f.feed.following).toBe(true);
  f.finish();
});

for (const test of ["ok", "unset", "changed", "busy", "mismatch", "gap", "fail", "reject", "unknown", "left"]) {
  it("VMSG-003 换代重读、明确选项与失败保留 " + test, async () => {
    const f = await setup();
    f.turn.edit("draft");
    f.turn.cite("a.ts", 1, 2, "");
    await f.turn.attach(new File(["content"], "a.txt"));
    if (test !== "unset") f.turn.effort("deep");
    const result = f.send();
    expect(await f.send()).toBe(false);
    expect(f.commands("session_revert").map(c => c.command.payload)).toEqual([{ sessionId: "s", beforeTurnIndex: 2 }]);
    f.reply("session_revert", reply);
    await tick();
    expect(f.commands("session_prompt")).toHaveLength(0);
    const capabilities = test === "changed" ? { ...supports, supportedEfforts: [] } : supports;
    const next = { ...row, generation: "new", capabilities, isRunning: test === "busy" };
    f.reply("session_list", { sessions: [next, second] });
    await tick();
    f.sync();
    if (test === "left") f.turn.unbind();
    expect(f.commands("session_history_page").at(-1)?.command.payload).toMatchObject({ generation: "new" });
    f.reply("session_history_page", page(test === "mismatch" ? "wrong" : "new", test === "gap"), test === "fail");
    f.reply("session_subagents_list", { sessionId: "s", generation: "new", subagents: [] });
    await tick();
    const dispatch = ["ok", "unset", "changed", "reject", "unknown"].includes(test);
    expect(f.commands("session_prompt")).toHaveLength(0);
    if (dispatch) {
      expect(f.commands("session_subagents_list")).toHaveLength(4);
      f.reply("session_subagents_list", { sessionId: "s", generation: "new", subagents: [] });
      await tick();
    }
    expect(f.commands("session_prompt").map(c => c.command.payload)).toEqual(dispatch ? [{
      sessionId: "s", text: "edit", attachmentBlobIds: [], ...(["changed", "unset"].includes(test) ? {} : { effort: "deep" }),
    }] : []);
    if (dispatch) f.reply("session_prompt", { sessionId: test === "unknown" ? "b" : "s", runId: "run" }, test === "reject");
    await result;
    expect(f.state.text).toBe("draft");
    expect(f.state.references).toEqual(["a.ts:L1-L2"]);
    expect(f.state.attachments).toHaveLength(1);
    expect(f.state.revisionText).toBe(["ok", "unset", "changed"].includes(test) ? "" : "edit");
    expect(f.state.uncertain).toBe(!dispatch || test === "unknown");
    f.finish();
  });
}

function promptLength(text: string) {
  return new TextEncoder().encode(JSON.stringify({
    type: "command", requestId: "0".repeat(36), command: { action: "session_prompt", payload: {
      sessionId: "s", text, attachmentBlobIds: [], effort: "deep",
    } },
  })).length;
}

it.each([262143, 262144, 262145])("IVW-010 使用实际请求号预检完整 UTF-8 帧 %i 字节", async bytes => {
  const f = await setup();
  const base = '  中文"\\\n ';
  const text = base + "a".repeat(bytes - promptLength(base)) + " ";
  const input = text.slice(0, -2) + " ";
  expect(promptLength(input)).toBe(bytes);
  f.turn.effort("deep");
  const result = f.turn.revision.send(f.original, "g", input);
  if (bytes > 262144) {
    expect(f.commands("session_revert")).toHaveLength(0);
    expect(f.commands("session_prompt")).toHaveLength(0);
    expect(f.state.revisionText === input).toBe(true);
    expect(f.state.notice).toContain("未回退");
    await result;
    f.finish();
    return;
  }
  f.reply("session_revert", reply);
  await tick();
  f.reply("session_list", { sessions: [{ ...row, generation: "new", capabilities: supports }] });
  await tick();
  f.sync();
  f.reply("session_history_page", page("new"));
  f.reply("session_subagents_list", { sessionId: "s", generation: "new", subagents: [] });
  await tick();
  expect(f.commands("session_prompt")).toHaveLength(0);
  f.reply("session_subagents_list", { sessionId: "s", generation: "new", subagents: [] });
  await tick();
  const sent = f.commands("session_prompt");
  expect(sent).toHaveLength(1);
  expect(new TextEncoder().encode(JSON.stringify(sent[0])).length).toBe(bytes);
  const { command } = sent[0]!;
  expect(command.action === "session_prompt" && command.payload.text === input).toBe(true);
  f.reply("session_prompt", { sessionId: "s", runId: "run" });
  await result;
  f.finish();
});

it.each(["ok", "new-draft", "denied", "closed", "failed", "stale", "busy", "invalid", "cut", "empty-generation",
  "watermark", "boundary", "both", "child-before", "child-after", "child-both", "nonempty", "delta"])(
  "IVW-010 第零轮完整空页与订阅次序 %s", async issue => {
    const f = await setup();
    const ready = f.feed.load(false);
    const root = { ...page("g"), firstTurn: 0, lastTurn: 0,
      items: [{ ...page("g").items[1]!, turnIndex: 0 }] };
    f.reply("session_history_page", root);
    const side = { sessionId: "s", generation: "new", subagents: [] };
    f.reply("session_subagents_list", { ...side, generation: "g" });
    await ready;
    const original = f.feed.model.index.read(null, "a", 2).item!;
    const send = f.bridge.send;
    let release!: () => void;
    let fail!: (error: Error) => void;
    const waiting = new Promise<void>((done, reject) => { release = done; fail = reject; });
    f.bridge.send = async (nodeId: string | null, frame: ClientFrame, generation?: number) => {
      if (nodeId === null) await send(null, frame);
      else if (generation !== undefined) await send(nodeId, frame, generation);
      else throw Error("远端帧缺少代次");
      if (frame.type === "subscribe" && frame.target.kind === "cursor_stream") await waiting;
    };
    const done = f.turn.revision.send(original, "g", "  编辑  ");
    expect(f.commands("session_revert")[0]?.command.payload).toMatchObject({ beforeTurnIndex: 0 });
    f.reply("session_revert", { ...reply, revertedToTurnIndex: 0 });
    await tick();
    f.reply("session_list", { sessions: [{ ...row, generation: "new", capabilities: supports }] });
    await tick();
    f.sync();
    const sides = f.commands("session_subagents_list").length;
    const before = issue === "child-before" || issue === "child-both";
    const after = issue === "child-after" || issue === "child-both";
    const boundary = ["boundary", "both"].includes(issue) ? 1 : 0;
    const watermark = ["watermark", "both"].includes(issue) ? 1 : 0;
    f.reply("session_history_page", { ...page("new"), firstTurn: null, lastTurn: null,
      generation: issue === "empty-generation" ? null : "new",
      firstTurnComplete: issue !== "cut", boundarySeq: boundary, persistedWatermarkSeq: watermark, items: [],
      ...(issue === "nonempty" && page("new")) });
    f.reply("session_subagents_list", before ? { ...side, subagents: childIndex.subagents } : side);
    await tick();
    expect(f.commands("session_prompt")).toHaveLength(0);
    expect(f.commands("session_subagents_list")).toHaveLength(sides);
    const sub = f.frames.map(x => x.frame).findLast(isStream);
    if (!before && !["cut", "empty-generation", "nonempty", "watermark", "boundary", "both"].includes(issue)) {
      expect(sub?.target.resumeCursor).toEqual({ generation: "new", lastEventSeq: 0 });
      if (issue === "new-draft") {
        f.turn.edit("刷新期间的新稿");
        await f.turn.submit();
        expect(f.state.text).toBe("刷新期间的新稿");
        expect(f.commands("session_prompt")).toHaveLength(0);
      }
      if (issue === "failed") fail(new Error("private-marker"));
      else release();
      await tick();
      if (issue !== "failed") {
        expect(f.commands("session_subagents_list")).toHaveLength(sides + 1);
        if (issue === "closed" || issue === "denied") {
          f.deliver({ type: issue === "denied" ? "subscription_rejected" : "subscription_closed",
            subscriptionId: sub!.subscriptionId, reason: "unknown", category: "unauthorized", message: "private-marker" });
        }
        if (issue === "busy") f.update({ generation: "new", isRunning: true, capabilities: supports });
        if (issue === "delta") f.deliver({ type: "stream_delta", subscriptionId: sub!.subscriptionId, frame: {
          streamId: "s", stamp: { generation: "new", eventSeq: 1, anchorSeq: 1 }, mergeMode: "replace",
          delta: { itemKey: "concurrent", turnIndex: 0, kind: "assistant_message", textDelta: "one", isComplete: true },
        } });
        f.reply("session_subagents_list", { ...side, generation: issue === "stale" ? "old" : "new",
          subagents: after ? childIndex.subagents : [] }, issue === "invalid");
        await tick();
      }
    } else expect(sub).toBeUndefined();
    const ok = ["ok", "new-draft"].includes(issue);
    expect(f.commands("session_prompt")).toHaveLength(ok ? 1 : 0);
    if (ok) f.reply("session_prompt", { sessionId: "s", runId: "run" });
    await done;
    if (issue === "new-draft") expect(f.state.text).toBe("刷新期间的新稿");
    if (!ok) {
      expect([f.state.text, f.state.revisionText]).toContain("  编辑  ");
      expect(f.state.notice).not.toContain("private-marker");
      expect(f.state.notice).toContain("未重新发送");
    }
    expect(f.commands("session_revert")).toHaveLength(1);
    f.finish();
  });
