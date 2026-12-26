import { expect, test, type Page } from "@playwright/test";
import type { SessionCreatedResult, SessionForkedResult, TimelineGenerationToken } from "@auriga/contract-client";

async function setup(page: Page) {
  const errors: string[] = [];
  page.on("pageerror", error => errors.push(error.name));
  page.on("console", event => { if (event.type() === "error") errors.push(event.type()); });
  await page.addInitScript(() => {
    const callbacks = new Map<number, (event: unknown) => void>();
    const events = new Map<string, number>();
    const emit = (name: string, payload: object) => callbacks.get(events.get("auriga://" + name)!)!({ payload });
    const remote = { nodeId: "R", label: "远端", connectionGeneration: 1, status: "connected",
      grantedScope: "remote_client", acceptedFeatures: [] };
    const source = { sessionId: "a", generation: "g", title: "Alpha", workspacePath: "/project", harnessId: "first",
      gitBranch: "main", capabilities: { supportsFork: true }, isRunning: false, archived: false,
      worktreePath: "/managed/alpha", isWorktree: true, worktreeCleaned: false };
    let rows = [source];
    let rejectNextFork = false;
    const calls: object[] = [];
    Object.assign(window, {
      isTauri: true, calls,
      revoke() { emit("remote-node-state", { ...remote, grantedScope: "remote_notifier", connectionGeneration: 2 }); },
      rejectNextFork(on: boolean) { rejectNextFork = on; },
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(fn: (e: unknown) => void) { callbacks.set(callbacks.size + 1, fn); return callbacks.size; },
        async invoke(cmd: string, args: { event: string; handler: number; nodeId?: string; connectionGeneration?: number;
          frame: { type: string; requestId: string; command: { action: string; payload: {
            sessionId: string; harnessId: string; includeArchived: boolean; archived: boolean; newBranch: string } } } }) {
          if (cmd === "plugin:event|listen") { events.set(args.event, args.handler); return args.handler; }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { ...remote, nodeId: "L", grantedScope: "local_owner", connected: true };
          if (cmd === "desktop_remote_nodes_list") return [remote];
          const f = args.frame;
          if (f.type !== "command") return;
          calls.push(f.command);
          const { action, payload } = f.command;
          const sessionId = payload.sessionId;
          const generation = sessionId === "a" ? "g" : "new";
          let data: object = {};
          switch (action) {
            case "session_list": data = { sessions: rows.filter(r => !r.archived || payload.includeArchived) }; break;
            case "harness_config_list": data = { harnesses: ["first", "other"].map(harnessId => ({ harnessId, enabled: true })) }; break;
            case "session_history_page":
              data = { sessionId, generation, nextCursorTurn: null, nextContinuation: null,
                boundarySeq: 2, persistedWatermarkSeq: 2, hasWriteGap: false,
                firstTurn: 1, lastTurn: 2, firstTurnComplete: true, lastTurnComplete: true,
                items: [1, 2].map(n => ({ kind: "assistant_message", itemKey: "k" + n, text: "reply-" + sessionId + n,
                  turnIndex: n, mergeMode: "replace", isComplete: n === 1, stamp: { generation, anchorSeq: n, eventSeq: n } })) };
              break;
            case "session_subagents_list": data = { sessionId, generation, subagents: [] }; break;
            case "workspace_files_list": data = { sessionId, truncated: false, files: [] }; break;
            case "session_fork":
            case "session_create":
              if (rejectNextFork) {
                rejectNextFork = false;
                const errFrame = { type: "command_result", requestId: f.requestId, outcome: { status: "err", category: "invalid_request", message: "branch conflict" } };
                if (args.nodeId) emit("remote-server-frame", { nodeId: args.nodeId, connectionGeneration: args.connectionGeneration, frame: errFrame });
                else emit("server-frame", errFrame);
                return;
              }
              rows.push({ ...source, sessionId: rows.length === 1 ? "b" : "c", generation: "new", title: rows.length === 1 ? "Beta" : "Gamma", gitBranch: payload.newBranch,
                harnessId: payload.harnessId || "first", worktreePath: "/managed/beta" });
              data = action === "session_fork" ? { sourceSessionId: sessionId, forkedSessionId: rows.at(-1)!.sessionId,
                generation: "new" as TimelineGenerationToken } satisfies SessionForkedResult
                : { sessionId: rows.at(-1)!.sessionId, generation: "new" as TimelineGenerationToken } satisfies SessionCreatedResult;
              break;
            case "session_archive":
              rows = rows.map(r => ({ ...r, archived: payload.archived }));
              data = { sessionId, archived: payload.archived };
              break;
            case "session_delete_hard": rows = []; data = { sessionId, deleted: true }; break;
          }
          const frame = { type: "command_result", requestId: f.requestId, outcome: { status: "ok", response: { action, data } } };
          if (args.nodeId) emit("remote-server-frame", { nodeId: args.nodeId, connectionGeneration: args.connectionGeneration, frame });
          else emit("server-frame", frame);
        },
      },
    });
  });
  await page.goto("http://127.0.0.1:4175");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  await button("切换节点").click();
  await page.locator(".node-popover").getByRole("region", { name: "远端", exact: true }).getByRole("button", { name: "远端", exact: true }).click();
  const calls = (action: string) => page.evaluate(name => (window as Window & {
    calls?: { action: string; payload: object }[];
  }).calls!.filter(c => c.action === name).map(c => c.payload), action);
  const check = async () => {
    expect(await page.evaluate(() => [document.documentElement, ...document.querySelectorAll('[role="dialog"]')]
      .every(el => el.scrollWidth <= el.clientWidth) && document.documentElement.scrollHeight <= innerHeight)).toBe(true);
    expect(errors).toEqual([]);
  };
  return { button, calls, check };
}

