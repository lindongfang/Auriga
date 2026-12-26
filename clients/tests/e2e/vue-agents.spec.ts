import { expect, test, type Page } from "@playwright/test";
import { openAgentSession } from "../support/agent-session";

async function candidate(page: Page, theme = "daylight", platform?: string) {
  const { errors, probe, button, stage } = await openAgentSession(page, theme, false, [], undefined, platform);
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

for (const width of [1280, 390]) test(`VAGT-001 切换子代理不接纳迟到的旧页与错配保护 ${width}`, async ({ page }) => {
  await page.setViewportSize({ width, height: width === 390 ? 600 : 800 });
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
  // 切换协作区页签后再返回子代理详情：已加载内容保留，旧页未污染
  if (width === 1280) {
    await button("任务").click();
    await button("子代理").click();
    await button("Research · running").click();
  }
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

for (const width of [1280, 390]) test(`VAGT-002 四档过滤、键盘步进、缺页不宣称完整与复制范围 ${width}`, async ({ page }) => {
  await page.setViewportSize({ width, height: width === 390 ? 600 : 800 });
  const { button, probe, stage, errors } = await candidate(page);
  await expect(stage).toContainText("随主回合统一取消");
  await expect(stage.locator("img")).toHaveCount(0);
  await expect(stage.getByRole("button", { name: "标准", exact: true })).toHaveAttribute("aria-pressed", "true");
  // 存在未载入页时明确显示加载入口且复制按钮限定为「复制已载入对话」，不宣称历史完整
  await expect(button("加载后续消息")).toBeVisible();
  await expect(button("复制已载入对话")).toBeVisible();
  await expect(stage).not.toContainText("完整历史已复制");
  const early = stage.getByText(/权限审批 · early-task/);
  await expect(early).toBeVisible();
  await stage.getByRole("button", { name: "详尽", exact: true }).click();
  await expect(early).toBeVisible();
  await expect(stage.getByText("one", { exact: true })).toBeVisible();
  await stage.getByRole("button", { name: "精简", exact: true }).click();
  await expect(early).toBeVisible();
  await expect(stage).toContainText("已执行 2 步工作流");
  await stage.getByRole("button", { name: "专注", exact: true }).click();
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
  // `[` / `]` 键盘步进切换子代理并切回
  await stage.locator("h3").focus();
  await page.keyboard.press("]");
  await expect(stage).toContainText("other-only");
  await stage.locator("h3").focus();
  await page.keyboard.press("[");
  await expect(stage).toContainText("final");
  expect(errors).toEqual([]);
});

for (const theme of ["daylight", "obsidian", "slate"]) {
  test("VAGT-003 VI-077 Windows 子代理返回文字和历史增删数避开页签、关闭键与窗口三键 " + theme, async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 600 });
    const { button, stage, enter, errors } = await candidate(page, theme, "tauri-windows");
    const back = button("返回子代理列表");
    const dock = page.getByRole("group", { name: "窗口控制" });
    await expect(dock).toBeVisible();
    await expect(back).toBeVisible();
    await expect(dock).toHaveCSS("width", "102px");

    const source = stage.getByRole("button", { name: "common.ts", exact: true }).last();
    await source.click();
    const counts = stage.locator(".opened-diff-stat");
    await expect(counts).toBeVisible();
    await expect(counts).toHaveText("+1-1");
    for (const width of [390, 639, 640, 1140, 390]) {
      await page.setViewportSize({ width, height: 600 });
      await expect(stage.locator(".opened-mobile-close")).toBeVisible({ visible: width < 640 });
      await expect.poll(() => counts.evaluate((el, width) => {
        const rect = el.getBoundingClientRect();
        const stage = el.closest(".stage")!.getBoundingClientRect();
        const buttons = document.querySelectorAll(".win-controls-dock, .opened-mobile-close");
        return innerWidth === width && rect.width > 0 && rect.right <= stage.right && [...buttons].every(button => {
          const box = button.getBoundingClientRect();
          return !box.width || rect.right <= box.left || rect.top >= box.bottom;
        });
      }, width)).toBe(true);
    }
    await button("返回子代理").click();
    await expect(source).toBeFocused();

    const label = back.getByText("子代理", { exact: true });
    await expect(label).toBeVisible();
    const box = (await label.boundingBox())!;
    await page.mouse.click(box.x + box.width - 2, box.y + box.height / 2);
    await expect(enter).toBeFocused();
    await expect(back).toHaveCount(0);
    await enter.press("Enter");
    const title = stage.locator("h3");
    await expect(title).toBeFocused();
    await expect(title).toHaveCSS("outline-style", "solid");
    const heading = (await title.boundingBox())!;
    const tabs = (await stage.getByRole("navigation", { name: "切换右侧面板" }).boundingBox())!;
    expect(heading.width).toBeGreaterThan(0);
    expect(heading.x + heading.width <= tabs.x || heading.y + heading.height <= tabs.y).toBe(true);
    const controls = (await dock.boundingBox())!;
    expect(tabs.y).toBeGreaterThanOrEqual(controls.y + controls.height);
    expect(errors).toEqual([]);
  });
}

