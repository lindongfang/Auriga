import { expect, test, type Page } from "@playwright/test";
import { clickSummaryPart, checkSummaryTraversal } from "../support/native-summary";
import type {
  ClientFrame, HarnessCapabilities, SessionOptionDescriptorWire, SessionSummary, SubscriptionTarget,
  TimelineGenerationToken, TimelineHistoryItem,
} from "@auriga/contract-client";

type Command = Extract<ClientFrame, { type: "command" }>;
interface Peer {
  frames: Command[];
  streams: Extract<SubscriptionTarget, { kind: "cursor_stream" }>[];
  withdraw(): void;
}

async function candidate(page: Page) {
  const errors: string[] = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("console", message => {
    if (message.type() === "error" || message.text().includes("draft-marker")) errors.push(message.type());
  });
  await page.addInitScript(() => {
    const callbacks = new Map<number, (event: unknown) => void>();
    const listeners = new Map<string, number>();
    const emit = (payload: unknown) => callbacks.get(listeners.get("auriga://server-frame")!)!({ payload });
    const frames: Command[] = [];
    const harnessId = "custom", workspacePath = "/sample";
    const shared: SessionOptionDescriptorWire = {
      key: "shared", scope: "session", label: "精度", defaultValue: "normal",
      choices: [{ value: "normal", label: "普通" }, { value: "fine", label: "精细" }],
    };
    const turn: SessionOptionDescriptorWire = { ...shared, scope: "turn" };
    const note: SessionOptionDescriptorWire = { key: "note", scope: "session", label: "备注", choices: [] };
    const tag: SessionOptionDescriptorWire = { key: "only-turn", scope: "turn", label: "轮次标记", choices: [] };
    const capabilities = (...optionDescriptors: SessionOptionDescriptorWire[]): HarnessCapabilities => ({
      driverTrack: "standard_acp", models: [], permissionModes: [],
      supportsEffort: false, supportedEfforts: [], supportsSteer: false, supportsFork: false, supportsRevert: false,
      supportsReview: false, supportsStructuredDiff: false, supportsUsageTelemetry: false, supportsInteractiveApproval: false,
      supportsElicitation: false, supportsNativeResume: true, supportsExternalSessions: true, supportsExternalPreview: true,
      supportsImageAttachments: false, optionDescriptors,
    });
    const catalog = capabilities(shared, note, tag);
    const native = { workspacePath, harnessId, nativeSessionId: "native", title: "外部" };
    const generation = (id: string) => ("gen-" + id) as TimelineGenerationToken;
    const row = (sessionId: string, title: string, caps: HarnessCapabilities, sessionOptions: Record<string, string> = {}) =>
      ({ workspacePath, harnessId, sessionId, title, capabilities: caps, sessionOptions, generation: generation(sessionId),
        isRunning: false, archived: false, pendingApprovals: 0, queuedInputs: 0,
        isWorktree: false, worktreeCleaned: false } satisfies SessionSummary);
    const first = row("a", "会话甲", catalog, { note: "observed" });
    const rows = [first, row("b", "会话乙", capabilities(turn, tag)),
      row("c", "声明异常", capabilities(shared, turn, { ...note, scope: "unknown" }), { shared: "fine" })];
    let watch: string | undefined;
    let adopted: TimelineHistoryItem | undefined;
    const peer: Peer = {
      frames, streams: [],
      withdraw() {
        if (!watch) throw new Error("缺少会话摘要订阅");
        first.capabilities = capabilities(shared, note);
        emit({ type: "watch_update", subscriptionId: watch, revision: 1,
          state: { topic: "sessions_summary", snapshot: rows } });
      },
    };
    Object.assign(window, {
      peer, isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(handler: (event: unknown) => void) {
          callbacks.set(callbacks.size + 1, handler);
          return callbacks.size;
        },
        async invoke(cmd: string, args: { event: string; handler: number; frame: ClientFrame }) {
          if (cmd === "plugin:event|listen") { listeners.set(args.event, args.handler); return args.handler; }
          if (cmd === "desktop_bootstrap_state") return { nodeId: "L", grantedScope: "local_owner",
            connected: true, acceptedFeatures: [] };
          if (cmd === "desktop_remote_nodes_list") return [];
          if (cmd !== "desktop_send_frame") return;
          const f = args.frame;
          if (f.type === "subscribe" && f.target.kind === "watch" && f.target.topic === "sessions_summary")
            watch = f.subscriptionId;
          if (f.type === "subscribe" && f.target.kind === "cursor_stream") peer.streams.push(f.target);
          if (f.type !== "command") return;
          const sent: Command = JSON.parse(JSON.stringify(f));
          frames.push(sent);
          const { action, payload } = sent.command;
          const sessionId = "sessionId" in payload ? payload.sessionId : undefined;
          if (action === "session_config_update") {
            const current = rows.find(r => r.sessionId === payload.sessionId)!;
            Object.assign(current.sessionOptions, payload.sessionOptions);
          }
          const receipt = { sessionId: "new", generation: generation("new") };
          if (action === "session_create") rows.push(row("new", "新会话", catalog, payload.sessionOptions));
          if (action === "external_session_prompt") {
            rows.push(row(receipt.sessionId, native.title, catalog));
            if (payload.text) adopted = { itemKey: "adopted", kind: "user_prompt", turnIndex: 0, text: payload.text,
              mergeMode: "replace", isComplete: true, stamp: { generation: receipt.generation, anchorSeq: 1, eventSeq: 1 } };
          }
          const item = sessionId === receipt.sessionId ? adopted : undefined;
          const snapshot = item?.stamp.generation ?? null;
          const boundarySeq = item?.stamp.eventSeq ?? 0;
          const data = action === "session_list" ? { sessions: rows }
            : action === "harness_config_list" ? { harnesses: [{ harnessId, enabled: true, capabilities: catalog }] }
            : action === "session_create" ? receipt
            : action === "session_config_update" ? { sessionId }
            : action === "session_prompt" ? { sessionId, runId: "run-" + f.requestId }
            : action === "external_sessions_list" ? { sessions: [native], nextCursor: null }
            : action === "external_session_preview" ? { nativeSessionId: native.nativeSessionId, items: [], truncated: false }
            : action === "external_session_prompt" ? { ...receipt, runId: "run", newlyRegistered: true }
            : action === "session_history_page" ? { sessionId, generation: snapshot, items: item ? [item] : [],
              boundarySeq, persistedWatermarkSeq: boundarySeq, nextCursorTurn: null, nextContinuation: null,
              firstTurn: item?.turnIndex ?? null, lastTurn: item?.turnIndex ?? null,
              firstTurnComplete: true, lastTurnComplete: true, hasWriteGap: false }
            : action === "session_subagents_list" ? { sessionId, generation: snapshot, subagents: [] } : {};
          emit({ type: "command_result", requestId: f.requestId,
            outcome: { status: "ok", response: { action, data: structuredClone(data) } } });
        },
      },
    });
  });
  await page.goto("http://127.0.0.1:4175");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const group = (scope: string) => page.getByRole("group", { name: scope + "选项 · 精度", exact: true });
  const fine = (scope: string) => group(scope).getByRole("button", { name: "精细", exact: true });
  const tag = page.getByRole("textbox", { name: "单轮选项 · 轮次标记", exact: true });
  const note = page.getByRole("textbox", { name: "会话选项 · 备注", exact: true });
  const calls = (action: Command["command"]["action"]) => page.evaluate(key =>
    (window as typeof window & { peer: Peer }).peer.frames.filter(f => f.command.action === key).map(f => f.command.payload), action);
  async function open(title: string) {
    await button(title).click();
    const summary = page.locator("summary").filter({ hasText: "扩展选项" });
    await expect(summary).toBeVisible();
    await summary.click();
  }
  async function send(text: string) {
    const input = page.getByLabel("消息正文", { exact: true });
    await input.fill(text);
    await button("发送").click();
    await expect(input).toHaveValue("");
  }
  return { button, group, fine, tag, note, calls, open, send, errors };
}

