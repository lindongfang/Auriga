import { expect, test, type Page } from "@playwright/test";

async function sidebar(page: Page) {
  if (!(await page.getByTestId("aw-left-sidebar").isVisible())) {
    await page.getByTestId("aw-toggle-sidebar-btn").click();
  }
  await expect(page.getByTestId("aw-left-sidebar")).toBeVisible();
}

async function closeDrawer(page: Page) {
  if (page.viewportSize()?.width === 390 && await page.getByTestId("aw-left-sidebar").isVisible()) {
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("aw-left-sidebar")).toHaveCount(0);
  }
}

async function select(page: Page, id: string) {
  await sidebar(page);
  await page.getByTestId("sidebar-session-select-" + id).click();
  await closeDrawer(page);
}

async function counts(page: Page) {
  return page.evaluate(() => {
    const host = window.__aurigaMockHost!;
    const calls = host.getCommandCalls();
    return [
      calls.filter(c => c.action === "session_prompt").length,
      calls.filter(c => c.action === "session_create").length,
      host.getSpawnedProcessCount(),
    ];
  });
}

async function bounds(page: Page) {
  expect(await page.evaluate(() => [
    document.documentElement,
    ...document.querySelectorAll(".awc-surface, .awc-inline-error-text, .aw-modal-body"),
  ].filter(el => el.scrollWidth > el.clientWidth)
    .map(el => [el.className, el.scrollWidth, el.clientWidth]))).toEqual([]);
}

test("PROT-061 delayed mutations, reconnect snapshot and uncertain result", async ({ page }) => {
  await page.goto("/?multinode=1");
  await select(page, "sess-alpha");
  const title = page.getByTestId("conv-session-title");
  const waiting = () => page.evaluate(() => window.__aurigaMockHost!.hasHeldReply());
  const release = () => page.evaluate(() => window.__aurigaMockHost!.releaseReply());
  const rename = async (value: string) => {
    await page.getByTestId("sidebar-session-menu-sess-beta").click();
    await page.getByTestId("context-menu-rename").click();
    await page.getByTestId("rename-session-input").fill(value);
    await page.getByTestId("rename-session-submit").click();
  };
  const push = (value: string) => page.evaluate(next => {
    const host = window.__aurigaMockHost!;
    host.setSessionsSummary(host.getSessionsSummary().map(s =>
      s.sessionId === "sess-beta" ? { ...s, title: next } : s));
    host.setSessionIdleWarning("sess-beta", { idleSecs: 605, triggeredAtMs: Date.now() });
  }, value);
  await page.evaluate(() => window.__aurigaMockHost!.holdNextReply("session_config_update"));
  await page.getByTestId("composer-model-trigger").click();
  await page.getByTestId("composer-model-option-o3").click();
  await expect.poll(waiting).toBe(true);
  await page.evaluate(() => {
    const host = window.__aurigaMockHost!;
    host.setSessionsSummary(host.getSessionsSummary().map(s =>
      s.sessionId === "sess-alpha" ? { ...s, model: "gpt-5-codex" } : s));
  });
  await release();
  await expect(page.getByTestId("composer-model-trigger")).toContainText("gpt-5-codex");
  await select(page, "sess-beta");
  await push("甲");
  await page.evaluate(() => window.__aurigaMockHost!.holdNextReply("session_rename"));
  await rename("乙");
  await expect.poll(waiting).toBe(true);
  await push("丙");
  await release();
  await expect(page.getByTestId("modal-rename-session")).toHaveCount(0);
  await expect(title).toContainText("丙");
  await expect(page.getByTestId("turn-idle-warning-bar")).toBeVisible();
  await page.evaluate(() => window.__aurigaMockHost!.rejectNextRename());
  await rename("未知");
  await expect(page.getByText(/原操作结果不可用/).first()).toBeVisible();
  await page.keyboard.press("Escape");
  await page.evaluate(() => {
    const host = window.__aurigaMockHost!;
    host.holdNextReply("session_list");
    host.triggerHostDisconnect("offline");
  });
  await page.getByTestId("composer-reconnect-btn").click();
  await expect.poll(waiting).toBe(true);
  await push("重连后的订阅");
  await release();
  await expect(title).toContainText("重连后的订阅");
  await select(page, "sess-gpu-1");
  await expect(title).toContainText("远端多节点训练会话");
  await select(page, "sess-beta");
  await expect(title).toContainText("重连后的订阅");
  await expect(page.getByTestId("turn-idle-warning-bar")).toBeVisible();
  expect(await page.evaluate(() => window.__aurigaMockHost!.getCommandCalls()
    .filter(c => c.action === "session_rename").length)).toBe(2);

  // 服务端已提交，确认尚未到达时连接中断。
  await page.evaluate(() => window.__aurigaMockHost!.holdNextReply("session_rename"));
  await rename("断线前已提交");
  await expect.poll(waiting).toBe(true);
  await page.evaluate(() => window.__aurigaMockHost!.triggerHostDisconnect("lost reply"));
  await page.keyboard.press("Escape");
  await release();
  await page.keyboard.press("Escape");
  await page.getByTestId("composer-reconnect-btn").click();
  await expect(page.getByTestId("composer-reconnect-btn")).toHaveCount(0);
  await expect(title).toContainText("断线前已提交");
  expect(await page.evaluate(() => window.__aurigaMockHost!.getCommandCalls()
    .filter(c => c.action === "session_rename").length)).toBe(3);
});

