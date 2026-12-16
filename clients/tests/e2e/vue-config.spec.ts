import { expect, test, type Page } from "@playwright/test";
import type { SessionCreatedResult, SessionMutationAck, TimelineGenerationToken } from "@auriga/contract-client";

async function candidate(page: Page, separate = false) {
  const errors: string[] = [];
  page.on("pageerror", e => errors.push(e.message));
  page.on("console", e => { if (e.type() === "error" || e.text().includes("secret-marker")) errors.push(e.type()); });
  await page.addInitScript((separate: boolean) => {
    const callbacks = new Map<number, (event: unknown) => void>();
    const listeners = new Map<string, number>();
    const emit = (name: string, payload: unknown) => callbacks.get(listeners.get("auriga://" + name)!)!({ payload });
    const remote = { nodeId: "R", label: "远端", status: "connected", grantedScope: "remote_client",
      connectionGeneration: 1, acceptedFeatures: [] };
    const capabilities = { models: ["base", "extra"], defaultModel: "base", defaultPermissionMode: "ask", supportsEffort: true, supportedEfforts: ["deep"],
      permissionModes: [{ id: "all", label: "完整", dangerous: true }, { id: "ask", label: "询问", dangerous: false }] };
    const initial = { capabilities, model: "extra", permissionMode: "ask", isRunning: false, sessionId: "s", generation: "g", title: "测试对话", archived: false };
    const original = [{ ...initial }, { ...initial, title: "其他会话", sessionId: "b" }];
    if (separate) {
      for (const [index, row] of original.entries()) {
        const model = index ? "only-b" : "only-a";
        Object.assign(row, { harnessId: "custom", model, capabilities: { ...capabilities, models: [model],
          defaultModel: model, supportsEffort: false, supportedEfforts: [] } });
      }
    }
    const remoteRows = original.map(row => ({ ...row }));
    const created = new Map<string, object[]>();
    const commands: object[] = [];
    let hold = false;
    let release: (() => void) | undefined;
    Object.assign(window, {
      holdConfig() { hold = true; },
      releaseConfig() { release?.(); },
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(handler: (data: unknown) => void) {
          callbacks.set(callbacks.size + 1, handler);
          return callbacks.size;
        },
        async invoke(cmd: string, args: { event: string; handler: number; nodeId?: string; connectionGeneration?: number;
          frame: { type: string; requestId: string; command: { action: string; payload: typeof initial & {
            cursorTurn: number | null; includeArchived: boolean; harnessId: string; workspacePath: string } } } }) {
          if (cmd === "plugin:event|listen") {
            listeners.set(args.event, args.handler);
            return args.handler;
          }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { ...remote, nodeId: "L", grantedScope: "local_owner", connected: true };
          if (cmd === "desktop_remote_nodes_list") return [remote, { ...remote, nodeId: "N", label: "受限", grantedScope: "remote_notifier" }];
          const f = args.frame;
          if (f.type !== "command") return;
          const { action, payload } = f.command;
          commands.push({ node: args.nodeId ?? "L", action, payload });
          const id = payload.sessionId;
          if (action === "session_config_update" && hold) {
            release = () => emit("server-frame", { type: "command_result", requestId: f.requestId,
              outcome: { status: "err", category: "unauthorized", message: "secret-marker" } });
            return;
          }
          const rows = args.nodeId ? remoteRows : original;
          const row = rows.find(r => r.sessionId === id);
          if (action === "session_config_update") Object.assign(row!, payload);
          const node = args.nodeId ?? "L";
          const receipt = { sessionId: "new-" + f.requestId, generation: "new" as TimelineGenerationToken } satisfies SessionCreatedResult;
          if (action === "session_create") created.set(node, [...(created.get(node) ?? []), { ...receipt, title: payload.title,
            harnessId: payload.harnessId, workspacePath: payload.workspacePath, isRunning: false, archived: false }]);
          const data = action === "session_list" ? { sessions: [...rows, ...(created.get(node) ?? [])] }
            : action === "harness_config_list" ? { harnesses: [{ enabled: false, harnessId: "off" },
              { harnessId: "custom", enabled: true, capabilities: args.nodeId ? { ...capabilities, models: ["remote"] } : capabilities },
              { harnessId: "other", enabled: true }] }
            : action === "session_config_update" ? { sessionId: id } satisfies SessionMutationAck
            : action === "session_create" ? receipt
            : action === "session_history_page" ? { sessionId: id, generation: null, items: [],
              boundarySeq: 0, persistedWatermarkSeq: 0, nextCursorTurn: null, nextContinuation: null,
              firstTurn: null, lastTurn: null, firstTurnComplete: true, lastTurnComplete: true, hasWriteGap: false }
            : action === "session_subagents_list" ? { sessionId: id, generation: null, subagents: [] }
            : action === "session_prompt" ? { sessionId: id, runId: "run" } : {};
          const frame = { type: "command_result", requestId: f.requestId, outcome: { status: "ok", response: { action, data } } };
          if (args.nodeId) emit("remote-server-frame", { nodeId: args.nodeId, connectionGeneration: args.connectionGeneration, frame });
          else emit("server-frame", frame);
        },
      },
      configCommands: commands,
    });
  }, separate);
  await page.goto("http://127.0.0.1:4175");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const enter = async (name: string) => {
    const pop = page.locator(".node-popover");
    if (!(await pop.isVisible())) await button("切换节点").click();
    await pop.getByRole("region", { name, exact: true }).getByRole("button", { name, exact: true }).click();
  };
  const commands = (action: string) => page.evaluate(key =>
    (window as Window & { configCommands?: { node: string; action: string; payload: object }[] }).configCommands!
      .filter(c => c.action === key).map(c => ({ node: c.node, ...c.payload })), action);
  return { enter, button, commands, errors };
}

