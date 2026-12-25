import { expect, test, type Page } from "@playwright/test";
import type { WorkspaceFileEntryWire } from "@auriga/contract-client";

async function open(page: Page) {
  const errors: string[] = [];
  page.on("console", msg => { if (msg.type() === "error") errors.push(msg.type()); });
  page.on("pageerror", err => errors.push(err.name));
  await page.addInitScript(() => {
    const listeners = new Map<string, number>();
    const callbacks = new Map<number, (data: object) => void>();
    const deliver = (payload: object, nodeId?: string, gen?: number) => {
      if (nodeId) callbacks.get(listeners.get("auriga://remote-server-frame")!)!({ payload: { nodeId, connectionGeneration: gen ?? 1, frame: payload } });
      else callbacks.get(listeners.get("auriga://server-frame")!)!({ payload });
    };
    const row = { sessionId: "s", title: "Atlas", generation: "g", isRunning: false };
    const remoteRow = { sessionId: "s", title: "RemoteAtlas", generation: "gR", isRunning: false };
    const remote = { nodeId: "R", label: "远端R", status: "connected", grantedScope: "remote_client", connectionGeneration: 1, acceptedFeatures: [] };
    const requested: boolean[] = [];
    let mode = "unavailable";
    let release: (() => void) | undefined;
    function list(changedOnly: boolean, nodeId?: string) {
      if (!nodeId) requested.push(changedOnly);
      if (nodeId === "R") {
        return { sessionId: "s", files: [{ path: "src/remote-only.ts", changeKind: "modified", additions: 2 }], truncated: false, totalCount: 1, changesAvailable: true };
      }
      const files: WorkspaceFileEntryWire[] = changedOnly ? [] : [{ path: "src/plain.ts" }];
      if (mode === "stats") files.push({ path: "src/change.ts", changeKind: "modified", additions: 5 });
      if (mode === "delay") files.push({ path: "stale.ts", changeKind: "added" });
      const truncated = mode === "unavailable" || mode === "truncated";
      return { sessionId: "s", files, truncated, totalCount: truncated ? 7 : files.length,
        ...(mode !== "unknown" && { changesAvailable: mode === "invalid" ? null : mode !== "unavailable" }) };
    }
    Object.assign(window, {
      filesProbe(command: string) {
        if (command === "release") { release?.(); release = undefined; }
        else if (command) mode = command;
        return requested;
      },
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(fn: (data: object) => void) { callbacks.set(callbacks.size + 1, fn); return callbacks.size; },
        async invoke(cmd: string, args: { event: string; handler: number; nodeId?: string; connectionGeneration?: number; frame: {
          type: string; requestId: string; command: { action: string; payload: { path: string; changedOnly: boolean } };
        } }) {
          if (cmd === "plugin:event|listen") { listeners.set(args.event, args.handler); return args.handler; }
          if (cmd === "plugin:event|unlisten" || cmd === "desktop_probe_remote_connections") return;
          if (cmd === "plugin:window|is_maximized") return false;
          if (cmd === "desktop_bootstrap_state") return { nodeId: "L", grantedScope: "local_owner", connected: true,
            protocolVersion: 1, productVersion: "1", acceptedFeatures: [] };
          if (cmd === "desktop_remote_nodes_list") return [remote];
          if (args.frame.type !== "command") return;
          const { requestId, command: { action, payload } } = args.frame;
          const isR = args.nodeId === "R";
          const data = action === "session_list" ? { sessions: [isR ? remoteRow : row] }
            : action === "session_history_page" ? {
              sessionId: "s", generation: isR ? "gR" : "g",
              items: isR ? [] : [{
                itemKey: "hist-diff", kind: "file_diff", text: "", turnIndex: 1, mergeMode: "replace", isComplete: true,
                stamp: { generation: "g", anchorSeq: 1, eventSeq: 1 },
                fileDiff: { files: [{ path: "src/snap.ts", kind: "update", preview: "@@ -1 +1 @@\n-hist-old\n+hist-new", truncated: false }] },
              }],
              boundarySeq: isR ? 0 : 1, persistedWatermarkSeq: isR ? 0 : 1, nextCursorTurn: null, nextContinuation: null,
              firstTurn: isR ? null : 1, lastTurn: isR ? null : 1, firstTurnComplete: true, lastTurnComplete: true, hasWriteGap: false,
            }
            : action === "session_subagents_list" ? { sessionId: "s", generation: isR ? "gR" : "g", subagents: [] }
            : action === "workspace_files_list" ? list(payload.changedOnly, args.nodeId)
            : { sessionId: "s", path: payload.path, content: isR ? "remote-file" : "plain-file", byteLen: 10, isBinary: false, exceedsSizeLimit: false };
          const reply = () => deliver({ type: "command_result", requestId, outcome: { status: "ok", response: { action, data } } }, args.nodeId, args.connectionGeneration);
          if (!isR && mode === "delay" && action === "workspace_files_list") release = reply;
          else reply();
        },
      },
    });
  });
  await page.goto("/");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const stage = page.locator(".stage");
  const tab = (name: string) => stage.getByRole("tab", { name, exact: true });
  const probe = (command = "") => page.evaluate(value =>
    (window as typeof window & { filesProbe(mode: string): boolean[] }).filesProbe(value), command);
  await button("Atlas").click();
  await expect(page.locator(".chat-resume-hint")).toBeVisible();
  expect(await probe()).toEqual([]);
  if (page.viewportSize()!.width < 640) {
    await button("打开协作区").click();
    await stage.getByRole("button", { name: "文件", exact: true }).click();
  } else await button("文件").click();
  async function refresh(mode: string) {
    await probe(mode);
    await button("刷新文件清单").click();
  }
  return { stage, button, tab, probe, refresh, errors };
}

