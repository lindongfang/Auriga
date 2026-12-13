import { expect, test, type Page } from "@playwright/test";

async function open(page: Page) {
  const errors: string[] = [];
  page.on("console", msg => { if (msg.type() === "error") errors.push(msg.type()); });
  page.on("pageerror", e => errors.push(e.name));
  await page.addInitScript(() => {
    const handlers = new Map<number, (payload: unknown) => void>();
    const events = new Map<string, number>();
    const commands: { action: string; payload: { sessionId?: string; attachmentBlobIds?: string[]; text?: string } }[] = [];
    const uploads: string[] = [];
    let watch = "", stream = "", revision = 0;
    const row = { sessionId: "s", title: "Test", isRunning: false, generation: "g",
      capabilities: { supportsImageAttachments: true, supportsSteer: true } };
    const deliver = (payload: object) => handlers.get(events.get("auriga://server-frame")!)!({ payload });
    Object.assign(window, {
      isTauri: true, __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(fn: (data: unknown) => void) { handlers.set(handlers.size + 1, fn); return handlers.size; },
        async invoke(cmd: string, args: { event: string; handler: number; byteLength: number;
          frame: { type: string; target: { kind: string }; subscriptionId: string; requestId: string;
            command: typeof commands[number] } }, options?: { headers: Record<string, string> }) {
          if (cmd === "plugin:event|listen") { events.set(args.event, args.handler); return args.handler; }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { nodeId: "L", grantedScope: "local_owner", connected: true,
            protocolVersion: 1, productVersion: "1", acceptedFeatures: [] };
          if (cmd === "desktop_remote_nodes_list") return [];
          if (cmd === "desktop_stage_ephemeral_blob") {
            const headers = options!.headers;
            if (headers["x-auriga-node-id"] !== "L" || !(args instanceof Uint8Array)) throw Error();
            const blobId = headers["x-auriga-blob-id"]!;
            uploads.push(blobId);
            return { blobId, isEphemeral: true, byteLen: args.byteLength };
          }
          const f = args.frame;
          if (f.type === "subscribe") {
            if (f.target.kind === "watch") watch = f.subscriptionId;
            else stream = f.subscriptionId;
            return;
          }
          if (f.type !== "command") return;
          commands.push(f.command);
          const { action } = f.command;
          const data = action === "session_list" ? { sessions: [row] }
            : action === "session_history_page" ? { sessionId: "s", generation: "g", items: [],
              persistedWatermarkSeq: 0, nextCursorTurn: null, hasWriteGap: false }
            : action === "session_subagents_list" ? { sessionId: "s", generation: "g", subagents: [] }
            : action === "workspace_files_list" ? { sessionId: "s", files: [{ path: "folder/" + "a".repeat(130) + ".ts" }] }
            : action === "session_prompt" ? { sessionId: "s", runId: "run" } : { accepted: true };
          deliver({ type: "command_result", requestId: f.requestId, outcome: { status: "ok", response: { action, data } } });
        },
      },
      prompts(n: number) {
        if (n >= 0) deliver({ type: "watch_update", subscriptionId: watch, revision: ++revision,
          state: { topic: "sessions_summary", snapshot: [{ ...row, isRunning: true, queuedInputs: n }] } });
        if (n === -2) for (let i = 1; i <= 100; i++) deliver({ type: "stream_delta", subscriptionId: stream,
          frame: { streamId: "s", mergeMode: "append", stamp: { generation: "g", eventSeq: i, anchorSeq: 1 },
            delta: { itemKey: "key", kind: "assistant_message", textDelta: "x", isComplete: false, turnIndex: 1 } } });
        return { commands, uploads };
      },
    });
  });
  const probe = (n = -1) => page.evaluate(k => (window as Window & { prompts: (x: number) =>
    { commands: { action: string; payload: { attachmentBlobIds?: string[]; text?: string; blobId?: string } }[];
      uploads: string[] } }).prompts(k), n);
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  await page.goto("http://127.0.0.1:4175");
  await button("管理会话").click();
  await button("Test").click();
  const input = page.getByRole("textbox", { name: "消息正文" });
  await expect(button("跟随")).toBeVisible();
  return { input, button, probe, errors };
}

