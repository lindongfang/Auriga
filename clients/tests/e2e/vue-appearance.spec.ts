import { expect, test, type Page } from "@playwright/test";
import { openAgentSession } from "../support/agent-session";

async function setup(page: Page) {
  const { button, probe, errors, stage } = await openAgentSession(page, "daylight", true);
  const reader = page.getByLabel("消息时间线");
  await expect(reader.getByText("tail-21")).toBeVisible();
  const baseline = await probe();
  const open = async () => {
    await page.keyboard.press("Control+,");
    await button("外观").click();
    await expect(page.getByRole("dialog")).toContainText("仅在当前窗口生效");
  };
  const choose = async (name: string) => {
    await open();
    await button(name).click();
    await expect(button(name)).toHaveAttribute("aria-pressed", "true");
    await page.keyboard.press("Escape");
  };
  const check = async () => {
    expect(await probe()).toEqual(baseline);
    expect(baseline.calls.join()).not.toMatch(/Storage/);
    expect(await page.evaluate(() => Object.keys(localStorage).filter(key => key !== "auriga.vue.readingWidthPx.v1"))).toEqual([]);
    expect(await page.evaluate(() => [document.documentElement, document.querySelector(".reader")!]
      .every(el => el.scrollWidth <= el.clientWidth) && document.documentElement.scrollHeight <= innerHeight)).toBe(true);
    expect(errors).toEqual([]);
  };
  return { reader, choose, button, check, stage };
}

test("VAPP-001 窗口主题隔离", async ({ page, context }) => {
  const { button, check } = await setup(page);
  const second = await context.newPage();
  await setup(second);
  const root = page.locator("html");
  await button("设置").click();
  await button("外观").click();
  await expect(page.locator(".theme-name")).toHaveText(["明亮白昼", "深空黑", "深海蓝灰"]);
  await button("深空黑").click();
  await expect(root).toHaveCSS("color-scheme", "dark");
  await page.keyboard.press("Escape");
  await expect(button("设置")).toBeFocused();
  await expect(button("切换主题 · obsidian")).toHaveAttribute("data-rail-tip", "切换主题 · 深空黑");
  await button("切换主题 · obsidian").click();
  await expect(root).toHaveAttribute("data-theme", "slate");
  await expect(button("切换主题 · slate")).toHaveAttribute("data-rail-tip", "切换主题 · 深海蓝灰");
  await expect(second.locator("html")).toHaveAttribute("data-theme", "daylight");
  await second.close();
  await check();
  await page.reload();
  await expect(root).toHaveAttribute("data-theme", "daylight");
  await expect(button("切换主题 · daylight")).toHaveAttribute("data-rail-tip", "切换主题 · 明亮白昼");
});

test("VAPP-002 主列和草稿同宽", async ({ page, context }) => {
  await page.setViewportSize({ width: 1800, height: 900 });
  const { reader, choose, check } = await setup(page);
  const draft = page.getByLabel("消息正文");
  await draft.fill("一行\n二行");
  const original = await draft.elementHandle();
  for (const size of [780, 720, 920, 780, 920]) {
    await choose(size + " px");
    for (const width of [1800, 390, 1800]) {
      await page.setViewportSize({ width, height: width === 390 ? 600 : 900 });
      for (const element of [reader.locator("article").last(), page.locator(".dock")]) {
        if (width > 390) await expect(element).toHaveCSS("width", size + "px");
        else expect((await element.boundingBox())!.width).toBeLessThan(390);
      }
      await expect(draft).toHaveValue("一行\n二行");
      expect(await original!.evaluate(el => el.isConnected)).toBe(true);
      await check();
    }
  }
  const next = await context.newPage();
  await setup(next);
  await next.keyboard.press("Control+,");
  await next.getByRole("button", { name: "外观" }).click();
  await expect(next.getByRole("button", { name: "920 px" })).toHaveAttribute("aria-pressed", "true");
  await next.close();
});

