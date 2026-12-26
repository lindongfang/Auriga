// IMB-014。只在本轮两扇窗口和节点完全退出后读专用库，输出只含计数和核对所需摘要。
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { pathToFileURL } from "node:url";
import { digest, testFile } from "./vue-upgrade-state.mjs";

const kinds = new Map([["SessionCreate", "session_create"], ["SessionRename", "session_rename"],
  ["SessionConfigUpdate", "session_config_update"], ["SessionPrompt", "session_prompt"]]);
const pathKey = path => resolve(path.startsWith("\\\\?\\") ? path.slice(4) : path).toLowerCase();

export function verifyReceipts(root, phase, control, transcript) {
  const restart = phase === "receipt-restart";
  assert.ok(restart || phase === "receipt-first");
  for (const [db, version] of [[control, 9], [transcript, 7]]) {
    assert.equal(db.prepare("PRAGMA user_version").get().user_version, version);
    assert.equal(db.prepare("PRAGMA integrity_check").get().integrity_check, "ok");
    assert.equal(db.prepare("PRAGMA foreign_key_check").get(), undefined);
  }
  const owners = control.prepare("SELECT node_id FROM node_identity").all();
  assert.ok(owners.length === 1 && owners[0].node_id);
  const sessions = control.prepare(
    "SELECT session_id, title, native_session_id, harness_id, archived, w.canonical_path " +
    "FROM sessions s JOIN workspaces w USING(workspace_id)").all();
  const expected = restart ? ["IM14C1", "IM14C2", "IM14D", "IM14F"] : ["IM14C1", "IM14D"];
  assert.deepEqual(sessions.map(row => row.title).sort(), expected);
  assert.equal(new Set(sessions.map(s => s.native_session_id)).size, expected.length);
  assert.equal(readFileSync(testFile(root, "sequence"), "utf8"), String(expected.length));
  const receipts = control.prepare(
    "SELECT client_id,request_id,fingerprint,kind,receipt_version,payload FROM command_idempotency").all();
  assert.equal(receipts.length, restart ? 19 : 10);
  const records = [], fingerprints = new Map();
  assert.equal(transcript.prepare("SELECT count(*) n FROM transcript_sessions").get().n, expected.length);
  assert.equal(transcript.prepare("SELECT count(*) n FROM gap_ranges").get().n, 0);
  assert.equal(transcript.prepare("SELECT count(*) n FROM active_dirty_sessions").get().n, 0);
  const mapped = receipts.map(row => {
    assert.ok(row.client_id === "local:owner" && row.request_id && row.receipt_version === 1 &&
      kinds.has(row.kind) && row.fingerprint);
    const value = JSON.parse(row.payload);
    assert.deepEqual(Object.keys(value), [row.kind]);
    const data = value[row.kind];
    assert.ok(data.session_id && sessions.some(s => s.session_id === data.session_id));
    records.push({ request: digest(row.request_id), target: kinds.get(row.kind) + " " + digest(data.session_id) });
    return { kind: row.kind, fingerprint: row.fingerprint, data };
  });
  assert.equal(new Set(records.map(r => r.request)).size, records.length);
  for (const row of sessions) {
    const left = row.title.startsWith("IM14C");
    assert.ok(row.harness_id === "codex" && !row.archived);
    assert.match(row.native_session_id, /^codex-thread:codex-raw-root-[1-9]\d*$/);
    assert.equal(pathKey(row.canonical_path), pathKey(resolve(root, left ? "workspace" : "partner")));
    const own = mapped.filter(record => record.data.session_id === row.session_id);
    for (const kind of kinds.keys()) {
      const renames = row.title === "IM14F" ? 1 : 2;
      assert.equal(own.filter(record => record.kind === kind).length, kind === "SessionRename" ? renames : 1);
    }
    const create = own.find(record => record.kind === "SessionCreate");
    fingerprints.set(row.title, create.fingerprint);
    const stream = transcript.prepare(
      "SELECT generation,last_event_seq,has_write_gap FROM transcript_sessions WHERE root_session_id=?"
    ).get(row.session_id);
    assert.ok(stream && !stream.has_write_gap && stream.generation === create.data.generation);
    // 不取消息正文，只检查同代、唯一轮次、用户消息和受控驱动结果及其终结条目。
    const events = transcript.prepare(
      "SELECT generation,event_seq,turn_index,item_kind,json_extract(payload_json,'$.isComplete') done," +
      "json_extract(payload_json,'$.itemKey') LIKE '%:turn_end' ended FROM transcript_events " +
      "WHERE root_session_id=? ORDER BY event_seq").all(row.session_id);
    assert.ok(events.every(e => e.generation === stream.generation && e.event_seq <= stream.last_event_seq));
    assert.deepEqual(events.filter(e => e.item_kind === "user_prompt").map(e => [e.turn_index, e.done]), [[0, 1]]);
    const answers = events.filter(e => e.item_kind === "assistant_message");
    assert.deepEqual(answers.map(e => e.turn_index), [0, 0]);
    assert.ok(answers[1].done && answers[1].ended && !answers[0].ended);
  }
  if (restart) {
    // 两侧都复用各自的目录与初始标题。左侧配置相同，右侧只将创建模型改回默认。
    assert.equal(fingerprints.get("IM14C1"), fingerprints.get("IM14C2"));
    assert.notEqual(fingerprints.get("IM14D"), fingerprints.get("IM14F"));
  }
  return { node: digest(owners[0].node_id), records, sessions: sessions.length, turns: expected.length };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [, , root, phase] = process.argv;
  let control, transcript;
  try {
    control = new DatabaseSync(testFile(root, "data", "control.db"), { readOnly: true });
    transcript = new DatabaseSync(testFile(root, "data", "transcript.db"), { readOnly: true });
    console.log(JSON.stringify(verifyReceipts(root, phase, control, transcript)));
  } catch (error) {
    const position = /vue-receipts-state\.mjs:\d+:\d+/.exec(error?.stack ?? "")?.[0] ?? "unknown";
    console.log(JSON.stringify({ failed: true, position }));
    process.exitCode = 1;
  } finally {
    transcript?.close();
    control?.close();
  }
}