test("PROT-061 archived rows survive active-only watches before and after reconnect", async ({ page }) => {
  await page.goto("/?multinode=1");
  await select(page, "sess-beta");
  const archived = page.getByTestId("sidebar-session-sess-archived");
  const watch = (title: string) => page.evaluate(value => {
    const host = window.__aurigaMockHost!;
    host.setSessionsSummary(host.getSessionsSummary().map(s =>
      s.sessionId === "sess-beta" ? { ...s, title: value } : s));
  }, title);
  const hold = () => page.evaluate(() => window.__aurigaMockHost!.holdNextReply("session_list"));
  const releaseAfterWatch = async (title: string) => {
    await expect.poll(() => page.evaluate(() => window.__aurigaMockHost!.hasHeldReply())).toBe(true);
    await watch(title);
    await page.evaluate(() => window.__aurigaMockHost!.releaseReply());
    await page.getByTestId("activity-bar-mode-hierarchy").click();
    await expect(page.getByTestId("sidebar-session-sess-beta")).toContainText(title);
    await page.getByTestId("activity-bar-mode-archived").click();
    await expect(archived).toBeVisible();
  };
  await hold();
  await page.getByTestId("activity-bar-mode-archived").click();
  await releaseAfterWatch("查询期间");
  await page.getByTestId("activity-bar-mode-hierarchy").click();
  await select(page, "sess-beta");
  await hold();
  await page.evaluate(() => window.__aurigaMockHost!.triggerHostDisconnect("offline"));
  await page.getByTestId("composer-reconnect-btn").click();
  await page.getByTestId("activity-bar-mode-archived").click();
  await releaseAfterWatch("重连期间");
  await watch("查询完成后");
  await page.getByTestId("activity-bar-mode-hierarchy").click();
  await expect(page.getByTestId("sidebar-session-sess-beta")).toContainText("查询完成后");
  await page.getByTestId("activity-bar-mode-archived").click();
  await expect(archived).toBeVisible();
});

