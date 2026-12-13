import { expect, test, type Page } from "@playwright/test";
import { readFileSync } from "node:fs";

const version = JSON.parse(readFileSync("apps/desktop-workbench/package.json", "utf8")).version;
async function setup(page: Page) {
  const errors: string[] = [];
  page.on("pageerror", () => errors.push("page"));
  page.on("console", e => { if (e.type() === "error" || e.text().includes("private-marker")) errors.push("console"); });
  await page.addInitScript(() => {
    const handlers = new Map<number, (event: unknown) => void>();
    const events = new Map<string, number>();
    const emit = (name: string, payload: object) => handlers.get(events.get("auriga://" + name)!)!({ payload });
    const remote = { nodeId: "R", label: "远端", connectionGeneration: 1, addedAtMs: 10, status: "connected",
      grantedScope: "remote_client", acceptedFeatures: [] };
    const source = { sessionId: "a", generation: "g", title: "Alpha", workspacePath: "/project", harnessId: "first",
      gitBranch: "main", capabilities: { supportsFork: true }, isRunning: false, archived: false,
      worktreePath: "/managed/alpha", isWorktree: true, worktreeCleaned: false };
    const calls: object[] = [];
    const writes: string[] = [];
    let deny = false;
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (text: string) => {
      if (deny) throw Error("private-marker");
      writes.push(text);
    } } });
    Object.assign(window, {
      isTauri: true,
      settingsProbe(mode: string) {
        if (mode === "deny") deny = true;
        if (mode === "replace") emit("remote-node-state", { ...remote, connectionGeneration: 2, addedAtMs: 20 });
        return { calls, writes, storage: localStorage.length + sessionStorage.length };
      },
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(fn: (e: unknown) => void) { handlers.set(handlers.size + 1, fn); return handlers.size; },
        async invoke(cmd: string, args: { event: string; handler: number; nodeId?: string;
          frame: { type: string; requestId: string; command: { action: string; payload: object } } }) {
          if (cmd === "plugin:event|listen") { events.set(args.event, args.handler); return args.handler; }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { ...remote, nodeId: "L", grantedScope: "local_owner",
            productVersion: "2.1.4", protocolVersion: 1, connected: true };
          if (cmd === "desktop_remote_nodes_list") return [remote, { ...remote, nodeId: "N", label: "通知端", grantedScope: "remote_notifier" }];
          const f = args.frame;
          if (f.type !== "command") return;
          calls.push({ node: args.nodeId ?? "L", ...f.command });
          const { action } = f.command;
          const data = action === "session_list" ? { sessions: [source] }
            : action === "harness_config_list" ? { harnesses: [{ harnessId: "first", enabled: true }] }
            : action === "session_history_page" ? { sessionId: "a", generation: "g", nextCursorTurn: null,
              persistedWatermarkSeq: 0, hasWriteGap: false, items: [] }
            : action === "session_subagents_list" ? { sessionId: "a", generation: "g", subagents: [] }
            : { sessionId: "new", generation: "new" };
          const frame = { type: "command_result", requestId: f.requestId, outcome: { status: "ok", response: { action, data } } };
          if (args.nodeId) emit("remote-server-frame", { nodeId: args.nodeId, frame });
          else emit("server-frame", frame);
        },
      },
    });
  });
  await page.goto("http://127.0.0.1:4175");
  const probe = (mode = "") => page.evaluate(key => (window as Window & { settingsProbe(mode: string): {
    calls: { node: string; action: string; payload: object }[]; writes: string[]; storage: number } }).settingsProbe(key), mode);
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const region = (name: string) => page.getByRole("region", { name, exact: true });
  const enter = (name: string) => region(name).getByRole("button", { name: "管理会话" }).click();
  const settings = (name: string) => region(name).getByRole("button", { name: "设置" }).click();
  const check = async () => {
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth &&
      [...document.querySelectorAll('[role="dialog"], .page')].every(el => el.scrollWidth <= el.clientWidth))).toBe(true);
    expect((await probe()).storage).toBe(0);
    expect(errors).toEqual([]);
  };
  return { button, enter, probe, settings, check };
}

