import { expect, test, type Page } from "@playwright/test";
import type { SessionCreatedResult, SessionMutationAck, TimelineGenerationToken } from "@auriga/contract-client";

type Scenario = "normal" | "separate" | "unavailable" | "delayed" | "fork";

async function candidate(page: Page, scenario: Scenario = "normal") {
  const errors: string[] = [];
  page.on("pageerror", e => errors.push(e.message));
  page.on("console", e => { if (e.type() === "error" || e.text().includes("secret-marker")) errors.push(e.type()); });
  await page.addInitScript((scenario: Scenario) => {
    const callbacks = new Map<number, (event: unknown) => void>();
    const listeners = new Map<string, number>();
    const emit = (name: string, payload: unknown) => callbacks.get(listeners.get("auriga://" + name)!)!({ payload });
    const remote = { nodeId: "R", label: "远端", status: "connected", grantedScope: "remote_client",
      connectionGeneration: 1, acceptedFeatures: [] };
    const capabilities = { models: ["base", "extra"], defaultModel: "base", defaultPermissionMode: "ask", supportsEffort: true, supportedEfforts: ["deep"],
      permissionModes: [{ id: "all", label: "完整", dangerous: true }, { id: "ask", label: "询问", dangerous: false }] };
    const initial = { capabilities, model: "extra", permissionMode: "ask", isRunning: false, sessionId: "s", generation: "g", title: "测试对话", archived: false };
    const original = [{ ...initial }, { ...initial, title: "其他会话", sessionId: "b" }];
    if (scenario === "fork") Object.assign(original[0]!, {
      harnessId: "other", workspacePath: "/sample", capabilities: { ...capabilities, supportsFork: true },
    });
    if (scenario === "separate") {
      for (const [index, row] of original.entries()) {
        const model = index ? "only-b" : "only-a";
        Object.assign(row, { harnessId: "custom", model, capabilities: { ...capabilities, models: [model],
          defaultModel: model, supportsEffort: false, supportedEfforts: [] } });
      }
    }
    function catalog(remote: boolean) {
      const off = { enabled: false, harnessId: "off" };
      if (scenario === "unavailable") return remote ? [off] : [];
      const custom = { harnessId: "custom", enabled: true, capabilities: {
        ...capabilities, models: remote ? ["remote"] : capabilities.models,
        optionDescriptors: [{ key: "note", scope: "session", label: "备注", choices: [] }],
      } };
      const other = { harnessId: "other", enabled: true };
      return remote ? [off, other, custom] : [off, custom, other];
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
          if (scenario === "delayed" && action === "harness_config_list" && !args.nodeId) {
            await new Promise<void>(resolve => { release = resolve; });
          }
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
            : action === "harness_config_list" ? { harnesses: catalog(!!args.nodeId) }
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
  }, scenario);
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

  test("WKBN-048 新建默认首个启用驱动，未改配置不覆写", async ({ page }) => {
    const { enter, button, commands, errors } = await candidate(page);
    await enter("本机");
    await button("新建会话").click();
    const drivers = page.getByRole("group", { name: "驱动" }).getByRole("button");
    await expect(drivers).toHaveText(["custom", "other"]);
    expect(await drivers.evaluateAll(items => items.map(item => item.getAttribute("aria-pressed")))).toEqual(["true", "false"]);
    await page.getByLabel("工作目录").fill("/sample");
    expect(await commands("session_create")).toEqual([]);
    await button("确认新建会话").click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    expect(await commands("session_create")).toEqual([{ node: "L", workspacePath: "/sample", harnessId: "custom", title: null }]);
    expect(await commands("harness_config_list")).toEqual([{ node: "L" }]);
    expect(await commands("session_config_update")).toEqual([]);
    expect(await commands("session_prewarm")).toEqual([]);
    expect(errors).toEqual([]);
  });

  test("WKBN-048 迟到名单不改新节点的手选，取消重开按当前节点初始化", async ({ page }) => {
    const { enter, button, commands, errors } = await candidate(page, "delayed");
    await enter("本机");
    const open = button("新建会话");
    const submit = button("确认新建会话");
    await open.click();
    await page.getByLabel("工作目录").fill("/pending");
    await expect(page.getByText("正在读取配置…")).toBeVisible();
    await expect(submit).toBeDisabled();
    expect(await commands("harness_config_list")).toEqual([{ node: "L" }]);
    await page.keyboard.press("Escape");
    await expect(open).toBeFocused();
    await enter("远端");
    await open.click();
    await expect(button("other")).toHaveAttribute("aria-pressed", "true");
    await button("custom").press("Space");
    await page.locator("summary").click();
    await button("remote").click();
    await button("完整（高危）").click();
    const note = page.getByRole("textbox", { name: "会话选项 · 备注" });
    await note.fill("local-choice");
    await page.evaluate(() => (window as Window & { releaseConfig?(): void }).releaseConfig!());
    await expect(button("custom")).toHaveAttribute("aria-pressed", "true");
    await expect(button("remote")).toHaveAttribute("aria-pressed", "true");
    await expect(note).toHaveValue("local-choice");
    await button("取消").click();
    await expect(open).toBeFocused();
    await open.click();
    await expect(button("other")).toHaveAttribute("aria-pressed", "true");
    await button("custom").click();
    await page.locator("summary").click();
    await expect(button("remote")).toHaveAttribute("aria-pressed", "false");
    await expect(button("完整（高危）")).toHaveAttribute("aria-pressed", "false");
    await expect(note).toHaveValue("");
    await page.getByLabel("工作目录").fill("/sample");
    expect(await commands("session_create")).toEqual([]);
    await submit.click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    expect(await commands("session_create")).toEqual([{ node: "R", workspacePath: "/sample", harnessId: "custom", title: null }]);
    expect(await commands("harness_config_list")).toEqual([{ node: "L" }, { node: "R" }, { node: "R" }]);
    expect(await commands("session_config_update")).toEqual([]);
    expect(await commands("session_prewarm")).toEqual([]);
    expect(errors).toEqual([]);
  });

  test("WKBN-048 空名单与全禁用均不能创建，通知节点无入口", async ({ page }) => {
    const { enter, button, commands, errors } = await candidate(page, "unavailable");
    await button("切换节点").click();
    const limited = page.getByRole("region", { name: "受限" });
    await expect(limited).toContainText("无会话读取权限");
    await expect(limited.getByRole("button", { name: "受限" })).toHaveCount(0);
    for (const name of ["本机", "远端"]) {
      await enter(name);
      await button("新建会话").click();
      await page.getByLabel("工作目录").fill("/sample");
      await expect(page.getByText("此节点没有已启用的驱动。")).toBeVisible();
      await expect(page.getByRole("group", { name: "驱动" }).getByRole("button")).toHaveCount(0);
      await expect(button("确认新建会话")).toBeDisabled();
      await button("取消").click();
    }
    expect(await commands("harness_config_list")).toEqual([{ node: "L" }, { node: "R" }]);
    expect(await commands("session_create")).toEqual([]);
    expect(errors).toEqual([]);
  });

  test("WKBN-048 派生保留排在第二的源驱动，跨驱动需确认", async ({ page }) => {
    const { enter, button, commands, errors } = await candidate(page, "fork");
    await enter("本机");
    await button("测试对话").click();
    await button("工作区详情").click();
    await button("派生会话").click();
    await expect(button("other")).toHaveAttribute("aria-pressed", "true");
    await expect(page.getByText(/原生派生/)).toBeVisible();
    await button("custom").click();
    await expect(page.getByText(/不继承历史/)).toBeVisible();
    await page.getByLabel("新分支").fill("feature/sample");
    await expect(button("确认派生会话")).toBeEnabled();
    await button("取消").click();
    expect(await commands("session_create")).toEqual([]);
    expect(await commands("session_fork")).toEqual([]);
    expect(await commands("harness_config_list")).toEqual([{ node: "L" }]);
    expect(errors).toEqual([]);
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
    const note = page.getByRole("textbox", { name: "会话选项 · 备注" });
    await note.fill("custom-only");
    await button("other").click();
    await button("custom").click();
    await page.locator("summary").click();
    await expect(button("extra")).toHaveAttribute("aria-pressed", "false");
    await expect(button("完整（高危）")).toHaveAttribute("aria-pressed", "false");
    await expect(note).toHaveValue("");
    await button("extra").click();
    await page.getByLabel("工作目录").fill("/sample");
    await button("确认新建会话").click();
    await expect.poll(() => commands("session_create")).toEqual([{ node: "L", workspacePath: "/sample",
      harnessId: "custom", model: "extra", title: null }]);
    expect(errors).toEqual([]);
  });

  test("IVW-012 既有会话只读自身模型声明，展开单项列表不唤醒驱动", async ({ page }) => {
    const { enter, button, commands, errors } = await candidate(page, "separate");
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

  test("WKBN-048 不同标识相同能力正反对照与派生分支泛化占位", async ({ page }) => {
    const errors: string[] = [];
    page.on("pageerror", e => errors.push(e.message));
    await page.addInitScript(() => {
      const callbacks = new Map<number, (e: unknown) => void>();
      const events = new Map<string, number>();
      const sharedCaps = {
        models: ["m1"], defaultModel: "m1", supportsEffort: true, supportedEfforts: ["high"],
        supportsFork: true, supportsImageAttachments: true, supportsReview: true,
        supportsExternalSessions: true, supportsExternalPreview: true, supportsNativeResume: true,
      };
      // 反例：名称叫 codex 但所有能力为 false；正例：完全陌生的 acme-agent 声明全能力
      const rows = [
        { sessionId: "s-codex-empty", title: "CodexEmpty", harnessId: "codex", workspacePath: "/repo", generation: "g", isRunning: false, archived: false, capabilities: { supportsFork: false, supportsImageAttachments: false, supportsReview: false } },
        { sessionId: "s-custom-full", title: "AcmeFull", harnessId: "acme-agent", workspacePath: "/repo", generation: "g", isRunning: false, archived: false, capabilities: sharedCaps },
        { sessionId: "s-beta-full", title: "BetaFull", harnessId: "beta-agent", workspacePath: "/repo", generation: "g", isRunning: false, archived: false, capabilities: sharedCaps },
      ];
      Object.assign(window, {
        isTauri: true,
        __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
        __TAURI_INTERNALS__: {
          transformCallback(fn: (d: unknown) => void) { callbacks.set(callbacks.size + 1, fn); return callbacks.size; },
          async invoke(cmd: string, args: { event: string; handler: number; frame?: { type: string; requestId: string; command: { action: string; payload: { sessionId?: string } } } }) {
            if (cmd === "plugin:event|listen") { events.set(args.event, args.handler); return args.handler; }
            if (cmd === "plugin:event|unlisten") return;
            if (cmd === "desktop_bootstrap_state") return { nodeId: "L", grantedScope: "local_owner", connected: true, acceptedFeatures: [] };
            if (cmd === "desktop_remote_nodes_list") return [];
            const f = args.frame;
            if (!f || f.type !== "command") return;
            const { action, payload } = f.command;
            const data = action === "session_list" ? { sessions: rows }
              : action === "harness_config_list" ? { harnesses: [
                { enabled: true, harnessId: "codex", capabilities: {} },
                { enabled: true, harnessId: "acme-agent", capabilities: sharedCaps },
                { enabled: true, harnessId: "beta-agent", capabilities: sharedCaps },
              ] }
              : action === "session_history_page" ? { sessionId: payload.sessionId, generation: "g", items: [], boundarySeq: 0, persistedWatermarkSeq: 0, firstTurn: null, lastTurn: null, firstTurnComplete: true, lastTurnComplete: true, nextCursorTurn: null, nextContinuation: null, hasWriteGap: false }
              : action === "session_subagents_list" ? { sessionId: payload.sessionId, generation: "g", subagents: [] }
              : {};
            callbacks.get(events.get("auriga://server-frame")!)!({
              payload: { type: "command_result", requestId: f.requestId, outcome: { status: "ok", response: { action, data } } },
            });
          },
        },
      });
    });
    const button = (name: string) => page.getByRole("button", { name, exact: true });
    await page.goto("http://127.0.0.1:4175");
    // 1) codex 标识但能力全假：严格保守，不因名字含 codex 而开放图片或推理强度
    await button("CodexEmpty").click();
    await expect(page.getByLabel("选择附件", { exact: true })).not.toHaveAttribute("accept", /image\/\*/);
    await expect(button("推理强度 · 默认")).toHaveCount(0);
    // 2) 不同标识（acme-agent 与 beta-agent）声明完全相同能力：界面行为完全等价
    for (const [title, drv] of [["AcmeFull", "acme-agent"], ["BetaFull", "beta-agent"]] as const) {
      if (width < 809) await button("返回列表").click();
      await button(title).click();
      await expect(page.getByLabel("选择附件", { exact: true })).toHaveAttribute("accept", /image\/\*/);
      await expect(button("推理强度 · 默认")).toBeVisible();
      await button("工作区详情").click();
      await button("派生会话").click();
      await expect(button(drv)).toHaveAttribute("aria-pressed", "true");
      await expect(page.getByText(/原生派生/)).toBeVisible();
      // 自动分支建议保持泛化，不得硬编码厂商前缀
      const branchInput = page.getByLabel("新分支");
      await expect(branchInput).toHaveValue("");
      const placeholder = await branchInput.getAttribute("placeholder");
      expect(placeholder).toBe("例如 feature/new-task");
      expect(placeholder?.toLowerCase()).not.toContain("codex");
      await button("取消").click();
    }
    expect(errors).toEqual([]);
  });
});