for (const width of [1280, 390]) {
  test.describe("recovery " + width, () => {
    test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });
    let errors: string[];
    test.beforeEach(async ({ page }) => {
      errors = [];
      page.on("pageerror", err => errors.push(err.message));
      page.on("console", msg => { if (msg.type() === "error") errors.push(msg.text()); });
      await page.goto("/?multinode=1");
      await expect(page.getByTestId("composer-input")).toBeVisible();
      await select(page, "sess-beta");
    });
    test.afterEach(() => expect(errors).toEqual([]));

    test("WKBN-053 direct failure, manual create and retry", async ({ page }) => {
      const input = page.getByTestId("composer-input");
      const error = page.getByTestId("composer-inline-error");
      await sidebar(page);
      await page.getByTestId("sidebar-header-new-session").click();
      await expect(page.getByTestId("new-session-recovery")).toContainText("空闲回收");
      await bounds(page);
      await page.getByTestId("new-session-cancel").click();
      await closeDrawer(page);
      for (const value of [true, false, null, true]) {
        await page.evaluate(flag => {
          const host = window.__aurigaMockHost!;
          const sessions = host.getSessionsSummary();
          const caps = sessions.find(s => s.sessionId === "sess-beta")!.capabilities;
          if (flag === null) Reflect.deleteProperty(caps, "supportsNativeResume");
          else caps.supportsNativeResume = flag;
          host.setSessionsSummary(sessions);
        }, value);
        await expect(page.getByTestId("session-recovery")).toContainText(value ? "支持原生恢复" : "未知");
      }
      expect(await counts(page)).toEqual([0, 0, 0]);
      await page.evaluate(() => window.__aurigaMockHost!.failNextPrompt({
        category: "capability_unsupported",
        message: "当前工具不支持会话恢复，原会话已结束。请新建会话继续使用，历史记录仍可查看。",
      }));
      await input.fill("old draft");
      await input.press("Enter");
      await expect(error).toContainText("请新建会话");
      await expect(input).toHaveValue("old draft");
      await expect(page.getByTestId("timeline-view")).toBeVisible();
      expect(await counts(page)).toEqual([1, 0, 0]);
      await sidebar(page);
      await page.getByTestId("sidebar-header-new-session").click();
      await page.getByTestId("new-session-dir-input").fill("D:/Workspace/Auriga");
      await page.getByTestId("new-session-submit").click();
      await expect(page.getByTestId("modal-new-session")).toHaveCount(0);
      await closeDrawer(page);
      await expect(input).toHaveValue("");
      await expect(error).toHaveCount(0);
      expect(await counts(page)).toEqual([1, 1, 1]);
      await select(page, "sess-beta");
      await expect(input).toHaveValue("old draft");
      await expect(error).toContainText("请新建会话");
      await select(page, "sess-alpha");
      await expect(error).toHaveCount(0);
      await select(page, "sess-created-2");
      await page.evaluate(() => {
        const host = window.__aurigaMockHost!;
        const list = host.getSessionsSummary();
        const created = list.find(s => s.sessionId === "sess-created-2")!;
        const other = list.find(s => s.sessionId === "sess-alpha")!;
        other.harnessId = created.harnessId;
        other.capabilities.supportsNativeResume = true;
        Reflect.deleteProperty(created, "capabilities");
        host.setSessionsSummary(list);
      });
      await expect(page.getByTestId("session-recovery")).toContainText("未知");
      await input.fill("try again");
      await expect(input).toBeFocused();
      await page.evaluate(() => window.__aurigaMockHost!.failNextPrompt({
        category: "internal_unavailable", message: "稍后重试<img src=x>" + "a".repeat(480),
      }));
      await input.press("Enter");
      await expect(error).toContainText("稍后重试<img");
      await expect(error.locator("img")).toHaveCount(0);
      await bounds(page);
      expect(await counts(page)).toEqual([2, 1, 1]);
      await input.press("Enter");
      await expect(input).toHaveValue("");
      await expect(error).toHaveCount(0);
      expect(await counts(page)).toEqual([3, 1, 2]);
      await expect(page.getByTestId("session-recovery")).toContainText("未知");
      await sidebar(page);
      await page.getByTestId("activity-bar-mode-archived").click();
      await page.getByTestId("sidebar-session-select-sess-archived").click();
      await closeDrawer(page);
      await expect(input).toBeDisabled();
      await expect(page.getByTestId("session-recovery")).toBeVisible();
      expect(await counts(page)).toEqual([3, 1, 2]);
    });

    if (width === 1280) {
      test("WKBN-052 delayed success prevents review edits and retains the question", async ({ page }) => {
        const input = page.getByTestId("composer-input");
        await page.getByTestId("composer-file-input").setInputFiles({
          name: "draft.txt", mimeType: "text/plain", buffer: Buffer.from("fixture"),
        });
        const chips = page.locator('[data-testid^="composer-attachment-chip-"]');
        await expect(chips).toHaveCount(1);
        await page.evaluate(() => window.__aurigaMockHost!.holdNextPromptSuccess());
        await input.fill("submitted");
        await input.press("Enter");
        await expect(input).toBeDisabled();
        await expect(page.getByTestId("inspector-file-at-src/app.ts")).toBeDisabled();
        await page.getByTestId("inspector-file-open-src/app.ts").click();
        await expect(page.getByTestId("code-modal-attach-file-btn")).toBeDisabled();
        await page.getByTestId("source-line-btn-1").click();
        await expect(page.getByTestId("code-selection-attach-btn")).toBeDisabled();
        await page.getByTestId("code-selection-ask-toggle-btn").click();
        const question = page.getByTestId("code-selection-ask-input");
        await question.fill("follow up");
        const submit = page.getByTestId("code-selection-ask-submit-btn");
        await expect(submit).toBeDisabled();
        await page.evaluate(() => window.__aurigaMockHost!.releasePrompt());
        await expect(input).toHaveValue("");
        await expect(chips).toHaveCount(0);
        await expect(question).toHaveValue("follow up");
        await submit.click();
        await expect(input).toHaveValue("follow up");
        expect(await counts(page)).toEqual([1, 0, 1]);
      });
    }

    test("WKBN-054 same ID on two nodes and transient remote disconnect", async ({ page }) => {
      const input = page.getByTestId("composer-input");
      await page.evaluate(() => {
        const host = window.__aurigaMockHost!;
        const list = host.getSessionsSummary();
        const beta = list.find(s => s.sessionId === "sess-beta")!;
        host.setSessionsSummary([...list, { ...beta, sessionId: "sess-gpu-1", title: "Local twin" }]);
      });
      async function twin(node: string) {
        await sidebar(page);
        await page.getByTestId("sidebar-node-" + node).getByTestId("sidebar-session-select-sess-gpu-1").click();
        await closeDrawer(page);
      }
      await twin("auriga-preview");
      await input.fill("local");
      await twin("remote-gpu-1");
      await expect(input).toHaveValue("");
      await input.fill("remote");
      await page.evaluate(() => window.__aurigaMockHost!.injectRemoteNodeState({
        nodeId: "remote-gpu-1", status: "disconnected",
      }));
      await expect(input).toBeDisabled();
      await page.evaluate(() => window.__aurigaMockHost!.injectRemoteNodeState({
        nodeId: "remote-gpu-1", status: "connected",
      }));
      await expect(input).toBeEnabled();
      await expect(input).toHaveValue("remote");
      await twin("auriga-preview");
      await expect(input).toHaveValue("local");
      expect(await counts(page)).toEqual([0, 0, 0]);
    });

    test("WKBN-054 pending, switching, reconnect and read-only preview", async ({ page }) => {
      const input = page.getByTestId("composer-input");
      await page.evaluate(() => window.__aurigaMockHost!.failNextPrompt({
        category: "internal_unavailable", message: "obsolete", hold: true,
      }));
      await page.getByTestId("composer-file-input").setInputFiles({
        name: "draft.txt", mimeType: "text/plain", buffer: Buffer.from("fixture"),
      });
      const remove = page.locator('[data-testid^="composer-attachment-remove-"]');
      await expect(remove).toHaveCount(1);
      await input.fill("pending");
      await input.press("Enter");
      await expect(input).toBeDisabled();
      await expect(remove).toHaveCount(0);
      await select(page, "sess-alpha");
      await input.fill("different");
      await select(page, "sess-beta");
      await expect(input).toBeDisabled();
      await page.evaluate(() => {
        const host = window.__aurigaMockHost!;
        host.setNextReconnectOutcome({ ok: false, message: "test" });
        host.triggerHostDisconnect("offline");
      });
      const reconnect = page.getByTestId("composer-reconnect-btn");
      await expect(input).toBeDisabled();
      await reconnect.click();
      await expect.poll(() => page.evaluate(() => window.__aurigaMockHost!.getReconnectHostCalls())).toBe(1);
      await page.evaluate(() => window.__aurigaMockHost!.setNextReconnectOutcome({ ok: true }));
      const subscriptions = () => page.evaluate(() =>
        ["watch:host_status", "watch:sessions_summary", "cursor_stream:sess-beta"].map(topic =>
          window.__aurigaMockHost!.getFrameTrace().filter(entry => entry === "subscribe:" + topic).length));
      const before = await subscriptions();
      await reconnect.click();
      await expect(reconnect).toHaveCount(0);
      await expect.poll(subscriptions).toEqual(before.map(n => n + 1));
      await expect(input).toHaveValue("pending");
      await expect(page.getByTestId("composer-inline-error")).toContainText("核对历史");
      await input.fill("edited");
      await page.evaluate(() => window.__aurigaMockHost!.releasePrompt());
      await select(page, "sess-alpha");
      await expect(input).toHaveValue("different");
      await select(page, "sess-beta");
      await expect(input).toHaveValue("edited");
      await expect(page.getByTestId("composer-inline-error")).toHaveText(
        "发送结果尚未确认，请先核对历史再决定是否重试。",
      );
      await bounds(page);
      await sidebar(page);
      await page.getByTestId("sidebar-dir-menu-auriga-preview::D:/Workspace/Auriga").click();
      await page.getByTestId("dir-context-menu-browse-external").click();
      await page.getByTestId("dir-external-item-ext-nat-xss").click();
      await expect(page.getByTestId("external-preview-canvas")).toBeVisible();
      await expect(page.getByTestId("session-recovery")).toHaveCount(0);
      await expect(page.getByTestId("composer-inline-error")).toHaveCount(0);
      await select(page, "sess-beta");
      expect(await counts(page)).toEqual([1, 0, 0]);
      await expect(remove).toHaveCount(1);
      await sidebar(page);
      await page.getByTestId("sidebar-session-menu-sess-beta").click();
      await page.getByTestId("context-menu-delete-hard").click();
      await page.getByTestId("archive-delete-confirm-btn").click();
      await expect(page.getByTestId("modal-archive-delete-session")).toHaveCount(0);
      await expect.poll(() => page.evaluate(() =>
        window.__aurigaMockHost!.getReleasedBlobIds().length)).toBe(1);
    });
  });
}

