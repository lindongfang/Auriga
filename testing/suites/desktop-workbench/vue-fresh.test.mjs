// IVS-016 的离线反例。仅使用内存库与固定的合成字节。
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { digest, verifyUpgrade, verifyLocalWire } from "./vue-upgrade-state.mjs";
import { verifyAttachments, verifyPasteRefs } from "./vue-interaction-state.mjs";
import { pasteAudit, pasteBridge, uploads } from "./vue-paste.mjs";

const ids = uploads.map((_, i) => "12345678-1234-4123-abcd-00000000000" + i);
const samples = uploads.map(({ base64 }) => Buffer.from(base64, "base64"));
const session = { session_id: "sid", native_session_id: "codex-thread:codex-raw-root-12", title: "VueCheck" };
const stamp = digest(["node", "sid", "gen"]);
const words = ["已附加 1 个附件", "Check image", "已附加 1 个附件"];

function store(t) {
  const db = new DatabaseSync(":memory:");
  t.after(() => db.close());
  db.exec("CREATE TABLE blobs(root_session_id, blob_id, byte_len, raw_byte_len, sha256_hex, media_type," +
    " is_ephemeral, expires_at_ms, storage_kind, compression, owner_client_id);" +
    "CREATE TABLE session_blob_refs(root_session_id, blob_id, created_at_ms)");
  for (const i of [2, 0, 1]) {
    const bytes = samples[i];
    db.prepare("INSERT INTO blobs VALUES('sid',?,?,?,?,?,0,NULL,'attachment','none','local:owner')")
      .run(ids[i], bytes.length, bytes.length, createHash("sha256").update(bytes).digest("hex"), uploads[i].type);
    db.prepare("INSERT INTO session_blob_refs VALUES('sid',?,1)").run(ids[i]);
  }
  return db;
}

test("只把原根会话的三项唯一正式附件按实际样本顺序交接", t => {
  const db = store(t);
  const state = { transcript: db, sessions: [session] };
  assert.deepEqual(verifyPasteRefs(state).ids, ids);
  verifyAttachments(state, samples, null);
  for (const change of [
    "UPDATE blobs SET root_session_id='other' WHERE rowid=1",
    "UPDATE session_blob_refs SET root_session_id='other' WHERE rowid=1",
    "INSERT INTO session_blob_refs SELECT * FROM session_blob_refs LIMIT 1",
    "DELETE FROM session_blob_refs WHERE rowid=1",
    "UPDATE blobs SET is_ephemeral=1", "UPDATE blobs SET expires_at_ms=1",
    "UPDATE blobs SET byte_len=0", "UPDATE blobs SET raw_byte_len=0",
    "UPDATE blobs SET sha256_hex=(SELECT sha256_hex FROM blobs LIMIT 1)",
    "UPDATE blobs SET owner_client_id='other'", "UPDATE blobs SET storage_kind='diff'",
    "UPDATE blobs SET media_type='image/png'", "UPDATE blobs SET compression='zstd'",
    "UPDATE blobs SET blob_id='../bad' WHERE rowid=1;UPDATE session_blob_refs SET blob_id='../bad' WHERE rowid=1",
  ]) {
    db.exec("SAVEPOINT sample;" + change);
    assert.throws(() => verifyPasteRefs(state));
    if (change.includes("root_session_id='other'")) assert.throws(() => verifyAttachments(state, samples, null));
    db.exec("ROLLBACK TO sample;RELEASE sample");
  }
});

function fresh() {
  const event = (seq, item_kind, body) => ({
    root_session_id: "sid", turn_index: 0, event_seq: seq, anchor_seq: seq, item_kind,
    subagent_session_id: "", truncated_bytes: 0, payload_blob_id: null, compacted_at_ms: null,
    approval_card_json: null, extracted_blobs_json: null, payload_json: JSON.stringify(body),
  });
  const prompts = [event(1, "user_prompt", { textDelta: "WorkbenchRound", isComplete: true })];
  const answers = [event(2, "assistant_message", { textDelta: "ok-pid=12\u2028line2\u2029line3" }),
    event(3, "assistant_message", { itemKey: "t0:turn_end", textDelta: "", isComplete: true })];
  return { prompts, answers, sessions: [session], streams: [{ root_session_id: "sid" }], node: "node",
    events: [...prompts, ...answers] };
}

