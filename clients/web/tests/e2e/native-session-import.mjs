import assert from "node:assert/strict";
import {
  existsSync,
  mkdirSync,
  readFileSync,
  writeFileSync,
} from "node:fs";
import path from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { pathToFileURL } from "node:url";
import { pairClient } from "./paired-workbench.mjs";

const DEFAULT_PLAYWRIGHT =
  "C:/Users/jack/AppData/Local/npm-cache/_npx/e41f203b7505f1fb/node_modules/playwright/index.mjs";
const DEFAULT_EDGE =
  "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe";
const activeHistory = (page) =>
  page.locator('section[aria-label="会话历史"]:not([data-stale="true"])').last();

function parseConfigPath(argv) {
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === "--config" && i + 1 < argv.length) return argv[i + 1];
  }
  if (argv[0] && !argv[0].startsWith("-")) return argv[0];
  throw new Error("Missing --config <path>");
}

async function waitForFile(filePath, timeoutMs = 45_000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (existsSync(filePath)) return JSON.parse(readFileSync(filePath, "utf8"));
    await sleep(40);
  }
  throw new Error(`Timed out waiting for ${filePath}`);
}

async function signalStep(workDir, name) {
  writeFileSync(path.join(workDir, name), "{}", "utf8");
  const ack = path.join(workDir, `${name}.done`);
  const deadline = Date.now() + 180_000;
  while (Date.now() < deadline) {
    if (existsSync(ack)) return JSON.parse(readFileSync(ack, "utf8"));
    await sleep(50);
  }
  throw new Error(`Timed out waiting for ack ${name}.done`);
}

function attachWireObserver(page, events) {
  page.on("websocket", (socket) => {
    const reqs = new Map();
    socket.on("framesent", ({ payload }) => {
      if (typeof payload !== "string") return;
      const msg = JSON.parse(payload);
      if (msg.type !== "command") return;
      reqs.set(msg.requestId, msg.action);
      events.push({ dir: "sent", action: msg.action, payload: msg.payload });
    });
    socket.on("framereceived", ({ payload }) => {
      if (typeof payload !== "string") return;
      const msg = JSON.parse(payload);
      const action = reqs.get(msg.requestId);
      if (!action) return;
      reqs.delete(msg.requestId);
      events.push({
        dir: "recv",
        action,
        ok: msg.ok,
        error: msg.error?.code ?? null,
        result: msg.result ?? null,
      });
    });
  });
}

async function registerWorkspace(page, workspaceDir) {
  await page.locator("#catalog-workspace-path").fill(workspaceDir);
  await page.locator('button:has-text("登记工作目录")').click();
  await page
    .locator('button:has-text("填入 Target / Source 表单")')
    .waitFor({ state: "visible", timeout: 20_000 });
  await page.locator('button:has-text("填入 Target / Source 表单")').click();
}

async function registerHarness(page, opts) {
  await page.locator("#catalog-harness-name").fill(opts.harnessName);
  await page.locator("#catalog-source-name").fill(opts.sourceName);
  await page.locator("#catalog-launch-executable").fill(opts.executable);
  await page.locator("#catalog-launch-args").fill(opts.args);
  await page.locator("#catalog-launch-env").fill(opts.env ?? "");
  await page.locator("#catalog-recipe-wire").selectOption(opts.wire ?? "2");
  await page.locator('button:has-text("上传并安装 Harness")').click();
  const card = page.locator(".device-card", { hasText: opts.harnessName }).first();
  await card.waitFor({ state: "visible", timeout: 20_000 });
  await selectHarnessProfile(page, opts.harnessName);
}

