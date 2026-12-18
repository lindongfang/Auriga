// 仅由 --observe-refresh 放入专用测试副本。只用独立合成根，不读取真实设备或用户会话。
// 记录页面序号和页内随机标记的摘要，不记录帧、业务字段、事件正文或任何持久身份。
const previous = JSON.parse(sessionStorage.getItem("r02-observation") ?? '{"pages":0,"hide":0,"seen":[]}');
const api = window.__TAURI_INTERNALS__;
const prefixes = new Set();
const seenUpdates = new Set();
let repeated = 0;
const delayedIds = new Set();
const closedIds = new Set();
const oldEvents = new Set();
const currentEvents = new Set();
const lastSeq = new Map();
const overlapStart = new Map();
const overlapStreams = new Set();
let staleAfterClose = 0;
let handoverAudit;
const prefixOf = id => id.replace(/-(?:watch|stream)-\d+$/, "");
const updateKey = frame => frame.subscriptionId + "/" +
  (frame.type === "stream_delta" ? frame.frame.stamp.eventSeq : frame.revision);
const observer = api.transformCallback(({ payload }) => {
  const id = payload?.subscriptionId;
  if (!id || id.startsWith("verify-")) return;
  if (closedIds.has(id)) staleAfterClose++;
  const direct = handoverAudit?.direct.has(id);
  if ((direct || delayedIds.has(id)) && payload.type === "subscription_closed") closedIds.add(id);
  if (payload.type === "watch_update" || payload.type === "stream_delta") {
    const old = delayedIds.has(id);
    const stream = payload.type === "stream_delta";
    // 即时和暂挂的旧退订都按上一页实际发出的完整标识识别。原始重复和关闭后迟到仍查。
    handoverAudit?.observe(payload);
    if (!old && !direct) prefixes.add(prefixOf(id));
    const stamp = stream ? payload.frame.stamp.eventSeq : payload.revision;
    if (stream) {
      const scope = JSON.stringify([payload.frame.streamId, payload.frame.stamp.generation]);
      if (!payload.frame.streamId || !payload.frame.stamp.generation || !Number.isSafeInteger(stamp) || stamp < 1) repeated++;
      if (!direct) lastSeq.set(scope, Math.max(stamp, lastSeq.get(scope) ?? 0));
      if (!direct && stamp > (overlapStart.get(scope) ?? 0)) {
        const events = old ? oldEvents : currentEvents;
        const eventKey = JSON.stringify([scope, stamp]);
        if (events.has(eventKey)) repeated++;
        events.add(eventKey);
        overlapStreams.add(scope);
      }
    }
    const key = updateKey(payload);
    if (seenUpdates.has(key)) repeated++;
    seenUpdates.add(key);
  }
});
const attached = api.invoke("plugin:event|listen", { event: "auriga://server-frame", target: { kind: "Any" }, handler: observer });
window.addEventListener("pagehide", () => {
  previous.hide++;
  sessionStorage.setItem("r02-observation", JSON.stringify(previous));
}, { once: true });

function action(text, run) {
  const button = document.createElement("button");
  button.type = "button";
  button.textContent = text;
  button.addEventListener("click", run, { once: true });
  document.body.append(button);
  return button;
}
const measure = action("R02-measure", async () => {
  measure.textContent = "R02-working";
  try {
    await attached;
    handoverAudit?.mark();
    const facts = await measureCapacity({ testId: "verify-" + crypto.randomUUID() });
    const single = prefixes.size === 1;
    const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode([...prefixes].join()));
    const value = [...new Uint8Array(digest)].join("-");
    const unique = single && !previous.seen.includes(value);
    previous.seen.push(value);
    const routed = handoverAudit?.check() ?? true;
    const ok = facts.full && !facts.unexpected && unique && previous.hide === previous.pages && routed &&
      repeated === 0 && !staleAfterClose && [...delayedIds].every(id => closedIds.has(id));
    measure.textContent = ["R02-done", previous.pages++, facts.active, facts.accepted, facts.closed, Number(ok),
      previous.hide, prefixes.size, repeated].join(" ");
    action("R02-next", () => location.reload());
  } catch { measure.textContent = "R02-done error"; }
});

// 固定为当前默认节点的并发上限。每一次只提交一个请求，收到该标识的独立响应才继续。
async function measureCapacity({ testId }) {
  const api = window.__TAURI_INTERNALS__;
  const event = "auriga://server-frame";
  const subscriptions = [];
  const limit = 16;
  let full = false, unexpected = false, closed = 0;
  let handler;
  const route = api.transformCallback(({ payload: frame }) => {
    if (!frame?.subscriptionId?.startsWith(testId)) return;
    if (handler?.id !== frame.subscriptionId) return;
    if (handler.closing && frame.type === "watch_update") return;
    handler.reply(frame);
  });
  const eventId = await api.invoke("plugin:event|listen", { event, target: { kind: "Any" }, handler: route });
  async function request(frame) {
    let timer;
    const receive = new Promise((resolve, reject) => {
      timer = setTimeout(() => reject(new Error("reply timeout")), 2500);
      handler = { id: frame.subscriptionId, reply: resolve, closing: frame.type === "unsubscribe" };
    });
    try {
      const [, result] = await Promise.all([api.invoke("desktop_send_frame", { frame }), receive]);
      return result;
    } finally {
      clearTimeout(timer);
      handler = undefined;
    }
  }
  try {
    for (let i = 0; i <= limit; i++) {
      const subscriptionId = testId + "-" + i;
      const reply = await request({ type: "subscribe", subscriptionId, target: { kind: "watch", topic: "host_status" } });
      if (reply.type === "subscription_rejected") {
        full = reply.category === "invalid_request" && reply.message === "单连接并发订阅数已达上限";
        break;
      }
      subscriptions.push(subscriptionId);
      if (reply.type !== "watch_update" || reply.state?.topic !== "host_status") {
        unexpected = true;
        break;
      }
    }
  } finally {
    try {
      for (const subscriptionId of subscriptions) {
        const reply = await request({ type: "unsubscribe", subscriptionId });
        if (reply.type === "subscription_closed" && reply.reason === "unsubscribed") closed++;
      }
    } finally {
      window.__TAURI_EVENT_PLUGIN_INTERNALS__.unregisterListener(event, eventId);
      await api.invoke("plugin:event|unlisten", { event, eventId });
      api.unregisterCallback?.(route);
    }
  }
  return { active: limit - subscriptions.length, full, unexpected, closed, accepted: subscriptions.length };
}