for (const width of [1280, 390]) test.describe(String(width), () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });
  test.afterEach(async ({ page }) => {
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  });

  test("VCFG-001 新建按节点和驱动隔离", async ({ page }) => {
    const { enter, button, commands, errors } = await candidate(page);
    await enter("远端");
    await button("新建会话").click();
    await button("custom").click();
    await page.locator("summary").click();
    await expect(button("remote")).toBeVisible();
    await expect(button("off")).toHaveCount(0);
    await button("remote").click();
    await button("取消").click();
    await button("新建会话").click();
    await button("custom").click();
    await page.locator("summary").click();
    await expect(button("remote")).toHaveAttribute("aria-pressed", "false");
    await expect(button("extra")).toHaveCount(0);
    await button("取消").click();
    await enter("本机");
    await button("新建会话").click();
    await button("custom").click();
    await page.locator("summary").click();
    await button("extra").press("Space");
    await button("完整（高危）").press("Enter");
    await button("other").click();
    await button("custom").click();
    await page.locator("summary").click();
    await expect(button("extra")).toHaveAttribute("aria-pressed", "false");
    await expect(button("完整（高危）")).toHaveAttribute("aria-pressed", "false");
    await button("extra").click();
    await page.getByLabel("工作目录").fill("/sample");
    await button("确认新建会话").click();
    await expect.poll(() => commands("session_create")).toEqual([{ node: "L", workspacePath: "/sample",
      harnessId: "custom", model: "extra", title: null }]);
    expect(errors).toEqual([]);
  });

  test("IVW-012 既有会话只读自身模型声明，展开单项列表不唤醒驱动", async ({ page }) => {
    const { enter, button, commands, errors } = await candidate(page, true);
    await enter("本机");
    async function inspect(title: string, expected: string, absent: string) {
      await button(title).click();
      const reads = await commands("session_list");
      await button("模型 · " + expected).click();
      const popup = page.getByRole("dialog").filter({ has: button(expected) });
      await expect(popup).toBeVisible({ timeout: 15_000 });
      await expect(button(expected)).toHaveAttribute("aria-pressed", "true");
      for (const model of [absent, "base", "extra"]) await expect(button(model)).toHaveCount(0);
      await page.keyboard.press("Escape");
      await expect(button("模型 · " + expected)).toBeFocused();
      await button("权限模式 · 询问").click();
      await expect(button("询问")).toHaveAttribute("aria-pressed", "true");
      await page.keyboard.press("Escape");
      await expect(button("权限模式 · 询问")).toBeFocused();
      expect(await commands("session_list")).toEqual(reads);
      await button("返回列表").click();
    }
    await inspect("测试对话", "only-a", "only-b");
    await inspect("其他会话", "only-b", "only-a");
    expect(await commands("harness_config_list")).toEqual([]);
    await button("新建会话").click();
    await button("custom").click();
    await page.locator("summary").click();
    await expect(button("extra")).toBeVisible();
    await button("取消").click();
    expect(await commands("harness_config_list")).toEqual([{ node: "L" }]);
    await inspect("测试对话", "only-a", "only-b");
    expect(await commands("harness_config_list")).toEqual([{ node: "L" }]);
    expect(await commands("session_prewarm")).toEqual([]);
    expect(await commands("session_config_update")).toEqual([]);
    expect(errors).toEqual([]);
  });

  test("VCFG-002 观测、权限和默认项", async ({ page }) => {
    const { enter, button, commands, errors } = await candidate(page);
    await enter("本机");
    await button("测试对话").click();
    await expect(page.locator(".dock .selector")).toHaveText(["extra", "默认", "询问"]);
    await button("模型 · extra").click();
    const menu = page.getByRole("dialog").filter({ has: button("extra") });
    await expect(menu).toBeVisible({ timeout: 15000 });
    await expect(menu.locator(".select-menu")).toHaveCSS("border-radius", "10px");
    await page.keyboard.press("Escape");
    await expect(button("模型 · extra")).toBeFocused();
    await button("模型 · extra").click();
    await expect(button("extra")).toHaveAttribute("aria-pressed", "true");
    expect(await commands("session_config_update")).toEqual([]);
    await button("base").click();
    await expect(button("模型 · base")).toBeVisible();
    await button("权限模式 · 询问").click();
    await button("完整（高危）").click();
    await button("权限模式 · 完整（高危）").click();
    await button("询问").click();
    await expect(button("权限模式 · 询问")).toBeVisible();
    expect(await commands("session_config_update")).toEqual([
      { node: "L", sessionId: "s", model: "base" }, { node: "L", sessionId: "s", permissionMode: "all" },
      { node: "L", sessionId: "s", permissionMode: "ask" }]);
    expect(errors).toEqual([]);
  });

  test("VCFG-002 延迟拒绝不影响新会话", async ({ page }) => {
    const { enter, button, commands, errors } = await candidate(page);
    await enter("本机");
    await button("测试对话").click();
    await page.getByLabel("消息正文").fill("draft");
    await page.evaluate(() => (window as Window & { holdConfig?(): void }).holdConfig!());
    await button("模型 · extra").click();
    await button("base").click();
    await expect(button("权限模式 · 询问")).toBeDisabled();
    await expect(button("发送")).toBeDisabled();
    await button("返回列表").click();
    await button("其他会话").click();
    await expect(button("模型 · extra")).toBeVisible();
    await page.evaluate(() => (window as Window & { releaseConfig?(): void }).releaseConfig!());
    await expect(page.locator("body")).not.toContainText("配置未获批准");
    await button("返回列表").click();
    await button("测试对话").click();
    await expect(page.getByText("配置未获批准，请核对会话状态。")).toBeVisible();
    await expect(page.locator("body")).not.toContainText("secret-marker");
    expect(await commands("session_config_update")).toHaveLength(1);
    expect(errors).toEqual([]);
  });

  test("VCFG-003 推理强度与普通消息", async ({ page }) => {
    const { enter, button, commands, errors } = await candidate(page);
    await enter("本机");
    await button("测试对话").click();
    const send = async () => {
      await page.getByLabel("消息正文").fill("text");
      await button("发送").click();
      await expect(page.getByLabel("消息正文")).toHaveValue("");
    };
    await button("推理强度 · 默认").click();
    await button("deep").click();
    await send();
    await button("推理强度 · deep").click();
    await button("默认").click();
    await send();
    await button("推理强度 · 默认").click();
    await button("deep").click();
    await button("返回列表").click();
    await button("其他会话").click();
    await send();
    const one = { node: "L", sessionId: "s", text: "text", attachmentBlobIds: [] };
    expect(await commands("session_prompt")).toEqual([{ ...one, effort: "deep" }, one, { ...one, sessionId: "b" }]);
    expect(await commands("session_config_update")).toEqual([]);
    expect(await commands("session_prewarm")).toEqual([]);
    expect(errors).toEqual([]);
  });
});
