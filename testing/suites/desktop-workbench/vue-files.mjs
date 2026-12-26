// --observe-files 的独立网页。只旁听正式桥与旁路，复制终点固定在此页内存。
export const path = "src/generated_big.rs";
export const historyText = "y".repeat(20_000);
export const patch = "+" + historyText;
export const chunk = 256 * 1024;
const encoder = new TextEncoder();

// 与 PowerShell 在私有 Git 工作区生成的字节独立对照。界字首字节位于第一段末尾。
export function source(side) {
  const head = ["file-check", side + "-2<img src=x>", "three", "four", side + "-5"].join("\n") + "\n";
  const rows = ("z".repeat(255) + "\n").repeat(1023);
  return (head + rows).padEnd(chunk - 1, "q") + "界-" + side + "-tail\n";
}

function requireFact(value, code) {
  if (!value) throw new Error("files-" + code);
}

export function verifyRange(options, response, bytes, offset) {
  const last = Math.min(offset + chunk, bytes.length) - 1;
  const headers = response.headers;
  requireFact(options.redirect === "error" && options.cache === "no-store" && options.credentials === "omit" &&
    (options.method ?? "GET") === "GET" && !options.signal.aborted &&
    new Headers(options.headers).get("Range") === "bytes=" + offset + "-" + (offset ? last : chunk - 1), "request");
  requireFact(response.status === 206 && !response.redirected &&
    headers.get("Content-Range") === "bytes " + offset + "-" + last + "/" + bytes.length &&
    headers.get("Cache-Control") === "no-store" && headers.get("X-Content-Type-Options") === "nosniff" &&
    headers.get("Cross-Origin-Resource-Policy") === "same-site" &&
    headers.get("Content-Type")?.split(";")[0] === "text/plain", "headers");
  return last + 1;
}

