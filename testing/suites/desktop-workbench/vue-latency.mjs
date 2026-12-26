// 只复制到 --observe-latency 专用副本，额外旁听当前本地窗口已有事件。
// 不调用业务命令，不修改原监听器。仅导出计数、序号、时间、终态分型和单向摘要。
export const turns = 21; // 第 0 轮预热，其余按最近秩取 P95。
const measured = /^measure:(0|[1-9]\d{0,2}):(\d{16})$/;
const prompt = /^\[MEASURE_CHUNK\](0|[1-9]\d{0,2})$/;

export function snapshotMatches(page, sessionId, generation, terminal, marker) {
  return !!generation && page?.sessionId === sessionId && page.generation === generation &&
    page.subagentSessionId == null && page.recoveryId == null && page.hasWriteGap === false &&
    page.firstTurnComplete === true && page.lastTurnComplete === true &&
    page.firstTurn === page.items[0]?.turnIndex && page.lastTurn === terminal?.turn &&
    page.lastTurn === page.items.at(-1)?.turnIndex && page.persistedWatermarkSeq >= page.boundarySeq &&
    page.boundarySeq >= terminal.event && page.items.every(item => item.subagentSessionId == null &&
      item.stamp.generation === generation && item.stamp.anchorSeq > 0 &&
      item.stamp.anchorSeq <= item.stamp.eventSeq && item.stamp.eventSeq <= page.boundarySeq) &&
    page.items.some(item => item.turnIndex === page.lastTurn && item.kind === "assistant_message" &&
      item.text === marker && measured.test(marker));
}

function control(name, action) {
  const button = document.createElement("button");
  button.type = "button";
  button.textContent = name;
  if (action) button.addEventListener("click", action, { once: true });
  document.body.append(button);
  return button;
}

// 在可见阅读区内核对最后一轮实际标记，不把已有列表摘要、正在读取或隐藏缓存算成首屏。
let sight = [];
function visibleMarker(marker) {
  const reader = document.querySelector('.reader[aria-label="消息时间线"]');
  const shown = document.visibilityState === "visible";
  sight = [Number(shown), Number(!!reader), 0, 0, 0, 0, 0, 0, 0];
  if (!marker || !reader) return false;
  const box = reader.getBoundingClientRect();
  const messages = [...reader.querySelectorAll(".msg-row.is-assistant .msg-agent-body")];
  sight[2] = messages.length;
  sight[3] = Math.round(reader.scrollHeight - reader.scrollTop - reader.clientHeight);
  return messages.some(node => {
    if (node.textContent.trim() !== marker) return false;
    sight[4] = 1;
    const visible = node.checkVisibility({ opacityProperty: true, visibilityProperty: true });
    sight[5] = Number(visible);
    // 使用标记本身的文本矩形，不接受气泡的空白区域。
    const walker = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
    let text;
    while ((text = walker.nextNode())) {
      const offset = text.data.indexOf(marker);
      if (offset < 0) continue;
      const range = document.createRange();
      range.setStart(text, offset);
      range.setEnd(text, offset + marker.length);
      const rect = range.getBoundingClientRect();
      const x = Math.max(0, box.left, rect.left), y = Math.max(0, box.top, rect.top);
      const right = Math.min(innerWidth, box.right, rect.right), bottom = Math.min(innerHeight, box.bottom, rect.bottom);
      sight[6] = Math.round(rect.top - box.top);
      sight[7] = Math.round(bottom - y);
      if (right <= x || bottom <= y) continue;
      const hit = node.contains(document.elementFromPoint((x + right) / 2, (y + bottom) / 2));
      sight[8] = Number(hit);
      if (shown && visible && hit) return true;
    }
    return false;
  });
}

function endType(delta) {
  // 0 显式 null，1 空串，2 缺字段，3 非空字符串，4 其他类型。
  if (!Object.hasOwn(delta, "textDelta")) return "2";
  if (delta.textDelta === null) return "0";
  if (delta.textDelta === "") return "1";
  return typeof delta.textDelta === "string" ? "3" : "4";
}

const nonempty = value => typeof value === "string" && value.trim().length > 0;