async function selectHarnessProfile(page, harnessName) {
  const card = page.locator(".device-card", { hasText: harnessName }).first();
  if (!(await card.isVisible())) {
    const refreshCatalog = page.locator('button:has-text("刷新目录清单")').first();
    if (await refreshCatalog.isVisible()) {
      await refreshCatalog.click();
    }
  }
  await card.waitFor({ state: "visible", timeout: 20_000 });
  const wsFill = page.locator('button:has-text("填入 Target / Source 表单")').first();
  if (await wsFill.isVisible()) {
    await wsFill.click();
  }
  await card.locator('button:has-text("填入 Harness/Profile")').click();
  await page.waitForFunction(
    () =>
      [
        "#source-id",
        "#source-harness-id",
        "#source-profile-id",
        "#source-profile-revision",
        "#source-workspace-id",
        "#source-launch-path",
      ].every((sel) => {
        const el = document.querySelector(sel);
        return Boolean(el && "value" in el && el.value.length > 0);
      }),
    null,
    { timeout: 20_000 },
  );
}

async function setTakeControl(page, checked) {
  const cb = page.locator("#source-import-take-control");
  await cb.waitFor({ state: "visible", timeout: 20_000 });
  if ((await cb.isChecked()) !== checked) {
    await cb.setChecked(checked);
  }
}

async function importManual(page, nativeSessionId, takeControl) {
  await setTakeControl(page, takeControl);
  await page.locator("#source-manual-native-id").fill(nativeSessionId);
  const btn = page.locator("#source-import-manual-btn");
  await btn.click();
}

async function waitImportCard(page, nativeSessionId) {
  const card = page.locator('[data-panel="native-import-result"]', {
    hasText: nativeSessionId,
  });
  await card.waitFor({ state: "visible", timeout: 30_000 });
  return card;
}

async function readCardDetail(card, label) {
  const value = card.locator(`.detail-row:has(.detail-label:text-is("${label}")) .detail-value`);
  return ((await value.textContent()) ?? "").trim();
}

async function refreshCapacityOccupied(page) {
  const btn = page.locator('button:has-text("刷新会话名额")');
  await btn.waitFor({ state: "visible", timeout: 20_000 });
  await btn.click();
  await page.waitForFunction(
    () => {
      const b = [...document.querySelectorAll("button")].find(
        (x) => x.textContent === "刷新会话名额",
      );
      return Boolean(b && !b.disabled);
    },
    null,
    { timeout: 20_000 },
  );
  const text = await page
    .locator('section.session-composer:has-text("原生会话名额") [role="status"]')
    .textContent();
  const match = /已占用\s+(\d+)\s*\/\s*(\d+)/.exec(text ?? "");
  assert.ok(match, `unexpected capacity text: ${text}`);
  return Number(match[1]);
}

async function releaseNativeTarget(page, targetId) {
  const reset = page.getByRole("button", { name: "登记另一目标", exact: true });
  if (await reset.isVisible()) await reset.click();
  await page.locator("#native-release-target").fill(targetId);
  await page.getByRole("button", { name: "登记释放", exact: true }).click();
  await page.getByRole("button", { name: "执行原生释放", exact: true }).click();
  await page
    .getByRole("button", { name: "重试释放协调", exact: true })
    .waitFor({ state: "visible", timeout: 30_000 });
  await page.getByRole("button", { name: "登记另一目标", exact: true }).click();
}

function updateJson(filePath, patchFn) {
  const cur = existsSync(filePath)
    ? JSON.parse(readFileSync(filePath, "utf8"))
    : {};
  const next = patchFn(cur);
  writeFileSync(filePath, JSON.stringify(next, null, 2), "utf8");
}

function readPeerEvents(stateDir) {
  const file = path.join(stateDir, "peer-events.ndjson");
  if (!existsSync(file)) return [];
  return readFileSync(file, "utf8")
    .split(/\r?\n/)
    .filter(Boolean)
    .map((line) => JSON.parse(line));
}

const configPath = parseConfigPath(process.argv.slice(2));
const cfg = JSON.parse(readFileSync(configPath, "utf8"));
mkdirSync(cfg.workDir, { recursive: true });

let browser;
let contextA;
let contextB;
const wireA = [];
const wireB = [];
const report = {
  caseId: cfg.realCodexMode ? "NSI-015" : "NSI-014",
  status: "failed",
  steps: {},
  pageErrorsA: [],
  pageErrorsB: [],
  consoleErrorsA: [],
  consoleErrorsB: [],
};

