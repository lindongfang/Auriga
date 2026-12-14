import { expect, it } from "vitest";
import { fixture } from "../support/turn";
import { row, second, tick } from "../support/session-bridge";
import { editable, messageTime } from "../../apps/desktop-workbench/vue/shared/messages";

const supports = { supportsRevert: true, supportsEffort: true, supportedEfforts: ["deep"] };
const reply = { sessionId: "s", generation: "new", revertedToTurnIndex: 2, filesystemUnchanged: true };
function page(generation: string, gap = false, pending = false) {
  const item = { itemKey: "a", kind: "user_prompt", text: "input", turnIndex: 2, isComplete: true,
    stamp: { generation, anchorSeq: 1, eventSeq: 1 } };
  return { generation, sessionId: "s", nextCursorTurn: null, persistedWatermarkSeq: 2, boundarySeq: 2, firstTurnComplete: true, lastTurnComplete: true, hasWriteGap: gap,
    items: generation !== "g" ? [] : pending ? [item, { ...item, kind: "elicitation_card", itemKey: "q",
      stamp: { generation, anchorSeq: 2, eventSeq: 2 },
      elicitationCard: { elicitationId: "q", status: "pending", questions: [] } }] : [item] };
}
async function setup(gap = false, pending = false) {
  const f = await fixture();
  f.update({ capabilities: supports });
  const load = f.feed.load(false);
  f.reply("session_history_page", page("g", gap, pending));
  f.reply("session_subagents_list", { sessionId: "s", generation: "g", subagents: [] });
  await load;
  const original = f.feed.model.index.read(null, "a").item!;
  if (!gap && !pending) await f.turn.revision.begin(original, "g");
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
  f.reply("session_subagents_list", { sessionId: "s", generation: "new", subagents: [] });
  await tick();
  expect(f.commands("session_prompt")).toHaveLength(1);
  f.reply("session_prompt", { sessionId: "s", runId: "run" });
  await done;
  f.reply("session_history_page", page("g"), false, -2);
  f.reply("session_subagents_list", { sessionId: "s", generation: "g", subagents: [] }, false, -2);
  await tick();
  expect(f.feed.model.index.generation).toBe("new");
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
    const dispatch = ["ok", "unset", "reject", "unknown"].includes(test);
    if (dispatch || test === "changed") { f.reply("session_subagents_list", { sessionId: "s", generation: "new", subagents: [] }); await tick(); }
    expect(f.commands("session_prompt").map(c => c.command.payload)).toEqual(dispatch ? [{
      sessionId: "s", text: "edit", attachmentBlobIds: [], ...(test === "unset" ? {} : { effort: "deep" }),
    }] : []);
    if (dispatch) f.reply("session_prompt", { sessionId: test === "unknown" ? "b" : "s", runId: "run" }, test === "reject");
    await result;
    if (test === "changed") expect(f.state.notice).toContain("推理强度");
    expect(f.state.text).toBe("draft");
    expect(f.state.references).toEqual(["a.ts:L1-L2"]);
    expect(f.state.attachments).toHaveLength(1);
    expect(f.state.revisionText).toBe(["ok", "unset"].includes(test) ? "" : "edit");
    expect(f.state.uncertain).toBe(!dispatch || test === "unknown");
    f.finish();
  });
}

it("DTL-02 确认回退后历史重读失败仅向原目标空草稿回填", async () => {
  const f = await setup();
  const result = f.turn.revision.send(f.original, "g", "  unsent  ");
  f.reply("session_revert", reply);
  await tick();
  f.reply("session_list", { sessions: [{ ...row, generation: "new", capabilities: supports }, second] });
  await tick();
  f.sync();
  f.reply("session_history_page", {}, true);
  f.reply("session_subagents_list", { sessionId: "s", generation: "new", subagents: [] });
  await result;
  expect(f.commands("session_revert")).toHaveLength(1);
  expect(f.commands("session_prompt")).toHaveLength(0);
  expect(f.state.text).toBe("  unsent  ");
  expect(f.state.revisionText).toBe("");
  f.finish();
});
