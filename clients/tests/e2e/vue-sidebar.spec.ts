import { expect, test, type Page } from "@playwright/test";

const paths = ["C:\\work\\app", "D:\\work\\app", "\\\\server\\share\\app", "/a/sub/app", "/b/sub/app"];

async function setup(page: Page, width = 1280) {
  await page.setViewportSize({ width, height: width === 390 ? 600 : 800 });
  const errors: string[] = [];
  page.on("pageerror", () => errors.push("pageerror"));
  page.on("console", message => { if (message.type() === "error") errors.push("console"); });
  async function check() {
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth &&
      [...document.querySelectorAll("aside")].every(side => side.scrollWidth <= side.clientWidth))).toBe(true);
    expect(errors).toEqual([]);
  }
  await page.addInitScript(directories => {
    const callbacks = new Map<number, (event: unknown) => void>();
    const listeners = new Map<string, number>();
    const emit = (name: string, payload: unknown) => callbacks.get(listeners.get("auriga://" + name)!)!({ payload });
    const remote = { nodeId: "R", label: "远端", status: "connected", grantedScope: "remote_client",
      connectionGeneration: 1, acceptedFeatures: [] };
    const rows = directories.flatMap((workspacePath, i) =>
      Array.from({ length: [4, 3, 1, 1, 1][i] ?? 1 }, (_, j) => ({
        workspacePath, harnessId: "custom", generation: "g", sessionId: i + "-" + j, title: "Demo" + i + j,
        isRunning: i === 0 && j < 3, pendingApprovals: i === 1 && !j || i === 0 && j === 1 ? 1 : 0,
      })));
    const calls: string[] = [];
    let watch = "";
    Object.assign(window, {
      sidebarProbe(finish: boolean) {
        if (finish) emit("server-frame", { type: "watch_update", subscriptionId: watch, revision: 1,
          state: { topic: "sessions_summary", snapshot: rows.map(r => r.sessionId === "0-2" ? { ...r, isRunning: false } : r) } });
        return calls;
      },
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(handler: (data: unknown) => void) {
          callbacks.set(callbacks.size + 1, handler);
          return callbacks.size;
        },
        async invoke(cmd: string, args: { event: string; handler: number; nodeId?: string;
          frame: { type: string; subscriptionId: string; target: { kind: string }; requestId: string;
            command: { action: string; payload: { sessionId: string; workspacePath?: string; includeArchived?: boolean } } } }) {
          if (cmd === "plugin:event|listen") {
            listeners.set(args.event, args.handler);
            return args.handler;
          }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { ...remote, nodeId: "L", grantedScope: "local_owner", connected: true };
          if (cmd === "desktop_remote_nodes_list") return [remote, { ...remote, nodeId: "N", label: "通知端", grantedScope: "remote_notifier" }];
          const f = args.frame;
          if (!args.nodeId && f.type === "subscribe" && f.target.kind === "watch") watch = f.subscriptionId;
          if (f.type !== "command") return;
          const { action, payload } = f.command;
          calls.push(action + "/" + (payload.workspacePath ?? payload.sessionId ?? ""));
          const { sessionId } = payload;
          const data = action === "session_list" ? { sessions: payload.includeArchived
            ? [{ ...rows[3], archived: true, title: "Stored", sessionId: "arch" }] : rows }
            : action === "harness_config_list" ? { harnesses: [{ harnessId: "custom", enabled: true,
              capabilities: { supportsExternalSessions: true, supportsExternalPreview: true } }] }
            : action === "session_subagents_list" ? { sessionId, generation: "g", subagents: [] }
            : action === "session_history_page" ? { sessionId, generation: "g", persistedWatermarkSeq: 1, boundarySeq: 1, firstTurnComplete: true, lastTurnComplete: true,
              nextCursorTurn: null, hasWriteGap: false, items: sessionId === "0-0" ? [{
                itemKey: "q", stamp: { generation: "g", anchorSeq: 1, eventSeq: 1 }, kind: "elicitation_card",
                text: "", turnIndex: 1, elicitationCard: { elicitationId: "q", status: "pending", questions: [] },
              }] : [] }
            : { sessionId, files: [], sessions: [], truncated: false, nextCursor: null };
          const frame = { type: "command_result", requestId: f.requestId, outcome: { status: "ok", response: { action, data } } };
          if (args.nodeId) emit("remote-server-frame", { nodeId: args.nodeId, frame });
          else emit("server-frame", frame);
        },
      },
    });
  }, paths);
  await page.goto("http://127.0.0.1:4175");
  const manage = (name: string) => page.getByRole("region", { name }).getByRole("button", { name: "管理会话" });
  await expect(manage("通知端")).toHaveCount(0);
  await manage("本机").click();
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const probe = (finish = false) => page.evaluate(value => (window as Window & {
    sidebarProbe(finish: boolean): string[]
  }).sidebarProbe(value), finish);
  return { check, manage, button, probe, search: page.getByLabel("搜索当前节点"), folders: page.locator(".folder") };
}

