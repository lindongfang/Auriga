import { expect, test, type Page } from "@playwright/test";

async function candidate(page: Page, changingOptions: false | "change" | "remove" = false) {
  const errors: string[] = [];
  page.on("pageerror", e => errors.push(e.message));
  page.on("console", e => { if (e.type() === "error" || e.text().includes("preview-marker")) errors.push(e.type()); });
  await page.addInitScript((changing: typeof changingOptions) => {
    let finishUpload!: (valid: boolean) => void;
    const uploadResult = new Promise<boolean>(resolve => { finishUpload = resolve; });
    const callbacks = new Map<number, (event: unknown) => void>();
    const events = new Map<string, number>();
    const calls: { action: string; payload: { cursor?: string; harnessId?: string; sessionId?: string } }[] = [];
    const workspacePath = "/project", harnessId = "custom";
    const native = { workspacePath, harnessId, nativeSessionId: "n", title: "Native" };
    const row = { workspacePath, harnessId, sessionId: "a", title: "Active", generation: "g", isRunning: false };
    let registered = false;
    let unknown = false;
    let reads = 0;
    const format = { key: "format", scope: "turn", label: "格式", defaultValue: "plain",
      choices: [{ value: "plain", label: "普通" }, { value: "full", label: "完整" }] };
    const detail = { ...format, key: "detail", label: "细节" };
    Object.assign(window, { failAdopt() { unknown = true; } });
    Object.assign(window, {
      calls, uploadResult, isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(handler: (data: unknown) => void) {
          callbacks.set(callbacks.size + 1, handler);
          return callbacks.size;
        },
        async invoke(cmd: string, args: { event: string; handler: number; frame: { type: string; requestId: string;
          command: typeof calls[number] } }, options?: { headers: Record<string, string> }) {
          if (cmd === "plugin:event|listen") { events.set(args.event, args.handler); return args.handler; }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { nodeId: "L", grantedScope: "local_owner", connected: true,
            acceptedFeatures: [], connectionGeneration: 1 };
          if (cmd === "desktop_remote_nodes_list") return [];
          if (cmd === "desktop_stage_ephemeral_blob") {
            if (!(args instanceof Uint8Array) || args.byteLength !== 1 || args[0] !== "x".charCodeAt(0) ||
                options?.headers["x-auriga-node-id"] !== "L") {
              finishUpload(false);
              throw Error("附件暂存输入不符");
            }
            finishUpload(true);
            return { blobId: options.headers["x-auriga-blob-id"], byteLen: args.byteLength, isEphemeral: true };
          }
          const f = args.frame;
          if (f.type !== "command") return;
          const { action, payload } = f.command;
          calls.push(f.command);
          const { sessionId } = payload;
          if (action === "external_session_prompt" && !changing) registered = true;
          if (action === "harness_config_list") reads++;
          const data = action === "session_list" ? { sessions: registered ?
            [row, { ...row, sessionId: "new", title: "Imported" }] : [row] }
            : action === "harness_config_list" ? { harnesses: [{ enabled: false, harnessId: "hidden" },
              { enabled: true, harnessId, capabilities: { supportsExternalSessions: true, supportsExternalPreview: true,
                ...(changing && { optionDescriptors: reads === 1 ? [format, detail] :
                  [...(changing === "remove" ? [] : [{ ...format, defaultValue: "full" }]),
                    { ...detail, choices: [...detail.choices, { value: "extra", label: "更多" }] }] }) } },
              { enabled: true, harnessId: "other" }] }
            : action === "external_sessions_list" ? payload.cursor ?
              { sessions: [native, { ...native, nativeSessionId: "z", registeredSessionId: "prior", title: "Known" }] }
              : { sessions: [native], nextCursor: "next" }
            : action === "external_session_preview" ? { nativeSessionId: "n", truncated: true,
              items: [{ kind: "user_prompt", text: "@src/external.ts" },
                { kind: "assistant_message", text: "preview-marker<img src=x onerror=alert(1)>" }] }
            : action === "external_session_prompt" ? unknown ? {} : { sessionId: "new", generation: "g", runId: "r", newlyRegistered: true }
            : action === "session_history_page" ? { sessionId, generation: "g", items: [],
              boundarySeq: 1, persistedWatermarkSeq: 1, hasWriteGap: false, nextCursorTurn: null, nextContinuation: null,
              firstTurn: null, lastTurn: null, firstTurnComplete: true, lastTurnComplete: true }
            : action === "session_subagents_list" ? { sessionId, generation: "g", subagents: [] } : { accepted: true };
          const outcome = payload.harnessId === "other" || (changing && action === "external_session_prompt")
            ? { status: "err", category: "capability_unsupported", message: "preview-marker" }
            : { status: "ok", response: { action, data } };
          callbacks.get(events.get("auriga://server-frame")!)!({ payload: { type: "command_result", requestId: f.requestId, outcome } });
        },
      },
    });
  }, changingOptions);
  await page.goto("http://127.0.0.1:4175");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const calls = (name: string) => page.evaluate(action => (window as typeof window & {
    calls: { action: string; payload: { text?: string | null; attachmentBlobIds?: string[] } }[]
  }).calls.filter(c => c.action === action).map(c => c.payload), name);
  const more = button("目录更多 · /project");
  const browse = async (right = false) => {
    await more.click({ button: right ? "right" : "left" });
    await button("浏览 / 导入外部会话…").click();
    await expect(page.getByRole("dialog")).toBeVisible();
  };
  const pick = async () => {
    await button("Native 只读预览").click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(page.getByText("preview-marker<img src=x onerror=alert(1)>")).toBeVisible();
    await expect(page.getByText("@src/external.ts")).toBeVisible();
    await expect(button("定位工作区文件 @src/external.ts")).toHaveCount(0);
    await expect(page.getByText(/内容已截断/)).toBeVisible();
    await page.keyboard.press("Control+k");
    await expect(page.getByLabel("搜索命令")).toHaveCount(0);
    await expect(button("启动代码审查")).toHaveCount(0);
    await expect(button("派生会话")).toHaveCount(0);
    expect(await calls("session_fork")).toHaveLength(0);
    expect(await calls("session_review")).toHaveLength(0);
    await expect(page.locator("img")).toHaveCount(0);
    expect(await calls("external_session_prompt")).toHaveLength(0);
  };
  const attach = async (name: string) => {
    await page.getByLabel("选择接管附件").setInputFiles({ name, mimeType: "text/plain", buffer: Buffer.from("x") });
    // 文件选择返回时 WebKit 可能仍在读文件。先核实本例唯一的暂存调用，再查可见回执。
    expect(await page.evaluate(() => (window as typeof window & { uploadResult: Promise<boolean> }).uploadResult)).toBe(true);
    await expect(button(name + " · 移除")).toBeVisible();
  };
  return { more, browse, pick, button, calls, errors, attach };
}

