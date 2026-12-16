// 仅核对隔离的两条会话实际交付。退出后只读原始双库，不持久化正文。
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { testFile, readWire } from "./vue-upgrade-state.mjs";

const [, , root, mode] = process.argv;
let control, transcript;
try {
  assert.equal(mode, "parallel");
  const progress = readFileSync(testFile(root, "concurrent-progress.jsonl"), "utf8").trim().split(/\r?\n/).map(line => JSON.parse(line));
  const last = progress.at(-1);
  assert.ok(last?.state === "done" && last.chunks > 10 && Number.isSafeInteger(last.pid));
  assert.ok(progress.every(row => row.pid === last.pid && row.accepted === 1));
  assert.equal(progress.filter(row => row.state === "accepted").length, 1);
  assert.equal(progress.filter(row => row.state === "done").length, 1);
  const items = progress.filter(row => row.state === "stream");
  assert.equal(items.length, last.chunks);
  const expected = items.map(({ chunks }, i) => {
    assert.equal(chunks, i + 1);
    return String(chunks).padStart(4, "0") + "|";
  }).join("");
  const wire = readWire(root);
  assert.equal(wire.filter(row => row.method === "turn/start").length, 1);
  assert.deepEqual(wire.filter(row => row.id === 8801 && !row.method).map(row => row.result.decision), ["accept"]);
  control = new DatabaseSync(testFile(root, "data", "control.db"), { readOnly: true });
  transcript = new DatabaseSync(testFile(root, "data", "transcript.db"), { readOnly: true });
  for (const db of [control, transcript]) {
    assert.equal(db.prepare("PRAGMA integrity_check").get().integrity_check, "ok");
    assert.equal(db.prepare("PRAGMA foreign_key_check").get(), undefined);
  }
  const sessions = control.prepare("SELECT session_id, title, harness_id, native_session_id FROM sessions ORDER BY harness_id").all();
  const [main, other] = sessions;
  assert.equal(sessions.length, 2);
  assert.ok(main.harness_id === "codex" && main.title === "VueCheck" && main.native_session_id.startsWith("codex-thread:"));
  assert.ok(other.harness_id === "ivw" && other.title === "Concurrent" && other.native_session_id.endsWith("ivw-native-" + last.pid));
  const audits = control.prepare("SELECT session_id, decision, approval_id FROM approval_audit").all();
  assert.ok(audits.length === 1 && audits[0].session_id === main.session_id && audits[0].decision === "selected");
  assert.equal(transcript.prepare("SELECT count(*) AS n FROM gap_ranges").get().n, 0);
  const streams = transcript.prepare("SELECT * FROM transcript_sessions").all();
  assert.equal(streams.length, 2);
  for (const row of sessions) {
    const stream = streams.find(item => item.root_session_id === row.session_id);
    assert.ok(stream && !stream.has_write_gap);
    const events = transcript.prepare("SELECT * FROM transcript_events WHERE root_session_id=? ORDER BY anchor_seq").all(row.session_id);
    assert.ok(events.length && events.every(e => !e.turn_index && e.generation === stream.generation &&
      e.event_seq <= stream.last_event_seq && e.anchor_seq <= e.event_seq));
    const prompts = events.filter(e => e.item_kind === "user_prompt");
    assert.equal(prompts.length, 1);
    assert.equal(JSON.parse(prompts[0].payload_json).textDelta, row === main ? "refresh check" : "concurrent check");
    const result = events.filter(e => e.item_kind === "assistant_message").map(e => JSON.parse(e.payload_json));
    assert.equal(result.filter(e => e.itemKey.endsWith(":turn_end") && e.isComplete).length, 1);
    assert.ok(result.map(e => e.textDelta).join("") === (row === main ? "resumed-after-approval" : expected));
    const cards = events.filter(e => e.item_kind === "approval_card");
    assert.equal(cards.length, Number(row === main));
    if (cards.length) {
      const card = JSON.parse(cards[0].approval_card_json);
      assert.ok(card.status === "approved" && card.approvalId === audits[0].approval_id);
    }
  }
  console.log(JSON.stringify({ sessions: sessions.length, chunks: last.chunks, approvals: audits.length }));
} catch (error) {
  const position = /vue-concurrent-state\.mjs:\d+:\d+/.exec(error?.stack ?? "")?.[0] ?? "unknown";
  console.log(JSON.stringify({ failed: true, position }));
  process.exitCode = 1;
} finally {
  control?.close();
  transcript?.close();
}