test("PROT-062 fresh request ids across workbench launches", async ({ page }) => {
  const ids = new Set(["wb-1"]);
  for (const fallback of [false, true]) {
    if (fallback) await page.addInitScript(() =>
      Object.defineProperty(crypto, "randomUUID", { value: undefined }));
    for (let launch = 0; launch < 2; launch++) {
      await page.goto("/?multinode=1");
      await select(page, "sess-beta");
      await page.getByTestId("sidebar-header-new-session").click();
      await page.getByTestId("new-session-dir-input").fill("D:/Workspace/Auriga");
      await page.getByTestId("new-session-title-input").fill(fallback ? "另一配置" : "相同配置");
      await page.getByTestId("new-session-submit").click();
      await expect(page.getByTestId("modal-new-session")).toHaveCount(0);
      const calls = await page.evaluate(() => window.__aurigaMockHost!.getCommandCalls());
      expect(calls.filter(c => c.action === "session_create")).toHaveLength(1);
      for (const call of calls) {
        expect(ids.has(call.requestId)).toBe(false);
        ids.add(call.requestId);
      }
    }
  }
});

test("PROT-062 lost creation response is never resent after reconnect or identity change", async ({ page }) => {
  await page.goto("/?multinode=1");
  await select(page, "sess-beta");
  const creates = () => page.evaluate(() =>
    window.__aurigaMockHost!.getCommandCalls().filter(c => c.action === "session_create").length);
  await page.evaluate(() => window.__aurigaMockHost!.holdNextReply("session_create"));
  await page.getByTestId("sidebar-header-new-session").click();
  await page.getByTestId("new-session-dir-input").fill("D:/Workspace/Auriga");
  await page.getByTestId("new-session-title-input").fill("已提交未确认");
  await page.getByTestId("new-session-submit").click();
  await expect.poll(() => page.evaluate(() => window.__aurigaMockHost!.hasHeldReply())).toBe(true);
  await page.evaluate(() => window.__aurigaMockHost!.triggerHostDisconnect("offline"));
  await expect(page.getByTestId("new-session-error")).toContainText("核实");
  await page.getByTestId("new-session-cancel").click();
  await page.getByTestId("composer-reconnect-btn").click();
  await expect(page.getByTestId("composer-reconnect-btn")).toHaveCount(0);
  await select(page, "sess-gpu-1");
  await select(page, "sess-beta");
  expect(await creates()).toBe(1);
  expect(await page.evaluate(() => window.__aurigaMockHost!.getSessionsSummary()
    .filter(s => s.title === "已提交未确认").length)).toBe(1);
  await page.goto("/?scope=remote_client");
  await select(page, "sess-beta");
  expect(await creates()).toBe(0);
});

test("IID-003 live code review uses fresh command ids across launches", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  const seen = new Set<string>();
  for (const fallback of [false, true]) {
    if (fallback) await page.addInitScript(() =>
      Object.defineProperty(crypto, "randomUUID", { value: undefined }));
    for (let launch = 0; launch < 2; launch++) {
      await page.goto("/");
      await page.getByTestId("inspector-file-open-src/app.ts").click();
      await expect(page.getByTestId("code-modal-scroll-viewport")).toContainText("appVersion = 2");
      const calls = await page.evaluate(() => window.__aurigaMockHost!.getCommandCalls());
      expect(calls.some(c => c.action === "workspace_files_list")).toBe(true);
      expect(calls.find(c => c.action === "workspace_read_file")?.payload).toMatchObject({
        sessionId: "sess-alpha", path: "src/app.ts", includeBase: true,
      });
      for (const { requestId } of calls) {
        expect(seen.has(requestId)).toBe(false);
        seen.add(requestId);
      }
    }
  }
});