for (const width of [1280, 390]) test.describe(String(width), () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });
  test("IVW-005 清单三态、截断与行数独立，普通文件仍可读、可引用", async ({ page }) => {
    const { stage, button, tab, probe, refresh, errors } = await open(page);
    await expect(stage).toContainText("无法取得工作区变更清单");
    await expect(stage).toContainText("清单已截断");
    await expect(stage).toContainText("共 7 个文件");
    await tab("变更").click();
    await expect(stage).toContainText("无法取得工作区变更清单");
    await expect(stage).not.toContainText("暂无变更文件");
    await tab("全部").click();
    await page.getByLabel("筛选文件").fill("plain");
    expect(await probe()).toEqual([false, true]);
    await button("src/plain.ts").click();
    await expect(stage.locator(".code")).toContainText("plain-file");
    await expect(page.getByRole("searchbox", { name: "筛选文件" })).toHaveCount(0);
    await button("返回文件列表").click();
    await expect(page.getByLabel("筛选文件")).toHaveValue("plain");
    await page.getByLabel("筛选文件").fill("");
    await tab("变更").click();
    await refresh("unknown");
    await expect(stage).toContainText("变更状态未知");
    await expect(stage).not.toContainText("暂无变更文件");
    await refresh("truncated");
    await expect(stage).toContainText("清单已截断");
    await expect(stage).not.toContainText("暂无变更文件");
    await refresh("clean");
    await expect(stage).toContainText("暂无变更文件");
    await refresh("stats");
    await expect(button("src/change.ts")).toContainText("+5");
    await expect(button("src/change.ts")).not.toContainText("-0");
    await refresh("invalid");
    await expect(stage).toContainText("文件清单格式错误");
    await expect(stage).not.toContainText("暂无变更文件");
    await refresh("delay");
    await expect(stage).toContainText("正在读取清单");
    await probe("unavailable");
    await tab("全部").click();
    await expect(stage).toContainText("无法取得工作区变更清单");
    await probe("release");
    await expect(stage).not.toContainText("stale.ts");
    await expect(stage).toContainText("无法取得工作区变更清单");
    await button("引用文件 · src/plain.ts").click();
    await expect(button("@src/plain.ts")).toBeVisible();
    expect(errors).toEqual([]);
  });

  test("IVW-005 迟到工作区清单不覆盖已打开历史差异快照，且跨节点同名会话严格隔离", async ({ page }) => {
    const { stage, button, probe, refresh, errors } = await open(page);
    // 1) 在本机 L 发起延迟刷新的清单请求，随即打开历史差异快照并释放旧清单：历史快照不被覆盖
    await refresh("delay");
    await expect(stage).toContainText("正在读取清单");
    if (width === 390) await stage.getByRole("button", { name: "关闭协作区" }).click();
    const diffCard = page.locator(".reader details.diff-card").first();
    if ((await diffCard.getAttribute("open")) === null) await diffCard.locator("summary").click();
    await button("审阅快照 · src/snap.ts").click();
    await expect(stage).toContainText("历史轮次快照");
    await expect(stage.locator(".code")).toContainText("hist-new");
    await probe("release");
    await expect(stage).toContainText("历史轮次快照");
    await expect(stage.locator(".code")).toContainText("hist-new");
    await expect(stage).not.toContainText("stale.ts");

    // 2) 在本机 L 再次挂起延迟清单，切换到远端节点 R 的同名会话(sessionId="s")，再放行 L 旧清单：R 清单零污染
    await probe("clean");
    if (width === 390) await stage.getByRole("button", { name: "关闭协作区" }).click();
    else await button("文件").click();
    if (width === 390) {
      await button("打开协作区").click();
      await stage.getByRole("button", { name: "文件", exact: true }).click();
    }
    await refresh("delay");
    if (width === 390) {
      await stage.getByRole("button", { name: "关闭协作区" }).click();
      await button("返回列表").click();
    }
    await button("切换节点").click();
    await page.locator(".node-popover").getByRole("region", { name: "远端R", exact: true }).getByRole("button", { name: "远端R", exact: true }).click();
    await button("RemoteAtlas").click();
    if (width === 390) {
      await button("打开协作区").click();
      await stage.getByRole("button", { name: "文件", exact: true }).click();
    } else await button("文件").click();
    await expect(button("src/remote-only.ts")).toBeVisible();
    await probe("release");
    await expect(button("src/remote-only.ts")).toBeVisible();
    await expect(button("stale.ts")).toHaveCount(0);
    await expect(stage).not.toContainText("stale.ts");
    expect(errors).toEqual([]);
  });
});
