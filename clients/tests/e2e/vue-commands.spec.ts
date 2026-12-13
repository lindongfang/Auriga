import { expect, test, type Page } from "@playwright/test";
import { candidate } from "../support/file-session";

async function setup(page: Page) {
  const fixture = await candidate(page, true);
  const input = page.getByRole("combobox", { name: "搜索命令" });
  const command = async (text: string, key = "Control+k") => {
    await page.keyboard.press(key);
    await expect(input).toBeFocused();
    await input.fill(text);
    await expect(page.getByRole("option")).toHaveCount(1);
    await input.press("Enter");
    await expect(input).toHaveCount(0);
  };
  async function check() {
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    expect((await fixture.probe()).calls.filter(c => /prompt|cancel|stop|archive|session_create|steer/.test(c))).toEqual([]);
    expect(fixture.errors).toEqual([]);
  }
  const mode = (name: string) => page.evaluate(value => (window as Window & {
    archiveMode(name: string): void;
  }).archiveMode(value), name);
  return { ...fixture, command, check, input, mode };
}

for (const width of [1280, 390]) test.describe(String(width), () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });

  test("VCMD-001 顶栏、输入候选互斥与还焦", async ({ page }) => {
    const { button, input, check, command } = await setup(page);
    const editor = page.getByLabel("消息正文");
    await editor.fill("draft\n@src");
    await expect(page.locator(".choices")).toBeVisible();
    await editor.dispatchEvent("keydown", { key: "k", ctrlKey: true, isComposing: true });
    await expect(input).toHaveCount(0);
    await page.keyboard.press("Control+k");
    await expect(input).toBeFocused();
    await expect(page.locator(".choices")).toHaveCount(0);
    await input.fill("zzzzzz");
    await input.press("Enter");
    await expect(input).toBeFocused();
    await input.fill("主题");
    await input.press("ArrowDown");
    await expect(page.getByRole("option", { selected: true })).toContainText("obsidian");
    await input.press("ArrowUp");
    await expect(page.getByRole("option", { selected: true })).toContainText("daylight");
    await input.press("Escape");
    await expect(editor).toBeFocused();
    await expect(editor).toHaveValue("draft\n@src");
    await button("命令中心").click();
    await expect(input).toBeFocused();
    await check();
    await input.press("Escape");
    await expect(button("命令中心")).toBeFocused();
    await command("打开设置：快捷键", "Meta+k");
    await expect(page.getByRole("heading", { name: "快捷键" })).toBeVisible();
    await page.keyboard.press("Control+k");
    await expect(input).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(button("停止跟随")).toBeVisible();
    await check();
  });

  test("VCMD-002 归档、分支、关闭重开和迟到", async ({ page }) => {
    const { button, command, check, input, mode, probe } = await setup(page);
    await mode("delay");
    await page.keyboard.press("Control+k");
    await expect(input).toBeFocused();
    await expect.poll(async () => (await probe()).calls.filter(c => c === "session_list").length).toBeGreaterThan(1);
    await input.press("Escape");
    await mode("fail");
    await page.keyboard.press("Control+k");
    await expect(page.getByText(/归档读取失败/)).toBeVisible();
    await expect(page.getByText(/文件清单读取失败/)).toBeVisible();
    await probe(true);
    await input.fill("Stored");
    await expect(page.getByRole("option")).toHaveCount(0);
    await input.fill("/sample");
    await expect(page.getByRole("option")).toHaveCount(2);
    await input.press("Escape");
    await mode("");
    await command("Stored");
    await expect(button("恢复会话")).toBeVisible();
    await page.keyboard.press("Control+k");
    await input.fill("Stale");
    await expect(page.getByRole("option")).toHaveCount(0);
    await input.fill("feat/sessions");
    await expect(page.getByRole("option")).toHaveCount(2);
    await input.press("Enter");
    await expect(button("停止跟随")).toBeVisible();
    await check();
  });

  test("VCMD-003 源码、已删、外观和新建", async ({ page }) => {
    const { command, button, input, stage, check } = await setup(page);
    await page.keyboard.press("Control+k");
    await expect(page.getByText(/文件清单已截断/)).toBeVisible();
    for (const word of ["binary", ".PNG", "unsafe", "/root", "C:/temp"]) {
      await input.fill(word);
      await expect(page.getByRole("option")).toHaveCount(0);
    }
    await input.fill("long-list/");
    await button("下一页").click();
    await expect(page.getByRole("option", { selected: true })).toContainText("long-list/80.ts");
    await input.press("ArrowUp");
    await expect(page.getByRole("option", { selected: true })).toContainText("long-list/79.ts");
    await input.fill("src/a.ts");
    await input.press("Enter");
    await expect(button("源码")).toHaveAttribute("aria-pressed", "true");
    await command("removed");
    await expect(button("Split")).toHaveAttribute("aria-pressed", "true");
    await command("关闭协作区");
    await expect(stage).toHaveCount(0);
    await command("Slate");
    await expect(page.locator("html")).toHaveAttribute("data-theme", "slate");
    await command("极简对话");
    await command("打开设置：外观");
    await expect(button("专注")).toHaveAttribute("aria-pressed", "true");
    await page.keyboard.press("Escape");
    await command("新建项目会话");
    await expect(page.getByRole("dialog", { name: "新建会话" })).toBeVisible();
    await page.keyboard.press("Escape");
    await check();
  });
});
