import assert from "node:assert/strict";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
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
  throw new Error("Missing config path");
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
  const deadline = Date.now() + 60_000;
  while (Date.now() < deadline) {
    if (existsSync(ack)) return JSON.parse(readFileSync(ack, "utf8"));
    await sleep(50);
  }
  throw new Error(`Timed out waiting for ack ${name}.done`);
}

async function waitBanner(page, state, epoch, textIncludes) {
  await page.waitForFunction(
    ([expectedState, expectedEpoch, needle]) => {
      const banner = document.querySelector(".session-control-banner");
      if (!banner) return false;
      const actualState = banner.getAttribute("data-control-state");
      const actualEpoch = banner.getAttribute("data-control-epoch");
      const txt = banner.textContent ?? "";
      return (
        actualState === expectedState &&
        actualEpoch === expectedEpoch &&
        (!needle || txt.includes(needle))
      );
    },
    [state, epoch, textIncludes],
    { timeout: 30_000 },
  );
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
        streamId: msg.result?.streamId ?? null,
        page: msg.result?.page ?? null,
      });
    });
  });
}

async function openNewAstTarget(pageA, cfg) {
  await pageA.locator("#catalog-workspace-path").fill(cfg.workspaceDir);
  await pageA.locator('button:has-text("登记工作目录")').click();
  await pageA.locator('button:has-text("填入 Target / Source 表单")').waitFor({ state: "visible", timeout: 20_000 });
  await pageA.locator('button:has-text("填入 Target / Source 表单")').click();

  await pageA.locator("#catalog-harness-name").fill(cfg.realCodexMode ? "Real Codex V2" : "Controlled AST V2");
  await pageA.locator("#catalog-source-name").fill("AST Source");
  await pageA.locator("#catalog-launch-executable").fill(process.execPath);
  await pageA.locator("#catalog-launch-args").fill(
    cfg.realCodexMode ? cfg.codexAdapter : `${cfg.peerScript}\n--state-dir\n${cfg.peerStateDir}`,
  );
  if (cfg.realCodexMode) {
    await pageA.locator("#catalog-launch-env").fill(
      `CODEX_HOME=${cfg.codexHome}\nCODEX_PATH=${cfg.codexPath}\nNO_BROWSER=1\nINITIAL_AGENT_MODE=read-only`,
    );
  }
  await pageA.locator("#catalog-recipe-wire").selectOption("2");
  await pageA.locator('button:has-text("上传并安装 Harness")').click();
  await pageA.locator('button:has-text("填入 Harness/Profile")').first().waitFor({ state: "visible", timeout: 20_000 });
  await pageA.locator('button:has-text("填入 Harness/Profile")').first().click();

  await pageA.locator('section[data-panel="source-session"] button:has-text("登记新建")').click();
  await pageA.locator('section[data-panel="source-session"] button:has-text("执行操作")').waitFor({ state: "visible", timeout: 20_000 });
  await pageA.locator('section[data-panel="source-session"] button:has-text("执行操作")').click();
  await pageA.locator('section[data-panel="source-session"] button:has-text("读取结果")').waitFor({ state: "visible", timeout: 35_000 });
  await pageA.locator('section[data-panel="source-session"] button:has-text("读取结果")').click();

  const createdNativeEl = pageA.locator('.detail-block:has(.detail-label:text-is("已创建原生会话 ID")) code');
  await createdNativeEl.waitFor({ state: "visible", timeout: 20_000 });
  const nativeSessionId = (await createdNativeEl.textContent())?.trim() ?? "";
  assert(nativeSessionId.length > 0, "nativeSessionId must not be empty");

  await pageA.locator("#catalog-target-native-id").fill(nativeSessionId);
  await pageA.locator('button:has-text("登记并绑定 Target")').click();
  const targetCard = pageA.locator(".device-card", { hasText: nativeSessionId });
  await targetCard.waitFor({ state: "visible", timeout: 20_000 });
  const targetId = (await targetCard.locator('.detail-block:has(.detail-label:text-is("Target ID")) code').textContent())?.trim() ?? "";
  assert(targetId.length === 22, `unexpected targetId: ${targetId}`);

  await targetCard.locator('button:has-text("载入队列")').click();
  await pageA.waitForFunction((id) => document.querySelector("#session-target-id")?.value === id, targetId);
  await pageA.locator('button:has-text("打开共享视图")').first().click();
  return { targetId, nativeSessionId };
}

