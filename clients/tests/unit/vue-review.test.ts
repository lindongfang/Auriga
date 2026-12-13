import { expect, it } from "vitest";
import { fixture } from "../support/turn";
import { history, side, tick } from "../support/session-bridge";
import { reviewTarget, type ReviewForm } from "../../apps/desktop-workbench/vue/shared/native-review";

const form: ReviewForm = { kind: "custom", branch: " main ", title: " ", sha: " abc ",
  instructions: "  review\n    scope  \n" };
const supported = { capabilities: { supportsReview: true } };
const ack = { sessionId: "s", generation: "g", runId: "run" };

it("VREV-001 复核能力、待决和当前会话", async () => {
  const f = await fixture();
  const blocked = () => expect(f.turn.review(form)).not.toBe("");
  blocked();
  for (const busy of [{ pendingApprovals: 1 }, { queuedInputs: 1 }, { isRunning: true }]) {
    f.update({ ...supported, ...busy });
    blocked();
  }
  f.update(supported);
  expect(f.turn.reviewBlock()).toBe("");
  const load = f.feed.load(false);
  const page = history();
  f.reply("session_history_page", { ...page, items: [{ ...page.items[0], kind: "elicitation_card",
    elicitationCard: { elicitationId: "q", status: "pending", questions: [] } }] });
  f.reply("session_subagents_list", side);
  await load;
  expect(f.turn.reviewBlock()).toContain("待回答");
  blocked();
  f.turn.unbind();
  blocked();
  expect(f.commands("session_review")).toHaveLength(0);
  f.finish();
});

it("VREV-002 结构化目标只保留对应字段", () => {
  expect(reviewTarget({ ...form, kind: "uncommittedChanges" })).toEqual({ type: "uncommittedChanges" });
  expect(reviewTarget({ ...form, kind: "commit" })).toEqual({ type: "commit", sha: "abc" });
  expect(reviewTarget({ ...form, kind: "commit", title: " fix " })).toEqual({ type: "commit", sha: "abc", title: "fix" });
  expect(reviewTarget({ ...form, kind: "baseBranch" })).toEqual({ type: "baseBranch", branch: "main" });
  expect(reviewTarget(form)).toEqual({ type: "custom", instructions: form.instructions });
  expect(typeof reviewTarget({ ...form, instructions: "\n " })).toBe("string");
});

for (const result of [ack, { ...ack, sessionId: "wrong" }, { ...ack, runId: " " }, { ...ack, generation: "wrong" }]) {
  it("VREV-003 确认归属、保留草稿与附件 " + JSON.stringify(result), async () => {
    const f = await fixture();
    f.update(supported);
    f.turn.edit("draft");
    await f.turn.attach(new File(["a"], "demo.txt"));
    expect(f.turn.review(form)).toBe("");
    expect(f.turn.review(form)).not.toBe("");
    const calls = f.commands("session_review");
    expect(calls).toHaveLength(1);
    expect(calls[0]?.command.payload).toEqual({ sessionId: "s", target: reviewTarget(form) });
    f.reply("session_review", result);
    await tick();
    expect(f.state.uncertain).toBe(result !== ack);
    expect(f.feed.following).toBe(result === ack);
    expect(f.state.text).toBe("draft");
    expect(f.state.attachments).toHaveLength(1);
    expect(f.commands("session_prompt")).toHaveLength(0);
    f.finish();
  });
}

it("VREV-003 切换后旧回执只启动原会话跟随", async () => {
  const f = await fixture();
  f.update(supported);
  f.turn.review(form);
  f.turn.unbind();
  f.feed.dispose();
  const next = f.open("b");
  await next.ready;
  next.turn.edit("second");
  f.reply("session_review", ack);
  await tick();
  expect(next.feed.following).toBe(false);
  expect(next.turn.state.text).toBe("second");
  expect(next.turn.state.notice).toBe("");
  expect(f.commands("session_history_page").at(-1)?.command.payload).toMatchObject({ sessionId: "s" });
  f.finish();
});

it("VREV-003 断线后恢复未知状态，保留草稿且不重发", async () => {
  const f = await fixture();
  f.update(supported);
  f.turn.edit("pending");
  f.turn.review(form);
  f.turns.sync({ ...f.node(), status: "disconnected" });
  f.reply("session_review", ack);
  await tick();
  const next = f.open();
  await next.ready;
  expect(next.turn.state.uncertain).toBe(true);
  expect(next.turn.state.text).toBe("pending");
  expect(f.commands("session_review")).toHaveLength(1);
  f.finish();
});
