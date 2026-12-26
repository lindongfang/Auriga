import { expect, test, type Page } from "@playwright/test";
import { clickSummaryPart, checkSummaryTraversal } from "../support/native-summary";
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

for (const width of [1280, 390]) test(`VAPP-001 窗口主题双入口逐档选中态、受限角色与窗口隔离 ${width}`, async ({ page, context }) => {
  await page.setViewportSize({ width, height: width === 390 ? 600 : 800 });
  const { button, check } = await setup(page);
  const second = await context.newPage();
  await setup(second);
  try {
    const root = page.locator("html");
    const openAppearance = async () => {
      await page.keyboard.press("Control+,");
      await button("外观").click();
      await expect(page.getByRole("dialog")).toContainText("仅在当前窗口生效");
    };
    await openAppearance();
    await expect(page.locator(".theme-name")).toHaveText(["明亮白昼", "深空黑", "深海蓝灰"]);
    // 逐档验证外观页选中态、根节点 data-theme、color-scheme 及返回后左轨提示一致
    for (const [id, name, scheme] of [
      ["obsidian", "深空黑", "dark"],
      ["slate", "深海蓝灰", "dark"],
      ["daylight", "明亮白昼", "light"],
    ] as const) {
      await button(name).click();
      await expect(button(name)).toHaveAttribute("aria-pressed", "true");
      await expect(root).toHaveAttribute("data-theme", id);
      await expect(root).toHaveCSS("color-scheme", scheme);
    }
    await button("深空黑").click();
    await page.keyboard.press("Escape");
    if (width === 1280) {
      await expect(button("切换主题 · obsidian")).toHaveAttribute("data-rail-tip", "切换主题 · 深空黑");
      await button("切换主题 · obsidian").click();
      await expect(root).toHaveAttribute("data-theme", "slate");
      await expect(button("切换主题 · slate")).toHaveAttribute("data-rail-tip", "切换主题 · 深海蓝灰");
      await openAppearance();
      await expect(button("深海蓝灰")).toHaveAttribute("aria-pressed", "true");
      await page.keyboard.press("Escape");
    }
    await expect(second.locator("html")).toHaveAttribute("data-theme", "daylight");
    // 未写入任何业务/主题偏好键
    expect(await page.evaluate(() => Object.keys(localStorage))).toEqual([]);
    await check();
    await page.reload();
    await expect(root).toHaveAttribute("data-theme", "daylight");
  } finally {
    await second.close();
  }
});

test("VAPP-002 清空偏好默认 780px、主列与草稿同宽且草稿不落盘", async ({ page, context }) => {
  await page.setViewportSize({ width: 1800, height: 900 });
  const { reader, choose, check } = await setup(page);
  // 清空测试偏好后重开，未经显式选择即默认 780px
  await page.evaluate(() => { localStorage.clear(); });
  await page.reload();
  await page.getByRole("button", { name: "Atlas", exact: true }).click();
  await expect(reader.getByText("tail-21")).toBeVisible();
  for (const element of [reader.locator("article").last(), page.locator(".dock")]) {
    await expect(element).toHaveCSS("width", "780px");
  }
  const draft = page.getByLabel("消息正文");
  await draft.fill("一行\n二行-NEVER-PERSIST-DRAFT");
  const original = await draft.elementHandle();
  for (const size of [780, 720, 920, 780, 920]) {
    await choose(size + " px");
    for (const width of [1800, 390, 1800]) {
      await page.setViewportSize({ width, height: width === 390 ? 600 : 900 });
      if (width === 390) {
        // 视口已缩窄时，Vue 可能还在显示宽窗的停靠栏，等窄窗专用入口出现再测量。
        await expect(page.getByTitle("返回会话列表", { exact: true })).toBeVisible();
      }
      for (const element of [reader.locator("article").last(), page.locator(".dock")]) {
        if (width > 390) await expect(element).toHaveCSS("width", size + "px");
        else expect((await element.boundingBox())!.width).toBeLessThan(390);
      }
      await expect(draft).toHaveValue("一行\n二行-NEVER-PERSIST-DRAFT");
      expect(await original!.evaluate(el => el.isConnected)).toBe(true);
      expect(await page.evaluate(() => JSON.stringify({ ...localStorage }))).not.toContain("NEVER-PERSIST-DRAFT");
      await check();
    }
  }
  const next = await context.newPage();
  await setup(next);
  await next.keyboard.press("Control+,");
  await next.getByRole("button", { name: "外观" }).click();
  await expect(next.getByRole("button", { name: "920 px" })).toHaveAttribute("aria-pressed", "true");
  await next.keyboard.press("Escape");
  await expect(next.getByLabel("消息正文")).toHaveValue("");
  await next.close();
});

for (const width of [1280, 390]) test(`VAPP-003 折叠、锚点、前插定位、零权限变更和子代理继承 ${width}`, async ({ page }) => {
  await page.setViewportSize({ width, height: width === 390 ? 600 : 800 });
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
  // 前插更早组历史后仍能按原始稳定键精确定位待办，且切换前后桥调用/订阅零变更
  await button("上一组消息").click();
  await button("定位待办").click();
  await expect(reader.locator(".decision").first()).toBeFocused();
  await button("定位待办").click();
  await expect(reader.locator(".decision").last()).toBeFocused();
  await check();
  if (width === 390) await button("打开协作区").click();
  await button("子代理").click();
  await button("Research · running").click();
  await expect(stage.getByRole("button", { name: "专注" })).toHaveAttribute("aria-pressed", "true");
  await stage.getByRole("button", { name: "标准" }).click();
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

for (const target of ["主只读", "主精简", "子精简", "工具"]) {
  const id = target === "工具" ? "VTOOL-001" : "VAPP-003";
  test(id + " VI-084 点击标题后可双向浏览及收起 " + target, async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 600 });
    const { button, stage, probe, errors } = await openAgentSession(page, "slate", true, [], undefined, "tauri-windows");
    const reader = page.getByLabel("消息时间线");
    await expect(reader.getByText("tail-21")).toBeVisible();
    if (target === "子精简") {
      await probe("delegate");
      await button("打开协作区").click();
      await button("子代理").click();
      await button("Research · running").click();
      await stage.getByRole("button", { name: "精简" }).click();
    } else if (target === "主精简") {
      await page.keyboard.press("Control+,");
      await button("外观").click();
      await button("精简").click();
      await page.keyboard.press("Escape");
    }
    const text = target.endsWith("精简") ? "已执行 2 步工作流" : "只读探索 · 2";
    const group = (target === "子精简" ? stage.locator(".child-fold") : reader.locator(".group")).filter({ hasText: text });
    const summary = group.locator(":scope > summary");
    const before = await probe();
    await clickSummaryPart(page, summary.getByText(text, { exact: true }));
    const first = group.locator("article").first();
    if (target === "工具") {
      await expect(first).toBeVisible();
      const tool = first.locator("summary.tool-row");
      await clickSummaryPart(page, tool.locator(".tool-label"));
      await expect(first.locator(".tool-body")).toBeVisible();
      await page.keyboard.press("Shift+Tab");
      await expect(first).toBeFocused();
      await page.keyboard.press("Tab");
      await expect(tool).toBeFocused();
      await page.keyboard.press("Enter");
      await expect(first.locator(".tool-body")).toBeHidden();
    } else {
      await checkSummaryTraversal(page, summary, first);
    }
    expect(await probe()).toEqual(before);
    expect(errors).toEqual([]);
  });
}
