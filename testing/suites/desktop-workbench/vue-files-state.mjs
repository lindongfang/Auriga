// 仅在本轮受控程序有序退出后只读核对驱动实收、双库和对象，不导出正文或路径。
import assert from "node:assert/strict";
import { lstatSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { zstdDecompressSync } from "node:zlib";
import { patch, path, source } from "./vue-files.mjs";
import { digest, readWire, runStateCheck, testFile } from "./vue-upgrade-state.mjs";

function windows(value) {
  return value.replace(/^\\\\\?\\(?=[a-z]:\\)/i, "").replaceAll("/", "\\").toLowerCase();
}

export function verifyFileWire(wire, workspace, threadId) {
  const starts = wire.filter(row => row.method === "thread/start");
  const turns = wire.filter(row => row.method === "turn/start");
  assert.equal(starts.length, 1);
  assert.equal(turns.length, 1);
  assert.ok(wire.indexOf(starts[0]) < wire.indexOf(turns[0]));
  assert.ok(!wire.some(row => ["thread/resume", "thread/fork", "thread/revert", "turn/steer", "turn/interrupt",
    "turn/rollback", "review/start"].includes(row.method)));
  const { cwd, ...settings } = starts[0].params;
  assert.ok(windows(cwd) === windows(workspace));
  assert.ok(Object.keys(settings).length === 0);
  assert.deepEqual(turns[0].params, { threadId, input: [{ type: "text", text: "FileCheck" }] });
  return turns.length;
}

function checkLogs(root, parts = ["logs"]) {
  const folder = join(root, ...parts);
  assert.ok(lstatSync(folder).isDirectory());
  for (const entry of readdirSync(folder, { withFileTypes: true })) {
    const child = [...parts, entry.name];
    if (entry.isDirectory()) checkLogs(root, child);
    else {
      assert.ok(entry.isFile());
      const bytes = readFileSync(testFile(root, ...child));
      for (const marker of [path, "y".repeat(80), "live-2<img", "baseline-2<img", "draftCheck", "ExplainCheck"]) {
        assert.ok(!bytes.includes(marker));
      }
    }
  }
}

function check(state, kind) {
  assert.equal(kind, "mock");
  const root = process.argv[2];
  const { sessions, streams, prompts, answers, events, transcript } = state;
  assert.equal(sessions.length, 1);
  const [session] = sessions;
  const workspace = join(root, "workspace");
  assert.ok(session.title === "VueCheck" && !session.archived && !session.is_worktree &&
    windows(session.canonical_path) === windows(workspace));
  assert.match(session.native_session_id, /^codex-thread:codex-raw-root-[1-9]\d*$/);
  const turns = verifyFileWire(readWire(root), workspace, session.native_session_id.slice("codex-thread:".length));
  assert.equal(streams.length, 1);
  assert.equal(streams[0].root_session_id, session.session_id);
  assert.equal(prompts.length, 1);
  assert.equal(JSON.parse(prompts[0].payload_json).textDelta, "FileCheck");
  assert.ok(events.every(row => row.turn_index === 0 && !row.subagent_session_id &&
    !/draftCheck|ExplainCheck|live-2<img|baseline-2<img/.test(row.payload_json)));
  assert.equal(answers.length, 2);
  assert.match(JSON.parse(answers[0].payload_json).textDelta, /^ok-pid=\d+/);
  const end = JSON.parse(answers[1].payload_json);
  assert.ok(end.isComplete && end.itemKey.endsWith(":turn_end"));

  const patches = events.filter(row => row.file_diff_json != null);
  assert.equal(patches.length, 1);
  assert.ok(prompts[0].event_seq < patches[0].event_seq && patches[0].event_seq < answers[1].event_seq);
  const diff = JSON.parse(patches[0].file_diff_json);
  const [file] = diff.files;
  const sha = digest(patch);
  const id = "df-" + sha.slice(0, 32);
  assert.ok(diff.itemId === "patch-big-1" && diff.files.length === 1 && diff.totalRawBytes === patch.length &&
    file.path === path && file.kind === "update" && file.byteLen === patch.length && file.diffBlobId === id &&
    file.truncated && file.preview === patch.slice(0, 16 * 1024));
  // 同一份原文有两种用途。df- 是可见差异，tz- 只供按锚点重建历史。
  const segmentId = "tz-seg-" + sha.slice(0, 32);
  const refs = transcript.prepare("SELECT * FROM session_blob_refs ORDER BY blob_id").all();
  assert.deepEqual(refs.map(r => r.blob_id), [id, segmentId]);
  assert.ok(refs.every(r => r.root_session_id === session.session_id));
  const segments = transcript.prepare("SELECT * FROM history_segments").all();
  assert.equal(segments.length, 1);
  const [segment] = segments;
  assert.ok(segment.root_session_id === session.session_id && segment.generation === patches[0].generation &&
    segment.anchor_seq === patches[0].anchor_seq && segment.field === "diff_text" &&
    segment.byte_offset === 0 && segment.byte_len === patch.length && segment.blob_id === segmentId);
  const blob = transcript.prepare("SELECT * FROM blobs WHERE blob_id=?");
  for (const [key, kind, compression] of [[id, "diff", "none"], [segmentId, "offload_text", "zstd"]]) {
    const meta = blob.get(key);
    const bytes = readFileSync(testFile(root, "data", "blobs", key.slice(0, 2), key));
    assert.ok(meta.storage_kind === kind && meta.byte_len === bytes.length && meta.raw_byte_len === patch.length &&
      !meta.is_ephemeral && meta.expires_at_ms == null && meta.sha256_hex === sha && meta.compression === compression);
    const original = compression === "none" ? bytes : zstdDecompressSync(bytes, { maxOutputLength: patch.length });
    assert.ok(original.equals(Buffer.from(patch)));
  }
  assert.ok(readFileSync(testFile(root, "workspace", ...path.split("/"))).equals(Buffer.from(source("live"))));
  checkLogs(root);
  return { turns, patches: patches.length };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) runStateCheck(check);
