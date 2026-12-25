import { expect, test, type Page } from "@playwright/test";
import type { PlanChecklistItemStatus, TimelineDelta, TimelineGenerationToken, TimelineHistoryItem } from "@auriga/contract-client";
import { capabilities } from "../support/contract-capabilities";
import { open } from "../support/prompt-session";

const row = {
  workspacePath: "/project", harnessId: "自定义-Atlas", isRunning: true,
  capabilities: { ...capabilities, supportsFork: true },
};
const alternate = { harnessId: "Other-driver" };
const current: PlanChecklistItemStatus[] = ["completed", "in_progress", "pending"];
function plan(statuses: PlanChecklistItemStatus[], title = "当前计划") {
  return { kind: "plan_checklist", itemKey: "plan", turnIndex: 3, isComplete: true, textDelta: null,
    planChecklist: { title, items: statuses.map((status, i) => ({ status, id: String(i), text: title + "-" + i })) } } satisfies TimelineDelta;
}

async function capture(page: Page, name: string) {
  await page.screenshot({ path: test.info().outputPath(name + ".png") });
  const overflow = await page.evaluate(() => [document.documentElement,
    ...document.querySelectorAll(".dock, .tools, .left-tools, .right-tools, .tools button")]
    .filter(el => el.scrollWidth > el.clientWidth + 1 || el.scrollHeight > el.clientHeight + 1)
    .map(el => el.className));
  expect(overflow).toEqual([]);
}

