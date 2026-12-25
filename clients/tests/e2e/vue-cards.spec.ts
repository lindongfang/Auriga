import { expect, test, type Page } from "@playwright/test";
import { openAgentSession } from "../support/agent-session";
import { gateItems } from "../support/gate-data";

const plan = (title: string, steps: string[]) => ({ kind: "plan_checklist", planChecklist: { title,
  items: steps.map((status, i) => ({ status, id: "t" + i, text: title + "-" + i })) } });
const patch = (label: string) => ({ path: "shared.ts", kind: "update", truncated: false,
  preview: "--- a/shared.ts\n+++ b/shared.ts\n@@ -1 +1,2 @@\n-old\n+" + label + "\n+extra\n" });
const diff = (label: string) => ({ kind: "file_diff", fileDiff: { files: [
  { ...patch("first"), path: "first.ts" }, patch(label), { ...patch(""), preview: "", truncated: true, path: "empty.ts" },
] } });
const agent = (id: string, parent = "root") => ({ title: "Same", status: "running", parentSessionId: parent,
  subagentSessionId: id, delegationId: "d-" + id });
const delegate = (id: string) => ({ kind: "subagent_delegation", delegation: agent(id) });
const approval = { ...gateItems()[1]!.approvalCard!, subagentSessionId: "a" };
const question = { ...gateItems()[2]!.elicitationCard!, subagentSessionId: "nested" };
const gate = (done = false) => ({ kind: "approval_card", approvalCard: { ...approval, status: done ? "cancelled" : "pending" } });
const ask = (done = false) => ({ kind: "elicitation_card", elicitationCard: { ...question, status: done ? "cancelled" : "pending" } });

async function setup(page: Page) {
  const f = await openAgentSession(page, "daylight", false, [], {
    root: [plan("Earlier", ["completed"]), plan("Current", ["completed", "in_progress", "pending"]),
      diff("past"), diff("present"), delegate("a"), delegate("sibling"), gate(), ask(), delegate("")],
    agents: [
      { ...agent("a"), parentAnchorSeq: 7, parentTurnIndex: 2, hasHistory: true },
      { ...agent("sibling"), parentAnchorSeq: 8, parentTurnIndex: 2, hasHistory: false },
      { ...agent("nested", "a"), parentAnchorSeq: 12, parentTurnIndex: 2, hasHistory: true },
    ],
    children: { a: [plan("Child", ["pending", "pending"]), diff("child-only")],
      nested: [{ kind: "user_prompt", text: "nested-only" }] },
    extraSession: { sessionId: "plain", title: "NoPlan", root: [{ kind: "user_prompt", text: "plain-session-only" }] },
  });
  const update = (i: number, change: object, scope?: string) => page.evaluate(({ index, row, child }) =>
    (window as typeof window & { cardUpdate(n: number, value: object, scope?: string): void }).cardUpdate(index, row, child),
  { index: i, row: change, child: scope });
  const main = page.locator(".reader");
  const delegation = main.locator("details").filter({ hasText: "Same" }).first();
  const open = async () => {
    await delegation.locator("summary").click();
    await delegation.getByRole("button", { name: "查看子代理" }).click();
  };
  async function check(listFiles = false) {
    expect((await f.probe()).calls.every(c => /^session_(history_page|subagents_list|list)\//.test(c) ||
      (listFiles && c === "workspace_files_list/"))).toBe(true);
    expect(f.errors).toEqual([]);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth &&
      document.documentElement.scrollHeight <= innerHeight)).toBe(true);
  }
  return { ...f, update, main, delegation, open, check };
}

