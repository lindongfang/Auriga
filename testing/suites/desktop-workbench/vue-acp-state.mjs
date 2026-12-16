import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { pathToFileURL } from "node:url";
import { testFile } from "./vue-upgrade-state.mjs";

const texts = [
  '  ACP first "原文"  ', ' ACP second \\sample ', "[PERM_ASK] ACP approval",
  " ACP queued ", "[SLOW_CANCEL] ACP stop", "  ACP resumed  ", "[PERM_ASK] ACP after restart",
];

function windows(path) {
  return path.replace(/^\\\\\?\\(?=[a-z]:\\)/i, "").replaceAll("/", "\\").toLowerCase();
}

function parseInput(line) {
  const tab = line.indexOf("\t");
  assert.ok(tab > 0 && /^[1-9]\d*$/.test(line.slice(0, tab)));
  const raw = line.slice(tab + 1);
  const frame = JSON.parse(raw);
  // 选择回复使用原始 JSON 数字。禁止把数字变为同显示值的字符串或别的词法形式。
  if (frame.result) {
    const literal = frame.result.outcome.optionId === "allow_once" ? '"allow_once"' : "42";
    assert.ok(raw.includes('"optionId":' + literal + "}"));
  }
  return { pid: Number(line.slice(0, tab)), frame };
}

export function verifyAcpWire(root, lines, events, counts, mode, trace = {}) {
  Object.assign(trace, { frames: lines.length, events: events.length, counters: counts.length });
  const wire = lines.map(parseInput);
  const launches = events.filter(row => row.event === "spawn");
  assert.equal(launches.length, 4);
  assert.equal(events.length, launches.length + events.filter(row => row.event === "rpc").length);
  const workspace = join(root, "workspace");
  const probe = join(root, "data", "runtime", "acp-probe-cwd");
  const native = "mock-native-" + launches[2].pid + "-1";
  const info = wire[0].frame.params.info;
  assert.ok(info.name === "auriga-harness-driver" && typeof info.version === "string" && info.version);
  const expected = [];
  const dispatched = [];
  let seq = 0, pid;
  function rpc(method, params) {
    expected.push({ pid, frame: { jsonrpc: "2.0", id: ++seq, method, params } });
    dispatched.push({ event: "rpc", pid, method, params });
  }
  function connect(i) {
    const launch = launches[i];
    assert.ok(Number.isSafeInteger(launch.pid) && launch.pid > 0);
    assert.equal(windows(launch.cwd), windows(i < 2 ? probe : workspace));
    assert.equal(launch.argCount, 1);
    assert.deepEqual(launch.args, ["acp"]);
    dispatched.push(launch);
    pid = launch.pid;
    seq = 0;
    rpc("initialize", { protocolVersion: 2, info: { name: "auriga-harness-driver", version: info.version },
      ...(i < 2 ? {} : { capabilities: { elicitation: { form: {}, url: {} } } }) });
  }
  function prompt(index) {
    rpc("session/prompt", { sessionId: native, prompt: [{ type: "text", text: texts[index] }] });
  }
  function session(method) {
    const cwd = wire[expected.length]?.frame.params?.cwd;
    assert.equal(windows(cwd), windows(workspace));
    rpc(method, { ...(method === "session/new" ? {} : { sessionId: native }), cwd, mcpServers: [] });
  }

  // 驱动页、新建页各自冷启动，探测进程不建会话。再核对实际送进同一会话进程的每个字段。
  connect(0);
  connect(1);
  connect(2);
  session("session/new");
  prompt(0);
  prompt(1);
  rpc("session/set_model", { sessionId: native, modelId: "gemini-3.1-flash" });
  rpc("session/set_model", { sessionId: native, modelId: "gemini-3.1-pro" });
  rpc("session/set_mode", { sessionId: native, modeId: "plan" });
  prompt(2);
  // 这两类帧由替身内层循环直接消费，只在原始输入和独立计数器可见。
  expected.push({ pid, frame: { jsonrpc: "2.0", id: 9001,
    result: { outcome: { outcome: "selected", optionId: 42 } } } });
  prompt(3);
  prompt(4);
  expected.push({ pid, frame: { jsonrpc: "2.0", method: "session/cancel", params: { sessionId: native } } });
  connect(3);
  session("session/resume");
  prompt(5);
  prompt(6);
  expected.push({ pid, frame: { jsonrpc: "2.0", id: 9001,
    result: { outcome: { outcome: "selected", optionId: "allow_once" } } } });
  assert.equal(wire.length, expected.length);
  for (const [i, frame] of expected.entries()) {
    trace.frame = i + 1;
    assert.deepEqual(wire[i], frame);
  }
  trace.frame = 0;
  assert.deepEqual(events, dispatched);
  assert.equal(mode.modes.currentModeId, "plan");
  assert.equal(mode.models.currentModelId, "gemini-3.1-pro");
  const pair = ["wire_prompt", "session_prompt"];
  assert.deepEqual(counts, [
    "initialize", "initialize", "initialize", "wire_new", "session_new", ...pair, ...pair, ...pair,
    "perm_decision:selected:num:42", ...pair, ...pair, "wire_cancel", "slow_cancel_received",
    "initialize", "session_resume", ...pair, ...pair, "perm_decision:selected:str:allow_once",
  ]);
  return native;
}

