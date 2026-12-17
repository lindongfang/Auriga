import assert from "node:assert/strict";
import { lstatSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { pathToFileURL } from "node:url";
import { zstdDecompressSync } from "node:zlib";
import { digest, testFile } from "./vue-upgrade-state.mjs";

const prompt = "acp029-ansi-dup-delegation";
const childId = "ansi-dup-child";
const output = Buffer.from("\u001b[38;5;196m" + "A".repeat(64 * 1024) + "中\u001b[0m");
const sha = digest(output.toString("utf8"));
const blobId = "tz-" + sha.slice(0, 32);
const preview = marker => output.subarray(0, 450).toString() + "\n...[" + marker + "]...\n" + output.subarray(-450).toString();
const cold = preview("cold-compacted by auriga");

function windows(path) {
  return path.replace(/^\\\\\?\\(?=[a-z]:\\)/i, "").replaceAll("/", "\\").toLowerCase();
}

// 核对探测和单次显式输入的每一帧。重启后的归档浏览不得重新探测、恢复或发送。
export function verifyCompactWire(root, sessionPid, lines, events) {
  const launches = events.filter(event => event.event === "spawn");
  assert.equal(launches.length, 2);
  const [probe, session] = launches;
  assert.equal(session.pid, sessionPid);
  const workspace = windows(join(root, "workspace"));
  assert.equal(windows(probe.cwd), windows(join(root, "data", "runtime", "acp-probe-cwd")));
  assert.equal(windows(session.cwd), workspace);
  for (const launch of launches) {
    assert.ok(Number.isSafeInteger(launch.pid) && launch.pid > 0);
    assert.equal(launch.argCount, 1);
    assert.deepEqual(launch.args, ["acp"]);
  }
  const wire = lines.map(line => {
    const [, pid, raw] = /^([1-9]\d*)\t(.+)$/.exec(line);
    return { pid: Number(pid), frame: JSON.parse(raw) };
  });
  const version = wire[0].frame.params.info.version;
  assert.ok(typeof version === "string" && version);
  const hello = { protocolVersion: 2, info: { name: "auriga-harness-driver", version } };
  const native = "mock-native-" + session.pid + "-1";
  const cwd = wire[2].frame.params.cwd;
  assert.equal(windows(cwd), workspace);
  const rpc = (pid, id, method, params) => ({ pid, frame: { jsonrpc: "2.0", id, method, params } });
  const expected = [
    rpc(probe.pid, 1, "initialize", hello),
    rpc(session.pid, 1, "initialize", { ...hello, capabilities: { elicitation: { form: {}, url: {} } } }),
    rpc(session.pid, 2, "session/new", { cwd }),
    rpc(session.pid, 3, "session/prompt", { sessionId: native, prompt: [{ type: "text", text: prompt }] }),
  ];
  assert.deepEqual(wire, expected);
  const dispatches = expected.map(({ pid, frame: { method, params } }) => ({ event: "rpc", pid, method, params }));
  assert.deepEqual(events, [probe, dispatches[0], session, ...dispatches.slice(1)]);
  return native;
}

export function verifyCompactRows({ sessions, streams, children, rows, blobs, refs }, native, folded) {
  assert.equal(sessions.length, 1);
  const [session] = sessions;
  assert.ok(session.session_id && session.harness_id === "agy" && session.native_session_id === native &&
    session.title === "VueCheck" && session.archived === 1 && !session.is_worktree);
  assert.equal(streams.length, 1);
  const [stream] = streams;
  assert.ok(stream.root_session_id === session.session_id && stream.generation && !stream.has_write_gap);
  const inScope = row => row.root_session_id === session.session_id && row.generation === stream.generation;
  assert.ok(rows.every(row => inScope(row) && row.anchor_seq > 0 && row.anchor_seq <= row.event_seq &&
    row.event_seq <= stream.last_event_seq && (row.subagent_session_id === "" || row.subagent_session_id === childId)));
  const one = kind => {
    const found = rows.filter(row => row.item_kind === kind);
    assert.equal(found.length, 1);
    return found[0];
  };
  const item = row => JSON.parse(row.payload_json);
  const user = one("user_prompt");
  assert.ok(!user.subagent_session_id && item(user).textDelta === prompt);
  const tool = one("tool_call");
  assert.ok(!tool.subagent_session_id && tool.turn_index === user.turn_index && tool.anchor_seq > user.anchor_seq);
  assert.equal(item(tool).itemKey, "t" + tool.turn_index + ":tool_call:tc-ansi");
  assert.equal(tool.payload_raw_bytes, output.length);
  assert.equal(tool.truncated_bytes, 0);
  const protectedRows = rows.filter(row => row !== tool);
  assert.ok(protectedRows.every(row => row.compacted_at_ms === null && row.payload_blob_id === null));
  assert.equal(children.length, 1);
  const [child] = children;
  const link = one("subagent_delegation");
  assert.ok(inScope(child) && child.status === "completed" && child.title === "ANSI Dup Child" &&
    child.parent_session_id === session.session_id && child.subagent_session_id === childId &&
    child.parent_anchor_seq === link.anchor_seq && child.parent_turn_index === user.turn_index);
  assert.ok(link.is_complete === 1 && item(link).delegation.status === "completed" &&
    item(link).delegation.delegationId === child.delegation_id && item(link).delegation.subagentSessionId === childId);
  for (const [scope, reply] of [["", "ansi-dup-root-ok"], [childId, "ansi-dup-child-ok"]]) {
    const messages = rows.filter(row => row.item_kind === "assistant_message" && row.subagent_session_id === scope);
    assert.equal(messages.length, 2);
    const [answer, end] = messages;
    assert.ok(item(answer).textDelta === reply && item(end).textDelta === "");
    assert.ok(answer.turn_index === end.turn_index && answer.event_seq < end.event_seq &&
      end.is_complete === 1 && item(end).isComplete === true &&
      item(end).itemKey === (scope ? "sub:" + scope + ":" : "") + "t" + end.turn_index + ":turn_end");
    if (!scope) assert.ok(end.turn_index === user.turn_index && end.event_seq === stream.last_event_seq);
  }
  assert.equal(rows.length, 7);
  if (!folded) {
    assert.equal(tool.compacted_at_ms, null);
    assert.equal(tool.payload_blob_id, blobId);
    assert.equal(item(tool).textDelta, preview("offloaded"));
    assert.equal(blobs.length, 1);
    const [blob] = blobs;
    assert.ok(blob.blob_id === blobId && blob.storage_kind === "offload_text" && blob.compression === "zstd" &&
      blob.sha256_hex === sha && blob.byte_len > 0 && blob.raw_byte_len === output.length && !blob.is_ephemeral);
    assert.equal(refs.length, 1);
    assert.ok(refs[0].root_session_id === session.session_id && refs[0].blob_id === blobId);
  } else {
    assert.ok(Number.isSafeInteger(tool.compacted_at_ms) && tool.compacted_at_ms > 0);
    assert.equal(tool.payload_blob_id, null);
    assert.equal(item(tool).textDelta, cold);
    assert.equal(blobs.length, 0);
    assert.equal(refs.length, 0);
  }
  return {
    protected: digest([session, stream, child, protectedRows, tool.anchor_seq, tool.event_seq, tool.created_at_ms]),
    history: digest(rows), folded: Number(folded), raw: tool.payload_raw_bytes,
    freed: tool.payload_raw_bytes - Buffer.byteLength(cold), blobBytes: blobs[0]?.byte_len ?? 0,
  };
}

function check(root, phase, sessionPid, control, transcript) {
  assert.ok(["compact-seed", "compact-write", "compact-reopen"].includes(phase));
  const folded = phase !== "compact-seed";
  const lines = name => readFileSync(testFile(root, name), "utf8").trimEnd().split(/\r?\n/);
  const frames = lines("compact-stdin.log");
  const events = lines("compact-events.jsonl").map(line => JSON.parse(line));
  const native = verifyCompactWire(root, sessionPid, frames, events);
  for (const [db, version] of [[control, 9], [transcript, 7]]) {
    assert.equal(db.prepare("PRAGMA user_version").get().user_version, version);
    assert.equal(db.prepare("PRAGMA integrity_check").get().integrity_check, "ok");
    assert.equal(db.prepare("PRAGMA foreign_key_check").get(), undefined);
  }
  assert.equal(transcript.prepare("SELECT 1 FROM gap_ranges LIMIT 1").get(), undefined);
  assert.equal(transcript.prepare("SELECT 1 FROM active_dirty_sessions LIMIT 1").get(), undefined);
  const state = verifyCompactRows({
    sessions: control.prepare("SELECT session_id, workspace_id, title, harness_id, native_session_id, archived, is_worktree FROM sessions").all(),
    streams: transcript.prepare("SELECT root_session_id, generation, has_write_gap, last_event_seq FROM transcript_sessions").all(),
    children: transcript.prepare("SELECT * FROM session_subagents").all(),
    rows: transcript.prepare("SELECT * FROM transcript_events ORDER BY anchor_seq").all(),
    blobs: transcript.prepare("SELECT * FROM blobs").all(),
    refs: transcript.prepare("SELECT * FROM session_blob_refs").all(),
  }, native, folded);
  const file = ["data", "blobs", "tz", blobId];
  if (folded) {
    assert.equal(lstatSync(join(root, ...file), { throwIfNoEntry: false }), undefined);
  } else {
    const compressed = readFileSync(testFile(root, ...file));
    assert.equal(compressed.length, state.blobBytes);
    assert.ok(zstdDecompressSync(compressed, { maxOutputLength: output.length }).equals(output));
  }
  return { ...state, traffic: digest([frames, events]) };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [, , root, phase, pid] = process.argv;
  let control, transcript;
  try {
    control = new DatabaseSync(testFile(root, "data", "control.db"), { readOnly: true });
    transcript = new DatabaseSync(testFile(root, "data", "transcript.db"), { readOnly: true });
    console.log(JSON.stringify(check(root, phase, Number(pid), control, transcript)));
  } catch (error) {
    const position = /vue-(?:compact|upgrade)-state\.mjs:\d+:\d+/.exec(error?.stack ?? "")?.[0] ?? "unknown";
    console.log(JSON.stringify({ failed: true, position }));
    process.exitCode = 1;
  } finally {
    transcript?.close();
    control?.close();
  }
}
