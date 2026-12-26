// IVW-023 的离线正反例。覆盖 D-18 共享 tz-seg-* 折叠保留与全局零引用物理回收两条路径。
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readdirSync, realpathSync, rmdirSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { zstdCompressSync } from "node:zlib";
import { verifyCompactRows, verifyCompactWire, verifyZeroRefReclaim } from "./vue-compact-state.mjs";

const sha256 = data => createHash("sha256").update(data).digest("hex");
const start = "\x1b[38;5;196m";
const end = "中\x1b[0m";
const raw = [Buffer.from(start + "A".repeat(65525)), Buffer.from("A".repeat(11) + end)];
const packed = raw.map(bytes => zstdCompressSync(bytes));
const preview = marker => start + "A".repeat(439) + "\n...[" + marker + "]...\n" + "A".repeat(443) + end;
const native = "mock-native-2-1";
const scope = { root_session_id: "root", generation: "g" };
const child = "ansi-dup-child";
const toolItemKey = "t0:tool_call:tc-ansi";

function blob(bytes, compressed, prefix = "tz-seg-") {
  const sha = sha256(bytes);
  return {
    blob_id: prefix + sha.slice(0, 32), sha256_hex: sha, raw_byte_len: bytes.length, byte_len: compressed.length,
    storage_kind: "offload_text", media_type: "text/plain; charset=utf-8", compression: "zstd",
    is_ephemeral: 0, root_session_id: null, owner_client_id: null, expires_at_ms: null,
  };
}

function buildWitness(anchor, piece, offset) {
  const encoded = JSON.stringify([
    "auriga.original.page/1", scope.root_session_id, scope.generation, anchor,
    toolItemKey, null, "raw_message", anchor, offset, piece.raw_byte_len, piece.sha256_hex,
  ]);
  const pref = `witness-raw_message-${sha256(encoded)}-`;
  const stem = pref + anchor.toString(16).padStart(16, "0");
  return `${stem}-${sha256(stem)}`;
}

function buildOriginalsHeader(anchor, blobs) {
  const body = {
    epoch: anchor, bytes: 65554, supplied: anchor, restricted: false,
    event_sha: sha256(Buffer.concat(raw)),
    preview: start + "A".repeat(100), header_tail: "A".repeat(25) + end,
    open_at: null, private_head: start + "A".repeat(100), media: [],
  };
  const tail = blobs.at(-1);
  const endIdentity = JSON.stringify([
    "original-end/2", scope.root_session_id, scope.generation, anchor,
    toolItemKey, null, "raw_message", anchor, anchor, 65554,
    [65536, tail.raw_byte_len, tail.blob_id, tail.sha256_hex], sha256(JSON.stringify(body)),
  ]);
  return {
    aurigaOriginalsV1: { last_event: sha256("event-2"), body, input: null, output: null },
    aurigaOriginalsMask: 1,
    aurigaOriginalEnds: [sha256(endIdentity)],
  };
}

