import { expect, test, type Page } from "@playwright/test";

async function candidate(page: Page, theme = "daylight") {
  const errors: string[] = [];
  page.on("pageerror", e => errors.push(e.message));
  page.on("console", e => { if (e.type() === "error" || e.text().includes("child-marker")) errors.push(e.type()); });
  await page.addInitScript(() => {
    const callbacks = new Map<number, (event: unknown) => void>();
    const listeners = new Map<string, number>();
    const emit = (payload: object) => callbacks.get(listeners.get("auriga://server-frame")!)!({ payload });
    const a = { delegationId: "id-a", subagentSessionId: "child-a", title: "Research", status: "running", parentAnchorSeq: 1 };
    const b = { ...a, delegationId: "id-b", subagentSessionId: "child-b", title: "Review", status: "completed" };
    const calls: string[] = [];
    let stream = "", copied = "", fail = false;
    let release: (() => void) | undefined;
    const stamp = (n: number) => ({ generation: "g", eventSeq: n, anchorSeq: n });
    const patch = (label: string) => ({ files: ["common.ts", label + ".ts"].map(path => ({
      path, preview: "@@ -1 +1 @@\n-old\n+" + label + "\n", kind: "update", truncated: false,
    })) });
    const child = [
      { kind: "approval_card", approvalCard: { approvalId: "early", options: [], status: "pending", toolName: "early-task" } },
      ...Array.from({ length: 81 }, () => ({ kind: "reasoning_block", text: "prior" })),
      { kind: "user_prompt", text: "child-marker<img src=x>" },
      { kind: "tool_call", text: "one" }, { kind: "tool_call", text: "two" },
      { kind: "tool_call", text: "running", isComplete: false }, { kind: "tool_call", text: "failed" },
      { kind: "approval_card", approvalCard: { approvalId: "a", options: [], status: "pending", toolName: "tool" } },
      { kind: "elicitation_card", elicitationCard: { elicitationId: "e", status: "pending", mode: "url",
        urlAuth: { displayHost: "example.test" }, questions: [] } },
      { kind: "file_diff", fileDiff: patch("first") }, { kind: "file_diff", fileDiff: patch("second") },
      { kind: "assistant_message", text: "intermediate" }, { kind: "assistant_message", text: "final" },
    ];
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (s: string) => { copied = s; } } });
    Object.assign(window, {
      agentProbe(mode: string) {
        if (mode === "fail") fail = true;
        if (mode === "release") release?.();
        if (mode === "delegate") emit({ type: "stream_delta", subscriptionId: stream, frame: {
          streamId: "root", stamp: stamp(30), mergeMode: "replace", delta: { itemKey: "agent-b",
            kind: "subagent_delegation", delegation: b, isComplete: true, textDelta: "", turnIndex: 1 },
        } });
        return { calls, copied };
      },
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(handler: (data: unknown) => void) {
          callbacks.set(callbacks.size + 1, handler);
          return callbacks.size;
        },
        async invoke(cmd: string, args: { event: string; handler: number;
          frame: { type: string; subscriptionId: string; target: { kind: string }; requestId: string;
            command: { action: string; payload: { sessionId: string; subagentSessionId?: string; cursorTurn?: number } } } }) {
          if (cmd === "plugin:event|listen") {
            listeners.set(args.event, args.handler);
            return args.handler;
          }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { nodeId: "L", grantedScope: "local_owner", connected: true, acceptedFeatures: [], connectionGeneration: 1 };
          if (cmd === "desktop_remote_nodes_list") return [];
          const f = args.frame;
          if (f.type === "subscribe" && f.target.kind !== "watch") stream = f.subscriptionId;
          if (f.type !== "command") return;
          const { action, payload } = f.command;
          const { sessionId, subagentSessionId: scope, cursorTurn } = payload;
          calls.push(action + "/" + (scope ?? ""));
          const body = !scope ? [{ kind: "user_prompt", text: "root-only" }]
            : scope === "child-b" ? [{ kind: "assistant_message", text: "other-only" }]
            : cursorTurn ? [{ kind: "user_prompt", text: "earlier" }] : child;
          const items = body.map((row, i) => ({ stamp: stamp(cursorTurn ? 1 : i + 3), itemKey: cursorTurn ? "before" : "k" + i,
            text: "", isComplete: true, turnIndex: 2, subagentSessionId: scope, ...row }));
          const data = action === "session_list" ? { sessions: [
            { sessionId: "root", title: "Atlas", generation: "g", isRunning: true }] }
            : action === "session_history_page" ? { sessionId, generation: "g", subagentSessionId: scope, items,
              nextCursorTurn: !cursorTurn && scope === "child-a" ? 1 : null, persistedWatermarkSeq: 20, hasWriteGap: scope === "child-b" }
            : { sessionId, generation: "g", subagents: [a, { ...a, delegationId: "no", subagentSessionId: "" }] };
          const reply = () => emit({ type: "command_result", requestId: f.requestId,
            outcome: { status: "ok", response: { action, data } } });
          if (scope && fail) {
            fail = false;
            emit({ type: "command_result", requestId: f.requestId,
              outcome: { status: "err", category: "invalid_request", message: "child-marker-error" } });
            return;
          }
          if (cursorTurn && !release) release = reply;
          else reply();
        },
      },
    });
  });
  await page.goto("http://127.0.0.1:4175");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const probe = (mode = "") => page.evaluate(key => (window as Window & {
    agentProbe(value: string): { calls: string[]; copied: string }
  }).agentProbe(key), mode);
  const stage = page.locator(".stage");
  await button("管理会话").click();
  await button("Atlas").click();
  await expect(button("停止跟随")).toBeVisible();
  for (const current of ["daylight", "obsidian", "slate"]) {
    if (current === theme) break;
    await button("切换主题 · " + current).click();
  }
  await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
  await probe("delegate");
  if (page.viewportSize()!.width < 640) await button("打开协作区").click();
  if (await stage.isVisible()) await stage.getByRole("button", { name: "子代理", exact: true }).click();
  else await button("子代理").click();
  await expect(stage).toContainText("标识不可用");
  await expect(stage).toContainText("Review");
  expect((await probe()).calls.filter(s => s.includes("child-"))).toEqual([]);
  const enter = button("Research · running");
  await enter.click();
  await expect(stage).toContainText("child-marker<img src=x>");
  return { errors, probe, button, stage, enter };
}

