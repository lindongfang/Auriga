import { expect, test, type Page } from "@playwright/test";
import { open } from "../support/prompt-session";

async function setup(page: Page) {
  const f = await open(page, false, true);
  const update = (change: object) => page.evaluate(value =>
    (window as typeof window & { contextUpdate(change: object): void }).contextUpdate(value), change);
  async function check() {
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth &&
      document.documentElement.scrollHeight <= innerHeight)).toBe(true);
    expect(f.errors).toEqual([]);
    await expect(page.locator("body")).not.toContainText("private-marker");
  }
  return { ...f, check, update };
}

for (const width of [1280, 390]) test.describe(String(width), () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });
  test("VCTX-001 恢复声明按会话", async ({ page }) => {
    const { button, check, update } = await setup(page);
    await expect(page.getByText(/恢复能力未知/)).toBeVisible();
    await update({ capabilities: { supportsNativeResume: true } });
    await expect(page.getByText("工具声明支持原生恢复")).toBeVisible();
    await update({ capabilities: { supportsNativeResume: false } });
    await expect(page.getByText(/恢复能力未知/)).toBeVisible();
    await button("返回列表").click();
    await button("新建会话").click();
    await expect(page.getByRole("dialog")).toContainText("空闲回收");
    await check();
  });

  test("VCTX-002 静默警告和中断", async ({ page }) => {
    const { input, button, probe, check, update } = await setup(page);
    await input.fill("keep");
    const warn = { isRunning: true, idleWarning: { idleSecs: 601, triggeredAtMs: 99 } };
    await update(warn);
    await expect(page.getByText(/601 秒无响应/)).toBeVisible();
    await update({ ...warn, idleWarning: null });
    await expect(button("中断本轮")).toHaveCount(0);
    await update({ ...warn, isRunning: false });
    await expect(button("中断本轮")).toHaveCount(0);
    await update(warn);
    await check();
    await button("中断本轮").click();
    await expect(input).toHaveValue("keep");
    expect((await probe()).commands.filter(c => /session_(prompt|cancel)/.test(c.action)))
      .toEqual([{ action: "session_cancel", payload: { sessionId: "s" } }]);
    await check();
  });

  test("VCTX-003 顶栏工作区、展示与派生", async ({ page }) => {
    const { button, check, update, probe } = await setup(page);
    const trigger = button("工作区详情");
    const dialog = page.getByRole("dialog");
    await trigger.click();
    await expect(dialog).toContainText("未提供");
    await expect(dialog.getByText("派生会话")).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(trigger).toBeFocused();
    const path = "/root/" + "w".repeat(180);
    await update({ workspacePath: path, gitBranch: "branch", model: "custom", harnessId: "test",
      isWorktree: true, worktreePath: "/work/tree", worktreeCleaned: false, capabilities: { supportsFork: true } });
    await trigger.click();
    for (const value of [path, "branch", "custom", "/work/tree"]) await expect(dialog).toContainText(value);
    for (const name of ["详尽", "精简", "专注", "标准"]) {
      const mode = dialog.getByRole("button", { name, exact: true });
      await mode.click();
      await expect(mode).toHaveAttribute("aria-pressed", "true");
    }
    await check();
    await dialog.getByText("派生会话").click();
    await expect(dialog).toContainText(path);
    await page.keyboard.press("Escape");
    await expect(trigger).toBeFocused();
    expect((await probe()).commands.some(c => /session_(fork|create)/.test(c.action))).toBe(false);
    await check();
  });

  test("VCTX-004 回填已取消文本", async ({ page }) => {
    const { input, button, check, probe, update } = await setup(page);
    const refill = button("重新编辑未发送消息");
    await expect(refill).toHaveCount(1);
    await update({ isRunning: true });
    await expect(refill).toBeDisabled();
    await update({ isRunning: false });
    await expect(refill).toBeEnabled();
    await input.fill("draft");
    await expect(refill).toBeDisabled();
    await input.fill("");
    await refill.click();
    await expect(input).toBeFocused();
    await expect(input).toHaveValue(" first\nsecond ");
    expect((await probe()).uploads).toEqual([]);
    await input.fill("");
    await page.getByLabel("选择附件").setInputFiles({ name: "new.txt", mimeType: "text/plain", buffer: Buffer.from("x") });
    await expect(refill).toBeDisabled();
    expect((await probe()).commands.some(c => /session_(prompt|revert)/.test(c.action))).toBe(false);
    await check();
  });

  test("VCTX-005 顶栏缓存遥测、内联代码增删与输入坞上下文窗口", async ({ page }) => {
    const { button, check } = await setup(page);
    await expect(page.locator(".composer-context")).toContainText("—");
    await expect(page.locator(".chat-cache-pill")).toHaveCount(0);
    await button("工作区详情").click();
    await button("跟随").click();
    await page.keyboard.press("Escape");
    await page.evaluate(() => (window as typeof window & { telemetryEvent(): void }).telemetryEvent());
    await expect(page.locator(".chat-cache-pill")).toContainText("80%");
    await expect(page.locator(".composer-context")).toContainText("12.5%");
    await expect(button("工作区详情")).toContainText("+2");
    await expect(button("工作区详情")).toContainText("-1");
    await page.locator(".chat-cache-pill").focus();
    await expect(page.locator(".chat-metric-tip")).toContainText("Prompt 缓存命中率");
    await expect(page.locator(".chat-metric-tip")).toContainText("20,000 tok");
    const context = page.locator(".composer-context");
    const tip = page.locator(".composer-context-tip");
    await context.hover();
    await expect(tip).toContainText("25,000 tok");
    const anchor = (await context.boundingBox())!;
    const panel = (await tip.boundingBox())!;
    expect(anchor.y - panel.y - panel.height).toBeCloseTo(8, 0);
    await page.mouse.move(anchor.x + anchor.width / 2, anchor.y - 4);
    await tip.hover();
    await expect(tip).toBeVisible();
    await page.mouse.move(0, 0);
    await expect(tip).toBeHidden();
    await context.focus();
    await expect(tip).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(tip).toBeHidden();
    await button("工作区详情").click();
    const dialog = page.getByRole("dialog");
    await expect(dialog).toContainText("1 个文件");
    await expect(dialog).toContainText("80%");
    await page.keyboard.press("Escape");
    await check();
  });
});
