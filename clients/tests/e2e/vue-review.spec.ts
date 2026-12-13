import { expect, test, type Page } from "@playwright/test";
import { open } from "../support/prompt-session";

async function setup(page: Page) {
  const fixture = await open(page, true);
  const { button, probe, errors } = fixture;
  const dialog = page.getByRole("dialog", { name: "代码审查" });
  const fromCenter = async () => {
    await page.keyboard.press("Control+k");
    const query = page.getByLabel("搜索命令");
    await query.fill("启动代码审查");
    return page.getByRole("option");
  };
  const files = async () => {
    if (page.viewportSize()!.width < 640) {
      await button("打开协作区").click();
      await page.locator(".stage").getByRole("button", { name: "文件", exact: true }).click();
    } else await button("文件").click();
  };
  const reviews = async () => (await probe()).commands.filter(c => c.action === "session_review");
  const check = async () => {
    expect(errors).toEqual([]);
    expect((await probe()).commands.some(c => c.action === "session_prompt")).toBe(false);
    expect(await page.evaluate(() => [document.documentElement, ...document.querySelectorAll('[role="dialog"]')]
      .every(el => el.scrollWidth <= el.clientWidth))).toBe(true);
  };
  return { ...fixture, fromCenter, files, dialog, reviews, check };
}

for (const width of [1280, 390]) test.describe(String(width), () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });

  test("VREV-001 双入口复核与取消还焦", async ({ page }) => {
    const { files, button, fromCenter, signal, dialog, reviews, check } = await setup(page);
    await files();
    const trigger = button("启动代码审查");
    await trigger.click();
    await expect(dialog).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(trigger).toBeFocused();
    for (const mode of ["running", "queue", "approval"]) {
      await signal(mode);
      await expect(trigger).toBeDisabled();
      await expect(await fromCenter()).toBeDisabled();
      await page.keyboard.press("Escape");
    }
    await signal("idle");
    await trigger.click();
    await signal("queue");
    await expect(button("开始审查")).toBeDisabled();
    await signal("unsupported");
    await expect(dialog).toHaveCount(0);
    await expect(trigger).toHaveCount(0);
    await expect(await fromCenter()).toHaveCount(0);
    await page.keyboard.press("Escape");
    expect(await reviews()).toHaveLength(0);
    await check();
  });

  test("VREV-002 目标校验、空白与草稿", async ({ page }) => {
    const { input, fromCenter, dialog, reviews, button, signal, check } = await setup(page);
    await input.fill("草稿\n保留");
    await page.getByLabel("选择附件").setInputFiles({ name: "demo.txt", mimeType: "text/plain", buffer: Buffer.from("a") });
    await expect(page.getByText("demo.txt")).toBeVisible();
    await input.focus();
    await (await fromCenter()).click();
    await expect(dialog).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(input).toBeFocused();
    for (const [label, field, target] of [
      ["未提交变更", "", { type: "uncommittedChanges" }],
      ["对比基准分支", "基准分支", { type: "baseBranch", branch: "abc" }],
      ["指定提交", "提交哈希", { type: "commit", sha: "abc", title: "title" }],
      ["自定义指令", "审查指令", { type: "custom", instructions: " abc " }],
    ] as const) {
      await (await fromCenter()).click();
      await button(label).click();
      const count = (await reviews()).length;
      if (field) {
        await dialog.getByLabel(field).fill("  ");
        await button("开始审查").click();
        await expect(dialog.getByRole("alert")).toBeVisible();
        expect(await reviews()).toHaveLength(count);
        await dialog.getByLabel(field).fill(" abc ");
      }
      if (label === "指定提交") await dialog.getByLabel("提交标题（可选）").fill(" title ");
      await check();
      await button("开始审查").click();
      await expect(dialog).toHaveCount(0);
      expect(await reviews()).toHaveLength(count + 1);
      expect((await reviews()).at(-1)?.payload).toEqual({ sessionId: "s", target });
      await signal("reject");
      await expect(page.getByText(/宿主拒绝了代码审查/)).toBeVisible();
      await expect(page.locator("body")).not.toContainText("private-marker");
      await expect(input).toHaveValue("草稿\n保留");
      await expect(page.getByText("demo.txt")).toBeVisible();
    }
    await check();
  });

  test("VREV-003 原会话跟随审查正文与文件变更", async ({ page }) => {
    const { fromCenter, signal, button, check } = await setup(page);
    await (await fromCenter()).click();
    await button("开始审查").click();
    await signal("confirm");
    await expect(button("停止跟随")).toBeVisible();
    await signal("result");
    await expect(page.getByText("review output")).toBeVisible();
    await page.locator("article summary").click();
    await expect(page.getByText("reviewed.ts")).toBeVisible();
    await expect(page.getByText("+ done")).toBeVisible();
    await check();
  });
});
