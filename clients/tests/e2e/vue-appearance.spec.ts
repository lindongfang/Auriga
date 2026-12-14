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
  await button("黑曜石").click();
  await expect(root).toHaveCSS("color-scheme", "dark");
  await page.keyboard.press("Escape");
  await expect(button("设置")).toBeFocused();
  await button("切换主题 · obsidian").click();
  await expect(root).toHaveAttribute("data-theme", "slate");
  await expect(second.locator("html")).toHaveAttribute("data-theme", "daylight");
  await second.close();
  await check();
  await page.reload();
  await expect(root).toHaveAttribute("data-theme", "daylight");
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
  for (const name of ["全展开", "精简", "专注"]) {
    await choose(name);
    await expect.poll(async () => Math.abs((await anchor.boundingBox())!.y - top)).toBeLessThan(2);
    if (name === "全展开") await expect(reader.getByText("read_file first")).toBeVisible();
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

test("VAPP-003 同轮用量替换仅显示一次，专注模式隐藏脚注", async ({ page }) => {
  function usage(outputTokens: number) {
    const last = { inputTokens: 100, cachedInputTokens: 20, cacheWriteInputTokens: 0,
      outputTokens, reasoningOutputTokens: 5, totalTokens: 100 + outputTokens };
    return { kind: "turn_usage", turnUsage: { last, total: last, modelContextWindow: 200000 } };
  }
  const { button, errors } = await openAgentSession(page, "daylight", false, [], {
    root: [{ kind: "assistant_message", text: "reply" }, usage(30)], agents: [], children: {},
  });
  const reader = page.getByLabel("消息时间线");
  const note = reader.getByLabel("本轮用量");
  await expect(reader.locator("article")).toHaveCount(1);
  await expect(note).toContainText("输出 30");
  await page.evaluate(row => (window as Window & {
    cardUpdate(index: number, row: object): void
  }).cardUpdate(1, row), usage(40));
  await expect(note).toContainText("输出 40");
  await expect(reader.locator("article")).toHaveCount(1);
  await page.keyboard.press("Control+,");
  await button("外观").click();
  await button("专注").click();
  await page.keyboard.press("Escape");
  await expect(note).toHaveCount(0);
  await expect(reader.getByText("reply")).toBeVisible();
  expect(errors).toEqual([]);
});
