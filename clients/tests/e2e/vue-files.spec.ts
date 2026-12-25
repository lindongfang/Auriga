import { expect, test } from "@playwright/test";
import { clickSummaryPart, checkSummaryTraversal } from "../support/native-summary";
import { candidate } from "../support/file-session";

for (const width of [1280, 390]) test.describe(String(width), () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });

  test("WKBN-025 纯文本着色与跨行多次命中按全局序号导航", async ({ page }) => {
    const line = 'const badge = "<script>text</script>"; // badge note';
    const { open, button, stage, errors } = await candidate(page, false, [], line + "\nreturn badge;");
    await open();
    await button("src/a.ts").click();
    const code = stage.locator(".code");
    await expect(code.locator("code").first()).toHaveText(line);
    await expect(code.locator(".tok-kw").first()).toHaveText("const");
    await expect(code.locator(".tok-cmt")).toContainText("badge note");
    await expect(code.locator("script")).toHaveCount(0);
    await button("页内搜索").click();
    const query = page.getByLabel("查找代码");
    await query.fill("BADGE");
    for (const [i, prefix] of ["const ", line.slice(0, line.lastIndexOf("badge")), "return "].entries()) {
      if (i > 0) await query.press("Enter");
      await expect(stage.locator(".count-label")).toHaveText((i + 1) + "/3");
      const match = code.locator("mark");
      await expect(match).toHaveText("badge");
      expect(await match.evaluate(m => m.previousSibling?.textContent)).toBe(prefix);
      await expect(code.locator("script")).toHaveCount(0);
      await expect(code.locator("code").first()).toHaveText(line);
    }
    await query.press("Enter");
    await expect(stage.locator(".count-label")).toHaveText("1/3");
    await query.press("Shift+Enter");
    await expect(stage.locator(".count-label")).toHaveText("3/3");
    await query.press("Escape");
    await expect(code.locator("mark")).toHaveCount(0);
    await expect(code.locator(".tok-cmt")).toContainText("badge note");
    expect(errors).toEqual([]);
  });

  test("VFIL-001 切换文件、读取双源和限制", async ({ page }) => {
    const { open, button, probe, errors, stage } = await candidate(page);
    expect((await probe()).calls).not.toContain("workspace_files_list");
    await open();
    await expect(stage).toContainText("清单已截断");
    const filter = page.getByLabel("筛选文件");
    await filter.fill("src");
    await expect(button("slow")).toHaveCount(0);
    await filter.fill("");
    await button("slow").click();
    await button("src/a.ts").click();
    await probe(true);
    await expect(stage.locator(".code")).toContainText("file-marker<img src=x>");
    await expect(stage.locator("img")).toHaveCount(0);
    await button("binary").click();
    await expect(stage).toContainText("二进制");
    await button("large").click();
    await expect(stage).toContainText("512 KiB");
    await button("blob").click();
    await button("Split").click();
    await expect(stage.locator(".code")).toContainText("新版正文");
    await expect(stage.locator(".code")).toContainText("旧版正文");
    expect(errors).toEqual([]);
  });

  test("VFIL-002 快照与实时差异导航", async ({ page }) => {
    const { open, button, probe, errors, stage } = await candidate(page);
    const timelineDiff = page.locator(".reader details").first();
    await timelineDiff.locator("summary").click();
    const snapTrigger = button("审阅快照 · src/a.ts");
    await snapTrigger.click();
    await expect(stage).toContainText("历史轮次快照");
    await expect(stage.locator(".code")).toContainText("past");
    expect((await probe()).calls.some(c => c.startsWith("workspace_"))).toBe(false);
    await page.keyboard.press("Escape");
    await expect(snapTrigger).toBeFocused();
    await open();
    await stage.getByRole("tab", { name: "变更" }).click();
    await stage.locator("summary").click();
    await button("审阅快照").click();
    await expect(stage).toContainText("历史轮次快照");
    await page.keyboard.press("Escape");
    await expect(button("审阅快照")).toBeFocused();
    await stage.getByRole("tab", { name: "全部" }).click();
    await button("src/a.ts").click();
    await button("Split").click();
    await button("下一处变更").click();
    await expect(stage.locator(".hit")).toContainText("file-marker");
    await button("下一处变更").click();
    await expect(stage.locator(".hit")).toContainText("changed");
    await button("展开上下文").click();
    await expect(stage.locator(".code")).toContainText("row-10");
    await button("换行").click();
    await expect(stage.locator(".wrap")).toBeVisible();
    await button("页内搜索").click();
    await page.getByLabel("查找代码").fill("row-10");
    await expect(stage.locator(".hit")).toContainText("row-10");
    await button("removed").click();
    await button("文件已删除，查看旧版差异").click();
    await expect(stage.locator(".code")).toContainText("row-1");
    await expect(stage.locator(".code button[aria-label]")).toHaveCount(0);
    expect(errors).toEqual([]);
  });

  test("输入区的整文件引用可预览并单独移除", async ({ page }) => {
    const { button, stage, errors } = await candidate(page);
    const input = page.getByLabel("消息正文");
    await input.fill("draft @src/a.ts");
    await page.locator(".choices").getByText("src/a.ts", { exact: true }).click();
    await button("@src/a.ts").click();
    await expect(stage.locator(".code")).toContainText("file-marker");
    await button("关闭协作区").click();
    await expect(input).toHaveValue("draft ");
    await button("移除引用 @src/a.ts").click();
    await expect(button("@src/a.ts")).toHaveCount(0);
    expect(errors).toEqual([]);
  });

  test("VFIL-003 文件名保留首个 @，归档只能查看", async ({ page }) => {
    const { open, button, stage, errors } = await candidate(page);
    await open();
    await button("@scope/a.ts").click();
    await button("新版第 2 行").click();
    await button("引用回对话").click();
    await button("@@scope/a.ts:L2").click();
    await expect(button("@scope/a.ts")).toHaveAttribute("aria-current", "true");
    await expect(stage.locator(".chosen")).toHaveCount(1);
    await button("关闭协作区").click();
    await button("返回列表").click();
    await button("Other").click();
    await expect(page.getByLabel("消息正文")).toHaveValue("");
    await expect(button("@@scope/a.ts:L2")).toHaveCount(0);
    await button("返回列表").click();
    await button("归档").click();
    await button("Stored").click();
    await open();
    await button("src/a.ts").click();
    await button("新版第 2 行").click();
    await expect(button("引用回对话")).toBeDisabled();
    await expect(button("引用整份文件")).toBeDisabled();
    await expect(page.getByLabel("消息正文")).toHaveCount(0);
    expect(errors).toEqual([]);
  });

  test("VFIL-003 选区、复制、引用和逐层返回", async ({ page }) => {
    const { open, button, probe, stage, errors } = await candidate(page);
    const input = page.getByLabel("消息正文");
    await input.fill("draft");
    await open();
    await button("src/a.ts").click();
    await button("新版第 5 行").click();
    await expect(stage).toContainText("@src/a.ts:L5");
    // VFIL-003 补充：再次点击第 5 行取消选区
    await button("新版第 5 行").click();
    await expect(stage.locator(".chosen")).toHaveCount(0);
    await expect(stage).not.toContainText("@src/a.ts:L5");
    // 重选第 5 行后 Shift 反向扩选至第 2 行
    await button("新版第 5 行").click();
    await expect(stage).toContainText("@src/a.ts:L5");
    await button("新版第 2 行").click({ modifiers: ["Shift"] });
    await button("复制选区").click();
    expect((await probe()).copied).toBe("file-marker<img src=x>\nrow-3\nrow-4\nrow-5");
    // VFIL-003 补充：输入带首尾空格的单行问题，追问选区必须原样保留首尾空格
    await page.getByLabel("追问问题").fill("  explain with spaces  ");
    await button("追问选区").click();
    await expect(input).toHaveValue("draft\n  explain with spaces  ");
    await expect(input).toBeFocused();
    await button("@src/a.ts:L2-L5").click();
    await expect(stage.locator(".chosen")).toHaveCount(4);
    await button("Split").click();
    await stage.locator(".del span").first().click();
    await expect(stage).toContainText("@src/a.ts:L2-L5");
    await button("页内搜索").click();
    await expect(page.getByLabel("筛选文件")).toHaveCount(0);
    const copyPath = button("复制文件路径");
    await expect(copyPath).toBeInViewport();
    await copyPath.focus();
    await expect(copyPath).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(page.getByLabel("查找代码")).toHaveCount(0);
    await expect(stage).toContainText("@src/a.ts:L2-L5 · 4 行");
    await button("关闭协作区").focus();
    await page.keyboard.press("Escape");
    await expect(stage.locator(".chosen")).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(button("src/a.ts")).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(button("@src/a.ts:L2-L5")).toBeFocused();
    // VFIL-003 补充：来源引用控件卸载后退出协作区，焦点回退到可用的后备控件（不丢失）
    await button("@src/a.ts:L2-L5").click();
    await expect(stage.locator(".code")).toBeVisible();
    if (width === 1280) {
      await button("移除引用 @src/a.ts:L2-L5").click();
      await expect(button("@src/a.ts:L2-L5")).toHaveCount(0);
      await button("关闭协作区").click();
      await expect(stage).toBeHidden();
      expect(await page.evaluate(() => document.activeElement !== document.body)).toBe(true);
    }
    expect((await probe()).calls).not.toContain("session_prompt");
    expect(errors).toEqual([]);
  });

  test("WKBN-027 宽窄屏与三主题下切换主会话清空审阅返回栈且零 XSS 执行", async ({ page }) => {
    const { open, button, stage, errors } = await candidate(page, false, [], "<img src=x onerror=window.__xss=1><script>window.__xss=2</script>\nconst ok = 1;");
    for (const theme of ["daylight", "obsidian", "slate"]) {
      await page.evaluate(t => { document.documentElement.dataset.theme = t; }, theme);
      const diffCard = page.locator(".reader details").first();
      if ((await diffCard.getAttribute("open")) === null) await diffCard.locator("summary").click();
      await button("审阅快照 · src/a.ts").click();
      await expect(stage).toContainText("历史轮次快照");
      await expect(stage.locator("img, script, [onerror]")).toHaveCount(0);
      expect(await page.evaluate(() => "__xss" in window)).toBe(false);
      await page.keyboard.press("Escape");
    }
    // 打开实时文件后直接切换主会话至 Other：旧审阅与返回栈立即清空
    await open();
    await button("src/a.ts").click();
    await expect(stage.locator(".code")).toContainText("const ok = 1;");
    if (width === 390) {
      await stage.getByRole("button", { name: "关闭协作区" }).click();
      await button("返回列表").click();
    } else if (await button("展开会话栏").isVisible()) {
      await button("展开会话栏").click();
    }
    await button("Other").click();
    await expect(stage.locator(".code")).toHaveCount(0);
    await expect(page.locator("main img, main script, main [onerror]")).toHaveCount(0);
    expect(await page.evaluate(() => "__xss" in window)).toBe(false);
    expect(errors).toEqual([]);
  });
});

test("WKBN-027 VI-084 变更文件名混合输入保留路径和快照入口", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 600 });
  const { stage, open, button, errors } = await candidate(page);
  await open();
  await stage.getByRole("tab", { name: "变更" }).click();
  const summary = stage.locator(".diff-item > summary");
  await clickSummaryPart(page, summary.locator(".diff-name"));
  await checkSummaryTraversal(page, summary, button("审阅快照"));
  await expect(summary).toHaveAttribute("title", "src/a.ts");
  expect(errors).toEqual([]);
});