for (const viewport of [{ width: 1280, height: 800 }, { width: 390, height: 600 }]) {
  test.describe(String(viewport.width), () => {
    test.use({ viewport });
    test.afterEach(async ({ page }) => {
      expect(await page.evaluate(() => [document.documentElement, ...document.querySelectorAll(".dock,.tools")]
        .every(el => el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight))).toBe(true);
    });

    test("VPRM-005 输入、排队和停止", async ({ page }) => {
      const { button, input, probe, errors } = await open(page);
      await button("跟随").click();
      await input.fill("草稿");
      await probe(-2);
      await expect(page.locator("article")).toContainText("x".repeat(100));
      await expect(input).toBeFocused();
      await expect(input).toHaveValue("草稿");
      await input.dispatchEvent("keydown", { key: "Enter", isComposing: true });
      for (const key of ["Shift+Enter", "Control+Enter", "Meta+Enter"]) await input.press(key);
      expect((await probe()).commands.some(c => c.action === "session_prompt")).toBe(false);
      await input.press("Enter");
      await expect(input).toHaveValue("");
      await probe(2);
      await input.fill("排队测试");
      await expect(button("排队")).toBeEnabled();
      await input.press("Control+c");
      await input.press("Enter");
      await expect(input).toHaveValue("");
      await probe(3);
      await input.fill("保留");
      await input.press("Enter");
      await expect(input).toHaveValue("保留");
      await expect(button("排队")).toBeDisabled();
      await input.fill(" ");
      await input.selectText();
      await input.press("Control+c");
      await input.fill("");
      await input.press("Control+c");
      await button("停止").click();
      expect((await probe()).commands.map(c => c.action)).toEqual(["session_list", "session_history_page",
        "session_subagents_list", "session_prompt", "session_prompt", "session_cancel", "session_cancel"]);
      expect(errors).toEqual([]);
    });

    test("VPRM-006 文件、图片与长名称", async ({ page }) => {
      const { button, input, probe, errors } = await open(page);
      await input.fill("@");
      await expect(page.locator(".choices button")).toHaveCount(1);
      await input.press("Escape");
      await expect(page.locator(".choices")).toHaveCount(0);
      await input.fill("");
      await button("引用文件").click();
      await input.press("Enter");
      await expect(page.locator(".chips")).toContainText("folder/");
      await button("发送").click();
      await expect(page.locator(".chips")).toHaveCount(0);
      await page.getByLabel("选择附件").setInputFiles({ name: "<img onerror=x>" + "z".repeat(120) + ".txt",
        mimeType: "text/plain", buffer: Buffer.from("a") });
      await expect(page.locator(".chips")).toContainText("<img");
      await expect(page.locator(".dock img")).toHaveCount(0);
      await expect(button("发送")).toBeInViewport({ ratio: 1 });
      expect(await page.locator(".dock").evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true);
      await page.locator(".chips button").click();
      await input.evaluate(el => {
        const data = new DataTransfer();
        data.items.add(new File(["image"], "paste.png", { type: "image/png" }));
        const event = new Event("paste", { bubbles: true, cancelable: true });
        Object.defineProperty(event, "clipboardData", { value: data });
        el.dispatchEvent(event);
      });
      await expect(page.locator(".chips")).toContainText("paste.png");
      await button("发送").click();
      await expect(page.locator(".chips")).toHaveCount(0);
      const { commands, uploads } = await probe();
      const prompts = commands.filter(c => c.action === "session_prompt");
      expect(prompts).toHaveLength(2);
      expect(prompts[0]?.payload.text).toContain("@folder/");
      expect(prompts[1]?.payload.attachmentBlobIds).toEqual([uploads[1]]);
      expect(prompts[1]?.payload.text?.trim()).toBeTruthy();
      expect(commands.filter(c => c.action === "blob_lease_release").map(c => c.payload.blobId)).toEqual([uploads[0]]);
      expect(errors).toEqual([]);
    });
  });
}
