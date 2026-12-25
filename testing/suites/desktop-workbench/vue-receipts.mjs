// IMB-014 / IVW-003。仅由独立观察构建加载。只包装原有监听，不自行发送命令或设置业务状态。
// 控制器只收到计数和单向摘要。正文、路径和原始标识不写日志、文件或浏览器存储。
const queries = new Set(["session_list", "session_history_page", "session_subagents_list", "harness_config_list"]);
const mutations = new Set(["session_create", "session_prompt", "session_config_update", "session_rename"]);
const uuid = /^[\da-f]{8}-[\da-f]{4}-4[\da-f]{3}-[89ab][\da-f]{3}-[\da-f]{12}$/;
const fields = value => Object.keys(value).sort().join(",");
function check(fact, code) { if (!fact) throw new Error("receipt-" + code); }
async function digest(value) {
  const bytes = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(value));
  return Array.from(new Uint8Array(bytes), n => n.toString(16).padStart(2, "0")).join("");
}

export function receiptAudit(marker, afterRender) {
  const pending = new Map(), seen = new Set(), records = [], writes = [];
  let node, session, generation, lane, held, beta, latest, stream, finalName;
  let initial = 0, released = 0, unavailable = 0, dropped = 0, disconnected = false;
  let fault = "", sealed = false;
  function guard(fn) {
    try { return fn(); }
    catch (error) {
      fault ||= /^receipt-[a-z]+$/.test(error?.message) ? error.message : "receipt-unexpected";
      marker(fault);
    }
  }
  function bootstrap(welcome) {
    check(!node && welcome?.connected && welcome.nodeId && welcome.grantedScope === "local_owner", "owner");
    node = welcome.nodeId;
  }
  function request(frame) {
    if (frame.type !== "command") return;
    const { action, payload } = frame.command;
    const key = frame.requestId;
    const first = action === "session_list" && key.endsWith("-list");
    const seed = first ? key.slice(0, -5) : key;
    check(node && !disconnected && !sealed && uuid.test(seed) && !seen.has(seed), "uuid");
    if (first) check(++initial === 1, "startup");
    seen.add(seed);
    check(queries.has(action) || mutations.has(action), "action");
    const record = { action, key, seed };
    if (action === "session_create") {
      check(!lane && ["IM14A", "IM14P"].includes(payload.title) && payload.harnessId === "codex", "create");
      lane = payload.title === "IM14A" ? "left" : "right";
      check(payload.model === "gpt-5.4-mini" || (lane === "right" && !payload.model), "model");
    } else if (action === "session_rename") {
      check(payload.sessionId && fields(payload) === "sessionId,title", "rename");
      const allowed = lane === "left" ? ["IM14B"] : ["IM14C1", "IM14C2", "IM14U", "IM14D", "IM14F"];
      check(allowed.includes(payload.title) && (payload.title.startsWith("IM14C") ?
        payload.sessionId !== session : payload.sessionId === session), "target");
      record.rename = payload.title;
    } else if (action === "session_prompt") {
      check(session && payload.sessionId === session && payload.text === "IM14Turn" &&
        payload.attachmentBlobIds.length === 0, "prompt");
    } else if (action === "session_config_update") {
      check(session && payload.sessionId === session && fields(payload) === "model,sessionId" &&
        payload.model === "codex-b03-preview", "config");
    }
    if (mutations.has(action)) {
      record.target = payload.sessionId;
      writes.push(record.rename ?? action);
    }
    records.push(record);
    pending.set(key, record);
  }
  function summary(frame) {
    if (lane !== "left" || !session || frame.state?.topic !== "sessions_summary") return;
    const own = frame.state.snapshot.filter(row => row.sessionId === session);
    if (!own.length) return;
    const [row] = own;
    check(own.length === 1 && row.generation === generation && Number.isSafeInteger(frame.revision), "summary");
    if (row.title === "IM14B") {
      check(!finalName && frame.subscriptionId && (!stream || stream === frame.subscriptionId), "beta");
      stream = frame.subscriptionId;
      beta = frame.revision;
    }
    if (["IM14C1", "IM14C2"].includes(row.title)) {
      check(stream && frame.subscriptionId === stream && frame.revision > beta &&
        (!finalName || finalName === row.title), "revision");
      finalName = row.title;
      latest = frame.revision;
    }
    if (finalName) check(row.title === finalName, "rollback");
  }
  function advance() {
    if (!held || beta === undefined) return;
    if (!finalName) { marker("held"); return; }
    const original = held;
    held = null;
    // 先让正式订阅回调和 Vue 渲染丙，再交还原封不动的乙成功帧。
    afterRender(finalName, () => guard(() => {
      check(!disconnected && latest > beta && ++released === 1, "release");
      original();
    }));
  }
  function receive(frame, deliver) {
    if (frame.type === "goodbye") disconnected = true;
    if (frame.type === "watch_update") {
      summary(frame);
      deliver(frame);
      advance();
      return;
    }
    if (frame.type !== "command_result") { deliver(frame); return; }
    const record = pending.get(frame.requestId);
    const result = frame.outcome?.response;
    check(record && frame.outcome.status === "ok" && result?.action === record.action, "reply");
    pending.delete(frame.requestId);
    const { data } = result;
    if (record.action === "session_create") {
      check(!session && data.sessionId && data.generation && fields(data) === "generation,sessionId", "created");
      session = record.target = data.sessionId;
      generation = data.generation;
    } else if (mutations.has(record.action)) {
      check(data.sessionId === record.target && (record.action === "session_prompt" ?
        !!data.runId : fields(data) === "sessionId"), "ack");
    }
    switch (record.rename) {
      case "IM14B":
        check(!held && !released && !finalName, "order");
        held = () => deliver(frame);
        advance();
        return;
      case "IM14U":
        // 专属故障分项。节点真实成功帧已核实，只有应用收到的回执改为结果未知。
        check(++unavailable === 1, "unavailable");
        deliver({ type: "command_result", requestId: frame.requestId,
          outcome: { status: "err", category: "receipt_unavailable", message: "" } });
        return;
      case "IM14D":
        check(unavailable === 1 && ++dropped === 1, "drop");
        marker("dropped");
        return; // 控制器等待此证据后正常停止同一个合成节点，断线事件必须由原生壳产生。
      default: deliver(frame);
    }
  }
  async function proof() {
    check(!fault && node && session && generation && !held && !sealed && !pending.size && initial === 1, "incomplete");
    check(["session_history_page", "harness_config_list", "session_list"].every(action =>
      records.some(item => item.action === action)), "queries");
    const sequence = ["session_create", "session_prompt", "session_config_update"];
    if (lane === "left") {
      check(released === 1 && latest > beta && !unavailable && !dropped, "late");
      sequence.push("IM14B");
    } else {
      check(!released, "peer");
      if (disconnected) {
        check(unavailable === 1 && dropped === 1, "disconnect");
        sequence.push("IM14C1", "IM14U", "IM14D");
      } else {
        check(!unavailable && !dropped, "restart");
        sequence.push("IM14C2", "IM14F");
      }
    }
    check(sequence.join() === writes.join(), "count");
    sealed = true;
    const entries = await Promise.all(records.map(async r => [r.action, await digest(r.key),
      await digest(r.seed), r.target ? await digest(r.target) : "-"].join(" ")));
    const identity = await digest(node);
    check(!fault, "changed");
    return { entries, identity, lane, disconnected, finalName: finalName || "-" };
  }
  return { bootstrap, request, receive, guard, proof, disconnect() { disconnected = true; } };
}

