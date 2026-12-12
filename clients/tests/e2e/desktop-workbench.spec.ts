import { expect, test, type Page } from "@playwright/test";

async function openExternalSessionsModal(page: Page, dirKey: string) {
  await page.getByTestId(`sidebar-dir-menu-${dirKey}`).click();
  await expect(page.getByTestId("directory-context-menu")).toBeVisible();
  await page.getByTestId("dir-context-menu-browse-external").click();
  await expect(page.getByTestId("modal-external-sessions")).toBeVisible();
  await expect(page.getByTestId("modal-external-sessions")).not.toContainText("单驱动查询");
}

function attachErrorGuards(page: Page) {
  const consoleErrors: string[] = [];
  const pageErrors: string[] = [];
  page.on("console", (msg) => {
    if (msg.type() === "error") {
      consoleErrors.push(msg.text());
    }
  });
  page.on("pageerror", (err) => {
    pageErrors.push(err.message);
  });
  return {
    assertZeroErrors() {
      expect(consoleErrors).toEqual([]);
      expect(pageErrors).toEqual([]);
    },
  };
}

function encodeBase64Url(json: unknown): string {
  return Buffer.from(JSON.stringify(json), "utf8").toString("base64url");
}

function makePairingCode(overrides?: Partial<Record<string, unknown>>): string {
  return `auriga-pair:v1:${encodeBase64Url({
    v: 1,
    nodeId: "remote-edge-99",
    url: "https://10.9.0.22:48443",
    spkiSha256: "abcdef0123456789".repeat(4),
    pairingToken: "mock_tok_secret_e2e",
    expiresAtMs: Date.now() + 300_000,
    ...overrides,
  })}`;
}

async function installMockBlobRoutes(page: Page, trace?: { urls: string[]; ranges: string[] }) {
  const sampleMedium = Buffer.from(
    `${"// 中文多字节边界测试🚀 line\n".repeat(12)}export const aurigaBlobTarget = true;\nexport const aurigaBlobTargetAgain = "medium blob payload";\n`,
    "utf8",
  );

  await page.route("**/__mock_blobs/*", async (route) => {
    const reqUrl = route.request().url();
    const rangeHeader = route.request().headers()["range"] ?? "";
    trace?.urls.push(reqUrl);
    trace?.ranges.push(rangeHeader);

    const payloadBuf = reqUrl.includes("blob-ws-medium-cur")
      ? sampleMedium
      : Buffer.from(
          "// Auriga mock blob content 中文多字节 🚀\nexport const aurigaBlobFallback = 1;\n",
          "utf8",
        );

    const match = /^bytes=(\d+)-(\d+)$/.exec(rangeHeader);
    if (match) {
      const start = Number.parseInt(match[1] ?? "0", 10);
      const requestedEnd = Number.parseInt(match[2] ?? String(payloadBuf.byteLength - 1), 10);
      // 当命中 medium blob 且从 0 开始时刻意返回短 chunk，触发客户端连续多片 Range 拼接，实测 UTF-8 跨片完整。
      const sliceLimit = reqUrl.includes("blob-ws-medium-cur") && start === 0 ? 41 : requestedEnd - start + 1;
      const end = Math.min(start + sliceLimit - 1, requestedEnd, payloadBuf.byteLength - 1);
      const slice = payloadBuf.subarray(start, end + 1);
      await route.fulfill({
        status: 206,
        headers: {
          "Content-Type": "text/plain; charset=utf-8",
          "Content-Range": `bytes ${start}-${end}/${payloadBuf.byteLength}`,
          "Cache-Control": "no-store",
          "X-Content-Type-Options": "nosniff",
        },
        body: slice,
      });
      return;
    }

    await route.fulfill({
      status: 200,
      headers: {
        "Content-Type": "text/plain; charset=utf-8",
        "Cache-Control": "no-store",
        "X-Content-Type-Options": "nosniff",
      },
      body: payloadBuf,
    });
  });
}

async function assertShellBoundsAndInvariants(page: Page, expectShell = true) {
  await expect(page.locator("select")).toHaveCount(0);
  const metrics = await page.evaluate((checkShell) => {
    const doc = document.documentElement;
    const shell = document.querySelector('[data-testid="workbench-shell"]');
    const scrollRegions = Array.from(document.querySelectorAll(".scroll-region"))
      .filter((el) => el.getAttribute("data-testid") !== "sidebar-status-filters")
      .map((el) => ({
        testId: el.getAttribute("data-testid") ?? el.className,
        scrollW: el.scrollWidth,
        clientW: el.clientWidth,
      }));
    const backdrops = Array.from(
      document.querySelectorAll(
        ".aw-modal-backdrop, .aw-cmd-backdrop, .aw-settings-backdrop, .raw-inspector-backdrop, .kobalte-dialog-overlay",
      ),
    ).map((el) => {
      const cs = getComputedStyle(el);
      const webkitFilter =
        cs.getPropertyValue("-webkit-backdrop-filter") ||
        (cs as CSSStyleDeclaration & { backdropFilter?: string }).backdropFilter ||
        "none";
      return `${cs.backdropFilter}|${webkitFilter}`;
    });
    return {
      hasShell: Boolean(shell),
      checkShell,
      docScrollW: doc.scrollWidth,
      docClientW: doc.clientWidth,
      docScrollH: doc.scrollHeight,
      docClientH: doc.clientHeight,
      shellScrollW: shell ? shell.scrollWidth : 0,
      shellClientW: shell ? shell.clientWidth : 0,
      shellScrollH: shell ? shell.scrollHeight : 0,
      shellClientH: shell ? shell.clientHeight : 0,
      scrollRegions,
      backdrops,
    };
  }, expectShell);

  expect(metrics.docScrollW).toBeLessThanOrEqual(metrics.docClientW);
  expect(metrics.docScrollH).toBeLessThanOrEqual(metrics.docClientH);
  if (expectShell && metrics.hasShell) {
    expect(metrics.shellScrollW).toBeLessThanOrEqual(metrics.shellClientW);
    expect(metrics.shellScrollH).toBeLessThanOrEqual(metrics.shellClientH);
  }
  for (const sr of metrics.scrollRegions) {
    expect(sr.scrollW, `${sr.testId} 横向溢出`).toBeLessThanOrEqual(sr.clientW);
  }
  for (const bd of metrics.backdrops) {
    expect(bd).not.toContain("blur(");
  }
}