function sample(t) {
  const base = mkdtempSync(join(realpathSync.native(tmpdir()), "auri-vue-compact-"));
  const root = join(base, "vi-0123456789abcdef");
  const shard = join(root, "data", "blobs", "tz");
  mkdirSync(shard, { recursive: true });
  t.after(() => {
    for (const file of readdirSync(shard)) unlinkSync(join(shard, file));
    for (const dir of [shard, join(root, "data", "blobs"), join(root, "data"), root, base]) rmdirSync(dir);
  });
  const blobs = raw.map((bytes, i) => blob(bytes, packed[i]));
  const paths = blobs.map(b => join(shard, b.blob_id));
  paths.forEach((path, i) => writeFileSync(path, packed[i]));
  const refs = blobs.map(b => ({ root_session_id: "root", blob_id: b.blob_id }));
  const textSegments = blobs.map((b, i) => ({
    ...scope, anchor_seq: 2, field: "text",
    byte_offset: i * 65536, byte_len: b.raw_byte_len, blob_id: b.blob_id,
  }));
  const rawSegments = blobs.map((b, i) => ({
    ...scope, anchor_seq: 2, field: "raw_message",
    byte_offset: i * 65536, byte_len: b.raw_byte_len, blob_id: b.blob_id,
  }));
  const witnessSegments = blobs.map((b, i) => ({
    ...scope, anchor_seq: 2, field: buildWitness(2, b, i * 65536),
    byte_offset: i * 65536, byte_len: b.raw_byte_len, blob_id: b.blob_id,
  }));
  const segments = [...textSegments, ...rawSegments, ...witnessSegments];
  const row = (seq, item_kind, payload, subagent_session_id = "") => ({
    ...scope, item_kind, subagent_session_id, turn_index: 0, event_seq: seq, anchor_seq: seq,
    created_at_ms: seq, payload_json: JSON.stringify(payload), is_complete: 1, compacted_at_ms: null, payload_blob_id: null,
  });
  const delegation = { status: "completed", delegationId: "link", subagentSessionId: child };
  const replies = (seq, id, textDelta) => [
    row(seq, "assistant_message", { textDelta }, id),
    row(seq + 1, "assistant_message", { textDelta: "", isComplete: true,
      itemKey: (id ? "sub:" + id + ":" : "") + "t0:turn_end" }, id),
  ];
  const originals = buildOriginalsHeader(2, blobs);
  const state = {
    root, blobs, refs, segments,
    sessions: [{ session_id: "root", harness_id: "agy", native_session_id: native, title: "VueCheck", archived: 1, is_worktree: 0 }],
    streams: [{ ...scope, has_write_gap: 0, last_event_seq: 7 }],
    children: [{ ...scope, parent_session_id: "root", subagent_session_id: child, title: "ANSI Dup Child",
      status: "completed", delegation_id: "link", parent_anchor_seq: 3, parent_turn_index: 0 }],
    rows: [
      row(1, "user_prompt", { textDelta: "acp029-ansi-dup-delegation" }),
      { ...row(2, "tool_call", { itemKey: toolItemKey, textDelta: preview("offloaded"), ...originals }),
        payload_blob_id: blobs[1].blob_id, truncated_bytes: 0, payload_raw_bytes: 65554 },
      row(3, "subagent_delegation", { delegation }),
      ...replies(4, child, "ansi-dup-child-ok"), ...replies(6, "", "ansi-dup-root-ok"),
    ],
  };
  return { state, paths, shard, originals };
}

test("D-18 共享三类分段与物理留存：折叠清除展示段但保留原文、校验、引用和重开一致性", t => {
  const { state, paths, originals } = sample(t);
  const seed = verifyCompactRows(state, native, false);
  assert.equal(seed.raw, 65554);
  assert.equal(seed.freed, 64620);
  assert.equal(seed.blobFiles, 2);
  assert.equal(seed.blobBytes, packed[0].length + packed[1].length);
  assert.equal(seed.textSegments, 2);
  assert.equal(seed.originalSegments, 2);
  assert.equal(seed.witnessSegments, 2);

  const folded = structuredClone(state);
  Object.assign(folded.rows[1], {
    compacted_at_ms: 100, payload_blob_id: null,
    payload_json: JSON.stringify({ itemKey: toolItemKey, textDelta: preview("cold-compacted by auriga"), ...originals }),
  });
  // 残留 text 展示分段必须被拒绝
  assert.throws(() => verifyCompactRows(folded, native, true));
  folded.segments = folded.segments.filter(s => s.field !== "text");

  const written = verifyCompactRows(folded, native, true);
  assert.equal(written.protected, seed.protected);
  assert.equal(written.originals, seed.originals);
  assert.equal(written.blobFiles, 2);
  assert.equal(written.blobBytes, seed.blobBytes);
  assert.equal(written.textSegments, 0);
  assert.equal(written.originalSegments, 2);
  assert.equal(written.witnessSegments, 2);
  assert.deepEqual(verifyCompactRows(structuredClone(folded), native, true), written);

  // 折叠后误删仍在有效引用的共享对象、引用、原文段或校验段均必须失败
  for (const [i, path] of paths.entries()) {
    unlinkSync(path);
    assert.throws(() => verifyCompactRows(folded, native, true));
    writeFileSync(path, packed[i]);
  }
  for (const key of ["blobs", "refs"]) {
    assert.throws(() => verifyCompactRows({ ...folded, [key]: [] }, native, true));
  }
  assert.throws(() => verifyCompactRows({ ...folded, segments: folded.segments.filter(s => s.field !== "raw_message") }, native, true));
  assert.throws(() => verifyCompactRows({ ...folded, segments: folded.segments.filter(s => !s.field.startsWith("witness-")) }, native, true));
});

