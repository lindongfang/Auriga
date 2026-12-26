import { expect, test } from "@playwright/test";
import { setup } from "../support/settings-session";
import { readFileSync } from "node:fs";

const version = JSON.parse(readFileSync("apps/desktop/package.json", "utf8")).version;

for (const width of [1280, 390]) test.describe(String(width), () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });

  test("VSET-001 初始关闭、预勾选和逐次取消", async ({ page }) => {
    const { button, enter, probe, settings, check } = await setup(page);
    const selected = page.getByLabel("使用独立工作树", { exact: true });
    const policy = page.getByRole("switch");
    await enter("本机");
    await button("新建会话").click();
    await expect(selected).not.toBeChecked();
    await button("取消").click();
    await settings("远端");
    const before = await probe();
    await policy.click();
    await expect(policy).toBeChecked();
    expect(await probe()).toEqual(before);
    await button("本机").click();
    await expect(policy).not.toBeChecked();
    await button("关闭设置").click();
    await enter("远端");
    const open = async () => {
      await button("在此新建会话 · /project").click();
      await expect(selected).toBeChecked();
      await button("first").click();
    };
    const submit = button("确认新建会话");
    await open();
    await expect(submit).toBeDisabled();
    await page.getByLabel("新分支").fill("../bad");
    await expect(submit).toBeDisabled();
    await button("取消").click();
    await open();
    await selected.uncheck();
    await submit.click();
    await open();
    await page.getByLabel("新分支").fill("work/topic");
    await submit.click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    const calls = (await probe()).calls.filter(c => c.action === "session_create");
    const base = { workspacePath: "/project", harnessId: "first", title: null };
    expect(calls.map(c => [c.node, c.payload])).toEqual([["R", base], ["R", { ...base,
      useWorktree: true, newBranch: "work/topic", baseBranch: null }]]);
    await button("Alpha").click();
    await button("工作区详情").click();
    await button("派生会话").click();
    await expect(selected).toHaveCount(0);
    await expect(page.getByLabel("新分支")).toBeVisible();
    await button("取消").click();
    await button("返回列表").click();
    await page.locator(".tree-leaf").filter({ hasText: "Alpha" }).locator(".row-more-btn").click();
    await page.locator(".session-popover").getByRole("button", { name: "归档", exact: true }).click();
    await expect(page.getByRole("checkbox")).not.toBeChecked();
    await button("取消").click();
    await probe("replace");
    await settings("远端");
    await expect(policy).not.toBeChecked();
    await policy.click();
    await check();
    await page.reload();
    await settings("远端");
    await expect(policy).not.toBeChecked();
  });

  test("VSET-001 同节点新窗口不继承", async ({ page, context }) => {
    const current = await setup(page);
    await current.settings("本机");
    const policy = page.getByRole("switch");
    await policy.click();
    const other = await context.newPage();
    try {
      const second = await setup(other);
      await second.settings("本机");
      await expect(other.getByRole("switch")).not.toBeChecked();
      await expect(policy).toBeChecked();
      await second.check();
      await current.check();
    } finally { await other.close(); }
  });

  test("VSET-002 面板与键盘隔离", async ({ page }) => {
    const { button, enter, check } = await setup(page);
    await enter("本机");
    await button("Alpha").click();
    const input = page.getByLabel("消息正文");
    const side = page.locator(".sidebar");
    const stage = page.locator(".stage");
    await input.fill("draft");
    await expect(page.locator(".chat-resume-hint")).toBeVisible();
    for (const flags of [{ repeat: true }, { isComposing: true }, { keyCode: 229 }]) {
      for (const key of ["j", "b"]) await input.dispatchEvent("keydown", { key, ctrlKey: true, ...flags });
    }
    await expect(stage).toHaveCount(0);
    await expect(side).toHaveCount(width === 390 ? 0 : 1);
    for (const key of ["Control", "Meta"]) {
      await page.keyboard.press(key + "+b");
      await expect(side).toHaveCount(0);
      await page.keyboard.press(key + "+j");
      await expect(stage).toBeVisible();
      await page.keyboard.press(key + "+j");
      await expect(stage).toHaveCount(0);
      await page.keyboard.press(key + "+b");
      await expect(side).toHaveCount(width === 390 ? 0 : 1);
    }
    await button("设置").click();
    await button("快捷键").click();
    await expect(page.getByText("切换协作区")).toBeVisible();
    await page.keyboard.press("Control+j");
    await page.keyboard.press("Control+b");
    await expect(side).toHaveCount(width === 390 ? 0 : 1);
    await expect(stage).toHaveCount(0);
    await button("关闭设置").click();
    await expect(input).toHaveValue("draft");
    await page.keyboard.press("Control+b");
    await button("返回列表").click();
    await expect(button("Alpha")).toBeVisible();
    await check();
  });

  test("VSET-003 权限、通知、版本摘要与跨节点路径独立敏感标记零泄漏", async ({ page }) => {
    const consoleText: string[] = [];
    page.on("console", msg => consoleText.push(msg.text()));
    page.on("pageerror", err => consoleText.push(err.message));
    const sentinels = ["NODE_SECRET_ALPHA", "PATH_SECRET_BETA", "ERR_SECRET_GAMMA"];
    await page.addInitScript((marks: string[]) => {
      const origDefine = Object.defineProperty;
      const origClipboardDesc = Object.getOwnPropertyDescriptor(Navigator.prototype, "clipboard");
      void origDefine;
      void origClipboardDesc;
      (window as unknown as Record<string, unknown>)["__vset003Marks"] = marks;
    }, sentinels);
    const { button, settings, probe, check } = await setup(page);
    await settings("本机");
    const dialog = page.getByRole("dialog");
    await expect(dialog).not.toContainText("全局用量");
    await expect(page.getByRole("button", { name: "用量统计" })).toHaveCount(0);
    await expect(dialog).toContainText("防休眠");
    await button("通知").click();
    await expect(dialog).toContainText("无法读取");
    await button("关于").click();
    expect((await probe()).writes).toEqual([]);
    await button("复制信息").click();
    await expect(page.getByRole("status")).toContainText("已复制");
    const firstCopy = (await probe("deny")).writes;
    expect(firstCopy).toEqual(["Auriga 前端版本 · " + version + "\n宿主版本 · 2.1.4\n许可 · Apache-2.0"]);
    // 剪贴板复制只含版本与许可摘要，不含节点标识、路径或敏感标记
    for (const forbidden of ["/project", "/managed/alpha", "private-marker", ...sentinels]) {
      expect(firstCopy[0]).not.toContain(forbidden);
    }
    await button("复制信息").click();
    await expect(page.getByRole("status")).toContainText("复制失败");
    await expect(page.locator("body")).not.toContainText("private-marker");
    await button("通知端").click();
    await button("关于").click();
    await expect(dialog).toContainText("未提供");
    await button("通知").click();
    await expect(dialog).toContainText("仅可转发通知");
    await expect(button("通用")).toHaveCount(0);
    await button("快捷键").click();
    await expect(dialog).not.toContainText("命令中心");
    await expect(dialog).not.toContainText("工作区文件");
    await page.keyboard.press("Control+j");
    await page.keyboard.press("Control+k");
    await expect(page.getByRole("dialog")).toHaveCount(1);
    for (const forbidden of ["private-marker", ...sentinels]) {
      expect(consoleText.join("\n")).not.toContain(forbidden);
      await expect(page.locator("body")).not.toContainText(forbidden);
    }
    expect((await probe()).calls.every(c => c.action === "session_list" && c.node !== "N")).toBe(true);
    await check();
  });
});