test.describe("I-01 (WKBN-038/WKBN-039): 正式三栏 IDE 根入口全栈装配双内核验收", () => {
  test("Scenario 1: 默认 obsidian 主题、精简顶栏、CloseGuard、断连重连、RawInspector 与 RemoteNotifier 分流", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await installMockBlobRoutes(page);
    await page.setViewportSize({ width: 1280, height: 800 });

    // 1.1 默认 / 启动：theme="obsidian"、精简顶栏、零旧面板或烟雾按钮污染
    await page.goto("/");
    await expect(page.getByTestId("workbench-shell")).toBeVisible();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "obsidian");
    await expect(page.getByTestId("aw-topbar")).toBeVisible();
    await expect(page.getByTestId("aw-toggle-sidebar-btn")).toBeVisible();
    await expect(page.getByTestId("aw-open-cmd-btn")).toBeVisible();
    await expect(page.getByTestId("aw-toggle-right-btn")).toBeVisible();
    await expect(page.getByTestId("inject-wide-btn")).toHaveCount(0);
    await expect(page.getByTestId("toggle-burst-btn")).toHaveCount(0);
    await expect(page.locator(".desktop-topbar, .wb-nav-tabs")).toHaveCount(0);
    await assertShellBoundsAndInvariants(page);

    // 1.2 断连重连横幅去重：等待默认会话就绪后触发断连，当前激活会话内嵌渲染输入坞离线重连条，顶部不重复弹出相同本机断连横幅；
    // 先模拟重连失败（保持重连条可重试），再恢复成功重连并校验回调计数
    await expect(page.getByTestId("composer-input")).toBeVisible();
    await page.evaluate(() => {
      window.__aurigaMockHost?.setNextReconnectOutcome({
        ok: false,
        message: "mock reconnect failed",
      });
      window.__aurigaMockHost?.triggerHostDisconnect("local_pipe_broken");
    });
    await expect(
      page.locator('[data-testid="composer-surface"] [data-testid="composer-offline-banner"]'),
    ).toBeVisible();
    await expect(page.getByTestId("composer-offline-banner")).toContainText("local_pipe_broken");
    await expect(page.getByTestId("composer-input")).toBeDisabled();
    await expect(page.getByTestId("host-disconnect-banner")).toHaveCount(0);
    await page.getByTestId("composer-reconnect-btn").click();
    await expect(
      page.locator('[data-testid="composer-surface"] [data-testid="composer-offline-banner"]'),
    ).toBeVisible();
    await expect(page.getByTestId("host-disconnect-banner")).toHaveCount(0);

    await page.evaluate(() => {
      window.__aurigaMockHost?.setNextReconnectOutcome({ ok: true });
    });
    await page.getByTestId("composer-reconnect-btn").click();
    await expect(page.getByTestId("composer-offline-banner")).toHaveCount(0);
    await expect(page.getByTestId("composer-input")).toBeEnabled();
    await expect(page.getByTestId("host-disconnect-banner")).toHaveCount(0);
    const reconnectCalls = await page.evaluate(
      () => window.__aurigaMockHost?.getReconnectHostCalls() ?? 0,
    );
    expect(reconnectCalls).toBe(2);

    // 1.3 CloseGuard 关窗活跃守护：先取消再确认关窗
    await page.evaluate(() => {
      window.__aurigaMockHost?.triggerCloseGuardWarning({
        shouldWarn: true,
        activeRuns: 1,
        pendingApprovals: 1,
      });
    });
    await expect(page.getByTestId("close-guard-confirm-dialog")).toBeVisible();
    await page.getByTestId("close-guard-confirm-dialog-cancel").click();
    await expect(page.getByTestId("close-guard-confirm-dialog")).toHaveCount(0);

    await page.evaluate(() => {
      window.__aurigaMockHost?.triggerCloseGuardWarning({
        shouldWarn: true,
        activeRuns: 1,
        pendingApprovals: 1,
      });
    });
    await page.getByTestId("close-guard-confirm-dialog-confirm").click();
    await expect(page.getByTestId("close-guard-confirm-dialog")).toHaveCount(0);
    const confirmCalls = await page.evaluate(
      () => window.__aurigaMockHost?.getConfirmCloseWindowCalls() ?? 0,
    );
    expect(confirmCalls).toBe(1);

    // 1.4 RawInspectorDrawer 纯文本检验与 Esc 关闭（包含先清零标志、等待上屏后再断言 XSS 载荷零执行）
    await page.evaluate(() => {
      (window as unknown as { __aurigaXss?: unknown }).__aurigaXss = undefined;
      window.__aurigaMockHost?.injectXssSamples("sess-alpha");
    });
    await expect(page.getByTestId("conversation-canvas")).toContainText(
      "<script>window.__aurigaXss=1</script>",
    );
    await expect(
      page.locator('[data-testid="conversation-canvas"] script, [data-testid="conversation-canvas"] img[onerror]'),
    ).toHaveCount(0);
    expect(
      await page.evaluate(
        () => (window as unknown as { __aurigaXss?: unknown }).__aurigaXss === undefined,
      ),
    ).toBe(true);

    const xssItem = page.locator('[data-item-key^="xss-msg-"]').first();
    await expect(xssItem).toBeVisible();
    await expect(page.locator('[data-testid^="inspect-raw-"]')).toHaveCount(0);
    await xssItem.click({ button: "right" });
    await expect(page.getByTestId("timeline-context-menu")).toBeVisible();
    await page.locator('[data-testid^="inspect-raw-xss-msg-"]').first().click();
    await expect(page.getByTestId("raw-inspector-drawer")).toBeVisible();
    await expect(page.getByTestId("raw-inspector-json")).toContainText("itemKey");
    await expect(page.getByTestId("raw-inspector-json")).toContainText(
      "window.__aurigaXss=1",
    );
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("raw-inspector-drawer")).toHaveCount(0);

    // 1.5 默认直启主工作台：零启动模式引导弹窗与零纯远程空态/开启本机入口
    await page.goto("/");
    await expect(page.getByTestId("workbench-sidebar")).toBeVisible();
    await expect(page.getByTestId("startup-mode-dialog")).toHaveCount(0);
    await expect(page.getByTestId("remote-only-empty-view")).toHaveCount(0);
    await expect(page.getByTestId("enable-local-host-btn")).toHaveCount(0);

    // 1.6 RemoteNotifier 受限只读分流视图（屏蔽三栏与 Ctrl+K，保留受限设置入口）
    await page.goto("/?scope=remote_notifier");
    await expect(page.getByTestId("aw-remote-notifier-view")).toBeVisible();
    await expect(page.getByTestId("restricted-notifier-view")).toBeVisible();
    await expect(page.getByTestId("aw-activity-bar-slot")).toHaveCount(0);
    await expect(page.getByTestId("workbench-sidebar")).toHaveCount(0);
    await expect(page.getByTestId("conversation-canvas")).toHaveCount(0);
    await expect(page.getByTestId("aw-open-cmd-btn")).toHaveCount(0);
    const modK = process.platform === "darwin" ? "Meta+k" : "Control+k";
    await page.keyboard.press(modK);
    await expect(page.getByTestId("command-center-modal")).toHaveCount(0);
    await page.getByTestId("restricted-open-settings-btn").click();
    await expect(page.getByTestId("settings-modal")).toBeVisible();
    await page.getByTestId("settings-close-btn").click();
    await assertShellBoundsAndInvariants(page, true);

    guards.assertZeroErrors();
  });

  test("Scenario 2: 多节点三级树、受控生命周期弹窗、Worktree 与外部会话防脉冲预览及双路径接管", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await installMockBlobRoutes(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?multinode=1");

    await expect(page.getByTestId("workbench-sidebar")).toBeVisible();
    await expect(page.getByTestId("sidebar-node-auriga-preview")).toBeVisible();
    await expect(page.getByTestId("sidebar-node-remote-gpu-1")).toBeVisible();

    // 对话区不渲染独立 turn_usage 行与 Tokens 遥测文案，右键助手或工具卡片仍可检视原始载荷，且任务进度条可见
    await expect(page.getByTestId("timeline-item-alpha-turn-usage-1")).toHaveCount(0);
    await expect(page.locator('[data-testid^="message-usage-"]')).toHaveCount(0);
    await expect(page.getByTestId("timeline-view")).not.toContainText("Tokens ");
    await expect(page.locator('[data-testid^="inspect-raw-"]')).toHaveCount(0);
    await page.getByTestId("elicitation-card-elicit-alpha-1").click({ button: "right" });
    await expect(page.getByTestId("timeline-context-menu")).toBeVisible();
    await expect(page.getByTestId("inspect-raw-alpha-elicit-1")).toHaveCount(1);
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("timeline-context-menu")).toHaveCount(0);
    if ((await page.getByTestId("composer-plan-bar").count()) > 0) {
      const fillMetrics = await page.getByTestId("composer-plan-bar").evaluate((bar) => {
        const fill = bar.querySelector(".awc-plan-progress-fill");
        if (!fill) return null;
        return {
          display: getComputedStyle(fill).display,
          width: fill.getBoundingClientRect().width,
        };
      });
      expect(fillMetrics?.display).toBe("block");
      expect(fillMetrics?.width ?? 0).toBeGreaterThan(0);
    }

    // 验证多节点范围筛选器包含远程节点且切换范围正常
    await page.getByTestId("sidebar-node-scope-trigger").click();
    await expect(page.getByTestId("sidebar-scope-option-remote-gpu-1")).toBeVisible();
    await page.getByTestId("sidebar-scope-option-remote-gpu-1").click();
    await expect(page.getByTestId("sidebar-node-auriga-preview")).toHaveCount(0);
    await expect(page.getByTestId("sidebar-node-remote-gpu-1")).toBeVisible();
    await page.getByTestId("sidebar-node-scope-trigger").click();
    await page.getByTestId("sidebar-scope-option-all").click();
    await expect(page.getByTestId("sidebar-node-auriga-preview")).toBeVisible();

    // 2.1 在触发显式懒加载之前，external_sessions_list 调用次数严格为 0
    await page.getByTestId("activity-bar-mode-archived").click();
    await page.getByTestId("activity-bar-mode-hierarchy").click();
    await page.getByTestId("sidebar-filter-all").click();
    const zeroAutoScan = await page.evaluate(() => {
      const calls = window.__aurigaMockHost?.getCommandCalls() ?? [];
      return calls.filter((c) => c.action === "external_sessions_list").length;
    });
    expect(zeroAutoScan).toBe(0);

    // 2.2 通过目录右侧菜单打开外部会话受控弹窗 + 切换不支持驱动降级 + 分页加载更多 -> 无草稿「登记并接管」 -> 只读 XSS 预览 -> 输入草稿「发送并接管」
    await expect(page.locator('[data-testid^="dir-load-external-"]')).toHaveCount(0);
    const aurigaDirKey = "auriga-preview::D:/Workspace/Auriga";
    await openExternalSessionsModal(page, aurigaDirKey);
    await expect(page.getByTestId("dir-external-item-ext-nat-xss")).toBeVisible();

    // 切换不支持驱动显示 CapabilityUnsupported 降级提示后再切回 codex，再点分页加载第 2 页
    await page.getByTestId(`dir-external-driver-${aurigaDirKey}-pi`).click();
    await expect(page.getByTestId(`dir-external-unsupported-${aurigaDirKey}`)).toBeVisible();
    await page.getByTestId(`dir-external-driver-${aurigaDirKey}-codex`).click();
    await expect(page.getByTestId("dir-external-item-ext-nat-xss")).toBeVisible();
    await expect(page.getByTestId(`dir-external-more-${aurigaDirKey}`)).toBeVisible();
    await page.getByTestId(`dir-external-more-${aurigaDirKey}`).click();
    await expect(page.getByTestId("dir-external-item-ext-nat-page2")).toBeVisible();

    // 路径 A：点击第 2 页未登记外部会话 -> 顶栏上下文 + 青色只读横幅 + 结构化 Markdown 与封顶工具输出 -> 右栏隐藏 -> 底部无草稿「登记并接管」(text: null)
    await page.getByTestId("dir-external-item-ext-nat-page2").click();
    await expect(page.getByTestId("external-preview-canvas")).toBeVisible();
    await expect(page.getByTestId("external-preview-header")).toBeVisible();
    await expect(page.getByTestId("external-preview-node-pill")).toBeVisible();
    await expect(page.getByTestId("external-preview-title")).toContainText("第二页外部原生历史会话");
    await expect(page.getByTestId("external-preview-workspace")).toContainText("D:/Workspace/Auriga");
    await expect(page.getByTestId("external-preview-banner")).toBeVisible();
    await expect(page.getByTestId("external-preview-truncated-notice")).toBeVisible();
    await expect(page.getByTestId("external-preview-register-btn")).toBeVisible();
    await expect(page.getByTestId("external-preview-badge-0")).toHaveText("用户提问");
    await expect(page.getByTestId("external-preview-badge-1")).toHaveText("思考过程");
    await expect(page.getByTestId("external-preview-badge-2")).toHaveText("工具调用");
    await expect(page.getByTestId("external-preview-badge-3")).toHaveText("助手回复");
    await expect(page.getByTestId("external-preview-list")).not.toContainText(
      /user_prompt|assistant_message|reasoning_block|tool_call/,
    );
    await expect(page.getByTestId("external-preview-item-3").locator("h2.tl-md-h2")).toHaveText(
      "排查结论",
    );
    await expect(page.getByTestId("external-preview-item-3").locator("ul.tl-md-list")).toBeVisible();
    await expect(page.getByTestId("external-preview-item-3").locator(".tl-code-card")).toBeVisible();
    await expect(page.getByTestId("external-preview-code-2")).toBeVisible();
    await expect(page.getByTestId("aw-right-panel")).toHaveCount(0);
    await expect(page.getByTestId("composer-register-external-btn")).toBeVisible();
    await page.getByTestId("composer-register-external-btn").click();
    await expect(page.getByTestId("conversation-canvas")).toBeVisible();
    await expect(page.getByTestId("inspector-panel")).toBeVisible();
    const adoptedNullText = await page.evaluate(() => {
      const calls = window.__aurigaMockHost?.getCommandCalls() ?? [];
      const adoptCall = [...calls]
        .reverse()
        .find((c) => c.action === "external_session_prompt");
      return adoptCall?.payload as { text?: unknown } | undefined;
    });
    expect(adoptedNullText?.text).toBeNull();

    // 路径 B：重新从目录菜单打开弹窗点击含 XSS 载荷外部会话 -> 纯文本安全只读预览 -> 输入草稿「发送并接管」
    await page.evaluate(() => {
      (window as unknown as { __aurigaXss?: unknown }).__aurigaXss = undefined;
    });
    await openExternalSessionsModal(page, aurigaDirKey);
    await expect(page.getByTestId("dir-external-item-ext-nat-xss")).toBeVisible();
    await page.getByTestId("dir-external-item-ext-nat-xss").click();
    await expect(page.getByTestId("modal-external-sessions")).toHaveCount(0);
    await expect(page.getByTestId("external-preview-canvas")).toBeVisible();
    await expect(page.getByTestId("external-preview-list")).toContainText(
      "<script>window.__aurigaXss=11</script>",
    );
    expect(
      await page.getByTestId("external-preview-list").locator('a[href^="javascript:"]').count(),
    ).toBe(0);
    expect(
      await page.evaluate(
        () => (window as unknown as { __aurigaXss?: unknown }).__aurigaXss === undefined,
      ),
    ).toBe(true);
    await expect(page.getByTestId("aw-right-panel")).toHaveCount(0);

    await page.getByTestId("composer-input").fill("请接管并修复此问题");
    await page.getByTestId("composer-send-btn").click();
    await expect(page.getByTestId("conversation-canvas")).toBeVisible();
    await expect(page.getByTestId("inspector-panel")).toBeVisible();

    // 2.3 本机与远程节点受控目录浏览弹窗 + 新建会话（含 Worktree 开关）+ 重命名 + 异构 Fork + 归档（默认 cleanupWorktree=false）+ 硬删除
    await page.getByTestId("sidebar-header-new-session").click();
    await expect(page.getByTestId("modal-new-session")).toBeVisible();
    await page.getByTestId("new-session-title-input").fill("I01 Worktree Test");

    // 2.3a 本机节点浏览目录：校验主目录、盘符入口、进入子目录、Git 仓库徽章与 Esc 仅关闭目录弹窗
    await page.getByTestId("new-session-browse-dir-btn").click();
    await expect(page.getByTestId("modal-directory-browser")).toBeVisible();
    await expect(page.getByTestId("dir-browser-root-0")).toBeVisible();
    await expect(page.getByTestId("dir-browser-home-btn")).toBeVisible();
    await page.getByTestId("dir-browser-home-btn").click();
    await expect(page.getByTestId("dir-browser-current-path")).toHaveText("C:/Users/mock");
    await page.getByTestId("dir-browser-enter-0").click(); // 进入 projects
    await expect(page.getByTestId("dir-browser-current-path")).toHaveText("C:/Users/mock/projects");
    await expect(page.getByTestId("dir-browser-git-badge-0")).toContainText("Git");
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("modal-directory-browser")).toHaveCount(0);
    await expect(page.getByTestId("modal-new-session")).toBeVisible();
    await expect(page.getByTestId("new-session-title-input")).toHaveValue("I01 Worktree Test");

    // 重新打开目录浏览：切换至 D:/ 并选择 D:/Workspace/Auriga
    await page.getByTestId("new-session-browse-dir-btn").click();
    await expect(page.getByTestId("modal-directory-browser")).toBeVisible();
    await page.getByTestId("dir-browser-root-1").click();
    await page.getByTestId("dir-browser-enter-0").click(); // D:/Workspace
    await page.getByTestId("dir-browser-pick-0").click(); // 选中 D:/Workspace/Auriga
    await expect(page.getByTestId("modal-directory-browser")).toHaveCount(0);
    await expect(page.getByTestId("new-session-dir-input")).toHaveValue("D:/Workspace/Auriga");

    // 2.3b 切换至远程节点 remote-gpu-1 同样可使用受控目录浏览弹窗
    await page.getByTestId("new-session-node-remote-gpu-1").click();
    await page.getByTestId("new-session-browse-dir-btn").click();
    await expect(page.getByTestId("modal-directory-browser")).toBeVisible();
    await expect(page.getByTestId("dir-browser-node-badge")).toContainText("GPU 算力节点");
    await page.getByTestId("dir-browser-home-btn").click();
    await expect(page.getByTestId("dir-browser-current-path")).toHaveText("/home/remote-dev");
    await page.getByTestId("dir-browser-enter-0").click(); // /home/remote-dev/projects
    await expect(page.getByTestId("dir-browser-git-badge-0")).toContainText("Git");
    await page.getByTestId("dir-browser-enter-0").click(); // /home/remote-dev/projects/Auriga-Remote
    await page.getByTestId("dir-browser-confirm").click();
    await expect(page.getByTestId("modal-directory-browser")).toHaveCount(0);
    await expect(page.getByTestId("new-session-dir-input")).toHaveValue(
      "/home/remote-dev/projects/Auriga-Remote",
    );

    // 切回本机节点并提交 I01 Worktree Test 会话
    await page.getByTestId("new-session-node-auriga-preview").click();
    await page.getByTestId("new-session-dir-input").fill("D:/Workspace/Auriga");
    await page.getByTestId("new-session-worktree-switch").click();
    await page.getByTestId("new-session-branch-input").fill("feat/i01-e2e-wt");
    await page.getByTestId("new-session-submit").click();
    await expect(page.getByTestId("modal-new-session")).toHaveCount(0);

    // 对话区标题应同步展示新建会话名，点击菜单重命名 sess-alpha 并验证 ForkSessionModal 异构 Fork
    await expect(page.getByTestId("conv-session-title")).toContainText("I01 Worktree Test");
    await page.getByTestId("sidebar-session-menu-sess-alpha").click();
    await page.getByTestId("context-menu-rename").click();
    await page.getByTestId("rename-session-input").fill("Alpha 重命名后");
    await page.getByTestId("rename-session-submit").click();
    await expect(page.getByTestId("sidebar-session-select-sess-alpha")).toContainText("Alpha 重命名后");

    await page.getByTestId("sidebar-session-menu-sess-alpha").click();
    await page.getByTestId("context-menu-fork").click();
    await expect(page.getByTestId("modal-fork-session")).toBeVisible();
    await page.getByTestId("fork-harness-agy").click();
    await page.getByTestId("fork-submit-btn").click();
    await expect(page.getByTestId("modal-fork-session")).toHaveCount(0);
    await expect
      .poll(() =>
        page.evaluate(() =>
          (window.__aurigaMockHost?.getCommandCalls() ?? []).some(
            (c) => c.action === "session_create" || c.action === "session_fork",
          ),
        ),
      )
      .toBe(true);

    // 验证 Worktree 会话归档（默认不勾选 cleanupWorktree）、取消归档与彻底硬删除
    const expandMoreBtn = page.getByTestId(`sidebar-dir-expand-more-${aurigaDirKey}`);
    if ((await expandMoreBtn.count()) > 0) {
      await expandMoreBtn.click();
    }
    const worktreeRow = page
      .locator('[data-testid^="sidebar-session-"]')
      .filter({ hasText: "I01 Worktree Test" })
      .first();
    const worktreeTestId = await worktreeRow.getAttribute("data-testid");
    const worktreeSessionId = worktreeTestId?.replace("sidebar-session-", "") ?? "";
    expect(worktreeSessionId.length).toBeGreaterThan(0);

    await page.getByTestId(`sidebar-session-menu-${worktreeSessionId}`).click();
    await page.getByTestId("context-menu-archive").click();
    await expect(page.getByTestId("modal-archive-delete-session")).toBeVisible();
    await expect(page.getByTestId("archive-cleanup-worktree-input")).not.toBeChecked();
    await page.getByTestId("archive-delete-confirm-btn").click();
    await expect(page.getByTestId("modal-archive-delete-session")).toHaveCount(0);

    await page.getByTestId("activity-bar-mode-archived").click();
    await expect(page.getByTestId(`sidebar-session-${worktreeSessionId}`)).toBeVisible();
    await page.getByTestId(`sidebar-session-menu-${worktreeSessionId}`).click();
    await page.getByTestId("context-menu-unarchive").click();
    await page.getByTestId("activity-bar-mode-hierarchy").click();
    await page.getByTestId("sidebar-filter-all").click();
    if ((await expandMoreBtn.count()) > 0) {
      await expandMoreBtn.click();
    }
    await expect(page.getByTestId(`sidebar-session-${worktreeSessionId}`)).toBeVisible();

    await page.getByTestId(`sidebar-session-menu-${worktreeSessionId}`).click();
    await page.getByTestId("context-menu-delete-hard").click();
    await expect(page.getByTestId("modal-archive-delete-session")).toBeVisible();
    await page.getByTestId("archive-delete-confirm-btn").click();
    await expect(page.getByTestId("modal-archive-delete-session")).toHaveCount(0);
    await expect(page.getByTestId(`sidebar-session-${worktreeSessionId}`)).toHaveCount(0);
    expect(
      await page.evaluate(() =>
        (window.__aurigaMockHost?.getCommandCalls() ?? []).some(
          (c) => c.action === "session_delete_hard",
        ),
      ),
    ).toBe(true);

    await assertShellBoundsAndInvariants(page);
    guards.assertZeroErrors();
  });

  test("Scenario 3: 冷切换/聚焦/草稿全程零预热脉冲、4档密度、Plan/Elicitation/Approval、XSS 免疫与 Composer 高频零失焦及转向", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await installMockBlobRoutes(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/");

    // 3.1a WKBN-040 / Issue #357: 新建会话默认直接选中真实 defaultModel（无伪选项），未手动切换时传 model: null 静默跟随；显式切换时透传目标 model
    await page.getByTestId("sidebar-header-new-session").click();
    await expect(page.getByTestId("modal-new-session")).toBeVisible();
    await expect(page.getByTestId("new-session-model-trigger")).toContainText("gpt-5-codex");
    await expect(page.getByTestId("new-session-permission-trigger")).toBeVisible();
    await page.getByTestId("new-session-title-input").fill("Default Model Follow Check");
    await page.getByTestId("new-session-dir-input").fill("D:/Workspace/Auriga");
    await page.getByTestId("new-session-submit").click();
    await expect(page.getByTestId("modal-new-session")).toHaveCount(0);
    const defaultCodexCreatePayload = await page.evaluate(() => {
      const calls = window.__aurigaMockHost?.getCommandCalls() ?? [];
      return [...calls].reverse().find((c) => c.action === "session_create")?.payload as
        | Record<string, unknown>
        | undefined;
    });
    expect(defaultCodexCreatePayload?.harnessId).toBe("codex");
    expect(defaultCodexCreatePayload?.model).toBeNull();

    // 显式改选模型与权限模式时精确透传到 session_create
    await page.getByTestId("sidebar-header-new-session").click();
    await expect(page.getByTestId("modal-new-session")).toBeVisible();
    await expect(page.getByTestId("new-session-model-trigger")).toBeVisible();
    await expect(page.getByTestId("new-session-permission-trigger")).toBeVisible();
    await page.getByTestId("new-session-model-trigger").click();
    await expect(page.getByTestId("new-session-model-content")).not.toContainText("跟随默认");
    await page.getByTestId("new-session-model-option-o3").click();
    await page.getByTestId("new-session-permission-trigger").click();
    await page.getByTestId("new-session-permission-option-read-only").click();
    await page.getByTestId("new-session-title-input").fill("Cold Zero Prewarm Check");
    await page.getByTestId("new-session-dir-input").fill("D:/Workspace/Auriga");
    await page.getByTestId("new-session-submit").click();
    await expect(page.getByTestId("modal-new-session")).toHaveCount(0);
    await expect(page.getByTestId("conv-session-title")).toContainText("Cold Zero Prewarm Check");
    const codexCreatePayload = await page.evaluate(() => {
      const calls = window.__aurigaMockHost?.getCommandCalls() ?? [];
      return [...calls].reverse().find((c) => c.action === "session_create")?.payload as
        | Record<string, unknown>
        | undefined;
    });
    expect(codexCreatePayload?.harnessId).toBe("codex");
    expect(codexCreatePayload?.model).toBe("o3");
    expect(codexCreatePayload?.permissionMode).toBe("read-only");
    expect(codexCreatePayload?.useWorktree).toBe(false);

    // 切换至 pi 驱动：无权限模式时隐藏权限选择器并传 permissionMode: null，未改选模型传 model: null
    await page.getByTestId("sidebar-header-new-session").click();
    await page.getByTestId("new-session-harness-pi").click();
    await expect(page.getByTestId("new-session-permission-field")).toHaveCount(0);
    await page.getByTestId("new-session-title-input").fill("Pi Null Perm Check");
    await page.getByTestId("new-session-dir-input").fill("D:/Workspace/Auriga");
    await page.getByTestId("new-session-submit").click();
    await expect(page.getByTestId("modal-new-session")).toHaveCount(0);
    const piCreatePayload = await page.evaluate(() => {
      const calls = window.__aurigaMockHost?.getCommandCalls() ?? [];
      return [...calls].reverse().find((c) => c.action === "session_create")?.payload as
        | Record<string, unknown>
        | undefined;
    });
    expect(piCreatePayload?.harnessId).toBe("pi");
    expect(piCreatePayload?.model).toBeNull();
    expect(piCreatePayload?.permissionMode).toBeNull();
    expect(piCreatePayload?.useWorktree).toBe(false);

    // 3.1b 紧接在 session_create 完成后采集基线：切至冷会话 sess-beta（含分页）、程序聚焦、点击/Tab 聚焦与输入草稿全过程零拉起进程
    const baseline = await page.evaluate(() => ({
      spawnBefore: window.__aurigaMockHost?.getSpawnedProcessCount() ?? 0,
    }));
    await page.getByTestId("sidebar-session-select-sess-beta").click();
    await expect(page.getByTestId("conv-session-title")).toContainText("Beta");
    const loadOlderBtn = page.getByTestId("conv-load-older-btn");
    if ((await loadOlderBtn.count()) > 0 && (await loadOlderBtn.isVisible())) {
      await loadOlderBtn.click();
    }
    await page.evaluate(() => {
      const el = document.querySelector('[data-testid="composer-input"]') as HTMLElement | null;
      el?.focus();
    });
    await page.getByTestId("composer-input").click();
    await page.getByTestId("composer-input").blur();
    await page.getByTestId("composer-at-btn").focus();
    await page.keyboard.press("Tab");
    await page.getByTestId("composer-input").type("zero-draft");
    await page.waitForTimeout(350);
    const afterColdFlow = await page.evaluate(() => ({
      spawnAfter: window.__aurigaMockHost?.getSpawnedProcessCount() ?? 0,
    }));
    expect(afterColdFlow.spawnAfter - baseline.spawnBefore).toBe(0);
    await page.getByTestId("composer-input").fill("");

    // 验证 pi 会话不显示推理强度与权限模式选择器
    await expect(page.getByTestId("composer-effort-wrap")).toHaveCount(0);
    await expect(page.getByTestId("composer-perm-wrap")).toHaveCount(0);

    // 3.2 切回 codex 会话 sess-alpha：验证 4 档密度、PlanChecklist、多题 Elicitation 提交、Approval 审批与 XSS 免疫
    await page.getByTestId("sidebar-session-select-sess-alpha").click();
    await expect(page.getByTestId("plan-checklist-card-alpha-plan-1")).toBeVisible();
    await expect(page.getByTestId("pending-attention-bar")).toBeVisible();

    await page.getByTestId("conv-display-mode-trigger").click();
    await page.getByTestId("conv-mode-option-compact").click();
    await page.getByTestId("conv-display-mode-trigger").click();
    await page.getByTestId("conv-mode-option-all").click();

    await page.getByTestId("elicitation-submit-elicit-alpha-1").click();
    await expect(page.getByTestId("elicitation-echo-all-elicit-alpha-1")).toBeVisible();

    await page.getByTestId("approval-option-appr-main-4-allow_once").click();
    await expect
      .poll(() =>
        page.evaluate(() =>
          (window.__aurigaMockHost?.getCommandCalls() ?? []).some(
            (c) => c.action === "approval_decide",
          ),
        ),
      )
      .toBe(true);

    // XSS 免疫：先置 undefined 再注入并等待上屏，验证无活跃脚本节点且回调未触发
    await page.evaluate(() => {
      (window as unknown as { __aurigaXss?: unknown }).__aurigaXss = undefined;
      window.__aurigaMockHost?.injectXssSamples("sess-alpha");
    });
    await expect(page.getByTestId("conversation-canvas")).toContainText(
      "<script>window.__aurigaXss=1</script>",
    );
    await expect(
      page.locator('[data-testid="conversation-canvas"] script, [data-testid="conversation-canvas"] img[onerror]'),
    ).toHaveCount(0);
    const xssFired = await page.evaluate(
      () => (window as unknown as { __aurigaXss?: unknown }).__aurigaXss !== undefined,
    );
    expect(xssFired).toBe(false);

    // 3.3 Composer 能力矩阵切换（模型 + danger-full-access）-> 跨驱动分叉默认模型展示 -> @ 引用浮层 -> 高频流式排队、转向与取消保留
    await expect(page.getByTestId("composer-effort-wrap")).toBeVisible();
    await expect(page.getByTestId("composer-perm-wrap")).toBeVisible();
    await page.getByTestId("composer-driver-fork-btn").click();
    await expect(page.getByTestId("composer-driver-popover")).toBeVisible();
    await expect(page.getByTestId("composer-launch-worktree-agy")).toContainText(
      "默认模型 gemini-2.5-pro",
    );
    await expect(page.getByTestId("composer-launch-worktree-pi")).toContainText(
      "默认模型 claude-sonnet-4",
    );
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("composer-driver-popover")).toHaveCount(0);

    await page.getByTestId("composer-model-trigger").click();
    await page.getByTestId("composer-model-option-o3").click();
    await page.getByTestId("composer-perm-trigger").click();
    await page.getByTestId("composer-perm-option-danger-full-access").click();
    await expect
      .poll(() =>
        page.evaluate(() =>
          (window.__aurigaMockHost?.getCommandCalls() ?? []).some(
            (c) =>
              c.action === "session_config_update" &&
              (c.payload as { permissionMode?: string })?.permissionMode === "danger-full-access",
          ),
        ),
      )
      .toBe(true);

    // 点击 @ 按钮打开工作区引用浮层并选中 src/app.ts
    await page.getByTestId("composer-at-btn").click();
    await expect(page.getByTestId("composer-at-popover")).toBeVisible();
    await page.getByTestId("composer-at-item-src/app.ts").click();
    await expect(page.getByTestId("composer-mention-chip-src/app.ts")).toBeVisible();

    // 验证附件上传及单点移除释放 blob_lease_release
    await page.getByTestId("composer-upload-btn").click();
    await page.getByTestId("composer-file-input").setInputFiles({
      name: "demo-note.txt",
      mimeType: "text/plain",
      buffer: Buffer.from("hello attachment lease", "utf8"),
    });
    const removeBtn = page.locator('[data-testid^="composer-attachment-remove-"]').first();
    await expect(removeBtn).toBeVisible();
    await removeBtn.click();
    await expect(
      page.evaluate(() => window.__aurigaMockHost?.getReleasedBlobIds().length ?? 0),
    ).resolves.toBeGreaterThanOrEqual(1);

    // 高频流式刷新下：排队提交 -> 连续键入零失焦 -> 转向 steer -> 运行态点击停止并验证 cancelled_queued 留痕
    const input = page.getByTestId("composer-input");
    await page.evaluate(() => {
      window.__aurigaMockHost?.startStreamBurst("sess-alpha", 250);
    });
    await expect(page.getByTestId("composer-stop-btn")).toBeVisible();

    await input.fill("queued-prompt-check");
    await page.getByTestId("composer-queue-btn").click();
    await expect(page.getByTestId("composer-queue-bar")).toBeVisible();

    await input.click();
    await input.type("steer-direction-check", { delay: 12 });
    const activeTestId = await page.evaluate(() =>
      document.activeElement?.getAttribute("data-testid"),
    );
    expect(activeTestId).toBe("composer-input");
    expect(await input.inputValue()).toBe("steer-direction-check");

    await page.getByTestId("composer-steer-btn").click();
    await expect
      .poll(() =>
        page.evaluate(() =>
          (window.__aurigaMockHost?.getCommandCalls() ?? []).some(
            (c) => c.action === "session_steer",
          ),
        ),
      )
      .toBe(true);

    // 运行态点击取消（不得触发额外 prewarm）并验证 cancelled_queued 保留徽章
    await expect(page.getByTestId("composer-stop-btn")).toBeVisible();
    await page.getByTestId("composer-stop-btn").click();
    await page.evaluate(() => window.__aurigaMockHost?.stopStreamBurst());
    await expect
      .poll(() =>
        page.evaluate(() =>
          (window.__aurigaMockHost?.getCommandCalls() ?? []).some(
            (c) => c.action === "session_cancel",
          ),
        ),
      )
      .toBe(true);
    await expect(page.getByTestId("conversation-canvas")).toContainText("已取消（未派发）");
    await expect(page.getByTestId("conversation-canvas")).toContainText("queued-prompt-check");

    await assertShellBoundsAndInvariants(page);
    guards.assertZeroErrors();
  });

  test("Scenario 4: 右栏文件/子 Agent、CodeReviewModal 206 多字节 UTF-8 拼接与 Subagent LIFO Esc 往返", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    const blobTrace = { urls: [] as string[], ranges: [] as string[] };
    await installMockBlobRoutes(page, blobTrace);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/");

    await expect(page.getByTestId("inspector-panel")).toBeVisible();
    await expect(page.getByTestId("inspector-file-row-src/app.ts")).toBeVisible();

    const timelineCountBefore = await page
      .locator('[data-testid^="timeline-item-"]')
      .count();

    // 4.1 打开内联文件：核对 5 格 DiffStatMeter、底栏行数与快捷操作，并执行第一处「追问选区 → 带选区填入对话」（不发出请求）
    await page.getByTestId("inspector-file-open-src/app.ts").click();
    await expect(page.getByTestId("code-review-modal")).toBeVisible();
    await expect(page.getByTestId("code-modal-source-kind")).toContainText("内联直返");
    await expect(page.getByTestId("code-modal-diff-stat-meter")).toBeVisible();
    await expect(
      page.getByTestId("code-modal-diff-stat-meter").locator("[data-block-kind]"),
    ).toHaveCount(5);
    await expect(page.getByTestId("code-modal-line-count")).toContainText("lines");
    await expect(page.getByTestId("code-modal-copy-full-btn")).toBeVisible();
    await expect(page.getByTestId("code-modal-attach-file-btn")).toBeVisible();

    await page.getByTestId("source-line-btn-1").click();
    await page.getByTestId("code-selection-ask-toggle-btn").click();
    await page.getByTestId("code-selection-ask-input").fill("请先核查第 1 行导出");
    await page.getByTestId("code-selection-ask-submit-btn").click();
    await expect(page.getByTestId("code-review-modal")).toHaveCount(0);
    await expect(page.getByTestId("composer-mention-chip-src/app.ts:L1")).toBeVisible();
    await expect(page.getByTestId("composer-input")).toHaveValue("请先核查第 1 行导出");
    await expect(page.getByTestId("composer-input")).toBeFocused();
    await expect(page.locator('[data-testid^="timeline-item-"]')).toHaveCount(
      timelineCountBefore,
    );

    // 4.2 打开 >128 KiB 大文件（触发 /__mock_blobs/* 206 分片拼接，UTF-8 中文/Emoji 零乱码），连续圈选第二处并叠加芯片
    await page.getByTestId("inspector-file-open-src/app.ts").click();
    await page.getByTestId("code-modal-tree-file-fixtures/medium-blob.ts").click();
    await expect(page.getByTestId("code-modal-source-kind")).toContainText("auriga-blob 旁路全文");
    await expect(page.getByTestId("code-modal-scroll-viewport")).toContainText("中文多字节边界测试🚀");
    await expect(page.getByTestId("code-modal-scroll-viewport")).not.toContainText("\uFFFD");
    expect(blobTrace.ranges.length).toBeGreaterThanOrEqual(2);
    expect(blobTrace.urls.some((u) => u.includes("blob-ws-medium-cur"))).toBe(true);

    // 再次单击同一已选单行取消选区
    await page.getByTestId("source-line-btn-2").click();
    await expect(page.getByTestId("code-selection-ref")).toHaveText("@fixtures/medium-blob.ts:L2");
    await page.getByTestId("source-line-btn-2").click();
    await expect(page.getByTestId("code-selection-capsule")).toHaveCount(0);

    // Shift + Click 新版行号区间填入第二处追问：累加芯片并合并草稿文本且仍不发出请求
    await page.getByTestId("source-line-btn-3").click();
    await page.getByTestId("source-line-btn-1").click({ modifiers: ["Shift"] });
    await expect(page.getByTestId("code-selection-ref")).toHaveText(
      "@fixtures/medium-blob.ts:L1-L3",
    );
    await page.getByTestId("code-selection-ask-toggle-btn").click();
    await page.getByTestId("code-selection-ask-input").fill("第二处核查中文编码");
    await page.getByTestId("code-selection-ask-submit-btn").click();
    await expect(page.getByTestId("code-review-modal")).toHaveCount(0);
    await expect(page.getByTestId("composer-mention-chip-src/app.ts:L1")).toBeVisible();
    await expect(
      page.getByTestId("composer-mention-chip-fixtures/medium-blob.ts:L1-L3"),
    ).toBeVisible();
    await expect(page.getByTestId("composer-input")).toHaveValue(
      "请先核查第 1 行导出\n第二处核查中文编码",
    );
    await expect(page.getByTestId("composer-input")).toBeFocused();
    await expect(page.locator('[data-testid^="timeline-item-"]')).toHaveCount(
      timelineCountBefore,
    );

    // 点击带行号后缀的引用芯片重新打开代码弹窗：自动高亮 L1-L3 且滚动可见；首按 Esc 先清选区，次按 Esc 关闭弹窗
    await page.getByTestId("composer-mention-open-fixtures/medium-blob.ts:L1-L3").click();
    await expect(page.getByTestId("code-review-modal")).toBeVisible();
    await expect(page.getByTestId("code-modal-source-kind")).toContainText("auriga-blob 旁路全文");
    await expect(page.getByTestId("code-selection-ref")).toHaveText(
      "@fixtures/medium-blob.ts:L1-L3",
    );
    await expect(
      page.locator('[data-testid="source-code-table"] .insp-code-row.is-selected'),
    ).toHaveCount(3);
    await expect(page.getByTestId("source-line-btn-1")).toBeInViewport();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("code-selection-capsule")).toHaveCount(0);
    await expect(page.getByTestId("code-review-modal")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("code-review-modal")).toHaveCount(0);

    // Split 下切到无变更文件自动切回源码视图，并验证底栏「引用整份文件」以及二进制/已删拦截
    await page.getByTestId("inspector-file-open-src/app.ts").click();
    await page.getByTestId("code-modal-view-split").click();
    await expect(page.getByTestId("split-diff-table")).toBeVisible();
    await page.getByTestId("code-modal-filter-all").click();
    await page.getByTestId("code-modal-tree-file-README.md").click();
    await expect(page.getByTestId("code-modal-view-source")).toHaveClass(/is-active/);
    await page.getByTestId("code-modal-attach-file-btn").click();
    await expect(page.getByTestId("code-review-modal")).toHaveCount(0);
    await expect(page.getByTestId("composer-mention-chip-README.md")).toBeVisible();

    await page.getByTestId("inspector-file-open-src/app.ts").click();
    await page.getByTestId("code-modal-filter-all").click();
    await page.getByTestId("code-modal-tree-file-assets/logo.png").click();
    await expect(page.getByTestId("code-view-security-guard")).toBeVisible();
    await page.getByTestId("code-modal-tree-file-src/legacy.ts").click();
    await expect(page.getByTestId("code-view-deleted-guide")).toBeVisible();
    await page.getByTestId("code-modal-close-btn").click();
    await expect(page.getByTestId("code-review-modal")).toHaveCount(0);

    // 4.3 主时间线子 Agent 卡片点击直达 SubagentWorkbenchModal + 中文状态胶囊 + Esc 原路往返 + PendingAttentionBar 定位裁决 + 右栏收起按钮
    const timelineSubCard = page.getByTestId("subagent-card-sub-sec-1");
    await expect(timelineSubCard).toBeVisible();
    await expect(timelineSubCard).not.toContainText("状态:");
    await expect(page.getByTestId("subagent-status-pill-sub-sec-1")).toHaveText(
      /待介入|运行中/,
    );
    await expect(page.getByTestId("subagent-open-hint-sub-sec-1")).toContainText(
      "查看执行轨迹",
    );

    // 点击主时间线卡片直接唤起独立双栏工作台弹窗（不在主对话流内原地展开）
    await page.getByTestId("subagent-toggle-sub-sec-1").click();
    await expect(page.getByTestId("subagent-body-sub-sec-1")).toHaveCount(0);
    await expect(page.getByTestId("subagent-workbench-modal")).toBeVisible();
    await expect(page.getByTestId("subagent-modal-timeline-sub-sec-1")).toBeVisible();
    await expect(page.getByTestId("subagent-modal-pick-driver-sub-sec-1")).toContainText(
      "Codex ·",
    );

    // 弹窗跳代码窗 -> Esc 原路退回子 Agent 弹窗 -> Esc 关闭弹窗
    await page.getByTestId("subagent-modal-linked-file-src/app.ts").click();
    await expect(page.getByTestId("code-review-modal")).toBeVisible();
    await expect(page.getByTestId("subagent-workbench-modal")).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("code-review-modal")).toHaveCount(0);
    await expect(page.getByTestId("subagent-workbench-modal")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("subagent-workbench-modal")).toHaveCount(0);

    // 右侧子 Agent 面板卡片同样可打开弹窗
    await page.getByTestId("inspector-tab-subagents").click();
    await expect(page.getByTestId("inspector-subagent-card-sub-sec-1")).toBeVisible();
    await page.getByTestId("inspector-subagent-card-sub-sec-1").click();
    await expect(page.getByTestId("subagent-workbench-modal")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("subagent-workbench-modal")).toHaveCount(0);

    // 加载子 Agent 历史后存在待审批门禁，子 Agent Tab 脉冲点切换为琥珀色警示；点击右上角 × 可收起右侧检视面板
    await expect(page.getByTestId("inspector-subagents-pulse-dot")).toHaveAttribute(
      "data-pulse-state",
      "waiting",
    );
    await expect(page.getByTestId("inspector-subagents-pulse-dot")).toHaveClass(/insp-dot-mod/);
    await page.getByTestId("inspector-close-btn").click();
    await expect(page.getByTestId("inspector-panel")).toHaveCount(0);
    await page.getByTestId("aw-toggle-right-btn").click();
    await expect(page.getByTestId("inspector-panel")).toBeVisible();

    // PendingAttentionBar 定位子 Agent 待审批门禁并直接在 SubagentWorkbenchModal 内完成裁决
    const attentionBar = page.getByTestId("pending-attention-bar");
    await expect(attentionBar).toBeVisible();
    let locatedSubApproval = false;
    for (let step = 0; step < 6; step += 1) {
      const lbl = await page.getByTestId("pending-attention-label").textContent();
      if (lbl?.includes("inspect_config")) {
        locatedSubApproval = true;
        break;
      }
      await page.getByTestId("pending-attention-next").click();
    }
    expect(locatedSubApproval).toBe(true);
    await page.getByTestId("pending-attention-locate").click();
    await expect(page.getByTestId("subagent-workbench-modal")).toBeVisible();
    const subApprovalCard = page
      .getByTestId("subagent-workbench-modal")
      .getByTestId("approval-card-appr-sub-2");
    await expect(subApprovalCard).toBeVisible();
    await subApprovalCard.getByTestId("approval-option-appr-sub-2-approve_read").click();
    await expect(
      subApprovalCard.getByTestId("approval-status-appr-sub-2"),
    ).toContainText("已裁决");
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("subagent-workbench-modal")).toHaveCount(0);

    await assertShellBoundsAndInvariants(page);
    guards.assertZeroErrors();
  });

  test("Scenario 5: SettingsModal 六标签、⌘K 命令中心、极简 Harness 四要素、2A 治理、存储瘦身与权限裁剪", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await installMockBlobRoutes(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/");

    // 5.1 顶栏绝不渲染 CircuitBreakerBanner
    await expect(page.getByTestId("circuit-breaker-banner")).toHaveCount(0);

    // 5.2 打开 SettingsModal 验证 6 标签排序、网关热启 + 2A 最小权限降级 + DOM 零泄露
    await page.evaluate(() => {
      window.__aurigaMockHost?.injectPushGovernanceFixture();
    });
    await page.getByTestId("sidebar-open-settings").click();
    await expect(page.getByTestId("settings-modal")).toBeVisible();
    const navLabels = await page
      .locator('[data-testid="settings-nav"] button .aw-settings-nav-btn-label > span')
      .allInnerTexts();
    expect(navLabels).toEqual([
      "环境节点",
      "Harness",
      "会话与权限",
      "外观与排版",
      "快捷键",
      "维护与诊断",
    ]);

    await expect(page.getByTestId("local-gateway-section")).toBeVisible();
    await page.getByTestId("gateway-prepare-enable-btn").click();
    await page.getByTestId("gateway-enable-confirm-btn").click();
    await page.getByTestId("gateway-issue-pairing-btn").click();
    await expect(page.getByTestId("gateway-pairing-countdown")).toContainText(/\d{2}:\d{2}/);

    // 2A 审批单向降级与禁提级警示 + 配对抽屉校验（传入伪造码演示防错，不暴露原始秘钥）
    await page.getByTestId("pending-approve-open-req-pair-alpha").click();
    await page.getByTestId("grant-role-option-notifier").click();
    await page.getByTestId("pairing-approve-confirm").click();
    await page.getByTestId("pending-approve-open-req-pair-beta").click();
    await expect(page.getByTestId("notifier-only-warning")).toBeVisible();
    await expect(page.getByTestId("grant-role-option-client")).toHaveCount(0);
    await page.getByTestId("pairing-approve-confirm").click();

    await page.getByTestId("env-open-pairing-btn").click();
    await expect(page.getByTestId("settings-pairing-drawer")).toBeVisible();
    await page.getByTestId("pairing-code-input").fill(makePairingCode());
    await expect(page.getByTestId("pairing-preview-card")).toBeVisible();
    await page.getByTestId("pairing-drawer-close").click();

    const domHasSecret = await page.evaluate(() => {
      const txt = document.body.innerText;
      const html = document.documentElement.outerHTML;
      return (
        txt.includes("BMOCK_SECRET_HPKE_PUBKEY_DO_NOT_LEAK_DOM_9999") ||
        html.includes("BMOCK_SECRET_HPKE_PUBKEY_DO_NOT_LEAK_DOM_9999") ||
        /\bpt_[0-9a-f]{16,}/i.test(txt) ||
        /\bpt_[0-9a-f]{16,}/i.test(html)
      );
    });
    expect(domHasSecret).toBe(false);

    // 已配对设备按角色分级撤销确认弹窗（先取消再确认撤销 dev_notifier_beta）
    await page.getByTestId("device-revoke-btn-dev_notifier_beta").click();
    await expect(page.getByTestId("device-revoke-confirm-dialog")).toBeVisible();
    await page.getByTestId("device-revoke-cancel").click();
    await expect(page.getByTestId("device-revoke-confirm-dialog")).toHaveCount(0);
    await page.getByTestId("device-revoke-btn-dev_notifier_beta").click();
    await page.getByTestId("device-revoke-confirm").click();
    await expect
      .poll(() =>
        page.evaluate(() =>
          (window.__aurigaMockHost?.getCommandCalls() ?? []).some(
            (c) => c.action === "device_revoke",
          ),
        ),
      )
      .toBe(true);

    // 5.3 Harnesses 标签：极简四要素卡片、开关触发 harness_config_update、.cmd/.bat 拦截，且零并发池/熔断/合规横幅
    await page.getByTestId("settings-nav-harnesses").click();
    await expect(page.getByTestId("harness-card-codex")).toBeVisible();
    await expect(page.getByTestId("harness-card-agy")).toBeVisible();
    await expect(page.getByTestId("harness-card-pi")).toBeVisible();
    await expect(page.getByTestId("global-concurrency-card")).toHaveCount(0);
    await expect(page.getByTestId("pool-stepper")).toHaveCount(0);
    await expect(page.getByTestId("agy-single-tenant-advisory")).toHaveCount(0);
    await expect(page.locator('[data-testid^="harness-inline-circuit-"]')).toHaveCount(0);

    await page.getByTestId("harness-toggle-agy").click();
    await expect
      .poll(() =>
        page.evaluate(() => {
          const calls = window.__aurigaMockHost?.getCommandCalls() ?? [];
          const last = [...calls].reverse().find((c) => c.action === "harness_config_update");
          return last?.payload as Record<string, unknown> | undefined;
        }),
      )
      .toEqual({
        harnessId: "agy",
        enabled: false,
        customProgram: null,
        defaultPermissionMode: null,
      });

    // 5.3b Issue #358：PolicyTab 不再存在全局 4 档权限预设；HarnessesTab 为 codex 独立配置并持久化，新建会话按驱动准确回填
    await page.getByTestId("settings-nav-policy").click();
    await expect(page.getByTestId("settings-tab-policy")).toBeVisible();
    await expect(page.locator('[data-testid^="policy-preset-"]')).toHaveCount(0);
    await expect(page.getByTestId("policy-default-worktree-toggle")).toBeVisible();

    await page.getByTestId("settings-nav-harnesses").click();
    await page.getByTestId("harness-toggle-agy").click();
    if ((await page.getByTestId("harness-custom-program-codex").count()) === 0) {
      await page.getByTestId("harness-expand-codex").click();
    }
    await expect(page.getByTestId("harness-permission-section-codex")).toBeVisible();
    await expect(page.getByTestId("harness-permission-option-codex-default")).toHaveCount(0);
    await expect(page.getByTestId("harness-permission-section-codex")).not.toContainText("跟随驱动默认");
    await expect(page.getByTestId("harness-permission-option-codex-workspace-write")).toHaveAttribute(
      "data-active",
      "true",
    );
    await page.getByTestId("harness-permission-option-codex-read-only").click();
    await page.getByTestId("harness-save-program-codex").click();
    await expect(page.getByTestId("harness-default-perm-badge-codex")).toContainText("read-only");

    await page.getByTestId("harness-expand-pi").click();
    await expect(page.getByTestId("harness-permission-section-pi")).toHaveCount(0);

    await page.getByTestId("harness-expand-codex").click();
    await expect(page.getByTestId("harness-custom-program-codex")).toBeVisible();

    await expect(page.getByTestId("harness-expand-codex")).toBeVisible();
    if ((await page.getByTestId("harness-custom-program-codex").count()) === 0) {
      await page.getByTestId("harness-expand-codex").click();
    }
    await page.getByTestId("harness-custom-program-codex").fill("C:\\bad\\codex.cmd");
    await expect(page.getByTestId("harness-program-error-codex")).toBeVisible();
    await expect(page.getByTestId("harness-save-program-codex")).toBeDisabled();

    // 5.4 Appearance 标签切至 daylight 验证 <html data-theme="daylight"> 再切回 obsidian
    await page.getByTestId("settings-nav-appearance").click();
    await page.getByTestId("appearance-theme-daylight").click();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "daylight");
    await page.getByTestId("appearance-theme-obsidian").click();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "obsidian");

    // 5.5 维护与诊断标签：精简 host_doctor、存储账单瘦身与相对拦截/物理绝对路径备份
    await page.getByTestId("settings-nav-diagnostics").click();
    await page.getByTestId("diag-run-doctor-btn").click();
    await expect(page.getByTestId("diag-doctor-report")).toBeVisible();
    const diagReportText = await page.getByTestId("diag-doctor-report").innerText();
    expect(diagReportText).toContain("Harness[codex]: enabled=");
    expect(diagReportText).not.toContain("concurrency=");
    expect(diagReportText).not.toContain("circuit=");
    expect(diagReportText).not.toContain("advisory=");

    const forbiddenBackendCalls = await page.evaluate(() =>
      (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
        (c) => c.action === "host_concurrency_update" || c.action === "harness_circuit_reset",
      ).length,
    );
    expect(forbiddenBackendCalls).toBe(0);
    await page.getByTestId("diag-storage-compact-open-btn").click();
    await page.getByTestId("diag-compact-confirm").click();
    await expect(page.getByTestId("diag-compact-result")).toBeVisible();

    await page.getByTestId("diag-backup-path-input").fill("./relative/bad.auribak");
    await page.getByTestId("diag-backup-create-btn").click();
    await expect(page.getByTestId("diag-backup-error")).toBeVisible();

    await page.getByTestId("diag-backup-path-input").fill("C:\\temp\\auriga-e2e.auribak");
    await page.getByTestId("diag-backup-create-btn").click();
    await expect(page.getByTestId("diag-backup-result")).toBeVisible();
    await expect(page.getByTestId("diag-backup-restore-cmd")).toContainText("auriga-e2e.auribak");

    await page.getByTestId("settings-close-btn").click();

    // 验证新建会话弹窗切换驱动时准确回填各驱动独立配置/原生默认权限模式
    await page.getByTestId("sidebar-header-new-session").click();
    await expect(page.getByTestId("modal-new-session")).toBeVisible();
    await expect(page.getByTestId("new-session-permission-trigger")).toContainText("read-only");
    await page.getByTestId("new-session-harness-agy").click();
    await expect(page.getByTestId("new-session-permission-trigger")).toContainText("受控审批");
    await page.getByTestId("new-session-harness-pi").click();
    await expect(page.getByTestId("new-session-permission-field")).toHaveCount(0);
    await page.getByTestId("new-session-cancel").click();

    // 5.6 ⌘K / Ctrl+K 命令中心跳转已归档会话自动切至 archived 筛选
    const modK = process.platform === "darwin" ? "Meta+k" : "Control+k";
    await page.keyboard.press(modK);
    await expect(page.getByTestId("command-center-modal")).toBeVisible();
    await page.getByTestId("command-center-input").fill("已归档旧会话");
    await expect(page.locator('[data-testid^="cmd-item-"]').first()).toContainText(
      "已归档旧会话",
    );
    await page.getByTestId("command-center-input").press("Enter");
    await expect(page.getByTestId("command-center-modal")).toHaveCount(0);
    await expect(page.getByTestId("conv-session-title")).toContainText("已归档旧会话");

    // 5.7 remote_client 权限裁剪（隐藏网关/Harnesses/备份、开放存储瘦身）与 local_admin 直达运维视图
    await page.goto("/?scope=remote_client");
    await page.getByTestId("sidebar-open-settings").click();
    await expect(page.getByTestId("local-gateway-section")).toHaveCount(0);
    await expect(page.getByTestId("settings-nav-harnesses")).toHaveCount(0);
    await expect(page.getByTestId("settings-nav-diagnostics")).toBeVisible();
    await page.getByTestId("settings-nav-diagnostics").click();
    await expect(page.getByTestId("diag-storage-path-hidden")).toBeVisible();
    await expect(page.getByTestId("diag-backup-card")).toHaveCount(0);
    await page.getByTestId("diag-storage-compact-open-btn").click();
    await page.getByTestId("diag-compact-confirm").click();
    await expect(page.getByTestId("diag-compact-result")).toBeVisible();

    await page.goto("/?scope=local_admin");
    await expect(page.getByTestId("local-admin-landing-view")).toBeVisible();
    await expect(page.getByTestId("local-admin-landing-view")).toContainText("Harness 驱动配置");
    await page.getByTestId("admin-open-settings-env-btn").click();
    await expect(page.getByTestId("local-gateway-section")).toBeVisible();

    await assertShellBoundsAndInvariants(page);
    guards.assertZeroErrors();
  });

  test("Scenario 6: 390×600 窄视口响应式抽屉自适应与超宽注入零溢出回归", async ({ page }) => {
    const guards = attachErrorGuards(page);
    await installMockBlobRoutes(page);
    await page.setViewportSize({ width: 390, height: 600 });
    await page.goto("/");

    // 窄视口下左栏默认抽屉收起，右栏切换按钮隐藏；点左开关弹出抽屉
    await expect(page.getByTestId("aw-left-sidebar")).toHaveCount(0);
    await expect(page.getByTestId("aw-toggle-right-btn")).toHaveCount(0);
    await assertShellBoundsAndInvariants(page);

    await page.getByTestId("aw-toggle-sidebar-btn").click();
    await expect(page.getByTestId("aw-left-sidebar")).toBeVisible();
    await assertShellBoundsAndInvariants(page);

    await page.keyboard.press("Escape");
    await expect(page.getByTestId("aw-left-sidebar")).toHaveCount(0);

    // 注入超宽连续字符确认时间线容器横向与整页零溢出
    await page.evaluate(() => {
      window.__aurigaMockHost?.injectWideOverflowSamples("sess-alpha");
    });
    await assertShellBoundsAndInvariants(page);

    guards.assertZeroErrors();
  });

  test("Scenario 7: 多节点异构能力切换、远程零历史会话与禁用驱动过滤/拦截回归", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await installMockBlobRoutes(page);
    await page.setViewportSize({ width: 1280, height: 800 });

    // 7.1 多节点异构能力切换与防跨节点污染
    await page.goto("/?multinode=1");
    await expect(page.getByTestId("sidebar-node-auriga-preview")).toBeVisible();
    await expect(page.getByTestId("sidebar-node-remote-gpu-1")).toBeVisible();

    await page.getByTestId("sidebar-header-new-session").click();
    await expect(page.getByTestId("modal-new-session")).toBeVisible();

    // 本机节点显示全部已启用驱动与本机模型/权限
    await expect(page.getByTestId("new-session-harness-codex")).toBeVisible();
    await expect(page.getByTestId("new-session-harness-agy")).toBeVisible();
    await expect(page.getByTestId("new-session-harness-pi")).toBeVisible();
    await page.getByTestId("new-session-model-trigger").click();
    await expect(page.getByTestId("new-session-model-option-gpt-5-codex")).toBeVisible();
    await page.keyboard.press("Escape");

    // 切换至远程节点 remote-gpu-1：已禁用的 agy 被过滤，模型与权限精准切换为远端异构枚举
    await page.getByTestId("new-session-node-remote-gpu-1").click();
    await expect(page.getByTestId("new-session-harness-agy")).toHaveCount(0);
    await expect(page.getByTestId("new-session-harness-codex")).toBeVisible();
    await expect(page.getByTestId("new-session-harness-pi")).toBeVisible();

    await page.getByTestId("new-session-model-trigger").click();
    await expect(page.getByTestId("new-session-model-option-gpu-codex-v2")).toBeVisible();
    await expect(page.getByTestId("new-session-model-option-gpu-codex-mini")).toBeVisible();
    await expect(page.getByTestId("new-session-model-option-gpt-5-codex")).toHaveCount(0);
    await page.getByTestId("new-session-model-option-gpu-codex-mini").click();

    await page.getByTestId("new-session-permission-trigger").click();
    await expect(page.getByTestId("new-session-permission-option-remote-read-only")).toBeVisible();
    await expect(page.getByTestId("new-session-permission-option-remote-supervised")).toBeVisible();
    await page.getByTestId("new-session-permission-option-remote-read-only").click();

    await page.getByTestId("new-session-dir-input").fill("/srv/gpu-train");
    await page.getByTestId("new-session-title-input").fill("Remote GPU Heterogeneous Session");
    await page.getByTestId("new-session-submit").click();
    await expect(page.getByTestId("modal-new-session")).toHaveCount(0);
    await expect(page.getByTestId("conv-session-title")).toContainText(
      "Remote GPU Heterogeneous Session",
    );

    const remoteCreateCall = await page.evaluate(() => {
      const calls = window.__aurigaMockHost?.getCommandCalls() ?? [];
      return [...calls]
        .reverse()
        .find((c) => c.action === "session_create" && c.nodeId === "remote-gpu-1");
    });
    expect((remoteCreateCall?.payload as Record<string, unknown> | undefined)?.harnessId).toBe(
      "codex",
    );
    expect((remoteCreateCall?.payload as Record<string, unknown> | undefined)?.model).toBe(
      "gpu-codex-mini",
    );
    expect((remoteCreateCall?.payload as Record<string, unknown> | undefined)?.permissionMode).toBe(
      "remote-read-only",
    );

    // 7.2 多节点环境下远程节点零历史会话时：左栏常驻展示在线空节点，点击可新建且不残留本机路径
    await page.evaluate(() => window.localStorage.removeItem("auriga.desktop.nodeRecentWorkspaces.v1"));
    await page.goto("/?multinode=1&remoteEmptySessions=1");
    await expect(page.getByTestId("workbench-sidebar")).toBeVisible();
    await expect(page.getByTestId("startup-mode-dialog")).toHaveCount(0);
    await expect(page.getByTestId("sidebar-node-remote-gpu-1")).toBeVisible();
    await expect(page.getByTestId("sidebar-node-empty-remote-gpu-1")).toBeVisible();
    await page.getByTestId("activity-bar-mode-archived").click();
    await expect(page.getByTestId("sidebar-node-remote-gpu-1")).toHaveCount(0);
    await page.getByTestId("activity-bar-mode-hierarchy").click();
    await page.getByTestId("sidebar-filter-all").click();
    await expect(page.getByTestId("sidebar-node-remote-gpu-1")).toBeVisible();
    await page.getByTestId("sidebar-node-new-remote-gpu-1").click();
    await expect(page.getByTestId("modal-new-session")).toBeVisible();
    await expect(page.getByTestId("new-session-dir-input")).toHaveValue("");
    await expect(page.getByTestId("new-session-harness-agy")).toHaveCount(0);
    await expect(page.getByTestId("new-session-harness-codex")).toBeVisible();
    await expect(page.getByTestId("new-session-model-trigger")).toBeVisible();
    await expect(page.getByTestId("new-session-permission-trigger")).toBeVisible();
    await page.getByTestId("new-session-dir-input").fill("/srv/remote-zero");
    await page.getByTestId("new-session-title-input").fill("Remote Zero History");
    await page.getByTestId("new-session-submit").click();
    await expect(page.getByTestId("modal-new-session")).toHaveCount(0);
    await expect(page.getByTestId("sidebar-node-remote-gpu-1")).toBeVisible();
    await expect(page.getByTestId("conv-session-title")).toContainText("Remote Zero History");

    // 7.3 在设置中心禁用 codex 后自动顺延；禁用全部驱动后拦截提交并引导前往设置
    await page.goto("/");
    await page.getByTestId("sidebar-open-settings").click();
    await page.getByTestId("settings-nav-harnesses").click();
    await page.getByTestId("harness-toggle-codex").click();
    await expect(page.getByTestId("harness-card-codex")).toContainText("已停用");
    await page.getByTestId("settings-close-btn").click();

    await page.getByTestId("sidebar-header-new-session").click();
    await expect(page.getByTestId("modal-new-session")).toBeVisible();
    await expect(page.getByTestId("new-session-harness-codex")).toHaveCount(0);
    await expect(page.getByTestId("new-session-harness-pi")).toHaveClass(/is-active/);
    await expect(page.getByTestId("new-session-harness-agy")).toBeVisible();
    await page.getByTestId("new-session-cancel").click();

    await page.getByTestId("sidebar-open-settings").click();
    await page.getByTestId("settings-nav-harnesses").click();
    await page.getByTestId("harness-toggle-agy").click();
    await page.getByTestId("harness-toggle-pi").click();
    await expect(page.getByTestId("harness-card-pi")).toContainText("已停用");
    await page.getByTestId("settings-close-btn").click();

    await page.getByTestId("sidebar-header-new-session").click();
    await expect(page.getByTestId("new-session-no-harness-alert")).toBeVisible();
    await expect(page.getByTestId("new-session-submit")).toBeDisabled();
    await page.getByTestId("new-session-open-harness-settings").click();
    await expect(page.getByTestId("modal-new-session")).toHaveCount(0);
    await expect(page.getByTestId("harness-card-codex")).toBeVisible();

    await page.getByTestId("settings-close-btn").click();
    await assertShellBoundsAndInvariants(page);
    guards.assertZeroErrors();
  });

  test("Scenario 8 (Issue #361): 多节点切远程会话保留设置本机管控、⌘, 快捷键、4 档外观与阅读列宽、⌘K 高频动作与筛选联动", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await installMockBlobRoutes(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?multinode=1");

    // 8.1 切到远程节点会话后使用 ⌘, / Ctrl+, 打开设置中心，验证本机管控入口完整保留
    await page.getByTestId("sidebar-session-select-sess-gpu-1").click();
    await expect(page.getByTestId("conv-session-title")).toContainText("远端多节点训练会话");

    const modComma = process.platform === "darwin" ? "Meta+," : "Control+,";
    await page.keyboard.press(modComma);
    await expect(page.getByTestId("settings-modal")).toBeVisible();
    await expect(page.getByTestId("settings-scope-pill")).toHaveText("local_owner");
    await expect(page.getByTestId("env-shutdown-local-btn")).toBeVisible();
    await expect(page.getByTestId("local-gateway-section")).toBeVisible();
    await expect(page.getByTestId("settings-nav-harnesses")).toBeVisible();
    await page.getByTestId("settings-nav-harnesses").click();
    await expect(page.getByTestId("harness-card-codex")).toBeVisible();

    await page.getByTestId("settings-nav-diagnostics").click();
    await expect(page.getByTestId("diag-doctor-card")).toBeVisible();
    await expect(page.getByTestId("diag-backup-card")).toBeVisible();
    // 远程存储节点隐藏物理路径，切回本机存储节点恢复显式物理路径
    await page.getByTestId("diag-storage-node-remote-gpu-1").click();
    await expect(page.getByTestId("diag-storage-path-hidden")).toBeVisible();
    await page.getByTestId("diag-storage-node-auriga-preview").click();
    await expect(page.getByTestId("diag-storage-host-path")).toBeVisible();

    // 8.2 外观页三色圆点、4 档展示模式（zen 无损同步至画布顶栏）与阅读列宽（920px 持久化）
    await page.getByTestId("settings-nav-appearance").click();
    for (const theme of ["obsidian", "slate", "daylight"] as const) {
      await expect(page.getByTestId(`appearance-theme-swatches-${theme}`)).toBeVisible();
    }
    await expect(page.getByTestId("appearance-density-zen")).toBeVisible();
    await page.getByTestId("appearance-density-zen").click();
    await page.getByTestId("appearance-width-920").click();
    await expect
      .poll(() =>
        page.evaluate(() =>
          document.documentElement.style.getPropertyValue("--aw-reading-max-width"),
        ),
      )
      .toBe("920px");

    // 再次按下 ⌘, / Ctrl+, 关闭设置中心并校验画布无损同步为 zen
    await page.keyboard.press(modComma);
    await expect(page.getByTestId("settings-modal")).toHaveCount(0);
    await expect(page.getByTestId("conversation-canvas")).toHaveAttribute("data-display-mode", "zen");

    // 刷新页面验证阅读列宽持久化生效
    await page.reload();
    await expect
      .poll(() =>
        page.evaluate(() =>
          document.documentElement.style.getPropertyValue("--aw-reading-max-width"),
        ),
      )
      .toBe("920px");

    // 8.3 ⌘K 命令面板：底部提示栏、新增高频动作与跨节点/跨归档跳转自动放宽左栏筛选
    const modK = process.platform === "darwin" ? "Meta+k" : "Control+k";
    await page.keyboard.press(modK);
    await expect(page.getByTestId("command-center-modal")).toBeVisible();
    await expect(page.getByTestId("command-center-footer")).toBeVisible();
    await expect(page.getByTestId("cmd-item-act:new")).toBeVisible();
    await expect(page.getByTestId("cmd-item-act:fork")).toBeVisible();
    await expect(page.getByTestId("cmd-item-act:toggle-right")).toBeVisible();
    await expect(page.getByTestId("cmd-item-density:zen")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("command-center-modal")).toHaveCount(0);

    // 锁定单节点筛选并切至归档箱视图，再经 ⌘K 跨节点跳回本机活跃会话 sess-alpha
    await page.getByTestId("sidebar-node-scope-trigger").click();
    await page.getByTestId("sidebar-scope-option-remote-gpu-1").click();
    await page.getByTestId("activity-bar-mode-archived").click();
    await expect(page.getByTestId("sidebar-session-select-sess-alpha")).toHaveCount(0);

    await page.keyboard.press(modK);
    await expect(page.getByTestId("command-center-modal")).toBeVisible();

    // 跨节点跳转回本机活跃会话 sess-alpha，自动从 remote-gpu-1 / archived 放宽至 all 并恢复常规视图
    await page.getByTestId("command-center-input").fill("Alpha 工作台集成会话");
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("command-center-modal")).toHaveCount(0);
    await expect(page.getByTestId("conv-session-title")).toContainText("Alpha 工作台集成会话");
    await expect(page.getByTestId("sidebar-node-auriga-preview")).toBeVisible();
    await expect(page.getByTestId("sidebar-session-select-sess-alpha")).toBeVisible();
    await expect(page.getByTestId("activity-bar-mode-hierarchy")).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    // 经 ⌘K 跳转 [已归档] 会话时自动切换至 Activity Bar 归档箱视图，再跳回活跃会话恢复
    await page.keyboard.press(modK);
    await page.getByTestId("command-center-input").fill("[已归档]");
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("sidebar-archived-header")).toBeVisible();
    await expect(page.getByTestId("activity-bar-mode-archived")).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    await page.keyboard.press(modK);
    await page.getByTestId("command-center-input").fill("Alpha 工作台集成会话");
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("activity-bar-mode-hierarchy")).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    // 执行 ⌘K 切换右栏与新建会话动作
    await page.keyboard.press(modK);
    await page.getByTestId("command-center-input").fill("切换右侧文件与子 Agent 面板");
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("aw-right-panel")).toHaveCount(0);
    await page.keyboard.press(modK);
    await page.getByTestId("command-center-input").fill("切换右侧文件与子 Agent 面板");
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("aw-right-panel")).toBeVisible();

    await page.keyboard.press(modK);
    await page.getByTestId("command-center-input").fill("新建项目会话");
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("modal-new-session")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("modal-new-session")).toHaveCount(0);

    // 8.4 验证 remote_client 权限裁剪继续严格生效
    await page.goto("/?scope=remote_client&multinode=1");
    await page.keyboard.press(modComma);
    await expect(page.getByTestId("settings-modal")).toBeVisible();
    await expect(page.getByTestId("settings-nav-harnesses")).toHaveCount(0);
    await expect(page.getByTestId("local-gateway-section")).toHaveCount(0);
    await page.getByTestId("settings-nav-diagnostics").click();
    await expect(page.getByTestId("diag-doctor-card")).toHaveCount(0);
    await expect(page.getByTestId("diag-backup-card")).toHaveCount(0);
    await page.keyboard.press(modComma);
    await expect(page.getByTestId("settings-modal")).toHaveCount(0);

    await assertShellBoundsAndInvariants(page);
    guards.assertZeroErrors();
  });

  test("Scenario 9 (Issue #367): 外部预览顶部青色横幅一键登记接管、远程客户端视角及 390×600 窄视口零溢出", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await installMockBlobRoutes(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/");

    const aurigaDirKey = "auriga-preview::D:/Workspace/Auriga";
    await expect(page.locator('[data-testid^="dir-load-external-"]')).toHaveCount(0);
    await openExternalSessionsModal(page, aurigaDirKey);
    await expect(page.getByTestId(`dir-external-more-${aurigaDirKey}`)).toBeVisible();
    await page.getByTestId(`dir-external-more-${aurigaDirKey}`).click();
    await expect(page.getByTestId("dir-external-item-ext-nat-page2")).toBeVisible();

    await page.getByTestId("dir-external-item-ext-nat-page2").click();
    await expect(page.getByTestId("external-preview-canvas")).toBeVisible();
    await expect(page.getByTestId("external-preview-header").locator("svg")).toHaveCount(4);

    // 验证工具代码块具备高度封顶样式（<= 220px）
    const toolCodeMaxHeight = await page
      .getByTestId("external-preview-code-2")
      .evaluate((el) => getComputedStyle(el).maxHeight);
    expect(toolCodeMaxHeight).toBe("220px");

    // 切换为 390×600 窄视口核实外部预览顶栏、青色横幅与 Markdown 卡片零溢出
    await page.setViewportSize({ width: 390, height: 600 });
    await expect(page.getByTestId("aw-left-sidebar")).toHaveCount(0);
    await expect(page.getByTestId("external-preview-banner")).toBeVisible();
    await assertShellBoundsAndInvariants(page);

    // 切回标准视口，直接点击顶部青色横幅「登记并接管」一键登记并切入正式受管会话
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.getByTestId("external-preview-register-btn").click();
    await expect(page.getByTestId("conversation-canvas")).toBeVisible();
    await expect(page.getByTestId("external-preview-canvas")).toHaveCount(0);
    await expect(page.getByTestId("inspector-panel")).toBeVisible();

    const adoptCall = await page.evaluate(() => {
      const calls = window.__aurigaMockHost?.getCommandCalls() ?? [];
      return [...calls].reverse().find((c) => c.action === "external_session_prompt") ?? null;
    });
    expect((adoptCall?.payload as { text?: unknown } | undefined)?.text).toBeNull();

    // 重新从目录菜单打开外部列表弹窗点击未登记会话，验证顶部青色横幅「返回常规会话」按钮可退出预览态
    await openExternalSessionsModal(page, aurigaDirKey);
    await expect(page.getByTestId("dir-external-item-ext-nat-xss")).toBeVisible();
    await page.getByTestId("dir-external-item-ext-nat-xss").click();
    await expect(page.getByTestId("external-preview-canvas")).toBeVisible();
    await page.getByTestId("leave-external-preview-btn").click();
    await expect(page.getByTestId("external-preview-canvas")).toHaveCount(0);
    await expect(page.getByTestId("conversation-canvas")).toBeVisible();

    // 在 remote_client 授权视角下验证外部预览顶栏上下文、青色只读横幅与一键「登记并接管」可用
    await page.goto("/?scope=remote_client");
    await openExternalSessionsModal(page, aurigaDirKey);
    await expect(page.getByTestId("dir-external-item-ext-nat-xss")).toBeVisible();
    await page.getByTestId("dir-external-item-ext-nat-xss").click();
    await expect(page.getByTestId("external-preview-canvas")).toBeVisible();
    await expect(page.getByTestId("external-preview-workspace")).toContainText("D:/Workspace/Auriga");
    await expect(page.getByTestId("external-preview-register-btn")).toBeEnabled();

    await assertShellBoundsAndInvariants(page);
    guards.assertZeroErrors();
  });

  test("Scenario 10 (Issue #362): 多节点在线空节点展示、底栏诚实驱动摘要、切节点路径隔离、图标对齐与外部预览下常规右键 Fork", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await installMockBlobRoutes(page);
    await page.setViewportSize({ width: 1280, height: 800 });

    // 10.1 在线 0 会话远程节点常驻展示与节点行新建预选 + 顶栏精简移除重复漏斗按钮（#401）
    await page.goto("/?multinode=1&remoteEmptySessions=1");
    await expect(page.getByTestId("sidebar-node-remote-gpu-1")).toBeVisible();
    await expect(page.getByTestId("sidebar-node-empty-remote-gpu-1")).toContainText(
      "暂无会话，点击右上角在此节点新建",
    );
    await expect(page.getByTestId("sidebar-toggle-search")).toHaveCount(0);

    await page.getByTestId("sidebar-node-new-remote-gpu-1").click();
    await expect(page.getByTestId("modal-new-session")).toBeVisible();
    await expect(page.getByTestId("new-session-node-remote-gpu-1")).toHaveClass(/is-active/);
    await expect(page.getByTestId("new-session-dir-input")).toHaveValue("");

    // 10.2 本机与远程节点来回切换：路径隔离清理 + 远程新建记忆按 nodeId 隔离
    await page.getByTestId("new-session-node-auriga-preview").click();
    const localPresetPath = await page.getByTestId("new-session-dir-input").inputValue();
    expect(localPresetPath.length).toBeGreaterThan(0);
    await page.getByTestId("new-session-node-remote-gpu-1").click();
    await expect(page.getByTestId("new-session-dir-input")).toHaveValue("");
    await expect(page.locator(`[data-testid="modal-new-session"] button:has-text("${localPresetPath}")`)).toHaveCount(0);

    await page.getByTestId("new-session-dir-input").fill("/srv/remote-recent");
    await page.getByTestId("new-session-title-input").fill("Remote Recent Path Session");
    await page.getByTestId("new-session-submit").click();
    await expect(page.getByTestId("modal-new-session")).toHaveCount(0);
    await expect(page.getByTestId("conv-session-title")).toContainText(
      "Remote Recent Path Session",
    );

    // 新建后再开弹窗切换本机与远程节点，确认各自记住专属近期路径互不串用
    await page.getByTestId("sidebar-header-new-session").click();
    await expect(page.getByTestId("modal-new-session")).toBeVisible();
    await expect(page.getByTestId("new-session-dir-input")).toHaveValue("/srv/remote-recent");
    await page.getByTestId("new-session-node-auriga-preview").click();
    await expect(page.getByTestId("new-session-dir-input")).toHaveValue(localPresetPath);
    await page.getByTestId("new-session-node-remote-gpu-1").click();
    await expect(page.getByTestId("new-session-dir-input")).toHaveValue("/srv/remote-recent");
    await page.getByTestId("new-session-cancel").click();

    // 10.3 #398 底栏移除常驻摘要，全在线且驱动配置未异常时保持留白（配置拉取失败亦不误报），全禁驱动时按需告警
    await page.goto("/?multinode=1");
    await expect(page.getByTestId("sidebar-footer-node")).toHaveCount(0);
    await expect(page.getByTestId("sidebar-footer-drivers")).toHaveCount(0);
    await expect(page.getByTestId("sidebar-footer-alert")).toHaveCount(0);
    await page.getByTestId("sidebar-session-select-sess-gpu-1").click();
    await expect(page.getByTestId("sidebar-footer-alert")).toHaveCount(0);

    await page.goto("/?multinode=1&remoteHarnessListFail=1");
    await expect(page.getByTestId("sidebar-footer-alert")).toHaveCount(0);
    await page.getByTestId("sidebar-session-select-sess-gpu-1").click();
    await expect(page.getByTestId("sidebar-footer-alert")).toHaveCount(0);

    // 在设置中心禁用全部本机驱动后，底栏按需展示「未启用驱动」告警；重新启用后恢复留白
    await page.getByTestId("sidebar-open-settings").click();
    await page.getByTestId("settings-nav-harnesses").click();
    await page.getByTestId("harness-toggle-codex").click();
    await page.getByTestId("harness-toggle-pi").click();
    await page.getByTestId("harness-toggle-agy").click();
    await page.getByTestId("settings-close-btn").click();
    await expect(page.getByTestId("sidebar-footer-alert")).toContainText("未启用驱动");

    await page.getByTestId("sidebar-open-settings").click();
    await page.getByTestId("settings-nav-harnesses").click();
    await page.getByTestId("harness-toggle-codex").click();
    await page.getByTestId("settings-close-btn").click();
    await expect(page.getByTestId("sidebar-footer-alert")).toHaveCount(0);

    // 10.4 外部只读预览期间右键/三点菜单操作左栏常规会话仍可直接 Fork 并退出预览
    const firstDirToggle = page
      .locator('[data-testid="sidebar-node-auriga-preview"] [data-testid^="sidebar-dir-toggle-"]')
      .first();
    const dirTestId = await firstDirToggle.getAttribute("data-testid");
    const dirKey = dirTestId!.replace("sidebar-dir-toggle-", "");
    await openExternalSessionsModal(page, dirKey);
    const firstExtItem = page.locator('[data-testid^="dir-external-item-"]').first();
    await expect(firstExtItem).toBeVisible();
    await firstExtItem.click();
    await expect(page.getByTestId("external-preview-canvas")).toBeVisible();

    await page.getByTestId("sidebar-session-menu-sess-alpha").click();
    await expect(page.getByTestId("context-menu-fork")).toBeEnabled();
    await page.getByTestId("context-menu-fork").click();
    await expect(page.getByTestId("modal-fork-session")).toBeVisible();
    await expect(page.getByTestId("fork-external-locked-alert")).toHaveCount(0);
    await expect(page.getByTestId("fork-submit-btn")).toBeEnabled();
    await expect(page.getByTestId("external-preview-canvas")).toHaveCount(0);
    await page.getByTestId("fork-cancel-btn").click();

    await assertShellBoundsAndInvariants(page);
    guards.assertZeroErrors();
  });

  test("Scenario 11 (Issue #365): 对话居中列宽对齐、三色提醒条、@引用跳行、重新编辑回退立即重发、空态 Quick Starter 与归档横幅", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await installMockBlobRoutes(page);
    await page.setViewportSize({ width: 1440, height: 860 });
    await page.goto("/");

    await expect(page.getByTestId("conversation-canvas")).toBeVisible();
    await expect(page.getByTestId("timeline-view")).toBeVisible();

    // 11.1 宽屏下时间线 .tl-list 与底部输入坞 .awc-wrapper 左右居中列宽严格对齐
    const alignment = await page.evaluate(() => {
      const tl = document.querySelector('[data-testid="timeline-view"]');
      const composer = document.querySelector(".awc-wrapper");
      if (!tl || !composer) return null;
      const r1 = tl.getBoundingClientRect();
      const r2 = composer.getBoundingClientRect();
      return {
        tlWidth: r1.width,
        composerWidth: r2.width,
        leftDiff: Math.abs(r1.left - r2.left),
        widthDiff: Math.abs(r1.width - r2.width),
      };
    });
    expect(alignment).not.toBeNull();
    expect(alignment?.tlWidth).toBeLessThanOrEqual(781);
    expect(alignment?.leftDiff).toBeLessThanOrEqual(2);
    expect(alignment?.widthDiff).toBeLessThanOrEqual(2);

    // 11.2 顶部 PendingAttentionBar 三色分级：rose（高危） -> amber（常规） -> cyan（纯待提问）
    const attentionBar = page.getByTestId("pending-attention-bar");
    await expect(attentionBar).toHaveAttribute("data-tone", "rose");

    await page
      .getByTestId("approval-option-appr-main-4-allow_once")
      .click();
    await expect(attentionBar).toHaveAttribute("data-tone", "amber");

    await page
      .getByTestId("approval-option-appr-local-cancel-approve_read")
      .click();
    await page.getByTestId("subagent-toggle-sub-sec-1").click();
    await expect(page.getByTestId("approval-option-appr-sub-2-approve_read")).toBeVisible();
    await page.getByTestId("approval-option-appr-sub-2-approve_read").click();
    await page.getByTestId("subagent-toggle-sub-nested-2").click();
    await expect(
      page.getByTestId("approval-option-appr-grandchild-1-approve_read"),
    ).toBeVisible();
    await page
      .getByTestId("approval-option-appr-grandchild-1-approve_read")
      .click();
    await expect(attentionBar).toHaveAttribute("data-tone", "cyan");
    if ((await page.getByTestId("subagent-workbench-modal").count()) > 0) {
      await page.keyboard.press("Escape");
      await expect(page.getByTestId("subagent-workbench-modal")).toHaveCount(0);
    }

    // 11.3 加载更早历史轮次露出 alpha-u0，点击「重新编辑 -> 确认回退对话并重发」自动移除旧后续记录并立即重发，草稿箱保持为空
    const input = page.getByTestId("composer-input");
    const loadOlderBtn = page.getByTestId("conv-load-older-btn");
    if ((await loadOlderBtn.count()) > 0 && (await loadOlderBtn.isVisible())) {
      await loadOlderBtn.click();
    }
    const targetItem = page
      .locator('[data-kind="user_prompt"][data-testid^="timeline-item-"]')
      .first();
    await expect(targetItem).toBeVisible();
    const firstUserKey = await targetItem.getAttribute("data-testid");
    const itemKey = (firstUserKey ?? "").replace(/^timeline-item-/, "");
    expect(itemKey.length).toBeGreaterThan(0);

    await targetItem.hover();
    await page.getByTestId(`message-revert-${itemKey}`).click();
    await page
      .getByTestId(`message-edit-textarea-${itemKey}`)
      .fill("@fixtures/medium-blob.ts:L2-L4 重新编辑后自动重发的全新提示词");
    await page.getByTestId(`message-edit-next-${itemKey}`).click();
    await page.getByTestId(`message-revert-confirm-btn-${itemKey}`).click();

    await expect(page.getByTestId("conversation-canvas")).toContainText(
      "重新编辑后自动重发的全新提示词",
    );
    await expect(page.getByTestId(`timeline-item-${itemKey}`)).toHaveCount(0);
    expect(await input.inputValue()).toBe("");
    const callsAfterRevert = await page.evaluate(() =>
      (window.__aurigaMockHost?.getCommandCalls() ?? []).map((c) => c.action),
    );
    expect(callsAfterRevert).toContain("session_revert");
    expect(callsAfterRevert.lastIndexOf("session_prompt")).toBeGreaterThan(
      callsAfterRevert.lastIndexOf("session_revert"),
    );

    // 11.4 点击气泡内 @fixtures/medium-blob.ts:L2-L4 芯片打开 CodeReviewModal 并高亮第 2~4 行
    const sentChip = page
      .locator(
        '[data-testid^="user-ref-chip-"][data-ref-spec="fixtures/medium-blob.ts:L2-L4"]',
      )
      .first();
    await expect(sentChip).toBeVisible();
    await sentChip.click();
    await expect(page.getByTestId("code-review-modal")).toBeVisible();
    await expect(page.getByTestId("code-selection-ref")).toHaveText(
      "@fixtures/medium-blob.ts:L2-L4",
    );
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("code-selection-ref")).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("code-review-modal")).toHaveCount(0);

    // 11.5 归档会话顶部横幅与「取消归档」快捷恢复
    await page.getByTestId("activity-bar-mode-archived").click();
    await page.getByTestId("sidebar-session-select-sess-archived").click();
    await expect(page.getByTestId("conv-archived-banner")).toBeVisible();
    await page.getByTestId("conv-unarchive-btn").click();
    await expect(page.getByTestId("conv-archived-banner")).toHaveCount(0);

    // 11.6 新建空会话展示工作区就绪引导卡并点击 Quick Starter 发出首条消息
    await page.getByTestId("activity-bar-mode-hierarchy").click();
    await page.getByTestId("sidebar-filter-all").click();
    await page.getByTestId("sidebar-header-new-session").click();
    await page.getByTestId("new-session-title-input").fill("Empty Starter Session");
    await page.getByTestId("new-session-dir-input").fill("D:/Workspace/Auriga");
    await page.getByTestId("new-session-submit").click();
    await expect(page.getByTestId("conv-empty-ready-card")).toBeVisible();
    await expect(page.getByTestId("conv-empty-ready-card")).toContainText(
      "项目工作区已就绪",
    );
    await page.getByTestId("conv-quick-starter-0").click();
    await expect(page.getByTestId("conv-empty-ready-card")).toHaveCount(0);
    await expect(page.getByTestId("conversation-canvas")).toContainText(
      "分析当前分支改动并补充回归测试套件",
    );

    await assertShellBoundsAndInvariants(page);

    // 11.7 390x600 窄视口防溢出
    await page.setViewportSize({ width: 390, height: 600 });
    await expect(page.getByTestId("aw-left-sidebar")).toHaveCount(0);
    await expect(page.getByTestId("aw-toggle-right-btn")).toHaveCount(0);
    await assertShellBoundsAndInvariants(page);
    guards.assertZeroErrors();
  });

  test("Scenario 12 (Issue #355): 四项联动 — Harness 默认权限 + Codex 模型对齐 + 弹窗细化报错 + 目录浏览恢复创建", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await installMockBlobRoutes(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/");

    // 1. #358 设置 -> Harness 为 codex 保存 read-only 默认权限模式
    await page.getByTestId("sidebar-open-settings").click();
    await expect(page.getByTestId("settings-modal")).toBeVisible();
    await page.getByTestId("settings-nav-harnesses").click();
    if ((await page.getByTestId("harness-custom-program-codex").count()) === 0) {
      await page.getByTestId("harness-expand-codex").click();
    }
    await expect(page.getByTestId("harness-permission-section-codex")).toBeVisible();
    await expect(page.getByTestId("harness-permission-option-codex-default")).toHaveCount(0);
    await page.getByTestId("harness-permission-option-codex-read-only").click();
    await page.getByTestId("harness-save-program-codex").click();
    await expect(page.getByTestId("harness-default-perm-badge-codex")).toContainText("read-only");
    await page.getByTestId("settings-close-btn").click();

    // 2. #357 + #358 打开新建会话弹窗，验证 Codex 真实默认模型直接选中且权限自动回填 read-only
    await page.getByTestId("sidebar-header-new-session").click();
    await expect(page.getByTestId("modal-new-session")).toBeVisible();
    await expect(page.getByTestId("new-session-model-trigger")).toContainText("gpt-5-codex");
    await expect(page.getByTestId("new-session-permission-trigger")).toContainText("read-only");

    // 3. #359 填写不存在的 ~/ 路径提交失败后，弹窗保持打开并在弹窗内回显细化错误
    await page.getByTestId("new-session-title-input").fill("Issue 355 Integrated Flow");
    await page.getByTestId("new-session-dir-input").fill("~/__nonexistent__/repo");
    await page.getByTestId("new-session-submit").click();
    await expect(page.getByTestId("modal-new-session")).toBeVisible();
    await expect(page.getByTestId("new-session-error")).toBeVisible();
    await expect(page.getByTestId("new-session-error")).toContainText("目标工作区目录不存在");

    // 4. #356 通过受控目录浏览弹窗选择有效工作区路径后，弹窗内联错误立即消失
    await page.getByTestId("new-session-browse-dir-btn").click();
    await expect(page.getByTestId("modal-directory-browser")).toBeVisible();
    await page.getByTestId("dir-browser-root-1").click();
    await page.getByTestId("dir-browser-enter-0").click();
    await page.getByTestId("dir-browser-pick-0").click();
    await expect(page.getByTestId("modal-directory-browser")).toHaveCount(0);
    await expect(page.getByTestId("new-session-dir-input")).toHaveValue("D:/Workspace/Auriga");
    await expect(page.getByTestId("new-session-error")).toHaveCount(0);

    // 5. #357 + #358 不手动修改模型直接提交创建，验证载荷为 model: null、permissionMode: "read-only" 与所选目录
    await page.getByTestId("new-session-submit").click();
    await expect(page.getByTestId("modal-new-session")).toHaveCount(0);
    await expect(page.getByTestId("conv-session-title")).toContainText("Issue 355 Integrated Flow");

    const lastCreatePayload = await page.evaluate(() => {
      const calls = window.__aurigaMockHost?.getCommandCalls() ?? [];
      const created = [...calls].reverse().find((c) => c.action === "session_create");
      return (created?.payload ?? null) as {
        workspacePath?: string;
        model?: string | null;
        permissionMode?: string | null;
      } | null;
    });
    expect(lastCreatePayload).not.toBeNull();
    expect(lastCreatePayload?.workspacePath).toBe("D:/Workspace/Auriga");
    expect(lastCreatePayload?.model).toBeNull();
    expect(lastCreatePayload?.permissionMode).toBe("read-only");

    await assertShellBoundsAndInvariants(page);
    guards.assertZeroErrors();
  });

  test("WKBN-045：目录浏览弹窗本机与远程节点统一「新建文件夹」、非法/冲突/只读提示与嵌套 Esc 退栈", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await installMockBlobRoutes(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?multinode=1");
    await expect(page.getByTestId("sidebar-header-new-session")).toBeVisible();

    await page.getByTestId("sidebar-header-new-session").click();
    await expect(page.getByTestId("modal-new-session")).toBeVisible();
    await page.getByTestId("new-session-title-input").fill("WKBN-045 New Folder Session");

    // 1. 本机节点：打开目录浏览 -> 展开新建条 -> 验证非法名拦截与嵌套 Esc 仅收起新建条
    await page.getByTestId("new-session-browse-dir-btn").click();
    await expect(page.getByTestId("modal-directory-browser")).toBeVisible();
    await page.getByTestId("dir-browser-home-btn").click();
    await page.locator('[data-dir-name="projects"]').click();
    await expect(page.getByTestId("dir-browser-current-path")).toHaveText("C:/Users/mock/projects");

    await page.getByTestId("dir-browser-new-folder-btn").click();
    await expect(page.getByTestId("dir-browser-create-bar")).toBeVisible();

    // 非法名称预校验拦截，不发出 host_create_directory 命令
    await page.getByTestId("dir-browser-create-input").fill("bad:name");
    await page.getByTestId("dir-browser-create-submit").click();
    await expect(page.getByTestId("dir-browser-create-error")).toContainText("非法字符");

    await page.getByTestId("dir-browser-create-input").fill("CON");
    await page.getByTestId("dir-browser-create-submit").click();
    await expect(page.getByTestId("dir-browser-create-error")).toContainText("系统保留设备名");

    const createCallsBeforeEsc = await page.evaluate(() => {
      const calls = window.__aurigaMockHost?.getCommandCalls() ?? [];
      return calls.filter((c) => c.action === "host_create_directory").length;
    });
    expect(createCallsBeforeEsc).toBe(0);

    // 首按 Esc 仅收起内联新建条，目录弹窗与新建会话弹窗仍打开
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("dir-browser-create-bar")).toHaveCount(0);
    await expect(page.getByTestId("modal-directory-browser")).toBeVisible();
    await expect(page.getByTestId("modal-new-session")).toBeVisible();

    // 再按 Esc 关闭目录弹窗，保留 NewSessionModal 表单输入
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("modal-directory-browser")).toHaveCount(0);
    await expect(page.getByTestId("modal-new-session")).toBeVisible();
    await expect(page.getByTestId("new-session-title-input")).toHaveValue(
      "WKBN-045 New Folder Session",
    );

    // 2. 重新打开本机目录浏览：合法新建 -> 列表即时出现 -> 重名提示 -> 直接选中回填
    await page.getByTestId("new-session-browse-dir-btn").click();
    await page.getByTestId("dir-browser-home-btn").click();
    await page.locator('[data-dir-name="projects"]').click();
    await page.getByTestId("dir-browser-new-folder-btn").click();
    await page.getByTestId("dir-browser-create-input").fill("AlphaWorkspace");
    await page.getByTestId("dir-browser-create-submit").click();

    await expect(page.getByTestId("dir-browser-create-bar")).toHaveCount(0);
    await expect(page.getByTestId("dir-browser-create-success")).toContainText("AlphaWorkspace");
    await expect(page.locator('[data-dir-name="AlphaWorkspace"]')).toBeVisible();

    // 再次尝试同目录新建重名目录 -> 展示服务端脱敏重名冲突提示
    await page.getByTestId("dir-browser-new-folder-btn").click();
    await page.getByTestId("dir-browser-create-input").fill("AlphaWorkspace");
    await page.getByTestId("dir-browser-create-submit").click();
    await expect(page.getByTestId("dir-browser-create-error")).toContainText("已存在同名");
    await page.getByTestId("dir-browser-create-cancel").click();

    // 使用列表行「选中」或刷新后再次新建的「直接选中」回填本机目录
    await page.getByTestId("dir-browser-new-folder-btn").click();
    await page.getByTestId("dir-browser-create-input").fill("PickedDirectApp");
    await page.getByTestId("dir-browser-create-submit").click();
    await expect(page.getByTestId("dir-browser-pick-created")).toBeVisible();
    await page.getByTestId("dir-browser-pick-created").click();
    await expect(page.getByTestId("modal-directory-browser")).toHaveCount(0);
    await expect(page.getByTestId("new-session-dir-input")).toHaveValue(
      "C:/Users/mock/projects/PickedDirectApp",
    );

    // 3. 切换远程节点 remote-gpu-1：验证只读目录 /srv/readonly 拒写提示，以及窄视口下新建并进入目录后选中
    await page.setViewportSize({ width: 390, height: 600 });
    await page.getByTestId("new-session-node-remote-gpu-1").click();
    await page.getByTestId("new-session-browse-dir-btn").click();
    await expect(page.getByTestId("modal-directory-browser")).toBeVisible();
    await expect(page.getByTestId("dir-browser-node-badge")).toContainText("GPU 算力节点");

    // 进入 /srv/readonly 测试无写权限错误回显
    await page.getByTestId("dir-browser-root-0").click();
    await page.locator('[data-dir-name="srv"]').click();
    await page.locator('[data-dir-name="readonly"]').click();
    await expect(page.getByTestId("dir-browser-current-path")).toHaveText("/srv/readonly");
    await page.getByTestId("dir-browser-new-folder-btn").click();
    await page.getByTestId("dir-browser-create-input").fill("blocked-dir");
    await page.getByTestId("dir-browser-create-submit").click();
    await expect(page.getByTestId("dir-browser-create-error")).toContainText("无写入权限");

    // 回到 /home/remote-dev/projects 创建新目录 -> 点击「进入目录」 -> 点击「选择当前目录」回填并提交创建会话
    await page.getByTestId("dir-browser-home-btn").click();
    await page.locator('[data-dir-name="projects"]').click();
    await expect(page.getByTestId("dir-browser-current-path")).toHaveText(
      "/home/remote-dev/projects",
    );
    await assertShellBoundsAndInvariants(page);

    await page.getByTestId("dir-browser-new-folder-btn").click();
    await page.getByTestId("dir-browser-create-input").fill("RemoteNewService");
    await page.getByTestId("dir-browser-create-submit").click();
    await expect(page.getByTestId("dir-browser-enter-created")).toBeVisible();
    await page.getByTestId("dir-browser-enter-created").click();
    await expect(page.getByTestId("dir-browser-current-path")).toHaveText(
      "/home/remote-dev/projects/RemoteNewService",
    );
    await page.getByTestId("dir-browser-confirm").click();
    await expect(page.getByTestId("modal-directory-browser")).toHaveCount(0);
    await expect(page.getByTestId("new-session-dir-input")).toHaveValue(
      "/home/remote-dev/projects/RemoteNewService",
    );

    await page.getByTestId("new-session-submit").click();
    await expect(page.getByTestId("modal-new-session")).toHaveCount(0);
    await expect(page.getByTestId("conv-session-title")).toContainText(
      "WKBN-045 New Folder Session",
    );

    await assertShellBoundsAndInvariants(page);
    guards.assertZeroErrors();
  });

  test("WKBN-046: Issue #404 顶栏状态圆点、输入坞悬浮渐隐融合、回底胶囊防碰撞与原始载荷微图标多视口回归", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await installMockBlobRoutes(page);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/?multinode=1");

    await expect(page.getByTestId("conversation-header")).toBeVisible();
    await expect(page.getByTestId("composer-dock")).toBeVisible();

    // 1. 会话顶栏：节点胶囊无多余状态圆点、存在会话状态圆点、分支胶囊无下拉箭头、长标题省略正常
    await expect(page.getByTestId("conv-node-pill").locator(".conv-node-dot")).toHaveCount(0);
    await expect(page.getByTestId("conv-session-status-dot")).toBeVisible();
    await expect(page.getByTestId("conv-topology-trigger").locator("svg")).toHaveCount(1);

    // 2. 输入坞悬浮渐隐定位与精简任务清单标题
    const dockStyle = await page.getByTestId("composer-dock").evaluate((el) => {
      const cs = getComputedStyle(el);
      return {
        position: cs.position,
        backgroundImage: cs.backgroundImage,
      };
    });
    expect(dockStyle.position).toBe("absolute");
    expect(dockStyle.backgroundImage).toContain("linear-gradient");

    await expect(page.getByTestId("composer-plan-bar")).toBeVisible();
    await expect(page.getByTestId("composer-plan-title")).toHaveText("任务清单");
    await expect(page.getByTestId("composer-plan-bar")).not.toContainText("本轮任务规划清单");

    // 3. 过程卡片无 .tl-item-inspect-row 独立占行按钮也无常驻 </> 微图标，可通过右键上下文菜单打开 RawInspectorDrawer
    await expect(page.locator(".tl-item-inspect-row")).toHaveCount(0);
    await expect(page.locator('[data-testid^="inspect-raw-"]')).toHaveCount(0);
    await page.locator('[data-item-key]').first().click({ button: "right" });
    await expect(page.getByTestId("timeline-context-menu")).toBeVisible();
    await page.locator('[data-testid^="inspect-raw-"]').first().click();
    await expect(page.getByTestId("raw-inspector-drawer")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("raw-inspector-drawer")).toHaveCount(0);

    // 4. 加载更早历史形成长滚动后，验证「最新输出」回底胶囊在任务清单栏展开前后不遮挡且滚动到底部时末尾条目完整可见
    await page.getByTestId("conv-load-older-btn").click();
    await expect(page.getByTestId("conv-load-older-btn")).toHaveCount(0);

    const viewport = page.getByTestId("conv-scroll-viewport");
    await viewport.evaluate((el) => {
      el.scrollTop = 0;
      el.dispatchEvent(new Event("scroll"));
    });

    await expect(page.getByTestId("conv-scroll-bottom-pill")).toHaveCount(1);
    await expect(page.getByTestId("conv-scroll-bottom-pill")).toBeVisible();

    const checkPillAboveDock = async () => {
      const geometry = await page.evaluate(() => {
        const pill = document.querySelector('[data-testid="conv-scroll-bottom-pill"]');
        const planBar = document.querySelector('[data-testid="composer-plan-bar"]');
        const surface = document.querySelector('[data-testid="composer-surface"]');
        if (!pill || !surface) return null;
        const pillRect = pill.getBoundingClientRect();
        const dockTop = planBar
          ? Math.min(planBar.getBoundingClientRect().top, surface.getBoundingClientRect().top)
          : surface.getBoundingClientRect().top;
        return {
          pillBottom: pillRect.bottom,
          dockTop,
        };
      });
      expect(geometry).not.toBeNull();
      expect(geometry!.pillBottom).toBeLessThanOrEqual(geometry!.dockTop + 1);
    };

    await checkPillAboveDock();
    await page.getByTestId("composer-plan-toggle").click();
    await expect(page.getByTestId("composer-plan-items")).toBeVisible();
    await checkPillAboveDock();

    // 等待 ResizeObserver 将展开后的输入坞高度同步到滚动视口 padding-bottom，再点击「最新输出」回底并验证最后条目不被输入坞压住
    await expect(async () => {
      const syncMetrics = await page.evaluate(() => {
        const vp = document.querySelector('[data-testid="conv-scroll-viewport"]');
        const dock = document.querySelector('[data-testid="composer-dock"]');
        if (!vp || !dock) return null;
        return {
          padBottom: parseFloat(getComputedStyle(vp).paddingBottom),
          dockHeight: dock.getBoundingClientRect().height,
        };
      });
      expect(syncMetrics).not.toBeNull();
      expect(syncMetrics!.padBottom).toBeGreaterThanOrEqual(syncMetrics!.dockHeight + 20);
    }).toPass({ timeout: 2000 });

    await page.getByTestId("conv-scroll-bottom-pill").click();
    await expect(page.getByTestId("conv-scroll-bottom-pill")).toHaveCount(0);

    await viewport.evaluate((el) => {
      el.scrollTop = el.scrollHeight;
      el.dispatchEvent(new Event("scroll"));
    });
    const bottomClearance = await page.evaluate(() => {
      const items = document.querySelectorAll('[data-testid="timeline-view"] .tl-item-wrap');
      const lastItem = items[items.length - 1];
      const planBar = document.querySelector('[data-testid="composer-plan-bar"]');
      const surface = document.querySelector('[data-testid="composer-surface"]');
      if (!lastItem || !surface) return null;
      const lastRect = lastItem.getBoundingClientRect();
      const interactiveTop = planBar
        ? Math.min(planBar.getBoundingClientRect().top, surface.getBoundingClientRect().top)
        : surface.getBoundingClientRect().top;
      return {
        lastBottom: lastRect.bottom,
        interactiveTop,
      };
    });
    expect(bottomClearance).not.toBeNull();
    expect(bottomClearance!.lastBottom).toBeLessThanOrEqual(bottomClearance!.interactiveTop + 2);

    // 5. 多视口（1440×900 -> 1024×700 -> 390×600）零水平溢出与控制台零报错验证
    await assertShellBoundsAndInvariants(page);

    await page.setViewportSize({ width: 1024, height: 700 });
    await expect(page.getByTestId("aw-right-panel")).toHaveCount(0);
    await assertShellBoundsAndInvariants(page);

    await page.setViewportSize({ width: 390, height: 600 });
    await expect(page.getByTestId("aw-left-sidebar")).toHaveCount(0);
    await assertShellBoundsAndInvariants(page);

    guards.assertZeroErrors();
  });

  test("#508 WHS-003 配置来源和显式启动参数", async ({ page }) => {
    const guards = attachErrorGuards(page);
    await installMockBlobRoutes(page);
    await page.goto("/?multinode=1");
    const byId = (id: string) => page.getByTestId(id);
    await expect(byId("sidebar-open-settings")).toBeVisible();
    await page.evaluate(() => window.__aurigaMockHost!.markHarnessUnintegrated("agy"));
    await byId("sidebar-open-settings").click();
    await byId("settings-nav-harnesses").click();
    const updates = () => page.evaluate(() =>
      window.__aurigaMockHost!.getCommandCalls()
        .filter((call) => call.action === "harness_config_update")
        .map((call) => call.payload),
    );
    await byId("harness-catalog-add-agy").click();
    await expect(byId("harness-card-agy")).toBeVisible();
    expect(await updates()).toEqual([{
      harnessId: "agy", enabled: true, displayName: "Antigravity (agy)",
      customProgram: null, defaultPermissionMode: null,
    }]);
    await byId("harness-expand-agy").click();
    await expect(byId("harness-card-agy")).not.toContainText("自定义接入");
    await expect(byId("harness-remove-agy")).toHaveCount(0);
    const args = byId("harness-custom-args-agy");
    await expect(args).toHaveValue("");
    const save = byId("harness-save-program-agy");
    await save.click();
    await expect.poll(updates).toHaveLength(2);
    expect((await updates())[1]).not.toHaveProperty("customArgs");
    await args.fill("acp --verbose");
    await save.click();
    await expect.poll(updates).toHaveLength(3);
    expect((await updates())[2]).toMatchObject({ customArgs: ["acp", "--verbose"] });
    await expect(args).toHaveValue("acp --verbose");
    await args.fill("");
    await save.click();
    await expect.poll(updates).toHaveLength(4);
    expect((await updates())[3]).toMatchObject({ customArgs: [] });
    await byId("harness-expand-pi").click();
    await expect(byId("harness-custom-args-pi")).toBeEditable();
    await expect(byId("harness-remove-pi")).toHaveCount(0);

    const add = byId("harness-add-custom-toggle");
    await add.click();
    await byId("harness-add-id-input").fill("demo-agent");
    await add.click();
    await expect(byId("harness-add-custom-form")).toHaveCount(0);
    expect(await updates()).toHaveLength(4);
    await add.click();
    await byId("harness-add-id-input").fill("demo-agent");
    await byId("harness-add-args-input").fill("--stdio");
    await byId("harness-add-submit-btn").click();
    await expect(byId("harness-card-demo-agent")).toContainText("自定义接入");
    expect((await updates())[4]).toMatchObject({
      harnessId: "demo-agent", source: "declarative_acp", customArgs: ["--stdio"],
    });
    await byId("harness-expand-demo-agent").click();
    await byId("harness-remove-demo-agent").click();
    await expect(byId("harness-card-demo-agent")).toHaveCount(0);
    expect(await page.evaluate(() => window.__aurigaMockHost!.getCommandCalls()
      .filter((call) => call.action === "harness_config_remove")
      .map((call) => call.payload))).toEqual([{ harnessId: "demo-agent" }]);
    guards.assertZeroErrors();
  });

  for (const scope of ["remote_client", "remote_notifier"]) {
    test(`#508 WHS-004 ${scope} 无本机管理入口`, async ({ page }) => {
      const guards = attachErrorGuards(page);
      await installMockBlobRoutes(page);
      await page.goto(`/?scope=${scope}`);
      await page.getByTestId(scope === "remote_client"
        ? "sidebar-open-settings" : "restricted-open-settings-btn").click();
      await expect(page.getByTestId("settings-modal")).toBeVisible();
      await expect(page.getByTestId("settings-nav-harnesses")).toHaveCount(0);
      await expect(page.getByTestId("settings-tab-harnesses")).toHaveCount(0);
      expect(await page.evaluate(() => window.__aurigaMockHost!.getCommandCalls()
        .filter((call) => ["harness_config_update", "harness_config_remove", "harness_reload_env"]
          .includes(call.action)))).toEqual([]);
      guards.assertZeroErrors();
    });
  }

  test("Issue #427 (P3-FE1): 空模型隐藏与缺省透传、按需集成与本机环境重载（远端保护）、10 分钟静默轻提示保活消退", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await installMockBlobRoutes(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?multinode=1");
    await expect(page.getByTestId("sidebar-header-new-session")).toBeVisible();

    // 1. D2 / D3：空模型列表时自然隐藏模型下拉框且不渲染伪默认；未改选权限模式透传 null；改选后切回默认仍传 null
    await page.evaluate(() => {
      window.__aurigaMockHost?.setHarnessCapabilitiesOverride("codex", {
        models: [],
        defaultModel: null,
      });
    });
    await page.getByTestId("sidebar-header-new-session").click();
    await expect(page.getByTestId("modal-new-session")).toBeVisible();
    await expect(page.getByTestId("new-session-model-field")).toHaveCount(0);
    await expect(page.getByTestId("new-session-permission-trigger")).toContainText(
      "workspace-write",
    );
    await page.getByTestId("new-session-title-input").fill("Empty Model Default Perm");
    await page.getByTestId("new-session-dir-input").fill("D:/Workspace/Auriga");
    await page.getByTestId("new-session-submit").click();
    await expect(page.getByTestId("modal-new-session")).toHaveCount(0);

    const emptyModelCreatePayload = await page.evaluate(() => {
      const calls = window.__aurigaMockHost?.getCommandCalls() ?? [];
      return [...calls].reverse().find((c) => c.action === "session_create")?.payload as
        | Record<string, unknown>
        | undefined;
    });
    expect(emptyModelCreatePayload?.model).toBeNull();
    expect(emptyModelCreatePayload?.permissionMode).toBeNull();

    // 恢复模型列表后重新打开弹窗：动态呈现模型下拉；将权限模式改选后再切回默认 workspace-write 仍透传 null
    await page.evaluate(() => {
      window.__aurigaMockHost?.setHarnessCapabilitiesOverride("codex", {
        models: ["gpt-5-codex", "o3"],
        defaultModel: "gpt-5-codex",
      });
    });
    await page.getByTestId("sidebar-header-new-session").click();
    await expect(page.getByTestId("new-session-model-field")).toBeVisible();
    await page.getByTestId("new-session-permission-trigger").click();
    await page.getByTestId("new-session-permission-option-read-only").click();
    await page.getByTestId("new-session-permission-trigger").click();
    await page.getByTestId("new-session-permission-option-workspace-write").click();
    await page.getByTestId("new-session-title-input").fill("Revert Perm To Default");
    await page.getByTestId("new-session-dir-input").fill("D:/Workspace/Auriga");
    await page.getByTestId("new-session-submit").click();
    await expect(page.getByTestId("modal-new-session")).toHaveCount(0);

    const revertedPermPayload = await page.evaluate(() => {
      const calls = window.__aurigaMockHost?.getCommandCalls() ?? [];
      return [...calls].reverse().find((c) => c.action === "session_create")?.payload as
        | Record<string, unknown>
        | undefined;
    });
    expect(revertedPermPayload?.model).toBeNull();
    expect(revertedPermPayload?.permissionMode).toBeNull();

    // 2. D8 / D4：10 分钟静默轻提示展示、零 D4 手动释放按钮、切会话保活、断连重连保活、收到新输出自动消退与一键中断
    await page.evaluate(() => {
      window.__aurigaMockHost?.setSessionIdleWarning(
        "sess-beta",
        { idleSecs: 605, triggeredAtMs: Date.now() - 5000 },
        { isRunning: true },
      );
    });
    await page.getByTestId("sidebar-session-select-sess-beta").click();
    await expect(page.getByTestId("turn-idle-warning-bar")).toBeVisible();
    await expect(page.getByTestId("turn-idle-warning-text")).toContainText(
      "已 10 分钟无新输出",
    );
    await expect(page.getByTestId("turn-idle-warning-cancel")).toBeVisible();
    await expect(page.locator('button:has-text("释放占用"), button:has-text("释放热线程")')).toHaveCount(
      0,
    );

    // 切往 sess-alpha 再切回 sess-beta：轻提示保活
    await page.getByTestId("sidebar-session-select-sess-alpha").click();
    await expect(page.getByTestId("turn-idle-warning-bar")).toHaveCount(0);
    await page.getByTestId("sidebar-session-select-sess-beta").click();
    await expect(page.getByTestId("turn-idle-warning-bar")).toBeVisible();

    // 触发本机断连并重连后切回 sess-beta：轻提示跨重连依然保活
    await page.evaluate(() => {
      window.__aurigaMockHost?.triggerHostDisconnect("mock network drop");
    });
    await expect(page.getByTestId("composer-reconnect-btn")).toBeVisible();
    await page.getByTestId("composer-reconnect-btn").click();
    await expect(page.getByTestId("composer-reconnect-btn")).toHaveCount(0);
    await page.getByTestId("sidebar-session-select-sess-beta").click();
    await expect(page.getByTestId("turn-idle-warning-bar")).toBeVisible();

    // 推送新输出：轻提示自动消退
    await page.evaluate(() => {
      window.__aurigaMockHost?.pushDeltaItem("sess-beta", "idle-wake-1", "新输出已到达");
    });
    await expect(page.getByTestId("turn-idle-warning-bar")).toHaveCount(0);

    // 再次触发静默预警并点击「中断」按钮触发 session_cancel
    await page.evaluate(() => {
      window.__aurigaMockHost?.setSessionIdleWarning(
        "sess-beta",
        { idleSecs: 615, triggeredAtMs: Date.now() },
        { isRunning: true },
      );
    });
    await expect(page.getByTestId("turn-idle-warning-bar")).toBeVisible();
    await page.getByTestId("turn-idle-warning-cancel").click();
    await expect
      .poll(() =>
        page.evaluate(() =>
          (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
            (c) => c.action === "session_cancel",
          ).length,
        ),
      )
      .toBeGreaterThanOrEqual(1);

    // 3. D1 / D9：设置页按需添加/移除集成、本机「重载环境并平滑重启」调用 harness_reload_env，切至远程节点时隐藏按钮并提示仅本机可用
    await page.getByTestId("sidebar-open-settings").click();
    await expect(page.getByTestId("settings-modal")).toBeVisible();
    await page.getByTestId("settings-nav-harnesses").click();
    await expect(page.getByTestId("settings-tab-harnesses")).toBeVisible();

    // 本机环境重载入口
    await expect(page.getByTestId("harness-reload-env-btn")).toBeVisible();
    await page.getByTestId("harness-reload-env-btn").click();
    await expect(page.getByTestId("harness-reload-env-result")).toBeVisible();
    await expect(page.getByTestId("harness-reload-env-result")).toContainText("环境已重载");

    // 按需添加目录驱动并支持移除
    await expect(page.getByTestId("harness-catalog-add-claude-code")).toBeVisible();
    await page.getByTestId("harness-catalog-add-claude-code").click();
    await expect(page.getByTestId("harness-card-claude-code")).toBeVisible();
    await page.getByTestId("harness-expand-claude-code").click();
    await expect(page.getByTestId("harness-remove-claude-code")).toBeVisible();
    await page.getByTestId("harness-remove-claude-code").click();
    await expect(page.getByTestId("harness-card-claude-code")).toHaveCount(0);

    // 4. 在本机节点输入框填写未保存自定义路径草稿后直接切换启停开关，验证绝不顺带提交未保存草稿
    if ((await page.getByTestId("harness-custom-program-codex").count()) === 0) {
      await page.getByTestId("harness-expand-codex").click();
    }
    await page.getByTestId("harness-custom-program-codex").fill("/tmp/unsaved-codex-draft");
    await page.getByTestId("harness-toggle-codex").click();
    const toggleWithoutDraftPayload = await page.evaluate(() => {
      const calls = window.__aurigaMockHost?.getCommandCalls() ?? [];
      return [...calls].reverse().find((c) => c.action === "harness_config_update")?.payload as
        | Record<string, unknown>
        | undefined;
    });
    expect(toggleWithoutDraftPayload?.harnessId).toBe("codex");
    expect(toggleWithoutDraftPayload?.enabled).toBe(false);
    expect(toggleWithoutDraftPayload?.customProgram).toBeNull();
    // 恢复启用
    await page.getByTestId("harness-toggle-codex").click();

    // 切换至远程节点视图：隐藏环境重载按钮并给出简洁中文说明
    const reloadCallsBeforeRemote = await page.evaluate(() =>
      (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
        (c) => c.action === "harness_reload_env",
      ).length,
    );
    await page.getByTestId("harness-node-tab-remote-gpu-1").click();
    await expect(page.getByTestId("harness-reload-env-btn")).toHaveCount(0);
    await expect(page.getByTestId("harness-catalog-section")).toHaveCount(0);
    await expect(page.getByTestId("harness-add-custom-toggle")).toHaveCount(0);
    await expect(page.locator('[data-testid^="harness-remove-"], [data-testid^="harness-save-program-"], [data-testid^="harness-custom-args-"]')).toHaveCount(0);
    await expect(page.getByTestId("harness-reload-env-remote-notice")).toContainText(
      "仅支持在本机节点重载环境",
    );
    const reloadCallsAfterRemote = await page.evaluate(() =>
      (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
        (c) => c.action === "harness_reload_env",
      ).length,
    );
    expect(reloadCallsAfterRemote).toBe(reloadCallsBeforeRemote);

    // 双视口零溢出
    await assertShellBoundsAndInvariants(page);
    await page.getByTestId("settings-close-btn").click();
    await page.setViewportSize({ width: 390, height: 600 });
    await expect(page.getByTestId("aw-left-sidebar")).toHaveCount(0);
    await expect(page.getByTestId("aw-toggle-right-btn")).toHaveCount(0);
    await assertShellBoundsAndInvariants(page);

    guards.assertZeroErrors();
  });

  test("WKBN-050: 纯自定义驱动（零 Codex）全工作台、四大弹窗、检视区与双视口布局验收", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?customDriversOnly=1");

    await expect(page.getByTestId("workbench-shell")).toBeVisible();
    await expect(page.getByTestId("sidebar-session-sess-alpha")).toBeVisible();
    await expect(page.getByTestId("sidebar-session-sess-beta")).toBeVisible();
    await expect(page.getByTestId("workbench-shell")).not.toContainText(/codex/i);

    // 1. NewSessionModal：列出自定义驱动、零 Codex 选项并正确按首个启用自定义驱动创建会话
    const dirKey = "auriga-preview::D:/Workspace/Auriga";
    await page.getByTestId(`sidebar-dir-menu-${dirKey}`).click();
    await page.getByTestId("dir-context-menu-new-session").click();
    await expect(page.getByTestId("modal-new-session")).toBeVisible();
    await expect(page.getByTestId("new-session-harness-custom-acp")).toBeVisible();
    await expect(page.getByTestId("new-session-harness-acme-agent")).toBeVisible();
    await expect(page.getByTestId("new-session-harness-codex")).toHaveCount(0);
    await expect(page.getByTestId("modal-new-session")).not.toContainText(/codex/i);

    await page.getByTestId("new-session-title-input").fill("自定义驱动新会话");
    await page.getByTestId("new-session-submit").click();
    await expect(page.getByTestId("modal-new-session")).toHaveCount(0);
    const createPayload = await page.evaluate(() => {
      const calls = window.__aurigaMockHost?.getCommandCalls() ?? [];
      return [...calls].reverse().find((c) => c.action === "session_create")?.payload as
        | { harnessId?: string }
        | undefined;
    });
    expect(createPayload?.harnessId).toBe("custom-acp");

    // 2. 检视面板：自定义支持审查的新建空闲会话不得展示硬编码 Codex 文案
    const reviewBtn = page.getByTestId("inspector-code-review-btn");
    await expect(reviewBtn).toBeVisible();
    await expect(reviewBtn).toHaveAttribute(
      "title",
      "启动原生内联代码审查（session_review）",
    );
    await page.getByTestId("sidebar-session-select-sess-alpha").click();

    // 3. ForkSessionModal：建议分支按自定义驱动泛化生成且无 Codex 备选
    await page.getByTestId("sidebar-session-menu-sess-alpha").click();
    await page.getByTestId("context-menu-fork").click();
    await expect(page.getByTestId("modal-fork-session")).toBeVisible();
    await expect(page.getByTestId("fork-harness-custom-acp")).toBeVisible();
    await expect(page.getByTestId("fork-harness-codex")).toHaveCount(0);
    await expect(page.getByTestId("fork-branch-input")).toHaveValue(/custom-acp-f1$/);
    await expect(page.getByTestId("modal-fork-session")).not.toContainText(/codex/i);
    await page.getByTestId("modal-fork-close").click();

    // 4. DirectoryExternalSessions + ExternalPreviewList：自定义驱动按能力切换与只读预览闭环
    await openExternalSessionsModal(page, dirKey);
    await expect(page.getByTestId(`dir-external-driver-${dirKey}-custom-acp`)).toHaveAttribute(
      "data-capability-supported",
      "true",
    );
    const acmeExtPill = page.getByTestId(`dir-external-driver-${dirKey}-acme-agent`);
    await expect(acmeExtPill).toHaveAttribute("data-capability-supported", "false");
    await acmeExtPill.click();
    await expect(page.getByTestId(`dir-external-cap-hint-${dirKey}`)).toContainText(
      "Acme Agent 未声明支持外部历史列表",
    );
    await page.getByTestId(`dir-external-driver-${dirKey}-custom-acp`).click();
    await expect(page.getByTestId("dir-external-item-ext-nat-xss")).toBeVisible();
    await page.getByTestId("dir-external-item-ext-nat-xss").click();
    await expect(page.getByTestId("external-preview-header")).toBeVisible();
    await expect(page.getByTestId("external-preview-header")).not.toContainText(/codex/i);
    await page.getByTestId("leave-external-preview-btn").click();

    // 5. HarnessesTab（无 focusHarnessId 时自动展开首个启用自定义驱动，零 Codex 卡片）
    await page.getByTestId("sidebar-open-settings").click();
    await page.getByTestId("settings-nav-harnesses").click();
    await expect(page.getByTestId("harness-card-codex")).toHaveCount(0);
    await expect(page.getByTestId("harness-card-custom-acp")).toBeVisible();
    await expect(page.getByTestId("harness-card-acme-agent")).toBeVisible();
    await expect(page.getByTestId("harness-config-panel-custom-acp")).toBeVisible();
    await expect(page.getByTestId("settings-modal")).not.toContainText(/codex/i);
    await assertShellBoundsAndInvariants(page);
    await page.getByTestId("settings-close-btn").click();

    // 6. 390x600 窄视口开合侧栏并校验零横向溢出
    await page.setViewportSize({ width: 390, height: 600 });
    await page.getByTestId("aw-toggle-sidebar-btn").click();
    await expect(page.getByTestId("aw-left-sidebar")).toBeVisible();
    await assertShellBoundsAndInvariants(page);

    guards.assertZeroErrors();
  });
});