test("全局零引用物理回收正对照：全部引用解除后元数据、引用、分段及磁盘文件必须彻底归零", t => {
  const { state, paths, shard } = sample(t);
  const removed = structuredClone(state.blobs);
  // 仍存在磁盘文件或任一元数据表残留时必须拒绝
  assert.throws(() => verifyZeroRefReclaim(state, removed));
  const reclaimed = { root: state.root, blobs: [], refs: [], segments: [] };
  assert.throws(() => verifyZeroRefReclaim(reclaimed, removed));
  paths.forEach(path => unlinkSync(path));
  const summary = verifyZeroRefReclaim(reclaimed, removed);
  assert.equal(summary.freedFiles, 2);
  assert.equal(summary.freedBytes, packed[0].length + packed[1].length);
  assert.equal(summary.remainingFiles, 0);
  // 任意单件回写残留（磁盘、blobs、refs 或 segments）均必须被拦截
  for (const [i, path] of paths.entries()) {
    writeFileSync(path, packed[i]);
    assert.throws(() => verifyZeroRefReclaim(reclaimed, removed));
    unlinkSync(path);
  }
  for (const key of ["blobs", "refs", "segments"]) {
    assert.throws(() => verifyZeroRefReclaim({ ...reclaimed, [key]: [state[key][0]] }, removed));
  }
  // 无关非移除独占对象仍允许按归属独立存在（仅断言目标归零）
  const otherBytes = Buffer.from("unrelated-retained-object");
  const otherPacked = zstdCompressSync(otherBytes);
  const other = blob(otherBytes, otherPacked, "tz-");
  writeFileSync(join(shard, other.blob_id), otherPacked);
  const isolated = verifyZeroRefReclaim({ root: state.root, blobs: [other], refs: [{ root_session_id: "other", blob_id: other.blob_id }], segments: [] }, removed);
  assert.equal(isolated.freedFiles, 2);
  assert.equal(isolated.remainingFiles, 1);
});

