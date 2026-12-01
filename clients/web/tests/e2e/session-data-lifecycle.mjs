// SDL-015 双无痕 Edge 原生 CDP 端到端验收驱动：零 Playwright 依赖，直接驱动内置生产 Web 界面完成受控删除全闭环。
import assert from "node:assert/strict";
import crypto from "node:crypto";
import { once } from "node:events";
import fs from "node:fs";
import path from "node:path";
import { spawn } from "node:child_process";
import { setTimeout as delay } from "node:timers/promises";

const DEFAULT_EDGE =
  "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe";

function parseConfigPath(argv) {
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === "--config" && i + 1 < argv.length) {
      return argv[i + 1];
    }
  }
  throw new Error("Missing --config <path>");
}

function computeSpkiPin(certPath) {
  const cert = new crypto.X509Certificate(fs.readFileSync(certPath));
  const der = cert.publicKey.export({ type: "spki", format: "der" });
  return crypto.createHash("sha256").update(der).digest("base64");
}

function writeJson(filePath, value) {
  fs.mkdirSync(path.dirname(filePath), { recursive: true });
  fs.writeFileSync(filePath, JSON.stringify(value, null, 2) + "\n", "utf8");
}

async function waitForFileJson(filePath, timeoutMs = 45_000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (fs.existsSync(filePath)) {
      return JSON.parse(fs.readFileSync(filePath, "utf8"));
    }
    await delay(40);
  }
  throw new Error(`Timed out waiting for file: ${filePath}`);
}

function isTransientCdpError(error) {
  const msg = String(error?.cdpMessage ?? error?.message ?? "");
  return /Execution context was destroyed|Cannot find context with specified id|Inspected target navigated or closed/i.test(
    msg,
  );
}

