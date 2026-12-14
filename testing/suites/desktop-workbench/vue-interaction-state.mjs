import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { join } from "node:path";

const [, , dir, mode] = process.argv;
const control = new DatabaseSync(join(dir, "data/control.db"), { readOnly: true });
const sessions = control.prepare("SELECT * FROM sessions").all();
const audits = control.prepare("SELECT session_id, approval_id, selected_option_id FROM approval_audit").all();
control.close();
assert.equal(sessions.length, 1);
const [session] = sessions;
assert.ok(session.harness_id === "codex" && session.title === "VueCheck");
const id = session.native_session_id?.match(/[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i)?.[0];
assert.ok(id);
const transcript = new DatabaseSync(join(dir, "data/transcript.db"), { readOnly: true });
const rows = transcript.prepare("SELECT * FROM transcript_events ORDER BY event_seq").all();
transcript.close();
assert.ok(rows.length && rows.every(row => row.root_session_id === session.session_id));
const prompts = rows.filter(row => row.item_kind === "user_prompt");
const cards = rows.filter(row => row.item_kind === "approval_card").map(row => JSON.parse(row.approval_card_json));
const decisions = cards.map(card => card.status === "cancelled" && card.selectedOptionId == null ? "cancel" :
  card.status === "approved" && card.options.find(o => o.optionId === card.selectedOptionId)?.kind);
const all = ["reject_always", "cancel", "allow_once"];
const expected = { Approval: all, RestartApproval: all, pending: [], restartPending: all.slice(0, 2), Attachments: [], Review: [] }[mode];
assert.ok(expected);
assert.equal(prompts.length, { Approval: 4, RestartApproval: 3, pending: 1, restartPending: 2, Attachments: 3, Review: 1 }[mode]);
if (mode === "Review") {
  assert.ok(JSON.parse(prompts[0].payload_json).itemKey.startsWith("review_"));
  assert.ok(rows.some(row => row.item_kind === "assistant_message" && row.payload_json?.includes("SUMCHECK")));
}
assert.equal(new Set(cards.map(c => c.approvalId)).size, cards.length);
assert.equal(audits.length, cards.length);
for (const card of cards) {
  assert.ok(audits.some(a => a.session_id === session.session_id && a.approval_id === card.approvalId &&
    a.selected_option_id === card.selectedOptionId));
}
assert.deepEqual(decisions, expected);
console.log(id);