for (const width of [1280, 390]) test.describe(String(width), () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });
  test("VEXT-001 懒加载、分页、降级和还焦", async ({ page }) => {
    const { button, browse, calls, more, errors } = await candidate(page);
    await expect(button("刷新列表")).toHaveCount(0);
    await button("切换节点").click();
    await page.keyboard.press("Escape");
    await more.click();
    await page.keyboard.press("Escape");
    await expect(more).toBeFocused();
    expect(await calls("external_sessions_list")).toHaveLength(0);
    await browse(true);
    await button("加载更多").click();
    await expect(page.getByText("已登记 · prior")).toBeVisible();
    await expect(button("Native 只读预览")).toHaveCount(1);
    await expect(page.getByText("Known")).toHaveCount(0);
    await button("other").click();
    await expect(page.getByText(/暂不支持浏览/)).toBeVisible();
    await expect(page.getByText(/列举未声明/)).toBeVisible();
    await button("custom").click();
    await expect(button("加载更多")).toBeVisible();
    expect(await calls("external_sessions_list")).toEqual(["custom", "custom", "other", "custom"].map((harnessId, i) =>
      ({ workspacePath: "/project", harnessId, cursor: i === 1 ? "next" : null })));
    await page.keyboard.press("Escape");
    await expect(more).toBeFocused();
    expect(errors).toEqual([]);
  });

  test("VEXT-002 预览退出清理附件", async ({ page }) => {
    const { browse, pick, more, attach, calls, errors } = await candidate(page);
    await browse();
    await pick();
    await attach("draft.txt");
    await expect(page.getByText(/请补充消息正文/)).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(more).toBeFocused();
    expect(await calls("blob_lease_release")).toHaveLength(1);
    expect(await calls("session_create")).toHaveLength(0);
    expect(errors).toEqual([]);
  });

  test("VEXT-003 未确认接管再次打开要先核对", async ({ page }) => {
    const { button, browse, pick, calls, errors } = await candidate(page);
    await browse();
    await pick();
    await page.evaluate(() => (window as typeof window & { failAdopt(): void }).failAdopt());
    await button("登记并接管").click();
    await expect(button("已核对会话列表")).toBeVisible();
    await button("返回列表").click();
    await browse();
    await button("Native 只读预览").click();
    await expect(button("已核对会话列表")).toBeVisible();
    await expect(button("登记并接管")).toBeDisabled();
    await button("已核对会话列表").click();
    await expect(button("登记并接管")).toBeEnabled();
    expect(await calls("external_session_prompt")).toHaveLength(1);
    expect(errors).toEqual([]);
  });

  for (const change of ["change", "remove"] as const) test(change === "remove"
    ? "IVW-012/VEXT-003 撤销声明后保留原名称，折叠与部分重选后仍逐项提示"
    : "IVW-012/017 逐键重选后才能接管，拒绝后旧附件仅供核对", async ({ page }) => {
    const { button, browse, pick, attach, calls, errors } = await candidate(page, change);
    await browse();
    await pick();
    const text = page.getByLabel("接管消息正文");
    await text.fill("  continue  ");
    await attach("draft.txt");
    await page.locator("summary").filter({ hasText: "单轮选项" }).click();
    const full = (label: string) => page.getByRole("group", { name: "单轮选项 · " + label })
      .getByRole("button", { name: "完整", exact: true });
    await full("格式").click();
    await full("细节").click();
    const summary = page.locator("summary").filter({ hasText: "单轮选项" });
    const send = button("发送并接管");
    if (change === "remove") await summary.click();
    await send.click();
    const alert = page.getByRole("alert");
    const checkNames = async (remaining: string[], resolved: string[] = []) => {
      await expect(alert).toBeVisible();
      const shown = await alert.innerText();
      const accessible = await alert.ariaSnapshot();
      for (const feedback of [shown, accessible]) {
        for (const label of remaining) expect(feedback).toContain(label);
        for (const label of resolved) expect(feedback).not.toContain(label);
        expect(feedback).not.toMatch(/format|detail|full|plain|完整|普通|preview-marker/);
      }
      expect(await alert.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true);
      await expect(send).toBeDisabled();
      await expect(text).toHaveValue("  continue  ");
      await expect(button("draft.txt · 移除")).toBeVisible();
      expect(await calls("harness_config_list")).toHaveLength(2);
      expect(await calls("external_session_prompt")).toEqual([]);
      expect(await calls("blob_lease_release")).toEqual([]);
    };
    await checkNames(["格式", "细节"]);
    if (change === "remove") await summary.click();
    await expect(summary).toBeInViewport({ ratio: 0.95 });
    await expect(button("移除失效选项")).toBeInViewport({ ratio: 0.95 });
    if (change === "remove") {
      await expect(full("格式")).toHaveCount(0);
      await full("细节").click();
      await checkNames(["格式"], ["细节"]);
      await expect(summary).toBeInViewport({ ratio: 0.95 });
      await summary.click();
      await expect(button("移除失效选项")).toBeHidden();
      await summary.click();
      await expect(button("移除失效选项")).toBeInViewport({ ratio: 0.95 });
      await button("移除失效选项").click();
      await expect(alert).toHaveCount(0);
      await expect(send).toBeEnabled();
      await expect(full("细节")).toHaveAttribute("aria-pressed", "true");
      expect(await calls("external_session_prompt")).toEqual([]);
      expect(await calls("blob_lease_release")).toEqual([]);
      expect(errors).toEqual([]);
      return;
    }
    await expect(button("移除失效选项")).toBeVisible();
    await expect(full("格式")).toHaveAttribute("aria-pressed", "false");
    await full("格式").click();
    await expect(full("格式")).toHaveAttribute("aria-pressed", "true");
    await expect(full("细节")).toHaveAttribute("aria-pressed", "false");
    await checkNames(["细节"], ["格式"]);
    await full("细节").click();
    await expect(button("移除失效选项")).toHaveCount(0);
    await expect(alert).toHaveCount(0);
    await send.click();
    await expect(page.getByRole("alert")).toContainText("拒绝接管");
    await expect(text).toHaveValue("  continue  ");
    await expect(send).toBeDisabled();
    await expect(full("细节")).toHaveAttribute("aria-pressed", "true");
    expect(await calls("harness_config_list")).toHaveLength(3);
    expect(await calls("external_session_prompt")).toEqual([expect.objectContaining({
      text: "  continue  ", attachmentBlobIds: [expect.any(String)], turnOptions: { detail: "full" },
    })]);
    await button("需重新选择 · draft.txt · 移除").click();
    await expect(send).toBeEnabled();
    await button("返回列表").click();
    expect(await calls("blob_lease_release")).toEqual([]);
    expect(await calls("external_session_prompt")).toHaveLength(1);
    expect(errors).toEqual([]);
  });

  for (const send of [false, true]) test("VEXT-003 正文与跟随 " + send, async ({ page }) => {
    const { button, browse, pick, attach, calls, errors } = await candidate(page);
    await browse();
    await pick();
    if (send) {
      await attach("doc.txt");
      await expect(button("登记并接管")).toBeDisabled();
      await page.getByLabel("接管消息正文").fill("   ");
      await expect(button("发送并接管")).toBeDisabled();
      await page.getByLabel("接管消息正文").fill("continue");
    }
    await button(send ? "发送并接管" : "登记并接管").click();
    await expect(page.locator(".chat-resume-hint")).toBeVisible();
    const result = await calls("external_session_prompt");
    expect(result).toHaveLength(1);
    expect(await calls("harness_config_list")).toHaveLength(1);
    expect(result[0]?.text).toBe(send ? "continue" : null);
    expect(result[0]?.attachmentBlobIds).toHaveLength(send ? 1 : 0);
    expect(result[0]).not.toHaveProperty("effort");
    expect(await calls("blob_lease_release")).toHaveLength(0);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    expect(errors).toEqual([]);
  });
});
