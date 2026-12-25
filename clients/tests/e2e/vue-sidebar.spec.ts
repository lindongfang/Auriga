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
        async invoke(cmd: string, args: { event: string; handler: number; nodeId?: string; connectionGeneration?: number;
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
          const generation = sessionId === "0-0" ? "g" : null;
          const data = action === "session_list" ? { sessions: payload.includeArchived
            ? [{ ...rows[3], archived: true, title: "Stored", sessionId: "arch" }] : rows }
            : action === "harness_config_list" ? { harnesses: [{ harnessId: "custom", enabled: true,
              capabilities: { supportsExternalSessions: true, supportsExternalPreview: true } }] }
            : action === "session_subagents_list" ? { sessionId, generation, subagents: [] }
            : action === "session_history_page" ? { sessionId, generation,
              boundarySeq: generation ? 1 : 0, persistedWatermarkSeq: generation ? 1 : 0,
              firstTurn: generation ? 1 : null, lastTurn: generation ? 1 : null, firstTurnComplete: true, lastTurnComplete: true,
              nextCursorTurn: null, nextContinuation: null, hasWriteGap: false, items: generation ? [{
                itemKey: "q", stamp: { generation: "g", anchorSeq: 1, eventSeq: 1 }, kind: "elicitation_card",
                mergeMode: "replace", isComplete: true,
                text: "", turnIndex: 1, elicitationCard: { elicitationId: "q", status: "pending", questions: [] },
              }] : [] }
            : { sessionId, files: [], sessions: [], truncated: false, nextCursor: null };
          const frame = { type: "command_result", requestId: f.requestId, outcome: { status: "ok", response: { action, data } } };
          if (args.nodeId) emit("remote-server-frame", { nodeId: args.nodeId, connectionGeneration: args.connectionGeneration, frame });
          else emit("server-frame", frame);
        },
      },
    });
  }, paths);
  await page.goto("http://127.0.0.1:4175");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  await button("切换节点").click();
  const pop = page.locator(".node-popover");
  await expect(pop.getByText("筛选运行环境节点")).toBeVisible();
  await expect(pop.locator(".node-local-tag")).toHaveText("本地");
  await expect(pop.locator(".node-entry.current .node-state")).toHaveText(/^\d+$/);
  await expect(button("刷新列表")).toHaveCount(0);
  expect(await page.evaluate(() => {
    const side = document.querySelector("aside.sidebar")!.getBoundingClientRect();
    const box = document.querySelector(".node-popover")!.getBoundingClientRect();
    const hit = document.elementFromPoint(box.right - 12, box.top + 24);
    return box.left >= side.left && box.right <= side.right && !!hit && document.querySelector(".node-popover")!.contains(hit);
  })).toBe(true);
  await expect(pop.getByRole("region", { name: "通知端", exact: true }).getByRole("button", { name: "通知端", exact: true })).toHaveCount(0);
  await button("切换节点").click();
  const switchNode = async (name: string) => {
    if (!(await pop.isVisible())) await button("切换节点").click();
    await pop.getByRole("region", { name, exact: true }).getByRole("button", { name, exact: true }).click();
  };
  const probe = (finish = false) => page.evaluate(value => (window as typeof window & {
    sidebarProbe(finish: boolean): string[]
  }).sidebarProbe(value), finish);
  return { check, switchNode, button, probe, search: page.getByLabel("搜索当前节点"), folders: page.locator(".folder") };
}

for (const width of [1280, 390]) test(`VSBR-001 目录、恰好3条无展开、取消置顶复序、搜索与原路径 ${width}`, async ({ page }) => {
  const { check, button, probe, search, folders } = await setup(page, width);
  await expect(folders).toHaveText(["C:/work/app", "D:/work/app", "share/app", "a/sub/app", "b/sub/app"]);
  await expect(button("Demo03")).toHaveCount(0);
  // 恰好 3 条会话的目录（D:\work\app）直接显示全部 3 条，不显示「再显示 … 条」展开控件
  await expect(button("Demo10")).toBeVisible();
  await expect(button("Demo11")).toBeVisible();
  await expect(button("Demo12")).toBeVisible();
  await expect(page.getByRole("button", { name: /^再显示 \d+ 条$/ })).toHaveCount(1);
  // 非 Git 且空闲会话（如 Demo11 / Demo20）同样保持原型两行结构与行高，不退化成单行
  const idleRow = button("Demo11");
  const runningRow = button("Demo00");
  await expect(idleRow.locator(".leaf-r2 .leaf-branch")).toContainText("—");
  const [idleBox, runningBox] = await Promise.all([idleRow.boundingBox(), runningRow.boundingBox()]);
  expect(idleBox && runningBox && Math.abs(idleBox.height - runningBox.height)).toBeLessThan(2);
  await check();
  await button("再显示 1 条").click();
  await expect(button("Demo03")).toBeVisible();
  await button("收起").click();
  const pin = button("置顶目录 · " + paths[1]);
  await pin.click();
  await expect(folders.first()).toHaveAttribute("title", paths[1]!);
  // 取消置顶后精确断言恢复普通排序（C:\work\app 回到首位）
  await pin.click();
  await expect(folders.first()).toHaveAttribute("title", paths[0]!);
  await folders.first().click();
  await button("全部收合").click();
  await search.fill("Demo03");
  await expect(button("Demo03")).toBeVisible();
  await search.fill("missing");
  await expect(page.getByText("没有匹配的会话")).toBeVisible();
  await search.clear();
  await expect(page.locator("aside .row")).toHaveCount(0);
  await button("全部展开").click();
  await page.locator("aside .tree-leaf").first().getByRole("button", { name: "会话行快捷菜单", exact: true }).click();
  await expect(page.locator(".session-popover .pop-item")).toHaveText(["重命名", "Fork", "归档", "彻底删除"]);
  await page.keyboard.press("Escape");
  await expect(page.locator(".session-popover")).toHaveCount(0);
  await button("在此新建会话 · " + paths[1]).click();
  await expect(page.getByLabel("工作目录")).toHaveValue(paths[1]!);
  await button("取消").click();
  await button("目录更多 · " + paths[1]).click();
  await button("浏览 / 导入外部会话…").click();
  await expect.poll(() => probe()).toContain("external_sessions_list/" + paths[1]);
  expect((await probe()).some(c => c.startsWith("session_create"))).toBe(false);
  await check();
});