for (const width of [1280, 390]) test.describe(String(width), () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });
  test("VCARD-001 清单只读进度与更新", async ({ page }) => {
    const { main, stage, button, open, update, check } = await setup(page);
    await expect(main).toContainText("Earlier · 1/1");
    await expect(main).toContainText("Current · 1/3");
    const earlier = main.locator("summary.tl-plan-head").filter({ hasText: "Earlier · 1/1" });
    const current = main.locator("summary.tl-plan-head").filter({ hasText: "Current · 1/3" });
    // 两张主清单卡片展开状态互不干扰
    await current.click();
    await expect(main.getByText("Current-1 · 进行中")).toBeVisible();
    await expect(main.getByText(/Earlier-0/)).toBeHidden();
    await earlier.click();
    await expect(main.getByText(/Earlier-0/)).toBeVisible();
    await expect(main.getByText("Current-1 · 进行中")).toBeVisible();
    await earlier.click();
    await expect(main.getByText(/Earlier-0/)).toBeHidden();
    await current.focus();
    await expect(current).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(main.locator("article").filter({ has: page.locator("details.diff-card") }).first()).toBeFocused();
    await page.keyboard.press("Shift+Tab");
    await expect(current).toBeFocused();
    await open();
    await expect(stage).toContainText("Child · 0/2");
    await button("任务").click();
    await expect(stage).toContainText("完成 1/3");
    await update(1, plan("New", ["completed", "completed", "completed"]));
    await expect(stage).toContainText("完成 3/3");
    // 切换至无计划清单会话，不残留旧清单内容
    if (width < 809) {
      await button("关闭协作区").click();
      await button("返回列表").click();
    } else if (await button("展开会话栏").isVisible()) {
      await button("展开会话栏").click();
    }
    await button("NoPlan").click();
    await expect(main).toContainText("plain-session-only");
    if (width < 640) await button("打开协作区").click();
    await button("任务").click();
    await expect(stage).toContainText("暂无任务清单");
    await expect(stage).not.toContainText("New-");
    await expect(stage).not.toContainText("Current-");
    await expect(stage.getByRole("checkbox")).toHaveCount(0);
    // 切回原会话继续验证空清单边界
    if (width < 809) {
      await button("关闭协作区").click();
      await button("返回列表").click();
    }
    await button("Atlas").click();
    if (width < 640) await button("打开协作区").click();
    await button("任务").click();
    await update(1, plan("Empty", []));
    await expect(stage).toContainText("暂无任务清单");
    await expect(stage).not.toContainText("100%");
    await expect(stage.getByRole("checkbox")).toHaveCount(0);
    await button("关闭协作区").click();
    await check();
  });

  test("VCARD-002 主子快照同路径与还焦", async ({ page }) => {
    const { main, stage, open, button, check } = await setup(page);
    const input = page.getByLabel("消息正文");
    await input.fill("draft");
    const change = main.locator("details").filter({ hasText: "present" });
    await change.locator("summary").click();
    await expect(change).toContainText("预览 +2 −1");
    await expect(change).toContainText("预览已截断");
    const trigger = change.getByRole("button", { name: "审阅快照 · shared.ts" });
    await trigger.click();
    await expect(stage.locator(".code")).toContainText("present");
    await page.keyboard.press("Escape");
    await expect(trigger).toBeFocused();
    await open();
    await button("shared.ts").click();
    await expect(stage.locator(".code")).toContainText("child-only");
    await page.keyboard.press("Escape");
    await expect(button("shared.ts")).toBeFocused();
    await button("关闭协作区").click();
    await expect(input).toHaveValue("draft");
    await trigger.click();
    await button("返回消息").click();
    await check();
  });

  test("VCARD-003 折叠计数、来源和终态", async ({ page }) => {
    const { main, stage, delegation, open, update, check } = await setup(page);
    const title = delegation.locator("summary");
    await expect(title).toContainText("下级运行中");
    await expect(title).toContainText("待审批 1");
    await expect(title).toContainText("待回答 1");
    await expect(main.locator("details").filter({ hasText: "Same" }).nth(1)).not.toContainText("待审批");
    await expect(main).toContainText("标识不可用");
    await open();
    await expect(stage).toContainText("Child");
    await page.keyboard.press("Escape");
    await expect(delegation.getByRole("button")).toBeFocused();
    const sources = main.getByRole("button", { name: "查看来源子代理" });
    for (const [i, marker] of ["Child", "nested-only"].entries()) {
      await sources.nth(i).click();
      await expect(stage).toContainText(marker);
      await expect(stage.getByRole("button", { name: "取消本轮" })).toHaveCount(0);
      await page.keyboard.press("Escape");
      await expect(sources.nth(i)).toBeFocused();
    }
    await update(6, gate(true));
    await update(7, ask(true));
    await expect(title).not.toContainText("待审批");
    await expect(title).not.toContainText("待回答");
    await check();
  });

  test("VCARD-002 同键变更后不回填迟到补丁", async ({ page }) => {
    const { main, stage, update, button, check } = await setup(page);
    await page.evaluate(() => {
      let release: (() => void) | undefined;
      Object.assign(window, { releasePatch: () => release?.() });
      window.fetch = async url => {
        if (!String(url).endsWith("/nodes/L/df-wait")) throw Error();
        await new Promise<void>(resolve => { release = resolve; });
        return new Response("@@ -1 +1 @@\\n-old\\n+late-patch\\n");
      };
    });
    await update(3, { kind: "file_diff", fileDiff: { files: [
      { ...patch("waiting"), truncated: true, diffBlobId: "df-wait" },
    ] } });
    const row = main.locator("details").filter({ hasText: "waiting" });
    await row.locator("summary").click();
    await row.getByRole("button", { name: "审阅快照 · shared.ts" }).click();
    await expect(stage).toContainText("正在读取文件");
    await update(3, diff("replacement"));
    await expect(stage).toContainText("原文件变更已更新");
    await page.evaluate(() => (window as typeof window & { releasePatch(): void }).releasePatch());
    await expect(stage).not.toContainText("late-patch");
    await button("关闭协作区").click();
    // 来源卡片被替换为其他内容（卸载原触发器）后按 Esc 退出，焦点安全落至可用后备控件而非 body
    await update(3, diff("source-removed"));
    const removedRow = main.locator("details").filter({ hasText: "source-removed" });
    if ((await removedRow.getAttribute("open")) === null) await removedRow.locator("summary").click();
    await removedRow.getByRole("button", { name: "审阅快照 · shared.ts" }).click();
    await expect(stage.locator(".code")).toContainText("source-removed");
    await update(3, { kind: "assistant_message", textDelta: "replaced-text" });
    await expect(stage).toContainText("原文件变更已更新");
    await button("关闭协作区").click();
    await expect(stage).toHaveCount(0);
    expect(await page.evaluate(() => document.activeElement !== document.body && document.activeElement !== null)).toBe(true);
    // 挂起旁路补丁读取后切换至另一会话再放行迟到补丁，新会话零污染
    await update(2, { kind: "file_diff", fileDiff: { files: [
      { ...patch("switch-wait"), truncated: true, diffBlobId: "df-wait" },
    ] } });
    const switchRow = main.locator("details").filter({ hasText: "switch-wait" });
    if ((await switchRow.getAttribute("open")) === null) await switchRow.locator("summary").click();
    await switchRow.getByRole("button", { name: "审阅快照 · shared.ts" }).click();
    await expect(stage).toContainText("正在读取文件");
    if (width < 809) {
      await button("关闭协作区").click();
      await button("返回列表").click();
    } else if (await button("展开会话栏").isVisible()) {
      await button("展开会话栏").click();
    }
    await button("NoPlan").click();
    await expect(main).toContainText("plain-session-only");
    await page.evaluate(() => (window as typeof window & { releasePatch(): void }).releasePatch());
    await expect(page.locator("body")).not.toContainText("late-patch");
    await expect(main).toContainText("plain-session-only");
    await check();
  });

  test("VCARD-002 VI-079 子域变更失效后终止挂起的补丁并回到来源", async ({ page }) => {
    const { stage, open, button, update, check } = await setup(page);
    await page.evaluate(() => {
      let release: (() => void) | undefined;
      const reads: string[] = [];
      Object.assign(window, { childPatch: { reads, finish: () => release?.() } });
      window.fetch = async (url, init) => {
        if (!String(url).endsWith("/nodes/L/child-patch")) throw Error("意外读取");
        reads.push("read");
        init?.signal?.addEventListener("abort", () => reads.push("abort"));
        await new Promise<void>(resolve => { release = resolve; });
        reads.push("late");
        return new Response("@@ -1 +1 @@\n-old\n+late-patch\n");
      };
    });
    const probe = (finish = false) => page.evaluate(send => {
      const { childPatch } = window as typeof window & { childPatch: { reads: string[]; finish(): void } };
      if (send) childPatch.finish();
      return childPatch.reads;
    }, finish);
    await open();
    const source = button("shared.ts");
    await expect(source).toBeVisible();
    await update(1, { kind: "file_diff", fileDiff: { files: [
      { ...patch("waiting"), truncated: true, diffBlobId: "child-patch" },
    ] } }, "a");
    await expect(stage).toContainText("waiting");
    await source.click();
    await expect.poll(() => probe()).toEqual(["read"]);
    await update(2, diff("unrelated"));
    await expect(stage).toContainText("正在读取文件");
    expect(await probe()).toEqual(["read"]);
    await update(1, diff("current"), "a");
    await expect(stage.getByRole("alert")).toContainText("原文件变更已更新");
    await expect(button("返回子代理")).toBeFocused();
    expect(await probe()).toEqual(["read", "abort"]);
    await page.keyboard.press("Escape");
    await expect(source).toBeFocused();
    await source.click();
    await expect(stage.locator(".code")).toContainText("current");
    await probe(true);
    await expect.poll(() => probe()).toEqual(["read", "abort", "late"]);
    await expect(stage).not.toContainText("late-patch");
    await expect(stage.locator(".code")).toContainText("current");
    await button("返回子代理").click();
    await expect(source).toBeFocused();
    await check();
  });

  test("VCARD-002 VI-079 文件列表重排后保留原快照的展开和焦点", async ({ page }) => {
    const { stage, button, update, check, probe } = await setup(page);
    await update(3, { kind: "file_diff", fileDiff: { files: [patch("one"), patch("two")] } });
    if (width < 640) {
      await button("打开协作区").click();
      await stage.getByRole("button", { name: "文件", exact: true }).click();
    } else await button("文件").click();
    await stage.getByRole("tab", { name: "变更", exact: true }).click();
    const group = stage.locator(".diff-group").filter({ hasText: "two" });
    await expect(group.locator("summary")).toHaveCount(2);
    const file = group.locator("details").filter({ hasText: "two" });
    await file.locator("summary").click();
    await file.getByRole("button", { name: "审阅快照" }).click();
    const code = stage.locator(".code");
    await expect(code).toContainText("two");
    const calls = (await probe()).calls;
    expect(calls).toContain("workspace_files_list/");
    await update(2, diff("unrelated"));
    await expect(code).toContainText("two");
    await update(3, { kind: "file_diff", fileDiff: { files: [
      { ...patch("first"), path: "other.ts" }, patch("one"), patch("three"),
    ] } });
    await expect(stage.getByRole("alert")).toContainText("原文件变更已更新");
    await button("返回文件列表").click();
    const row = stage.locator(".diff-group").filter({ hasText: "three" });
    const selected = row.locator("details").filter({ hasText: "three" }).getByRole("button", { name: "审阅快照" });
    await expect(selected).toBeFocused();
    await expect(row.locator("details[open]")).toHaveCount(1);
    await selected.press("Enter");
    await expect(code).toContainText("three");
    await expect(code).not.toContainText("two");
    await page.keyboard.press("Escape");
    await expect(selected).toBeFocused();
    expect((await probe()).calls).toEqual(calls);
    await check(true);
  });

  test("VCARD-003 冲突标识不代选同名代理", async ({ page }) => {
    const { open, update, stage, probe, check, main } = await setup(page);
    await update(4, { kind: "subagent_delegation", delegation: { ...agent("another"), delegationId: "d-a",
      title: "Same conflict" } });
    await expect(main).toContainText("Same conflict");
    await open();
    await expect(stage).toContainText("子代理来源不可用");
    expect((await probe()).calls.filter(c => c.startsWith("session_history_page/"))).toEqual(["session_history_page/"]);
    await check();
  });

  test("VCARD-003 离开后丢弃迟到的代理页", async ({ page }) => {
    const { open, probe, button, stage, check } = await setup(page);
    await probe("delay");
    await open();
    await expect(stage).toContainText("正在读取子代理历史");
    await button("关闭协作区").click();
    await button("返回列表").click();
    await probe("release");
    await expect(stage).toHaveCount(0);
    await expect(page.getByText(/Child ·/)).toHaveCount(0);
    await check();
  });
});