try {
  const { chromium } = await import(
    pathToFileURL(cfg.playwrightEntry || DEFAULT_PLAYWRIGHT).href
  );
  browser = await chromium.launch({
    executablePath: cfg.edgeExecutable || DEFAULT_EDGE,
    headless: true,
  });
  contextA = await browser.newContext({
    viewport: { width: 1440, height: 1100 },
    ignoreHTTPSErrors: true,
  });
  const pageA = await contextA.newPage();
  pageA.on("pageerror", (e) => report.pageErrorsA.push(e.message));
  pageA.on("console", (msg) => {
    if (msg.type() !== "error") return;
    const url = msg.location()?.url ?? "";
    if (url.endsWith("/favicon.ico")) return;
    report.consoleErrorsA.push(`${msg.text()} (${url})`);
  });
  attachWireObserver(pageA, wireA);

  const pairA = await waitForFile(path.join(cfg.workDir, "pairing-a.json"));
  await pairClient(pageA, cfg.origin, pairA.code, "NSI Controller A");
  writeFileSync(path.join(cfg.workDir, "pair-a-done.json"), "{}", "utf8");

  if (cfg.realCodexMode) {
    // NSI-015 Real Codex E2E
    await registerWorkspace(pageA, cfg.workspaceDir);
    await registerHarness(pageA, {
      harnessName: "Real Codex NSI V2",
      sourceName: "Real Codex Source",
      executable: process.execPath,
      args: cfg.codexAdapter,
      env: `CODEX_HOME=${cfg.codexHome}\nCODEX_PATH=${cfg.codexPath}\nNO_BROWSER=1\nINITIAL_AGENT_MODE=read-only`,
      wire: "2",
    });

    await importManual(pageA, cfg.initialNativeSessionId, true);
    const firstCard = await waitImportCard(pageA, cfg.initialNativeSessionId);
    const targetId = await readCardDetail(firstCard, "Target ID");
    const initialLoadState = await firstCard.getAttribute("data-load-state");
    const initialAdvisory = await firstCard.getAttribute("data-concurrency-advisory");
    assert.equal(await firstCard.getAttribute("data-control-owner"), "self");

    await firstCard.locator('[data-import-action="open-target"]').click();
    await activeHistory(pageA)
      .getByText("NSI_EXTERNAL_INIT", { exact: false })
      .first()
      .waitFor({ state: "visible", timeout: 45_000 });

    await pageA.locator("#session-input-body").fill(
      "Concatenate NSI, PLATFORM, and TWO with underscores and reply only with the resulting token.",
    );
    await pageA.locator('button:has-text("上传并提交")').click();
    await activeHistory(pageA)
      .getByText("NSI_PLATFORM_TWO", { exact: false })
      .first()
      .waitFor({ state: "visible", timeout: 120_000 });
    report.steps.importedAndContinued = {
      targetId,
      initialLoadState,
      initialAdvisory,
    };

    await releaseNativeTarget(pageA, targetId);
    await signalStep(cfg.workDir, "before-external-resume");

    await importManual(pageA, cfg.initialNativeSessionId, true);
    const resyncCard = await waitImportCard(pageA, cfg.initialNativeSessionId);
    const resyncOutcome = await resyncCard.getAttribute("data-sync-outcome");
    assert.equal(resyncOutcome, "snapshot_resynced");
    await activeHistory(pageA)
      .getByText("NSI_EXTERNAL_THREE", { exact: false })
      .first()
      .waitFor({ state: "visible", timeout: 45_000 });
    report.steps.reimportedResynced = {
      resyncOutcome,
      historyGap: await resyncCard.getAttribute("data-history-gap"),
    };
    assert.equal(report.pageErrorsA.length, 0);
    assert.equal(report.consoleErrorsA.length, 0);
    report.status = "passed";
  } else {
    // NSI-014 Controlled Dual-Browser E2E
    contextB = await browser.newContext({
      viewport: { width: 1440, height: 1100 },
      ignoreHTTPSErrors: true,
    });
    const pageB = await contextB.newPage();
    pageB.on("pageerror", (e) => report.pageErrorsB.push(e.message));
    pageB.on("console", (msg) => {
      if (msg.type() !== "error") return;
      const url = msg.location()?.url ?? "";
      if (url.endsWith("/favicon.ico")) return;
      report.consoleErrorsB.push(`${msg.text()} (${url})`);
    });
    attachWireObserver(pageB, wireB);

    const pairB = await waitForFile(path.join(cfg.workDir, "pairing-b.json"));
    await pairClient(pageB, cfg.origin, pairB.code, "NSI Viewer B");

    const peerACfg = path.join(cfg.peerStateDirA, "peer-config.json");
    const peerCCfg = path.join(cfg.peerStateDirC, "peer-config.json");

    // Step 1: Register Workspace + Full Source A, readonly browse vs explicit import
    await registerWorkspace(pageA, cfg.workspaceDir);
    await registerHarness(pageA, {
      harnessName: "Harness NSI V2 Full",
      sourceName: "Source NSI Full",
      executable: process.execPath,
      args: `${cfg.peerScript}\n--state-dir\n${cfg.peerStateDirA}`,
      wire: "2",
    });

    await pageA.locator('section[data-panel="source-session"] button:has-text("登记发现")').click();
    await pageA.locator('section[data-panel="source-session"] button:has-text("执行操作")').waitFor({ state: "visible", timeout: 20_000 });
    await pageA.locator('section[data-panel="source-session"] button:has-text("执行操作")').click();
    await pageA.locator('section[data-panel="source-session"] button:has-text("读取结果")').waitFor({ state: "visible", timeout: 30_000 });
    await pageA.locator('section[data-panel="source-session"] button:has-text("读取结果")').click();

    // Step 1a: Attempt readonly view on un-imported external session -> firewall rejects with session_tree_unverified & 0 capacity consumed
    const extCard = pageA
      .locator('section[data-panel="source-session"] .device-card', {
        hasText: "ext-nsi-1",
      })
      .first();
    await extCard.waitFor({ state: "visible", timeout: 20_000 });
    await extCard.locator('button:has-text("打开只读视图")').click();
    await pageA
      .locator("text=节点尚不能确认该会话的主执行树归属")
      .first()
      .waitFor({ state: "visible", timeout: 20_000 });
    assert.ok(
      wireA.some(
        (e) =>
          e.dir === "recv" &&
          e.action === "view.open_source" &&
          e.ok === false &&
          e.error === "session_tree_unverified",
      ),
      "un-imported external view must be rejected by firewall",
    );
    assert.equal(await pageA.locator('[data-panel="native-import-result"]').count(), 0);
    assert.equal(await refreshCapacityOccupied(pageA), 0, "rejected browse consumes 0 slots");

    // Step 1b: Explicit import with takeControl=false -> controlled by nobody (readonly shared view, writes disabled)
    await setTakeControl(pageA, false);
    await extCard.locator('button:has-text("显式纳管")').click();
    const cardUncontrolledA = await waitImportCard(pageA, "ext-nsi-1");
    assert.equal(await cardUncontrolledA.getAttribute("data-load-state"), "loaded_replayable");
    assert.equal(await cardUncontrolledA.getAttribute("data-sync-outcome"), "snapshot_resynced");
    assert.equal(await cardUncontrolledA.getAttribute("data-history-gap"), "false");
    assert.equal(
      await cardUncontrolledA.getAttribute("data-concurrency-advisory"),
      "occupancy_detection_available",
    );
    assert.equal(await cardUncontrolledA.getAttribute("data-control-owner"), "uncontrolled");
    await activeHistory(pageA)
      .getByText("ext-agent-2", { exact: false })
      .first()
      .waitFor({ state: "visible", timeout: 20_000 });
    await pageA.locator('button:has-text("上传并提交")').waitFor({ state: "visible", timeout: 20_000 });
    assert.ok(
      await pageA.locator('button:has-text("上传并提交")').isDisabled(),
      "uncontrolled imported session must block platform write submission",
    );

    // Step 1c: Now that ext-nsi-1 is a verified root, source readonly view opens & closes cleanly
    await extCard.locator('button:has-text("打开只读视图")').click();
    await pageA.locator("text=来源只读视图已打开").first().waitFor({ state: "visible", timeout: 20_000 });
    await pageA.locator('button:has-text("关闭只读视图")').click();

    // Step 1d: Explicit import with takeControl=true grants initial control & sends new prompt
    await setTakeControl(pageA, true);
    await extCard.locator('button:has-text("显式纳管")').click();
    const card1A = await waitImportCard(pageA, "ext-nsi-1");
    await pageA.waitForFunction(
      () =>
        document
          .querySelector('[data-panel="native-import-result"]')
          ?.getAttribute("data-control-owner") === "self",
      null,
      { timeout: 20_000 },
    );
    const targetId1 = await readCardDetail(card1A, "Target ID");

    await card1A.locator('[data-import-action="open-target"]').click();
    await activeHistory(pageA).getByText("ext-agent-2", { exact: false }).first().waitFor({ state: "visible", timeout: 20_000 });
    await pageA.waitForFunction(
      () => {
        const b = [...document.querySelectorAll("button")].find(
          (x) => x.textContent === "上传并提交",
        );
        return Boolean(b && !b.disabled);
      },
      null,
      { timeout: 20_000 },
    );
    await pageA.locator("#session-input-body").fill("NSI_A_PROMPT_1");
    await pageA.locator('button:has-text("上传并提交")').click();
    await activeHistory(pageA).getByText("NSI_REPLY_NSI_A_PROMPT_1", { exact: false }).first().waitFor({ state: "visible", timeout: 20_000 });
    report.steps.step1ReadonlyVsImportAndContinue = "passed";

    // Step 2: Client B non-hijack on controlled session + Dual-browser concurrent race singleflight
    await selectHarnessProfile(pageB, "Harness NSI V2 Full");
    await importManual(pageB, "ext-nsi-1", true);
    const card1B = await waitImportCard(pageB, "ext-nsi-1");
    assert.equal(await card1B.getAttribute("data-control-owner"), "other", "Client B must not hijack controlled target");
    assert.ok((await card1B.textContent() ?? "").includes("不会夺取他人控制权"));
    await card1B.locator('[data-import-action="open-target"]').click();
    await pageB.locator('button:has-text("上传并提交")').waitFor({ state: "visible", timeout: 20_000 });
    assert.ok(await pageB.locator('button:has-text("上传并提交")').isDisabled(), "Client B stays read-only");

    updateJson(peerACfg, (c) => ({ ...c, delayResumeMs: 900 }));
    await setTakeControl(pageA, true);
    await setTakeControl(pageB, true);
    await pageA.locator("#source-manual-native-id").fill("ext-nsi-race");
    await pageB.locator("#source-manual-native-id").fill("ext-nsi-race");
    await Promise.all([
      pageA.locator("#source-import-manual-btn").click(),
      pageB.locator("#source-import-manual-btn").click(),
    ]);
    const raceCardA = await waitImportCard(pageA, "ext-nsi-race");
    const raceCardB = await waitImportCard(pageB, "ext-nsi-race");
    updateJson(peerACfg, (c) => ({ ...c, delayResumeMs: 0 }));

    const raceTargetA = await readCardDetail(raceCardA, "Target ID");
    const raceTargetB = await readCardDetail(raceCardB, "Target ID");
    assert.equal(raceTargetA, raceTargetB, "concurrent imports must bind to single Target ID");
    const sfA = await raceCardA.getAttribute("data-singleflight-joined");
    const sfB = await raceCardB.getAttribute("data-singleflight-joined");
    assert.ok(sfA === "true" || sfB === "true", `expected singleflightJoined=true on one caller (${sfA}, ${sfB})`);
    const ownerA = await raceCardA.getAttribute("data-control-owner");
    const ownerB = await raceCardB.getAttribute("data-control-owner");
    assert.equal([ownerA, ownerB].filter((o) => o === "self").length, 1);
    assert.equal([ownerA, ownerB].filter((o) => o === "other").length, 1);
    const initialLoads = readPeerEvents(cfg.peerStateDirA).filter(
      (e) => e.method === "session/resume" && e.sessionId === "ext-nsi-race" && !e.hasReplayFrom,
    );
    assert.equal(initialLoads.length, 1, `expected at most 1 initial resume load for ext-nsi-race, got ${initialLoads.length}`);
    report.steps.step2DualBrowserRaceAndNoHijack = "passed";

    // Step 3: !capabilities.list manual import + resume_only gap/no_occupancy_detection
    await registerHarness(pageA, {
      harnessName: "Harness NSI ResumeOnly",
      sourceName: "Source NSI ResumeOnly",
      executable: process.execPath,
      args: `${cfg.peerScript}\n--state-dir\n${cfg.peerStateDirB}`,
      wire: "1",
    });
    await importManual(pageA, "ext-resume-only-1", true);
    const resumeOnlyCard = await waitImportCard(pageA, "ext-resume-only-1");
    assert.equal(await resumeOnlyCard.getAttribute("data-load-state"), "loaded_resume_only");
    assert.equal(await resumeOnlyCard.getAttribute("data-history-gap"), "true");
    assert.equal(await resumeOnlyCard.getAttribute("data-concurrency-advisory"), "no_occupancy_detection");
    assert.ok(await resumeOnlyCard.locator('[data-import-history-gap-warning="true"]').isVisible());
    report.steps.step3ManualNoListAndResumeOnly = "passed";

    // Step 4: Release ext-nsi-1, simulate external CLI append on disk, re-import resyncs snapshot
    await releaseNativeTarget(pageA, targetId1);
    updateJson(
      path.join(cfg.peerStateDirA, "sessions", `${encodeURIComponent("ext-nsi-1")}.json`),
      (doc) => ({
        ...doc,
        turns: [
          ...(doc.turns ?? []),
          { user: "ext-cli-u3", agent: "ext-cli-a3" },
          { user: "ext-cli-u4", agent: "ext-cli-a4" },
        ],
      }),
    );
    await selectHarnessProfile(pageA, "Harness NSI V2 Full");
    await importManual(pageA, "ext-nsi-1", true);
    const resyncCard = await waitImportCard(pageA, "ext-nsi-1");
    assert.equal(await resyncCard.getAttribute("data-load-state"), "loaded_replayable");
    assert.equal(await resyncCard.getAttribute("data-sync-outcome"), "snapshot_resynced");
    assert.equal(await resyncCard.getAttribute("data-history-gap"), "false");
    await resyncCard.locator('[data-import-action="open-target"]').click();
    await activeHistory(pageA).getByText("ext-cli-a4", { exact: false }).first().waitFor({ state: "visible", timeout: 20_000 });
    report.steps.step4ReleaseExternalAppendResync = "passed";

    // Start Step 5 on a fresh management WebSocket so total commands across all steps stay well below the 120/60s per-socket window.
    await pageA.reload({ waitUntil: "load", timeout: 30_000 });
    await pageA.locator("#session-target-id").waitFor({ state: "visible", timeout: 30_000 });
    await selectHarnessProfile(pageA, "Harness NSI V2 Full");

    // Step 5a: Occupancy rejection then unlock
    updateJson(peerACfg, (c) => ({ ...c, occupiedSessions: ["ext-occupied-1"] }));
    await importManual(pageA, "ext-occupied-1", true);
    const occErr = pageA.locator('[data-import-error="true"]');
    await occErr.waitFor({ state: "visible", timeout: 20_000 });
    assert.ok((await occErr.textContent() ?? "").includes("外部客户端写入占用"));

    updateJson(peerACfg, (c) => ({ ...c, occupiedSessions: [] }));
    await importManual(pageA, "ext-occupied-1", true);
    const occOk = await waitImportCard(pageA, "ext-occupied-1");
    assert.equal(await occOk.getAttribute("data-concurrency-advisory"), "occupancy_detection_available");

    // Step 5b: capabilities.close=true Phase 2 rollback returns 50-slot capacity and retry succeeds
    const occBeforeRollback = await refreshCapacityOccupied(pageA);
    updateJson(peerACfg, (c) => ({ ...c, failReplaySessions: ["ext-rb-solo"] }));
    await importManual(pageA, "ext-rb-solo", true);
    await pageA.locator('[data-import-error="true"]').waitFor({ state: "visible", timeout: 20_000 });
    const occAfterRollback = await refreshCapacityOccupied(pageA);
    assert.equal(occAfterRollback, occBeforeRollback, "solo Phase 2 rollback must return slot capacity");

    updateJson(peerACfg, (c) => ({ ...c, failReplaySessions: [] }));
    await importManual(pageA, "ext-rb-solo", true);
    await waitImportCard(pageA, "ext-rb-solo");

    // Step 5c: !capabilities.close shared sibling -> import_cleanup_unconfirmed, sibling intact
    await registerHarness(pageA, {
      harnessName: "Harness NSI NoClose",
      sourceName: "Source NSI NoClose",
      executable: process.execPath,
      args: `${cfg.peerScript}\n--state-dir\n${cfg.peerStateDirC}`,
      wire: "1",
    });
    await importManual(pageA, "ext-nc-healthy", true);
    const healthyCard = await waitImportCard(pageA, "ext-nc-healthy");
    const healthyTargetId = await readCardDetail(healthyCard, "Target ID");

    updateJson(peerCCfg, (c) => ({ ...c, failReplaySessions: ["ext-nc-fail"] }));
    await importManual(pageA, "ext-nc-fail", true);
    const cleanupErr = pageA.locator('[data-import-error="true"]');
    await cleanupErr.waitFor({ state: "visible", timeout: 20_000 });
    assert.ok(
      (await cleanupErr.textContent() ?? "").includes("回滚清理尚未确认"),
      `expected import_cleanup_unconfirmed message, got: ${await cleanupErr.textContent()}`,
    );

    const healthyTargetCard = pageA
      .locator(".device-card", { hasText: healthyTargetId })
      .filter({ has: pageA.locator('button:has-text("载入队列")') })
      .first();
    await healthyTargetCard.locator('button:has-text("载入队列")').click();
    await pageA.waitForFunction(
      (id) => document.querySelector("#session-target-id")?.value === id,
      healthyTargetId,
    );
    await pageA.locator('button:has-text("打开共享视图")').first().click();
    await pageA.locator("#session-input-body").fill("NSI_SIBLING_STILL_ALIVE");
    await pageA.locator('button:has-text("上传并提交")').click();
    await activeHistory(pageA)
      .getByText("NSI_REPLY_NSI_SIBLING_STILL_ALIVE", { exact: false })
      .first()
      .waitFor({ state: "visible", timeout: 20_000 });
    report.steps.step5OccupancyAndRollbackConvergence = "passed";

    assert.equal(report.pageErrorsA.length, 0);
    assert.equal(report.pageErrorsB.length, 0);
    assert.equal(report.consoleErrorsA.length, 0);
    assert.equal(report.consoleErrorsB.length, 0);
    report.status = "passed";
  }
} catch (error) {
  report.error = String(error?.stack || error);
  const fullBodyA = contextA
    ? await contextA.pages()[0]?.evaluate(() => document.body.textContent ?? "").catch(() => "")
    : "";
  report.bodyHeadA = fullBodyA.slice(0, 1500);
  report.bodyTailA = fullBodyA.slice(-1500);
  report.wireTailA = wireA.slice(-15);
  throw error;
} finally {
  await contextA?.close().catch(() => undefined);
  await contextB?.close().catch(() => undefined);
  await browser?.close().catch(() => undefined);
  writeFileSync(cfg.evidenceOut, JSON.stringify(report, null, 2), "utf8");
}