test("首次使用与原根重开只保留同一条已完成的合成输入", () => {
  const initial = verifyUpgrade(fresh(), "fresh");
  assert.equal(initial.count, 3);
  assert.deepEqual(verifyUpgrade(fresh(), "reopen"), initial);
  for (const phase of ["invalid", "", "reopen"]) {
    const state = fresh();
    if (phase === "reopen") state.events.push(state.prompts[0]);
    assert.throws(() => verifyUpgrade(state, phase));
  }
  for (const [index, patch] of [[0, { textDelta: "WorkbenchRound-extra" }], [1, { textDelta: "ok-pid=bad" }],
    [2, { isComplete: false }], [2, { itemKey: "t1:turn_end" }]]) {
    const row = fresh(), event = row.events[index];
    event.payload_json = JSON.stringify({ ...JSON.parse(event.payload_json), ...patch });
    assert.throws(() => verifyUpgrade(row, "reopen"));
  }
});

test("受控调用识别重发、隐式续聊、跨会话和额外设置", () => {
  const frames = [{ method: "thread/start", params: {} }, { method: "turn/start", params: {
    threadId: "codex-raw-root-12", input: [{ type: "text", text: "WorkbenchRound" }],
  } }];
  const first = verifyLocalWire(frames, session, 1);
  assert.equal(first.turns, 1);
  const probe = ["initialize", "initialized", "model/list"].map(method => ({ method }));
  assert.equal(verifyLocalWire([...frames, ...probe], session, 1).beforeProbe, first.traffic);
  assert.notEqual(verifyLocalWire([...frames, ...probe, ...probe], session, 1).beforeProbe, first.traffic);
  for (const extra of [frames[1], { method: "thread/resume" }, { method: "turn/interrupt" }]) {
    assert.throws(() => verifyLocalWire([...frames, extra], session, 1));
  }
  for (const extra of [{ threadId: "other" }, { model: "test" }, { sandboxPolicy: {} },
    { input: [{ type: "text", text: "extra" }] }]) {
    const changed = structuredClone(frames);
    Object.assign(changed[1].params, extra);
    assert.throws(() => verifyLocalWire(changed, session, 1));
  }
});

function bootstrap() {
  return { backing: "attached_owner_pipe", platform: "tauri-windows", connected: true, nodeId: "node",
    grantedScope: "local_owner", localHost: { connected: true, grantedScope: "local_owner", nodeId: "node" },
    remoteNodes: [] };
}
function history() {
  return { sessionId: "sid", generation: "gen", subagentSessionId: null, hasWriteGap: false,
    items: words.map((text, turnIndex) => ({ text, turnIndex, kind: "user_prompt", stamp: { generation: "gen" } })) };
}
function captured(properties = {}, welcome = bootstrap()) {
  const audit = pasteAudit();
  audit.bootstrap(welcome);
  audit.command("desktop_send_frame", { frame: { type: "command", requestId: "read",
    command: { action: "session_history_page", payload: { sessionId: "sid" } } } });
  audit.receive({ type: "command_result", requestId: "read", outcome: { status: "ok",
    response: { action: "session_history_page", data: { ...history(), ...properties } } } });
  return audit;
}
function reply(i, change = {}) {
  return { url: "http://auriga-blob.localhost/nodes/node/" + ids[i], status: 200, redirected: false,
    headers: new Headers({ "Content-Type": i ? "image/png" : "text/plain; charset=utf-8",
      "Cache-Control": "no-store", "X-Content-Type-Options": "nosniff", "Cross-Origin-Resource-Policy": "same-site" }),
    arrayBuffer: async () => samples[i], ...change };
}

test("热附着前后实际发送的附件标识与原节点、原会话共同取摘要", async () => {
  for (const entries of [ids.slice(0, 1), ids.slice(1)]) {
    const audit = pasteAudit();
    audit.bootstrap(bootstrap());
    for (const id of entries) {
      audit.command("desktop_send_frame", { frame: { type: "command",
        command: { action: "session_prompt", payload: { sessionId: "sid", attachmentBlobIds: [id] } } } });
    }
    assert.equal(await audit.capture(), "sent " + digest(["node", "sid", ...entries]));
    await assert.rejects(audit.read(ids.join(","), () => assert.fail()));
  }
});