for (const width of [1280, 390]) test(`VSBR-002 优先级分组、筛选、驱动图标对齐与当前会话保持 ${width}`, async ({ page }) => {
  const { check, button, probe } = await setup(page, width);
  await button("会话").click();
  await expect(page.getByRole("navigation", { name: "会话筛选" })).toHaveCount(0);
  await expect(page.locator("aside h3")).toHaveText(["待处理 · 1", "运行中 · 3", "空闲 · 6"]);
  expect((await probe()).filter(c => c.startsWith("session_history"))).toEqual([]);
  await button("Demo00").click();
  if (width === 390) await button("返回列表").click();
  await expect(page.locator("aside h3")).toHaveText(["待处理 · 2", "运行中 · 2", "空闲 · 6"]);
  await expect(button("Demo00")).toContainText("待回答 1");
  await expect(button("Demo01")).toContainText("运行中");
  await expect(button("Demo01")).toContainText("C:/work/app");
  await expect(button("Demo01")).not.toContainText("custom");
  // 驱动身份通过受控 HarnessIcon / title 展示并与行对齐
  await expect(button("Demo01").locator("svg")).toHaveCount(1);
  await page.locator(".stream-section-head").first().click();
  await expect(button("Demo00")).toHaveCount(0);
  if (width === 1280) await button("定位当前会话").click();
  else await page.locator(".stream-section-head").first().click();
  await expect(button("Demo00")).toBeVisible();
  await button("目录").click();
  await button("待处理").click();
  await expect(page.locator("aside .row")).toHaveCount(2);
  await button("运行中").click();
  await button("Demo02").click();
  await probe(true);
  await expect(page.locator("section header strong")).toHaveText("Demo02");
  if (width === 1280) {
    await expect(button("Demo02")).toContainText("空闲");
    await expect(button("Demo02")).toHaveAttribute("aria-current", "true");
    await expect(button("Demo01")).toBeVisible();
  } else {
    await button("返回列表").click();
    await expect(button("Demo01")).toBeVisible();
  }
  await button("待处理").click();
  if (width === 1280) await expect(button("Demo00")).toHaveAttribute("aria-current", "true");
  else await expect(button("Demo00")).toBeVisible();
  await button("空闲").click();
  await expect(page.locator("aside .row")).toHaveCount(7);
  await button("全部").click();
  await expect(page.locator("aside .row")).toHaveCount(9);
  await button("再显示 1 条").click();
  await expect(page.locator("aside .row")).toHaveCount(10);
  await check();
});

for (const width of [1280, 390]) test("VSBR-003 节点、双视图归档恢复、新窗口隔离、仅通知与命令 " + width, async ({ page, context }) => {
  const { check, button, folders, switchNode, search, probe } = await setup(page, width);
  await check();
  const pin = button("置顶目录 · " + paths[0]);
  await pin.click();
  await folders.first().click();
  await switchNode("远端");
  await expect(pin).toHaveAttribute("aria-pressed", "false");
  await expect(button("Demo00")).toBeVisible();
  await switchNode("本机");
  await expect(pin).toHaveAttribute("aria-pressed", "true");
  await expect(button("Demo00")).toHaveCount(0);
  // 树(目录)与优先级(会话)双视图分别进归档后重载恢复最后选择的普通视图
  for (const [view, storageVal] of [["会话", "priority"], ["目录", "hierarchy"]] as const) {
    await button(view).click();
    await button("归档").click();
    await expect(button("全部")).toHaveCount(0);
    await page.reload();
    await expect(button(view)).toHaveAttribute("aria-pressed", "true");
    expect(await page.evaluate(() => localStorage.getItem("auriga.vue.sidebarViewMode.v1"))).toBe(storageVal);
    await check();
  }
  // 同源新窗口继承最后选择的普通视图（hierarchy），但不继承折叠/置顶/筛选等临时态
  const peer = await context.newPage();
  try {
    const peerSetup = await setup(peer, width);
    await expect(peerSetup.button("目录")).toHaveAttribute("aria-pressed", "true");
    await expect(peerSetup.button("置顶目录 · " + paths[0])).toHaveAttribute("aria-pressed", "false");
    await peerSetup.check();
  } finally {
    await peer.close();
  }
  await expect(button("目录")).toHaveAttribute("aria-pressed", "true");
  await button("运行中").click();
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
  await expect(pin).toHaveAttribute("aria-pressed", "false");
  await check();
});
