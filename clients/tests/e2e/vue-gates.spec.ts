import { expect, test, type Page } from "@playwright/test";
import { gateItems } from "../support/gate-data";

async function open(page: Page) {
  const errors: string[] = [];
  page.on("console", msg => { if (msg.type() === "error") errors.push("console"); });
  page.on("pageerror", e => errors.push(e.name));
  page.on("popup", () => errors.push("popup"));
  page.on("dialog", dialog => { errors.push("dialog"); void dialog.dismiss(); });
  await page.addInitScript(items => {
    const handlers = new Map<number, (data: unknown) => void>();
    const events = new Map<string, number>();
    const commands: object[] = [];
    const streams = new Map<string, string>();
    let seq = 10;
    const deliver = (node: string, frame: object, connectionGeneration?: number) => {
      const local = node === "L";
      handlers.get(events.get(local ? "auriga://server-frame" : "auriga://remote-server-frame")!)!(
        { payload: local ? frame : { nodeId: node, connectionGeneration, frame } });
    };
    Object.assign(window, {
      isTauri: true, __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(fn: (data: unknown) => void) { handlers.set(handlers.size + 1, fn); return handlers.size; },
        async invoke(cmd: string, args: { event: string; handler: number; nodeId?: string; connectionGeneration?: number;
          frame: { type: string; target: { kind: string; streamId: string }; subscriptionId: string; requestId: string;
            command: { action: string; payload: { sessionId: string; elicitationId: string; approvalId: string;
              decision?: { kind: string } } } } }) {
          if (cmd === "plugin:event|listen") { events.set(args.event, args.handler); return args.handler; }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { nodeId: "L", grantedScope: "local_owner", connected: true,
            protocolVersion: 1, productVersion: "1", acceptedFeatures: [] };
          if (cmd === "desktop_remote_nodes_list") return [{ nodeId: "R", label: "远程", connectionGeneration: 1,
            status: "connected", grantedScope: "remote_client", acceptedFeatures: [] }];
          const node = args.nodeId ?? "L";
          const f = args.frame;
          if (f.type === "subscribe" && f.target.kind === "cursor_stream") streams.set(node, f.subscriptionId);
          if (f.type !== "command") return;
          const { action, payload } = f.command;
          const { sessionId, approvalId, elicitationId } = payload;
          if (!["session_list", "session_history_page", "session_subagents_list"].includes(action))
            commands.push({ node, action, payload });
          const data = action === "session_list" ? { sessions: ["s", "t"].map(id =>
            ({ sessionId: id, generation: "g", title: "Test " + id, isRunning: id === "s" })) }
            : action === "session_history_page" ? { sessionId, generation: sessionId === "s" ? "g" : null,
              items: sessionId === "s" ? items.filter(i => i.itemKey !== "b") : [],
              boundarySeq: sessionId === "s" ? 10 : 0, persistedWatermarkSeq: sessionId === "s" ? 10 : 0,
              firstTurn: sessionId === "s" ? 1 : null, lastTurn: sessionId === "s" ? 1 : null,
              firstTurnComplete: true, lastTurnComplete: true, nextCursorTurn: null, nextContinuation: null, hasWriteGap: false }
            : action === "session_subagents_list" ? { sessionId, generation: sessionId === "s" ? "g" : null, subagents: [] }
            : action === "approval_decide" ? { sessionId, approvalId, applied: true }
            : action === "elicitation_open_url" ? { sessionId, elicitationId, opened: true }
            : { sessionId, elicitationId, status: payload.decision?.kind === "cancelled" ? "cancelled" : "submitted" };
          deliver(node, { type: "command_result", requestId: f.requestId,
            outcome: { status: "ok", response: { action, data } } }, args.connectionGeneration);
        },
      },
      gates(key: string, change: object) {
        if (key) {
          const item = items.find(i => i.itemKey === key)!;
          const field = "approvalCard" in item ? "approvalCard" : "elicitationCard";
          const card = "approvalCard" in item ? item.approvalCard : "elicitationCard" in item ? item.elicitationCard : {};
          deliver("L", { type: "stream_delta", subscriptionId: streams.get("L"), frame: {
            streamId: "s", mergeMode: "replace", stamp: { ...item.stamp, eventSeq: ++seq },
            delta: { itemKey: key === "b" ? "a" : key, kind: item.kind, textDelta: item.text, turnIndex: 1,
              subagentSessionId: key === "b" ? "child" : null, [field]: { ...card, ...change } },
          } });
        }
        return commands;
      },
    });
  }, gateItems());
  const probe = (key = "", change = {}) => page.evaluate(([id, patch]) =>
    (window as typeof window & { gates: (k: string, p: object) => object[] }).gates(String(id), Object(patch)), [key, change]);
  await page.goto("http://127.0.0.1:4175");
  const enter = async (node: string) => {
    const pop = page.locator(".node-popover");
    if (!(await pop.isVisible())) await page.getByRole("button", { name: "切换节点", exact: true }).click();
    await pop.getByRole("region", { name: node, exact: true }).getByRole("button", { name: node, exact: true }).click();
    await page.getByRole("button", { name: "Test s" }).click();
    await expect(page.locator(".decision")).toHaveCount(8);
  };
  await enter("本机");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const card = (index: number) => index === 1 ? page.locator(".decision").filter({ hasText: "child" })
    : page.locator("article .decision").nth(index > 1 ? index - 1 : index);
  async function verify() {
    expect(await page.locator("html,.reader,.decision").evaluateAll(els =>
      els.every(el => el.scrollWidth <= el.clientWidth))).toBe(true);
    expect(page.url()).toBe("http://127.0.0.1:4175/");
    expect(errors).toEqual([]);
  }
  return { button, card, probe, enter, verify };
}

