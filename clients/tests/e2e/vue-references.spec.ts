import { expect, test, type Page } from "@playwright/test";
import { candidate } from "../support/file-session";
import { openAgentSession } from "../support/agent-session";

const source = "[引用工作区文件: @src/a.ts:L8-L3, @src/a.ts:L3-L8]\n\nkeep";
async function setup(page: Page, prompts: string[]) {
  const f = await candidate(page, true, prompts);
  const ref = (path: string) => f.button("定位工作区文件 @" + path);
  async function check() {
    expect(f.errors).toEqual([]);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth &&
      document.documentElement.scrollHeight <= innerHeight)).toBe(true);
    expect((await f.probe()).calls).not.toContain("session_prompt");
  }
  return { ...f, check, ref };
}

for (const pending of ["清单", "正文"]) {
  test(`VREF-002 VI-055 迟到的文件${pending}不能抢走正在输入的草稿焦点`, async ({ page }) => {
    await page.setViewportSize({ width: 1920, height: 1080 });
    const { open, button, stage, probe, errors } = await candidate(page, true, [source]);
    if (pending === "清单") {
      await page.evaluate(() => (window as typeof window & { archiveMode(mode: string): void }).archiveMode("files"));
      await button("定位工作区文件 @src/a.ts:L3-L8").click();
      await expect(stage).toContainText("正在读取清单");
    } else {
      await open();
      await button("slow").press("Enter");
      await expect(stage).toContainText("正在读取文件");
      await expect(stage.locator(".browser")).toBeFocused();
      const browser = stage.locator(".browser");
      await expect(browser).toHaveCSS("outline-style", "solid");
      // VI-061。文件标签的独立滚动层不能遮住等待面板两侧的键盘焦点环。
      const box = (await browser.boundingBox())!;
      const tabs = (await stage.locator(".files.compact").boundingBox())!;
      for (const x of [box.x, box.x + box.width - 2]) {
        const clip = { x, y: tabs.y, width: 2, height: tabs.height };
        const edge = await page.screenshot({ clip });
        const withoutTabs = await page.screenshot({ clip, style: ".files.compact { visibility: hidden !important; }" });
        expect(edge.equals(withoutTabs)).toBe(true);
      }
    }
    const input = page.getByLabel("消息正文");
    await input.fill("draft");
    await expect(input).toBeFocused();
    await probe(true);
    await expect(stage.locator(".code")).toContainText(pending === "正文" ? "late" : "file-marker");
    await expect(input).toBeFocused();
    await page.keyboard.type("!");
    await expect(input).toHaveValue("draft!");
    expect((await probe()).calls).not.toContain("session_prompt");
    expect(errors).toEqual([]);
  });
}

