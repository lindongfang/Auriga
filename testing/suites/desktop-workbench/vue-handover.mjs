// 仅追加到 vue-refresh.mjs 的独立时序实验版。实际退订在旧页阻塞，在新页建立后发往原连接。
// 只在专用合成根的 sessionStorage 暂存上一页的随机订阅号和计数。窗口关闭后失效。
const handoverKey = "r02-handover";
const page = previous.pages;
const prior = JSON.parse(sessionStorage.getItem(handoverKey) || "null");
const pending = new Set(prior?.delayed);
for (const id of pending) delayedIds.add(id);
const live = new Set();
const channels = new Set();
const report = { delayed: [], removed: 0, stopped: 0 };
let hiding = false, guards = 0, oldReceived = 0, failures = 0;
function save() { sessionStorage.setItem(handoverKey, JSON.stringify(report)); }
window.addEventListener("pagehide", () => { hiding = true; save(); }, { once: true, capture: true });

window.aurigaTestBridge = (invoke, listen) => ({
  invoke(command, payload, options) {
    if (command === "desktop_send_frame") {
      const { type, subscriptionId: id } = payload.frame;
      if (type === "subscribe") {
        if (live.has(id) || pending.has(id)) failures++;
        live.add(id);
      } else if (type === "unsubscribe") {
        if (!live.delete(id)) failures++;
        if (hiding) {
          report.removed++;
          if (page % 2 === 1 && /^[0-9a-f-]{36}-(?:watch|stream)-[0-9]+$/.test(id)) {
            report.delayed.push(id);
            save();
            return new Promise(() => {}); // 此页不会收到成功承诺，下一页按原标识接力。
          }
          save();
        }
      }
    }
    return invoke(command, payload, options);
  },
  async listen(name, callback) {
    if (channels.has(name)) failures++;
    channels.add(name);
    const stop = await listen(name, event => {
      if (name === "auriga://close-guard-active") guards++;
      if (name === "auriga://server-frame" && pending.has(event.payload?.subscriptionId) &&
          event.payload.type !== "subscription_closed") oldReceived++;
      callback(event);
    });
    return () => {
      if (!channels.delete(name)) failures++;
      if (hiding) { report.stopped++; save(); }
      return stop();
    };
  },
});

const shortcut = action("R02-key", () => {
  // 并行输出在新页跟随前已经持续到达旧订阅。两条流都打开后，按各自代际和序号
  // 划出共同观测区间；从这里一直比到两条流都已终结。全页重复与关闭后续帧另作检查。
  if (page === 10 && live.size === 4) {
    for (const [scope, seq] of lastSeq) overlapStart.set(scope, seq);
    oldEvents.clear();
    currentEvents.clear();
    overlapStreams.clear();
  }
  const key = new KeyboardEvent("keydown", { key: ",", ctrlKey: true, bubbles: true, cancelable: true });
  window.dispatchEvent(key);
  if (!key.defaultPrevented) failures++;
});

async function closePrior(id) {
  let timer, done;
  const closed = new Promise((resolve, reject) => {
    done = resolve;
    timer = setTimeout(() => reject(new Error("missed closure")), 5000);
  });
  const route = api.transformCallback(({ payload: frame }) => {
    if (frame?.subscriptionId === id && frame.type === "subscription_closed") done(frame.reason);
  });
  const event = "auriga://server-frame";
  const eventId = await api.invoke("plugin:event|listen", { event, target: { kind: "Any" }, handler: route });
  try {
    const frame = { type: "unsubscribe", subscriptionId: id };
    const [, result] = await Promise.all([api.invoke("desktop_send_frame", { frame }), closed]);
    return result === "unsubscribed";
  } finally {
    clearTimeout(timer);
    window.__TAURI_EVENT_PLUGIN_INTERNALS__.unregisterListener(event, eventId);
    await api.invoke("plugin:event|unlisten", { event, eventId });
    api.unregisterCallback?.(route);
  }
}

const resume = action("R02-release", async () => {
  try {
    const pre = await measureCapacity({ testId: "verify-" + crypto.randomUUID() });
    const count = pending.size;
    if (!pre.full || pre.unexpected || pre.accepted !== pre.closed || pre.active !== count + live.size) failures++;
    let released = 0;
    for (const id of pending) {
      if (live.has(id)) throw new Error("scope collision");
      if (await closePrior(id)) released++;
    }
    if (page === 10 && (!oldEvents.size || oldEvents.size !== currentEvents.size ||
        overlapStreams.size !== live.size - 2 || [...oldEvents].some(key => !currentEvents.has(key)))) failures++;
    resume.textContent = ["R02-prior", page, pre.active, live.size, channels.size, guards, prior?.removed ?? 0,
      prior?.stopped ?? 0, count, released, oldReceived, failures, oldEvents.size, currentEvents.size].join(" ");
  } catch { resume.textContent = "R02-prior error"; }
});
