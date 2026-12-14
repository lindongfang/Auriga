import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";

const [, , directory, phase] = process.argv;
function read(file, query) {
  const db = new DatabaseSync(join(directory, file), { readOnly: true });
  try {
    assert.equal(db.prepare("PRAGMA quick_check").get().quick_check, "ok");
    assert.equal(db.prepare("PRAGMA user_version").get().user_version, file === "control.db" ? 7 : 6, file + " schema version");
    return db.prepare(query).all();
  } finally {
    db.close();
  }
}

const sessions = read("control.db",
  "SELECT session_id, title, native_session_id, workspace_id, harness_id FROM sessions ORDER BY title");
const events = read("transcript.db",
  "SELECT * FROM transcript_events ORDER BY root_session_id, generation, event_seq");
const digest = value => createHash("sha256").update(JSON.stringify(value)).digest("hex");
if (phase === "workspace") {
  assert.equal(sessions.length, 1);
  assert.ok(sessions[0].title === "VueCheck" && sessions[0].harness_id === "codex");
  const [record] = read("control.db", "SELECT archived, is_worktree, worktree_cleaned FROM sessions");
  assert.ok(record.archived && record.is_worktree && record.worktree_cleaned);
  assert.ok(events.every(e => e.root_session_id === sessions[0].session_id));
  const prompts = events.filter(e => e.item_kind === "user_prompt");
  assert.equal(prompts.length, 2);
  assert.ok(prompts[0].payload_json.includes("@sample.txt:L2") && JSON.parse(prompts[1].payload_json).itemKey.startsWith("review_"));
  assert.ok(events.some(e => e.item_kind === "assistant_message" && e.payload_json?.includes("inline-review-ok")));
  console.log("PASS archived worktree and persisted reference and review");
} else if (phase === "real" || phase === "resume") {
  assert.equal(sessions.length, 1);
  const session = sessions[0];
  assert.ok(session.harness_id === "codex" && session.native_session_id);
  assert.ok(events.every(e => e.root_session_id === session.session_id));
  assert.equal(events.filter(e => e.item_kind === "user_prompt").length, phase === "real" ? 1 : 3);
  console.log(digest(session));
} else {
  verifyUpgrade();
}

function verifyUpgrade() {
  assert.ok(["seed", "upgrade", "rollback", "repeat"].includes(phase));
  assert.equal(sessions.length, phase === "seed" ? 1 : 2);
  assert.ok(sessions[0].title === "LegacyCheck" && sessions[0].harness_id === "codex");
  if (sessions.length === 2) assert.ok(sessions[1].title === "VueCheck" && sessions[1].harness_id === "codex");
  assert.ok(events.every(e => e.root_session_id === sessions[0].session_id));
  assert.equal(events.filter(e => e.item_kind === "user_prompt").length, 1);
  assert.ok(events.some(e => e.item_kind === "assistant_message" && e.payload_json?.includes("ok-pid=")));
  console.log(JSON.stringify({ legacy: digest([sessions[0], events]), sessions: digest(sessions), count: events.length }));
}