function mount() {
  const panel = document.createElement("aside");
  const ready = document.createElement("button");
  ready.type = "button";
  ready.textContent = "IM14 capture";
  panel.append(ready);
  document.body.append(panel);
  function marker(status) {
    if (!["held", "dropped"].includes(status)) {
      ready.textContent = "IM14 " + status;
      return;
    }
    // Reka 弹窗打开时其余页面不可访问。只添加只读测试进度，不能通过测试面板提交表单。
    const dialog = document.querySelector('[role="dialog"] .ed-form');
    check(dialog && dialog.querySelector('button[type="submit"]:disabled'), "modal");
    if (dialog.querySelector("[data-im14]")) return;
    const label = document.createElement("span");
    label.dataset.im14 = status;
    label.textContent = "IM14 " + status;
    dialog.append(label);
  }
  function afterRender(name, release) {
    function visible() {
      const rows = document.querySelectorAll('.tree-leaf button.row[aria-label="' + name + '"]:disabled');
      if (rows.length !== 1 || rows[0].querySelector(".row-title")?.textContent !== name ||
          !document.querySelector('[data-im14="held"]')) return;
      observer.disconnect();
      release();
    }
    const observer = new MutationObserver(visible);
    observer.observe(document.body, { attributes: true, childList: true, characterData: true, subtree: true });
    visible();
  }
  const audit = receiptAudit(marker, afterRender);
  window.aurigaTestBridge = (invoke, listen) => ({
    invoke(command, payload, options) {
      audit.guard(() => {
        check(command !== "desktop_remote_send_frame" && command !== "desktop_stage_ephemeral_blob", "scope");
        if (command === "desktop_send_frame") audit.request(payload.frame);
      });
      const result = invoke(command, payload, options);
      if (command === "desktop_bootstrap_state")
        result.then(value => audit.guard(() => audit.bootstrap(value)), () => {});
      return result;
    },
    listen(name, callback) {
      return listen(name, event => {
        if (name === "auriga://host-disconnected") audit.disconnect();
        if (name !== "auriga://server-frame") return callback(event);
        let delivered = false;
        const handled = audit.guard(() => {
          audit.receive(event.payload, frame => {
            delivered = true;
            callback(frame === event.payload ? event : { ...event, payload: frame });
          });
          return true;
        });
        if (!handled && !delivered) callback(event);
      });
    },
  });
  ready.addEventListener("click", async () => {
    try {
      const proof = await audit.proof();
      for (const line of proof.entries) {
        const row = document.createElement("button");
        row.type = "button";
        row.setAttribute("aria-label", "IM14 id " + line);
        row.textContent = "·";
        panel.append(row);
      }
      ready.textContent = ["IM14 proof", proof.lane, Number(proof.disconnected),
        proof.finalName, proof.entries.length, proof.identity].join(" ");
    } catch (error) { audit.guard(() => { throw error; }); }
  }, { once: true });
}
if (typeof window !== "undefined") mount();