test("IVW-012 同驱动不同会话按各自声明发送同名键，单轮不重放", async ({ page }) => {
  const { button, group, fine, tag, note, calls, open, send, errors } = await candidate(page);
  await open("会话甲");
  await expect(group("单轮")).toHaveCount(0);
  await expect(fine("会话")).toHaveAttribute("aria-pressed", "false");
  await expect(page.getByText("当前值 · observed", { exact: true })).toBeVisible();
  await expect(note).toHaveValue("");
  await fine("会话").click();
  expect(await calls("session_config_update")).toEqual([]);
  await button("应用会话选项").click();
  await expect.poll(() => calls("session_config_update")).toEqual([{ sessionId: "a", sessionOptions: { shared: "fine" } }]);
  await tag.fill("  draft-marker  ");
  await send("  第一条  ");
  await send("第二条");
  await button("返回列表").click();
  await open("会话乙");
  await expect(group("会话")).toHaveCount(0);
  await expect(note).toHaveCount(0);
  await expect(fine("单轮")).toHaveAttribute("aria-pressed", "false");
  await fine("单轮").click();
  await send("第三条");
  await send("第四条");
  expect(await calls("session_prompt")).toEqual([
    { sessionId: "a", text: "  第一条  ", attachmentBlobIds: [], turnOptions: { "only-turn": "draft-marker" } },
    { sessionId: "a", text: "第二条", attachmentBlobIds: [] },
    { sessionId: "b", text: "第三条", attachmentBlobIds: [], turnOptions: { shared: "fine" } },
    { sessionId: "b", text: "第四条", attachmentBlobIds: [] },
  ]);
  expect(await calls("session_config_update")).toHaveLength(1);
  expect(await calls("harness_config_list")).toEqual([]);
  expect(errors).toEqual([]);
});

