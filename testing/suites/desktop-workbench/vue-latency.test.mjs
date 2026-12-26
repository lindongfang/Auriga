import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { snapshotMatches, turns } from "./vue-latency.mjs";
import { verifyDelivery, verifyLatency } from "./vue-latency-state.mjs";
import { digest } from "./vue-upgrade-state.mjs";

const origin = 1_800_000_000_000_000;
function samples({ tail = 50_000, paint = 200_000 } = {}) {
  const rows = [], frames = [], events = [], totals = [2, 2, 1, 0, 0, turns, turns];
  for (let n = 0; n < turns; n++) {
    const sent = origin + n * 1_000_000;
    const elapsed = n === 0 ? 800_000 : n === turns - 1 ? 60_000 : n === turns - 2 ? tail : 1_000;
    const add = (slot, key, text, at) => {
      const seq = n * 3 + slot + 1;
      const kind = slot === 0 ? "user_prompt" : "assistant_message";
      const item = { itemKey: key, turnIndex: n, kind, isComplete: slot !== 1 };
      const stamp = { generation: "g", eventSeq: seq, anchorSeq: seq };
      frames.push({ streamId: "s", stamp, coalesced: false, delta: { ...item, textDelta: text } });
      events.push({ seq, anchor: seq, turn: n, kind, complete: Number(item.isComplete),
        payload: { ...item, textDelta: slot === 2 ? "" : text } });
      rows.push([slot, slot === 2 ? -1 : n, n, seq, seq, slot === 1 ? sent : 0, at, at, 0]);
    };
    add(0, "user_" + (n + 1), "[MEASURE_CHUNK]" + n, sent - 20);
    add(1, "t" + n + ":assistant_stream", "measure:" + n + ":" + sent, sent + elapsed);
    add(2, "t" + n + ":turn_end", null, sent + elapsed + 20);
  }
  const opened = origin + turns * 1_000_000;
  const persisted = turns * 3;
  const meta = [turns, 0, opened, opened + 20, opened + 10, opened + 40, opened + paint, persisted, persisted];
  const identity = digest(["s", "g", events.map(e => [e.turn, e.kind, e.payload.itemKey, e.seq, e.anchor])]);
  const ui = { rows, meta, identity, endTypes: "0".repeat(turns), before: [...totals], after: [...totals],
    timeout: -1, historyMarker: 1 };
  return { ui, frames, events, session: "s", generation: "g", persisted };
}

// 直接走双库读取、排序与载荷解析，避免用手拼的已校验结果替代落库侧。
function deliver({ events, session, generation, persisted }) {
  const control = new DatabaseSync(":memory:"), transcript = new DatabaseSync(":memory:");
  try {
    control.exec("PRAGMA user_version=9; CREATE TABLE sessions(session_id,harness_id,title,archived,native_session_id);");
    control.prepare("INSERT INTO sessions VALUES (?,'agy','VueCheck',0,'mock-native-42-1')").run(session);
    transcript.exec(`PRAGMA user_version=7;
      CREATE TABLE gap_ranges(id);
      CREATE TABLE transcript_sessions(root_session_id,generation,last_event_seq,has_write_gap);
      CREATE TABLE transcript_events(root_session_id,generation,subagent_session_id,compacted_at_ms,
        event_seq,anchor_seq,turn_index,item_kind,is_complete,payload_json);`);
    transcript.prepare("INSERT INTO transcript_sessions VALUES (?,?,?,0)").run(session, generation, persisted);
    const put = transcript.prepare("INSERT INTO transcript_events VALUES (?,?,'',NULL,?,?,?,?,?,?)");
    for (const e of events) {
      put.run(session, generation, e.seq, e.anchor, e.turn, e.kind, e.complete, JSON.stringify(e.payload));
    }
    const counters = ["initialize", "initialize", "session_new"];
    for (let i = 0; i < turns; i++) counters.push("wire_prompt", "session_prompt");
    return verifyDelivery(control, transcript, ["spawn:41", "spawn:42"], counters);
  } finally {
    transcript.close();
    control.close();
  }
}

function verify(sample) {
  return verifyLatency(sample.ui, deliver(sample));
}

test("IVW-021 剔除一次预热，最近秩按 20 个样本第 19 个取值，精确检查两个上限", () => {
  assert.deepEqual(verify(samples()), { samples: 20, p95Us: 50_000, snapshotUs: 200_000 });
  assert.throws(() => verify(samples({ tail: 50_001 })));
  assert.throws(() => verify(samples({ paint: 200_001 })));
});

