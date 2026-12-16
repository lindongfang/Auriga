import assert from "node:assert/strict";
import test from "node:test";
import { snapshotMatches, turns } from "./vue-latency.mjs";
import { verifyLatency } from "./vue-latency-state.mjs";

const origin = 1_800_000_000_000_000;
function samples({ tail = 50_000, paint = 200_000 } = {}) {
  const rows = [], byTurn = new Map(), totals = [2, 2, 1, 0, 0, turns, turns];
  for (let n = 0; n < turns; n++) {
    const sent = origin + n * 1_000_000;
    const elapsed = n === 0 ? 800_000 : n === turns - 1 ? 60_000 : n === turns - 2 ? tail : 1_000;
    const stamp = i => ({ event_seq: n * 3 + i, anchor_seq: n * 3 + i });
    const add = (kind, seq, start, at) => {
      const event = stamp(kind + 1);
      rows.push([kind, seq, n, event.event_seq, event.anchor_seq, start, at, at, 0]);
      return event;
    };
    byTurn.set(n, {
      input: { text: "[MEASURE_CHUNK]" + n, event: add(0, n, 0, sent - 20) },
      output: { text: "measure:" + n + ":" + sent, event: add(1, n, sent, sent + elapsed) },
      end: add(2, -1, 0, sent + elapsed + 20),
    });
  }
  const opened = origin + turns * 1_000_000;
  const persisted = turns * 3;
  const meta = [turns, 0, opened, opened + 20, opened + 10, opened + 40, opened + paint, persisted, persisted];
  return [{ rows, meta, before: [...totals], after: [...totals], timeout: -1, historyMarker: 1 }, { byTurn, totals, persisted }];
}

test("IVW-021 剔除一次预热，最近秩按 20 个样本第 19 个取值，精确检查两个上限", () => {
  assert.deepEqual(verifyLatency(...samples()), { samples: 20, p95Us: 50_000, snapshotUs: 200_000 });
  assert.throws(() => verifyLatency(...samples({ tail: 50_001 })));
  assert.throws(() => verifyLatency(...samples({ paint: 200_001 })));
});

test("IVW-021 负延迟、丢帧、重复、换序、额外唤醒或缺失首屏均不能通过", () => {
  for (const alter of [
    ui => { ui.rows[1][6] = ui.rows[1][5] - 1; },
    ui => ui.rows.splice(4, 1),
    ui => { ui.rows[5] = ui.rows[4]; },
    (_, db) => db.byTurn.get(3).output.event.event_seq++,
    ui => ui.after[0]++,
    ui => ui.meta[1]++,
    ui => ui.meta[8]--,
    ui => { ui.historyMarker = 0; },
    ui => { ui.meta[5] = 0; },
    ui => { ui.timeout = 3; },
  ]) {
    const pair = samples();
    alter(...pair);
    assert.throws(() => verifyLatency(...pair));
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
