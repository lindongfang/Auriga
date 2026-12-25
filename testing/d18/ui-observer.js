// Only for the isolated observation build. Drive the shipped Vue controls.
// Expected bytes and hashes stay outside this WebView. Never copy text from an IPC reply.
const labels = ["正文", "工具输入", "工具输出", "正文"];
const keys = ["message", "tool_input", "tool_output", "message"];
const encoder = new TextEncoder();
const all = (root, selector) => Array.from(root.querySelectorAll(selector));
const visible = el => el?.getClientRects().length > 0;
function check(ok, reason) { if (!ok) throw Error("UI " + reason); }
async function until(read, reason) {
  const end = performance.now() + 15000;
  do {
    const result = read();
    if (result) return result;
    await new Promise(resolve => setTimeout(resolve, 40));
  } while (performance.now() < end);
  throw Error("UI timeout " + reason);
}

function click(button) {
  check(visible(button) && !button.disabled, "control unavailable");
  button.scrollIntoView({ block: "nearest" });
  button.click();
}

async function select(name) {
  const row = await until(() => all(document, ".tree-leaf > button.row")
    .find(el => el.getAttribute("aria-label") === name && visible(el)), "session " + name);
  click(row);
  await until(() => row.getAttribute("aria-current") === "true", "selection");
  return until(() => {
    const reader = document.querySelector('.reader[aria-label="消息时间线"]');
    if (!visible(reader)) return;
    const count = all(reader, ".history-field").length;
    const sibling = reader.textContent.includes("d18-isolated");
    if (name === "D18-other") return sibling && !count && reader;
    if (count !== 4 || sibling) return;
    for (const el of all(reader, "details.group:not([open]) > summary")) click(el);
    return reader;
  }, "loaded " + name);
}

function fields(reader) {
  const rows = all(reader, "article").filter(row => row.querySelector(".history-field"));
  const tool = rows.find(row => row.querySelector(".tool-card"));
  const unknown = rows.find(row => row.querySelector(".kind-label"));
  check(rows.length === 2 && tool && unknown && tool !== unknown, "message kinds");
  return labels.map((label, i) => {
    const matches = all(i === 3 ? unknown : tool, ".history-field")
      .filter(field => field.getAttribute("aria-label") === label + "详情");
    check(matches.length === 1 && visible(matches[0]), "field ownership");
    return matches[0];
  });
}

function control(field, name) {
  return all(field, "button").find(el => el.textContent.trim() === name);
}
async function step(field, name) {
  const progress = () => field.querySelector(".progress")?.textContent;
  const before = progress();
  click(control(field, name));
  await until(() => {
    check(!field.querySelector(".field-warning"), "read rejected");
    return progress() && progress() !== before && !field.querySelector('[role="status"]');
  }, "read progress");
  const spans = all(field, "pre > span");
  check(visible(spans.at(-1)) && spans.length <= 4, "render window");
  return { bytes: encoder.encode(spans.at(-1).textContent), count: spans.length, progress: progress() };
}

function encode(bytes) {
  let str = "";
  for (let i = 0; i < bytes.length; i += 8192) str += String.fromCharCode(...bytes.subarray(i, i + 8192));
  return btoa(str);
}

