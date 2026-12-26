import { expect, it } from "vitest";
import { setup, row, side, second, tick } from "../support/session-bridge";
import { gateItems } from "../support/gate-data";
import { approvalsFor } from "../../apps/desktop/vue/actions/approval";
import { defaults } from "../../apps/desktop/vue/shared/questions";

const choose = { type: "choose" as const, optionId: "id 2" };
const submit = { type: "answer" as const, choices: [["a"], ["c", "d"]], note: " hello " };
const approved = { sessionId: "s", approvalId: "same", applied: true };
const answered = { sessionId: "s", elicitationId: "same", status: "submitted" };

function gateSnapshot(sessionId: string, generation: string) {
  const items = gateItems().filter(item => item.itemKey !== "b").map(item => ({ ...item, stamp: { ...item.stamp, generation } }));
  return {
    page: { sessionId, generation, items, boundarySeq: 10, persistedWatermarkSeq: 10, hasWriteGap: false,
      nextCursorTurn: null, nextContinuation: null, firstTurn: 1, lastTurn: 1, firstTurnComplete: true, lastTurnComplete: true },
    index: { sessionId, generation, subagents: side.subagents.map(entry => ({
      ...entry, parentSessionId: sessionId, parentTurnIndex: 1, parentAnchorSeq: 2,
    })) },
  };
}

it.each(["summary", "stream"])("VGAT-001 实时换代错位 %s", async order => {
  const f = await setup(true);
  const running = { ...row, isRunning: true };
  f.push([running]);
  const start = f.actions.read(running);
  function respond(generation: string) {
    const { page, index } = gateSnapshot(running.sessionId, generation);
    f.reply("session_history_page", page);
    f.reply("session_subagents_list", index);
  }
  respond("g");
  await start;
  const summary = () => { f.push([{ ...running, generation: "next" }]); f.actions.reconcile(); };
  const stream = async () => {
    const sub = f.frames.map(x => x.frame).find(x => x.type === "subscribe" && x.target.kind === "cursor_stream");
    if (sub?.type !== "subscribe") throw Error();
    f.deliver({ type: "stream_reset", subscriptionId: sub.subscriptionId, generation: "next" });
    respond("next");
    await tick();
  };
  if (order === "summary") summary();
  else await stream();
  const attempt = () => f.actions.approvals!.submit(f.s.timeline!.index.read(null, "a").item!, choose);
  const stale = attempt();
  expect(f.commands().filter(c => c.command.action === "approval_decide")).toHaveLength(0);
  await stale;
  if (order === "summary") await stream();
  else summary();
  const fresh = attempt();
  expect(f.commands().filter(c => c.command.action === "approval_decide")).toHaveLength(1);
  f.reply("approval_decide", approved);
  await fresh;
  f.dispose();
});

it("VGAT-001 子作用域待决经根会话提交", async () => {
  const f = await fixture();
  const index = f.s.timeline!.index;
  const card = { ...f.item("a").approvalCard!, approvalId: "child-gate", subagentSessionId: "child" };
  index.apply({ streamId: "s", mergeMode: "replace", stamp: { generation: "g", eventSeq: 12, anchorSeq: 12 },
    delta: { kind: "approval_card", itemKey: "child-gate", turnIndex: 1,
      subagentSessionId: "child", approvalCard: card } } as never);
  expect(index.read(null, "child-gate").item).toBeUndefined();
  const pending = f.gate.submit(index.read("child", "child-gate").item!, choose);
  expect(f.writes()[0]?.payload).toMatchObject({ sessionId: "s", approvalId: "child-gate" });
  f.reply("approval_decide", { ...approved, approvalId: "child-gate" });
  await pending;
  f.dispose();
});