test("VSBR-001 目录、搜索与原路径", async ({ page }) => {
  const { check, button, probe, search, folders } = await setup(page);
  await expect(folders).toHaveText(["C:/work/app", "D:/work/app", "share/app", "a/sub/app", "b/sub/app"]);
  await expect(button("Demo03")).toHaveCount(0);
  await check();
  await button("再显示 1 条").click();
  await expect(button("Demo03")).toBeVisible();
  await button("收起").click();
  const pin = button("置顶目录 · " + paths[1]);
  await pin.click();
  await expect(folders.first()).toHaveAttribute("title", paths[1]!);
  await pin.click();
  await folders.first().click();
  await button("全部收合").click();
  await search.fill("Demo03");
  await expect(button("Demo03")).toBeVisible();
  await search.fill("missing");
  await expect(page.getByText("没有匹配的会话")).toBeVisible();
  await search.clear();
  await expect(page.locator("aside .row")).toHaveCount(0);
  await button("全部展开").click();
  await button("在此新建会话 · " + paths[1]).click();
  await expect(page.getByLabel("工作目录")).toHaveValue(paths[1]!);
  await button("取消").click();
  await button("目录更多 · " + paths[1]).click();
  await button("浏览 / 导入外部会话…").click();
  await expect.poll(() => probe()).toContain("external_sessions_list/" + paths[1]);
  expect((await probe()).some(c => c.startsWith("session_create"))).toBe(false);
  await check();
});

test("VSBR-002 当前和后台状态，摘要更新不切换", async ({ page }) => {
  const { check, button, probe } = await setup(page);
  await button("状态优先级").click();
  await expect(page.locator("aside h3")).toHaveText(["待介入 · 1", "运行 · 3", "已完成 · 6"]);
  expect((await probe()).filter(c => c.startsWith("session_history"))).toEqual([]);
  await button("Demo00").click();
  await expect(button("Demo00")).toContainText("待回答 1");
  await expect(button("Demo01")).toContainText("运行中");
  await expect(button("Demo01")).toContainText("custom");
  await expect(button("Demo01")).toContainText("本机 · C:/work/app");
  await button("待介入").click();
  await expect(page.locator("aside .row")).toHaveCount(2);
  await button("运行").click();
  await button("Demo02").click();
  await probe(true);
  await expect(button("Demo02")).toContainText("已完成");
  await expect(button("Demo02")).toHaveAttribute("aria-current", "true");
  await expect(button("Demo01")).toBeVisible();
  await button("待介入").click();
  await expect(button("Demo00")).toHaveAttribute("aria-current", "true");
  await button("已完成").click();
  await expect(page.locator("aside .row")).toHaveCount(7);
  await button("全部").click();
  await expect(page.locator("aside .row")).toHaveCount(10);
  await check();
});

for (const width of [1280, 390]) test("VSBR-003 节点、归档和命令 " + width, async ({ page }) => {
  const { check, button, folders, manage, search, probe } = await setup(page, width);
  await check();
  const pin = button("置顶目录 · " + paths[0]);
  await pin.click();
  await folders.first().click();
  await button("返回摘要").click();
  await manage("远端").click();
  await expect(pin).toHaveAttribute("aria-pressed", "false");
  await expect(button("Demo00")).toBeVisible();
  await button("返回摘要").click();
  await manage("本机").click();
  await expect(pin).toHaveAttribute("aria-pressed", "true");
  await expect(button("Demo00")).toHaveCount(0);
  for (const view of ["层级树", "状态优先级"]) {
    await button(view).click();
    await button("已归档").click();
    await expect(button("全部")).toHaveCount(0);
    await button("已归档").click();
    await expect(button(view)).toHaveAttribute("aria-pressed", "true");
    await check();
  }
  await button("层级树").click();
  await button("运行").click();
  await search.fill("missing");
  for (const title of ["Demo03", "Stored"]) {
    await page.keyboard.press("Control+k");
    const input = page.getByRole("combobox", { name: "搜索命令" });
    await input.fill(title);
    await expect(page.getByRole("option")).toHaveCount(1);
    await input.press("Enter");
    await expect(page.locator("section header strong")).toHaveText(title);
    if (width === 390) await button("返回列表").click();
    await expect(button(title)).toBeVisible();
    await check();
  }
  expect((await probe()).some(c => c.startsWith("harness"))).toBe(false);
  expect(await page.evaluate(() => [localStorage.length, sessionStorage.length,
    localStorage.getItem("auriga.vue.sidebarViewMode.v1")])).toEqual([1, 0, "hierarchy"]);
  await page.reload();
  await manage("本机").click();
  await expect(pin).toHaveAttribute("aria-pressed", "false");
  await check();
});