export async function ui(report, send) {
  report.phase = "observe";
  const api = window.__TAURI_INTERNALS__;
  const pages = [], details = [], requests = [];
  const handler = api.transformCallback(({ payload }) => {
    if (payload.type !== "command_result" || payload.outcome.status !== "ok") return;
    const { action, data } = payload.outcome.response;
    const size = encoder.encode(JSON.stringify(payload)).length + 4;
    if (action === "history_detail") {
      details.push({ id: payload.requestId, size, bytes: atob(data.dataBase64).length, status: data.status,
        next: data.nextOffset, terminal: !("nextOffset" in data) });
    } else if (action === "session_history_page") {
      const refs = data.items.flatMap(item => (item.details ?? []).map(ref => ({
        kind: item.kind, key: item.itemKey, sub: item.subagentSessionId, ...ref,
        rev: [item.stamp.anchorSeq, item.stamp.eventSeq, item.compactedAtMs ?? 0].join("-"),
      })));
      pages.push({ id: data.sessionId, generation: data.generation, gap: data.hasWriteGap, size, refs });
    }
  });
  await api.invoke("plugin:event|listen", { event: "auriga://server-frame", target: { kind: "Any" }, handler });
  // Observe the request metadata only. Send the original request and return its unmodified promise.
  const original = window.fetch;
  window.fetch = function (...args) {
    const result = Reflect.apply(original, this, args);
    if (args[0] === "http://ipc.localhost/desktop_send_frame") {
      const { frame } = JSON.parse(args[1].body);
      if (frame.command?.action === "history_detail") requests.push({ ...frame.command.payload, id: frame.requestId });
    }
    return result;
  };
  try {
    report.phase = "sibling";
    await select("D18-other");
    report.phase = "open";
    const reader = await select("D18-main");
    const list = fields(reader);
    check(!reader.querySelector(".history-field pre") && !requests.length && !details.length, "eager read");
    const page = await until(() => pages.find(p => p.refs.length === 4), "history metadata");
    check(!page.gap && page.size <= 262144, "history page");
    report.previewFrameBytes = page.size;
    const refs = keys.map((key, i) => {
      const matches = page.refs.filter(r => r.kind === (i === 3 ? "unknown" : "tool_call") && r.field === key);
      const ref = matches[0];
      check(matches.length === 1 && !ref.sub && ref.rev === ref.revision && ref.status === "available" &&
        !ref.discardedBytes && list[i].textContent.includes(ref.rawBytes + " 字节"), "field metadata");
      return ref;
    });
    report.fields = refs.map(r => ({ kind: r.kind, field: r.field, revision: r.revision, rawBytes: r.rawBytes,
      offsets: [], bytes: 0, rendered: 0, peakSpans: 0, splitUtf8: 0 }));
    report.initialHeap = report.sampledPeakHeap = performance.memory?.usedJSHeapSize;
    report.maxFrame = report.maxPage = 0;
    const first = [];
    let n = 0;
    for (let round = 0; report.fields.some(f => !f.done); round++) {
      check(round < 64, "bounded rounds");
      for (const [i, field] of list.entries()) {
        const f = report.fields[i];
        if (f.done) continue;
        report.phase = "page " + round + " field " + i;
        const part = await step(field, round ? "继续读取" : "展开" + labels[i]);
        const response = await until(() => details[n], "response");
        const call = requests[n++];
        report.requestCount = requests.length;
        check(requests.length === n && details.length === n && call.id === response.id &&
          call.sessionId === page.id && call.generation === page.generation && !call.subagentSessionId &&
          call.itemKey === refs[i].key && call.revision === f.revision && call.field === f.field &&
          call.offset === f.bytes, "detail request");
        check(response.status === "complete" && response.bytes > 0 && response.bytes <= 65536 &&
          response.size <= 262144, "page budget");
        report.maxFrame = Math.max(report.maxFrame, response.size);
        report.maxPage = Math.max(report.maxPage, response.bytes);
        f.offsets.push(f.bytes);
        f.bytes += response.bytes;
        f.done = response.terminal;
        check(f.done ? f.bytes === f.rawBytes : response.next === f.bytes && f.bytes < f.rawBytes, "continuation");
        const progress = f.done ? "读取完成 · " + f.bytes : "已读 " + f.bytes + " / " + f.rawBytes;
        check(part.progress === progress + " 字节" && part.count === Math.min(round + 1, 4), "Vue paging");
        f.peakSpans = Math.max(f.peakSpans, part.count);
        const offset = f.rendered;
        f.rendered += part.bytes.length;
        check(f.bytes - f.rendered >= 0 && f.bytes - f.rendered <= (f.done ? 0 : 3), "UTF-8 carry");
        if (f.bytes !== f.rendered) f.splitUtf8++;
        if (!round && (i === 0 || i === 3)) first[i] = part.bytes;
        await send({ index: i, offset, dataBase64: encode(part.bytes) });
        if (f.done) check(!["继续读取", "完整展开", "下一段"].some(label => control(field, label)), "past EOF");
      }
      if (performance.memory) report.sampledPeakHeap = Math.max(report.sampledPeakHeap, performance.memory.usedJSHeapSize);
    }
    report.total = report.fields.reduce((n, f) => n + f.rendered, 0);
    report.interleavedPages = n;
    async function repeat(field, i) {
      const part = await step(field, "展开" + labels[i]);
      const call = requests[n++];
      check(call.offset === 0 && call.revision === refs[i].revision && call.itemKey === refs[i].key &&
        call.sessionId === page.id && call.generation === page.generation && part.bytes.length === first[i].length &&
        part.bytes.every((b, j) => b === first[i][j]), "repeat read");
    }
    report.phase = "collapse";
    click(control(list[0], "收起正文"));
    await until(() => !list[0].querySelector("pre"), "collapsed");
    await repeat(list[0], 0);
    report.phase = "switch";
    await select("D18-other");
    const back = await select("D18-main");
    check(!back.querySelector(".history-field pre"), "stale detail");
    await repeat(fields(back)[3], 3);
    check(requests.length === n && details.length === n, "unexpected detail requests");
    report.requestCount = n;
    report.repeatAndSwitch = true;
    report.finalHeap = performance.memory?.usedJSHeapSize;
    if (performance.memory) report.sampledPeakHeap = Math.max(report.sampledPeakHeap, report.finalHeap);
    report.phase = "complete";
  } finally {
    window.fetch = original;
  }
}