test("末段指针、三类分段、witness 校验键、原文清单哈希及会话引用全部由固定输入约束", t => {
  const { state } = sample(t);
  verifyCompactRows(state, native, false);
  const reject = mutate => {
    const copy = structuredClone(state);
    mutate(copy);
    assert.throws(() => verifyCompactRows(copy, native, false));
  };
  reject(s => { s.rows[1].payload_blob_id = s.blobs[0].blob_id; });
  reject(s => { s.rows[1].payload_json = s.rows[1].payload_json.replace("offloaded", "missing"); });
  reject(s => { s.rows[1].truncated_bytes = 1; });
  reject(s => { s.rows[1].payload_raw_bytes--; });
  reject(s => { s.rows[3].compacted_at_ms = 100; });
  reject(s => { s.children[0].status = "running"; });
  reject(s => { s.refs[1].root_session_id = "foreign"; });
  reject(s => { s.refs[1].blob_id = s.refs[0].blob_id; });
  reject(s => {
    const p = JSON.parse(s.rows[1].payload_json);
    p.aurigaOriginalEnds = ["0".repeat(64)];
    s.rows[1].payload_json = JSON.stringify(p);
  });
  reject(s => {
    const p = JSON.parse(s.rows[1].payload_json);
    p.aurigaOriginalsMask = 0;
    s.rows[1].payload_json = JSON.stringify(p);
  });
  reject(s => { s.segments[0].blob_id = s.blobs[1].blob_id; });
  reject(s => { s.segments[2].blob_id = s.blobs[1].blob_id; });
  reject(s => { s.segments[4].field = "witness-raw_message-tampered"; });
  for (const patch of [{ root_session_id: "foreign" }, { generation: "other" }, { field: "diff_text" },
    { anchor_seq: 1 }, { byte_offset: 65535 }, { byte_len: 17 }]) {
    reject(s => Object.assign(s.segments[1], patch));
  }
  for (const patch of [{ sha256_hex: state.blobs[0].sha256_hex.slice(0, 32) + "0".repeat(32) },
    { raw_byte_len: 65554 }, { byte_len: packed[0].length + 1 }, { compression: "none" },
    { storage_kind: "attachment" }, { is_ephemeral: 1 }]) {
    reject(s => Object.assign(s.blobs[0], patch));
  }
  for (const key of ["blobs", "refs", "segments"]) {
    reject(s => s[key].shift());
    reject(s => s[key].push(s[key][1]));
  }
});

test("缺件、多件、换段和逐段内容错误均失败，即使登记的压缩字节数一致", t => {
  const { state, paths, shard } = sample(t);
  const reject = () => assert.throws(() => verifyCompactRows(state, native, false));
  for (const [i, path] of paths.entries()) {
    unlinkSync(path);
    reject();
    for (const wrong of [packed[1 - i], zstdCompressSync(Buffer.alloc(raw[i].length, 65))]) {
      writeFileSync(path, wrong);
      state.blobs[i].byte_len = wrong.length;
      reject();
    }
    writeFileSync(path, packed[i]);
    state.blobs[i].byte_len = packed[i].length;
  }
  verifyCompactRows(state, native, false);
  const body = Buffer.concat(raw);
  const compressed = zstdCompressSync(body);
  const legacy = blob(body, compressed, "tz-");
  writeFileSync(join(shard, legacy.blob_id), compressed);
  reject();
  paths.forEach(path => unlinkSync(path));
  state.rows[1].payload_blob_id = legacy.blob_id;
  state.blobs = [legacy];
  state.refs = [{ root_session_id: "root", blob_id: legacy.blob_id }];
  state.segments = [];
  reject();
});

test("归档浏览不能重复发送合成请求或重新启动驱动", () => {
  const root = "vi-0123456789abcdef";
  const cwd = join(root, "workspace");
  const spawn = (pid, path) => ({ event: "spawn", pid, cwd: path, argCount: 1, args: ["acp"] });
  const events = [spawn(1, join(root, "data", "runtime", "acp-probe-cwd"))];
  const lines = [];
  const rpc = (pid, id, method, params) => {
    events.push({ event: "rpc", pid, method, params });
    lines.push(pid + "\t" + JSON.stringify({ jsonrpc: "2.0", id, method, params }));
  };
  const hello = { protocolVersion: 2, info: { name: "auriga-harness-driver", version: "test" } };
  rpc(1, 1, "initialize", hello);
  events.push(spawn(2, cwd));
  rpc(2, 1, "initialize", { ...hello, capabilities: { elicitation: { form: {}, url: {} } } });
  rpc(2, 2, "session/new", { cwd });
  rpc(2, 3, "session/prompt", { sessionId: native, prompt: [{ type: "text", text: "acp029-ansi-dup-delegation" }] });
  assert.equal(verifyCompactWire(root, 2, lines, events), native);
  assert.throws(() => verifyCompactWire(root, 2, [...lines, lines.at(-1)], events));
  assert.throws(() => verifyCompactWire(root, 2, lines, [...events, events[0]]));
});
