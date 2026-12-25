import test from "node:test";
import { runInNewContext } from "node:vm";
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
const observe = ["vue-refresh.mjs", "vue-handover.mjs"].map(f => readFileSync(new URL(f, import.meta.url), "utf8")).join("\n");
const old = "a0000000-a000-4000-8000-000000000000";
const current = "b0000000-b000-4000-8000-000000000000";
const ids = scope => ["-watch-1", "-watch-2", "-stream-3", "-stream-4"].map(end => scope + end);

// 复现第 8 页直接退订、第 9 页仍可能收到旧帧的次序。合成事件只验观察工具，不代替实窗。
async function page(change) {
  const buttons = [], callbacks = new Set();
  function emit(payload) { for (const fn of callbacks) fn({ payload }); }
  const window = {
    addEventListener() {},
    __TAURI_INTERNALS__: {
      transformCallback(fn) { callbacks.add(fn); return fn; },
      unregisterCallback(fn) { callbacks.delete(fn); },
      async invoke(cmd, { frame }) {
        if (cmd !== "desktop_send_frame") return;
        const subscriptionId = frame.subscriptionId;
        if (frame.type === "unsubscribe") emit({ type: "subscription_closed", reason: "unsubscribed", subscriptionId });
        else if (subscriptionId.endsWith("-12")) emit({ type: "subscription_rejected", category: "invalid_request",
          message: "单连接并发订阅数已达上限", subscriptionId });
        else emit({ type: "watch_update", state: { topic: "host_status" }, subscriptionId });
      },
    },
    __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
  };
  const previous = { pages: 9, hide: 9, seen: [] };
  const prior = { delayed: [], removed: 4, stopped: 5, direct: ids(old) };
  const records = new Map([
    ["r02-observation", JSON.stringify(previous)],
    ["r02-handover", JSON.stringify(prior)],
  ]);
  const sessionStorage = { getItem: name => records.get(name) ?? null };
  const document = {
    body: { append: el => buttons.push(el) },
    createElement: () => ({ addEventListener(ev, fn) { this.run = fn; } }),
  };
  runInNewContext(observe, { window, document, sessionStorage, crypto, TextEncoder, setTimeout, clearTimeout });
  let count = 1, bridgeOnly;
  const bridge = window.aurigaTestBridge(async () => {}, async (_, fn) => {
    callbacks.add(fn);
    bridgeOnly = fn;
    return () => callbacks.delete(fn);
  });
  await bridge.listen("auriga://server-frame", ({ payload }) => {
    if (!payload.subscriptionId.startsWith("verify-") &&
        (payload.type === "watch_update" || payload.type === "stream_delta")) {
      for (let i = 0; i < count; i++) window.aurigaTestDelivery?.(payload);
    }
  });
  const send = subscriptionId => bridge.invoke("desktop_send_frame", { frame: { type: "subscribe", subscriptionId } });
  const watch = (id, revision = 1) => ({ type: "watch_update", subscriptionId: id, revision });
  const delta = id => ({ type: "stream_delta", subscriptionId: id,
    frame: { streamId: "s", stamp: { generation: "g", eventSeq: 1 } } });
  for (const id of ids(current)) await send(id);
  const frames = [watch(ids(current)[0]), delta(ids(current)[2])];
  for (const f of frames) emit(f);
  count = 0;
  await change({
    emit, send, watch, delta, copies(n) { count = n; },
    raw(payload) { callbacks.values().next().value({ payload }); },
    bridge(payload) { bridgeOnly({ payload }); },
  });
  const measure = buttons.find(el => el.textContent === "R02-measure");
  await measure.run();
  const row = measure.textContent.split(" ");
  assert.deepEqual(row.slice(0,5), ["R02-done", "9", "4", "12", "12"]);
  if (row[5] === "1") {
    const route = buttons.find(el => el.textContent.startsWith("R02-route "));
    assert.equal(route?.textContent, "R02-route 9 2 1 2 2 2 2 0 0 2");
  }
  return row[5];
}

const previous = ids(old);
const active = ids(current);
test("IVS-010 直接退订后送到桥的旧帧不改变当前前缀，同一序号只交给新页", async () => {
  assert.equal(await page(({ emit, watch, delta }) => {
    emit(watch(previous[0], 99));
    emit(delta(previous[2]));
    emit({ type: "subscription_closed", subscriptionId: previous[2] });
  }), "1");
});
test("IVS-010 即使没有收到数据也要识别多个订阅前缀、旧标识复用和页内复用", async () => {
  for (const id of [old + "-watch-8", previous[2], active[1]]) {
    assert.equal(await page(({ send }) => send(id)), "0");
  }
});
test("IVS-010 旧标识须精确匹配，旧帧重复、关闭后迟到或真的送入业务都失败", async () => {
  for (const change of [
    ({ emit, watch }) => emit(watch(old + "-watch-9")),
    ({ emit, watch }) => { emit(watch(previous[0])); emit(watch(previous[0])); },
    ({ emit, delta }) => {
      emit({ type: "subscription_closed", subscriptionId: previous[2] });
      emit(delta(previous[2]));
    },
    ({ emit, delta, copies }) => { copies(1); emit(delta(previous[2])); },
  ]) assert.equal(await page(change), "0");
});
test("IVS-010 当前帧漏交或重复交付失败，不能用其他帧抵消", async () => {
  for (const count of [0, 2]) {
    assert.equal(await page(({ emit, watch, copies }) => {
      copies(count);
      emit(watch(active[0], 2));
      copies(2 - count);
      emit(watch(active[0], 3));
    }), "0");
  }
});
test("IVS-010 原始监听和桥各收到一帧但序号不同也失败", async () => {
  assert.equal(await page(({ raw, bridge, watch, copies }) => {
    copies(1);
    raw(watch(active[0], 2));
    bridge(watch(active[0], 3));
  }), "0");
});