test("VAGT-002 VI-077 Windows 最小协作宽度缩为抽屉后标题与页签各自可达", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 800 });
  const { stage, button, errors } = await candidate(page, "daylight", "tauri-windows");
  const divider = page.getByRole("separator", { name: "调整协作区" });
  for (let i = 0; i < 10; i++) await divider.press("ArrowRight");
  await expect(divider).toHaveAttribute("aria-valuenow", "260");
  await page.setViewportSize({ width: 390, height: 600 });
  await expect(button("返回子代理列表")).toBeFocused();
  const title = stage.locator("h3");
  const tabs = stage.getByRole("navigation", { name: "切换右侧面板" });
  await expect(title).toBeVisible();
  await expect(tabs).toBeVisible();
  const heading = (await title.boundingBox())!;
  expect(heading.y + heading.height).toBeLessThanOrEqual((await tabs.boundingBox())!.y);
  await tabs.getByRole("button", { name: "文件", exact: true }).click();
  await expect(button("返回子代理列表")).toHaveCount(0);
  expect(errors).toEqual([]);
});

async function expectStageBounds(page: Page) {
  const layers = page.locator("html, .workbench, .workbench > .stage");
  await expect(layers).toHaveCount(3);
  expect(await layers.evaluateAll(elements => elements.map(el => [
    el.scrollWidth - el.clientWidth, el.scrollHeight - el.clientHeight,
  ]))).toEqual([[0, 0], [0, 0], [0, 0]]);
  const inner = page.locator(".stage-body:has(.agent-browser.is-list), .agent-browser .detail-scroll");
  await expect(inner).toBeVisible();
  expect(await inner.evaluate(el => el.scrollWidth - el.clientWidth)).toBe(0);
}

for (const width of [1280, 390]) for (const theme of ["daylight", "obsidian", "slate"]) {
  for (const origin of ["关联文件", "VI-078 变更卡"]) test("VAGT-003 " + origin + "返回 " + width + theme, async ({ page }) => {
    await page.setViewportSize({ width, height: width === 390 ? 600 : 800 });
    const { button, stage, enter, errors, probe } = await candidate(page, theme);
    const timeline = stage.getByLabel("子代理对话", { exact: true });
    const card = timeline.locator("details.diff-card").filter({ hasText: "second.ts" });
    const linked = origin === "关联文件";
    if (!linked) await card.locator("summary").click();
    const source = linked ? timeline.getByRole("button", { name: "common.ts", exact: true }).last()
      : card.getByRole("button", { name: "审阅快照 · common.ts", exact: true });
    if (!linked) {
      await card.getByRole("button", { name: "审阅快照 · second.ts", exact: true }).scrollIntoViewIfNeeded();
      expect(await stage.locator(".detail-scroll").evaluate(el => el.scrollTop)).toBeGreaterThan(0);
      await expectStageBounds(page);
    }
    await source.click();
    await expect(stage.locator(".code")).toContainText("second");
    await expect(stage.locator(".files")).not.toContainText("first.ts");
    await expect(button("second.ts")).toBeVisible();
    await button("新版第 1 行").click();
    await button("页内搜索").click();
    await expect(page.getByLabel("查找代码")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByLabel("查找代码")).toHaveCount(0);
    await expect(button("复制选区")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(button("复制选区")).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(source).toBeFocused();
    await expect(source).toBeInViewport();
    await expectStageBounds(page);
    await source.press("Enter");
    await expect(stage.locator(".code")).toContainText("second");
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

test("VAGT-003 VI-080 长列表和子代理计划的读屏计数只在内层滚动", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 600 });
  const agent = { delegationId: "id-a", subagentSessionId: "child-a", title: "Research", status: "running",
    parentSessionId: "root", parentTurnIndex: 1, parentAnchorSeq: 1, hasHistory: true };
  const scenario = {
    root: Array.from({ length: 20 }, (_, i) => ({ kind: "user_prompt", text: "root " + i })),
    agents: [agent, ...Array.from({ length: 18 }, (_, i) => ({
      ...agent, delegationId: "id-" + i, subagentSessionId: i === 17 ? "" : "child-" + i,
      title: "记录 " + i, parentAnchorSeq: i + 2, hasHistory: false,
    }))],
    children: { "child-a": [
      ...Array.from({ length: 18 }, (_, i) => ({ kind: "user_prompt", text: "query " + i })),
      { kind: "plan_checklist", planChecklist: { title: "核对清单", items: [
        { text: "已查", status: "completed" }, { text: "待查", status: "in_progress" },
      ] } },
    ] },
  };
  const { stage, button, errors } = await openAgentSession(page, "slate", false, [], scenario, "tauri-windows");
  await button("打开协作区").click();
  await button("子代理").click();
  const last = stage.locator(".agent.is-unavailable").last();
  await expect(last).toContainText("标识不可用");
  await last.scrollIntoViewIfNeeded();
  await expect(last).toBeInViewport();
  expect(await stage.locator(".stage-body").evaluate(el => el.scrollTop)).toBeGreaterThan(0);
  await expectStageBounds(page);
  await button("Research · running").click();
  const plan = stage.locator(".tl-plan-head");
  await expect(plan).toContainText("核对清单");
  await plan.scrollIntoViewIfNeeded();
  await expect(plan).toBeInViewport();
  await expect(plan.locator(".sr-only")).toContainText("1/2");
  expect(await stage.locator(".detail-scroll").evaluate(el => el.scrollTop)).toBeGreaterThan(0);
  await expectStageBounds(page);
  expect(errors).toEqual([]);
});

test("VAGT-003 VI-081 点开变更标题后可用 Tab 双向浏览并回到原文件", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 600 });
  const { stage, errors } = await candidate(page, "slate", "tauri-windows");
  const card = stage.locator("details.diff-card").filter({ hasText: "second.ts" });
  const bar = card.locator("summary");
  await bar.scrollIntoViewIfNeeded();
  // 取标题文字所在的实际坐标，避免点在摘要留白处漏掉 WebKit 的焦点停滞。
  const title = await bar.locator(".file-bar-title").boundingBox();
  if (!title || !title.width || !title.height) throw new Error("变更标题不可见");
  await page.mouse.click(title.x + title.width / 2, title.y + title.height / 2);
  const first = card.getByRole("button", { name: "审阅快照 · common.ts", exact: true });
  const second = card.getByRole("button", { name: "审阅快照 · second.ts", exact: true });
  await expect(second).toBeVisible();
  await page.keyboard.press("Tab");
  await expect(first).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(second).toBeFocused();
  await page.keyboard.press("Shift+Tab");
  await expect(first).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(stage.locator(".code")).toContainText("second");
  await page.keyboard.press("Escape");
  await expect(first).toBeFocused();
  await expectStageBounds(page);
  await page.keyboard.press("Shift+Tab");
  await expect(bar).toBeFocused();
  expect(errors).toEqual([]);
});

