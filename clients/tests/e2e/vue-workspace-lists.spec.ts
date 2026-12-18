import { expect, test, type Page } from "@playwright/test";
import type { WorkspaceFileEntryWire } from "@auriga/contract-client";

async function open(page: Page) {
  const errors: string[] = [];
  page.on("console", msg => { if (msg.type() === "error") errors.push(msg.type()); });
  page.on("pageerror", err => errors.push(err.name));
  await page.addInitScript(() => {
    const listeners = new Map<string, number>();
    const callbacks = new Map<number, (data: object) => void>();
    const deliver = (payload: object) => callbacks.get(listeners.get("auriga://server-frame")!)!({ payload });
    const row = { sessionId: "s", title: "Atlas", generation: "g", isRunning: false };
    const requested: boolean[] = [];
    let mode = "unavailable";
    let release: (() => void) | undefined;
    function list(changedOnly: boolean) {
      requested.push(changedOnly);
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
        async invoke(cmd: string, args: { event: string; handler: number; frame: {
          type: string; requestId: string; command: { action: string; payload: { path: string; changedOnly: boolean } };
        } }) {
          if (cmd === "plugin:event|listen") { listeners.set(args.event, args.handler); return args.handler; }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { nodeId: "L", grantedScope: "local_owner", connected: true,
            protocolVersion: 1, productVersion: "1", acceptedFeatures: [] };
          if (cmd === "desktop_remote_nodes_list") return [];
          if (args.frame.type !== "command") return;
          const { requestId, command: { action, payload } } = args.frame;
          const data = action === "session_list" ? { sessions: [row] }
            : action === "session_history_page" ? { sessionId: "s", generation: "g", items: [],
              boundarySeq: 0, persistedWatermarkSeq: 0, nextCursorTurn: null, nextContinuation: null,
              firstTurn: null, lastTurn: null, firstTurnComplete: true, lastTurnComplete: true, hasWriteGap: false }
            : action === "session_subagents_list" ? { sessionId: "s", generation: "g", subagents: [] }
            : action === "workspace_files_list" ? list(payload.changedOnly)
            : { sessionId: "s", path: payload.path, content: "plain-file", byteLen: 10, isBinary: false, exceedsSizeLimit: false };
          const reply = () => deliver({ type: "command_result", requestId, outcome: { status: "ok", response: { action, data } } });
          if (mode === "delay" && action === "workspace_files_list") release = reply;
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
});
