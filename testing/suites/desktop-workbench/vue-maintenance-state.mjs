import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { readWire, runStateCheck, testFile } from "./vue-upgrade-state.mjs";

// 待本次窗口和宿主退出后，从真实双库和独立驱动记录核对留存。只输出计数，不输出原文或标识。
export function verifyMaintenance(state, wire, entries) {
  const { sessions, streams, events, prompts, answers, control } = state;
  assert.equal(sessions.length, 1);
  const [session] = sessions;
  assert.ok(session.title === "VueCheck" && session.archived && !session.is_worktree);
  assert.match(session.native_session_id, /^codex-thread:codex-raw-root-[1-9]\d*$/);
  assert.equal(streams.length, 1);
  assert.equal(prompts.length, 1);
  assert.ok(prompts[0].payload_json.includes("MaintenancePrivateTurn"));
  assert.ok(answers.some(row => row.payload_json.includes("resumed-after-approval")));
  assert.ok(events.every(row => row.compacted_at_ms === null));
  const approvals = events.filter(row => row.item_kind === "approval_card");
  assert.equal(approvals.length, 1);
  const card = JSON.parse(approvals[0].approval_card_json);
  assert.equal(card.status, "approved");
  assert.ok(card.approvalId && card.selectedOptionId);
  assert.equal(card.options.find(option => option.optionId === card.selectedOptionId)?.kind, "allow_once");
  const audits = control.prepare(
    "SELECT session_id, approval_id, decision, selected_option_id FROM approval_audit"
  ).all();
  assert.equal(audits.length, 1);
  const [audit] = audits;
  assert.ok(audit.session_id === session.session_id && audit.approval_id === card.approvalId &&
    audit.decision === "selected" && audit.selected_option_id === card.selectedOptionId);

  const sent = method => wire.filter(frame => frame.method === method);
  assert.equal(sent("thread/start").length, 1);
  assert.equal(sent("thread/resume").length, 0);
  assert.equal(sent("turn/interrupt").length, 0);
  assert.deepEqual(sent("turn/start").map(frame => frame.params.input.map(part => [part.type, part.text])),
    [[["text", "MaintenancePrivateTurn"]]]);
  assert.deepEqual(wire.filter(frame => frame.id === 8801 && !frame.method).map(frame => frame.result.decision),
    ["accept"]);
  assert.ok(entries.codex?.enabled === true && !Object.hasOwn(entries, "vimaint"));
  return { archived: 1, prompts: prompts.length, answers: answers.length, approvals: approvals.length };
}

function check(state, mode) {
  assert.equal(mode, "maintenance");
  const root = process.argv[2];
  const config = JSON.parse(readFileSync(testFile(root, "data", "harness-config.json"), "utf8"));
  testFile(root, "maintenance.auribak");
  return verifyMaintenance(state, readWire(root), config.entries);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) runStateCheck(check);