/** 启动独立无痕 Edge 并建立原生 WebSocket CDP 会话。 */
async function launchEdgeCdp(name, origin, pin, profileDir) {
  fs.mkdirSync(profileDir, { recursive: true });
  const edgeExe = process.env.SDL_E2E_EDGE || DEFAULT_EDGE;
  assert.ok(fs.existsSync(edgeExe), `msedge.exe not found at ${edgeExe}`);

  const proc = spawn(
    edgeExe,
    [
      "--headless=new",
      "--disable-gpu",
      "--no-first-run",
      "--disable-background-networking",
      "--inprivate",
      "--remote-debugging-port=0",
      `--user-data-dir=${profileDir}`,
      `--ignore-certificate-errors-spki-list=${pin}`,
      origin,
    ],
    { stdio: "ignore", windowsHide: true },
  );

  const portFile = path.join(profileDir, "DevToolsActivePort");
  let debugPort = null;
  const startDeadline = Date.now() + 30_000;
  while (Date.now() < startDeadline) {
    if (proc.exitCode !== null) {
      throw new Error(`Edge (${name}) exited prematurely with code ${proc.exitCode}`);
    }
    if (fs.existsSync(portFile)) {
      const firstLine = fs.readFileSync(portFile, "utf8").split(/\r?\n/)[0]?.trim();
      if (firstLine && /^\d+$/.test(firstLine)) {
        debugPort = Number(firstLine);
        break;
      }
    }
    await delay(50);
  }
  assert.ok(debugPort !== null, `Timed out waiting DevToolsActivePort for ${name}`);

  let pageTarget = null;
  while (Date.now() < startDeadline) {
    try {
      const res = await fetch(`http://127.0.0.1:${debugPort}/json/list`);
      const targets = await res.json();
      pageTarget = targets.find(
        (t) => t.type === "page" && typeof t.url === "string" && t.url.startsWith(origin),
      );
      if (pageTarget?.webSocketDebuggerUrl) break;
    } catch {
      // 重试 DevTools 端点
    }
    await delay(60);
  }
  assert.ok(pageTarget?.webSocketDebuggerUrl, `No page target found for ${name}`);

  const ws = new WebSocket(pageTarget.webSocketDebuggerUrl);
  await once(ws, "open");
  let nextId = 0;
  const pending = new Map();
  const pageErrors = [];
  const consoleErrors = [];

  ws.addEventListener("message", ({ data }) => {
    const msg = JSON.parse(String(data));
    if (msg.method === "Runtime.exceptionThrown") {
      pageErrors.push(
        msg.params?.exceptionDetails?.exception?.description ??
          msg.params?.exceptionDetails?.text ??
          "Runtime.exceptionThrown",
      );
    } else if (
      msg.method === "Runtime.consoleAPICalled" &&
      msg.params?.type === "error"
    ) {
      consoleErrors.push(
        (msg.params.args ?? []).map((a) => a.value ?? a.description ?? "").join(" "),
      );
    } else if (
      msg.method === "Log.entryAdded" &&
      msg.params?.entry?.level === "error" &&
      !String(msg.params?.entry?.url ?? "").endsWith("/favicon.ico")
    ) {
      consoleErrors.push(msg.params.entry.text ?? "Log.entryAdded error");
    }
    if (msg.id && pending.has(msg.id)) {
      pending.get(msg.id)(msg);
      pending.delete(msg.id);
    }
  });

  async function cdp(method, params = {}, timeoutMs = 15_000) {
    const id = (nextId += 1);
    const wait = new Promise((resolve) => pending.set(id, resolve));
    try {
      ws.send(JSON.stringify({ id, method, params }));
      const reply = await Promise.race([
        wait,
        delay(timeoutMs, null, { ref: false }),
      ]);
      if (!reply) throw new Error(`CDP ${method} timeout (${name})`);
      if (reply.error) {
        const err = new Error(`CDP ${method} error: ${reply.error.message}`);
        err.cdpMessage = reply.error.message;
        throw err;
      }
      return reply.result;
    } finally {
      pending.delete(id);
    }
  }

  await cdp("Runtime.enable");
  await cdp("Log.enable");

  async function evaluate(expression) {
    const res = await cdp("Runtime.evaluate", {
      expression,
      returnByValue: true,
      awaitPromise: true,
    });
    if (res.exceptionDetails) {
      throw new Error(
        `Browser eval failed (${name}): ${
          res.exceptionDetails.exception?.description ?? res.exceptionDetails.text
        }`,
      );
    }
    return res.result?.value;
  }

  async function until(label, fn, timeoutMs = 45_000) {
    const deadline = Date.now() + timeoutMs;
    while (Date.now() < deadline) {
      try {
        const val = await fn();
        if (val) return val;
      } catch (err) {
        if (!isTransientCdpError(err)) throw err;
      }
      await delay(80);
    }
    throw new Error(`Timed out waiting for [${label}] on ${name}`);
  }

  async function setValue(selector, value) {
    return until(`set ${selector}`, () =>
      evaluate(`(() => {
        const el = document.querySelector(${JSON.stringify(selector)});
        if (!el || el.disabled) return false;
        el.value = ${JSON.stringify(value)};
        el.dispatchEvent(new Event(el.tagName === "SELECT" ? "change" : "input", { bubbles: true }));
        if (el.tagName === "SELECT") el.dispatchEvent(new Event("change", { bubbles: true }));
        return el.value === ${JSON.stringify(value)};
      })()`),
    );
  }

  async function setChecked(selector, checked) {
    return until(`check ${selector}=${checked}`, () =>
      evaluate(`(() => {
        const el = document.querySelector(${JSON.stringify(selector)});
        if (!el || el.disabled) return false;
        el.checked = ${Boolean(checked)};
        el.dispatchEvent(new Event("change", { bubbles: true }));
        return true;
      })()`),
    );
  }

  async function clickSelector(selector) {
    return until(`click ${selector}`, () =>
      evaluate(`(() => {
        const el = document.querySelector(${JSON.stringify(selector)});
        if (!el || el.disabled) return false;
        el.click();
        return true;
      })()`),
    );
  }

  async function clickButton(text, rootSelector = "body") {
    return until(`click button "${text}"`, () =>
      evaluate(`(() => {
        const root = document.querySelector(${JSON.stringify(rootSelector)});
        if (!root) return false;
        const btn = [...root.querySelectorAll("button")].find(
          (b) => b.textContent.trim() === ${JSON.stringify(text)} && !b.disabled && b.offsetParent !== null
        );
        if (!btn) return false;
        btn.click();
        return true;
      })()`),
    );
  }

  async function close() {
    try {
      ws.close();
    } catch {
      // 忽略关闭错误
    }
    if (proc.exitCode === null) {
      proc.kill();
      await Promise.race([once(proc, "exit"), delay(3_000)]);
    }
  }

  return {
    name,
    evaluate,
    until,
    setValue,
    setChecked,
    clickSelector,
    clickButton,
    reload: async () => {
      await cdp("Page.reload");
    },
    pageErrors,
    consoleErrors,
    close,
  };
}

