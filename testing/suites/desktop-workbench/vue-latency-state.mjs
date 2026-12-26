import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { pathToFileURL } from "node:url";
import { digest, testFile } from "./vue-upgrade-state.mjs";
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
  assert.ok(typeof session.session_id === "string" && session.session_id.trim());
  assert.ok(session.harness_id === "agy" && session.title === "VueCheck" && session.archived === 0);
  const pid = /^mock-native-(\d+)-\d+$/.exec(session.native_session_id)?.[1];
  assert.ok(pid && launches.includes("spawn:" + pid) && launches.every(line => /^spawn:\d+$/.test(line)));
  const streams = transcript.prepare("SELECT * FROM transcript_sessions").all();
  assert.equal(streams.length, 1);
  const [stream] = streams;
  assert.ok(stream.root_session_id === session.session_id && stream.has_write_gap === 0);
  assert.ok(typeof stream.generation === "string" && stream.generation.trim());
  assert.equal(transcript.prepare("SELECT count(*) AS n FROM gap_ranges").get().n, 0);
  const events = transcript.prepare("SELECT * FROM transcript_events ORDER BY event_seq").all();
  assert.equal(events.length, turns * 3);
  const items = [], keys = new Set(), records = [];
  let last = 0;
  for (const [index, event] of events.entries()) {
    const turn = Math.floor(index / 3), slot = index % 3;
    const kind = slot === 0 ? "user_prompt" : "assistant_message";
    const item = JSON.parse(event.payload_json);
    assert.ok(event.root_session_id === session.session_id && event.generation === stream.generation &&
      event.subagent_session_id === "" && item.subagentSessionId == null && event.compacted_at_ms === null);
    assert.ok(Number.isSafeInteger(event.event_seq) && event.event_seq > last && event.anchor_seq === event.event_seq);
    assert.ok(event.turn_index === turn && item.turnIndex === turn && event.item_kind === kind && item.kind === kind);
    assert.ok(typeof item.isComplete === "boolean" && event.is_complete === Number(item.isComplete));
    assert.ok(typeof item.itemKey === "string" && item.itemKey.trim() && !keys.has(item.itemKey));
    if (slot === 2) {
      assert.ok(item.itemKey === "t" + turn + ":turn_end" && item.isComplete === true &&
        event.is_complete === 1 && item.textDelta === "");
    } else {
      assert.ok(!item.itemKey.endsWith(":turn_end") && typeof item.textDelta === "string" && item.textDelta.length);
    }
    keys.add(item.itemKey);
    items.push([turn, kind, item.itemKey, event.event_seq, event.anchor_seq]);
    records.push({ event: event.event_seq, anchor: event.anchor_seq, text: item.textDelta });
    last = event.event_seq;
  }
  assert.equal(stream.last_event_seq, last);
  const identity = digest([session.session_id, stream.generation, items]);
  assert.equal(counts.filter(tag => tag === "wire_prompt").length, turns);
  assert.equal(counts.filter(tag => tag === "session_prompt").length, turns);
  assert.ok(!counts.includes("wire_cancel") && !counts.includes("session_resume") && !counts.includes("session_load"));
  const totals = [launches.length, ...["initialize", "session_new", "session_resume", "session_load", "wire_prompt", "session_prompt"]
    .map(tag => counts.filter(line => line === tag).length)];
  assert.ok(totals[1] >= 1 && totals[2] >= 1);
  return { records, identity, totals, persisted: last };
}

export function verifyLatency({ rows, meta, before, after, timeout, historyMarker, identity, endTypes },
  { records, identity: storedIdentity, totals, persisted }) {
  assert.equal(timeout, -1);
  assert.equal(rows.length, turns * 3);
  assert.ok([meta, ...rows].every(row => row.length === 9 && row.every(Number.isSafeInteger)));
  assert.ok(typeof identity === "string" && /^[0-9a-f]{64}$/.test(identity) && identity === storedIdentity);
  assert.ok(endTypes === "0".repeat(turns));
  const [accepted, faults, opened, page, side, first, paint, boundary, watermark] = meta;
  assert.equal(accepted, turns);
  assert.equal(faults, 0);
  const samples = [];
  let priorEvent = 0, priorTime = 0;
  for (const [i, row] of rows.entries()) {
    const turn = Math.floor(i / 3), slot = i % 3;
    const [kind, seq, index, event, anchor, sent, received, wall, merged] = row;
    assert.ok(kind === slot && index === turn && seq === (slot === 2 ? -1 : turn) && merged === 0);
    const saved = records[i];
    assert.ok(event > priorEvent && event === anchor && event === saved.event && anchor === saved.anchor);
    assert.ok(received > 0 && received >= priorTime && wall > 0);
    priorEvent = event;
    priorTime = received;
    if (slot === 1) {
      assert.ok(sent >= 1_000_000_000_000_000 && received >= sent);
      assert.ok(saved.text === "measure:" + turn + ":" + sent);
      if (turn !== 0) samples.push(received - sent);
    } else {
      assert.equal(sent, 0);
      if (slot === 0) assert.ok(saved.text === "[MEASURE_CHUNK]" + turn);
      else assert.ok(received - rows[i - 2][6] <= 5_000_000);
    }
  }
  // 证明重新打开命中了同代持久化快照；不把旧阅读器留存、原生恢复或新拉起计入。
  assert.deepEqual(before, after);
  assert.deepEqual(after, totals);
  assert.ok(boundary === priorEvent && watermark === boundary && persisted === watermark);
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
