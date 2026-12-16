import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { pathToFileURL } from "node:url";
import { testFile } from "./vue-upgrade-state.mjs";
import { turns } from "./vue-latency.mjs";

export function verifyDelivery(control, transcript, launches, counts) {
  for (const [db, version] of [[control, 9], [transcript, 7]]) {
    assert.equal(db.prepare("PRAGMA user_version").get().user_version, version);
    assert.equal(db.prepare("PRAGMA integrity_check").get().integrity_check, "ok");
    assert.equal(db.prepare("PRAGMA foreign_key_check").get(), undefined);
  }
  const sessions = control.prepare("SELECT * FROM sessions").all();
  assert.equal(sessions.length, 1);
  const [session] = sessions;
  assert.ok(session.harness_id === "agy" && session.title === "VueCheck" && !session.archived);
  const pid = /^mock-native-(\d+)-\d+$/.exec(session.native_session_id)?.[1];
  assert.ok(pid && launches.includes("spawn:" + pid) && launches.every(line => /^spawn:\d+$/.test(line)));
  const streams = transcript.prepare("SELECT * FROM transcript_sessions").all();
  assert.equal(streams.length, 1);
  const [stream] = streams;
  assert.ok(stream.root_session_id === session.session_id && stream.generation && !stream.has_write_gap);
  assert.equal(transcript.prepare("SELECT count(*) AS n FROM gap_ranges").get().n, 0);
  const events = transcript.prepare("SELECT * FROM transcript_events ORDER BY event_seq").all();
  assert.ok(events.length && events.every(event => event.root_session_id === session.session_id &&
    event.generation === stream.generation && !event.subagent_session_id && event.event_seq >= event.anchor_seq &&
    event.event_seq <= stream.last_event_seq && event.compacted_at_ms === null));
  const byTurn = new Map();
  for (const event of events) {
    const item = JSON.parse(event.payload_json);
    if (event.item_kind !== "assistant_message" && event.item_kind !== "user_prompt") continue;
    const turn = byTurn.get(event.turn_index) ?? {};
    byTurn.set(event.turn_index, turn);
    if (event.item_kind === "user_prompt") {
      assert.ok(!turn.input);
      turn.input = { text: item.textDelta, event };
    } else if (item.itemKey.endsWith(":turn_end")) {
      assert.ok(!turn.end && event.is_complete);
      turn.end = event;
    } else if (item.textDelta) {
      assert.ok(!turn.output);
      turn.output = { text: item.textDelta, event };
    }
  }
  assert.equal(byTurn.size, turns);
  for (const saved of byTurn.values()) {
    assert.ok(saved.input && saved.output && saved.end &&
      saved.input.event.event_seq < saved.output.event.event_seq && saved.output.event.event_seq < saved.end.event_seq);
  }
  assert.equal(counts.filter(tag => tag === "wire_prompt").length, turns);
  assert.equal(counts.filter(tag => tag === "session_prompt").length, turns);
  assert.ok(!counts.includes("wire_cancel") && !counts.includes("session_resume") && !counts.includes("session_load"));
  const totals = [launches.length, ...["initialize", "session_new", "session_resume", "session_load", "wire_prompt", "session_prompt"]
    .map(tag => counts.filter(line => line === tag).length)];
  assert.ok(totals[1] >= 1 && totals[2] >= 1);
  return { byTurn, totals, persisted: stream.last_event_seq };
}

export function verifyLatency({ rows, meta, before, after, timeout, historyMarker }, { byTurn, totals, persisted }) {
  assert.equal(timeout, -1);
  assert.equal(rows.length, turns * 3);
  assert.ok([meta, ...rows].every(row => row.length === 9 && row.every(Number.isSafeInteger)));
  const [accepted, faults, opened, page, side, first, paint, boundary, watermark] = meta;
  assert.equal(accepted, turns);
  assert.equal(faults, 0);
  const samples = [];
  let priorEvent = 0, priorTime = 0, priorTurn = -1;
  for (let n = 0; n < turns; n++) {
    const [prompt, output, end] = rows.slice(3 * n, 3 * n + 3);
    const turn = prompt[2];
    assert.ok(turn > priorTurn && turn === output[2] && turn === end[2]);
    priorTurn = turn;
    assert.deepEqual([prompt[0], prompt[1], output[0], output[1], end[0], end[1]], [0, n, 1, n, 2, -1]);
    for (const row of [prompt, output, end]) {
      assert.ok(row[3] > priorEvent && row[4] > 0 && row[4] <= row[3] && row[6] >= priorTime && row[7] > 0);
      priorEvent = row[3];
      priorTime = row[6];
    }
    const actual = byTurn.get(turn);
    assert.ok(actual?.input?.text === "[MEASURE_CHUNK]" + n && actual.output?.text === "measure:" + n + ":" + output[5]);
    assert.ok(actual.input.event.anchor_seq === prompt[4] && actual.output.event.anchor_seq === output[4] &&
      actual.input.event.event_seq === prompt[3] && actual.output.event.event_seq === output[3] &&
      actual.end?.event_seq === end[3] && actual.end.anchor_seq === end[4]);
    const elapsed = output[6] - output[5];
    assert.ok(output[5] > 0 && elapsed >= 0 && end[6] - prompt[6] <= 5_000_000);
    if (n !== 0) samples.push(elapsed);
  }
  // 证明重新打开命中了同代持久化快照；不把旧阅读器留存、原生恢复或新拉起计入。
  assert.deepEqual(before, after);
  assert.deepEqual(after, totals);
  assert.ok(boundary >= priorEvent && watermark >= boundary && persisted >= watermark);
  assert.ok(historyMarker === 1 && opened > priorTime && page >= opened && side >= opened &&
    first >= Math.max(page, side) && paint > first);
  const p95 = samples.sort((a, b) => a - b)[Math.ceil(samples.length * 0.95) - 1];
  assert.ok(p95 <= 50_000);
  assert.ok(paint - opened <= 200_000);
  return { samples: samples.length, p95Us: p95, snapshotUs: paint - opened };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [, , root, mode] = process.argv;
  let control, transcript;
  try {
    assert.equal(mode, "latency");
    const lines = name => readFileSync(testFile(root, name), "utf8").trim().split(/\r?\n/);
    control = new DatabaseSync(testFile(root, "data", "control.db"), { readOnly: true });
    transcript = new DatabaseSync(testFile(root, "data", "transcript.db"), { readOnly: true });
    const delivery = verifyDelivery(control, transcript, lines("latency-spawn.log"), lines("latency-counters.log"));
    const evidence = JSON.parse(readFileSync(testFile(root, "latency-samples.json"), "utf8"));
    console.log(JSON.stringify(verifyLatency(evidence, delivery)));
  } catch (error) {
    const position = /vue-latency-state\.mjs:\d+:\d+/.exec(error?.stack ?? "")?.[0] ?? "unknown";
    console.log(JSON.stringify({ failed: true, position }));
    process.exitCode = 1;
  } finally {
    transcript?.close();
    control?.close();
  }
}