export function fileAudit() {
  const pending = new Map();
  const resources = new Map();
  const proofs = [];
  let node, session, generation, reads = 0, lists = 0, prompts = 0, copies = 0, fault = "";
  function record(error) {
    fault ||= /^files-[a-z]+$/.test(error?.message) ? error.message : "files-unexpected";
  }
  function add(id, body) {
    requireFact(node && typeof id === "string" && id && !resources.has(id), "identity");
    resources.set(id, { bytes: encoder.encode(body), offset: 0, parts: 0 });
  }
  function request(frame) {
    if (frame?.type !== "command") return;
    const { action, payload } = frame.command;
    requireFact(!["session_review", "session_steer", "session_revert", "external_session_prompt",
      "host_create_directory"].includes(action), "mutation");
    if (!["session_create", "session_prompt", "workspace_files_list", "workspace_read_file"].includes(action)) return;
    requireFact(frame.requestId && !pending.has(frame.requestId), "requestid");
    if (action !== "session_create") requireFact(session && payload.sessionId === session, "session");
    if (action === "session_prompt") requireFact(++prompts === 1 && payload.text === "FileCheck", "prompt");
    if (action === "workspace_files_list") requireFact(++lists === reads + 1 && copies > 0, "list");
    if (action === "workspace_read_file") {
      requireFact(++reads === lists && payload.path === path && payload.includeBase === true, "read");
    }
    pending.set(frame.requestId, action);
  }
  function event(frame) {
    if (frame?.type !== "command_result") return;
    const reply = frame.outcome?.response;
    if (reply?.action === "session_history_page") {
      const data = reply.data;
      for (const item of data.items.filter(row => row.fileDiff)) {
        const diff = item.fileDiff;
        const [file] = diff.files;
        requireFact(data.sessionId === session && data.generation === generation && !data.hasWriteGap &&
          data.subagentSessionId == null && item.stamp.generation === generation && item.stamp.anchorSeq > 0 &&
          item.turnIndex === 0 && diff.itemId === "patch-big-1" && diff.files.length === 1 &&
          file.path === path && file.kind === "update" && file.truncated && file.byteLen === patch.length &&
          file.preview === patch.slice(0, 1024) && /^df-[0-9a-f]{32}$/.test(file.diffBlobId), "history");
        add(file.diffBlobId, patch);
      }
    }
    if (!pending.has(frame.requestId)) return;
    requireFact(frame.outcome.status === "ok" && reply.action === pending.get(frame.requestId), "reply");
    pending.delete(frame.requestId);
    const data = reply.data;
    if (reply.action === "session_create") {
      requireFact(!session && data.sessionId && data.generation, "create");
      session = data.sessionId;
      generation = data.generation;
    }
    requireFact(data.sessionId === session, "target");
    if (reply.action === "workspace_files_list") {
      requireFact(data.changesAvailable && !data.truncated && data.files.length === 1 &&
        data.files[0].path === path && data.files[0].changeKind === "modified", "listing");
    }
    if (reply.action === "workspace_read_file") {
      requireFact(!data.isBinary && !data.exceedsSizeLimit && data.path === path &&
        data.content == null && data.baseContent == null, "source");
      for (const [id, side, length] of [[data.contentBlobId, "live", data.byteLen],
        [data.baseContentBlobId, "baseline", data.baseByteLen]]) {
        const body = source(side);
        requireFact(/^ws-[0-9a-f]{32}$/.test(id) && length === encoder.encode(body).length && length > chunk && length <= 2 * chunk, "length");
        add(id, body);
      }
    }
  }
  // 只读取 Response 的副本。返回给应用的 Promise、请求参数、响应及其正文流均保持原样。
  function fetchProof(url, options, response) {
    const expected = "http://auriga-blob.localhost/nodes/" + encodeURIComponent(node) + "/";
    const id = url.slice(expected.length);
    const entry = resources.get(id);
    requireFact(url.startsWith(expected) && entry && entry.offset < entry.bytes.length, "route");
    const start = entry.offset;
    entry.offset = verifyRange(options, response, entry.bytes, start);
    entry.parts++;
    const wanted = entry.bytes.subarray(start, entry.offset);
    return response.clone().arrayBuffer().then(buffer => {
      const actual = new Uint8Array(buffer);
      requireFact(actual.length === wanted.length && actual.every((byte, i) => byte === wanted[i]), "bytes");
    });
  }
  return {
    get fault() { return fault; },
    watch(fn) { try { fn(); } catch (error) { record(error); } },
    bootstrap(welcome) {
      requireFact(welcome.connected && welcome.nodeId && welcome.grantedScope === "local_owner" &&
        (!node || node === welcome.nodeId), "owner");
      node = welcome.nodeId;
    },
    request, event,
    fetch(url, options, response) {
      proofs.push(response.then(value => fetchProof(url, options, value)).catch(record));
    },
    copy(text) {
      const expected = [historyText, source("live").split("\n", 5).slice(1).join("\n")];
      requireFact(copies < expected.length && text === expected[copies++], "clipboard");
    },
    async confirm(expectedReads, expectedCopies) {
      await Promise.all(proofs);
      requireFact(!fault && node && session && generation && prompts === 1 && !pending.size, "commands");
      requireFact(reads === expectedReads && lists === expectedReads && copies === expectedCopies, "counts");
      requireFact(resources.size === 1 + reads * 2 && proofs.length === 1 + reads * 4 &&
        [...resources.values()].every(entry => entry.offset === entry.bytes.length &&
          entry.parts === Math.ceil(entry.bytes.length / chunk)), "segments");
    },
  };
}

