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

// 只在 fresh / Paste 的专用合成根核对。身份、历史、写入回执和实际调用只返回摘要或计数。
export function localProof(state) {
  const { control, node, sessions, streams, events } = state;
  assert.equal(sessions.length, 1);
  assert.equal(streams.length, 1);
  const [session] = sessions;
  assert.ok(!session.archived && !session.is_worktree && session.title === "VueCheck");
  assert.equal(streams[0].root_session_id, session.session_id);
  assert.match(session.native_session_id, /^codex-thread:codex-raw-root-[1-9]\d*$/);
  const identity = control.prepare("SELECT node_id, identity_fingerprint FROM node_identity").get();
  for (const table of ["paired_devices", "approval_audit", "push_targets", "extension_grants"]) {
    assert.equal(control.prepare("SELECT count(*) AS n FROM " + table).get().n, 0);
  }
  const receipts = control.prepare("SELECT * FROM command_idempotency ORDER BY client_id, request_id").all();
  return {
    node, owner: digest(identity.node_id), fingerprint: digest(identity.identity_fingerprint),
    archive: digest([sessions, streams, events]), receipts: digest(receipts), count: events.length,
    opened: digest([identity.node_id, session.session_id, streams[0].generation]),
  };
}

export function verifyLocalWire(wire, session, turns) {
  const calls = method => wire.filter(frame => frame.method === method);
  const starts = calls("thread/start");
  const requests = calls("turn/start");
  assert.equal(starts.length, 1);
  assert.equal(requests.length, turns);
  assert.ok(wire.every(f => ["initialize", "initialized", "model/list", "thread/start", "turn/start",
    "thread/unsubscribe"].includes(f.method)));
  const stop = calls("thread/unsubscribe");
  assert.ok(stop.length <= 1);
  if (stop.length) assert.equal("codex-thread:" + stop[0].params.threadId, session.native_session_id);
  for (const { params } of [...starts, ...requests]) {
    for (const key of ["model", "effort", "config", "developerInstructions", "baseInstructions", "approvalPolicy", "sandbox", "sandboxPolicy"]) {
      assert.equal(params[key] ?? null, null);
    }
  }
  for (const { params } of requests) {
    assert.equal("codex-thread:" + params.threadId, session.native_session_id);
    if (turns === 1) assert.deepEqual(params.input, [{ type: "text", text: "CandidateRound" }]);
  }
  // 重开后显式打开新建表单可以触发一次按需探测，浏览历史阶段必须完全无下行。
  const probe = wire.slice(-3).map(f => f.method).join(",") === "initialize,initialized,model/list";
  return { turns, requests: wire.length, probes: calls("model/list").length, traffic: digest(wire),
    beforeProbe: probe ? digest(wire.slice(0, -3)) : null };
}

export function verifyTurns(state, session, isPaste) {
  const expected = isPaste ? ["已附加 1 个附件", "Check image", "已附加 1 个附件"]
    : ["CandidateRound"];
  const events = state.events.filter(row => row.root_session_id === session.session_id);
  assert.equal(events.length, expected.length * 3);
  assert.equal(new Set(events.map(row => row.anchor_seq)).size, events.length);
  assert.equal(new Set(events.map(row => row.event_seq)).size, events.length);
  for (const [index, text] of expected.entries()) {
    const turn = events.filter(row => row.turn_index === index).sort((a,b) => a.anchor_seq - b.anchor_seq);
    assert.deepEqual(turn.map(r => r.item_kind), ["user_prompt", "assistant_message", "assistant_message"]);
    for (const row of turn) {
      assert.equal(row.subagent_session_id, "");
      assert.equal(row.truncated_bytes, 0);
      assert.equal(row.payload_blob_id, null);
      assert.equal(row.compacted_at_ms, null);
      assert.equal(row.approval_card_json, null);
      assert.equal(row.extracted_blobs_json, null);
    }
    const [prompt, answer, end] = turn.map(r => JSON.parse(r.payload_json));
    assert.equal(prompt.textDelta, text);
    assert.equal(prompt.isComplete, true);
    assert.match(answer.textDelta, /^ok-pid=[1-9]\d*\u2028line2\u2029line3$/u);
    assert.equal(end.itemKey, "t" + index + ":turn_end");
    assert.equal(end.textDelta, "");
    assert.equal(end.isComplete, true);
  }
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
    assert.ok(["fresh", "reopen"].includes(phase));
    assert.equal(sessions.length, 1);
    const [session] = sessions;
    assert.ok(session.title === "VueCheck" && !session.archived && !session.is_worktree);
    verifyTurns(state, session, false);
  }
  return { node, sessions: digest(sessions), archive: digest([sessions, streams, events]), count: events.length };
}

function check(state, phase) {
  const result = verifyUpgrade(state, phase);
  if (!["fresh", "reopen"].includes(phase)) return result;
  const wire = readWire(process.argv[2]);
  return { ...localProof(state), ...verifyLocalWire(wire, state.sessions[0], 1) };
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

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) runStateCheck(check);