test("IVW-021 预热也须完整对账，异常时间、顺序、分型、唤醒及缺失首屏均不能通过", () => {
  for (const alter of [
    ui => { ui.rows[1][6] = ui.rows[1][5] - 1; },
    ui => ui.rows.splice(4, 1),
    ui => { ui.rows[5] = ui.rows[4]; },
    ui => ui.rows[10][3]++,
    ui => ui.rows[2][4]--,
    ui => ui.rows[2][2]++,
    ui => { ui.rows[5][6] = ui.rows[3][6] + 5_000_001; },
    ui => ui.rows[2][8]++,
    ui => { ui.rows[4][8] = 1; },
    ui => { ui.rows[1][7] = 0; },
    ui => { delete ui.identity; },
    ui => { ui.identity = "0".repeat(64); },
    ui => { delete ui.endTypes; },
    ui => { ui.endTypes = "1" + ui.endTypes.slice(1); },
    ui => ui.after[0]++,
    ui => ui.meta[0]--,
    ui => ui.meta[1]++,
    ui => ui.meta[8]--,
    ui => { ui.historyMarker = 0; },
    ui => { ui.meta[5] = 0; },
    ui => { ui.timeout = 3; },
  ]) {
    const sample = samples();
    alter(sample.ui);
    assert.throws(() => verify(sample));
  }
});

test("IVW-021 只改落库侧也须拒绝错误终态、额外行和逐项错配", () => {
  for (const change of [
    s => { delete s.events[2].payload.textDelta; },
    ...[null, false, 0, "unexpected"].map(value => s => { s.events[2].payload.textDelta = value; }),
    s => { s.events[2].complete = 0; },
    s => { s.events[2].complete = 2; },
    s => { s.events[2].payload.isComplete = false; },
    s => { s.events[2].payload.isComplete = 1; },
    s => { s.events[2].payload.itemKey = "other:turn_end"; },
    s => { s.events[2].payload.kind = "user_prompt"; },
    s => { s.events[2].kind = "user_prompt"; },
    s => s.events[2].turn++,
    s => s.events[2].payload.turnIndex++,
    s => s.events[2].anchor--,
    s => { s.events[2].payload.turnIndex = "0"; },
    s => { s.events[2].payload.itemKey = "t1:turn_end"; },
    s => s.events[2].seq++,
    s => s.events.splice(2, 1),
    s => s.events.push(s.events[2]),
    s => s.events.push({ ...s.events[1], kind: "tool_call" }),
    s => s.events.push({ ...s.events[1], payload: { ...s.events[1].payload, textDelta: "" } }),
    s => { s.events[0].payload.itemKey = "other-input"; },
    s => { s.events[1].payload.itemKey = "other-output"; },
    s => { s.events[0].payload.textDelta += " "; },
    s => { s.events[1].payload.textDelta += " "; },
    s => { s.session = "other"; },
    s => { s.generation = "other"; },
    s => s.persisted++,
  ]) {
    const sample = samples();
    change(sample);
    assert.throws(() => verify(sample));
  }
});

// 让合成帧经过网页注册的实际回调和收集按钮，不调用原生桥或运行真实窗口。
let observerCase = 0;
async function observe(frames, changeAck = () => {}, interrupt) {
  const buttons = [];
  let receive;
  assert.equal(typeof window, "undefined");
  assert.equal(typeof document, "undefined");
  globalThis.document = {
    createElement: () => ({ addEventListener(name, fn) { this[name] = fn; } }),
    body: { append(button) { buttons.push(button); } },
    addEventListener() {},
  };
  globalThis.window = { __TAURI_INTERNALS__: {
    transformCallback: handler => handler,
    async invoke(command, { event, handler }) {
      assert.equal(command, "plugin:event|listen");
      assert.equal(event, "auriga://server-frame");
      receive = payload => handler({ payload });
    },
  } };
  try {
    await import("./vue-latency.mjs?turns=" + ++observerCase);
    const ok = (action, data) => receive({ type: "command_result", outcome: { status: "ok", response: { action, data } } });
    ok("session_create", { sessionId: "s" });
    frames.forEach((frame, index) => {
      if (index % 3 === 0) {
        const ack = { sessionId: "s", runId: "r" + index };
        if (index === 3) changeAck(ack);
        ok("session_prompt", ack);
      }
      receive({ type: "stream_delta", subscriptionId: "timeline", frame });
      if (index === 1 && interrupt) receive({ type: interrupt, subscriptionId: "timeline" });
    });
    await buttons.find(button => button.textContent === "R21-collect").click();
    const values = name => buttons.filter(b => b.textContent.startsWith(name + " "))
      .map(b => b.textContent.slice(name.length + 1));
    return { rows: values("R21-row").map(value => JSON.parse(value)), meta: JSON.parse(values("R21-meta")[0]),
      identity: values("R21-identity")[0], endTypes: values("R21-end-types")[0] };
  } finally {
    delete globalThis.window;
    delete globalThis.document;
  }
}