for (const width of [1280, 390]) test.describe(String(width), () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });
  test("VREF-001 消息原文与只读范围", async ({ page }) => {
    const { button, ref, check, probe } = await setup(page, [source, "@src/b.ts @src/a.ts:L4\nq", "@../bad.ts", "@assistant.ts", "@./OLD:L3"]);
    const links = page.getByRole("button", { name: /^定位工作区文件/ });
    await expect(links).toHaveCount(3);
    await expect(ref("src/b.ts")).toHaveCount(1);
    await expect(ref("src/a.ts:L4")).toHaveCount(1);
    const row = page.getByRole("article").filter({ has: ref("src/a.ts:L3-L8") });
    await row.getByLabel("复制消息").click();
    expect((await probe()).copied).toBe(source);
    await button("返回列表").click();
    await button("归档").click();
    await button("Stored").click();
    await expect(page.getByText(/引用工作区文件/)).toBeVisible();
    await expect(links).toHaveCount(0);
    expect((await probe()).calls.some(s => s.startsWith("workspace_"))).toBe(false);
    await check();
  });

  test("VREF-001 只读子会话下同文不出现引用按钮且不触发工作区读取", async ({ page }) => {
    const { button, stage, probe, errors } = await openAgentSession(page, "daylight", false, [], {
      root: [{ kind: "user_prompt", text: "主会话占位" }],
      agents: [{ delegationId: "id-a", subagentSessionId: "child-a", title: "Research", status: "completed",
        parentSessionId: "root", parentTurnIndex: 1, parentAnchorSeq: 1, hasHistory: true }],
      children: { "child-a": [{ kind: "user_prompt", text: "[引用工作区文件: @src/a.ts:L3-L8]\n\n@src/b.ts 子会话原文" }] },
    });
    if (width < 640) await button("打开协作区").click();
    await button("子代理").click();
    await button("Research · completed").click();
    await expect(stage).toContainText("@src/a.ts:L3-L8");
    await expect(stage).toContainText("@src/b.ts");
    // 只读子会话严禁生成文件定位按钮与编辑按钮（同步覆盖 VMSG-002 子会话不可编辑）
    await expect(stage.getByRole("button", { name: /^定位工作区文件/ })).toHaveCount(0);
    await expect(stage.getByRole("button", { name: "重新编辑" })).toHaveCount(0);
    expect((await probe()).calls.some(c => c.startsWith("workspace_"))).toBe(false);
    expect(errors).toEqual([]);
  });

  test("VREF-002 精确定位和逐层返回", async ({ page }) => {
    const { ref, stage, probe, button, check } = await setup(page, [source]);
    const input = page.getByLabel("消息正文");
    await input.fill("draft");
    const trigger = ref("src/a.ts:L3-L8");
    await trigger.click();
    await expect(stage).toContainText("实时工作区");
    await expect(stage.locator(".chosen")).toHaveCount(6);
    await expect(button("新版第 3 行")).toBeInViewport();
    expect((await probe()).targets.filter(t => t.includes("/workspace_")))
      .toEqual(["L/workspace_files_list/a/", "L/workspace_read_file/a/src/a.ts"]);
    await button("页内搜索").click();
    const searchInput = stage.getByLabel("查找代码");
    await expect(searchInput).toBeVisible();
    // 第 1 次 Esc：关闭搜索框，保留 6 行选区与文件详情
    await page.keyboard.press("Escape");
    await expect(searchInput).toHaveCount(0);
    await expect(stage.locator(".chosen")).toHaveCount(6);
    await expect(stage.locator(".code")).toBeVisible();
    // 第 2 次 Esc：清除行选区，停留在文件详情
    await page.keyboard.press("Escape");
    await expect(stage.locator(".chosen")).toHaveCount(0);
    await expect(stage.locator(".code")).toBeVisible();
    // 第 3 次 Esc：退出文件详情回到文件列表
    await page.keyboard.press("Escape");
    await expect(stage.locator(".code")).toHaveCount(0);
    await expect(stage).toBeVisible();
    // 第 4 次 Esc：关闭协作区并还焦触发按钮
    await page.keyboard.press("Escape");
    await expect(stage).toHaveCount(0);
    await expect(trigger).toBeFocused();
    await expect(input).toHaveValue("draft");
    await check();
  });

  test("VREF-002 缺失、失败和失效行号", async ({ page }) => {
    const { ref, button, stage, probe, check } = await setup(page, ["[引用工作区文件: @a.ts, @broken, @src/a.ts:L99]"]);
    await ref("a.ts").click();
    await expect(stage).toContainText("引用文件不在当前清单中");
    expect((await probe()).calls).not.toContain("workspace_read_file");
    await button("关闭协作区").click();
    await ref("broken").click();
    await expect(stage.getByRole("alert")).toBeVisible();
    await button("关闭协作区").click();
    await ref("src/a.ts:L99").click();
    await expect(stage).toContainText("引用行号已失效");
    await expect(stage.locator(".chosen")).toHaveCount(0);
    await check();
  });

  for (const pending of ["清单", "正文"]) test(`VREF-002 跨节点丢弃迟到的${pending}`, async ({ page }) => {
    const { ref, button, probe, check, stage } = await setup(page, [source, "[引用工作区文件: @slow]"]);
    const input = page.getByLabel("消息正文");
    await input.fill("local");
    if (pending === "清单") {
      await page.evaluate(() => (window as typeof window & { archiveMode(mode: string): void }).archiveMode("files"));
      await ref("src/a.ts:L3-L8").click();
      await expect(stage).toContainText("正在读取清单");
      await button("关闭协作区").click();
    } else {
      await ref("slow").click();
      await expect(stage).toContainText("正在读取文件");
      await page.keyboard.press("Escape");
      await expect(button("slow")).toBeFocused();
      await page.keyboard.press("Escape");
    }
    await expect(stage).toHaveCount(0);
    await expect(input).toHaveValue("local");
    await button("返回列表").click();
    await button("切换节点").click();
    await page.locator(".node-popover").getByRole("region", { name: "远端", exact: true }).getByRole("button", { name: "远端", exact: true }).click();
    await button("Atlas").click();
    await input.fill("remote");
    await probe(true);
    await expect(input).toBeFocused();
    await expect(input).toHaveValue("remote");
    await expect(stage).toHaveCount(0);
    expect((await probe()).targets.filter(t => t.includes("/workspace_"))).toEqual(pending === "清单"
      ? ["L/workspace_files_list/a/"]
      : ["L/workspace_files_list/a/", "L/workspace_read_file/a/slow"]);
    await check();
  });
});
