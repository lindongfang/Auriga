import { expect, test, type Page } from "@playwright/test";

async function setup(page: Page) {
  const errors: string[] = [];
  page.on("pageerror", () => errors.push("page"));
  page.on("console", e => { if (e.type() === "error" || e.text().includes("private-marker")) errors.push("console"); });
  await page.addInitScript(() => {
    const handlers = new Map<number, (payload: unknown) => void>();
    const events = new Map<string, number>();
    const emit = (name: string, payload: unknown) => handlers.get(events.get("auriga://" + name)!)!({ payload });
    const remote = { nodeId: "R", label: "远端", status: "connected", grantedScope: "remote_client",
      connectionGeneration: 1, acceptedFeatures: [] };
    const send = (frame: object, connectionGeneration?: number) => emit("remote-server-frame", { nodeId: "R", connectionGeneration, frame });
    const calls: { action: string; payload: { sessionId?: string }; node: string }[] = [];
    const row = { sessionId: "s", generation: "g", title: "Atlas", model: "model-a", isRunning: false,
      capabilities: { supportsRevert: true } };
    const second = { ...row, title: "Other", sessionId: "b", model: null, capabilities: {} };
    const prior = (generation: string) => ({ itemKey: "prior", kind: "assistant_message", text: "retained", turnIndex: 1,
      isComplete: true, mergeMode: "replace", stamp: { generation, anchorSeq: 1, eventSeq: 1 } });
    const items = [
      {
        itemKey: "same-key", turnIndex: 2, kind: "user_prompt", isComplete: true, mergeMode: "replace",
        text: "original\n**text**",
        stamp: { generation: "g", anchorSeq: 2, eventSeq: 2 },
        createdAtMs: new Date(2026, 0, 3, 4, 5).getTime(),
        attachments: [{ name: "history-old.txt" }],
      },
      {
        itemKey: "item1", turnIndex: 2, kind: "assistant_message", isComplete: true, mergeMode: "replace",
        text: "**answer**\nnext",
        stamp: { generation: "g", anchorSeq: 3, eventSeq: 3 },
        createdAtMs: new Date(2026, 0, 3, 4, 5).getTime(),
      },
      {
        itemKey: "same-key", turnIndex: 3, kind: "user_prompt", isComplete: true, mergeMode: "replace",
        text: "next-turn-same-key",
        stamp: { generation: "g", anchorSeq: 4, eventSeq: 4 },
        createdAtMs: null,
        promptStatus: null,
      },
      {
        itemKey: "item2", turnIndex: 3, kind: "user_prompt", isComplete: true, mergeMode: "replace",
        text: "cancelled",
        stamp: { generation: "g", anchorSeq: 5, eventSeq: 5 },
        createdAtMs: null,
        promptStatus: "cancelled_queued",
      },
      {
        itemKey: "item3", turnIndex: 3, kind: "assistant_message", isComplete: false, mergeMode: "replace",
        text: "stream",
        stamp: { generation: "g", anchorSeq: 6, eventSeq: 6 },
        createdAtMs: null,
      },
    ];
    let watch: { subscriptionId: string; connectionGeneration: number | undefined };
    let revision = 0, copied = "", deny = false, failed = false;
    let release: (() => void) | undefined;
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (text: string) => {
      if (deny) throw Error("private-marker");
      copied = text;
    } } });
    Object.assign(window, {
      messages(mode: string) {
        if (mode === "deny") deny = true;
        if (mode === "fail") failed = true;
        if (mode === "release") release?.();
        if (mode === "revoke") emit("remote-node-state", { ...remote, connectionGeneration: 2, grantedScope: "remote_notifier" });
        if (["running", "queue", "approval", "absent", "idle"].includes(mode)) send({
          type: "watch_update", subscriptionId: watch.subscriptionId, revision: ++revision,
          state: { topic: "sessions_summary", snapshot: [{ ...row, isRunning: mode === "running",
            queuedInputs: Number(mode === "queue"), pendingApprovals: Number(mode === "approval"),
            capabilities: { supportsRevert: mode !== "absent" } }, second] },
        }, watch.connectionGeneration);
        return { calls: calls.filter(c => c.node === "R"), copied };
      },
      isTauri: true, __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(fn: (data: unknown) => void) { handlers.set(handlers.size + 1, fn); return handlers.size; },
        async invoke(cmd: string, args: { event: string; handler: number; nodeId?: string; connectionGeneration?: number;
          frame: { type: string; target: { kind: string }; subscriptionId: string; requestId: string;
            command: { action: string; payload: { sessionId?: string; includeArchived?: boolean } } } }, options?: { headers?: Record<string, string> }) {
          if (cmd === "plugin:event|listen") { events.set(args.event, args.handler); return args.handler; }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { ...remote, nodeId: "L", grantedScope: "local_owner", connected: true };
          if (cmd === "desktop_remote_nodes_list") return [remote];
          if (cmd === "desktop_stage_ephemeral_blob") {
            return { blobId: options?.headers?.["x-auriga-blob-id"] ?? "staged-draft-att", byteLen: 1, isEphemeral: true };
          }
          const f = args.frame;
          if (args.nodeId && f.type === "subscribe" && f.target.kind === "watch")
            watch = { subscriptionId: f.subscriptionId, connectionGeneration: args.connectionGeneration };
          if (f.type !== "command") return;
          const { action, payload } = f.command;
          calls.push({ node: args.nodeId ?? "L", action, payload });
          const sessionId = payload.sessionId;
          const generation = sessionId === "s" && args.nodeId ? row.generation : "g";
          const data = action === "session_list" ? { sessions: payload.includeArchived
            ? [{ ...row, sessionId: "archive", title: "Stored", archived: true }] : [{ ...row }, second] }
            : action === "session_history_page" ? { sessionId, generation,
              items: generation === "g" ? [prior(generation), ...items] : [prior(generation)],
              boundarySeq: generation === "g" ? 6 : 1, persistedWatermarkSeq: generation === "g" ? 6 : 1,
              firstTurn: 1, lastTurn: generation === "g" ? 3 : 1, firstTurnComplete: true, lastTurnComplete: true,
              nextCursorTurn: null, nextContinuation: null, hasWriteGap: false }
            : action === "session_subagents_list" ? { sessionId, generation, subagents: [] }
            : action === "session_revert" ? { sessionId, generation: "next", revertedToTurnIndex: 2, filesystemUnchanged: true }
            : { sessionId, runId: "run" };
          const reply = () => {
            const frame = { type: "command_result", requestId: f.requestId, outcome: failed && action === "session_prompt"
              ? { status: "err", category: "invalid_request", message: "private-marker" }
              : { status: "ok", response: { action, data } } };
            if (args.nodeId) send(frame, args.connectionGeneration);
            else emit("server-frame", frame);
          };
          if (action === "session_revert") release = () => { row.generation = "next"; reply(); };
          else reply();
        },
      },
    });
  });
  const probe = (mode = "") => page.evaluate(m => (window as typeof window & { messages(mode: string): {
    calls: { action: string; payload: object }[]; copied: string } }).messages(m), mode);
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const enter = async (name: string) => {
    const pop = page.locator(".node-popover");
    if (!(await pop.isVisible())) await button("切换节点").click();
    await pop.getByRole("region", { name, exact: true }).getByRole("button", { name, exact: true }).click();
  };
  await page.goto("http://127.0.0.1:4175");
  await enter("远端");
  await button("Atlas").click();
  const edit = button("重新编辑").first();
  await expect(edit).toBeEnabled();
  const input = page.getByLabel("消息正文");
  const dialog = page.getByRole("dialog", { name: "重新编辑消息" });
  const confirm = button("确认重新发送");
  async function prepare() {
    await edit.click();
    const text = page.getByLabel("编辑正文");
    await expect(text).toHaveValue("original\n**text**");
    await text.fill("edited");
    await button("下一步").click();
    await expect(dialog).toContainText("磁盘文件保持不变");
    await expect(dialog).toContainText("只重发新正文");
  }
  async function check() {
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await expect(page.locator("body")).not.toContainText("private-marker");
    expect(errors).toEqual([]);
  }
  return { edit, prepare, button, probe, check, confirm, input, dialog, enter };
}