test("VAGT-001 切换子代理不接纳迟到的旧页", async ({ page }) => {
  const { button, probe, stage, errors } = await candidate(page);
  await button("加载更早消息").click();
  await expect(stage).toContainText("正在读取");
  await stage.locator("h3").focus();
  await probe("fail");
  await page.keyboard.press("]");
  await expect(stage).toContainText("子代理历史读取失败");
  await expect(stage).not.toContainText("child-marker-error");
  await button("重试").click();
  await expect(stage).toContainText("other-only");
  await expect(stage).toContainText("写入缺口");
  await probe("release");
  await stage.locator("h3").focus();
  await page.keyboard.press("[");
  await expect(stage).toContainText("child-marker");
  await stage.getByRole("button", { name: /显示更早记录/ }).click();
  await expect(stage).not.toContainText("earlier");
  await button("加载更早消息").click();
  await expect(stage).toContainText("earlier");
  await expect(button("加载更早消息")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("VAGT-002 四档过滤、只读待办与复制范围", async ({ page }) => {
  const { button, probe, stage, errors } = await candidate(page);
  await expect(stage).toContainText("随主回合统一取消");
  await expect(stage.locator("img")).toHaveCount(0);
  await expect(button("标准")).toHaveAttribute("aria-pressed", "true");
  const early = stage.getByText(/权限审批 · early-task/);
  await expect(early).toBeVisible();
  await button("全展开").click();
  await expect(early).toBeVisible();
  await expect(stage.getByText("one", { exact: true })).toBeVisible();
  await button("精简").click();
  await expect(early).toBeVisible();
  await expect(stage).toContainText("已执行 2 步工作流");
  await button("专注").click();
  await expect(early).toBeVisible();
  await expect(stage.getByText("· 可能失败", { exact: true })).toBeVisible();
  await expect(stage.getByText("· 进行中", { exact: true })).toBeVisible();
  for (const text of ["final", "待审批", "网页授权", "failed", "running"]) await expect(stage).toContainText(text);
  await expect(stage).not.toContainText("intermediate");
  await expect(stage.getByRole("button", { name: /停止/ })).toHaveCount(0);
  await button("复制已载入对话").click();
  const { copied, calls } = await probe();
  expect(copied).toContain("intermediate");
  expect(copied).not.toMatch(/root-only|other-only|earlier/);
  expect(calls.every(c => /^session_(history_page|subagents_list|list)\//.test(c))).toBe(true);
  expect(errors).toEqual([]);
});

for (const width of [1280, 390]) for (const theme of ["daylight", "obsidian", "slate"]) {
  test("VAGT-003 关联文件返回 " + width + theme, async ({ page }) => {
    await page.setViewportSize({ width, height: width === 390 ? 600 : 800 });
    const { button, stage, enter, errors, probe } = await candidate(page, theme);
    const source = stage.getByRole("button", { name: "common.ts", exact: true }).last();
    await source.click();
    await expect(stage.locator(".code")).toContainText("second");
    await expect(stage.locator(".files")).not.toContainText("first.ts");
    await expect(button("second.ts")).toBeVisible();
    await button("新版第 1 行").click();
    await button("页内搜索").click();
    await page.keyboard.press("Escape");
    await expect(page.getByLabel("查找代码")).toHaveCount(0);
    await expect(button("复制选区")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(button("复制选区")).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(source).toBeFocused();
    await source.click();
    await button("返回子代理").click();
    await expect(source).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(enter).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(stage).toBeHidden();
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    expect((await probe()).calls.some(s => s.startsWith("workspace_"))).toBe(false);
    expect(errors).toEqual([]);
  });
}
