// 仅在两个程序有序关停后调用。对照展示库、审批审计和受控驱动实收，不输出正文或原生标识。
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { readWire, runStateCheck, testFile } from "./vue-upgrade-state.mjs";

function message(tag) {
  return tag + "-BEGIN " + "春风".repeat(520) + " " + tag + '-MIDDLE "重读" \\ ' + "秋月".repeat(520) + " " + tag + "-END";
}

function checkWire(wire, thread, queue) {
  const calls = method => wire.filter(frame => frame.method === method);
  const starts = calls("turn/start");
  const expected = queue ? ["HoldApproval"] : [message("First"), message("Edited")];
  assert.equal(calls("thread/start").length, 1);
  assert.equal(calls("thread/resume").length, 0);
  assert.equal(calls("turn/steer").length, 0);
  assert.equal(calls("thread/rollback").length, 0);
  assert.deepEqual(starts.map(({ params }) => params.input.map(part => [part.type, part.text])),
    expected.map(body => [["text", body]]));
  for (const { params } of starts) assert.equal(params.threadId, thread);
  for (const { params } of [...calls("thread/start"), ...starts]) {
    for (const key of ["model", "effort", "config", "developerInstructions", "baseInstructions"]) {
      assert.equal(params[key] ?? null, null);
    }
  }
  const replies = wire.filter(frame => frame.id === 8801 && !frame.method);
  assert.deepEqual(replies.map(frame => frame.result.decision), queue ? ["cancel"] : ["accept", "accept"]);
  const interrupts = calls("turn/interrupt");
  const reverts = calls("thread/revert");
  assert.equal(interrupts.length, Number(queue));
  assert.equal(reverts.length, Number(!queue));
  if (queue) {
    assert.equal(interrupts[0].params.threadId, thread);
    assert.equal(interrupts[0].params.turnId, "turn-1");
    assert.ok(wire.indexOf(interrupts[0]) > wire.indexOf(starts[0]));
  } else {
    assert.equal(reverts[0].params.threadId, thread);
    assert.equal(reverts[0].params.beforeTurnId, "turn-1");
    const order = [starts[0], replies[0], reverts[0], starts[1], replies[1]].map(row => wire.indexOf(row));
    assert.ok(order.every((position, i) => !i || position > order[i - 1]));
  }
  return starts.length;
}

export function verifyCompose(state, mode, wire) {
  assert.ok(["Compose", "Queue"].includes(mode));
  const queue = mode === "Queue";
  const { sessions, streams, prompts, events, answers, control } = state;
  assert.equal(sessions.length, 1);
  const [session] = sessions;
  assert.equal(session.title, "VueCheck");
  assert.match(session.native_session_id, /^codex-thread:codex-raw-root-[1-9]\d*$/);
  const delivered = checkWire(wire, session.native_session_id.slice("codex-thread:".length), queue);
  assert.equal(streams.length, 1);
  assert.equal(streams[0].root_session_id, session.session_id);
  const expected = queue ? ["HoldApproval", message("Queued"), "QueuedSecond", "QueuedThird"] : [message("Edited")];
  assert.equal(prompts.length, expected.length);
  assert.equal(new Set(prompts.map(row => row.anchor_seq)).size, prompts.length);
  for (const [turn, row] of prompts.entries()) {
    const item = JSON.parse(row.payload_json);
    assert.equal(row.turn_index, turn);
    assert.equal(item.turnIndex, turn);
    assert.equal(item.isComplete, true);
    assert.equal(item.textDelta, expected[turn]);
    assert.equal(item.promptStatus ?? null, turn ? "cancelled_queued" : null);
    assert.equal(row.truncated_bytes, 0);
  }
  const cards = events.filter(row => row.item_kind === "approval_card").map(row => JSON.parse(row.approval_card_json));
  assert.equal(cards.length, 1);
  const [card] = cards;
  const audits = control.prepare("SELECT session_id, approval_id, decision, selected_option_id FROM approval_audit").all();
  if (queue) {
    assert.equal(card.status, "cancelled");
    assert.equal(card.selectedOptionId ?? null, null);
    assert.equal(audits.length, 0);
  } else {
    // 第一次裁决的审计仍在控制库。展示历史只保留回退后新一轮的正文和裁决。
    assert.equal(audits.length, 2);
    assert.equal(new Set(audits.map(row => row.approval_id)).size, 2);
    assert.ok(audits.every(row => row.session_id === session.session_id && row.decision === "selected"));
    assert.equal(card.status, "approved");
    assert.ok(card.options.some(option => option.optionId === card.selectedOptionId && option.kind === "allow_once"));
    assert.ok(audits.some(row => row.approval_id === card.approvalId && row.selected_option_id === card.selectedOptionId));
    // approval_suspend 先给正文增量，再给单独的 turn/completed。空结束标记也要核对。
    assert.deepEqual(answers.map(row => {
      const payload = JSON.parse(row.payload_json);
      return [row.turn_index, payload.textDelta, payload.isComplete];
    }), [[0, "resumed-after-approval", false], [0, "", true]]);
    assert.ok(answers[0].event_seq < answers[1].event_seq);
  }
  return { delivered, savedPrompts: prompts.length, cancelled: queue ? 3 : 0, reverted: !queue };
}

function check(state, mode, source) {
  assert.equal(source, "mock");
  const root = process.argv[2];
  if (mode === "Compose") {
    assert.equal(readFileSync(testFile(root, "workspace", "compose-witness.txt"), "utf8"), "preserve-after-first-turn");
  }
  return verifyCompose(state, mode, readWire(root));
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) runStateCheck(check);