for (const width of [1280, 390]) test.describe(String(width), () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });

  test("VSET-001 初始关闭、预勾选和逐次取消", async ({ page }) => {
    const { button, enter, probe, settings, check } = await setup(page);
    const selected = page.getByLabel("使用独立工作树", { exact: true });
    const policy = page.getByRole("switch");
    await enter("本机");
    await button("新建会话").click();
    await expect(selected).not.toBeChecked();
    await button("取消").click();
    await button("返回摘要").click();
    await settings("远端");
    const before = await probe();
    await policy.click();
    await expect(policy).toBeChecked();
    expect(await probe()).toEqual(before);
    await button("本机").click();
    await expect(policy).not.toBeChecked();
    await button("关闭设置").click();
    await enter("远端");
    const open = async () => {
      await button("在此新建会话 · /project").click();
      await expect(selected).toBeChecked();
      await button("first").click();
    };
    const submit = button("确认新建会话");
    await open();
    await expect(submit).toBeDisabled();
    await page.getByLabel("新分支").fill("../bad");
    await expect(submit).toBeDisabled();
    await button("取消").click();
    await open();
    await selected.uncheck();
    await submit.click();
    await open();
    await page.getByLabel("新分支").fill("work/topic");
    await submit.click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    const calls = (await probe()).calls.filter(c => c.action === "session_create");
    const base = { workspacePath: "/project", harnessId: "first", title: null };
    expect(calls.map(c => [c.node, c.payload])).toEqual([["R", base], ["R", { ...base,
      useWorktree: true, newBranch: "work/topic", baseBranch: null }]]);
    await button("Alpha").click();
    await button("派生会话").click();
    await expect(selected).toHaveCount(0);
    await expect(page.getByLabel("新分支")).toBeVisible();
    await button("取消").click();
    await button("归档").click();
    await expect(page.getByRole("checkbox")).not.toBeChecked();
    await button("取消").click();
    await button("返回列表").click();
    await button("返回摘要").click();
    await probe("replace");
    await settings("远端");
    await expect(policy).not.toBeChecked();
    await policy.click();
    await check();
    await page.reload();
    await settings("远端");
    await expect(policy).not.toBeChecked();
  });

  test("VSET-001 同节点新窗口不继承", async ({ page, context }) => {
    const current = await setup(page);
    await current.settings("本机");
    const policy = page.getByRole("switch");
    await policy.click();
    const other = await context.newPage();
    try {
      const second = await setup(other);
      await second.settings("本机");
      await expect(other.getByRole("switch")).not.toBeChecked();
      await expect(policy).toBeChecked();
      await second.check();
      await current.check();
    } finally { await other.close(); }
  });

  test("VSET-002 面板与键盘隔离", async ({ page }) => {
    const { button, enter, check } = await setup(page);
    await enter("本机");
    await button("Alpha").click();
    const input = page.getByLabel("消息正文");
    const side = page.locator(".sidebar");
    const stage = page.locator(".stage");
    await input.fill("draft");
    await expect(button("跟随")).toBeVisible();
    for (const flags of [{ repeat: true }, { isComposing: true }, { keyCode: 229 }]) {
      for (const key of ["j", "b"]) await input.dispatchEvent("keydown", { key, ctrlKey: true, ...flags });
    }
    await expect(stage).toHaveCount(0);
    await expect(side).toHaveCount(width === 390 ? 0 : 1);
    for (const key of ["Control", "Meta"]) {
      await page.keyboard.press(key + "+b");
      await expect(side).toHaveCount(0);
      await page.keyboard.press(key + "+j");
      await expect(stage).toBeVisible();
      await page.keyboard.press(key + "+j");
      await expect(stage).toHaveCount(0);
      await page.keyboard.press(key + "+b");
      await expect(side).toHaveCount(width === 390 ? 0 : 1);
    }
    await button("设置").click();
    await button("快捷键").click();
    await expect(page.getByText("切换协作区")).toBeVisible();
    await page.keyboard.press("Control+j");
    await page.keyboard.press("Control+b");
    await expect(side).toHaveCount(width === 390 ? 0 : 1);
    await expect(stage).toHaveCount(0);
    await button("关闭设置").click();
    await expect(input).toHaveValue("draft");
    await page.keyboard.press("Control+b");
    await button("返回列表").click();
    await expect(button("Alpha")).toBeVisible();
    await check();
  });

  test("VSET-003 权限、通知和版本摘要", async ({ page }) => {
    const { button, settings, probe, check } = await setup(page);
    await settings("本机");
    const dialog = page.getByRole("dialog");
    await expect(dialog).toContainText("全局用量不可用");
    await expect(dialog).toContainText("防休眠");
    await button("通知").click();
    await expect(dialog).toContainText("无法读取");
    await button("关于").click();
    expect((await probe()).writes).toEqual([]);
    await button("复制信息").click();
    await expect(page.getByRole("status")).toContainText("已复制");
    expect((await probe("deny")).writes).toEqual(["Auriga 前端版本 · " + version + "\n宿主版本 · 2.1.4\n许可 · Apache-2.0"]);
    await button("复制信息").click();
    await expect(page.getByRole("status")).toContainText("复制失败");
    await button("通知端").click();
    await button("关于").click();
    await expect(dialog).toContainText("未提供");
    await button("通知").click();
    await expect(dialog).toContainText("仅可转发通知");
    await expect(button("通用")).toHaveCount(0);
    await button("快捷键").click();
    await expect(dialog).not.toContainText("命令中心");
    await expect(dialog).not.toContainText("工作区文件");
    await page.keyboard.press("Control+j");
    await page.keyboard.press("Control+k");
    await expect(page.getByRole("dialog")).toHaveCount(1);
    expect((await probe()).calls.every(c => c.action === "session_list" && c.node !== "N")).toBe(true);
    await check();
  });
});
