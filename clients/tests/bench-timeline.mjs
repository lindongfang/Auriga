import assert from "node:assert/strict";
import console from "node:console";
import { performance } from "node:perf_hooks";
import process from "node:process";
import { setTimeout as wait } from "node:timers/promises";
import { TimelineIndex, applyHistoryPage, applyStreamDelta, createEmptySessionTimeline } from "@auriga/contract-client";

const generation = "bench";
const percentile = (samples, fraction) => samples.slice().sort((a,b) => a - b)[Math.ceil(samples.length * fraction) - 1];
const stats = (times) => ({ samples: times.length, medianUs: percentile(times, .5), p95Us: percentile(times, .95) });

function load(n) {
  return {
    sessionId: "root", generation, hasWriteGap: false, persistedWatermarkSeq: n,
    items: Array.from({ length: n }, (_, i) => ({
      itemKey: String(i), kind: "assistant_message", text: "x", turnIndex: i, isComplete: false,
      mergeMode: "append", stamp: { generation, anchorSeq: i + 1, eventSeq: i + 1 },
    })),
  };
}

function session(id, page, indexed) {
  const index = new TimelineIndex(id, "root", generation);
  let state = createEmptySessionTimeline(id, "root", generation);
  const start = performance.now();
  if (indexed) index.complete(index.begin({ kind: "history", scope: null }), page);
  else state = applyHistoryPage(state, page);
  const coldUs = (performance.now() - start) * 1000;
  const baseline = index.metrics;
  const release = indexed ? index.subscribe(() => {}) : () => {};
  return {
    coldUs,
    apply(frame) {
      if (indexed) {
        index.apply(frame);
        return index.read(null, frame.delta.itemKey).item;
      }
      state = applyStreamDelta(state, frame);
      return state.mainItems.find(row => row.itemKey === frame.delta.itemKey);
    },
    finish() {
      release();
      const metrics = index.metrics;
      const costs = Object.fromEntries(Object.keys(metrics).map(key => [key, metrics[key] - baseline[key]]));
      if (indexed) assert.deepEqual(costs, { fullReads: 0, rebuilds: 0, fullSorts: 0, shifted: 0,
        gatePasses: 0, changedRows: 100, notifications: 100 });
      return { state: indexed ? index.snapshot() : state, costs };
    },
  };
}

async function round(page, count, indexed, result) {
  const n = page.items.length;
  const sessions = Array.from({ length: count }, (_, i) => session(String(i), page, indexed));
  result.cold.push(...sessions.map(s => s.coldUs));
  const start = performance.now();
  for (let tick = 0; tick < 100; tick++) {
    const delay = start + tick * 10 - performance.now();
    if (delay > 0) await wait(delay);
    for (const [i, target] of sessions.entries()) {
      const key = n - 1 - (tick % 4);
      const frame = {
        streamId: "root", stamp: { generation, eventSeq: n + tick + 1, anchorSeq: key + 1 },
        mergeMode: "append", coalesced: false, delta: {
          itemKey: String(key), kind: "assistant_message", textDelta: String.fromCharCode(65 + i),
          turnIndex: key, isComplete: false,
        },
      };
      const before = performance.now();
      const row = target.apply(frame);
      result.samples.push((performance.now() - before) * 1000);
      assert.equal(row.lastItemEventSeq, n + tick + 1);
    }
  }
  await wait(Math.max(0, start + 1000 - performance.now()));
  result.elapsedMs.push(performance.now() - start);
  const finished = sessions.map(target => target.finish());
  for (const { costs } of finished) {
    for (const [key, value] of Object.entries(costs)) result.costs[key] = (result.costs[key] ?? 0) + value;
  }
  return finished.map(target => target.state);
}

console.log(JSON.stringify({ node: process.version, platform: process.platform, arch: process.arch,
  rounds: 3, hz: 100, displayBatches: null, markdown: null, dom: null, renderFPS: null }));
for (const [count, n] of [[1,100], [1,1000], [1,10000], [20,10000]]) {
  const page = load(n);
  const results = Array.from({ length: 2 }, () => ({ samples: [], cold: [], elapsedMs: [], costs: {} }));
  for (let i = 0; i < 3; i++) {
    const first = i % 2;
    const a = await round(page, count, Boolean(first), results[first]);
    const b = await round(page, count, !first, results[1 - first]);
    assert.deepEqual(a, b);
  }
  const [original, indexed] = results.map(({ samples, cold, elapsedMs }) => ({
    updateAndRead: stats(samples), loadAndRebuild: stats(cold), elapsedMs,
  }));
  console.log(JSON.stringify({ sessions: count, history: n, original, indexed,
    framesPerImplementation: indexed.updateAndRead.samples, indexedCosts: results[1].costs }));
}
