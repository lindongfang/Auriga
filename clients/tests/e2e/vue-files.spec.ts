import { expect, test } from "@playwright/test";
import { candidate } from "../support/file-session";

for (const width of [1280, 390]) test.describe(String(width), () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });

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
    await open("变更");
    await stage.locator("summary").click();
    await button("审阅快照").click();
    await expect(stage).toContainText("历史轮次快照");
    await expect(stage.locator(".code")).toContainText("past");
    expect((await probe()).calls.some(c => c.startsWith("workspace_"))).toBe(false);
    await page.keyboard.press("Escape");
    await expect(button("审阅快照")).toBeFocused();
    await button("关闭协作区").click();
    await open();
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
    await button("已归档").click();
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
    await button("新版第 2 行").click({ modifiers: ["Shift"] });
    await button("复制选区").click();
    expect((await probe()).copied).toBe("file-marker<img src=x>\nrow-3\nrow-4\nrow-5");
    await page.getByLabel("追问问题").fill("explain");
    await button("追问选区").click();
    await expect(input).toHaveValue("draft\nexplain");
    await expect(input).toBeFocused();
    await button("@src/a.ts:L2-L5").click();
    await expect(stage.locator(".chosen")).toHaveCount(4);
    await button("Split").click();
    await stage.locator(".del span").first().click();
    await expect(stage).toContainText("@src/a.ts:L2-L5");
    await button("页内搜索").click();
    await page.getByLabel("筛选文件").focus();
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
    expect((await probe()).calls).not.toContain("session_prompt");
    expect(errors).toEqual([]);
  });
});

test("WGIT-006 变更可用性、截断与迟到响应", async ({ page }) => {
  const { open, button, stage, probe, errors } = await candidate(page, true);
  const set = (mode: string, truncated = false, action = "") =>
    page.evaluate(args => {
      const fixture = window as Window & {
        fileMode(mode: string, truncated: boolean): void;
        archiveMode(mode: string): void;
      };
      fixture.fileMode(args.mode, args.truncated);
      fixture.archiveMode(args.action);
    }, { mode, truncated, action });
  await set("clean");
  await open();
  const refresh = () => button("刷新清单").click();
  for (const [mode, label] of [["clean", "当前工作区无变化"], ["unknown", "变更状态未知"],
    ["unavailable", "无法列出变更文件"]] as const) {
    await set(mode);
    await refresh();
    await expect(stage).toContainText(label);
    await set(mode, true);
    await refresh();
    await expect(stage).toContainText("共 20 项");
    await expect(stage).not.toContainText("当前工作区无变化");
    if (mode !== "clean") await expect(stage).toContainText(label);
    await expect(button("src/a.ts")).toBeVisible();
  }
  await button("src/a.ts").click();
  await expect(stage.locator(".code")).toContainText("file-marker");
  await button("返回文件列表").click();
  await set("unavailable", false, "files");
  await refresh();
  await expect(stage).toContainText("正在读取清单");
  await set("changed");
  await refresh();
  await expect(stage).toContainText("已列出 1 个变更文件");
  await probe(true);
  await button("仅看变更").click();
  await expect(button("src/a.ts")).toBeVisible();
  await expect(stage).not.toContainText("无法列出变更文件");
  await set("clean", false, "fail");
  await refresh();
  await expect(stage).toContainText("文件清单读取失败");
  await expect(button("src/a.ts")).toHaveCount(0);
  await expect(stage).not.toContainText("已列出 1 个变更文件");
  expect(errors).toEqual([]);
});

test("IID-003 跨启动审阅使用独立请求号", async ({ page }) => {
  const ids = new Set<string>();
  for (const fallback of [false, true]) {
    if (fallback) await page.addInitScript(() => Object.defineProperty(crypto, "randomUUID", { value: undefined }));
    for (let i = 0; i < 2; i++) {
      const { open, button, probe, stage } = await candidate(page);
      await open();
      await button("src/a.ts").click();
      await expect(stage.locator(".code")).toContainText("file-marker");
      const trace = await probe();
      expect(trace.targets).toContain("L/workspace_read_file/a/src/a.ts");
      expect(trace.calls).toContain("workspace_files_list");
      for (const id of trace.ids) {
        expect(ids.has(id)).toBe(false);
        ids.add(id);
      }
    }
  }
});
