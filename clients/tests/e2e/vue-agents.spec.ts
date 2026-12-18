import { expect, test, type Page } from "@playwright/test";
import { openAgentSession } from "../support/agent-session";

async function candidate(page: Page, theme = "daylight") {
  const { errors, probe, button, stage } = await openAgentSession(page, theme);
  await probe("delegate");
  if (page.viewportSize()!.width < 640) await button("打开协作区").click();
  await button("子代理").click();
  await expect(stage).toContainText("标识不可用");
  await expect(stage).toContainText("Review");
  expect((await probe()).calls.filter(s => s.includes("child-"))).toEqual([]);
  const enter = button("Research · running");
  await enter.click();
  await expect(stage).toContainText("@src/child.ts child-marker<img src=x>");
  await expect(button("定位工作区文件 @src/child.ts")).toHaveCount(0);
  return { errors, probe, button, stage, enter };
}

test("VAGT-002 VI-051 调宽后缩窗还焦子代理返回按钮，Esc 保留列表层", async ({ page }) => {
  await page.setViewportSize({ width: 1920, height: 1080 });
  const { button, stage, enter, errors } = await candidate(page);
  const divider = page.getByRole("separator", { name: "调整协作区" });
  await divider.press("ArrowLeft");
  await expect(divider).toBeFocused();
  await page.setViewportSize({ width: 1139, height: 700 });
  const back = button("返回子代理列表");
  await expect(back).toBeFocused();
  await expect(back).toHaveCSS("outline-style", "solid");
  await expect(back).toHaveCSS("outline-width", "2px");
  await page.keyboard.press("Escape");
  await expect(enter).toBeFocused();
  await expect(stage).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(stage).toBeHidden();
  await expect(button("子代理")).toBeFocused();
  expect(errors).toEqual([]);
});

test("VAGT-002 VI-054 键盘进入子代理保留可见的标题焦点", async ({ page }) => {
  const { enter, stage, errors } = await candidate(page);
  await page.keyboard.press("Escape");
  await expect(enter).toBeFocused();
  await enter.press("Enter");
  const title = stage.locator("h3");
  await expect(title).toBeFocused();
  await expect(title).toHaveCSS("outline-style", "solid");
  await expect(title).toBeInViewport();
  await page.keyboard.press("Escape");
  await expect(enter).toBeFocused();
  expect(errors).toEqual([]);
});

test("VAGT-001 切换子代理不接纳迟到的旧页", async ({ page }) => {
  const { button, probe, stage, errors } = await candidate(page);
  await button("加载后续消息").click();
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
  await expect(stage).not.toContainText("later-only");
  await button("加载后续消息").click();
  await expect(stage).toContainText("later-only");
  await expect(button("加载后续消息")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("VTLM-006 子代理新增、审批和提问在正文帧之前进窗", async ({ page }) => {
  const { stage, errors } = await candidate(page);
  const child = stage.getByLabel("子代理对话", { exact: true });
  await expect(child).toContainText("final");
  await expect(child.getByText("网页授权", { exact: true })).toHaveCount(1);
  const beforeFlush = (mode: string) => child.evaluate((el, action) => {
    const bridge = window as typeof window & { agentProbe(value: string): void };
    // 先登记观察回调，再送正文与结构事件。检查 Vue 已提交、正文帧尚未执行时的实际子窗口。
    return new Promise<string[]>(resolve => requestAnimationFrame(() => {
      requestAnimationFrame(() => resolve(Array.from(el.querySelectorAll("article"), row => row.textContent ?? "")));
      bridge.agentProbe(action);
    }));
  }, mode);
  const inserted = await beforeFlush("child-insert");
  await expect(child).toContainText("child-insert");
  const pending = await beforeFlush("child-pending");
  await expect(child).toContainText("child-pending");
  expect(inserted.filter(text => text.includes("new child line"))).toHaveLength(1);
  expect(pending.filter(text => text.includes("live-child"))).toHaveLength(1);
  expect(pending.filter(text => text.includes("网页授权"))).toHaveLength(2);
  await expect(child.getByText("new child line", { exact: true })).toHaveCount(1);
  await expect(child.getByText("网页授权", { exact: true })).toHaveCount(2);
  expect(errors).toEqual([]);
});

test("VAGT-002 四档过滤、只读待办与复制范围", async ({ page }) => {
  const { button, probe, stage, errors } = await candidate(page);
  await expect(stage).toContainText("随主回合统一取消");
  await expect(stage.locator("img")).toHaveCount(0);
  await expect(button("标准")).toHaveAttribute("aria-pressed", "true");
  const early = stage.getByText(/权限审批 · early-task/);
  await expect(early).toBeVisible();
  await button("详尽").click();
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
  expect(copied).not.toMatch(/root-only|other-only|later-only/);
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