function mount() {
  const audit = fileAudit();
  // 不取原对象，不保留系统 API，不提供读取或回退通道。安装失败时不会创建就绪控件。
  const memory = Object.freeze({
    async writeText(text) {
      audit.watch(() => audit.copy(text));
      requireFact(!audit.fault, "clipboard");
    },
  });
  Object.defineProperty(navigator, "clipboard", { value: memory, configurable: false, writable: false });
  const fetch = window.fetch.bind(window);
  window.fetch = (input, options) => {
    const received = fetch(input, options);
    const url = typeof input === "string" ? input : input.url;
    if (url?.startsWith("http://auriga-blob.localhost/")) audit.fetch(url, options, received);
    return received;
  };
  window.aurigaTestBridge = (invoke, listen) => ({
    invoke(command, payload, options) {
      audit.watch(() => {
        requireFact(
          command !== "desktop_remote_send_frame" &&
            command !== "desktop_stage_ephemeral_blob" &&
            command !== "desktop_write_clipboard_text",
          "scope",
        );
        if (command === "desktop_send_frame") audit.request(payload.frame);
      });
      const result = invoke(command, payload, options);
      if (command === "desktop_bootstrap_state") {
        return result.then(value => {
          audit.watch(() => audit.bootstrap(value));
          return value && typeof value === "object" ? { ...value, nativeClipboardWrite: false } : value;
        });
      }
      return result;
    },
    listen(name, callback) {
      return listen(name, event => {
        if (name === "auriga://server-frame") audit.watch(() => audit.event(event.payload));
        return callback(event);
      });
    },
  });

  const panel = document.createElement("aside");
  Object.assign(document.body.style, { display: "flex", flexDirection: "column" });
  Object.assign(panel.style, { display: "flex", flex: "none", gap: "8px", padding: "4px" });
  document.body.append(panel);
  function button(name, run) {
    const control = document.createElement("button");
    control.type = "button";
    control.textContent = name;
    if (run) control.addEventListener("click", async () => {
      try {
        await run();
        requireFact(!audit.fault && navigator.clipboard === memory, "observer");
        control.textContent = name + " OK";
      } catch (error) {
        audit.watch(() => { throw error; });
        control.textContent = "QA " + audit.fault;
      }
    }, { once: true });
    panel.append(control);
  }
  function one(selector) {
    const found = document.querySelectorAll(selector);
    requireFact(found.length === 1 && found[0].getClientRects().length, "element");
    return found[0];
  }
  const refs = ["@" + path + ":L1", "@" + path + ":L2-L5"];
  const composer = 'textarea[aria-label="消息正文"]';
  const focused = new Set();
  document.addEventListener("focusin", event => {
    if (event.target.matches?.(composer) && !document.querySelector(".code-viewer")) {
      focused.add(document.querySelectorAll(".dock .chip-jump").length);
    }
  });
  function draft(count) {
    const chips = [...document.querySelectorAll(".dock .chip-jump")];
    requireFact(chips.length === count && chips.every((chip, i) => chip.textContent === refs[i]) &&
      one(composer).value === (count === 2 ? "draftCheck\nExplainCheck" : "draftCheck") &&
      (!count || focused.has(count)), "draft");
  }
  function rows(from, to) {
    const cells = [...document.querySelectorAll(".code .chosen")];
    const lines = source("live").split("\n", 5);
    requireFact(cells.length === to - from + 1 && cells.every((cell, i) =>
      cell.querySelector("button").textContent === String(from + i) &&
      cell.querySelector("code").textContent === lines[from + i - 1]) &&
      !document.querySelector(".code img, .code script") &&
      one(".opened-mode").textContent.includes("实时工作区"), "selection");
  }
  button("QA Files ready");
  button("QA History", async () => {
    await audit.confirm(0, 1);
    requireFact(one(".opened-mode").textContent.includes("历史轮次快照") &&
      one(".code .chosen code").textContent === historyText &&
      one(".compact-file-pill").getAttribute("aria-label") === path, "snapshot");
    draft(0);
  });
  button("QA Source", async () => {
    await audit.confirm(1, 1);
    rows(1, 1);
    draft(1);
  });
  button("QA Shift", () => {
    // UIA InvokePattern 没有修饰键。只对本页唯一可见的原生行号按钮派发标准 Shift+单击事件。
    rows(5, 5);
    const target = one('.code.split button[aria-label="新版第 2 行"]');
    requireFact(!target.disabled && !document.querySelector(".code.split .del button"), "readonly");
    one(".code.split #review-line-1 .del .gutter-num").click();
    target.dispatchEvent(new MouseEvent("click", { view: window, bubbles: true, cancelable: true, shiftKey: true }));
  });
  button("QA Split", async () => {
    await audit.confirm(1, 2);
    rows(2, 5);
    const old = [...document.querySelectorAll(".code.split .del code")].map(cell => cell.textContent);
    const added = [...document.querySelectorAll(".code.split .add code")].map(cell => cell.textContent);
    for (const [lines, side] of [[old, "baseline"], [added, "live"]]) {
      requireFact(lines.length === 3 && lines[0] === side + "-2<img src=x>" &&
        lines[1] === side + "-5" && lines[2].endsWith("界-" + side + "-tail"), "decode");
    }
    draft(1);
  });
  button("QA Locate", async () => {
    await audit.confirm(2, 2);
    rows(2, 5);
    draft(2);
  });
  button("QA Finish", async () => {
    await audit.confirm(2, 2);
    requireFact(!document.querySelector(".code-viewer"), "closed");
    draft(2);
  });
}

if (typeof document !== "undefined") mount();
