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

    test("TSREF-004 预算续读、缺口与纯文本分段详情", async ({ page }) => {
      await page.getByTestId("timeline-item-beta-msg-1").click({ button: "right" });
      await page.getByTestId("inspect-raw-beta-msg-1").click();
      const dialog = page.getByTestId("raw-inspector-drawer");
      for (const label of ["来源缺失", "已裁剪", "已精简", "写入缺口"]) {
        await expect(dialog).toContainText(label);
      }
      const detail = page.getByTestId("history-detail").first();
      await detail.getByText("读取详情").click();
      await expect(detail).toContainText("<script>");
      await expect(detail.getByTestId("detail-status")).toHaveAttribute("data-status","available");
      await detail.getByText("加载下一段").click();
      await expect(detail).toContainText("alert(1)</script>");
      await expect(detail.getByTestId("detail-status")).toHaveAttribute("data-status","complete");
      await detail.getByText("上一段").click();
      await expect(detail.getByTestId("detail-window")).toHaveText("<script>");
      await expect(detail.locator("script")).toHaveCount(0);
      await page.getByTestId("raw-inspector-close-btn").click();
      await page.evaluate(() => window.__aurigaMockHost!.lagBetaHistory(false));
      for (const seq of [16, 17, 18, 19]) {
        await expect(page.getByTestId("timeline-item-beta-recovered-" + seq)).toHaveCount(1);
      }
      await bounds(page);
    });

    test("TSREF-004 单独切换缺口标记后不提交也不重订", async ({ page }) => {
      await page.evaluate(() => window.__aurigaMockHost!.lagBetaHistory(true));
      await expect(page.getByText(/历史存在缺口，订阅已暂停/).first()).toBeVisible();
      await expect(page.getByTestId("timeline-item-beta-recovered-19")).toHaveCount(0);
      expect(await page.evaluate(() => window.__aurigaMockHost!.betaSubscribed())).toBe(false);
      await bounds(page);
    });

    test("TSREF-004 主子各三页后暂停并从同一边界恢复", async ({page}) => {
      await select(page,"sess-alpha");
      await page.getByTestId("subagent-toggle-sub-sec-1").click();
      const child = page.getByTestId("subagent-modal-timeline-sub-sec-1");
      await expect(child).toBeVisible();
      await page.evaluate(()=>window.__aurigaMockHost!.lagAlpha());
      const status = () => page.evaluate(()=>window.__aurigaMockHost!.alphaStatus());
      for (const scope of ["main","child"]) {
        await expect.poll(status).toMatchObject({paused:scope,subscribed:false});
        await expect(page.getByText(/正在继续补齐历史/).first()).toBeAttached();
        await expect(page.getByTestId("timeline-item-recover-206")).toHaveCount(0);
        await expect(child).not.toContainText("recovered-207");
        await page.evaluate(()=>window.__aurigaMockHost!.resumeAlpha());
      }
      await expect.poll(status).toMatchObject({subscribed:true,requests:[
        "main-0","main-1","main-2","main-3","main-4","main-5","child-0","child-1","child-2","child-3",
      ]});
      await expect(child).toContainText("recovered-210");
      await expect(page.getByTestId("timeline-item-recover-206")).toHaveCount(1);
      await bounds(page);
    });

    test("TSREF-004 切换至新代后拒收上次迟到的第4页",async ({page})=>{
      await select(page,"sess-alpha");
      await page.getByTestId("subagent-toggle-sub-sec-1").click();
      await page.evaluate(()=>window.__aurigaMockHost!.lagAlpha());
      await expect.poll(()=>page.evaluate(()=>window.__aurigaMockHost!.alphaStatus().paused)).toBe("main");
      await page.keyboard.press("Escape");
      await select(page,"sess-beta");
      await page.evaluate(()=>{
        const host=window.__aurigaMockHost!;
        const sessions=host.getSessionsSummary();
        sessions.find(s=>s.sessionId==="sess-alpha")!.generation="gen-reset";
        host.setSessionsSummary(sessions);
      });
      await select(page,"sess-alpha");
      await expect.poll(()=>page.evaluate(()=>window.__aurigaMockHost!.alphaStatus().subscribed)).toBe(true);
      await page.evaluate(()=>window.__aurigaMockHost!.resumeAlpha());
      await expect(page.getByTestId("timeline-item-recover-206")).toHaveCount(0);
      expect(await page.evaluate(()=>window.__aurigaMockHost!.alphaStatus().requests)).toHaveLength(4);
    });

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
