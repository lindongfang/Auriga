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
  test("VCTX-001 恢复声明按会话、supportsNativeResume:false 直接发送、取消新建回退与零额外探测", async ({ page }) => {
    const { input, button, check, update, probe } = await setup(page);
    await expect(page.getByText(/恢复能力未知/)).toBeVisible();
    await update({ capabilities: { supportsNativeResume: true } });
    await expect(page.getByText("工具声明支持原生恢复")).toBeVisible();
    await update({ capabilities: { supportsNativeResume: false } });
    await expect(page.getByText(/恢复能力未知/)).toBeVisible();
    // supportsNativeResume: false 仍允许直接发送，并记录精确发送与零驱动探测
    await input.fill("send-without-native-resume");
    await button("发送").click();
    await expect(input).toHaveValue("");
    const afterSend = (await probe()).commands;
    expect(afterSend.filter(c => c.action === "session_prompt")).toHaveLength(1);
    expect(afterSend.filter(c => /probe|prewarm/.test(c.action))).toEqual([]);
    // 打开新建会话说明临时上下文，取消后回退不创建会话
    if (width === 390) await button("返回列表").click();
    await button("新建会话").click();
    await expect(page.getByRole("dialog")).toContainText("空闲回收");
    await button("取消").click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    expect((await probe()).commands.filter(c => c.action === "session_create")).toEqual([]);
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

  test("VCTX-003 顶栏工作区、切换会话关闭旧详情、四档画布内容对照与派生", async ({ page }) => {
    const f = await open(page, false, true, {
      row: {},
      alternate: { title: "Other" },
      history: [
        { itemKey: "r1", kind: "reasoning_block", text: "vctx003-thought", turnIndex: 1, mergeMode: "replace", isComplete: true, stamp: { generation: "g", anchorSeq: 1, eventSeq: 1 } },
        { itemKey: "t1", kind: "tool_call", text: "read_file alpha", turnIndex: 1, mergeMode: "replace", isComplete: true, stamp: { generation: "g", anchorSeq: 2, eventSeq: 2 } },
        { itemKey: "t2", kind: "tool_call", text: "read_file beta", turnIndex: 1, mergeMode: "replace", isComplete: true, stamp: { generation: "g", anchorSeq: 3, eventSeq: 3 } },
        { itemKey: "a1", kind: "assistant_message", text: "vctx003-final-answer", turnIndex: 1, mergeMode: "replace", isComplete: true, stamp: { generation: "g", anchorSeq: 4, eventSeq: 4 } },
      ] as never,
    });
    const { button, update, probe } = f;
    const reader = page.getByLabel("消息时间线");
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
    // 四档密度切换对主画布内容变化的完整对照
    await dialog.getByRole("button", { name: "详尽", exact: true }).click();
    await expect(dialog.getByRole("button", { name: "详尽", exact: true })).toHaveAttribute("aria-pressed", "true");
    await expect(reader.getByText("read_file alpha")).toBeVisible();
    await dialog.getByRole("button", { name: "精简", exact: true }).click();
    await expect(reader.getByText(/已执行 \d+ 步工作流/)).toBeVisible();
    await dialog.getByRole("button", { name: "专注", exact: true }).click();
    await expect(reader.getByText("vctx003-thought")).toHaveCount(0);
    await expect(reader.getByText("vctx003-final-answer")).toBeVisible();
    await dialog.getByRole("button", { name: "标准", exact: true }).click();
    await expect(reader.getByText("只读探索 · 2")).toBeVisible();
    await dialog.getByText("派生会话").click();
    await expect(dialog).toContainText(path);
    await page.keyboard.press("Escape");
    await expect(trigger).toBeFocused();
    // 打开详情后直接切换主会话（宽窗点击 Other）：旧详情弹层自动关闭
    if (width === 1280) {
      await trigger.click();
      await expect(dialog).toBeVisible();
      await button("Other").click();
      await expect(dialog).toHaveCount(0);
    }
    expect((await probe()).commands.some(c => /session_(fork|create)/.test(c.action))).toBe(false);
    expect(f.errors).toEqual([]);
  });

  test("VCTX-004 回填已取消文本、仅添提及/附件防覆盖与同键异锚排队对照", async ({ page }) => {
    const f = await open(page, false, true, {
      row: {},
      history: [
        { itemKey: "same-prompt", kind: "user_prompt", turnIndex: 1, promptStatus: "cancelled_queued", mergeMode: "replace", isComplete: true, text: " first\nsecond ", stamp: { generation: "g", anchorSeq: 1, eventSeq: 1 } },
        { itemKey: "same-prompt", kind: "user_prompt", turnIndex: 2, promptStatus: "queued", mergeMode: "replace", isComplete: true, text: "still-queued", stamp: { generation: "g", anchorSeq: 2, eventSeq: 2 } },
      ] as never,
    });
    const { input, button, probe, update } = f;
    // 同键异锚：仅 cancelled_queued 锚点暴露回填按钮，queued 锚点无回填按钮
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
    // 仅添加 @ 引用（正文为空）：同样禁用回填防止覆盖提及
    await input.fill("@");
    await page.locator(".choices button").first().click();
    await expect(input).toHaveValue("");
    await expect(refill).toBeDisabled();
    await page.getByRole("button", { name: /^移除引用 / }).click();
    await expect(refill).toBeEnabled();
    // 仅添加附件（正文为空）：同样禁用回填防止覆盖附件
    await page.getByLabel("选择附件").setInputFiles({ name: "new.txt", mimeType: "text/plain", buffer: Buffer.from("x") });
    await expect(refill).toBeDisabled();
    expect((await probe()).commands.some(c => /session_(prompt|revert)/.test(c.action))).toBe(false);
    expect(f.errors).toEqual([]);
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