test("VAPP-003 折叠、锚点、定位和子代理继承", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  const { reader, choose, button, check, stage } = await setup(page);
  await expect(reader.getByText("只读探索 · 2")).toBeVisible();
  await expect(reader.locator("article")).toHaveCount(80);
  const anchor = reader.getByText("tail-4", { exact: true });
  await anchor.evaluate(el => el.closest("article")!.scrollIntoView());
  await expect(button("回到最新")).toBeVisible();
  const top = (await anchor.boundingBox())!.y;
  for (const name of ["详尽", "精简", "专注"]) {
    await choose(name);
    await expect.poll(async () => Math.abs((await anchor.boundingBox())!.y - top)).toBeLessThan(2);
    if (name === "详尽") await expect(reader.getByText("read_file first")).toBeVisible();
    if (name === "精简") await expect(reader.getByText("已执行 2 步工作流")).toBeVisible();
    await expect(reader.getByText("· 可能失败")).toBeVisible();
    await expect(reader.getByText("· 进行中")).toBeVisible();
  }
  await expect(reader.getByText("thought")).toHaveCount(0);
  await button("上一组消息").click();
  await button("定位待办").click();
  await expect(reader.locator(".decision").first()).toBeFocused();
  await button("定位待办").click();
  await expect(reader.locator(".decision").last()).toBeFocused();
  await check();
  await button("子代理").click();
  await button("Research · running").click();
  await expect(stage.getByRole("button", { name: "专注" })).toHaveAttribute("aria-pressed", "true");
  await button("标准").click();
  await expect(reader.getByText("thought")).toHaveCount(0);
});

test("VAPP-004 IVW-019 四档流式全过程、自动折叠与每步耗时", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  const { errors } = await openAgentSession(page, "daylight", false, [], {
    root: [{ kind: "user_prompt", text: "请流式演示", turnIndex: 2, createdAtMs: 500 }],
    agents: [],
    children: {},
  });
  const reader = page.getByLabel("消息时间线");
  const push = (index: number, change: object) => page.evaluate(({ i, payload }) =>
    (window as typeof window & { cardUpdate(n: number, value: object): void }).cardUpdate(i, payload), { i: index, payload: change });
  const pickMode = async (name: string) => {
    await page.locator(".chat-density-btn").click();
    await page.locator(".chat-density-menu").getByRole("menuitemradio", { name }).click();
  };

  // 1) 标准模式：思考流式输出自动展开并展示耗时，完成后自动折叠
  await page.clock.setFixedTime(new Date(1600));
  await push(1, { kind: "reasoning_block", isComplete: false, textDelta: "流式思考正文-A", createdAtMs: 1000 });
  const thinkCard = reader.locator("details.think-card");
  await expect(thinkCard).toHaveAttribute("open", "");
  await expect(thinkCard).toContainText("流式思考正文-A");
  await expect(thinkCard.locator(".step-dur")).toHaveText("0.60s");

  await page.clock.setFixedTime(new Date(2400));
  await push(1, { kind: "reasoning_block", isComplete: true, textDelta: "流式思考正文-A", createdAtMs: 1000 });
  await expect(thinkCard).not.toHaveAttribute("open", "");
  await expect(thinkCard.locator(".step-dur")).toHaveText("1.4s");
  await page.clock.setFixedTime(new Date(9000));

  // 2) 专注模式：流式步骤无折叠壳直接打印正文与耗时，完成后干净收起
  await pickMode("专注");
  await expect(reader.locator(".think-card")).toHaveCount(0);
  await push(2, { kind: "tool_call", isComplete: false, textDelta: "[bash] cargo check\ncompiling...", createdAtMs: 8500 });
  const plainTool = reader.locator(".tool-card.is-plain");
  await expect(plainTool).toBeVisible();
  await expect(plainTool).toContainText("compiling...");
  await expect(plainTool.locator(".dur")).toHaveText("0.50s");
  await expect(reader.locator("details.tool-card")).toHaveCount(0);

  // 3) 精简模式：进行中流式打印，单步完成后先各自单独折叠，最终回复后整体折叠并展示总耗时
  await pickMode("精简");
  await expect(reader.locator("details.think-card")).toHaveCount(1);
  await expect(reader.locator("details.think-card")).not.toHaveAttribute("open", "");
  await expect(reader.locator("details.tool-card")).toHaveAttribute("open", "");
  await page.clock.setFixedTime(new Date(9600));
  await push(2, { kind: "tool_call", isComplete: true, textDelta: "[bash] cargo check\nok", createdAtMs: 8500 });
  await expect(reader.locator("details.tool-card")).not.toHaveAttribute("open", "");
  await push(3, { kind: "assistant_message", isComplete: true, textDelta: "全部检查通过", createdAtMs: 9700 });
  await expect(reader.getByText("已执行 2 步工作流")).toBeVisible();
  await expect(reader.locator(".group .group-dur")).toHaveText("2.5s");

  // 4) 详尽模式：全部保持展开且展示每步耗时
  await pickMode("详尽");
  await expect(reader.locator("details.think-card")).toHaveAttribute("open", "");
  await expect(reader.locator("details.tool-card")).toHaveAttribute("open", "");
  await expect(reader.locator("details.think-card .step-dur")).toHaveText("1.4s");
  await expect(reader.locator("details.tool-card .dur")).toHaveText("1.1s");
  expect(errors).toEqual([]);
});