for (const width of [1280, 390]) test.describe(String(width), () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });
  test("VFRK-001 三入口、回退提示与源草稿", async ({ page }) => {
    const { button, calls, check } = await setup(page);
    await button("Alpha").click();
    await page.getByLabel("消息正文").fill("keep");
    await expect(button("派生当前会话")).toHaveCount(1);
    await button("派生当前会话").focus();
    await button("派生当前会话").press("Enter");
    await expect(page.getByText(/原生派生/)).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(button("派生当前会话")).toBeFocused();
    await button("工作区详情").click();
    await button("派生会话").click();
    await button("other").click();
    await expect(page.getByText(/不继承历史/)).toBeVisible();
    await button("取消").click();
    await page.keyboard.press("Control+k");
    await page.getByLabel("搜索命令").fill("派生会话");
    await page.getByRole("option").click();
    await page.getByLabel("新分支").fill("main");
    await expect(button("确认派生会话")).toBeDisabled();
    await page.getByLabel("新分支").fill("fork/test");
    await expect(button("确认派生会话")).toBeEnabled();
    await check();
    await button("确认派生会话").click();
    await expect(page.getByText("reply-b1")).toBeVisible();
    expect(await calls("session_fork")).toEqual([{ sessionId: "a", useWorktree: true, baseBranch: "main", newBranch: "fork/test" }]);
    expect(await calls("session_create")).toEqual([]);
    await button("返回列表").click();
    await button("Alpha").click();
    await expect(page.getByLabel("消息正文")).toHaveValue("keep");
    await expect(page.getByText("reply-a1")).toBeVisible();
    await check();
  });
  test("VFRK-002 目录预填、工作树校验和空白派生", async ({ page }) => {
    const { button, calls, check } = await setup(page);
    await button("在此新建会话 · /project").click();
    await expect(page.getByLabel("工作目录")).toHaveValue("/project");
    const tree = page.getByLabel("使用独立工作树");
    await expect(tree).not.toBeChecked();
    await button("first").click();
    await tree.check();
    for (const invalid of ["", "bad..name", "MAIN"]) {
      await page.getByLabel("新分支").fill(invalid);
      await expect(button("确认新建会话")).toBeDisabled();
    }
    await page.getByLabel("新分支").fill("feature/work");
    await check();
    await button("确认新建会话").click();
    await expect(button("Beta")).toBeVisible();
    expect(await calls("session_create")).toEqual([{ workspacePath: "/project", harnessId: "first", title: null,
      useWorktree: true, baseBranch: null, newBranch: "feature/work" }]);
    await button("Alpha").click();
    await button("工作区详情").click();
    await button("派生会话").click();
    // 原生派生与空白派生双模式锁定来源目录（只读展示 /project、无「使用独立工作树」开关，强制 useWorktree: true）
    await expect(page.getByRole("dialog")).toContainText("/project");
    await expect(page.getByLabel("使用独立工作树")).toHaveCount(0);
    // 宿主拒绝分支冲突：提示拒绝、零重发且不进入虚构会话
    await page.evaluate(() => (window as unknown as { rejectNextFork(on: boolean): void }).rejectNextFork(true));
    await page.getByLabel("新分支").fill("fork/conflict");
    await button("确认派生会话").click();
    await expect(page.getByText(/宿主拒绝/).first()).toBeVisible();
    expect(await calls("session_fork")).toEqual([{ sessionId: "a", useWorktree: true, baseBranch: "main", newBranch: "fork/conflict" }]);
    // 重开表单改选其他驱动走空白派生，核验显式 baseBranch 透传且零隐式模型/权限覆写
    await button("工作区详情").click();
    await button("派生会话").click();
    await button("other").click();
    await page.getByLabel("新分支").fill("fork/other");
    await button("确认派生会话").click();
    await expect(page.getByText("reply-c1")).toBeVisible();
    expect((await calls("session_create"))[1]).toEqual({ workspacePath: "/project", harnessId: "other", title: null,
      useWorktree: true, baseBranch: "main", newBranch: "fork/other" });
    await check();
  });
  for (const label of ["归档", "彻底删除"]) test("VFRK-003 清理默认与复核 " + label, async ({ page }) => {
    const { button, calls, check } = await setup(page);
    const cleanup = page.getByLabel("同时清理受管工作树");
    const moreBtn = page.locator(".tree-leaf").filter({ hasText: "Alpha" }).locator(".row-more-btn");
    await moreBtn.click();
    await page.locator(".session-popover").getByRole("button", { name: label, exact: true }).click();
    await cleanup.check();
    await expect(page.getByRole("dialog")).toContainText("不可撤销");
    await page.keyboard.press("Escape");
    await moreBtn.click();
    await page.locator(".session-popover").getByRole("button", { name: label, exact: true }).click();
    await expect(cleanup).not.toBeChecked();
    await cleanup.check();
    await check();
    await button(label === "归档" ? "确认归档会话" : "确认彻底删除").click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    expect(await calls(label === "归档" ? "session_archive" : "session_delete_hard")).toEqual([
      { sessionId: "a", cleanupWorktree: true, ...(label === "归档" && { archived: true }) },
    ]);
    if (label === "归档") {
      await button("归档").click();
      await button("Alpha").click();
      await expect(button("派生会话")).toHaveCount(0);
      await button("恢复会话").click();
      await expect(cleanup).toHaveCount(0);
      await button("取消").click();
    }
    await check();
  });
  test("VFRK-001 失权后弹窗关闭", async ({ page }) => {
    const { button, calls } = await setup(page);
    await button("Alpha").click();
    await button("工作区详情").click();
    await button("派生会话").click();
    await page.getByLabel("新分支").fill("fork/new");
    await page.evaluate(() => (window as Window & { revoke?(): void }).revoke!());
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(page.getByRole("region", { name: "远端" })).toContainText("无会话读取权限");
    expect(await calls("session_fork")).toEqual([]);
  });

  test("VFRK-003 清理确认框勾选后提交前撤权：弹窗关闭且零写请求", async ({ page }) => {
    const { calls } = await setup(page);
    const cleanup = page.getByLabel("同时清理受管工作树");
    const moreBtn = page.locator(".tree-leaf").filter({ hasText: "Alpha" }).locator(".row-more-btn");
    await moreBtn.click();
    await page.locator(".session-popover").getByRole("button", { name: "归档", exact: true }).click();
    await cleanup.check();
    await expect(cleanup).toBeChecked();
    await page.evaluate(() => (window as Window & { revoke?(): void }).revoke!());
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(page.getByRole("region", { name: "远端" })).toContainText("无会话读取权限");
    expect(await calls("session_archive")).toEqual([]);
    expect(await calls("session_delete_hard")).toEqual([]);
  });
});
