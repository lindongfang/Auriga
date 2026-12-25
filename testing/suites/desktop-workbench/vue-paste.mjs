// 只装入 test-only 副本。离线校验和浏览器用同一组固定字节，超限样本永远不应上传。
export const uploads = [
  {
    name: "note.txt", type: "text/plain",
    base64: btoa(String.fromCharCode(...new TextEncoder().encode("窗边的晨光。\n石阶上有两片落叶。\n"))),
  },
  {
    name: "card.png", type: "image/png",
    base64: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAADUlEQVR4AQECAP3/AAAAAgABfgUN0gAAAABJRU5ErkJggg==",
  },
  {
    name: "only.png", type: "image/png",
    base64: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAADUlEQVR4AQECAP3/AP8BAQEAYIcStQAAAABJRU5ErkJggg==",
  },
];

// 独立文本仅用于显式预览和移除，不能进入三次正式发送。
export const literal = "<svg><title>IVS005_PREVIEW_ONLY</title></svg>";
export const previewOnly = { name: "literal.txt", type: "text/plain", base64: btoa(literal) };

function paste(sample) {
  const inputs = document.querySelectorAll('textarea[aria-label="消息正文"]');
  const target = inputs[0];
  if (inputs.length !== 1 || target.disabled || target.readOnly || !target.getClientRects().length) {
    return "找不到唯一可编辑的消息框";
  }
  const bytes = sample.base64
    ? Uint8Array.from(atob(sample.base64), char => char.charCodeAt(0))
    : new Uint8Array(16 * 1024 ** 2 + 1).fill(65);
  const transfer = new DataTransfer();
  transfer.items.add(new File([bytes], sample.name, { type: sample.type }));
  const event = new ClipboardEvent("paste", { clipboardData: transfer, bubbles: true, cancelable: true, composed: true });
  return target.dispatchEvent(event) ? "事件未被接管" : "已派发";
}

// IVS-016。探针只观察正式桥上的原请求和实收，不创建会话，不替换帧。
function check(value) {
  if (!value) throw new Error("paste-proof");
}

const uuid = /^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/;
async function digest(values) {
  const bytes = new TextEncoder().encode(JSON.stringify(values));
  const hash = await crypto.subtle.digest("SHA-256", bytes);
  return Array.from(new Uint8Array(hash), byte => byte.toString(16).padStart(2, "0")).join("");
}

export function pasteAudit() {
  const history = new Map(), sent = [];
  let node, session, page, changed = false, invalid = false, captured = false, ready = false;
  function bootstrap(state) {
    check(state?.connected === true && state.backing === "attached_owner_pipe" && state.platform === "tauri-windows" &&
      state.grantedScope === "local_owner" && state.nodeId && (!node || node === state.nodeId) &&
      state.localHost?.connected === true && state.localHost.nodeId === state.nodeId &&
      state.localHost.grantedScope === "local_owner" && state.remoteNodes?.length === 0);
    node = state.nodeId;
  }
  function command(name, args) {
    if (name === "desktop_stage_ephemeral_blob") changed = true;
    if (["desktop_remote_send_frame", "desktop_reconnect_host", "desktop_connect_remote_node",
      "desktop_submit_pairing", "desktop_poll_pairing"].includes(name)) invalid = true;
    if (name !== "desktop_send_frame" || args.frame?.type !== "command") return;
    const { command: { action, payload }, requestId } = args.frame;
    if (!["session_history_page", "session_subagents_list", "session_list"].includes(action)) changed = true;
    if (action === "session_history_page") {
      check(!captured && requestId && !history.has(requestId) && payload.sessionId);
      history.set(requestId, payload.sessionId);
    }
    if (action === "session_prompt") {
      session ??= payload.sessionId;
      check(!captured && session && session === payload.sessionId && payload.attachmentBlobIds.length === 1 &&
        uuid.test(payload.attachmentBlobIds[0]));
      sent.push(payload.attachmentBlobIds[0]);
    }
  }
  function receive(frame) {
    if (frame.type === "goodbye") invalid = true;
    if (frame.type === "welcome" && (frame.welcome?.grantedScope !== "local_owner" ||
      frame.welcome.nodeId !== node)) invalid = true;
    if (frame.type !== "command_result" || !history.has(frame.requestId)) return;
    const { action, data } = frame.outcome.response;
    check(frame.outcome.status === "ok" && action === "session_history_page" &&
      data.sessionId === history.get(frame.requestId));
    history.delete(frame.requestId);
    page = data;
  }
  function cold() {
    check(!invalid && !changed && node && !history.size && page?.sessionId && page.generation &&
      page.subagentSessionId == null && page.hasWriteGap === false);
  }
  async function capture() {
    check(node && !captured && !invalid);
    captured = true;
    if (sent.length) {
      check(sent.length <= 2 && new Set(sent).size === sent.length);
      return "sent " + await digest([node, session, ...sent]);
    }
    cold();
    const expected = ["已附加 1 个附件", "Check image", "已附加 1 个附件"];
    const prompts = page.items.filter(item => item.kind === "user_prompt");
    check(prompts.length === 3 && prompts.every((item, i) => item.turnIndex === i &&
      item.text === expected[i] && item.stamp.generation === page.generation && item.subagentSessionId == null));
    const key = await digest([node, page.sessionId, page.generation]);
    cold();
    ready = true;
    return "ready " + key;
  }
  async function read(value, get) {
    check(ready);
    ready = false;
    const ids = value.split(",");
    check(ids.length === 3 && new Set(ids).size === 3 && ids.every(id => uuid.test(id)));
    for (const [i, id] of ids.entries()) {
      cold();
      const url = "http://auriga-blob.localhost/nodes/" + encodeURIComponent(node) + "/" + id;
      const response = await get(url, { method: "GET", cache: "no-store", credentials: "omit",
        redirect: "error", signal: AbortSignal.timeout(15000) });
      const headers = response.headers;
      check(response.url === url && response.status === 200 && !response.redirected &&
        headers.get("Content-Type") === (i ? "image/png" : "text/plain; charset=utf-8") &&
        headers.get("Content-Range") === null && headers.get("Cache-Control") === "no-store" &&
        headers.get("X-Content-Type-Options") === "nosniff" && headers.get("Cross-Origin-Resource-Policy") === "same-site");
      const bytes = new Uint8Array(await response.arrayBuffer());
      const sample = atob(uploads[i].base64);
      check(bytes.length === sample.length && bytes.every((byte, j) => byte === sample.charCodeAt(j)));
    }
    cold();
  }
  return { bootstrap, command, receive, capture, read, disconnect() { invalid = true; } };
}

