import assert from "node:assert/strict";
import { lstatSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { pathToFileURL } from "node:url";
import { zstdDecompressSync } from "node:zlib";
import { digest, testFile } from "./vue-upgrade-state.mjs";

const prompt = "acp029-ansi-dup-delegation";
const childId = "ansi-dup-child";
const output = Buffer.from("\u001b[38;5;196m" + "A".repeat(64 * 1024) + "中\u001b[0m");
// 受控原文在第 65536 字节后仍处于 ASCII 区。按输入预先算出两段，不能由库中的偏移或对象反推。
const pieces = [0, 65536].map(offset => {
  const bytes = output.subarray(offset, offset + 65536);
  const sha = digest(bytes.toString("utf8"));
  return { offset, bytes, sha, id: "tz-seg-" + sha.slice(0, 32) };
});
const preview = marker => output.subarray(0, 450).toString() + "\n...[" + marker + "]...\n" + output.subarray(-450).toString();
const cold = preview("cold-compacted by auriga");

function windows(path) {
  return path.replace(/^\\\\\?\\(?=[a-z]:\\)/i, "").replaceAll("/", "\\").toLowerCase();
}

function witnessField(tool, itemKey, epoch, piece) {
  const scopeSub = tool.subagent_session_id ? tool.subagent_session_id : null;
  const encoded = JSON.stringify([
    "auriga.original.page/1",
    tool.root_session_id,
    tool.generation,
    tool.anchor_seq,
    itemKey,
    scopeSub,
    "raw_message",
    epoch,
    piece.offset,
    piece.bytes.length,
    piece.sha,
  ]);
  const pref = `witness-raw_message-${digest(encoded)}-`;
  const stem = pref + epoch.toString(16).padStart(16, "0");
  return `${stem}-${digest(stem)}`;
}

function verifyOriginalsHeader(tool, parsed) {
  assert.equal(parsed.aurigaOriginalsMask, 1);
  const manifest = parsed.aurigaOriginalsV1;
  assert.ok(manifest && typeof manifest === "object");
  assert.equal(manifest.input ?? null, null);
  assert.equal(manifest.output ?? null, null);
  const body = manifest.body;
  assert.ok(body && typeof body === "object");
  assert.equal(body.epoch, tool.anchor_seq);
  assert.equal(body.supplied, tool.event_seq);
  assert.equal(body.bytes, output.length);
  assert.equal(body.restricted, false);
  assert.equal(body.open_at ?? null, null);
  assert.ok(Array.isArray(body.media) && body.media.length === 0);
  const scopeSub = tool.subagent_session_id ? tool.subagent_session_id : null;
  const tail = pieces.at(-1);
  const endIdentity = JSON.stringify([
    "original-end/2",
    tool.root_session_id,
    tool.generation,
    tool.anchor_seq,
    parsed.itemKey,
    scopeSub,
    "raw_message",
    body.epoch,
    body.supplied,
    output.length,
    [tail.offset, tail.bytes.length, tail.id, tail.sha],
    digest(JSON.stringify(body)),
  ]);
  assert.deepEqual(parsed.aurigaOriginalEnds, [digest(endIdentity)]);
  return {
    epoch: body.epoch,
    originals: digest([manifest, parsed.aurigaOriginalsMask, parsed.aurigaOriginalEnds]),
  };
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

function listTzFiles(root) {
  const dir = join(root, "data", "blobs");
  assert.ok(lstatSync(dir).isDirectory());
  return readdirSync(dir, { withFileTypes: true }).flatMap(shard => {
    assert.ok(shard.isDirectory() && shard.name === "tz");
    return readdirSync(join(dir, shard.name));
  }).sort();
}

function assertSegmentGroup(group, tool, expectedFieldFor) {
  assert.equal(group.length, pieces.length);
  const ordered = [...group].sort((a, b) => a.byte_offset - b.byte_offset);
  for (const [index, piece] of pieces.entries()) {
    const part = ordered[index];
    assert.ok(part.root_session_id === tool.root_session_id && part.generation === tool.generation &&
      part.anchor_seq === tool.anchor_seq && part.field === expectedFieldFor(piece) &&
      part.byte_offset === piece.offset && part.byte_len === piece.bytes.length && part.blob_id === piece.id);
  }
}

function verifyCompactObjects({ root, blobs, refs, segments }, tool, parsed, epoch, folded) {
  const textSegs = segments.filter(s => s.field === "text");
  const rawSegs = segments.filter(s => s.field === "raw_message");
  const witnessSegs = segments.filter(s => s.field.startsWith("witness-raw_message-"));
  // 不允许出现任何未知类别分段；折叠前共 6 行（text + raw_message + witness 各 2 行），折叠后清除 2 行 text 留 4 行。
  assert.equal(textSegs.length + rawSegs.length + witnessSegs.length, segments.length);
  assert.equal(textSegs.length, folded ? 0 : pieces.length);
  if (!folded) assertSegmentGroup(textSegs, tool, () => "text");
  assertSegmentGroup(rawSegs, tool, () => "raw_message");
  assertSegmentGroup(witnessSegs, tool, piece => witnessField(tool, parsed.itemKey, epoch, piece));

  // D-18：本共享样本的两个 tz-seg-* 仍被 raw_message 与 witness-raw_message-* 有效引用，
  // 折叠前后均不得物理删除，且目录中不得存在任何多余或遗漏对象。
  assert.equal(blobs.length, pieces.length);
  assert.equal(refs.length, pieces.length);
  const files = listTzFiles(root);
  assert.deepEqual(files, pieces.map(piece => piece.id).sort());

  let blobBytes = 0;
  const restored = pieces.map(({ bytes, sha, id }) => {
    assert.ok(refs.some(ref => ref.root_session_id === tool.root_session_id && ref.blob_id === id));
    const blob = blobs.find(row => row.blob_id === id);
    assert.ok(blob && blob.storage_kind === "offload_text" && blob.compression === "zstd" &&
      blob.sha256_hex === sha && blob.byte_len > 0 && blob.raw_byte_len === bytes.length &&
      blob.is_ephemeral === 0 && blob.expires_at_ms === null && blob.owner_client_id === null &&
      blob.root_session_id === null && blob.media_type === "text/plain; charset=utf-8");
    const packed = readFileSync(testFile(root, "data", "blobs", "tz", id));
    assert.equal(packed.length, blob.byte_len);
    blobBytes += packed.length;
    const original = zstdDecompressSync(packed, { maxOutputLength: bytes.length });
    assert.ok(original.equals(bytes));
    return original;
  });
  assert.ok(Buffer.concat(restored).equals(output));
  return {
    blobFiles: files.length,
    blobBytes,
    textSegments: textSegs.length,
    originalSegments: rawSegs.length,
    witnessSegments: witnessSegs.length,
  };
}

// 全局零引用物理回收正对照校验：当独占外置对象或彻底硬删解除全部原文引用后，元数据、引用、分段及磁盘文件必须彻底归零。
export function verifyZeroRefReclaim({ root, blobs, refs, segments }, expectedRemoved) {
  assert.ok(Array.isArray(expectedRemoved) && expectedRemoved.length > 0);
  const removedIds = new Set(expectedRemoved.map(item => item.blob_id));
  assert.equal(removedIds.size, expectedRemoved.length);
  const freedBytes = expectedRemoved.reduce((sum, item) => {
    assert.ok(Number.isSafeInteger(item.byte_len) && item.byte_len > 0);
    return sum + item.byte_len;
  }, 0);
  assert.equal(blobs.filter(row => removedIds.has(row.blob_id)).length, 0);
  assert.equal(refs.filter(row => removedIds.has(row.blob_id)).length, 0);
  assert.equal(segments.filter(row => removedIds.has(row.blob_id)).length, 0);
  const remainingFiles = listTzFiles(root);
  assert.equal(remainingFiles.filter(name => removedIds.has(name)).length, 0);
  return { freedFiles: expectedRemoved.length, freedBytes, remainingFiles: remainingFiles.length };
}

export function verifyCompactRows(state, native, folded) {
  const { sessions, streams, children, rows } = state;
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
  const parsedTool = item(tool);
  assert.ok(!tool.subagent_session_id && tool.turn_index === user.turn_index && tool.anchor_seq > user.anchor_seq);
  assert.equal(parsedTool.itemKey, "t" + tool.turn_index + ":tool_call:tc-ansi");
  assert.equal(tool.payload_raw_bytes, output.length);
  assert.equal(tool.truncated_bytes, 0);
  const { epoch, originals } = verifyOriginalsHeader(tool, parsedTool);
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
    assert.equal(tool.payload_blob_id, pieces.at(-1).id);
    assert.equal(parsedTool.textDelta, preview("offloaded"));
  } else {
    assert.ok(Number.isSafeInteger(tool.compacted_at_ms) && tool.compacted_at_ms > 0);
    assert.equal(tool.payload_blob_id, null);
    assert.equal(parsedTool.textDelta, cold);
  }
  return {
    ...verifyCompactObjects(state, tool, parsedTool, epoch, folded),
    protected: digest([session, stream, child, protectedRows, tool.anchor_seq, tool.event_seq, tool.created_at_ms]),
    originals,
    compactedAtMs: tool.compacted_at_ms,
    history: digest(rows), folded: Number(folded), raw: tool.payload_raw_bytes,
    freed: tool.payload_raw_bytes - Buffer.byteLength(cold),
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
    root,
    sessions: control.prepare("SELECT session_id, workspace_id, title, harness_id, native_session_id, archived, is_worktree FROM sessions").all(),
    streams: transcript.prepare("SELECT root_session_id, generation, has_write_gap, last_event_seq FROM transcript_sessions").all(),
    children: transcript.prepare("SELECT * FROM session_subagents").all(),
    rows: transcript.prepare("SELECT * FROM transcript_events ORDER BY anchor_seq").all(),
    segments: transcript.prepare("SELECT * FROM history_segments ORDER BY byte_offset").all(),
    blobs: transcript.prepare("SELECT * FROM blobs").all(),
    refs: transcript.prepare("SELECT * FROM session_blob_refs").all(),
  }, native, folded);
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
