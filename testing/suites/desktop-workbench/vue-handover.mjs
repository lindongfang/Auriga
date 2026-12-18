// 仅追加到 vue-refresh.mjs 的独立时序实验版。实际退订在旧页阻塞，在新页建立后发往原连接。
// 只在专用合成根的 sessionStorage 暂存上一页的随机订阅号和计数。窗口关闭后失效。
const handoverKey = "r02-handover";
const page = previous.pages;
const prior = JSON.parse(sessionStorage.getItem(handoverKey) || "null");
const pending = new Set(prior?.delayed);
const direct = new Set(prior?.direct);
for (const id of pending) delayedIds.add(id);
const live = new Set();
const channels = new Set();
const report = { delayed: [], direct: [], removed: 0, stopped: 0 };
let hiding = false, guards = 0, oldReceived = 0, failures = 0;
const issued = new Set(), issuedPrefixes = new Set(), rawPrefixes = new Set();
let directFrames = 0, directAtBridge = 0, activeFrames = 0, delivered = 0, staleDelivered = 0;
const rawCurrent = new Set(), bridgedCurrent = new Set();
let dispatching, boundary;
if ((prior?.removed ?? 0) !== pending.size + direct.size || [...direct].some(id => pending.has(id))) failures++;
const known = id => direct.has(id) || pending.has(id) || issued.has(id);
const update = frame => frame?.type === "watch_update" || frame?.type === "stream_delta";
window.aurigaTestDelivery = frame => {
  if (frame !== dispatching || !live.has(frame.subscriptionId)) staleDelivered++;
  delivered++;
};
handoverAudit = {
  direct,
  observe(frame) {
    const id = frame.subscriptionId;
    rawPrefixes.add(prefixOf(id));
    if (direct.has(id)) directFrames++;
    else if (issued.has(id)) rawCurrent.add(updateKey(frame));
    else if (!pending.has(id)) failures++;
  },
  mark() {
    // 两个事件监听分先后回调。以容量探测开始时见过的标识和序号为界，收完回执再比对。
    boundary = new Set([...rawCurrent, ...bridgedCurrent]);
  },
  check() {
    for (const key of boundary) if (!rawCurrent.has(key) || !bridgedCurrent.has(key)) failures++;
    if (issuedPrefixes.size !== 1 || !issuedPrefixes.has([...prefixes][0])) failures++;
    if (!activeFrames || activeFrames !== delivered || staleDelivered) failures++;
    action(["R02-route", page, rawPrefixes.size, issuedPrefixes.size, directFrames, directAtBridge,
      activeFrames, delivered, staleDelivered, failures, boundary.size].join(" "), () => {});
    return failures === 0;
  },
};
function save() { sessionStorage.setItem(handoverKey, JSON.stringify(report)); }
window.addEventListener("pagehide", () => { hiding = true; save(); }, { once: true, capture: true });

window.aurigaTestBridge = (invoke, listen) => ({
  invoke(command, payload, options) {
    if (command === "desktop_send_frame") {
      const { type, subscriptionId: id } = payload.frame;
      if (type === "subscribe") {
        if (known(id) || !/^[0-9a-f-]{36}-(?:watch|stream)-[0-9]+$/.test(id)) failures++;
        issued.add(id);
        issuedPrefixes.add(prefixOf(id));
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
          report.direct.push(id);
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
      const frame = event.payload;
      if (name !== "auriga://server-frame" || !update(frame)) return callback(event);
      // 正式分发是同步的。保持所有旧帧原样转交，逐帧查真实回调次数和对象身份。
      if (!frame.subscriptionId?.startsWith("verify-") && !known(frame.subscriptionId)) failures++;
      if (direct.has(frame.subscriptionId)) directAtBridge++;
      if (issued.has(frame.subscriptionId)) {
        const key = updateKey(frame);
        if (bridgedCurrent.has(key)) failures++;
        bridgedCurrent.add(key);
      }
      const active = Number(live.has(frame.subscriptionId));
      activeFrames += active;
      const before = delivered;
      dispatching = frame;
      try { callback(event); }
      finally {
        dispatching = undefined;
        if (delivered - before !== active) failures++;
      }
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