test("冷启从实际历史页核原会话，按三项已核实标识从授权旁路各取一次", async () => {
  const audit = captured();
  assert.equal(await audit.capture(), "ready " + stamp);
  let calls = 0;
  await audit.read(ids.join(","), async (url, options) => {
    const response = reply(calls++);
    assert.equal(url, response.url);
    assert.deepEqual([options.method, options.credentials, options.cache, options.redirect],
      ["GET", "omit", "no-store", "error"]);
    return response;
  });
  assert.equal(calls, 3);
  await assert.rejects(audit.read(ids.join(","), () => assert.fail()));
});

test("冷启拒绝伪造或不完整历史、权限变化、额外写入、重复标识和错内容", async () => {
  for (const args of [[{ sessionId: "other" }], [{ subagentSessionId: "child" }], [{ hasWriteGap: true }],
    [{ generation: "next" }], [{ items: [] }], [{}, { ...bootstrap(), grantedScope: "remote_client" }],
    [{}, { ...bootstrap(), remoteNodes: [{}] }]]) {
    await assert.rejects(async () => captured(...args).capture());
  }
  for (const action of ["session_prompt", "session_create", "session_config_update", "stage", "disconnect", "reconnect", "remote", "revoked", "switched"]) {
    const audit = captured();
    await audit.capture();
    let calls = 0;
    await assert.rejects(async () => {
      if (action === "disconnect") audit.disconnect();
      else if (action === "revoked" || action === "switched") {
        audit.receive({ type: "welcome", welcome: { nodeId: action === "switched" ? "other" : "node",
          grantedScope: action === "revoked" ? "remote_client" : "local_owner" } });
      } else if (action === "reconnect") audit.command("desktop_reconnect_host");
      else if (action === "remote") audit.command("desktop_remote_send_frame");
      else if (action === "stage") audit.command("desktop_stage_ephemeral_blob");
      else audit.command("desktop_send_frame", { frame: { type: "command", command: { action } } });
      await audit.read(ids.join(","), () => { calls++; return reply(0); });
    });
    assert.equal(calls, 0);
  }
  for (const value of ["", ids.slice(1).join(","), [ids[0], ids[0], ids[1]].join(","), "../bad," + ids.slice(1)]) {
    const audit = captured();
    await audit.capture();
    let calls = 0;
    await assert.rejects(audit.read(value, () => { calls++; return reply(0); }));
    assert.equal(calls, 0);
  }
  for (const change of [{ status: 403 }, { url: "http://example.invalid" }, { redirected: true },
    { headers: new Headers() }, { arrayBuffer: async () => samples[2] }]) {
    const audit = captured();
    await audit.capture();
    await assert.rejects(audit.read(ids.join(","), () => reply(0, change)));
  }
});

test("观察包装完整交回原命令、字节、选项和事件，观察失败也不干预原调用", async () => {
  const audit = pasteAudit(), invokeArgs = [], listenerArgs = [];
  const result = Promise.resolve(bootstrap()), off = () => {};
  let failures = 0;
  const bridge = pasteBridge(audit, () => { failures++; })(
    (...args) => { invokeArgs.push(args); return result; },
    (...args) => { listenerArgs.push(args); return off; },
  );
  assert.equal(bridge.invoke("desktop_bootstrap_state"), result);
  await result;
  const options = Object.freeze({ headers: Object.freeze({ "x-auriga-blob-id": ids[0] }) });
  const bytes = Uint8Array.from(samples[0]);
  assert.equal(bridge.invoke("desktop_stage_ephemeral_blob", bytes, options), result);
  assert.equal(bridge.invoke("desktop_send_frame", null), result);
  assert.equal(failures, 1);
  assert.deepEqual(invokeArgs, [["desktop_bootstrap_state"], ["desktop_stage_ephemeral_blob", bytes, options],
    ["desktop_send_frame", null]]);
  assert.equal(invokeArgs[1][1], bytes);
  assert.equal(invokeArgs[1][2], options);
  const event = Object.freeze({ payload: Object.freeze({ type: "command_result" }) });
  let received = 0;
  const callback = value => { received++; assert.equal(value, event); };
  assert.equal(bridge.listen("auriga://server-frame", callback, options), off);
  assert.equal(listenerArgs.length, 1);
  assert.equal(listenerArgs[0][0], "auriga://server-frame");
  assert.equal(listenerArgs[0][2], options);
  listenerArgs[0][1](event);
  assert.equal(received, 1);
  assert.equal(failures, 1);
});