test("IVW-021 21 轮独立正常实时终态无误报，63 个实时条目与双库一致", async () => {
  const sample = samples();
  const observed = await observe(sample.frames);
  assert.equal(observed.meta[1], 0);
  assert.equal(observed.meta[0], turns);
  assert.equal(observed.rows.length, turns * 3);
  assert.equal(observed.identity, sample.ui.identity);
  assert.equal(observed.endTypes, sample.ui.endTypes);
  // 台架仅替换时间与重开数据，保留真实回调给出的帧、回执、分型和摘要。
  observed.rows.forEach((row, i) => row.splice(6, 2, ...sample.ui.rows[i].slice(6, 8)));
  observed.meta.splice(2, 7, ...sample.ui.meta.slice(2));
  Object.assign(sample.ui, observed);
  assert.equal(verify(sample).samples, 20);
});

test("IVW-021 实时正文分型严格区分 null、取消、缺失、非空和错型", async () => {
  for (const [change, code] of [
    [delta => { delta.textDelta = ""; }, "1"],
    [delta => { delete delta.textDelta; }, "2"],
    [delta => { delta.textDelta = "unexpected"; }, "3"],
    [delta => { delta.textDelta = false; }, "4"],
    [delta => { delta.textDelta = 0; }, "4"],
  ]) {
    const sample = samples();
    change(sample.frames[2].delta);
    const ui = await observe(sample.frames);
    assert.equal(ui.meta[1], 1);
    assert.equal(ui.endTypes, code + "0".repeat(turns - 1));
  }
});

test("IVW-021 只改实时一侧的键、帧、完成位或回执均拒绝", async () => {
  for (const change of [
    frames => { frames[2].delta.itemKey = "prefix:t0:turn_end"; },
    frames => { frames[2].delta.kind = "user_prompt"; },
    frames => { frames[2].delta.isComplete = false; },
    frames => { frames[2].delta.isComplete = 1; },
    frames => { frames[2].coalesced = true; },
    frames => { frames[2].coalesced = 0; },
    frames => { delete frames[2].coalesced; },
    frames => frames[2].delta.turnIndex++,
    frames => frames[2].stamp.anchorSeq--,
    frames => { frames[2].stamp.generation = "other"; },
    frames => { frames[2].streamId = "other"; },
    frames => { frames[0].delta.textDelta = "[MEASURE_CHUNK]1"; },
    frames => { frames[1].delta.textDelta = [frames[1].delta.textDelta]; },
    frames => { frames[1].delta.textDelta = "measure:1:" + origin; },
    frames => { frames[2].delta.subagentSessionId = "sub"; },
    frames => { frames[1].delta.itemKey = frames[0].delta.itemKey; },
    frames => { frames[2].stamp.eventSeq = "3"; },
    frames => { frames[1].delta.textDelta = ""; },
    frames => { frames[1].delta.kind = "tool_call"; },
    frames => { frames[1].coalesced = true; },
    frames => frames.splice(2, 1),
    frames => frames.push(frames[2]),
    frames => frames.push({ ...frames[1], delta: { ...frames[1].delta, kind: "other" } }),
  ]) {
    const sample = samples();
    change(sample.frames);
    const observed = await observe(sample.frames);
    assert.ok(observed.meta[1] > 0 || observed.rows.length !== turns * 3);
  }
  for (const change of [ack => { ack.runId = "r0"; }, ack => { ack.runId = 1; }, ack => { ack.sessionId = "bad"; }]) {
    assert.ok((await observe(samples().frames, change)).meta[1] > 0);
  }
  for (const type of ["stream_reset", "stream_lagged", "subscription_closed", "goodbye"]) {
    assert.ok((await observe(samples().frames, undefined, type)).meta[1] > 0);
  }
  for (const index of [0, 1]) {
    const sample = samples();
    sample.frames[index].delta.itemKey = "other";
    sample.ui.identity = (await observe(sample.frames)).identity;
    assert.throws(() => verify(sample));
  }
});

test("IVW-021 必须是同会话、同代、主域完整且已提交的末轮正文", () => {
  const marker = "measure:20:" + origin;
  const stamp = { generation: "g", anchorSeq: 62, eventSeq: 62 };
  const last = { kind: "assistant_message", turnIndex: 20, stamp, text: marker };
  const source = { sessionId: "s", generation: "g", firstTurn: 20, lastTurn: 20, hasWriteGap: false,
    firstTurnComplete: true, lastTurnComplete: true, boundarySeq: 63, persistedWatermarkSeq: 63, items: [last] };
  const match = fields => snapshotMatches({ ...source, ...fields }, "s", "g", { event: 63, turn: 20 }, marker);
  assert.equal(match({}), true);
  for (const bad of [{ sessionId: "other" }, { generation: "new" }, { hasWriteGap: true },
    { firstTurnComplete: false }, { lastTurnComplete: false }, { subagentSessionId: "sub" }, { recoveryId: "r" },
    { boundarySeq: 62 }, { persistedWatermarkSeq: 62 }, { items: [{ ...last, text: "prefix" + marker }] },
    { items: [{ ...last, stamp: { ...stamp, generation: "old" } }] }]) assert.equal(match(bad), false);
});