/** 确认当前目标已归本设备持控（已自动持控时跳过，未持控时点击接管）。 */
async function ensureControlled(browser) {
  const state = await browser.until("session control banner ready", () =>
    browser.evaluate(`(() => {
      const el = document.querySelector(".session-control-banner");
      return el?.dataset.controlState || null;
    })()`),
  );
  if (state !== "self") {
    await browser.clickSelector('.session-control-banner button[data-control-action="takeover"]');
    await browser.until("session controlled by self", () =>
      browser.evaluate(`document.querySelector(".session-control-banner")?.dataset.controlState === "self" || document.body.textContent.includes("当前由本设备接管")`),
    );
  }
}

async function pairClient(browser, pairingFile, displayName, doneFile) {
  const { code } = await waitForFileJson(pairingFile);
  await browser.setValue("#pairing-code", code);
  await browser.setValue("#display-name", displayName);
  await browser.clickButton("认领这台浏览器");
  await browser.until("workbench paired", () =>
    browser.evaluate(`Boolean(document.querySelector("#session-target-id"))`),
  );
  if (doneFile) {
    writeJson(doneFile, { paired: true, displayName });
  }
}

async function createAndBindTarget(browser) {
  const prevOp = await browser.evaluate(`(() => {
    const blocks = [...document.querySelectorAll('.detail-block')];
    return blocks.find((b) => b.querySelector('.detail-label')?.textContent?.trim() === '来源操作')?.querySelector('code')?.textContent?.trim() || null;
  })()`);
  await browser.clickButton("登记新建", 'section[data-panel="source-session"]');
  if (prevOp) {
    await browser.until("new source operation registered", () =>
      browser.evaluate(`(() => {
        const blocks = [...document.querySelectorAll('.detail-block')];
        const op = blocks.find((b) => b.querySelector('.detail-label')?.textContent?.trim() === '来源操作')?.querySelector('code')?.textContent?.trim() || null;
        return Boolean(op && op !== ${JSON.stringify(prevOp)});
      })()`),
    );
  }
  await browser.clickButton("执行操作", 'section[data-panel="source-session"]');
  await browser.clickButton("读取结果", 'section[data-panel="source-session"]');
  const nativeSessionId = await browser.until("created nativeSessionId", () =>
    browser.evaluate(`(() => {
      const blocks = [...document.querySelectorAll('.detail-block')];
      const hit = blocks.find((b) => b.querySelector('.detail-label')?.textContent?.trim() === '已创建原生会话 ID');
      return hit?.querySelector('code')?.textContent?.trim() || null;
    })()`),
  );
  await browser.setValue("#catalog-target-native-id", nativeSessionId);
  await browser.clickButton("登记并绑定 Target");
  const targetId = await browser.until(`target card for ${nativeSessionId}`, () =>
    browser.evaluate(`(() => {
      const card = [...document.querySelectorAll('.device-card')].find((c) => c.textContent.includes(${JSON.stringify(nativeSessionId)}));
      if (!card) return null;
      const tid = [...card.querySelectorAll('.detail-block')]
        .find((b) => b.querySelector('.detail-label')?.textContent?.trim() === 'Target ID')
        ?.querySelector('code')?.textContent?.trim() ?? '';
      return tid.length === 22 ? tid : null;
    })()`),
  );
  await browser.until(`load queue for ${targetId}`, () =>
    browser.evaluate(`(() => {
      const card = [...document.querySelectorAll('.device-card')].find((c) => c.textContent.includes(${JSON.stringify(nativeSessionId)}));
      const btn = card ? [...card.querySelectorAll('button')].find((b) => b.textContent.trim() === '载入队列' && !b.disabled) : null;
      if (!btn) return false;
      btn.click();
      return true;
    })()`),
  );
  await browser.until("active session target matched", () =>
    browser.evaluate(`document.querySelector("#session-target-id")?.value === ${JSON.stringify(targetId)}`),
  );
  return { targetId, nativeSessionId };
}

