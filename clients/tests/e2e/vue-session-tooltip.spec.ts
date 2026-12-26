import { expect, test, type Page } from "@playwright/test";

const wide = { width: 1440, height: 900 };
const narrow = { width: 390, height: 600 };

async function setup(page: Page, length = 100) {
  const errors: string[] = [];
  page.on("pageerror", error => errors.push(error.name));
  page.on("console", message => { if (message.type() === "error") errors.push(message.type()); });
  await page.setViewportSize(wide);
  await page.addInitScript(length => {
    const handlers = new Map<number, (event: unknown) => void>();
    const listeners = new Map<string, number>();
    const rows = Array.from({ length: 14 }, (_, i) => ({
      title: "Session " + i, sessionId: String(i), generation: "g", workspacePath: "/sample/" + i,
      harnessId: "driver-" + "w".repeat(length), model: "model-" + "m".repeat(length), isRunning: false,
    }));
    let watch = "";
    const deliver = (payload: object) => handlers.get(listeners.get("auriga://server-frame")!)!({ payload });
    Object.assign(window, {
      removeSession(id: string) {
        deliver({ type: "watch_update", subscriptionId: watch, revision: 1,
          state: { topic: "sessions_summary", snapshot: rows.filter(row => row.sessionId !== id) } });
      },
      isTauri: true, __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(fn: (event: unknown) => void) { handlers.set(handlers.size + 1, fn); return handlers.size; },
        async invoke(cmd: string, args: { event: string; handler: number; frame: { type: string; requestId: string;
          subscriptionId: string; target: { kind: string }; command: { action: string; payload: { sessionId: string } } } }) {
          if (cmd === "plugin:event|listen") { listeners.set(args.event, args.handler); return args.handler; }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { nodeId: "L", grantedScope: "local_owner", connected: true,
            acceptedFeatures: [], connectionGeneration: 1 };
          if (cmd === "desktop_remote_nodes_list") return [];
          const f = args.frame;
          if (f.type === "subscribe" && f.target.kind === "watch") watch = f.subscriptionId;
          if (f.type !== "command") return;
          const { action, payload: { sessionId } } = f.command;
          const data = action === "session_list" ? { sessions: rows }
            : action === "session_history_page" ? { sessionId, generation: null, items: [], boundarySeq: 0,
              persistedWatermarkSeq: 0, nextCursorTurn: null, nextContinuation: null, firstTurn: null, lastTurn: null,
              firstTurnComplete: true, lastTurnComplete: true, hasWriteGap: false }
            : action === "session_subagents_list" ? { sessionId, generation: null, subagents: [] } : { files: [] };
          deliver({ type: "command_result", requestId: f.requestId, outcome: { status: "ok", response: { action, data } } });
        },
      },
    });
  }, length);
  await page.goto("/");
  const rows = page.getByRole("button", { name: /^Session \d+$/ });
  const input = page.getByRole("textbox", { name: "消息正文" });
  await rows.first().click();
  await expect(rows.first()).toHaveAttribute("aria-current", "true");
  await input.fill("draft");
  await page.mouse.move(800, 420);
  return { rows, input, tip: page.locator(".rail-tooltip.session-tip"), errors };
}

test("VPRD-002 会话提示随缩窗消失，保留草稿与焦点，回宽窗后可再悬停和操作菜单", async ({ page }) => {
  const { rows, input, tip, errors } = await setup(page);
  await rows.first().hover();
  await expect(tip).toBeVisible();
  await page.setViewportSize(narrow);
  await expect(page.locator(".sidebar")).toHaveCount(0);
  await expect(tip).toHaveCount(0);
  await expect(input).toBeFocused();
  await expect(input).toHaveValue("draft");
  await page.mouse.move(365, 400);
  await page.setViewportSize(wide);
  await rows.first().hover();
  await expect(tip).toBeVisible();
  await rows.first().click({ button: "right" });
  await expect(tip).toHaveCount(0);
  await expect(page.getByRole("menu").getByRole("button", { name: "重命名" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menu")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "会话行快捷菜单" }).first()).toBeFocused();
  expect(errors).toEqual([]);
});

test("WKBN-020 缩窗卸载侧栏时不复活仍在等待的会话提示", async ({ page }) => {
  await page.clock.install({ time: new Date("2026-01-01T10:00:00Z") });
  const { rows, input, tip, errors } = await setup(page);
  await page.clock.pauseAt(new Date("2026-01-01T10:01:00Z"));
  const box = (await rows.first().boundingBox())!;
  await page.mouse.move(box.x + 30, box.y + 16);
  await page.clock.runFor(100);
  await expect(tip).toHaveCount(0);
  await page.setViewportSize(narrow);
  await expect(page.locator(".sidebar")).toHaveCount(0);
  await page.clock.runFor(200);
  await expect(tip).toHaveCount(0);
  await expect(input).toBeFocused();
  expect(errors).toEqual([]);
});

test("VPRD-002 长驱动和模型提示在列表首尾均不越过视口，滚动后关闭", async ({ page }) => {
  const { rows, tip, errors } = await setup(page, 440);
  for (const [index, row] of [rows.first(), rows.last()].entries()) {
    await row.hover();
    await expect(tip).toContainText((await row.getAttribute("aria-label"))!);
    const box = (await tip.boundingBox())!;
    expect.soft(box.y).toBeGreaterThanOrEqual(0);
    expect.soft(box.y + box.height).toBeLessThanOrEqual(wide.height);
    expect(await tip.evaluate(el => el.scrollHeight <= el.clientHeight && el.scrollWidth <= el.clientWidth)).toBe(true);
    await page.mouse.wheel(0, index === 0 ? 40 : -40);
    await expect(tip).toHaveCount(0);
  }
  expect(errors).toEqual([]);
});

test("WKBN-020 会话行被移除、窗口失焦和键盘命令均关闭悬停提示", async ({ page }) => {
  const { rows, tip, errors } = await setup(page);
  const other = rows.nth(1);
  await other.hover();
  await expect(tip).toBeVisible();
  const name = (await other.getAttribute("aria-label"))!;
  await page.evaluate(id => (window as typeof window & { removeSession(id: string): void }).removeSession(id), name.slice(8));
  await expect(page.getByRole("button", { name, exact: true })).toHaveCount(0);
  await expect(page.locator(".rail-tooltip.session-tip").filter({ hasText: name })).toHaveCount(0);
  await rows.first().hover();
  await expect(tip).toBeVisible();
  await page.evaluate(() => window.dispatchEvent(new Event("blur")));
  await expect(tip).toHaveCount(0);
  await page.getByRole("button", { name: "文件", exact: true }).hover();
  await expect(page.locator(".rail-tooltip")).toContainText("文件");
  await page.keyboard.press("Control+k");
  await expect(page.locator(".rail-tooltip")).toHaveCount(0);
  await expect(page.getByRole("combobox", { name: "搜索命令" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("combobox", { name: "搜索命令" })).toHaveCount(0);
  expect(errors).toEqual([]);
});