for (const viewport of [{ width: 1280, height: 800 }, { width: 390, height: 600 }]) {
  test.describe(String(viewport.width), () => {
    test.use({ viewport });

    test("VI-086 排队数只跟随当前摘要，满队、上传、取消和回填互不覆盖", async ({ page }) => {
      const { input, button, update, probe, resumeUpload, errors } = await open(page, false, true, { row, holdUpload: true });
      const dock = page.getByRole("group", { name: "消息输入区" });
      const count = dock.getByText(/^排队中 \d+ 条$/);
      const notice = dock.locator(".dock-status");
      await expect(count).toHaveCount(0);
      await input.fill("  原稿\n下一行  ");
      await update({ queuedInputs: 1 });
      await expect(button("排队")).toBeEnabled();
      await capture(page, "queue-1");
      await expect(count).toHaveText("排队中 1 条");
      await update({ queuedInputs: 2 });
      await expect(count).toHaveText("排队中 2 条");
      await expect(input).toBeFocused();
      await input.press("Enter");
      await expect(input).toHaveValue("");
      await expect(count).toHaveText("排队中 2 条");
      await update({ queuedInputs: 3 });
      await input.fill("保留");
      await input.press("Enter");
      await expect(button("排队")).toBeDisabled();
      await expect(input).toHaveValue("保留");
      await expect(count).toHaveText("排队中 3 条");
      await expect(notice).toContainText("排队已满，草稿已保留");
      await capture(page, "queue-full");
      await page.getByLabel("选择附件").setInputFiles({ name: "文件.txt", mimeType: "text/plain", buffer: Buffer.from("x") });
      await expect(notice).toContainText("正在上传");
      await expect(count).toHaveText("排队中 3 条");
      await resumeUpload();
      await button("文件.txt 移除附件").click();
      await input.clear();
      await button("停止").click();
      await expect(count).toHaveText("排队中 3 条");
      await update({ isRunning: false, queuedInputs: 0 });
      await expect(count).toHaveCount(0);
      const refill = button("重新编辑未发送消息");
      await input.fill("新草稿");
      await expect(refill).toBeDisabled();
      await input.clear();
      await refill.click();
      await expect(input).toBeFocused();
      await expect(input).toHaveValue(" first\nsecond ");
      expect((await probe()).commands.filter(c => /session_(prompt|cancel|prewarm|config_update|steer)/.test(c.action)))
        .toEqual([{ action: "session_prompt", payload: { sessionId: "s", text: "  原稿\n下一行  ", attachmentBlobIds: [] } },
          { action: "session_cancel", payload: { sessionId: "s" } }]);
      expect(errors).toEqual([]);
    });

    test("VI-087 主清单可原地展开，全部完成后等回合结束再隐藏", async ({ page }) => {
      const { input, push, update, probe, errors } = await open(page, false, true, { row });
      const dock = page.locator(".dock");
      const bar = dock.getByRole("progressbar");
      const toggle = dock.getByRole("button", { name: /任务进度/ });
      await expect(bar).toHaveCount(0);
      await input.fill("保留草稿");
      const before = await probe();
      await push(plan(current));
      await expect(page.locator(".reader")).toContainText("当前计划 · 1/3");
      await capture(page, "progress-1");
      await expect(bar).toHaveAttribute("aria-valuenow", "1");
      await expect(bar).toHaveAttribute("aria-valuemax", "3");
      await expect(toggle).toContainText("1/3");
      await expect(input).toBeFocused();
      await toggle.press("Enter");
      await expect(toggle).toHaveAttribute("aria-expanded", "true");
      for (const label of ["完成", "进行中", "待处理"]) await expect(dock).toContainText(label);
      await expect(dock.getByRole("checkbox")).toHaveCount(0);
      await capture(page, "progress-expanded");
      await toggle.press("Space");
      await expect(dock).not.toContainText("当前计划-0");
      await toggle.click();
      await push({ ...plan(["pending"], "子任务"), subagentSessionId: "child" });
      await expect(dock).not.toContainText("子任务");
      await input.focus();
      const field = await input.elementHandle();
      for (let i = 0; i < 25; i++) await push({ kind: "assistant_message", itemKey: "reply", turnIndex: 3,
        textDelta: "连续更新".repeat(100) + i, isComplete: false }, 5);
      await expect(input).toBeFocused();
      expect(await field.evaluate(el => el === document.activeElement)).toBe(true);
      await expect(input).toHaveValue("保留草稿");
      await expect(toggle).toHaveAttribute("aria-expanded", "true");
      await push(plan(["completed", "completed", "completed"]), 3);
      await expect(toggle).toContainText("3/3");
      await expect(bar).toHaveAttribute("aria-valuenow", "3");
      await capture(page, "progress-done-running");
      await update({ isRunning: false });
      await expect(bar).toHaveCount(0);
      await expect(dock).not.toContainText("当前计划");
      await expect(input).toBeFocused();
      await capture(page, "progress-ended");
      expect(await probe()).toEqual(before);
      expect(errors).toEqual([]);
    });

    test("VI-087 下一轮只有新输入时，摘要先到也不能重显已结束的清单", async ({ page }) => {
      const { input, push, update, probe, errors } = await open(page, false, true, { row });
      const bar = page.locator(".dock").getByRole("progressbar");
      const history = page.locator(".reader");
      await push(plan(["completed", "completed", "completed"]));
      await expect(bar).toHaveAttribute("aria-valuenow", "3");
      await update({ isRunning: false });
      await expect(bar).toHaveCount(0);
      await input.fill("下一轮");
      await input.press("Enter");
      await expect(input).toHaveValue("");
      await update({ isRunning: true });
      await capture(page, "new-run-summary");
      await expect.soft(bar).toHaveCount(0);
      await push({ itemKey: "new-prompt", kind: "user_prompt", turnIndex: 4, isComplete: true, textDelta: "下一轮" });
      await expect(history).toContainText("下一轮");
      await expect(history).toContainText("当前计划 · 3/3");
      await capture(page, "new-run-prompt");
      await expect.soft(bar).toHaveCount(0);
      await push({ ...plan(current, "下一计划"), turnIndex: 4 });
      await expect(bar).toHaveAttribute("aria-valuenow", "1");
      await expect(page.locator(".dock")).toContainText("下一计划");
      expect((await probe()).commands.filter(c => /session_(prompt|cancel|prewarm|config_update)/.test(c.action)))
        .toEqual([{ action: "session_prompt", payload: { sessionId: "s", text: "下一轮", attachmentBlobIds: [] } }]);
      expect(errors).toEqual([]);
    });

    for (const summaryFirst of [false, true]) {
      const order = summaryFirst ? "新轮摘要先到" : "旧页先到";
      test("VI-091 同代重读后不重显已结束进度，" + order, async ({ page }) => {
        const item = (kind: TimelineHistoryItem["kind"], key: string, text: string, seq: number): TimelineHistoryItem => ({
          kind, itemKey: key, turnIndex: 3, text, isComplete: true, mergeMode: "replace",
          stamp: { generation: "g" as TimelineGenerationToken, eventSeq: seq, anchorSeq: seq },
        });
        const complete = plan(["completed"], "已完成计划");
        const { button, input, update, push, probe, resumeHistory, errors } = await open(page, false, true, {
          row, holdReread: true, history: [
            item("user_prompt", "question", "上轮问题", 1),
            { ...item("plan_checklist", complete.itemKey, "", 2), planChecklist: complete.planChecklist },
            item("assistant_message", "answer", "上轮回复", 3),
          ],
        });
        const reader = page.locator(".reader");
        const dock = page.getByRole("group", { name: "消息输入区" });
        const bar = dock.getByRole("progressbar");
        await expect(reader).toContainText("上轮回复");
        await expect(bar).toHaveAttribute("aria-valuenow", "1");
        await update({ isRunning: false });
        await expect(bar).toHaveCount(0);

        await button("工作区详情").click();
        await button("重新读取").click();
        await expect.poll(async () => (await probe()).commands.filter(c => c.action === "session_history_page").length).toBe(2);
        if (summaryFirst) await update({ isRunning: true });
        await resumeHistory();
        await expect(reader).toContainText("上轮回复");
        await expect(reader).toContainText("已完成计划 · 1/1");
        if (!summaryFirst) await update({ isRunning: true });
        await expect(button("停止")).toBeVisible();
        await capture(page, "reread-before-prompt");
        await expect.soft(bar).toHaveCount(0);

        if (await button("跟随").isVisible()) await button("跟随").click();
        await input.focus();
        await push({ kind: "user_prompt", itemKey: "next", turnIndex: 4, textDelta: "新轮问题", isComplete: true });
        await expect(reader).toContainText("新轮问题");
        await expect(bar).toHaveCount(0);
        // 标题与业务键均复用，新轮的全完成清单仍须等运行结束才隐藏。
        await push({ ...complete, turnIndex: 4 });
        await expect(bar).toHaveAttribute("aria-valuenow", "1");
        await expect(dock).toContainText("已完成计划");
        await update({ isRunning: false });
        await expect(bar).toHaveCount(0);
        await expect(input).toBeFocused();
        await expect(input).toHaveValue("");
        expect((await probe()).commands.filter(c => /session_(prompt|cancel|prewarm|config_update|steer)/.test(c.action))).toEqual([]);
        expect(errors).toEqual([]);
      });
    }

    test("VI-087 空清单、切换会话及换代后不带入旧进度", async ({ page }) => {
      const { button, push, update, errors } = await open(page, false, true, { row, alternate });
      const dock = page.locator(".dock");
      const toggle = dock.getByRole("button", { name: /任务进度/ });
      await push(plan(current));
      await expect(toggle).toBeVisible();
      await toggle.click();
      await push(plan([]), 3);
      await expect(toggle).toHaveCount(0);
      await push(plan(current), 3);
      await expect(toggle).toHaveAttribute("aria-expanded", "false");
      await toggle.click();
      await update({ queuedInputs: 2 });
      await button("返回列表").click();
      await button("Other").click();
      await expect(dock.locator(".tools")).toContainText("Other-driver");
      await expect(toggle).toHaveCount(0);
      await expect(dock).not.toContainText("排队中");
      await button("返回列表").click();
      await button("Test").click();
      await expect(dock.locator(".tools")).toContainText(row.harnessId);
      await expect(toggle).toHaveAttribute("aria-expanded", "false");
      await expect(dock).not.toContainText("当前计划-0");
      await update({ generation: "new" });
      await expect(toggle).toHaveCount(0);
      await expect(dock).not.toContainText("当前计划");
      expect(errors).toEqual([]);
    });

    test("VI-092 空名单只展示观测和注明来源的默认值", async ({ page }) => {
      const { input, probe, update, errors, button } = await open(page, false, true, {
        row: { ...row, isRunning: false, model: "native-model", permissionMode: "ask" },
      });
      if (await button("跟随").isVisible()) await button("跟随").click();
      const tools = page.locator(".dock .tools");
      const selectors = tools.getByRole("button", { name: /^(模型|权限模式|推理强度) · / });
      await input.fill("保留正文");
      await expect(selectors).toHaveCount(0);
      await expect(tools.getByText("模型 · native-model", { exact: true })).toBeVisible();
      await expect(tools.getByText("权限模式 · ask", { exact: true })).toBeVisible();
      await capture(page, "observations");
      await update({ model: null, permissionMode: null, capabilities: {
        ...capabilities, defaultModel: "base", defaultPermissionMode: "ask",
      } });
      await expect(tools.getByText("模型（默认） · base", { exact: true })).toBeVisible();
      await expect(tools.getByText("权限模式（默认） · ask", { exact: true })).toBeVisible();
      await expect(selectors).toHaveCount(0);
      await capture(page, "declared-defaults");
      await update({ model: null, permissionMode: null, capabilities });
      await expect(tools).not.toContainText("模型");
      await expect(tools).not.toContainText("权限模式");
      await expect(selectors).toHaveCount(0);
      await expect(input).toHaveValue("保留正文");
      expect((await probe()).commands.filter(c => /session_(config_update|prompt|prewarm)/.test(c.action))).toEqual([]);
      expect(errors).toEqual([]);
    });

    for (const label of ["模型", "权限模式"]) {
      test("VI-092 撤下" + label + "名单时收起弹层，恢复时不自动重开", async ({ page }) => {
        const full = { ...capabilities, models: ["base", "extra"],
          permissionModes: [{ id: "ask", label: "询问", dangerous: false }] };
        const { input, update, probe, button, errors } = await open(page, false, true, {
          row: { ...row, isRunning: false, model: "extra", permissionMode: "ask", capabilities: full },
        });
        if (await button("跟随").isVisible()) await button("跟随").click();
        const model = button("模型 · extra");
        const permission = button("权限模式 · 询问");
        const selector = label === "模型" ? model : permission;
        const other = label === "模型" ? permission : model;
        const dialog = page.getByRole("dialog").filter({ has: page.locator(".select-menu") });
        await expect(selector).toBeEnabled();
        await input.fill("原稿");
        await selector.click();
        await expect(dialog).toBeVisible({ timeout: 15_000 });
        await expect(dialog.locator("button:focus")).toHaveCount(1);
        await update({ capabilities: label === "模型" ? { ...full, models: [] } : { ...full, permissionModes: [] } });
        await expect(page.getByRole("button", { name: new RegExp("^" + label + " · ") })).toHaveCount(0);
        await expect(dialog).toHaveCount(0);
        await expect(page.locator(".select-menu")).toHaveCount(0);
        await expect(input).toBeFocused();
        await expect(other).toBeEnabled();
        await capture(page, "choices-withdrawn");
        await update({ capabilities: full });
        await expect(selector).toBeEnabled();
        await expect(selector).toHaveAttribute("aria-expanded", "false");
        await expect(input).toBeFocused();
        await expect(dialog).toHaveCount(0);
        await selector.click();
        await expect(dialog).toBeVisible({ timeout: 15_000 });
        await expect(dialog.locator("button:focus")).toHaveCount(1);
        await update({ model: null, permissionMode: null, capabilities });
        await expect(dialog).toHaveCount(0);
        await expect(model).toHaveCount(0);
        await expect(permission).toHaveCount(0);
        await expect(input).toBeFocused();
        await update({ model: "extra", permissionMode: "ask", capabilities: full });
        await expect(selector).toBeEnabled();
        await expect(selector).toHaveAttribute("aria-expanded", "false");
        await expect(page.locator(".select-menu")).toHaveCount(0);
        await selector.click();
        await expect(dialog).toBeVisible({ timeout: 15_000 });
        await expect(dialog.locator("button:focus")).toHaveCount(1);
        await page.keyboard.press("Escape");
        await expect(selector).toBeFocused();
        await other.focus();
        await update({ capabilities: label === "模型" ? { ...full, models: [] } : { ...full, permissionModes: [] } });
        await expect(selector).toHaveCount(0);
        await expect(other).toBeFocused();
        await expect(input).toHaveValue("原稿");
        expect((await probe()).commands.filter(c => /session_(config_update|prompt|prewarm)/.test(c.action))).toEqual([]);
        expect(errors).toEqual([]);
      });
    }

    test("VI-088 锁定驱动与分叉菜单共用会话权限，键盘逐层还焦", async ({ page }) => {
      const driver = "自定义-Atlas-" + "long".repeat(25);
      const source = { ...row, harnessId: driver, isRunning: false, model: "extra", permissionMode: "ask",
        capabilities: { ...row.capabilities, models: ["base", "extra"], defaultModel: "base",
          supportsEffort: true, supportedEfforts: ["deep"],
          permissionModes: [{ id: "ask", label: "询问", dangerous: false }] } };
      const { input, button, update, probe, errors } = await open(page, false, true, { row: source, alternate });
      const tools = page.locator(".dock .tools");
      const trigger = tools.getByRole("button", { name: "分叉菜单" });
      const item = page.getByRole("menuitem", { name: "从当前会话分叉" });
      await button("工作区详情").click();
      await expect(button("派生会话")).toHaveCount(1);
      await page.keyboard.press("Escape");
      await input.fill("保留原稿");
      await capture(page, "driver-options");
      await expect.soft(tools.getByText(driver, { exact: true })).toBeVisible();
      await expect(trigger).toBeEnabled();
      await expect(tools.getByLabel("已锁定驱动 · " + driver)).toBeVisible();
      await expect(button("模型 · extra")).toBeVisible();
      await expect(button("权限模式 · 询问")).toBeVisible();
      const before = await probe();
      await trigger.press("Enter");
      await expect(trigger).toHaveAttribute("aria-expanded", "true");
      await expect(item).toBeVisible();
      await expect(item).toBeFocused();
      await capture(page, "fork-menu");
      await item.press("Escape");
      await expect(trigger).toBeFocused();
      expect(await probe()).toEqual(before);
      await trigger.press("ArrowDown");
      await expect(item).toBeFocused();
      await item.press("Enter");
      await expect(page.getByRole("dialog")).toContainText("原生派生");
      await page.keyboard.press("Escape");
      await expect(trigger).toBeFocused();
      await expect(input).toHaveValue("保留原稿");
      await trigger.click();
      await expect(item).toBeVisible();
      await update({ worktreeCleaned: true });
      await expect(trigger).toHaveCount(0);
      await expect(item).toHaveCount(0);
      await button("工作区详情").click();
      await expect(button("派生会话")).toHaveCount(0);
      await page.keyboard.press("Escape");
      await update({ capabilities: { ...capabilities, supportsFork: false } });
      await trigger.click();
      await item.click();
      await expect(page.getByRole("dialog")).toContainText("不继承历史");
      await page.keyboard.press("Escape");
      await expect(trigger).toBeFocused();
      await button("返回列表").click();
      await button("Other").click();
      await expect(tools).toContainText("Other-driver");
      await expect(trigger).toHaveCount(0);
      await expect(tools).not.toContainText(driver);
      expect((await probe()).commands.filter(c => /session_(prompt|cancel|fork|create|prewarm|config_update)/.test(c.action))).toEqual([]);
      expect(errors).toEqual([]);
    });

    test("VI-086/087/088 长草稿、多个附件、满队与展开清单同时可读", async ({ page }) => {
      const source = { ...row, harnessId: "studio-dev-team-workbench", queuedInputs: 3,
        model: "quality-benchmark", permissionMode: "ask",
        capabilities: { ...row.capabilities, models: ["quality-benchmark"], supportsEffort: true,
          supportedEfforts: ["deep"], permissionModes: [{ id: "ask", label: "每次都要先确认", dangerous: false }] } };
      const { input, push, button, errors, probe } = await open(page, false, true, { row: source });
      const draft = Array.from({ length: 9 }, (_, i) => "保留草稿 " + (i + 1)).join("\n");
      const longName = "文件列表校对".repeat(10);
      await push(plan([...current, ...current, ...current], longName));
      await page.getByLabel("选择附件").setInputFiles([0, 1, 2].map(i => ({
        name: i + "-" + longName + ".txt", mimeType: "text/plain", buffer: Buffer.from("plain"),
      })));
      await expect(page.locator(".chip-pair")).toHaveCount(3);
      await input.fill(draft);
      const toggle = page.locator(".dock").getByRole("button", { name: /任务进度/ });
      await toggle.click();
      await input.focus();
      await expect(button("排队")).toBeDisabled();
      await expect(input).toHaveValue(draft);
      await expect(page.locator(".dock-status")).toContainText("排队已满，草稿已保留");
      await expect(page.locator(".dock")).toContainText("排队中 3 条");
      await capture(page, "combined");
      const reader = page.locator(".reader-stage");
      expect(await reader.evaluate(el => el.clientHeight)).toBeGreaterThanOrEqual(80);
      const separation = await page.locator(".chips").evaluate(el =>
        document.querySelector(".composer-input")!.getBoundingClientRect().top - el.getBoundingClientRect().bottom);
      expect(separation).toBeGreaterThanOrEqual(6);
      await expect(input).toBeFocused();
      await expect(page.locator(".dock .tools")).toBeInViewport({ ratio: 1 });
      await expect(toggle).toBeInViewport({ ratio: 1 });
      await expect(page.locator(".dock-status")).toBeInViewport({ ratio: 1 });
      for (const [theme, next] of [["daylight", "obsidian"], ["obsidian", "slate"]] as const) {
        await button("切换主题 · " + theme).click();
        await expect(page.locator("html")).toHaveAttribute("data-theme", next);
        await expect(input).toHaveValue(draft);
        await capture(page, "combined-" + next);
      }
      const list = page.locator(".dock").getByRole("list", { name: "任务清单" });
      await toggle.press("Tab");
      await expect(list).toBeFocused();
      await list.press("End");
      await expect.poll(() => list.evaluate(el => el.scrollHeight - el.clientHeight - el.scrollTop)).toBeLessThan(2);
      const last = list.getByRole("listitem").last();
      await expect(last).toContainText(longName + "-8");
      await expect(last).toBeInViewport();
      await capture(page, "combined-list-end");
      await list.press("Tab");
      for (let i = 0; i < 3; i++) {
        const preview = button("预览附件 " + i + "-" + longName + ".txt");
        await expect(preview).toBeFocused();
        await expect(preview).toBeInViewport();
        if (i === 2) {
          await preview.press("Enter");
          await expect(page.getByRole("dialog").locator("pre")).toHaveText("plain");
          await page.keyboard.press("Escape");
          await expect(preview).toBeFocused();
        }
        await page.keyboard.press("Tab");
        const remove = button(i + "-" + longName + ".txt 移除附件");
        await expect(remove).toBeFocused();
        if (i === 2) {
          await page.keyboard.press("Tab");
          await expect(input).toBeFocused();
          await page.keyboard.press("Shift+Tab");
          await expect(remove).toBeFocused();
        }
        await page.keyboard.press(i === 2 ? "Enter" : "Tab");
      }
      await expect(page.locator(".chip-pair")).toHaveCount(2);
      // 测量首行字形在输入框内容坐标中的真实顶边（paddingTop + 半行距），
      // 避免不同系统字体半行距差异把正常的字形回顶滚距误判为未滚动。
      const draftView = () => input.evaluate(el => {
        const field = el as HTMLTextAreaElement;
        const style = getComputedStyle(field);
        const probe = document.createElement("div");
        const span = document.createElement("span");
        probe.style.cssText =
          "position:fixed;visibility:hidden;pointer-events:none;white-space:pre;padding:0;margin:0;border:0;";
        probe.style.fontFamily = style.fontFamily;
        probe.style.fontSize = style.fontSize;
        probe.style.fontWeight = style.fontWeight;
        probe.style.lineHeight = style.lineHeight;
        probe.style.letterSpacing = style.letterSpacing;
        span.textContent = field.value.split("\n", 1)[0] || "X";
        probe.append(span);
        document.body.append(probe);
        const lineRect = probe.getBoundingClientRect();
        const glyphRect = span.getBoundingClientRect();
        probe.remove();
        const paddingTop = parseFloat(style.paddingTop);
        const lineHeight = lineRect.height;
        const halfLeading = Math.max(0, glyphRect.top - lineRect.top);
        const firstLineTop = paddingTop + halfLeading;
        return {
          focused: document.activeElement === field,
          selectionStart: field.selectionStart,
          selectionEnd: field.selectionEnd,
          scrollTop: field.scrollTop,
          scrollHeight: field.scrollHeight,
          clientHeight: field.clientHeight,
          paddingTop,
          lineHeight,
          firstLineTop,
        };
      });
      const toStart = process.platform === "darwin" ? "Meta+ArrowUp" : "Control+Home";
      const toEnd = process.platform === "darwin" ? "Meta+ArrowDown" : "Control+End";
      // 先统一定位到长草稿末尾并确认已滚离首行，再验证回顶快捷键移动光标与视口。
      await input.focus();
      await input.press(toEnd);
      await input.press("End");
      await expect.poll(async () => {
        const view = await draftView();
        return {
          focused: view.focused,
          selectionStart: view.selectionStart,
          selectionEnd: view.selectionEnd,
          scrolledAwayFromTop: view.scrollHeight > view.clientHeight && view.scrollTop > view.firstLineTop + 1,
        };
      }).toEqual({
        focused: true,
        selectionStart: draft.length,
        selectionEnd: draft.length,
        scrolledAwayFromTop: true,
      });
      await input.press(toStart);
      await expect.poll(async () => {
        const view = await draftView();
        return {
          focused: view.focused,
          selectionStart: view.selectionStart,
          selectionEnd: view.selectionEnd,
        };
      }).toEqual({ focused: true, selectionStart: 0, selectionEnd: 0 });
      await expect.poll(async () => {
        const view = await draftView();
        return view.scrollTop <= view.firstLineTop + 1 ? 0 : view.scrollTop - view.firstLineTop;
      }).toBe(0);
      const topView = await draftView();
      expect(topView.firstLineTop).toBeLessThan(topView.paddingTop + topView.lineHeight / 2);
      expect(topView.scrollTop).toBeLessThanOrEqual(topView.firstLineTop + 1);
      expect(topView.scrollTop + topView.clientHeight).toBeGreaterThanOrEqual(topView.paddingTop + topView.lineHeight);
      await input.press("x");
      await expect(input).toHaveValue("x" + draft);
      await input.press("Backspace");
      await expect(input).toHaveValue(draft);
      await input.press(toEnd);
      await input.press("End");
      await input.press("x");
      await expect(input).toHaveValue(draft + "x");
      await expect(input).toBeFocused();
      await capture(page, "combined-last");
      await toggle.click();
      await expect(list).toHaveCount(0);
      await expect(input).toHaveValue(draft + "x");
      expect((await probe()).commands.filter(c => /session_(prompt|cancel|prewarm|config_update)/.test(c.action))).toEqual([]);
      expect(errors).toEqual([]);
    });

    test("VI-086/087/088 同号跨节点、归档和失权后无旧清单、排队数及分叉入口", async ({ page }) => {
      const remote = { ...row, isRunning: false, harnessId: "remote-driver", queuedInputs: 0 };
      const { input, button, update, push, revoke, probe, errors } = await open(page, false, true, { row, remote });
      const dock = page.locator(".dock");
      const trigger = dock.getByRole("button", { name: "分叉菜单" });
      await update({ queuedInputs: 2 });
      await push(plan(current));
      await input.fill("本机草稿");
      await expect(dock).toContainText("排队中 2 条");
      await expect(dock).toContainText("当前计划");
      await expect(trigger).toBeEnabled();
      await button("返回列表").click();
      await button("归档").click();
      await button("Stored").click();
      await expect(button("恢复会话")).toBeVisible();
      await expect(dock).toHaveCount(0);
      await expect(trigger).toHaveCount(0);
      await button("返回列表").click();
      await button("目录").click();
      await button("切换节点").click();
      await page.locator(".node-popover").getByRole("region", { name: "远端", exact: true })
        .getByRole("button", { name: "远端", exact: true }).click();
      await button("Remote").click();
      await expect(dock).toContainText("remote-driver");
      await expect(input).toHaveValue("");
      await push(plan(["completed"], "后台清单"), 3);
      await expect(dock).not.toContainText("排队中");
      await expect(dock.getByRole("progressbar")).toHaveCount(0);
      await expect(dock).not.toContainText("后台清单");
      await expect(trigger).toBeEnabled();
      await trigger.click();
      await expect(trigger).toHaveAttribute("aria-expanded", "true");
      await expect(page.getByRole("menuitem", { name: "从当前会话分叉" })).toBeFocused();
      await expect(page.getByRole("menuitem", { name: "从当前会话分叉" })).toBeVisible();
      await revoke();
      await expect(page.getByRole("region", { name: "远端" })).toContainText("无会话读取权限");
      await expect(page.getByRole("menuitem", { name: "从当前会话分叉" })).toHaveCount(0);
      await expect(dock).toHaveCount(0);
      expect((await probe()).commands.filter(c => /session_(prompt|cancel|prewarm|config_update|fork|create)/.test(c.action))).toEqual([]);
      expect(errors).toEqual([]);
    });
  });
}