test("IVW-012 作用域未知和重复声明有提示，同键只用首项，运行时可显式恢复默认", async ({ page }) => {
  const { button, group, note, calls, open, send, errors } = await candidate(page);
  await open("声明异常");
  await expect(page.getByText("部分扩展选项的作用域未知，无法使用。").first()).toBeVisible();
  await expect(page.getByText("扩展选项重复声明，仅以首项为准。").first()).toBeVisible();
  await expect(note).toHaveCount(0);
  await expect(page.getByRole("textbox", { name: "单轮选项 · 备注" })).toHaveCount(0);
  await expect(group("单轮")).toHaveCount(0);
  await expect(group("会话").getByText("当前值 · 精细")).toBeVisible();
  await button("恢复默认 · 精度").click();
  await button("应用会话选项").click();
  await expect.poll(() => calls("session_config_update")).toEqual([{ sessionId: "c", sessionOptions: { shared: "normal" } }]);
  await send("继续");
  expect(await calls("session_prompt")).toEqual([{ sessionId: "c", text: "继续", attachmentBlobIds: [] }]);
  expect(errors).toEqual([]);
});

test("IVW-012 声明撤回后保留草稿并阻止发送，移除失效项后方可继续", async ({ page }) => {
  const { button, tag, calls, open, errors } = await candidate(page);
  await open("会话甲");
  await tag.fill("draft-marker");
  const input = page.getByLabel("消息正文", { exact: true });
  await input.fill("保留正文");
  await page.evaluate(() => (window as typeof window & { peer: Peer }).peer.withdraw());
  await expect(page.getByText("有选项已失效，请移除后再继续。")).toBeVisible();
  await expect(tag).toHaveCount(0);
  await input.press("Enter");
  await expect(input).toHaveValue("保留正文");
  expect(await calls("session_prompt")).toEqual([]);
  await button("移除失效选项").click();
  await button("发送").click();
  await expect(input).toHaveValue("");
  expect(await calls("session_prompt")).toEqual([{ sessionId: "a", text: "保留正文", attachmentBlobIds: [] }]);
  expect(errors).toEqual([]);
});