async function main() {
  const cfgPath = parseConfigPath(process.argv.slice(2));
  const cfg = JSON.parse(fs.readFileSync(cfgPath, "utf8"));
  const pin = computeSpkiPin(cfg.certPath);
  const peerCfgPath = path.join(cfg.peerStateDir, "peer-config.json");
  const promptHoldFile = path.join(cfg.workDir, "prompt-hold.lock");
  const scopeChangedOnceFile = path.join(cfg.workDir, "scope-changed-once.flag");

  writeJson(peerCfgPath, {
    deleteMode: "verified_fixed_scope",
    initialChildren: [],
    replayTexts: [],
  });

  const browserA = await launchEdgeCdp(
    "Client-A",
    cfg.origin,
    pin,
    path.join(cfg.workDir, "edge-profile-a"),
  );
  const browserB = await launchEdgeCdp(
    "Client-B",
    cfg.origin,
    pin,
    path.join(cfg.workDir, "edge-profile-b"),
  );

  try {
    await pairClient(
      browserA,
      path.join(cfg.workDir, "pairing-a.json"),
      "SDL-015 Client A",
      path.join(cfg.workDir, "pair-a-done.json"),
    );
    await pairClient(
      browserB,
      path.join(cfg.workDir, "pairing-b.json"),
      "SDL-015 Client B",
      null,
    );

    // 登记工作目录与安装受控 V2 Peer（VerifiedFixedScope）
    await browserA.setValue("#catalog-workspace-path", cfg.workspaceDir);
    await browserA.clickButton("登记工作目录");
    await browserA.clickButton("填入 Target / Source 表单");

    await browserA.setValue("#catalog-harness-name", "SDL-015 Controlled V2");
    await browserA.setValue("#catalog-source-name", "SDL-015 Source");
    await browserA.setValue("#catalog-launch-executable", process.execPath);
    await browserA.setValue(
      "#catalog-launch-args",
      `${cfg.peerScript}\n--state-dir\n${cfg.peerStateDir}`,
    );
    await browserA.setValue("#catalog-recipe-wire", "2");
    await browserA.clickButton("上传并安装 Harness");
    await browserA.clickButton("填入 Harness/Profile");

    // Step (1): Client A 创建并持控 S1；Client B 仅只读保护不可删除，强行触发被服务端拒绝
    const s1 = await createAndBindTarget(browserA);
    await ensureControlled(browserA);
    await browserA.until("A took control of S1", () =>
      browserA.evaluate(`document.body.textContent.includes("当前由本设备接管")`),
    );

    await browserB.setValue("#session-target-id", s1.targetId);
    await browserB.clickButton("读取会话队列");
    await browserB.clickSelector('[data-action="delete-preview"]');
    const bPreviewProtected = await browserB.until("B sees other-controller block", () =>
      browserB.evaluate(`(() => {
        const panel = document.querySelector('section[data-panel="session-delete"]');
        if (!panel) return false;
        const execBtn = panel.querySelector('[data-action="delete-execute"]');
        const cb = panel.querySelector('[data-action="delete-confirm-checkbox"]');
        return panel.textContent.includes("当前会话由其他设备持控（只读保护）")
          && Boolean(execBtn?.disabled)
          && Boolean(cb?.disabled);
      })()`),
    );
    assert.equal(bPreviewProtected, true);

    // Step (1b): Client B 直接解锁前端属性发送，确认后端强拒绝 session_not_controlled 且无 console/pageerror
    await browserB.evaluate(`(() => {
      const panel = document.querySelector('section[data-panel="session-delete"]');
      const cb = panel.querySelector('[data-action="delete-confirm-checkbox"]');
      const btn = panel.querySelector('[data-action="delete-execute"]');
      cb.disabled = false;
      cb.checked = true;
      cb.dispatchEvent(new Event("change", { bubbles: true }));
    })()`);
    await browserB.evaluate(`(() => {
      const btn = document.querySelector('[data-action="delete-execute"]');
      btn.disabled = false;
      btn.click();
    })()`);
    const bServerRejected = await browserB.until("B sees server session_not_controlled", () =>
      browserB.evaluate(`(() => {
        const err = document.querySelector('section[data-panel="session-delete"] .status.error')?.textContent ?? "";
        return err.includes("未持有该会话控制权") || err.includes("其他设备接管");
      })()`),
    );
    assert.equal(bServerRejected, true);

    // Step (2): 含级联子会话父会话 P；外部新增子变更触发 delete_scope_changed -> 重预览确认
    writeJson(peerCfgPath, {
      deleteMode: "verified_fixed_scope",
      initialChildren: ["child-1"],
      emitChildOnPrompt: "child-1",
      childSecretToken: cfg.secretToken,
      scopeChangedOnceFile,
    });
    const p = await createAndBindTarget(browserA);
    await ensureControlled(browserA);
    await browserA.clickButton("打开共享视图");
    await browserA.until("P shared view opened", () =>
      browserA.evaluate(`Boolean(document.querySelector('section[aria-label="共享会话视图"]'))`),
    );
    await browserA.setValue("#session-input-body", cfg.secretToken);
    await browserA.clickButton("上传并提交");
    await browserA.until("P secret prompt dispatched to peer", () => {
      const logPath = path.join(cfg.peerStateDir, "peer-events.ndjson");
      return fs.existsSync(logPath) && fs.readFileSync(logPath, "utf8").includes(cfg.secretToken);
    });
    await browserA.until("P transcript reply visible", () =>
      browserA.evaluate(`document.querySelector('section[aria-label="共享会话视图"]')?.textContent?.includes(${JSON.stringify(`reply:${cfg.secretToken}`)})`),
    );

    await browserA.clickSelector('[data-action="delete-preview"]');
    await browserA.until("P preview shows 2 scope targets", () =>
      browserA.evaluate(`(() => {
        const panel = document.querySelector('section[data-panel="session-delete"]');
        return Boolean(panel?.textContent?.includes("级联删除警示"));
      })()`),
    );
    fs.writeFileSync(scopeChangedOnceFile, "trigger", "utf8");
    await browserA.setChecked('[data-action="delete-confirm-checkbox"]', true);
    await browserA.clickSelector('[data-action="delete-execute"]');
    const scopeChangedCaught = await browserA.until("delete_scope_changed surfaced", () =>
      browserA.evaluate(`(() => {
        const err = document.querySelector('section[data-panel="session-delete"] .status.error')?.textContent ?? "";
        return err.includes("删除范围已发生变化") || err.includes("重新预览");
      })()`),
    );
    assert.equal(scopeChangedCaught, true);

    // 重新预览并确认完成 P 删除，释放容量并清除 Step (2) 中包含的敏感标记
    await browserA.clickSelector('[data-action="delete-preview"]');
    await browserA.until("P re-preview ready", () =>
      browserA.evaluate(`(() => {
        const cb = document.querySelector('[data-action="delete-confirm-checkbox"]');
        return Boolean(cb && !cb.disabled);
      })()`),
    );
    await browserA.setChecked('[data-action="delete-confirm-checkbox"]', true);
    await browserA.clickSelector('[data-action="delete-execute"]');
    await browserA.until("P deleted after reconfirm", () =>
      browserA.evaluate(`(() => {
        const txt = document.querySelector('section[data-panel="session-delete"]')?.textContent ?? "";
        return txt.includes("native_confirmed") && txt.includes("completed");
      })()`),
    );

    // Step (3a): 活跃阻塞会话 P2 + closeError=true -> delete_failed_before_dispatch（采用非敏感正文）
    writeJson(peerCfgPath, {
      deleteMode: "verified_fixed_scope",
      initialChildren: [],
      closeError: true,
    });
    const p2 = await createAndBindTarget(browserA);
    await ensureControlled(browserA);

    fs.writeFileSync(promptHoldFile, "hold", "utf8");
    writeJson(peerCfgPath, {
      deleteMode: "verified_fixed_scope",
      initialChildren: [],
      closeError: true,
      promptHoldFile,
    });
    await browserA.setValue("#session-input-body", "hold-turn-release-fail");
    await browserA.clickButton("上传并提交");
    await browserA.until("peer running prompt on hold", () => {
      const logPath = path.join(cfg.peerStateDir, "peer-events.ndjson");
      if (!fs.existsSync(logPath)) return false;
      const lines = fs.readFileSync(logPath, "utf8");
      return lines.includes("hold-turn-release-fail");
    });

    await browserA.clickSelector('[data-action="delete-preview"]');
    await browserA.until("P2 delete preview ready", () =>
      browserA.evaluate(`Boolean(document.querySelector('[data-delete-preview="' + ${JSON.stringify(p2.targetId)} + '"]')) && !document.querySelector('[data-action="delete-confirm-checkbox"]')?.disabled`),
    );
    await browserA.setChecked('[data-action="delete-confirm-checkbox"]', true);
    await browserA.clickSelector('[data-action="delete-execute"]');
    const failedBeforeDispatch = await browserA.until("closeError triggers failed_before_dispatch", () =>
      browserA.evaluate(`(() => {
        const err = document.querySelector('section[data-panel="session-delete"] .status.error')?.textContent ?? "";
        return err.includes("未能完成资源释放") || err.includes("尚未执行删除");
      })()`),
    );
    assert.equal(failedBeforeDispatch, true);

    // 放行 promptHold 并取消 closeError -> 在干净会话 P3 上完成含子会话删除、视图清空与最小审计验证
    fs.rmSync(promptHoldFile, { force: true });
    writeJson(peerCfgPath, {
      deleteMode: "verified_fixed_scope",
      initialChildren: ["child-1"],
      emitChildOnPrompt: "child-1",
      childSecretToken: cfg.secretToken,
      closeError: false,
    });
    const p3 = await createAndBindTarget(browserA);
    await ensureControlled(browserA);
    await browserA.clickButton("打开共享视图");
    await browserA.until("P3 shared view opened", () =>
      browserA.evaluate(`Boolean(document.querySelector('section[aria-label="共享会话视图"]'))`),
    );
    await browserA.setValue("#session-input-body", cfg.secretToken);
    await browserA.clickButton("上传并提交");
    await browserA.until("P3 secret transcript visible", () =>
      browserA.evaluate(`document.querySelector('section[aria-label="共享会话视图"]')?.textContent?.includes(${JSON.stringify(`reply:${cfg.secretToken}`)})`),
    );

    await browserA.clickSelector('[data-action="delete-preview"]');
    await browserA.until("P3 clean preview ready", () =>
      browserA.evaluate(`Boolean(document.querySelector('[data-delete-preview="' + ${JSON.stringify(p3.targetId)} + '"]')) && !document.querySelector('[data-action="delete-confirm-checkbox"]')?.disabled`),
    );
    await browserA.setChecked('[data-action="delete-confirm-checkbox"]', true);
    await browserA.clickSelector('[data-action="delete-execute"]');
    const deleteConfirmed = await browserA.until("delete confirmed and purged", () =>
      browserA.evaluate(`(() => {
        const sec = document.querySelector('section[data-panel="session-delete"]');
        const opBox = sec?.querySelector('[data-delete-operation]');
        const txt = opBox?.textContent ?? "";
        return Boolean(opBox) && txt.includes("native_confirmed") && txt.includes("completed");
      })()`),
    );
    assert.equal(deleteConfirmed, true);

    const viewClearedAfterDelete = await browserA.until("live view cleared after delete", () =>
      browserA.evaluate(
        `!(document.querySelector('section[aria-label="共享会话视图"]')?.textContent ?? "").includes(${JSON.stringify(cfg.secretToken)})`,
      ),
    );
    assert.equal(viewClearedAfterDelete, true);

    // 查询无正文最小审计
    await browserA.clickSelector('[data-action="delete-audit-list"]');
    const auditClean = await browserA.until("audit list rendered without transcript body", () =>
      browserA.evaluate(`(() => {
        const box = document.querySelector('[data-panel="session-delete-audits"]');
        return Boolean(box)
          && box.textContent.includes("native_confirmed")
          && !box.textContent.includes(${JSON.stringify(cfg.secretToken)});
      })()`),
    );
    assert.equal(auditClean, true);

    // 刷新 Client A 建立全新管理 WSS 连接（重开单连接 60s/120 条命令窗口，不放宽节点安全限流）
    await browserA.reload();
    await browserA.until("reloaded workbench authenticated", () =>
      browserA.evaluate(`Boolean(document.querySelector("#source-manual-native-id"))`),
    );
    await browserA.clickButton("填入 Target / Source 表单");
    await browserA.clickButton("填入 Harness/Profile");

    // Step (4): 纳管 ext-sdl015-gone -> 释放后外部删除 -> 显式刷新清除快照 -> 运行生命周期维护
    const goneNativeId = "ext-sdl015-gone";
    writeJson(peerCfgPath, {
      deleteMode: "verified_fixed_scope",
      initialChildren: [],
      replayTextsBySession: {
        [goneNativeId]: [cfg.goneSecretToken],
      },
      deletedSessionIds: [],
    });
    await browserA.setValue("#source-manual-native-id", goneNativeId);
    await browserA.setChecked("#source-import-take-control", true);
    await browserA.clickSelector("#source-import-manual-btn");
    const goneTargetId = await browserA.until("ext-sdl015-gone imported", () =>
      browserA.evaluate(`(() => {
        const card = document.querySelector('[data-panel="native-import-result"]');
        if (!card || !card.textContent.includes(${JSON.stringify(goneNativeId)})) return null;
        const val = [...card.querySelectorAll('.detail-row')]
          .find((r) => r.querySelector('.detail-label')?.textContent?.trim() === 'Target ID')
          ?.querySelector('.detail-value')?.textContent?.trim() ?? '';
        return val.length === 22 ? val : null;
      })()`),
    );
    await browserA.clickSelector('[data-import-action="open-target"]');
    await browserA.until("gone snapshot cached", () =>
      browserA.evaluate(`document.querySelector('section[aria-label="共享会话视图"]')?.textContent?.includes(${JSON.stringify(cfg.goneSecretToken)})`),
    );

    // 释放原生槽位并关闭当前共享视图，进入冷启动路径
    await browserA.clickButton("关闭共享视图");
    await browserA.setValue("#native-release-target", goneTargetId);
    await browserA.clickButton("登记释放");
    await browserA.clickButton("执行原生释放");
    await browserA.until("gone target released", () =>
      browserA.evaluate(`document.body.textContent.includes("released")`),
    );

    // 外部删除 ext-sdl015-gone 后冷打开保留，显式重试同步返回 native_session_not_found 并擦除缓存
    writeJson(peerCfgPath, {
      deleteMode: "verified_fixed_scope",
      initialChildren: [],
      deletedSessionIds: [goneNativeId],
    });
    await browserA.clickButton("打开共享视图");
    await browserA.until("cold snapshot preserved on first_open", () =>
      browserA.evaluate(`document.querySelector('section[aria-label="共享会话视图"]')?.textContent?.includes(${JSON.stringify(cfg.goneSecretToken)})`),
    );
    await browserA.clickButton("重试同步");
    let explicitNotFound = false;
    try {
      explicitNotFound = await browserA.until("explicit_refresh cleared deleted snapshot", () =>
        browserA.evaluate(`(() => {
          const cacheTxt = document.querySelector('section[aria-label="共享会话视图"]')?.textContent ?? "";
          const bodyTxt = document.body.textContent ?? "";
          return !cacheTxt.includes(${JSON.stringify(cfg.goneSecretToken)})
            && (bodyTxt.includes("已不存在") || bodyTxt.includes("native_session_not_found"));
        })()`),
      );
    } catch (waitErr) {
      const diag = await browserA.evaluate(`(() => ({
        sharedView: (document.querySelector('section[aria-label="共享会话视图"]')?.textContent ?? "").slice(0, 300),
        statusLines: [...document.querySelectorAll('.status-error, .status-line')].map((e) => e.textContent),
        bannerDataset: { ...(document.querySelector('.transcript-cache-banner')?.dataset ?? {}) },
      }))()`).catch((e) => ({ evalErr: String(e) }));
      const peerLogPath = path.join(cfg.peerStateDir, "peer-events.ndjson");
      const peerTail = fs.existsSync(peerLogPath)
        ? fs.readFileSync(peerLogPath, "utf8").trim().split(/\r?\n/).slice(-10).map((line) => {
            try {
              const evt = JSON.parse(line);
              return { method: evt.method, id: evt.id, error: evt.error };
            } catch {
              return { rawLen: line.length };
            }
          })
        : [];
      throw new Error(
        `${waitErr.message}; diag=${JSON.stringify({
          ...diag,
          pageErrors: browserA.pageErrors,
          consoleErrors: browserA.consoleErrors,
          peerTail,
        })}`,
      );
    }
    assert.equal(explicitNotFound, true);

    await browserA.clickSelector('[data-action="lifecycle-maintenance-run"]');
    const maintDone = await browserA.until("lifecycle maintenance summary shown", () =>
      browserA.evaluate(`Boolean(document.querySelector('[data-panel="lifecycle-maintenance-summary"]'))`),
    );
    assert.equal(maintDone, true);

    assert.deepEqual(browserA.pageErrors, [], `Client A pageErrors: ${browserA.pageErrors.join("; ")}`);
    assert.deepEqual(browserB.pageErrors, [], `Client B pageErrors: ${browserB.pageErrors.join("; ")}`);
    assert.deepEqual(browserA.consoleErrors, [], `Client A consoleErrors: ${browserA.consoleErrors.join("; ")}`);
    assert.deepEqual(browserB.consoleErrors, [], `Client B consoleErrors: ${browserB.consoleErrors.join("; ")}`);

    writeJson(cfg.evidenceOut, {
      step1ControlProtection: bPreviewProtected && bServerRejected,
      step2ScopeChangedReconfirmed: scopeChangedCaught,
      step3ReleaseFailureThenConfirmed: failedBeforeDispatch && deleteConfirmed,
      step3LiveViewCleared: viewClearedAfterDelete,
      step3MinimalAuditNoBody: auditClean,
      step4ExplicitRefreshNotFound: explicitNotFound,
      step4MaintenanceRan: maintDone,
      s1TargetId: s1.targetId,
      pTargetId: p.targetId,
      p2TargetId: p2.targetId,
      p3TargetId: p3.targetId,
      goneTargetId,
      clientAPageErrors: browserA.pageErrors.length,
      clientBPageErrors: browserB.pageErrors.length,
      clientAConsoleErrors: browserA.consoleErrors.length,
      clientBConsoleErrors: browserB.consoleErrors.length,
    });
  } finally {
    fs.rmSync(promptHoldFile, { force: true });
    fs.rmSync(scopeChangedOnceFile, { force: true });
    await Promise.all([browserA.close(), browserB.close()]);
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
