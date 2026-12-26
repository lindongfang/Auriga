import { expect, test, type Page } from "@playwright/test";
import { candidate } from "../support/file-session";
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
    const fixture = await setup(page);
    const { files, button, fromCenter, signal, dialog, reviews, check } = fixture;
    await files();
    const trigger = button("启动代码审查");
    await trigger.click();
    await expect(dialog).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(trigger).toBeFocused();
    for (const [mode, reason] of [
      ["running", "请等待当前回合结束"],
      ["queue", "请等待排队消息处理完成"],
      ["approval", "请先处理待审批或待回答事项"],
    ] as const) {
      await signal(mode);
      await expect(trigger).toBeDisabled();
      await expect(trigger).toHaveAttribute("title", reason);
      const option = await fromCenter();
      await expect(option).toBeDisabled();
      await expect(option).toContainText(reason);
      await page.keyboard.press("Escape");
    }
    // 待追问态（pending elicitation_card）双入口禁用并展示各自禁用原因文案
    await signal("idle");
    if (width < 640) await button("关闭协作区").click();
    await button("工作区详情").click();
    await button("跟随").click();
    await page.keyboard.press("Escape");
    if (width < 640) await files();
    await fixture.push({
      itemKey: "ask-1", kind: "elicitation_card", turnIndex: 1, isComplete: true, textDelta: "",
      elicitationCard: { elicitationId: "q-1", mode: "form", allowCustomInput: false, status: "pending", questions: [] },
    });
    await expect(trigger).toBeDisabled();
    await expect(trigger).toHaveAttribute("title", "请先处理待审批或待回答事项");
    const askOption = await fromCenter();
    await expect(askOption).toBeDisabled();
    await expect(askOption).toContainText("请先处理待审批或待回答事项");
    await page.keyboard.press("Escape");
    await fixture.push({
      itemKey: "ask-1", kind: "elicitation_card", turnIndex: 1, isComplete: true, textDelta: "",
      elicitationCard: { elicitationId: "q-1", mode: "form", allowCustomInput: false, status: "cancelled", questions: [] },
    }, 1);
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

  for (const mode of ["lost", "revoked"]) test("VREV-001 归档与表单打开后失去授权 " + mode, async ({ page }) => {
    const { button, probe, errors } = await candidate(page, true);
    await page.keyboard.press("Control+k");
    await page.getByLabel("搜索命令").fill("Stored");
    await page.getByRole("option").click();
    await expect(button("恢复会话")).toBeVisible();
    await page.keyboard.press("Control+k");
    await page.getByLabel("搜索命令").fill("启动代码审查");
    await expect(page.getByText("没有匹配的命令")).toBeVisible();
    await page.keyboard.press("Escape");
    await button("返回列表").click();
    await button("切换节点").click();
    const pop = page.locator(".node-popover");
    await pop.getByRole("region", { name: "远端", exact: true }).getByRole("button", { name: "远端", exact: true }).click();
    await button("Atlas").click();
    await expect(page.locator(".chat-resume-hint")).toBeVisible();
    await page.keyboard.press("Control+k");
    await page.getByLabel("搜索命令").fill("启动代码审查");
    await page.getByRole("option").click();
    await expect(button("开始审查")).toBeEnabled();
    await page.evaluate(value => (window as typeof window & { archiveMode(s: string): void }).archiveMode(value), mode);
    await expect(button("开始审查")).toHaveCount(0);
    const remote = page.getByRole("region", { name: "远端", exact: true });
    await expect(remote).toBeVisible();
    await button("切换节点").click();
    await expect(pop.getByRole("region", { name: "远端", exact: true }).getByRole("button", { name: "远端", exact: true })).toHaveCount(0);
    await page.keyboard.press("Enter");
    expect((await probe()).calls).not.toContain("session_review");
    expect(errors).toEqual([]);
  });

  test("VREV-002 目标校验、空白与草稿", async ({ page }) => {
    const { input, fromCenter, dialog, reviews, button, signal, check } = await setup(page);
    await input.fill("草稿\n保留");
    await page.getByLabel("选择附件").setInputFiles({ name: "demo.txt", mimeType: "text/plain", buffer: Buffer.from("a") });
    await expect(button("demo.txt 移除附件")).toBeVisible({ timeout: 10000 });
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
      await expect(button("demo.txt 移除附件")).toBeVisible({ timeout: 10000 });
    }
    await check();
  });

  test("VREV-003 原会话跟随审查正文与文件变更", async ({ page }) => {
    const { fromCenter, signal, button, check } = await setup(page);
    await (await fromCenter()).click();
    await button("开始审查").click();
    await signal("confirm");
    await expect(page.locator(".chat-resume-hint")).toBeVisible();
    await signal("result");
    await expect(page.getByText("review output")).toBeVisible();
    await page.locator("article summary").click();
    await expect(page.getByText("reviewed.ts")).toBeVisible();
    await expect(page.getByText("+ done")).toBeVisible();
    await check();
  });

  test("VREV-003 跨节点同标识会话切换释放旧回执与迟到事件零污染", async ({ page }) => {
    const fixture = await open(page, true, false, { row: {}, remote: { title: "RemoteSameId" } });
    const { button, signal, input, errors } = fixture;
    await input.fill("local-draft");
    await page.keyboard.press("Control+k");
    await page.getByLabel("搜索命令").fill("启动代码审查");
    await page.getByRole("option").click();
    await button("开始审查").click();
    // 审查回执前切换至远端节点同标识会话 s 并输入独立草稿
    if (width < 809) await button("返回列表").click();
    await button("切换节点").click();
    const pop = page.locator(".node-popover");
    await pop.getByRole("region", { name: "远端", exact: true }).getByRole("button", { name: "远端", exact: true }).click();
    await button("Remote").click();
    await expect(page.locator(".chat-resume-hint")).toBeVisible();
    await input.fill("remote-same-id-draft");
    // 放行旧节点（本机 L）的确认回执与迟到审查增量
    await signal("confirm");
    await signal("result");
    await expect(input).toHaveValue("remote-same-id-draft");
    await expect(page.locator(".reader")).not.toContainText("review output");
    await expect(page.locator(".reader")).not.toContainText("reviewed.ts");
    expect(errors).toEqual([]);
  });
});