test.describe("390px", () => {
  test.use({ viewport: { width: 390, height: 600 } });
  test("IVW-012 单轮选回默认不产生覆写", async ({ page }) => {
    const { button, fine, calls, open, send, errors } = await candidate(page);
    await open("会话乙");
    await fine("单轮").click();
    await button("恢复默认 · 精度").click();
    await send("普通轮次");
    expect(await calls("session_prompt")).toEqual([{ sessionId: "b", text: "普通轮次", attachmentBlobIds: [] }]);
    expect(await calls("session_config_update")).toEqual([]);
    expect(errors).toEqual([]);
  });

  for (const mode of ["未改", "选回默认", "显式指定"]) test("IVW-012 新建只提交会话声明 · " + mode, async ({ page }) => {
    const { button, fine, tag, note, calls, errors } = await candidate(page);
    await button("新建会话").click();
    await button("custom").click();
    await page.getByLabel("工作目录").fill("/sample");
    await page.getByRole("dialog").locator("summary").click();
    await expect(fine("会话")).toHaveAttribute("aria-pressed", "false");
    await expect(tag).toHaveCount(0);
    if (mode !== "未改") await fine("会话").click();
    if (mode === "选回默认") await button("恢复默认 · 精度").click();
    if (mode === "显式指定") {
      await note.fill("  draft-marker  ");
      await note.press("Enter");
      expect(await calls("session_create")).toEqual([]);
    }
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await button("确认新建会话").click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    expect(await calls("session_create")).toEqual([{ harnessId: "custom", workspacePath: "/sample", title: null,
      ...(mode === "显式指定" && { sessionOptions: { shared: "fine", note: "draft-marker" } }) }]);
    expect(await calls("session_config_update")).toEqual([]);
    expect(errors).toEqual([]);
  });

  test("IVW-012 外部预览只用单轮声明，带输入接管保持可见正文", async ({ page }) => {
    const { button, group, tag, note, calls, errors } = await candidate(page);
    await button("目录更多 · /sample").click();
    await button("浏览 / 导入外部会话…").click();
    await button("外部 只读预览").click();
    await page.locator("summary").filter({ hasText: "单轮选项" }).click();
    await expect(group("会话")).toHaveCount(0);
    await expect(note).toHaveCount(0);
    await tag.fill("draft-marker");
    await expect(button("登记并接管")).toBeDisabled();
    await expect(button("发送并接管")).toBeDisabled();
    expect(await calls("external_session_prompt")).toEqual([]);
    const text = "  继续处理  ";
    await page.getByLabel("接管消息正文").fill(text);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await button("发送并接管").click();
    await expect(page.locator(".chat-resume-hint")).toBeVisible();
    await expect(page.locator(".chat-title")).toHaveText("外部");
    await expect(page.getByLabel("接管消息正文")).toHaveCount(0);
    await expect(page.getByLabel("消息正文", { exact: true })).toHaveValue("");
    expect(await page.evaluate(() => (window as typeof window & { peer: Peer }).peer.streams)).toEqual([
      { kind: "cursor_stream", streamId: "new", resumeCursor: { generation: "gen-new", lastEventSeq: 1 } },
    ]);
    expect(await calls("external_session_prompt")).toEqual([{ workspacePath: "/sample", harnessId: "custom",
      nativeSessionId: "native", title: "外部", text, attachmentBlobIds: [], turnOptions: { "only-turn": "draft-marker" } }]);
    expect(await calls("session_create")).toEqual([]);
    expect(await calls("session_prompt")).toEqual([]);
    expect(errors).toEqual([]);
  });
});

test.afterEach(async ({ page }) => {
  const ids = await page.evaluate(() => (window as typeof window & { peer: Peer }).peer.frames
    .filter(f => ["session_create", "session_config_update", "session_prompt", "external_session_prompt"].includes(f.command.action))
    .map(f => f.requestId));
  expect(ids.every(id => typeof id === "string" && !!id.trim())).toBe(true);
  expect(new Set(ids).size).toBe(ids.length);
});

test("IVW-012 VI-084 新建运行配置标题可用键盘离开", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 600 });
  const { button, group, calls, errors } = await candidate(page);
  await button("新建会话").click();
  await button("custom").click();
  await page.getByLabel("工作目录").fill("/sample");
  const summary = page.getByRole("dialog").locator(".run-opts > summary");
  await clickSummaryPart(page, summary.locator(".opt-label"));
  await checkSummaryTraversal(page, summary, group("会话").getByRole("button").first());
  expect(await calls("session_create")).toEqual([]);
  expect(errors).toEqual([]);
});

test("IVW-012 VI-084 点击已选说明后可用键盘离开，草稿不提交", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 600 });
  const { group, fine, tag, calls, open, errors } = await candidate(page);
  await open("会话甲");
  await fine("会话").click();
  await tag.fill("draft-marker");
  const summary = page.locator(".extensions > summary");
  await summary.press("Enter");
  await expect(tag).toBeHidden();
  await clickSummaryPart(page, summary.getByText("本轮已选 1 项"));
  await expect(tag).toHaveValue("draft-marker");
  await checkSummaryTraversal(page, summary, group("会话").getByRole("button").first());
  expect(await calls("session_config_update")).toEqual([]);
  expect(await calls("session_prompt")).toEqual([]);
  expect(errors).toEqual([]);
});
