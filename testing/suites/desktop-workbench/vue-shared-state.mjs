import assert from "node:assert/strict";
import { readWire, runStateCheck } from "./vue-upgrade-state.mjs";

function check(state, mode, choice) {
  assert.ok(["SharedApproval", "SharedQueue", "SharedQuestions", "SharedChild"].includes(mode));
  const queue = mode === "SharedQueue";
  const multi = mode === "SharedQuestions";
  const child = mode === "SharedChild";
  const { sessions, streams, prompts, answers, events, control } = state;
  assert.equal(sessions.length, 1);
  const [session] = sessions;
  assert.equal(session.title, "VueCheck");
  assert.match(session.native_session_id, /^codex-thread:codex-raw-root-[1-9]\d*$/);
  const thread = session.native_session_id.slice("codex-thread:".length);
  assert.equal(streams.length, 1);
  assert.equal(streams[0].root_session_id, session.session_id);
  const expected = ["HoldApproval"];
  if (queue) {
    assert.ok(["A", "B"].includes(choice));
    expected.push("Queued-BEGIN " + "春风".repeat(520) + ' Queued-MIDDLE "重读" \\ ' + "秋月".repeat(520) +
      " Queued-END", "QueuedSecond", "QueuedThird" + choice);
  } else if (multi) {
    assert.ok(["A", "B"].includes(choice));
  } else {
    assert.ok(["allow_once", "reject_always"].includes(choice));
  }
  assert.equal(prompts.length, expected.length);
  assert.equal(new Set(prompts.map(p => p.anchor_seq)).size, prompts.length);
  for (const [index, row] of prompts.entries()) {
    const body = JSON.parse(row.payload_json);
    assert.equal(row.turn_index, index);
    assert.equal(body.turnIndex, index);
    assert.equal(body.isComplete, true);
    assert.equal(body.textDelta, expected[index]);
    assert.equal(body.promptStatus ?? null, index ? "cancelled_queued" : null);
    assert.equal(row.truncated_bytes, 0);
  }
  const cards = events.filter(row => row.item_kind === "approval_card").map(row => JSON.parse(row.approval_card_json));
  const audits = control.prepare("SELECT session_id, approval_id, decision, selected_option_id FROM approval_audit").all();
  assert.equal(cards.length, 1);
  const [card] = cards;
  assert.equal(card.subagentSessionId ?? null, child ? "child-a" : null);
  const questions = events.filter(row => row.item_kind === "elicitation_card");
  assert.equal(questions.length, Number(multi || child));
  if (queue) {
    assert.equal(audits.length, 0);
    assert.equal(card.status, "cancelled");
    assert.equal(card.selectedOptionId ?? null, null);
  } else if (multi) {
    assert.equal(card.status, "cancelled");
    assert.equal(card.selectedOptionId ?? null, null);
    assert.equal(audits.length, 1);
    assert.equal(audits[0].session_id, session.session_id);
    assert.equal(audits[0].approval_id, card.approvalId);
    assert.equal(audits[0].selected_option_id, null);
    assert.equal(audits[0].decision, "cancelled");
  } else {
    assert.equal(audits.length, 1);
    assert.equal(card.status, "approved");
    assert.ok(card.approvalId && card.selectedOptionId);
    assert.equal(card.options.find(item => item.optionId === card.selectedOptionId)?.kind, choice);
    assert.equal(audits[0].session_id, session.session_id);
    assert.equal(audits[0].approval_id, card.approvalId);
    assert.equal(audits[0].selected_option_id, card.selectedOptionId);
    assert.equal(audits[0].decision, "selected");
    if (!child) assert.deepEqual(answers.map(row => JSON.parse(row.payload_json).textDelta), ["resumed-after-approval", ""]);
  }
  const wire = readWire(process.argv[2]);
  const byMethod = method => wire.filter(frame => frame.method === method);
  const starts = byMethod("turn/start");
  const first = byMethod("thread/start");
  assert.equal(first.length, 1);
  assert.equal(byMethod("thread/resume").length, 0);
  assert.equal(byMethod("turn/steer").length, 0);
  assert.equal(byMethod("turn/interrupt").length, Number(queue));
  assert.equal(starts.length, 1);
  assert.equal(starts[0].params.threadId, thread);
  assert.deepEqual(starts[0].params.input.map(part => [part.type, part.text]), [["text", expected[0]]]);
  for (const { params } of [...first, ...starts]) {
    for (const key of ["model", "effort", "config", "developerInstructions", "baseInstructions"]) {
      assert.equal(params[key] ?? null, null);
    }
  }
  const approvalId = multi ? 9102 : child ? "child-approval" : 8801;
  const replies = id => wire.filter(frame => frame.id === id && !frame.method);
  const decisions = replies(approvalId).map(f => f.result.decision);
  assert.deepEqual(decisions, [choice === "allow_once" ? "accept" : "cancel"]);
  if (multi || child) {
    const question = JSON.parse(questions[0].payload_json).elicitationCard;
    assert.equal(questions[0].subagent_session_id, child ? "child-a" : "");
    assert.equal(question.subagentSessionId ?? null, child ? "child-a" : null);
    const calls = replies(child ? "child-question" : 9101);
    assert.equal(calls.length, 1);
    const selected = calls[0].result.answers;
    if (multi) {
      assert.equal(question.status, "submitted");
      assert.deepEqual(question.submittedAnswer.answers, [
        { questionId: "deploy_env", selectedOptionIds: ["opt_2"] },
        { questionId: "confirm_mode", selectedOptionIds: [choice === "A" ? "dup" : "dup#2"] },
      ]);
      assert.deepEqual(selected, { deploy_env: { answers: ["Production"] },
        confirm_mode: { answers: [choice === "A" ? "第一选项" : "第二选项"] } });
      assert.ok(wire.indexOf(calls[0]) < wire.indexOf(replies(approvalId)[0]));
      assert.deepEqual(answers.map(row => JSON.parse(row.payload_json).textDelta), ["codex-elicit-answered", ""]);
    } else {
      assert.equal(question.status, "cancelled");
      assert.equal(question.submittedAnswer ?? null, null);
      assert.deepEqual(selected, {});
      assert.ok(wire.indexOf(calls[0]) > wire.indexOf(replies(approvalId)[0]));
      for (const id of ["first", "foreign", "second", "parent", "third"]) {
        assert.deepEqual(replies(id).map(r => r.error.code), [-32601]);
      }
    }
  }
  return { prompts: prompts.length, delivered: starts.length, decisions: audits.length };
}

runStateCheck(check);
