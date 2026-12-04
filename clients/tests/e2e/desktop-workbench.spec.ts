import { expect, test, type Page } from "@playwright/test";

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

test.describe("WKBN-003~006: 多栏桌面工作台双内核端到端回归", () => {
  test("WKBN-003: 时间线原语、Range 206 大输出、只读折叠组、Diff 与子 Agent 正序分页嵌套展开", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    const rangeHeaders: string[] = [];

    await page.route("**/__mock_blobs/*", async (route) => {
      const rangeHeader = route.request().headers()["range"] ?? "";
      rangeHeaders.push(rangeHeader);
      const body = "BLOB_RANGE_PARTIAL_CONTENT_LOADED_OK\nline-from-blob-206";
      await route.fulfill({
        status: 206,
        headers: {
          "Content-Type": "text/plain; charset=utf-8",
          "Content-Range": `bytes 0-${body.length - 1}/${body.length}`,
          "Cache-Control": "no-store",
          "X-Content-Type-Options": "nosniff",
        },
        body,
      });
    });

    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/");

    // 确认 / 为正式工作台且绝不含 ?smoke=1 的测试污染按钮。
    await expect(page.getByTestId("desktop-shell")).toBeVisible();
    await expect(page.getByTestId("inject-wide-btn")).toHaveCount(0);
    await expect(page.getByTestId("toggle-burst-btn")).toHaveCount(0);
    await expect(page.locator("select")).toHaveCount(0);

    // 点击“加载更早轮次”拉取 Alpha 第 1 页历史（含消息、思考块与连续 3 条只读工具）。
    await page.getByTestId("load-older-turns-btn").click();
    await expect(page.getByTestId("timeline-item-alpha-u0")).toBeVisible();

    // 1. 思考块展开/折叠。
    const reasoningToggle = page.getByTestId("reasoning-toggle-alpha-r0");
    await expect(page.getByTestId("reasoning-body-alpha-r0")).toHaveCount(0);
    await reasoningToggle.click();
    await expect(page.getByTestId("reasoning-body-alpha-r0")).toBeVisible();
    await reasoningToggle.click();
    await expect(page.getByTestId("reasoning-body-alpha-r0")).toHaveCount(0);

    // 2. 连续 3 条只读工具自动折叠并支持展开逐条查看；单条只读工具保持独立不被折叠。
    const roGroupToggle = page.getByTestId("readonly-group-toggle-ro-group:alpha-ro-1");
    await expect(roGroupToggle).toContainText("已折叠 3 条只读探索工具");
    await roGroupToggle.click();
    await expect(page.getByTestId("tool-card-alpha-ro-1")).toBeVisible();
    await expect(page.getByTestId("tool-card-alpha-ro-2")).toBeVisible();
    await expect(page.getByTestId("tool-card-alpha-ro-3")).toBeVisible();
    await expect(page.getByTestId("tool-card-alpha-ro-single")).toBeVisible();

    // 3. 内存超长工具输出原地展开，且关联 blobId 点击后走 Range 206 加载。
    const expandBtn = page.getByTestId("tool-expand-alpha-bash-long");
    await expect(expandBtn).toContainText("展开完整输出");
    await expandBtn.click();
    await expect(expandBtn).toContainText("收起完整输出");

    const loadBlobBtn = page.getByTestId("tool-load-blob-blob-0123456789abcdef");
    await loadBlobBtn.click();
    await expect(page.getByTestId("tool-blob-content-alpha-bash-long")).toContainText(
      "BLOB_RANGE_PARTIAL_CONTENT_LOADED_OK",
    );
    expect(rangeHeaders).toEqual(["bytes=0-65535"]);

    // 4. 结构化 Diff 视图检查。
    const diffView = page.getByTestId("diff-view");
    await expect(diffView).toBeVisible();
    await expect(diffView.locator('[data-diff-type="del"]')).toHaveCount(1);
    await expect(diffView.locator('[data-diff-type="add"]')).toHaveCount(2);

    // 5. 父步骤内子 Agent 正序分页展开、加载更多与嵌套子委派递归展开。
    await page.getByTestId("subagent-toggle-sub-sec-1").click();
    await expect(page.getByTestId("subagent-body-sub-sec-1")).toContainText("子会话第 1 页");
    await page.getByTestId("subagent-load-more-sub-sec-1").click();
    await expect(page.getByTestId("subagent-body-sub-sec-1")).toContainText("子会话第 2 页");

    await page.getByTestId("subagent-toggle-sub-nested-2").click();
    await expect(page.getByTestId("subagent-body-sub-nested-2")).toContainText(
      "嵌套子会话步骤：WebKit overflow 检查通过。",
    );

    guards.assertZeroErrors();
  });

  test("WKBN-004: 严格权限审批卡原样多选项、防重禁用、取消与子会话/远端终态同步", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/");

    // 1. 4 选项主审批卡与 2 选项子会话审批卡原样渲染，绝无布尔开关/复选框。
    const mainOptions = page.getByTestId("approval-options-appr-main-4");
    await expect(mainOptions.locator("button")).toHaveCount(5); // 4 options + 1 cancel
    await expect(page.locator('input[type="checkbox"], [role="switch"]')).toHaveCount(0);
    await expect(page.getByTestId("approval-subagent-appr-sub-2")).toContainText("sub-sec-1");

    // 2. 设置模拟审批延迟，点击第 2 项并校验提交期间全部按钮禁用且只发送 1 次 approval_decide。
    await page.evaluate(() => {
      window.__aurigaMockHost?.setApprovalDelayMs(250);
    });
    const allowAlwaysBtn = page.getByTestId("approval-option-appr-main-4-allow_always");
    await allowAlwaysBtn.click();
    await expect(allowAlwaysBtn).toBeDisabled();
    await expect(page.getByTestId("approval-cancel-appr-main-4")).toBeDisabled();
    await allowAlwaysBtn.click({ force: true });

    await expect(page.getByTestId("approval-status-appr-main-4")).toContainText(
      "已裁决 (allow_always)",
    );

    const decideCalls = await page.evaluate(() =>
      (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
        (c) => c.action === "approval_decide",
      ),
    );
    expect(decideCalls).toHaveLength(1);

    // 3. 对子会话审批卡从远端下发 Replace 终态更新，卡片即时冻结。
    await page.evaluate(() => {
      window.__aurigaMockHost?.resolveApprovalRemotely("sess-alpha", "appr-sub-2", "cancelled");
    });
    await expect(page.getByTestId("approval-status-appr-sub-2")).toContainText("已取消");
    await expect(page.getByTestId("approval-options-appr-sub-2")).toHaveCount(0);

    guards.assertZeroErrors();
  });

  test("WKBN-005: 权限裁剪、新建会话、零进程历史切换、归档确认硬删除、共享队列与附件租约释放", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);

    // A) 验证 local_admin 与 remote_notifier 只读裁剪。
    for (const scope of ["local_admin", "remote_notifier"]) {
      await page.goto(`/?scope=${scope}`);
      await expect(page.getByTestId("readonly-scope-notice")).toBeVisible();
      await expect(page.getByTestId("open-create-session-btn")).toHaveCount(0);
      await expect(page.getByTestId("workbench-composer")).toHaveCount(0);
      await expect(page.getByTestId("approval-options-appr-main-4")).toHaveCount(0);
    }

    // B) 切回 local_owner 执行完整生命周期测试。
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?scope=local_owner");
    await expect(page.getByTestId("host-status-badge")).toContainText("Connected (local_owner)");

    // 点击既有历史会话 sess-beta 验证零活跃进程拉起，仅发快照查询。
    const spawnedBefore = await page.evaluate(
      () => window.__aurigaMockHost?.getSpawnedProcessCount() ?? 0,
    );
    await page.getByTestId("session-select-sess-beta").click();
    await expect(page.getByTestId("timeline-item-beta-msg-1")).toBeVisible();
    const spawnedAfterBeta = await page.evaluate(
      () => window.__aurigaMockHost?.getSpawnedProcessCount() ?? 0,
    );
    expect(spawnedAfterBeta).toBe(spawnedBefore);

    // 切回 sess-alpha 并测试归档筛选 + ConfirmDialog 先取消再确认硬删除。
    await page.getByTestId("toggle-archived-filter-btn").click();
    await expect(page.getByTestId("session-item-sess-archived")).toBeVisible();
    await page.getByTestId("session-delete-btn-sess-archived").click();
    await expect(page.getByTestId("hard-delete-confirm-dialog")).toBeVisible();
    await page.getByTestId("hard-delete-confirm-dialog-cancel").click();
    await expect(page.getByTestId("session-item-sess-archived")).toBeVisible();

    await page.getByTestId("session-delete-btn-sess-archived").click();
    await page.getByTestId("hard-delete-confirm-dialog-confirm").click();
    await expect(page.getByTestId("session-item-sess-archived")).toHaveCount(0);

    // 通过 Kobalte SelectField 新建会话并确认全局无原生 <select>。
    await page.getByTestId("open-create-session-btn").click();
    await page.getByTestId("create-harness-select-trigger").click();
    await page.getByRole("option", { name: "Pi (内置预设)" }).click();
    await page.getByTestId("create-title-input").fill("Pi 新建工作台会话");
    await page.getByTestId("submit-create-session-btn").click();
    await expect(page.getByTestId("active-session-header")).toContainText("Pi 新建工作台会话");
    await expect(page.locator("select")).toHaveCount(0);

    // 运行中免顶号继续入队提示词 + 附件挂载/移除释放 blob_lease_release + 取消运行。
    const input = page.getByTestId("workbench-prompt-input");
    await input.fill("第一条启动提示词");
    await page.getByTestId("workbench-send-btn").click();
    await expect(page.getByTestId("active-running-indicator")).toBeVisible();

    await input.fill("第二条排队提示词");
    await page.getByTestId("workbench-send-btn").click();
    await expect(page.getByTestId("active-running-indicator")).toContainText("排队 1");

    await page.getByTestId("workbench-file-input").setInputFiles({
      name: "ephemeral-note.txt",
      mimeType: "text/plain",
      buffer: Buffer.from("temp attachment payload"),
    });
    const chipRemoveBtn = page.locator('[data-testid^="attachment-remove-"]').first();
    await expect(chipRemoveBtn).toBeVisible();
    await chipRemoveBtn.click();
    await expect(page.getByTestId("attachment-chips")).toHaveCount(0);

    const released = await page.evaluate(
      () => window.__aurigaMockHost?.getReleasedBlobIds() ?? [],
    );
    expect(released.length).toBe(1);

    await page.getByTestId("workbench-cancel-run-btn").click();
    await expect(page.getByTestId("active-running-indicator")).toHaveCount(0);

    guards.assertZeroErrors();
  });

  test("WKBN-006: 恶意 XSS 零执行、高频流式增量零失焦、三平台安全区与窄视口零溢出", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);

    await page.setViewportSize({ width: 390, height: 600 });
    await page.goto("/");

    // 1. 注入恶意 XSS 载荷至标题、消息正文、Diff、链接和审批卡。
    await page.evaluate(() => {
      window.__aurigaMockHost?.injectXssSamples("sess-alpha");
    });
    await expect(page.getByTestId("timeline-scroll-region")).toContainText(
      "<script>window.__aurigaXss=1</script>",
    );
    const xssCheck = await page.evaluate(() => ({
      xssFlag: (window as unknown as { __aurigaXss?: unknown }).__aurigaXss,
      scriptCount: document.querySelectorAll(".wb-workspace script, .wb-workspace img").length,
      badLinks: [...document.querySelectorAll("a[href]")]
        .map((a) => a.getAttribute("href") ?? "")
        .filter((href) => /^(?:javascript|data|vbscript):/i.test(href)),
    }));
    expect(xssCheck.xssFlag).toBeUndefined();
    expect(xssCheck.scriptCount).toBe(0);
    expect(xssCheck.badLinks).toEqual([]);

    // 2. 高频流式 Append/Replace 更新期间输入框连续打字保持焦点且字符零丢失。
    const input = page.getByTestId("workbench-prompt-input");
    await input.focus();
    await page.evaluate(() => {
      window.__aurigaMockHost?.startStreamBurst("sess-alpha", 60);
    });
    const typedText = "auriga-workbench-stream-focus-ok-98765";
    await input.pressSequentially(typedText, { delay: 12 });
    const focusAfter = await page.evaluate(() => {
      const el = document.querySelector(
        '[data-testid="workbench-prompt-input"]',
      ) as HTMLInputElement | null;
      return {
        focused: document.activeElement === el,
        value: el?.value ?? "",
      };
    });
    expect(focusAfter.focused).toBe(true);
    expect(focusAfter.value).toBe(typedText);
    await page.evaluate(() => {
      window.__aurigaMockHost?.stopStreamBurst();
    });

    // 3. 三平台安全区切换与窄视口零溢出校验。
    const trigger = page.getByTestId("platform-select-trigger");
    await trigger.click();
    await page.getByRole("option", { name: "macOS" }).click();
    await expect(page.locator("html")).toHaveAttribute("data-platform", "tauri-macos");

    const overflow = await page.evaluate(() => {
      const doc = document.documentElement;
      const shell = document.querySelector('[data-testid="desktop-shell"]');
      if (!shell) throw new Error("missing shell");
      return {
        docScrollW: doc.scrollWidth,
        docClientW: doc.clientWidth,
        docScrollH: doc.scrollHeight,
        docClientH: doc.clientHeight,
        shellScrollW: shell.scrollWidth,
        shellClientW: shell.clientWidth,
        shellScrollH: shell.scrollHeight,
        shellClientH: shell.clientHeight,
      };
    });
    expect(overflow.docScrollW).toBeLessThanOrEqual(overflow.docClientW);
    expect(overflow.docScrollH).toBeLessThanOrEqual(overflow.docClientH);
    expect(overflow.shellScrollW).toBeLessThanOrEqual(overflow.shellClientW);
    expect(overflow.shellScrollH).toBeLessThanOrEqual(overflow.shellClientH);

    guards.assertZeroErrors();
  });
});
