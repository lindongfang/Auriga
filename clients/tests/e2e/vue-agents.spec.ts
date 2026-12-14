import { expect, test, type Page } from "@playwright/test";
import { openAgentSession } from "../support/agent-session";

async function candidate(page: Page, theme = "daylight") {
  const { errors, probe, button, stage } = await openAgentSession(page, theme);
  await probe("delegate");
  if (page.viewportSize()!.width < 640) await button("打开协作区").click();
  if (await stage.isVisible()) await stage.getByRole("button", { name: "子代理", exact: true }).click();
  else await button("子代理").click();
  await expect(stage).toContainText("标识不可用");
  await expect(stage).toContainText("Review");
  expect((await probe()).calls.filter(s => s.includes("child-"))).toEqual([]);
  const enter = button("Research · running");
  await enter.click();
  await expect(stage).toContainText("@src/child.ts child-marker<img src=x>");
  await expect(button("定位工作区文件 @src/child.ts")).toHaveCount(0);
  return { errors, probe, button, stage, enter };
}

test("VAGT-001 切换子代理不接纳迟到的旧页", async ({ page }) => {
  const { button, probe, stage, errors } = await candidate(page);
  await button("加载更多消息").click();
  await expect(stage).toContainText("正在读取");
  await stage.locator("h3").focus();
  await probe("fail");
  await page.keyboard.press("]");
  await expect(stage).toContainText("子代理历史读取失败");
  await expect(stage).not.toContainText("child-marker-error");
  await button("重试").click();
  await expect(stage).toContainText("other-only");
  await expect(stage).toContainText("写入缺口");
  await probe("release");
  await stage.locator("h3").focus();
  await page.keyboard.press("[");
  await expect(stage).toContainText("child-marker");
  await stage.getByRole("button", { name: /显示更早记录/ }).click();
  await expect(stage).not.toContainText("next-child-row");
  await button("加载更多消息").click();
  await expect(stage).toContainText("next-child-row");
  await expect(button("加载更多消息")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("VAGT-002 四档过滤、只读待办与复制范围", async ({ page }) => {
  const { button, probe, stage, errors } = await candidate(page);
  await expect(stage).toContainText("随主回合统一取消");
  await expect(stage.locator("img")).toHaveCount(0);
  await expect(button("标准")).toHaveAttribute("aria-pressed", "true");
  const early = stage.getByText(/权限审批 · early-task/);
  await expect(early).toBeVisible();
  await button("全展开").click();
  await expect(early).toBeVisible();
  await expect(stage.getByText("one", { exact: true })).toBeVisible();
  await button("精简").click();
  await expect(early).toBeVisible();
  await expect(stage).toContainText("已执行 2 步工作流");
  await button("专注").click();
  await expect(early).toBeVisible();
  await expect(stage.getByText("· 可能失败", { exact: true })).toBeVisible();
  await expect(stage.getByText("· 进行中", { exact: true })).toBeVisible();
  for (const text of ["final", "待审批", "网页授权", "failed", "running"]) await expect(stage).toContainText(text);
  await expect(stage).not.toContainText("intermediate");
  await expect(stage.getByRole("button", { name: /停止/ })).toHaveCount(0);
  await button("复制已载入对话").click();
  const { copied, calls } = await probe();
  expect(copied).toContain("intermediate");
  expect(copied).not.toMatch(/root-only|other-only|earlier/);
  expect(calls.every(c => /^session_(history_page|subagents_list|list)\//.test(c))).toBe(true);
  expect(errors).toEqual([]);
});

for (const width of [1280, 390]) for (const theme of ["daylight", "obsidian", "slate"]) {
  test("VAGT-003 关联文件返回 " + width + theme, async ({ page }) => {
    await page.setViewportSize({ width, height: width === 390 ? 600 : 800 });
    const { button, stage, enter, errors, probe } = await candidate(page, theme);
    const source = stage.getByRole("button", { name: "common.ts", exact: true }).last();
    await source.click();
    await expect(stage.locator(".code")).toContainText("second");
    await expect(stage.locator(".files")).not.toContainText("first.ts");
    await expect(button("second.ts")).toBeVisible();
    await button("新版第 1 行").click();
    await button("页内搜索").click();
    await page.keyboard.press("Escape");
    await expect(page.getByLabel("查找代码")).toHaveCount(0);
    await expect(button("复制选区")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(button("复制选区")).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(source).toBeFocused();
    await source.click();
    await button("返回子代理").click();
    await expect(source).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(enter).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(stage).toBeHidden();
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    expect((await probe()).calls.some(s => s.startsWith("workspace_"))).toBe(false);
    expect(errors).toEqual([]);
  });
}