for (const viewport of [{ width: 1280, height: 800 }, { width: 390, height: 600 }]) {
  test.describe(String(viewport.width), () => {
    test.use({ viewport });
    test("VGAT-004 全部审批选项和取消", async ({ page }) => {
      const { card, probe, button, verify } = await open(page);
      await button("返回列表").click();
      await button("Test t").click();
      await button("返回列表").click();
      await button("Test s").click();
      await expect(card(0)).toContainText("echo demo");
      await expect(page.locator(".chat-resume-hint")).toBeVisible();
      await probe("b", { status: "pending" });
      await expect(page.locator(".notice")).toContainText("待审批 2");
      await expect(card(1)).toContainText("子会话 · child");
      await expect(card(1)).toContainText("补丁审批");
      await button("定位待办").click();
      await expect(card(0)).toBeFocused();
      await button("定位待办").click();
      await expect(card(1)).toBeFocused();
      await button("定位待办").click();
      await expect(card(2)).toBeFocused();
      await button("更多选项").click();
      expect(await probe()).toEqual([]);
      await expect(card(0).getByRole("button")).toHaveText([/允许.*id 1/, /允许.*id 3/, "其他规则", "本次拒绝", "总是拒绝", "收起选项", "取消本轮"]);
      await verify();
      await button("其他规则").click();
      await expect(button("其他规则")).toBeDisabled();
      await card(1).getByText("取消本轮").click();
      expect(await probe("a", { status: "approved", selectedOptionId: "id 2" })).toEqual([
        { node: "L", action: "approval_decide", payload: { sessionId: "s", approvalId: "same",
          decision: { outcome: "selected", optionId: "id 2" } } },
        { node: "L", action: "approval_decide", payload: { sessionId: "s", approvalId: "patch", decision: { outcome: "cancelled" } } },
      ]);
      await probe("b", { status: "cancelled" });
      await expect(card(0)).toContainText("已裁决 · 其他规则");
      await expect(card(1)).toContainText("已取消");
      await expect(page.locator(".notice")).toContainText("待审批 0");
      await expect(card(0).locator("button")).toHaveCount(0);
      await verify();
    });

    test("VGAT-005 多题与终态对照", async ({ page }) => {
      const { card, probe, verify } = await open(page);
      const q = card(2);
      const click = (name: string) => q.getByText(name, { exact: false }).first().click();
      await expect(q).toContainText("已确认 0/2");
      await click("答案 a");
      await expect(q.getByText("答案 a")).toHaveAttribute("aria-pressed", "false");
      await click("答案 b");
      await q.getByRole("button", { name: "第 2 题" }).click();
      await click("答案 c");
      await click("答案 c");
      await expect(q.getByText("提交回答")).toBeDisabled();
      await click("答案 c");
      await click("答案 d");
      await click("上一题");
      await expect(q.getByText("答案 b")).toHaveAttribute("aria-pressed", "true");
      await click("下一题");
      await q.locator("textarea").fill(" local ");
      await expect(q).toContainText("已确认 2/2");
      expect(await probe()).toEqual([]);
      await click("提交回答");
      await card(3).getByText("跳过").click();
      expect(await probe()).toEqual([
        { node: "L", action: "elicitation_respond", payload: { sessionId: "s", elicitationId: "same",
          decision: { kind: "submit", answers: [{ questionId: "one", selectedOptionIds: ["b"] },
            { questionId: "two", selectedOptionIds: ["c", "d"] }], customNote: "local" } } },
        { node: "L", action: "elicitation_respond", payload: { sessionId: "s", elicitationId: "skip", decision: { kind: "cancelled" } } },
      ]);
      await probe("q", { status: "submitted", submittedAnswer: { customNote: "host", answers: [
        { questionId: "one", selectedOptionIds: ["a"] }, { questionId: "two", selectedOptionIds: ["d"] }] } });
      await probe("skip", { status: "cancelled" });
      await click("全部对照");
      for (const text of ["第一个问题", "第二个问题", "答案 a", "答案 d", "host"]) await expect(q).toContainText(text);
      await click("逐题查看");
      await expect(q.locator("textarea")).toHaveCount(0);
      await expect(card(3)).toContainText("已跳过");
      await verify();
    });

    test("VGAT-006 授权和只读诊断", async ({ page }) => {
      const { card, probe, enter, button, verify } = await open(page);
      await expect(card(4)).toContainText("example.invalid");
      await expect(page.locator(".reader")).not.toContainText("private-marker");
      await expect(page.locator(".reader")).toContainText("<img onerror=");
      await expect(page.locator(".reader img,.reader a")).toHaveCount(0);
      for (const index of [6, 7, 8]) await expect(card(index).locator("button")).toHaveCount(0);
      expect(await probe()).toEqual([]);
      await card(4).getByText("打开系统浏览器").click();
      await expect(card(4)).toContainText("已请求打开浏览器");
      await card(4).getByText("完成授权").click();
      await card(5).getByText("取消授权").click();
      const expected = [
        { node: "L", action: "elicitation_open_url", payload: { sessionId: "s", elicitationId: "web" } },
        { node: "L", action: "elicitation_respond", payload: { sessionId: "s", elicitationId: "web", decision: { kind: "url_auth_completed" } } },
        { node: "L", action: "elicitation_respond", payload: { sessionId: "s", elicitationId: "cancel", decision: { kind: "cancelled" } } },
      ];
      expect(await probe()).toEqual(expected);
      await verify();
      await button("返回列表").click();
      await enter("远程");
      await expect(card(4)).toContainText("请在宿主本机");
      await expect(card(4).locator("button")).toHaveCount(0);
      expect(await probe()).toEqual(expected);
      await verify();
    });
  });
}