for (const width of [1280, 390]) for (const origin of ["卡内", "关联"]) {
  test("VAGT-003 VI-082 减少动效下审阅返回保留阅读位置 " + origin + width, async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.setViewportSize({ width, height: width === 390 ? 600 : 800 });
    const { stage, button, probe, errors } = await candidate(page, "daylight", "tauri-windows");
    const timeline = stage.getByLabel("子代理对话", { exact: true });
    const card = timeline.locator("details.diff-card").filter({ hasText: "second.ts" });
    await card.locator("summary").click();
    const source = origin === "卡内" ? card.getByRole("button", { name: "审阅快照 · common.ts", exact: true })
      : timeline.getByRole("button", { name: "common.ts", exact: true }).last();
    const scroll = stage.locator(".detail-scroll");
    const position = () => source.evaluate(async button => {
      // 等待宽度变化与浏览器自身的滚动定位生效，避免只测得还焦当帧。
      for (let i = 0; i < 4; i++) await new Promise<void>(done => requestAnimationFrame(() => done()));
      const box = button.closest(".detail-scroll")!;
      const top = box.getBoundingClientRect().top;
      const rows = button.closest('section[aria-label="子代理对话"]')!.children;
      const first = Array.from(rows).findIndex(row => row.getBoundingClientRect().bottom > top);
      return { width: box.clientWidth, scroll: box.scrollTop, first,
        offset: rows[first]!.getBoundingClientRect().top - top, button: button.getBoundingClientRect().top - top };
    });
    for (const mode of ["分层返回", "新增后返回"]) {
      await scroll.evaluate(el => { el.scrollTop = el.scrollHeight - el.clientHeight - 107; });
      await expect(source).toBeInViewport();
      const before = await position();
      expect(before.scroll).toBeGreaterThan(0);
      await source.click();
      await expect(stage.locator(".code")).toContainText("second");
      if (mode === "分层返回") {
        await button("新版第 1 行").click();
        await button("页内搜索").click();
        await expect(page.getByLabel("查找代码")).toBeFocused();
        await page.keyboard.press("Escape");
        await expect(button("复制选区")).toBeVisible();
        await page.keyboard.press("Escape");
        await expect(button("复制选区")).toHaveCount(0);
        await page.keyboard.press("Escape");
      } else {
        await probe("child-insert");
        await expect(timeline).toContainText("new child line");
        await button("返回子代理").click();
      }
      await expect(source).toBeFocused();
      const after = await position();
      console.log("VI-082", { width, origin, mode, before, after });
      if (mode === "分层返回") expect(after).toEqual(before);
      else expect(Math.abs(after.button - before.button)).toBeLessThanOrEqual(1);
      await expectStageBounds(page);
    }
    expect(errors).toEqual([]);
  });
}