async function fixture(remote = true) {
  const f = await setup(remote);
  async function open(target = row, generation = "g") {
    const task = f.actions.read(target);
    const { page, index } = gateSnapshot(target.sessionId, generation);
    f.reply("session_history_page", page);
    f.reply("session_subagents_list", index);
    await task;
    return { gate: f.actions.approvals!, item: (key: string) => f.s.timeline!.index.read(null, key).item! };
  }
  const first = await open();
  const writes = () => f.commands().filter(c => /^(approval|elicitation)_/.test(c.command.action)).map(c => c.command);
  return { ...f, ...first, open, writes };
}

it.each([false, true])("VGAT-001 本机和远程 %s", async remote => {
  const f = await fixture(remote);
  const { gate, item } = f;
  const pending = [gate.submit(item("a"), choose), gate.submit(item("q"), submit),
    gate.submit(item("web"), { type: "open" }), gate.submit(item("cancel"), { type: "cancel" })];
  f.reply("approval_decide", approved);
  f.reply("elicitation_respond", answered, false, 0);
  if (!remote) {
    f.reply("elicitation_open_url", { sessionId: "s", elicitationId: "web", opened: true });
    f.reply("elicitation_respond", { sessionId: "s", elicitationId: "cancel", status: "cancelled" });
  }
  await Promise.all(pending);
  const done = gate.submit(item("web"), { type: "complete" });
  if (!remote) f.reply("elicitation_respond", { ...answered, elicitationId: "web" });
  await done;
  expect(f.writes().map(c => c.action)).toEqual(["approval_decide", "elicitation_respond",
    ...remote ? [] : ["elicitation_open_url", "elicitation_respond", "elicitation_respond"]]);
  expect(f.writes()[0]?.payload).toEqual({ sessionId: "s", approvalId: "same",
    decision: { outcome: "selected", optionId: "id 2" } });
  for (const key of ["conflict", "unknown", "empty", "diag"]) await gate.submit(item(key), { type: "cancel" });
  expect(f.writes()).toHaveLength(remote ? 2 : 5);
  f.dispose();
});

it.each(["remote_notifier", "local_admin", "unknown"])("VGAT-001 无权连接 %s", async scope => {
  const f = await setup(false, undefined, scope);
  const remote = f.directory.nodes.value.find(n => n.nodeId === "R")!;
  expect(f.directory.sessions("R", remote.epoch)).toBeUndefined();
  expect(f.frames.some(x => x.id === "R")).toBe(false);
  f.dispose();
});

it.each(["switch", "gap", "recovering", "offline", "archived", "removed", "revoke", "generation", "stale", "aggregate"])(
  "VGAT-001 失效 %s", async mode => {
    const f = await fixture();
    const target = f.item("a");
    if (mode === "switch") await f.open(second);
    if (mode === "gap" || mode === "recovering") f.s.timeline!.mode = mode;
    if (mode === "archived") f.s.archived = true;
    if (mode === "removed") f.push([]);
    if (mode === "offline") f.fire("remote-node-state", { ...f.snapshot, status: "disconnected" });
    if (mode === "revoke") f.fire("remote-node-state", { ...f.snapshot, grantedScope: "remote_notifier" });
    if (mode === "generation") await f.open(row, "new");
    if (mode === "aggregate") {
      f.s.timeline!.index.apply({ streamId: "s", mergeMode: "replace",
        stamp: { generation: "g", anchorSeq: 12, eventSeq: 12 },
        delta: { itemKey: "winning", kind: "approval_card", turnIndex: 1,
          approvalCard: { ...target.approvalCard, status: "approved" } } } as never);
    }
    await f.gate.submit(mode === "stale" ? { ...target } : target, choose);
    expect(f.writes()).toEqual([]);
    f.dispose();
  });