export function verifyAcpState(control, transcript, native, trace = {}) {
  for (const [db, expected] of [[control, 9], [transcript, 7]]) {
    assert.equal(db.prepare("PRAGMA user_version").get().user_version, expected);
    assert.equal(db.prepare("PRAGMA integrity_check").get().integrity_check, "ok");
    assert.equal(db.prepare("PRAGMA foreign_key_check").get(), undefined);
  }
  const sessions = control.prepare("SELECT * FROM sessions").all();
  assert.equal(sessions.length, 1);
  const [session] = sessions;
  assert.ok(session.harness_id === "agy" && session.title === "VueCheck" && !session.archived &&
    session.native_session_id === native);
  const streams = transcript.prepare("SELECT * FROM transcript_sessions").all();
  assert.equal(streams.length, 1);
  const [stream] = streams;
  assert.ok(stream.root_session_id === session.session_id && stream.generation && !stream.has_write_gap);
  assert.equal(transcript.prepare("SELECT count(*) AS n FROM gap_ranges").get().n, 0);
  const rows = transcript.prepare("SELECT * FROM transcript_events ORDER BY anchor_seq").all();
  assert.ok(rows.every(row => row.root_session_id === session.session_id && row.generation === stream.generation &&
    row.event_seq >= row.anchor_seq && row.event_seq <= stream.last_event_seq && !row.subagent_session_id));
  const turns = rows.filter(row => row.item_kind === "user_prompt");
  const messages = rows.filter(row => row.item_kind === "assistant_message")
    .map(row => ({ row, item: JSON.parse(row.payload_json) }));
  const ends = messages.filter(({ item }) => item.itemKey.endsWith(":turn_end"));
  const cards = rows.filter(row => row.item_kind === "approval_card");
  Object.assign(trace, {
    prompts: turns.length, messages: messages.length, ends: ends.length, cards: cards.length,
    complete: ends.filter(({ row, item }) => row.is_complete === 1 && item.isComplete === true).length,
    missing: ends.filter(({ item }) => item.textDelta == null).length,
    empty: ends.filter(({ item }) => item.textDelta === "").length,
  });
  assert.deepEqual(turns.map(row => JSON.parse(row.payload_json).textDelta), texts);
  assert.equal(new Set(rows.map(row => row.turn_index)).size, texts.length);
  const ack = "ack:safe-chunk-1 safe-chunk-2";
  const responses = [ack, ack, "perm-before perm-selected:num:42", ack, "started-work ", ack,
    "perm-before perm-selected:str:allow_once"];
  for (const [i, prompt] of turns.entries()) {
    trace.turn = i + 1;
    const assistant = messages.filter(({ row }) => row.turn_index === prompt.turn_index);
    const end = ends.filter(({ row }) => row.turn_index === prompt.turn_index);
    assert.equal(end.length, 1);
    const { row, item } = end[0];
    assert.ok(end[0] === assistant.at(-1));
    assert.equal(row.is_complete, 1);
    assert.equal(item.kind, "assistant_message");
    assert.equal(item.turnIndex, prompt.turn_index);
    assert.equal(item.itemKey, "t" + prompt.turn_index + ":turn_end");
    assert.equal(item.isComplete, true);
    // 展示库 merge_into_batch 将实时事件的 None 和 Some("") 都持久化为空串。
    // 取消由独立的 session/cancel 帧、替身接收计数以及对应回合的实际输出证明。
    assert.equal(item.textDelta, "");
    assert.equal(assistant.map(({ item }) => item.textDelta ?? "").join(""), responses[i]);
  }
  trace.turn = 0;
  assert.deepEqual(cards.map(row => row.turn_index), [turns[2].turn_index, turns[6].turn_index]);
  const audit = control.prepare("SELECT session_id, approval_id, decision, selected_option_id FROM approval_audit").all();
  trace.audits = audit.length;
  assert.equal(audit.length, 2);
  const ids = new Set();
  for (const [i, row] of cards.entries()) {
    const card = JSON.parse(row.approval_card_json);
    assert.equal(card.status, "approved");
    assert.equal(card.options.find(item => item.optionId === card.selectedOptionId)?.label,
      ["Allow Numeric 42", "Allow Once"][i]);
    assert.ok(card.approvalId && !ids.has(card.approvalId));
    ids.add(card.approvalId);
    const record = audit.find(item => item.approval_id === card.approvalId);
    assert.ok(record && record.session_id === session.session_id &&
      record.decision === "selected" && record.selected_option_id === card.selectedOptionId);
  }
  return { probes: 2, prompts: turns.length, settings: 3, approvals: audit.length, cancellations: 1, resumes: 1 };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [, , root, operation] = process.argv;
  const trace = {};
  let control, transcript;
  try {
    assert.equal(operation, "acp");
    const read = name => readFileSync(testFile(root, name), "utf8");
    const lines = name => read(name).trimEnd().split(/\r?\n/);
    const native = verifyAcpWire(root, lines("acp-stdin.log"), lines("acp-events.jsonl").map(line => JSON.parse(line)),
      lines("acp-counts.log"), JSON.parse(read("acp-mode.json")), trace);
    control = new DatabaseSync(testFile(root, "data", "control.db"), { readOnly: true });
    transcript = new DatabaseSync(testFile(root, "data", "transcript.db"), { readOnly: true });
    console.log(JSON.stringify(verifyAcpState(control, transcript, native, trace)));
  } catch (error) {
    const position = /vue-acp-state\.mjs:\d+:\d+/.exec(error?.stack ?? "")?.[0] ?? "unknown";
    // 仅输出计数和从 1 开始的核验位置。缺少观测或不在该循环中记 0。
    const acpCounts = [
      trace.frames, trace.events, trace.counters, trace.frame, trace.prompts, trace.messages,
      trace.ends, trace.complete, trace.missing, trace.empty, trace.turn, trace.cards, trace.audits,
    ].map(n => Number.isSafeInteger(n) && n >= 0 ? n : 0);
    console.log(JSON.stringify({ failed: true, position, acpCounts }));
    process.exitCode = 1;
  } finally {
    transcript?.close();
    control?.close();
  }
}
