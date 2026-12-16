// 只复制到 --observe-latency 专用副本，额外旁听当前本地窗口已有事件。
// 不调用业务命令，不修改原监听器。导出给 UIA 的每行只含计数、序号与时间。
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

async function observe() {
  const api = window.__TAURI_INTERNALS__;
  const rows = [], runs = new Set();
  let sessionId, generation, terminal, marker;
  let faults = 0, lastEvent = 0, ends = 0, armed = false, opened = 0;
  let page = 0, side = 0, first = 0, paint = 0, boundary = 0, watermark = 0;
  const status = control("R21-idle");
  const originUs = performance.timeOrigin * 1000;
  const nowUs = () => Math.round(originUs + performance.now() * 1000);
  const handler = api.transformCallback(event => {
    // 先取时再分流，使用与 Rust SystemTime 同一纪元。另存低精度墙钟供排查漂移。
    const received = nowUs();
    const wall = Date.now() * 1000;
    const payload = event.payload;
    if (payload?.type === "command_result" && payload.outcome?.status === "ok") {
      const { action, data } = payload.outcome.response;
      if (action === "session_create") {
        if (sessionId || !data.sessionId) faults++;
        sessionId = data.sessionId;
      } else if (action === "session_prompt") {
        if (data.sessionId !== sessionId || !data.runId || runs.has(data.runId)) faults++;
        else runs.add(data.runId);
      } else if (opened && action === "session_history_page") {
        if (page || !snapshotMatches(data, sessionId, generation, terminal, marker)) faults++;
        else {
          page = received;
          boundary = data.boundarySeq;
          watermark = data.persistedWatermarkSeq;
        }
      } else if (opened && action === "session_subagents_list") {
        if (side || data.sessionId !== sessionId || data.generation !== generation || data.subagents.length) faults++;
        else side = received;
      }
      return;
    }
    if (payload?.type === "stream_lagged" || payload?.type === "stream_reset") faults++;
    if (payload?.type !== "stream_delta") return;
    const { stamp, delta, streamId, coalesced } = payload.frame;
    generation ??= stamp.generation;
    if (!sessionId || streamId !== sessionId || stamp.generation !== generation || delta.subagentSessionId != null ||
        stamp.eventSeq <= lastEvent || stamp.eventSeq < stamp.anchorSeq || opened) faults++;
    lastEvent = stamp.eventSeq;
    const fields = [delta.turnIndex, stamp.eventSeq, stamp.anchorSeq];
    // 0 为合成输入，1 为驱动微秒标记，2 为终止帧。重复行全部保留，离线按序号和轮次核验。
    if (delta.itemKey.endsWith(":turn_end")) {
      // 节点合帧将空正文统一投影为 ""。另核验终态、驱动实收与零中断。
      if (!delta.isComplete || delta.kind !== "assistant_message" || delta.textDelta !== "") faults++;
      terminal = { turn: delta.turnIndex, event: stamp.eventSeq };
      rows.push([2, -1, ...fields, 0, received, wall, Number(coalesced)]);
      status.textContent = "R21-end-" + ++ends;
    } else if (delta.kind === "user_prompt") {
      const match = prompt.exec(delta.textDelta);
      if (!match) faults++;
      else rows.push([0, Number(match[1]), ...fields, 0, received, wall, Number(coalesced)]);
    } else if (delta.kind === "assistant_message" && delta.textDelta) {
      const match = measured.exec(delta.textDelta);
      if (!match) faults++;
      else {
        rows.push([1, Number(match[1]), ...fields, Number(match[2]), received, wall, Number(coalesced)]);
        marker = match[0];
      }
    }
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
  control("R21-collect", () => {
    if (sight.length) control("R21-sight " + JSON.stringify(sight));
    for (const row of rows) control("R21-row " + JSON.stringify(row));
    control("R21-meta " + JSON.stringify([runs.size, faults, opened, page, side, first, paint, boundary, watermark]));
  });
}

if (typeof window !== "undefined") observe().catch(() => control("R21-unavailable"));