it.each(["success", "reject", "unknown", "mismatch"])("VGAT-002 重复、乱序 %s", async mode => {
  const f = await fixture();
  const first = f.gate.submit(f.item("a"), choose);
  const question = f.gate.submit(f.item("q"), submit);
  await f.gate.submit(f.item("q"), submit);
  const b = await f.open(second);
  const other = b.gate.submit(b.item("a"), choose);
  f.reply("approval_decide", { ...approved, sessionId: "b" });
  await other;
  const again = await f.open();
  await again.gate.submit(f.item("a"), choose);
  await again.gate.submit(f.item("q"), submit);
  expect(f.writes()).toHaveLength(3);
  f.reply("elicitation_respond", answered);
  if (mode === "unknown") f.deliver({ type: "command_result", requestId: f.commands().find(c =>
    c.command.action === "approval_decide")!.requestId, outcome: { status: "err", category: "internal_unavailable",
    message: "private-marker" } });
  else f.reply("approval_decide", mode === "mismatch" ? { ...approved, sessionId: "b" } : approved, mode === "reject", 0);
  await Promise.all([question, first]);
  expect(again.gate.progress(f.item("q"))).toBe("accepted");
  expect(again.gate.progress(f.item("a"))).toBe(mode === "success" ? "accepted" : mode === "reject" ? "rejected" : "unknown");
  if (mode !== "reject") await again.gate.submit(f.item("a"), choose);
  expect(f.s.timeline!.index.gates.pendingApprovals).toHaveLength(1);
  await again.gate.submit(f.item("q"), submit);
  expect(f.writes()).toHaveLength(3);
  f.dispose();
});

it.each(["delete", "generation", "reconnect"])("VGAT-002 旧成功 %s", async mode => {
  const f = await fixture();
  const request = f.gate.submit(f.item("a"), choose);
  if (mode === "delete") {
    f.push([]);
    approvalsFor(f.directory.sessions("R", f.node().epoch)!).retain(new Set());
    f.actions.reconcile();
    f.push([row]);
  }
  if (mode === "reconnect") {
    const old = f.directory.sessions("R", f.node().epoch)!;
    f.fire("remote-node-state", { ...f.snapshot, connectionGeneration: 2 });
    await tick();
    f.reply("session_list", { sessions: [row] });
    await tick();
    const fresh = f.directory.sessions("R", f.node().epoch)!;
    expect(approvalsFor(fresh)).not.toBe(approvalsFor(old));
    await request;
  } else {
    const fresh = await f.open(row, mode === "generation" ? "new" : "g");
    f.reply("approval_decide", approved);
    await request;
    expect(fresh.gate.progress(f.item("a"))).toBeUndefined();
  }
  f.dispose();
});

it.each(["missing", "blank", "note", "forbidden", "limit", "over", "skip", "invalid"])("VGAT-003 %s", async mode => {
  const f = await fixture();
  const item = f.item(mode === "forbidden" ? "skip" : "q");
  const card = item.elicitationCard!;
  expect(defaults(card)).toEqual([["a"], []]);
  const note = mode === "limit" || mode === "over" ? " 中" + "x".repeat(mode === "limit" ? 16381 : 16382) + " "
    : mode === "blank" || mode === "missing" ? " " : " details ";
  const choices = mode === "forbidden" ? submit.choices : mode === "missing" ? [["a"]] :
    mode === "invalid" ? [["a", "b"], []] : [[], []];
  const task = f.gate.submit(item, mode === "skip" ? { type: "cancel" } : { type: "answer", choices, note });
  if (["missing", "blank", "over", "invalid"].includes(mode)) expect(f.writes()).toHaveLength(0);
  else {
    const decision = mode === "skip" ? { kind: "cancelled" } : { kind: "submit",
      answers: ["one", "two"].map((questionId, i) => ({ questionId, selectedOptionIds: choices[i] })),
      customNote: mode === "forbidden" ? null : note.trim() };
    expect(f.writes()[0]?.payload).toEqual({ sessionId: "s", elicitationId: card.elicitationId, decision });
    f.reply("elicitation_respond", { ...answered, elicitationId: card.elicitationId,
      status: mode === "skip" ? "cancelled" : "submitted" });
  }
  await task;
  f.dispose();
});