for (const width of [1280, 390]) test.describe(String(width), () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 }, hasTouch: width === 390 });
  test("VMSG-001 消息复制和元数据", async ({ page }) => {
    // 同一份本地时间戳，宽窗按当天核对，窄窗按次日核对。
    const now = await page.evaluate(day => new Date(2026, 0, day, 12).getTime(), width === 1280 ? 3 : 4);
    await page.clock.install({ time: now });
    const { probe, check } = await setup(page);
    const rows = page.getByRole("article");
    await expect(rows.first()).toContainText("retained");
    const user = rows.nth(1);
    const answer = rows.nth(2);
    const copy = { name: "复制消息", exact: true };
    await expect(user.locator("time")).toHaveText("01-03 04:05");
    await expect(answer.locator("time")).toHaveText("01-03 04:05");
    await expect(answer).toContainText("model-a");
    await expect(answer).not.toContainText("tokens");
    await expect(rows.nth(4).locator("time")).toHaveCount(0);
    await expect(rows.nth(5).locator(".actions")).toHaveCount(0);
    if (width === 1280) await user.hover();
    await expect(user.locator(".actions")).toHaveCSS("opacity", "1");
    expect((await probe()).copied).toBe("");
    await user.getByRole("button", copy).click();
    await expect(user.getByRole("status")).toHaveText("已复制");
    expect((await probe()).copied === "original\n**text**").toBe(true);
    await answer.focus();
    await expect(answer.locator(".actions")).toHaveCSS("opacity", "1");
    await answer.getByRole("button", copy).click();
    expect((await probe()).copied === "**answer**\nnext").toBe(true);
    await probe("deny");
    await user.getByRole("button", copy).click();
    await expect(user.getByRole("status")).toContainText("复制失败");
    await check();
  });

  test("VMSG-002 归档会话只能复制", async ({ page }) => {
    const { button, check } = await setup(page);
    await button("返回列表").click();
    await button("归档").click();
    await button("Stored").click();
    await expect(button("复制消息").first()).toBeVisible();
    await expect(button("重新编辑")).toHaveCount(0);
    await check();
  });

  test("VMSG-002 资格、取消与失权", async ({ page }) => {
    const { edit, button, prepare, confirm, probe, dialog, check } = await setup(page);
    // 第 N 轮和第 N+1 轮同键异锚均可单独识别，且第 N 轮历史附件不串入编辑区
    await expect(button("重新编辑")).toHaveCount(2);
    await prepare();
    await button("返回编辑").click();
    await button("取消").click();
    await expect(edit).toBeFocused();
    for (const mode of ["queue", "approval", "running"]) {
      await probe(mode);
      await expect(edit).toBeDisabled();
    }
    await probe("absent");
    await expect(button("重新编辑")).toHaveCount(0);
    await probe("idle");
    await prepare();
    await probe("queue");
    await expect(confirm).toBeDisabled();
    await probe("revoke");
    await expect(dialog).toHaveCount(0);
    expect((await probe()).calls.some(c => /revert|prompt/.test(c.action))).toBe(false);
    await check();
  });

  for (const mode of ["success", "fail", "leave"]) test("VMSG-003 换代重发 " + mode, async ({ page }) => {
    const { prepare, button, confirm, probe, input, check, enter } = await setup(page);
    await input.fill("draft");
    await page.getByLabel("选择附件").setInputFiles({ name: "pending-draft.txt", mimeType: "text/plain", buffer: Buffer.from("d") });
    await expect(button("pending-draft.txt 移除附件")).toBeVisible();
    await prepare();
    if (mode === "fail") await probe("fail");
    await confirm.click();
    await expect.poll(async () => (await probe()).calls.filter(c => c.action === "session_revert").length).toBe(1);
    if (mode === "leave") {
      await button("返回列表").click();
      await enter("本机");
      await button("Atlas").click();
      await input.fill("other");
    }
    await probe("release");
    if (mode === "leave") {
      await expect(input).toHaveValue("other");
      await expect(button("重新编辑").first()).toBeEnabled();
      expect((await probe()).calls.some(c => c.action === "session_prompt")).toBe(false);
    } else {
      if (mode === "success") await expect(page.locator(".chat-resume-hint")).toBeVisible();
      else {
        await expect(page.getByText(/重新发送被拒绝/)).toBeVisible();
        await page.getByText("查看上次编辑的正文").click();
        await expect(page.getByLabel("保留的编辑正文")).toHaveValue("edited");
      }
      await expect(input).toHaveValue("draft");
      // 待发附件与草稿同样受保护，且重发绝不复用历史附件 history-old.txt
      await expect(button("pending-draft.txt 移除附件")).toBeVisible();
      await expect(page.getByRole("article")).toHaveCount(1);
      await expect(page.getByRole("article")).toContainText("retained");
      const calls = (await probe()).calls;
      const start = calls.findIndex(c => c.action === "session_revert");
      expect(calls.slice(start).map(c => c.action)).toEqual(["session_revert", "session_history_page",
        "session_subagents_list", "session_list", "session_subagents_list", "session_prompt"]);
      expect(calls[start]?.payload).toEqual({ sessionId: "s", beforeTurnIndex: 2 });
      expect(calls.at(-1)?.payload).toEqual({ sessionId: "s", text: "edited", attachmentBlobIds: [] });
    }
    await check();
  });
});