async function observe() {
  const api = window.__TAURI_INTERNALS__;
  const rows = [], items = [], runs = new Set(), keys = new Set();
  let sessionId, generation, subscription, terminal, marker;
  let faults = 0, lastEvent = 0, endTypes = "", armed = false, opened = 0, collecting = false;
  let page = 0, side = 0, first = 0, paint = 0, boundary = 0, watermark = 0;
  const status = control("R21-idle");
  const originUs = performance.timeOrigin * 1000;
  const nowUs = () => Math.round(originUs + performance.now() * 1000);

  function receive(payload, received, wall) {
    if (payload?.type === "command_result" && payload.outcome?.status === "ok") {
      const { action, data } = payload.outcome.response;
      if (action === "session_create") {
        if (sessionId || !nonempty(data.sessionId)) faults++;
        sessionId = data.sessionId;
      } else if (action === "session_prompt") {
        if (collecting || data.sessionId !== sessionId || !nonempty(data.runId) || runs.has(data.runId)) faults++;
        else runs.add(data.runId);
      } else if (opened && action === "session_history_page") {
        if (page || !snapshotMatches(data, sessionId, generation, terminal, marker)) faults++;
        else {
          page = received;
          boundary = data.boundarySeq;
          watermark = data.persistedWatermarkSeq;
        }
      } else if (opened && action === "session_subagents_list") {
        if (side || data.sessionId !== sessionId || data.generation !== generation ||
            !Array.isArray(data.subagents) || data.subagents.length) faults++;
        else side = received;
      }
      return;
    }
    if (payload?.type === "stream_lagged" || payload?.type === "stream_reset" || payload?.type === "goodbye") faults++;
    if ((payload?.type === "subscription_closed" || payload?.type === "subscription_rejected") &&
        subscription && payload.subscriptionId === subscription &&
        endTypes.length !== turns) faults++;
    if (payload?.type !== "stream_delta") return;

    const { stamp, delta, streamId, coalesced } = payload.frame;
    const { turnIndex, itemKey, kind, textDelta } = delta;
    const { eventSeq, anchorSeq } = stamp;
    const slot = items.length % 3, turn = Math.floor(items.length / 3);
    generation ??= stamp.generation;
    subscription ??= payload.subscriptionId;
    if (!sessionId || streamId !== sessionId || !nonempty(generation) || stamp.generation !== generation ||
        !nonempty(subscription) || payload.subscriptionId !== subscription || delta.subagentSessionId != null ||
        !nonempty(itemKey) || keys.has(itemKey) || typeof delta.isComplete !== "boolean" ||
        !Number.isSafeInteger(eventSeq) || eventSeq <= lastEvent || anchorSeq !== eventSeq ||
        turnIndex !== turn || turn >= turns || coalesced !== false || opened || collecting) faults++;
    if (!nonempty(itemKey) || ![turnIndex, eventSeq, anchorSeq].every(Number.isSafeInteger)) return;
    keys.add(itemKey);
    items.push([turnIndex, kind, itemKey, eventSeq, anchorSeq]);
    lastEvent = eventSeq;
    const fields = [turnIndex, eventSeq, anchorSeq];
    const merged = coalesced === false ? 0 : coalesced === true ? 1 : -1;
    // 实时正常终态独占新锚并带显式 null。持久化的空串由离线检查独立核验。
    if (itemKey.endsWith(":turn_end")) {
      const code = endType(delta);
      if (slot !== 2 || itemKey !== "t" + turn + ":turn_end" || kind !== "assistant_message" ||
          delta.isComplete !== true || code !== "0") faults++;
      terminal = { turn: turnIndex, event: eventSeq };
      rows.push([2, -1, ...fields, 0, received, wall, merged]);
      endTypes += code;
      status.textContent = "R21-end-" + endTypes.length;
    } else if (kind === "user_prompt") {
      const match = typeof textDelta === "string" && prompt.exec(textDelta);
      if (slot !== 0 || !match || Number(match[1]) !== turn) faults++;
      if (match) rows.push([0, Number(match[1]), ...fields, 0, received, wall, merged]);
    } else if (kind === "assistant_message") {
      const match = typeof textDelta === "string" && measured.exec(textDelta);
      if (slot !== 1 || !match || Number(match[1]) !== turn) faults++;
      if (match) {
        rows.push([1, Number(match[1]), ...fields, Number(match[2]), received, wall, merged]);
        marker = match[0];
      }
    } else faults++;
  }

  const handler = api.transformCallback(event => {
    // 先取时再分流，使用与 Rust SystemTime 同一纪元。另存低精度墙钟供排查漂移。
    const received = nowUs();
    const wall = Date.now() * 1000;
    try { receive(event.payload, received, wall); }
    catch { faults++; }
  });
  await api.invoke("plugin:event|listen", { event: "auriga://server-frame", target: { kind: "Any" }, handler });
  control("R21-ready");
  control("R21-arm", () => { armed = true; });
  document.addEventListener("click", event => {
    if (!armed || !event.target.closest('button.row[aria-label="VueCheck"]')) return;
    opened = nowUs();
    armed = false;
    if (visibleMarker(marker)) faults++;
    function frame() {
      if (page && side && visibleMarker(marker)) {
        if (first) {
          // 第二个 rAF 给已可见的内容一次呈现机会，保守地用它核对 200 ms。
          paint = nowUs();
          control("R21-snapshot");
          return;
        }
        first = nowUs();
      } else first = 0;
      if (nowUs() - opened < 5000000) requestAnimationFrame(frame);
      else control("R21-snapshot");
    }
    requestAnimationFrame(frame);
  }, true);
  control("R21-collect", async () => {
    collecting = true;
    if (runs.size !== turns || items.length !== turns * 3 || rows.length !== turns * 3) faults++;
    // 采样和重开计时均已结束。标识与键只在内存中按接收顺序编码，导出完整单向摘要。
    try {
      const data = new TextEncoder().encode(JSON.stringify([sessionId, generation, items]));
      const bytes = await crypto.subtle.digest("SHA-256", data);
      control("R21-identity " + Array.from(new Uint8Array(bytes), n => n.toString(16).padStart(2, "0")).join(""));
    } catch { faults++; }
    if (endTypes.length === turns) control("R21-end-types " + endTypes);
    else faults++;
    if (sight.length) control("R21-sight " + JSON.stringify(sight));
    for (const row of rows) control("R21-row " + JSON.stringify(row));
    control("R21-meta " + JSON.stringify([runs.size, faults, opened, page, side, first, paint, boundary, watermark]));
  });
}

if (typeof window !== "undefined") observe().catch(() => control("R21-unavailable"));
