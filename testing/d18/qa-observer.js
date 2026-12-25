// Only loaded in the isolated Windows QA asset copy.
import { ui } from "./ui-observer.js";
const api = window.__TAURI_INTERNALS__;
const pending = new Map();
const handler = api.transformCallback(({ payload }) => {
  if (payload.type === "command_result") pending.get(payload.requestId)?.(payload);
});
const ready = api.invoke("plugin:event|listen", { event: "auriga://server-frame", target: { kind: "Any" }, handler });
const command = async frame => {
  if (!["session_list", "session_create", "session_prompt", "session_history_page", "history_detail", "host_status", "harness_config_update"].includes(frame.command.action)) throw Error("action");
  const msg = new Promise((resolve, reject) => {
    const t = setTimeout(() => reject(Error("timeout")), 30000);
    pending.set(frame.requestId, value => { clearTimeout(t); pending.delete(frame.requestId); resolve(value) });
  });
  await api.invoke("desktop_send_frame", { frame });
  return msg;
};
const el = (tag, name) => {
  const node = document.createElement(tag);
  node.setAttribute("aria-label", "D18 " + name);
  node.style.cssText = "position:fixed;top:0;left:0;width:1px;height:1px";
  document.body.prepend(node);
  return node;
};
function publish(data) {
  const bytes = new TextEncoder().encode(JSON.stringify(data));
  let binary = "";
  for (let n = 0; n < bytes.length; n += 8192) binary += String.fromCharCode(...bytes.subarray(n, n + 8192));
  const value = btoa(binary);
  if (value.length > chunks.length * 8000) throw Error("test transport limit");
  for (let i = 0; i * 8000 < value.length; i++) chunks[i].value = value.slice(i * 8000, i * 8000 + 8000);
  result.value = (++sequence) + "-" + value.length;
}
let sequence = 0;
// UI Automation caps each WebView value at 10,000 characters.
const chunks = Array.from({ length: 17 }, (_, i) => el("input", "part" + i));
for (const chunk of chunks) chunk.readOnly = true;
let acknowledge;
let busy = false;
const request = el("input", "request");
const result = el("input", "response");
const submit = el("button", "submit");
submit.textContent = "D18 QA";
result.readOnly = true;
submit.onclick = async () => {
  const { n, frame } = JSON.parse(new TextDecoder().decode(Uint8Array.from(atob(request.value), s => s.charCodeAt(0))));
  if (frame === "next") { acknowledge(); return; }
  if (busy) return;
  busy = true;
  try {
    await ready;
    if (frame === "ui") {
      const report = {};
      try {
        await ui(report, chunk => new Promise(resolve => { acknowledge = resolve; publish({ n, chunk }) }));
        publish({ n, report });
      } catch (e) { publish({ n, report, failed: String(e.message).slice(0, 100) }) }
    } else {
      publish({ n, response: await command(frame) });
    }
  } catch (e) { publish({ n, failed: e.message === "timeout" ? "timeout" : "Tauri operation" }) }
  finally { busy = false; }
};
