import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { lstatSync, readFileSync, realpathSync } from "node:fs";
import { basename, join, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { pathToFileURL } from "node:url";

export function digest(value) {
  return createHash("sha256").update(typeof value === "string" ? value : JSON.stringify(value)).digest("hex");
}

// 只接受入口新建的专用目录。路径、节点标识、原生线程标识和正文均不能写到诊断输出。
export function testFile(root, ...parts) {
  assert.match(basename(root), /^vi-[a-f0-9]{16}$/);
  const path = join(root, ...parts);
  assert.equal(realpathSync.native(path).toLowerCase(), resolve(path).toLowerCase());
  assert.ok(lstatSync(path).isFile());
  return path;
}

export function readWire(root) {
  return readFileSync(testFile(root, "mock.jsonl"), "utf8").split(/\r?\n/)
    .filter(line => line && !line.startsWith("UNSUBSCRIBED=")).map(line => JSON.parse(line));
}

export function inspectState(control, transcript) {
  for (const [db, version] of [[control, 9], [transcript, 7]]) {
    assert.equal(db.prepare("PRAGMA user_version").get().user_version, version);
    assert.equal(db.prepare("PRAGMA integrity_check").get().integrity_check, "ok");
    assert.equal(db.prepare("PRAGMA foreign_key_check").get(), undefined);
  }
  const identities = control.prepare("SELECT * FROM node_identity").all();
  assert.equal(identities.length, 1);
  assert.ok(identities[0].node_id && identities[0].identity_fingerprint);
  const sessions = control.prepare(
    "SELECT s.session_id, s.title, s.native_session_id, s.workspace_id, s.harness_id, s.created_at_ms, " +
    "s.archived, s.is_worktree, s.worktree_cleaned, w.canonical_path, p.creation_source, p.first_managed_at_ms " +
    "FROM sessions s JOIN workspaces w USING(workspace_id) LEFT JOIN session_provenance p USING(session_id) ORDER BY s.title"
  ).all();
  assert.ok(sessions.length && sessions.every(row => row.harness_id === "codex" && row.session_id &&
    row.workspace_id && row.canonical_path && row.native_session_id?.startsWith("codex-thread:")));
  const events = transcript.prepare(
    "SELECT * FROM transcript_events ORDER BY root_session_id, generation, event_seq, anchor_seq"
  ).all();
  const streams = transcript.prepare(
    "SELECT root_session_id, generation, last_event_seq, has_write_gap FROM transcript_sessions ORDER BY root_session_id"
  ).all();
  assert.ok(streams.every(stream => !stream.has_write_gap && stream.generation &&
    sessions.some(s => s.session_id === stream.root_session_id)));
  assert.ok(events.length && events.every(row => streams.some(stream => row.root_session_id === stream.root_session_id &&
    row.generation === stream.generation && row.event_seq <= stream.last_event_seq && row.anchor_seq <= row.event_seq)));
  assert.equal(transcript.prepare("SELECT count(*) AS n FROM gap_ranges").get().n, 0);
  const prompts = events.filter(row => row.item_kind === "user_prompt");
  const answers = events.filter(row => row.item_kind === "assistant_message");
  return { node: digest(identities), sessions, events, streams, prompts, answers, control, transcript };
}

export function verifyUpgrade(state, phase) {
  const { sessions, events, streams, prompts, answers, node } = state;
  if (phase === "workspace") {
    const [record] = sessions;
    assert.equal(sessions.length, 1);
    assert.ok(record.title === "VueCheck" && record.archived && record.is_worktree && record.worktree_cleaned);
    assert.equal(prompts.length, 2);
    assert.ok(prompts[0].payload_json.includes("@sample.txt:L2"));
    assert.ok(JSON.parse(prompts[1].payload_json).itemKey.startsWith("review_"));
    assert.ok(answers.some(row => row.payload_json.includes("inline-review-ok")));
  } else if (phase === "real" || phase === "resume") {
    assert.equal(sessions.length, 1);
    assert.equal(sessions[0].title, "VueCheck");
    assert.equal(prompts.length, phase === "real" ? 1 : 3);
  } else {
    assert.ok(["seed", "upgrade", "rollback", "repeat"].includes(phase));
    assert.equal(sessions.length, phase === "seed" ? 1 : 2);
    assert.equal(sessions[0].title, "LegacyCheck");
    assert.ok(sessions.every(s => !s.archived && !s.is_worktree));
    if (sessions.length === 2) {
      assert.equal(sessions[1].title, "VueCheck");
      assert.notEqual(sessions[0].workspace_id, sessions[1].workspace_id);
    }
    assert.equal(new Set(sessions.map(s => s.native_session_id)).size, sessions.length);
    assert.equal(prompts.length, sessions.length);
    for (const [i, session] of sessions.entries()) {
      const marker = i === 0 ? "HistoryCheck" : "CandidateRound";
      assert.ok(prompts.some(row => row.root_session_id === session.session_id && row.payload_json.includes(marker)));
      assert.ok(answers.some(row => row.root_session_id === session.session_id && row.payload_json.includes("ok-pid=")));
    }
  }
  const first = row => row.root_session_id === sessions[0].session_id;
  const legacy = [sessions[0], streams.filter(first), events.filter(first)];
  return { node, legacy: digest(legacy), sessions: digest(sessions), archive: digest([sessions, streams, events]), count: events.length };
}

export function runStateCheck(check) {
  const [, , root, ...options] = process.argv;
  let control, transcript;
  try {
    control = new DatabaseSync(testFile(root, "data", "control.db"), { readOnly: true });
    transcript = new DatabaseSync(testFile(root, "data", "transcript.db"), { readOnly: true });
    const result = check(inspectState(control, transcript), ...options);
    console.log(JSON.stringify(result));
  } catch (error) {
    const position = /vue-(?:interaction|upgrade|compose|maintenance|files|shared|external)-state\.mjs:\d+:\d+/.exec(error?.stack ?? "")?.[0] ?? "unknown";
    console.log(JSON.stringify({ failed: true, position }));
    console.error("Native fixture state mismatch");
    process.exitCode = 1;
  } finally {
    transcript?.close();
    control?.close();
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) runStateCheck(verifyUpgrade);