export function pasteBridge(audit, fail) {
  function observe(fn) {
    try { fn(); } catch { fail(); }
  }
  return (invoke, listen) => ({
    invoke(name, ...args) {
      observe(() => audit.command(name, args[0]));
      const result = invoke(name, ...args);
      if (name === "desktop_bootstrap_state") result.then(state => observe(() => audit.bootstrap(state)), fail);
      return result;
    },
    listen(name, callback, ...options) {
      return listen(name, event => {
        if (name === "auriga://host-disconnected") fail();
        if (name === "auriga://server-frame") observe(() => audit.receive(event.payload));
        return callback(event);
      }, ...options);
    },
  });
}

function mountReadback(panel) {
  const control = document.createElement("button");
  control.type = "button";
  control.textContent = "QA Paste inspect";
  panel.append(control);
  const audit = pasteAudit();
  function main() {
    const info = window.__TAURI_INTERNALS__.metadata;
    check(window.top === window && location.origin === "http://tauri.localhost" && !location.search && !location.hash &&
      info.currentWindow.label === "main" && info.currentWebview.label === "main");
  }
  const fail = () => { audit.disconnect(); control.textContent = "QA Paste failed"; };
  window.aurigaTestBridge = pasteBridge(audit, fail);
  control.addEventListener("click", async () => {
    try {
      main();
      const proof = await audit.capture();
      control.textContent = "QA Paste " + proof;
      if (!proof.startsWith("ready ")) return;
      // 仅在核实冷启原会话后交接。UIA 只填三项标识，不向页面提供路径、宿主或正文。
      const input = document.createElement("input");
      input.autocomplete = "off";
      input.spellcheck = false;
      input.setAttribute("aria-label", "QA Paste ids");
      const button = document.createElement("button");
      button.type = "button";
      button.textContent = "QA Paste read";
      button.addEventListener("click", async () => {
        const value = input.value;
        input.value = "";
        input.remove();
        button.remove();
        try {
          await audit.read(value, (url, options) => { main(); return fetch(url, options); });
          control.textContent = "QA Paste verified 3";
        } catch { fail(); }
      }, { once: true });
      panel.append(input, button);
    } catch { fail(); }
  }, { once: true });
}

function mount() {
  // 工作台可弹性收缩，底栏单独占行，不浮盖发送和附件操作。
  Object.assign(document.body.style, { display: "flex", flexDirection: "column" });
  const panel = document.createElement("aside");
  Object.assign(panel.style, {
    display: "flex", flex: "none", flexWrap: "wrap", gap: "4px", padding: "5px",
    alignItems: "center", justifyContent: "center", background: "#152536", color: "#fff", fontSize: "12px",
  });
  const label = document.createElement("strong");
  label.textContent = "test-only";
  panel.append(label);
  if (typeof window !== "undefined") {
    mountReadback(panel);
    let explicit = false;
    document.addEventListener("click", event => {
      const name = event.target.closest?.("button")?.getAttribute("aria-label");
      if (name === "预览附件 literal.txt") {
        explicit = !document.body.textContent.includes(literal) && !document.querySelector('[role="dialog"]');
      }
      if (name !== "关闭附件预览" || !explicit) return;
      const views = document.querySelectorAll('[role="dialog"] pre.mono');
      const text = views[0];
      const visible = views.length === 1 && text.getClientRects().length && !text.childElementCount &&
        text.textContent === literal && text.closest('[role="dialog"]').textContent.includes(previewOnly.name);
      label.textContent = visible ? "QA 纯文本预览成功" : "QA 预览检查失败";
      explicit = false;
    }, true);
  }
  for (const sample of [{ name: "oversize.txt", type: "text/plain" }, ...uploads, previewOnly]) {
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = "QA 粘贴 " + sample.name;
    Object.assign(button.style, {
      padding: "4px 8px", color: "#102439", background: "#d8efff", borderRadius: "4px", whiteSpace: "nowrap",
    });
    button.addEventListener("click", () => { label.textContent = "test-only · " + paste(sample); });
    panel.append(button);
  }
  document.body.append(panel);
}

if (typeof document !== "undefined") mount();