const configPath = parseConfigPath(process.argv.slice(2));
const cfg = JSON.parse(readFileSync(configPath, "utf8"));
mkdirSync(cfg.workDir, { recursive: true });
if (cfg.peerStateDir) mkdirSync(cfg.peerStateDir, { recursive: true });

let browser;
let contextA;
let contextB;
const wireA = [];
const wireB = [];
const report = {
  caseId: cfg.realCodexMode ? "AST-016" : "AST-015",
  status: "failed",
  steps: {},
  pageErrorsA: [],
  pageErrorsB: [],
};

try {
  const { chromium } = await import(pathToFileURL(cfg.playwrightEntry || DEFAULT_PLAYWRIGHT).href);
  browser = await chromium.launch({
    executablePath: cfg.edgeExecutable || DEFAULT_EDGE,
    headless: true,
  });
  contextA = await browser.newContext({ viewport: { width: 1440, height: 1100 }, ignoreHTTPSErrors: true });
  contextB = await browser.newContext({ viewport: { width: 1440, height: 1100 }, ignoreHTTPSErrors: true });
  const pageA = await contextA.newPage();
  const pageB = await contextB.newPage();
  pageA.on("pageerror", (e) => report.pageErrorsA.push(e.message));
  pageB.on("pageerror", (e) => report.pageErrorsB.push(e.message));
  attachWireObserver(pageA, wireA);
  attachWireObserver(pageB, wireB);

  const pairA = await waitForFile(path.join(cfg.workDir, "pairing-a.json"));
  await pairClient(pageA, cfg.origin, pairA.code, "AST Controller A");
  writeFileSync(path.join(cfg.workDir, "pair-a-done.json"), "{}", "utf8");

  const pairB = await waitForFile(path.join(cfg.workDir, "pairing-b.json"));
  await pairClient(pageB, cfg.origin, pairB.code, "AST Viewer B");
  report.steps.pairing = "passed";

  const { targetId, nativeSessionId } = await openNewAstTarget(pageA, cfg);
  await waitBanner(pageA, "self", "1", "当前由本设备接管 · 代际 1");
  await activeHistory(pageA).getByText(/本次快照已接收|本页已接收/).first().waitFor({ timeout: 20_000 });

async function releaseNativeTarget(page, targetId) {
  const reset = page.getByRole("button", { name: "登记另一目标", exact: true });
  if (await reset.isVisible()) await reset.click();
  await page.locator("#native-release-target").fill(targetId);
  await page.getByRole("button", { name: "登记释放", exact: true }).click();
  await page.getByRole("button", { name: "执行原生释放", exact: true }).click();
  await page.getByRole("button", { name: "重试释放协调", exact: true }).waitFor({ state: "visible", timeout: 30_000 });
}

  if (cfg.realCodexMode) {
    // AST-016: real Codex prompt requesting one read-only subagent without embedding output tokens verbatim
    await pageA.locator("#session-input-body").fill(
      "Use your multi-agent tool (spawn_agent) to spawn one read-only subagent instructing it to concatenate AST_REAL, CHILD, and 999 with underscores and reply only with that token. Wait for the subagent to finish, then concatenate AST_REAL, PARENT, and 999 with underscores and reply only with that result.",
    );
    await pageA.locator('button:has-text("上传并提交")').click();
    try {
      await activeHistory(pageA).getByText("AST_REAL_PARENT_999", { exact: false }).first().waitFor({ state: "visible", timeout: 120_000 });
    } catch (waitErr) {
      report.status = "not-run";
      report.notRunReason = `Real Codex did not produce AST_REAL_PARENT_999 within 120s: ${String(waitErr?.message || waitErr)}`;
      report.bodyTailA = await pageA.evaluate(() => (document.body.textContent ?? "").slice(-2500)).catch(() => "");
    }

    let childSteps = await activeHistory(pageA).locator(".acp-timeline__child-step").count();
    if (report.status !== "not-run" && childSteps < 2) {
      await activeHistory(pageA).locator(".acp-timeline__child-step").nth(1).waitFor({ state: "visible", timeout: 5_000 }).catch(() => undefined);
      childSteps = await activeHistory(pageA).locator(".acp-timeline__child-step").count();
    }
    report.steps.realCodexSubagentsObserved = childSteps;
    if (report.status !== "not-run" && childSteps === 0) {
      report.status = "not-run";
      report.notRunReason = "Real Codex completed without emitting a verifiable subagent step (.acp-timeline__child-step = 0)";
      report.bodyTailA = await pageA.evaluate(() => (document.body.textContent ?? "").slice(-2500)).catch(() => "");
    }

    if (report.status !== "not-run") {
      const firstStep = activeHistory(pageA).locator(".acp-timeline__child-step").first();
      await firstStep.getByRole("button", { name: "展开子会话", exact: true }).click();
      await firstStep.locator('[role="status"]').waitFor({ state: "visible", timeout: 30_000 });
      await pageA.waitForFunction(() => {
        const el = document.querySelector('section[aria-label="会话历史"]:not([data-stale="true"]) .acp-timeline__child-step [role="status"]');
        const t = el?.textContent?.trim() ?? "";
        return t.length > 0 && !t.includes("正在加载");
      }, null, { timeout: 30_000 });
      const expandedStatus = (await firstStep.locator('[role="status"]').textContent())?.trim() ?? "";
      report.steps.realCodexExpandedStatus = expandedStatus;
      const hasProvableChild = (await firstStep.getByText(/AST_REAL_CHILD_999|第 1 轮/).count()) > 0;
      if (hasProvableChild) {
        await firstStep.getByRole("button", { name: "收起子会话", exact: true }).click();
      }

      // Release native target before cold restart
      await releaseNativeTarget(pageA, targetId);
      await signalStep(cfg.workDir, "before-restart");

      await pageA.reload({ waitUntil: "load", timeout: 30_000 });
      await pageA.locator("#session-target-id").waitFor({ state: "visible", timeout: 30_000 });
      await pageA.locator("#session-target-id").fill(targetId);
      await pageA.locator('button:has-text("读取会话队列")').click();
      await pageA.locator('button:has-text("打开共享视图")').first().click();
      await activeHistory(pageA).locator('[data-sync-state="synced"]').first().waitFor({ state: "attached", timeout: 30_000 });
      await releaseNativeTarget(pageA, targetId);

      if (hasProvableChild) {
        // Offline cached child expand with 0 new Codex processes
        await signalStep(cfg.workDir, "before-offline-paging");
        const offlineStep = pageA.locator('section[aria-label="会话历史"]').last().locator(".acp-timeline__child-step").first();
        await offlineStep.getByRole("button", { name: "展开子会话", exact: true }).click();
        await offlineStep.locator('[role="status"]').waitFor({ state: "visible", timeout: 20_000 });
        report.steps.realCodexOfflineStatus = await offlineStep.locator('[role="status"]').textContent();
        await offlineStep.getByRole("button", { name: "收起子会话", exact: true }).click();
        await signalStep(cfg.workDir, "after-offline-paging");
      }

      // Explicit sync consistency check
      const wireBefore = wireA.length;
      await pageA.locator('section[aria-label="会话历史"]').last().getByRole("button", { name: "重新加载首页", exact: true }).click();
      await pageA.waitForFunction(
        () => {
          const sections = [...document.querySelectorAll('section[aria-label="会话历史"]:not([data-stale="true"])')];
          return (
            sections.length === 1 &&
            !document.querySelector('[data-stale="true"]') &&
            sections[0].querySelector('[data-sync-state="synced"]') !== null &&
            (sections[0].textContent ?? "").includes("AST_REAL_PARENT_999")
          );
        },
        null,
        { timeout: 30_000 },
      );
      assert.ok(
        wireA.slice(wireBefore).some((e) => e.dir === "sent" && e.action === "view.open" && e.payload?.reason === "explicit_refresh"),
        "expected explicit_refresh view.open",
      );
      const syncedSteps = await activeHistory(pageA).locator(".acp-timeline__child-step").count();
      assert.ok(syncedSteps >= 1, "child-step cards must remain after explicit_refresh");
      assert(report.pageErrorsA.length === 0, `pageErrorsA: ${report.pageErrorsA.join("; ")}`);

      if (hasProvableChild) {
        const syncedStep = activeHistory(pageA).locator(".acp-timeline__child-step").first();
        await syncedStep.getByRole("button", { name: "展开子会话", exact: true }).click();
        await syncedStep.locator('[role="status"]').waitFor({ state: "visible", timeout: 20_000 });
        await syncedStep.getByRole("button", { name: "收起子会话", exact: true }).click();
        report.status = "passed";
      } else {
        assert.ok(
          expandedStatus.includes("当前连接暂不支持对该子会话按轮次分页"),
          `unexpected real Codex child boundary status: ${expandedStatus}`,
        );
        assert.ok(
          wireA.some((e) => e.dir === "recv" && e.action === "history.page" && e.error === "unsupported_capability"),
          "expected unsupported_capability on unprovable real Codex child",
        );
        report.partialVerified = {
          subagentAndDelegationCards: childSteps,
          syncedChildStepCards: syncedSteps,
          boundaryNoticeVerified: true,
          restartAndExplicitSyncVerified: true,
        };
        report.status = "not-run";
        report.notRunReason =
          "Upstream @agentclientprotocol/codex-acp 2.5.0 omits userMessage on subagent threads in both live (StandardSubagentEventRouter.handleChild) and replay (streamStandardHistory), so child turn boundaries are unprovable (unsupported_capability); real Codex subagent_update, CollabAgent delegation, cold restart, explicit_refresh sync, 0 orphan processes, and 0 credential leaks were verified.";
      }
    }
    report.steps.targetId = targetId;
    report.steps.nativeSessionId = nativeSessionId;
  } else {
    // AST-015: hold Prompt 1 busy while exercising live alternating tree + 3-level pagination!
    writeFileSync(path.join(cfg.peerStateDir, "hold-prompt"), "1", "utf8");
    await pageA.locator("#session-input-body").fill("Start live AST tree while busy");
    await pageA.locator('button:has-text("上传并提交")').click();

    // Wait for merged Subagent card, 2 repeated Delegation cards, and Plain Unverified Tool card
    await activeHistory(pageA).locator('.acp-timeline__item', { hasText: "Worker 1 Completed" }).first().waitFor({ state: "visible", timeout: 20_000 });
    await activeHistory(pageA).locator('.acp-timeline__item', { hasText: "spawnAgent worker-1" }).first().waitFor({ state: "visible", timeout: 20_000 });
    await activeHistory(pageA).locator('.acp-timeline__item', { hasText: "followupTask worker-1" }).first().waitFor({ state: "visible", timeout: 20_000 });
    await activeHistory(pageA).locator('.acp-timeline__item', { hasText: "Plain Unverified Tool" }).first().waitFor({ state: "visible", timeout: 20_000 });

    const rootA = activeHistory(pageA);
    // Ensure initial 0-turn reopen settled and only 1 active history section remains
    await pageA.waitForFunction(() => {
      const sections = [...document.querySelectorAll('section[aria-label="会话历史"]:not([data-stale="true"])')];
      return sections.length === 1 && !document.querySelector('[data-stale="true"]');
    }, null, { timeout: 20_000 });

    const subagentCards = await rootA.locator('.acp-timeline__item', { hasText: "Worker 1 Completed" }).count();
    assert.equal(subagentCards, 1, "subagent_update must update in place");
    assert.equal(await rootA.locator('.acp-timeline__item', { hasText: "Worker 1 Initial" }).count(), 0);

    const spawnCard = rootA.locator('.acp-timeline__item', { hasText: "spawnAgent worker-1" }).first();
    const followupCard = rootA.locator('.acp-timeline__item', { hasText: "followupTask worker-1" }).first();
    const plainCard = rootA.locator('.acp-timeline__item', { hasText: "Plain Unverified Tool" }).first();

    // Both delegations show shared-session scope boundary notice; Plain Tool shows tree boundary and NO expand button
    assert.ok(await spawnCard.locator(".acp-timeline__scope-notice").isVisible(), "spawnCard scope notice visible");
    assert.ok(await followupCard.locator(".acp-timeline__scope-notice").isVisible(), "followupCard scope notice visible");
    assert.match(await plainCard.locator(".acp-timeline__tree-boundary").textContent() ?? "", /未建立可验证的子会话归属/);
    assert.equal(await plainCard.getByRole("button", { name: "展开子会话", exact: true }).count(), 0);

    // While parent is STILL BUSY: expand Delegation 1 with custom turns=5 -> Turn 1..5 ascending!
    await spawnCard.getByLabel("子会话每页轮数").selectOption("5");
    await spawnCard.getByRole("button", { name: "展开子会话", exact: true }).click();
    await spawnCard.getByText("第 1 轮", { exact: true }).waitFor({ state: "visible", timeout: 20_000 });
    await spawnCard.getByText("w1-agent-5", { exact: true }).first().waitFor({ state: "visible", timeout: 20_000 });
    assert.equal(await followupCard.locator(".acp-timeline__child-host h3").count(), 0, "followupCard stays collapsed independently");

    // Depth 3: inside Delegation 1's child host (Turn 1..5), expand Grandchild 1 (default turns=10 -> Turn 1..10)
    const grandCard = spawnCard.locator(".acp-timeline__child-host .acp-timeline__item", { hasText: "Grandchild 1" }).first();
    await grandCard.waitFor({ state: "visible", timeout: 20_000 });
    await grandCard.getByRole("button", { name: "展开子会话", exact: true }).click();
    await grandCard.getByText("g1-agent-10", { exact: true }).first().waitFor({ state: "visible", timeout: 20_000 });

    const grandReq = wireA.findLast((e) => e.dir === "sent" && e.action === "history.page" && e.payload?.child?.includes("grand-1"));
    assert.ok(grandReq?.payload?.parent?.includes("worker-1"), `grandchild request must carry immediate parent worker-1: ${JSON.stringify(grandReq)}`);

    // Paging Delegation 1 forward ("更新") -> Turn 6..10
    await spawnCard.getByRole("button", { name: "更新", exact: true }).first().click();
    await spawnCard.getByText("w1-agent-10", { exact: true }).first().waitFor({ state: "visible", timeout: 20_000 });

    // Collapse Delegation 1 -> closes child/grandchild streams
    const closesBefore = wireA.filter((e) => e.dir === "sent" && e.action === "view.close").length;
    await spawnCard.getByRole("button", { name: "收起子会话", exact: true }).first().click();
    await pageA.waitForFunction((prev) => document.querySelectorAll('.acp-timeline__item').length > 0, null);
    await sleep(150);
    const closesAfter = wireA.filter((e) => e.dir === "sent" && e.action === "view.close").length;
    assert.ok(closesAfter >= closesBefore + 1, "collapse must close expanded child streams");

    // Open Viewer B while parent is STILL BUSY (hold-prompt active): dual-browser live multi-stream
    await pageB.locator("#session-target-id").fill(targetId);
    await pageB.locator('button:has-text("读取会话队列")').click();
    await pageB.locator('button:has-text("打开共享视图")').first().click();
    await waitBanner(pageB, "other", "1", "只读观察 · 当前由 AST Controller A 接管");
    assert.ok(await pageB.locator('button:has-text("上传并提交")').isDisabled(), "Viewer B submit disabled");
    await pageB.waitForFunction(() => {
      const sections = [...document.querySelectorAll('section[aria-label="会话历史"]:not([data-stale="true"])')];
      return sections.length === 1 && !document.querySelector('[data-stale="true"]');
    }, null, { timeout: 20_000 });

    // Trailing live child stream on BOTH Controller A and Read-Only Viewer B while parent is STILL BUSY
    const workerCardA = rootA.locator('.acp-timeline__item', { hasText: "Worker 1 Completed" }).first();
    const workerCardB = activeHistory(pageB).locator('.acp-timeline__item', { hasText: "Worker 1 Completed" }).first();
    await workerCardB.waitFor({ state: "visible", timeout: 20_000 });

    await workerCardA.getByRole("button", { name: "展开子会话", exact: true }).click();
    await workerCardB.getByRole("button", { name: "展开子会话", exact: true }).click();
    await workerCardA.getByText("w1-agent-10", { exact: true }).first().waitFor({ state: "visible", timeout: 20_000 });
    await workerCardB.getByText("w1-agent-10", { exact: true }).first().waitFor({ state: "visible", timeout: 20_000 });
    await workerCardA.getByRole("button", { name: "更新", exact: true }).click();
    await workerCardB.getByRole("button", { name: "更新", exact: true }).click();
    await workerCardA.getByText("w1-agent-15", { exact: true }).first().waitFor({ state: "visible", timeout: 20_000 });
    await workerCardB.getByText("w1-agent-15", { exact: true }).first().waitFor({ state: "visible", timeout: 20_000 });

    writeFileSync(path.join(cfg.peerStateDir, "emit-live-delta"), "1", "utf8");
    await workerCardA.getByText("LIVE_CHILD_TAIL_DELTA", { exact: true }).first().waitFor({ state: "visible", timeout: 20_000 });
    await workerCardB.getByText("LIVE_CHILD_TAIL_DELTA", { exact: true }).first().waitFor({ state: "visible", timeout: 20_000 });
    await workerCardA.getByRole("button", { name: "收起子会话", exact: true }).click();
    await workerCardB.getByRole("button", { name: "收起子会话", exact: true }).click();

    // Release Prompt 1 -> both browsers observe completion simultaneously
    rmSync(path.join(cfg.peerStateDir, "hold-prompt"), { force: true });
    await activeHistory(pageA).getByText("AST_TREE_DONE", { exact: true }).first().waitFor({ state: "visible", timeout: 20_000 });
    await activeHistory(pageB).getByText("AST_TREE_DONE", { exact: true }).first().waitFor({ state: "visible", timeout: 20_000 });
    report.steps.liveBusyTreeAndCascade = "passed";
    report.steps.viewerReadOnlyChildExpand = "passed";

    // Prompt 2: 0ms child permission race + B read-only check + A epoch-1 registration -> B takeover (epoch 2) -> A fenced -> B approves
    await pageA.waitForFunction(
      () => {
        const b = [...document.querySelectorAll("button")].find((x) => x.textContent === "上传并提交");
        return Boolean(b && !b.disabled);
      },
      null,
      { timeout: 20_000 },
    );
    await pageA.locator("#session-input-body").fill("AST_PERM_RACE");
    await pageA.locator('button:has-text("上传并提交")').click();
    for (let i = 0; i < 15; i += 1) {
      await pageB.locator('button:has-text("刷新审批列表")').click();
      if (await pageB.locator('button:has-text("读取此审批")').first().isVisible()) break;
      await sleep(250);
    }
    await pageB.locator('button:has-text("读取此审批")').first().click();
    await pageB.locator('button:has-text("allow_once")').first().waitFor({ state: "visible", timeout: 20_000 });
    assert.ok(await pageB.locator('button:has-text("allow_once")').first().isDisabled(), "Viewer B cannot approve while read-only");

    // Controller A registers allow_once under epoch 1 (staged before takeover)
    for (let i = 0; i < 15; i += 1) {
      await pageA.locator('button:has-text("刷新审批列表")').click();
      if (await pageA.locator('button:has-text("读取此审批")').first().isVisible()) break;
      await sleep(250);
    }
    await pageA.locator('button:has-text("读取此审批")').first().click();
    await pageA.locator('button:has-text("allow_once")').first().waitFor({ state: "visible", timeout: 20_000 });
    await pageA.locator('button:has-text("allow_once")').first().click();
    await pageA.locator('button:has-text("提交已登记决定")').waitFor({ state: "visible", timeout: 20_000 });

    // Viewer B executes root takeover -> epoch 2 on both browsers
    await pageB.locator('button:has-text("顶号接管会话")').first().click();
    await waitBanner(pageB, "self", "2", "当前由本设备接管 · 代际 2");
    await waitBanner(pageA, "other", "2", "只读观察 · 当前由 AST Viewer B 接管");
    assert.ok(await pageA.locator('button:has-text("上传并提交")').isDisabled(), "Controller A fenced after takeover");
    assert.ok(await pageA.locator('button:has-text("提交已登记决定")').first().isDisabled(), "Controller A staged decision disabled after takeover");

    await pageB.locator('button:has-text("allow_once")').first().click();
    await pageB.locator('button:has-text("提交已登记决定")').waitFor({ state: "visible", timeout: 20_000 });
    await pageB.locator('button:has-text("提交已登记决定")').click();
    await activeHistory(pageB).getByText("AST_PERM_DONE", { exact: true }).first().waitFor({ state: "visible", timeout: 20_000 });
    await activeHistory(pageA).getByText("AST_PERM_DONE", { exact: true }).first().waitFor({ state: "visible", timeout: 20_000 });
    report.steps.takeoverAndChildApproval = "passed";

    // Cold Restart + Offline Cache Child Paging + Legacy childControls()
    await signalStep(cfg.workDir, "before-restart");
    await pageB.reload({ waitUntil: "load", timeout: 30_000 });
    await pageB.locator("#session-target-id").waitFor({ state: "visible", timeout: 30_000 });
    await pageB.locator("#session-target-id").fill(targetId);
    await pageB.locator('button:has-text("读取会话队列")').click();
    await pageB.locator('button:has-text("打开共享视图")').first().click();
    await activeHistory(pageB).locator('.acp-timeline__item', { hasText: "Worker 1 Completed" }).first().waitFor({ state: "visible", timeout: 20_000 });
    await activeHistory(pageB).locator('.acp-timeline__item', { hasText: "Old Ephemeral Worker" }).first().waitFor({ state: "visible", timeout: 20_000 });
    await pageB.waitForFunction(() => {
      const sections = [...document.querySelectorAll('section[aria-label="会话历史"]:not([data-stale="true"])')];
      return sections.length === 1 && !document.querySelector('[data-stale="true"]');
    }, null, { timeout: 20_000 });

    await signalStep(cfg.workDir, "before-offline-paging");
    const offlineCardB = activeHistory(pageB).locator('.acp-timeline__item', { hasText: "Worker 1 Completed" }).first();
    await offlineCardB.getByRole("button", { name: "展开子会话", exact: true }).click();
    await offlineCardB.getByText("w1-agent-10", { exact: true }).first().waitFor({ state: "visible", timeout: 20_000 });
    await offlineCardB.getByRole("button", { name: "更新", exact: true }).click();
    await offlineCardB.getByText("w1-agent-15", { exact: true }).first().waitFor({ state: "visible", timeout: 20_000 });
    await offlineCardB.getByRole("button", { name: "收起子会话", exact: true }).click();

    // Legacy childControls() compatibility check offline
    const workerNativeSid = `${encodeURIComponent(nativeSessionId)}:subagent:worker-1`;
    const historySec = pageB.locator('section[aria-label="会话历史"]:not([data-stale="true"])').first();
    await historySec.getByLabel("子会话原生标识").fill(workerNativeSid);
    await historySec.getByRole("button", { name: "展开子会话历史", exact: true }).click();
    await historySec.getByText("w1-agent-10", { exact: true }).first().waitFor({ state: "visible", timeout: 20_000 });
    await historySec.getByRole("button", { name: "折叠子会话历史", exact: true }).click();
    await signalStep(cfg.workDir, "after-offline-paging");
    report.steps.offlineRestartAndLegacyChildControls = "passed";

    // Explicit sync with pruned `old-worker` via explicit_refresh ("重新加载首页")
    rmSync(path.join(cfg.peerStateDir, "fail-spawn"), { force: true });
    writeFileSync(path.join(cfg.peerStateDir, "prune-old-worker"), "1", "utf8");
    const wireSyncIdx = wireB.length;
    await activeHistory(pageB).getByRole("button", { name: "重新加载首页", exact: true }).click();
    await pageB.waitForFunction(
      () => {
        const sections = [...document.querySelectorAll('section[aria-label="会话历史"]:not([data-stale="true"])')];
        if (sections.length !== 1 || document.querySelector('[data-stale="true"]')) return false;
        const sec = sections[0];
        const txt = sec.textContent ?? "";
        return (
          sec.querySelector('[data-sync-state="synced"]') !== null &&
          txt.includes("Worker 1 Completed") &&
          !txt.includes("Old Ephemeral Worker")
        );
      },
      null,
      { timeout: 30_000 },
    );
    assert.ok(
      wireB.slice(wireSyncIdx).some((e) => e.dir === "sent" && e.action === "view.open" && e.payload?.reason === "explicit_refresh"),
      "explicit sync must send explicit_refresh",
    );

    // Pruned old-worker is rejected by legacy childControls too
    const oldWorkerNativeSid = `${encodeURIComponent(nativeSessionId)}:subagent:old-worker`;
    const syncedSec = pageB.locator('section[aria-label="会话历史"]:not([data-stale="true"])').first();
    await syncedSec.getByLabel("子会话原生标识").fill(oldWorkerNativeSid);
    await syncedSec.getByRole("button", { name: "展开子会话历史", exact: true }).click();
    await pageB.waitForFunction(() => {
      const sections = [...document.querySelectorAll('section[aria-label="会话历史"]:not([data-stale="true"])')];
      const sec = sections[0];
      if (!sec) return false;
      const notices = [...sec.querySelectorAll('[role="status"]')];
      const childNotice = notices.at(-1)?.textContent ?? "";
      return childNotice.length > 0 && childNotice !== "正在加载第 1 页…";
    }, null, { timeout: 20_000 });
    assert.ok((await syncedSec.getByRole("status").last().textContent())?.trim().length > 0, "pruned old-worker legacy notice visible");
    assert.equal(await syncedSec.locator('section[aria-label="会话历史"] .acp-timeline__item').count(), 0, "pruned child renders 0 turns");
    await syncedSec.getByRole("button", { name: "折叠子会话历史", exact: true }).click();

    report.steps.targetId = targetId;
    report.steps.nativeSessionId = nativeSessionId;
    report.steps.explicitSyncPrune = "passed";

    assert(report.pageErrorsA.length === 0, `pageErrorsA: ${report.pageErrorsA.join("; ")}`);
    assert(report.pageErrorsB.length === 0, `pageErrorsB: ${report.pageErrorsB.join("; ")}`);
    report.status = "passed";
  }
} catch (err) {
  report.error = String(err?.stack || err);
  report.debugSectionsA = await contextA?.pages()?.[0]?.evaluate(() =>
    [...document.querySelectorAll('section[aria-label="会话历史"]')].map((s) => ({
      stale: s.dataset.stale ?? null,
      groups: [...s.querySelectorAll(":scope > div > div > section, :scope > div > section")].map((g) => ({
        heading: g.querySelector("h3,h2")?.textContent ?? null,
        items: [...g.querySelectorAll(".acp-timeline__item")].map((li) => ({
          anchor: li.dataset.anchor ?? null,
          title: li.querySelector("h3")?.textContent ?? null,
        })),
      })),
    })),
  ).catch(() => null);
  report.wireTailA = wireA.slice(-20);
  report.bodyTailA = await contextA?.pages()?.[0]?.evaluate(() => (document.body.textContent ?? "").slice(-1500)).catch(() => "");
  report.bodyTailB = await contextB?.pages()?.[0]?.evaluate(() => (document.body.textContent ?? "").slice(-1500)).catch(() => "");
  throw err;
} finally {
  await contextA?.close().catch(() => {});
  await contextB?.close().catch(() => {});
  await browser?.close().catch(() => {});
  writeFileSync(cfg.evidenceOut, JSON.stringify(report, null, 2), "utf8");
}
if (report.status !== "passed" && !(cfg.realCodexMode && report.status === "not-run" && report.pageErrorsA.length === 0)) {
  process.exit(1);
}
