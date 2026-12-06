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
  test("WKBN-003: 时间线原语、Range 206 大输出与限长、只读折叠组、Diff 与子 Agent 正序分页及稳态保活", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    const rangeHeaders: string[] = [];

    await page.route("**/__mock_blobs/*", async (route) => {
      const url = route.request().url();
      const rangeHeader = route.request().headers()["range"] ?? "";
      rangeHeaders.push(rangeHeader);

      if (url.includes("blob-huge0123456789")) {
        const match = /^bytes=(\d+)-(\d+)$/.exec(rangeHeader);
        const start = match ? Number.parseInt(match[1] ?? "0", 10) : 0;
        const requestedEnd = match ? Number.parseInt(match[2] ?? "65535", 10) : 65535;
        const total = 300_000;
        const end = Math.min(requestedEnd, total - 1);
        const chunkLen = Math.max(0, end - start + 1);
        const chunkText = `HUGE_CHUNK_${start}_` + "A".repeat(Math.max(0, chunkLen - 20));
        await route.fulfill({
          status: 206,
          headers: {
            "Content-Type": "text/plain; charset=utf-8",
            "Content-Range": `bytes ${start}-${end}/${total}`,
            "Cache-Control": "no-store",
            "X-Content-Type-Options": "nosniff",
          },
          body: chunkText.slice(0, chunkLen),
        });
        return;
      }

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

    // 2. 连续 3 条只读工具默认折叠（展开前内部工具卡计数为 0），点击展开逐条查看；单条只读工具保持独立不被折叠。
    const roGroupToggle = page.getByTestId("readonly-group-toggle-ro-group:alpha-ro-1");
    await expect(roGroupToggle).toContainText("已折叠 3 条只读探索工具");
    await expect(page.getByTestId("tool-card-alpha-ro-1")).toHaveCount(0);
    await roGroupToggle.click();
    await expect(page.getByTestId("tool-card-alpha-ro-1")).toBeVisible();
    await expect(page.getByTestId("tool-card-alpha-ro-2")).toBeVisible();
    await expect(page.getByTestId("tool-card-alpha-ro-3")).toBeVisible();
    await expect(page.getByTestId("tool-card-alpha-ro-single")).toBeVisible();

    // 3. 内存超长工具输出原地展开，关联 blobId 点击后走 Range 206 并准确按 Content-Range 报告已加载字节数；
    //    超大 Blob（300 KB > 256 KiB）多次点击继续加载触发限长保护提示不卡死。
    const expandBtn = page.getByTestId("tool-expand-alpha-bash-long");
    await expect(expandBtn).toContainText("展开完整输出");
    await expandBtn.click();
    await expect(expandBtn).toContainText("收起完整输出");

    const loadBlobBtn = page.getByTestId("tool-load-blob-blob-0123456789abcdef");
    await loadBlobBtn.click();
    await expect(page.getByTestId("tool-blob-content-alpha-bash-long")).toContainText(
      "BLOB_RANGE_PARTIAL_CONTENT_LOADED_OK",
    );
    await expect(page.getByTestId("tool-blob-content-alpha-bash-long")).toContainText(
      "Range 已加载 55 B",
    );
    expect(rangeHeaders[0]).toBe("bytes=0-65535");

    const loadHugeBtn = page.getByTestId("tool-load-blob-blob-huge0123456789");
    await loadHugeBtn.click();
    await expect(page.getByTestId("tool-blob-content-alpha-huge-blob")).toContainText(
      "HUGE_CHUNK_0_",
    );
    for (let i = 0; i < 3; i += 1) {
      await page.getByTestId("tool-load-blob-more-alpha-huge-blob").click();
    }
    await expect(page.getByTestId("tool-blob-limit-alpha-huge-blob")).toBeVisible();

    // 4. 结构化 Diff 视图检查。
    const diffView = page.getByTestId("diff-view");
    await expect(diffView).toBeVisible();
    await expect(diffView.locator('[data-diff-type="del"]')).toHaveCount(1);
    await expect(diffView.locator('[data-diff-type="add"]')).toHaveCount(2);

    // 5. 父步骤内子 Agent 正序分页展开（校验 direction === "forward_from_first"）、加载更多与嵌套子委派递归展开。
    await page.getByTestId("subagent-toggle-sub-sec-1").click();
    await expect(page.getByTestId("subagent-body-sub-sec-1")).toContainText("子会话第 1 页");
    await page.getByTestId("subagent-load-more-sub-sec-1").click();
    await expect(page.getByTestId("subagent-body-sub-sec-1")).toContainText("子会话第 2 页");

    await page.getByTestId("subagent-toggle-sub-nested-2").click();
    await expect(page.getByTestId("subagent-body-sub-nested-2")).toContainText(
      "嵌套子会话步骤：WebKit overflow 检查通过。",
    );

    const subHistoryReq = await page.evaluate(() =>
      (window.__aurigaMockHost?.getCommandCalls() ?? []).find(
        (c) =>
          c.action === "session_history_page" &&
          (c.payload as { readonly subagentSessionId?: string | null }).subagentSessionId ===
            "sub-sec-1",
      ),
    );
    expect(
      (subHistoryReq?.payload as { readonly direction?: string } | undefined)?.direction,
    ).toBe("forward_from_first");

    // 6. R1-TS-2 回归校验：已展开子会话/工具卡期间收到新 itemKey 增量及重复旧 eventSeq 帧，既有展开态不丢失。
    await page.evaluate(() => {
      window.__aurigaMockHost?.pushDeltaItem("sess-alpha", "live-new-after-expand", "新增实时消息");
      window.__aurigaMockHost?.pushDeltaItem("sess-alpha", "alpha-diff", "stale", 1);
    });
    await expect(page.getByTestId("timeline-item-live-new-after-expand")).toBeVisible();
    await expect(page.getByTestId("subagent-body-sub-sec-1")).toBeVisible();
    await expect(page.getByTestId("subagent-body-sub-nested-2")).toBeVisible();

    guards.assertZeroErrors();
  });

  test("WKBN-004: 严格权限审批卡原样多选项、防重禁用、本地取消与子会话/远端终态同步", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/");

    // 1. 4 选项主审批卡（5 按钮）与 2 选项审批卡（3 按钮）原样渲染 kind，绝无布尔开关/复选框。
    const mainOptions = page.getByTestId("approval-options-appr-main-4");
    await expect(mainOptions.locator("button")).toHaveCount(5);
    await expect(mainOptions).toContainText("allow_once");
    await expect(mainOptions).toContainText("allow_always");
    await expect(mainOptions).toContainText("reject_once");
    await expect(mainOptions).toContainText("reject_always");

    const cancelCardOptions = page.getByTestId("approval-options-appr-local-cancel");
    await expect(cancelCardOptions.locator("button")).toHaveCount(3);
    await expect(page.locator('input[type="checkbox"], [role="switch"]')).toHaveCount(0);
    await page.getByTestId("subagent-toggle-sub-sec-1").click();
    await expect(page.getByTestId("approval-subagent-appr-sub-2")).toContainText("sub-sec-1");

    // 2. 设置模拟审批延迟，点击第 2 项并校验提交期间全部按钮禁用、防重只发 1 次且载荷精确匹配。
    await page.evaluate(() => {
      window.__aurigaMockHost?.setApprovalDelayMs(800);
    });
    const allowAlwaysBtn = page.getByTestId("approval-option-appr-main-4-allow_always");
    await allowAlwaysBtn.click();
    await expect(allowAlwaysBtn).toBeDisabled();
    await expect(page.getByTestId("approval-cancel-appr-main-4")).toBeDisabled();
    await allowAlwaysBtn.click({ force: true });

    await expect(page.getByTestId("approval-status-appr-main-4")).toContainText(
      "已裁决 (allow_always)",
    );

    // 3. 点击另一张待决卡 appr-local-cancel 的“取消”按钮，验证提交 { outcome: "cancelled" } 裁决。
    await page.evaluate(() => {
      window.__aurigaMockHost?.setApprovalDelayMs(0);
    });
    await page.getByTestId("approval-cancel-appr-local-cancel").click();
    await expect(page.getByTestId("approval-status-appr-local-cancel")).toContainText("已取消");
    await expect(page.getByTestId("approval-options-appr-local-cancel")).toHaveCount(0);

    const decideCalls = await page.evaluate(() =>
      (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
        (c) => c.action === "approval_decide",
      ),
    );
    expect(decideCalls).toHaveLength(2);
    expect(decideCalls[0]?.payload).toEqual({
      sessionId: "sess-alpha",
      approvalId: "appr-main-4",
      decision: { outcome: "selected", optionId: "allow_always" },
    });
    expect(decideCalls[1]?.payload).toEqual({
      sessionId: "sess-alpha",
      approvalId: "appr-local-cancel",
      decision: { outcome: "cancelled" },
    });

    // 4. 对子会话审批卡从远端下发 Replace 终态更新，卡片即时冻结。
    await page.evaluate(() => {
      window.__aurigaMockHost?.resolveApprovalRemotely("sess-alpha", "appr-sub-2", "cancelled");
    });
    await expect(page.getByTestId("approval-status-appr-sub-2")).toContainText("已取消");
    await expect(page.getByTestId("approval-options-appr-sub-2")).toHaveCount(0);

    guards.assertZeroErrors();
  });

  test("WKBN-005: 权限裁剪、新建会话、零进程历史切换、归档/取消归档、硬删除确认、共享队列与携附件入队", async ({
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

    // 点击既有历史会话 sess-beta 验证零活跃进程拉起，仅发 session_history_page(backward_from_latest) + session_subagents_list。
    const beforeBeta = await page.evaluate(() => ({
      spawned: window.__aurigaMockHost?.getSpawnedProcessCount() ?? 0,
      cmdCount: window.__aurigaMockHost?.getCommandCalls().length ?? 0,
    }));
    await page.getByTestId("session-select-sess-beta").click();
    await expect(page.getByTestId("timeline-item-beta-msg-1")).toBeVisible();
    const afterBeta = await page.evaluate((prevCount) => {
      const calls = window.__aurigaMockHost?.getCommandCalls().slice(prevCount) ?? [];
      return {
        spawned: window.__aurigaMockHost?.getSpawnedProcessCount() ?? 0,
        actions: calls.map((c) => c.action),
        histDir: (
          calls.find((c) => c.action === "session_history_page")?.payload as
            | { readonly direction?: string }
            | undefined
        )?.direction,
      };
    }, beforeBeta.cmdCount);
    expect(afterBeta.spawned).toBe(beforeBeta.spawned);
    expect(afterBeta.actions.sort()).toEqual([
      "session_history_page",
      "session_subagents_list",
    ]);
    expect(afterBeta.histDir).toBe("backward_from_latest");

    // 归档与取消归档操作（T1-F2 / R1-SQ-2）+ 筛选器 + ConfirmDialog 先取消再确认硬删除。
    await page.getByTestId("session-archive-btn-sess-beta").click();
    await expect(page.getByTestId("session-item-sess-beta")).toHaveCount(0);

    await page.getByTestId("toggle-archived-filter-btn").click();
    await expect(page.getByTestId("session-item-sess-beta")).toBeVisible();
    await expect(page.getByTestId("session-item-sess-archived")).toBeVisible();
    await page.getByTestId("session-archive-btn-sess-beta").click();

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

    // 运行中免顶号继续入队提示词 + 附件挂载/移除释放 blob_lease_release + 再挂载新附件随提示词入队 + 取消运行。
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

    // 重新挂载新附件并携 attachmentBlobIds 入队发送。
    await page.getByTestId("workbench-file-input").setInputFiles({
      name: "final-attachment.txt",
      mimeType: "text/plain",
      buffer: Buffer.from("send with prompt payload"),
    });
    await expect(page.getByTestId("attachment-chips")).toBeVisible();
    await input.fill("第三条携附件入队");
    await page.getByTestId("workbench-send-btn").click();
    await expect(page.getByTestId("attachment-chips")).toHaveCount(0);
    await expect(page.getByTestId("active-running-indicator")).toContainText("排队 2");

    await page.getByTestId("workbench-cancel-run-btn").click();
    await expect(page.getByTestId("active-running-indicator")).toHaveCount(0);

    const cmdSummary = await page.evaluate(() => {
      const calls = window.__aurigaMockHost?.getCommandCalls() ?? [];
      return {
        archivedPayloads: calls
          .filter((c) => c.action === "session_archive")
          .map((c) => c.payload),
        includeArchivedListCalls: calls.filter(
          (c) =>
            c.action === "session_list" &&
            (c.payload as { readonly includeArchived?: boolean }).includeArchived === true,
        ).length,
        hardDeletes: calls
          .filter((c) => c.action === "session_delete_hard")
          .map((c) => c.payload),
        promptWithBlob: calls
          .filter((c) => c.action === "session_prompt")
          .map((c) => c.payload as { readonly text: string; readonly attachmentBlobIds: string[] })
          .find((p) => p.text === "第三条携附件入队"),
        cancels: calls.filter((c) => c.action === "session_cancel").length,
        released: window.__aurigaMockHost?.getReleasedBlobIds() ?? [],
      };
    });
    expect(cmdSummary.archivedPayloads).toEqual([
      { sessionId: "sess-beta", archived: true },
      { sessionId: "sess-beta", archived: false },
    ]);
    expect(cmdSummary.includeArchivedListCalls).toBeGreaterThanOrEqual(1);
    expect(cmdSummary.hardDeletes).toEqual([{ sessionId: "sess-archived" }]);
    expect(cmdSummary.released).toHaveLength(1);
    expect(cmdSummary.promptWithBlob?.attachmentBlobIds).toHaveLength(1);
    expect(cmdSummary.cancels).toBe(1);

    guards.assertZeroErrors();
  });

  test("WKBN-006: 恶意 XSS 零执行、高频流式增量零失焦、三平台安全区与双视口超宽防溢出", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);

    await page.setViewportSize({ width: 390, height: 600 });
    await page.goto("/");

    // 1. 注入恶意 XSS 载荷至标题、消息正文、Diff、链接和审批卡（含 svg 检查与危险链接纯文本降级断言）。
    await page.evaluate(() => {
      window.__aurigaMockHost?.injectXssSamples("sess-alpha");
    });
    await expect(page.getByTestId("timeline-scroll-region")).toContainText(
      "<script>window.__aurigaXss=1</script>",
    );
    await expect(page.getByTestId("timeline-scroll-region")).toContainText(
      "evil (javascript:window.__aurigaXss=4)",
    );
    const xssCheck = await page.evaluate(() => ({
      xssFlag: (window as unknown as { __aurigaXss?: unknown }).__aurigaXss,
      dangerousDomCount: document.querySelectorAll(
        ".wb-workspace script, .wb-workspace img, .wb-workspace svg",
      ).length,
      badLinks: [...document.querySelectorAll("a[href]")]
        .map((a) => a.getAttribute("href") ?? "")
        .filter((href) => /^(?:javascript|data|vbscript):/i.test(href)),
    }));
    expect(xssCheck.xssFlag).toBeUndefined();
    expect(xssCheck.dangerousDomCount).toBe(0);
    expect(xssCheck.badLinks).toEqual([]);

    // 2. 高频流式 Append/Replace 更新期间输入框连续打字保持焦点且字符零丢失，并核实 DOM 确有流式内容更新。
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
    await expect(page.getByTestId("timeline-scroll-region")).toContainText(/chunk-|replace-frame-/);
    await page.evaluate(() => {
      window.__aurigaMockHost?.stopStreamBurst();
    });

    // 3. 向侧栏与时间线 .scroll-region 注入超宽不可换行长串及代码块，在窄视口 (390x600) 与多栏视口 (1280x800) 校验三平台安全区与零溢出。
    await page.evaluate(() => {
      window.__aurigaMockHost?.injectWideOverflowSamples("sess-alpha");
    });
    await expect(page.getByTestId("session-sidebar")).toContainText("WIDE_UNBREAKABLE_");

    const trigger = page.getByTestId("platform-select-trigger");
    const verifyPlatformAndOverflow = async () => {
      await trigger.click();
      await page.getByRole("option", { name: "macOS" }).click();
      await expect(page.locator("html")).toHaveAttribute("data-platform", "tauri-macos");
      const macSafe = await page.evaluate(() => {
        const s = getComputedStyle(document.documentElement);
        return {
          top: s.getPropertyValue("--safe-top").trim(),
          left: s.getPropertyValue("--safe-left").trim(),
        };
      });
      expect(macSafe).toEqual({ top: "28px", left: "72px" });

      await trigger.click();
      await page.getByRole("option", { name: "Windows" }).click();
      await expect(page.locator("html")).toHaveAttribute("data-platform", "tauri-windows");
      const winSafe = await page.evaluate(() => {
        const s = getComputedStyle(document.documentElement);
        return {
          top: s.getPropertyValue("--safe-top").trim(),
          right: s.getPropertyValue("--safe-right").trim(),
        };
      });
      expect(winSafe).toEqual({ top: "0px", right: "138px" });

      await trigger.click();
      await page.getByRole("option", { name: "Linux" }).click();
      await expect(page.locator("html")).toHaveAttribute("data-platform", "tauri-linux");
      const linuxSafe = await page.evaluate(() => {
        const s = getComputedStyle(document.documentElement);
        return {
          top: s.getPropertyValue("--safe-top").trim(),
          right: s.getPropertyValue("--safe-right").trim(),
          bottom: s.getPropertyValue("--safe-bottom").trim(),
          left: s.getPropertyValue("--safe-left").trim(),
        };
      });
      expect(linuxSafe).toEqual({ top: "0px", right: "0px", bottom: "0px", left: "0px" });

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
    };

    await verifyPlatformAndOverflow();
    await page.setViewportSize({ width: 1280, height: 800 });
    await verifyPlatformAndOverflow();

    guards.assertZeroErrors();
  });
});

async function assertZeroOverflow(page: Page) {
  const metrics = await page.evaluate(() => {
    const doc = document.documentElement;
    const shell = document.querySelector('[data-testid="desktop-shell"]');
    if (!shell) throw new Error("missing desktop-shell");
    const scrollRegions = [...document.querySelectorAll(".scroll-region")].map((el) => ({
      testId: el.getAttribute("data-testid") ?? el.className,
      scrollW: el.scrollWidth,
      clientW: el.clientWidth,
    }));
    return {
      docScrollW: doc.scrollWidth,
      docClientW: doc.clientWidth,
      docScrollH: doc.scrollHeight,
      docClientH: doc.clientHeight,
      shellScrollW: shell.scrollWidth,
      shellClientW: shell.clientWidth,
      shellScrollH: shell.scrollHeight,
      shellClientH: shell.clientHeight,
      scrollRegions,
    };
  });
  expect(metrics.docScrollW).toBeLessThanOrEqual(metrics.docClientW);
  expect(metrics.docScrollH).toBeLessThanOrEqual(metrics.docClientH);
  expect(metrics.shellScrollW).toBeLessThanOrEqual(metrics.shellClientW);
  expect(metrics.shellScrollH).toBeLessThanOrEqual(metrics.shellClientH);
  for (const region of metrics.scrollRegions) {
    expect(region.scrollW, `scroll-region ${region.testId} 水平溢出`).toBeLessThanOrEqual(
      region.clientW,
    );
  }
}

test.describe("WKBN-007~009: 外部原生会话、宿主运维、原始载荷检查器与生命周期闭环", () => {
  test("WKBN-007: 外部原生会话零落库分页浏览、CapabilityUnsupported 降级、防 XSS 预览与登记切入主会话", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });

    // 1. 无会话读权限范围（local_admin / remote_notifier）严禁展示外部原生会话入口。
    for (const scope of ["local_admin", "remote_notifier"]) {
      await page.goto(`/?scope=${scope}`);
      await expect(page.getByTestId("nav-tab-external")).toHaveCount(0);
    }

    // 2. remote_client 具备会话读写权限但不具备宿主管理权限：可打开外部会话预览与登记，隐藏宿主运维。
    await page.goto("/?scope=remote_client");
    await expect(page.getByTestId("nav-tab-ops")).toHaveCount(0);
    await page.getByTestId("nav-tab-external").click();
    await page.getByTestId("external-list-fetch-btn").click();
    await expect(page.getByTestId("external-session-item-ext-nat-alpha")).toBeVisible();
    await page.getByTestId("external-session-item-ext-nat-alpha").click();
    await expect(page.getByTestId("external-preview-list")).toContainText("已完成 CSP");
    await expect(page.getByTestId("external-write-actions")).toBeVisible();

    // 3. local_owner 下完整分页、不支持降级、防 XSS 零落库预览与一键登记/续聊。
    await page.goto("/?scope=local_owner");
    const initialSessionCount = await page.locator('[data-testid^="session-item-"]').count();
    await page.getByTestId("nav-tab-external").click();
    await expect(page.locator("select")).toHaveCount(0);

    await page.getByTestId("external-list-fetch-btn").click();
    await expect(page.getByTestId("external-registered-badge-ext-nat-alpha")).toContainText(
      "sess-alpha",
    );
    await expect(page.getByTestId("external-session-item-ext-nat-xss")).toBeVisible();

    await page.getByTestId("external-list-next-btn").click();
    await expect(page.getByTestId("external-session-item-ext-nat-page2")).toBeVisible();

    // 预览含恶意 XSS 载荷的未登记会话，校验纯文本渲染、未截断无提示且主会话零新增落库。
    await page.getByTestId("external-session-item-ext-nat-xss").click();
    await expect(page.getByTestId("external-preview-list")).toContainText(
      "<script>window.__aurigaXss=11</script>",
    );
    await expect(page.getByTestId("external-preview-truncated-notice")).toHaveCount(0);
    await expect(page.getByTestId("external-preview-list")).toContainText(
      "javascript:window.__aurigaXss=13",
    );
    const xssPreviewCheck = await page.evaluate(() => ({
      xssFlag: (window as unknown as { __aurigaXss?: unknown }).__aurigaXss,
      badTags: document.querySelectorAll(
        '[data-testid="external-preview-list"] script, [data-testid="external-preview-list"] img',
      ).length,
    }));
    expect(xssPreviewCheck.xssFlag).toBeUndefined();
    expect(xssPreviewCheck.badTags).toBe(0);

    await page.getByTestId("nav-tab-chat").click();
    await expect(page.locator('[data-testid^="session-item-"]')).toHaveCount(initialSessionCount);
    await page.getByTestId("nav-tab-external").click();

    // 切至 Pi（模拟不支持 session/list 返回 CapabilityUnsupported）优雅降级提示。
    await page.getByTestId("external-harness-select-trigger").click();
    await page.getByRole("option", { name: "Pi (内置预设)" }).click();
    await page.getByTestId("external-list-fetch-btn").click();
    await expect(page.getByTestId("external-unsupported-notice")).toBeVisible();

    // 切回 Codex 并执行“提交首条消息并打开”与“登记并打开”。
    await page.getByTestId("external-harness-select-trigger").click();
    await page.getByRole("option", { name: "Codex (内置预设)" }).click();
    await page.getByTestId("external-list-fetch-btn").click();
    await page.getByTestId("external-list-next-btn").click();
    await page.getByTestId("external-session-item-ext-nat-page2").click();
    await expect(page.getByTestId("external-preview-truncated-notice")).toContainText(
      "预览内容较长已截断，登记续聊后可分页查看完整记录",
    );
    await page.getByTestId("external-prompt-input").fill("从外部第2页继续分析");
    await page.getByTestId("external-prompt-submit-btn").click();

    await expect(page.getByTestId("active-session-header")).toContainText("第二页外部原生历史会话");
    await expect(page.getByTestId("timeline-scroll-region")).toContainText("从外部第2页继续分析");

    await page.getByTestId("nav-tab-external").click();
    await page.getByTestId("external-list-fetch-btn").click();
    await page.getByTestId("external-session-item-ext-nat-xss").click();
    await page.getByTestId("external-register-open-btn").click();
    await expect(page.getByTestId("active-session-header")).toContainText("外部 XSS 原生标题");

    guards.assertZeroErrors();
  });

  test("WKBN-008: 四类权限裁剪、local_admin 直通运维、预设/诊断/备份向导、停机确认与 RawInspector 防 XSS", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });

    // 1. remote_client 与 remote_notifier 严禁暴露宿主运维入口与管理指令。
    for (const scope of ["remote_client", "remote_notifier"]) {
      await page.goto(`/?scope=${scope}`);
      await expect(page.getByTestId("nav-tab-ops")).toHaveCount(0);
      await expect(page.getByTestId("host-ops-panel")).toHaveCount(0);
      const adminCalls = await page.evaluate(() =>
        (window.__aurigaMockHost?.getCommandCalls() ?? []).filter((c) =>
          ["host_status", "host_doctor", "host_backup_create", "host_shutdown"].includes(c.action),
        ),
      );
      expect(adminCalls).toHaveLength(0);
    }

    // 2. local_admin 自动直达运维视图、保留 readonly-scope-notice、不发 session_list 且零报错横幅。
    await page.goto("/?scope=local_admin");
    await expect(page.getByTestId("host-ops-panel")).toBeVisible();
    await expect(page.getByTestId("readonly-scope-notice")).toBeVisible();
    await expect(page.getByTestId("host-ops-status-card")).toContainText("auriga-preview");
    await expect(page.getByTestId("workbench-banner")).toHaveCount(0);
    const adminSessionListCalls = await page.evaluate(() =>
      (window.__aurigaMockHost?.getCommandCalls() ?? []).filter((c) => c.action === "session_list"),
    );
    expect(adminSessionListCalls).toHaveLength(0);

    // 3. local_owner 运维全流程：预设增删回填、host_doctor、host_backup_create 与 host_shutdown 二次确认。
    await page.goto("/?scope=local_owner");
    await page.getByTestId("nav-tab-ops").click();
    await expect(page.getByTestId("host-ops-panel")).toBeVisible();

    await page.getByTestId("preset-label-input").fill("My Repo");
    await page.getByTestId("preset-path-input").fill("D:/Workspace/MyRepo");
    await page.getByTestId("preset-add-btn").click();
    const myPresetItem = page.locator('[data-testid^="preset-item-"]', { hasText: "My Repo" });
    await expect(myPresetItem).toBeVisible();
    await myPresetItem.locator('[data-testid^="preset-apply-"]').click();

    await page.getByTestId("nav-tab-external").click();
    await expect(page.getByTestId("external-workspace-input")).toHaveValue("D:/Workspace/MyRepo");
    await page.getByTestId("nav-tab-ops").click();
    await myPresetItem.locator('[data-testid^="preset-remove-"]').click();
    await expect(page.locator('[data-testid^="preset-item-"]', { hasText: "My Repo" })).toHaveCount(
      0,
    );

    // 脱敏诊断。
    await page.getByTestId("host-doctor-btn").click();
    await expect(page.getByTestId("host-doctor-result")).toContainText("OS: windows");
    await expect(page.getByTestId("host-doctor-result")).toContainText("PATH Entries: 12");
    await expect(page.getByTestId("host-doctor-result")).toContainText("脱敏核验通过");

    // 备份路径非法拦截 + 合法备份与终端恢复指引（零覆盖恢复按钮）。
    await page.getByTestId("host-backup-path-input").fill("   ");
    await page.getByTestId("host-backup-create-btn").click();
    await expect(page.getByTestId("host-backup-error")).toBeVisible();

    await page.getByTestId("host-backup-path-input").fill("D:/Backups/e2e-node.auribak");
    await page.getByTestId("host-backup-create-btn").click();
    await expect(page.getByTestId("host-backup-result")).toContainText("D:/Backups/e2e-node.auribak");
    await expect(page.getByTestId("host-backup-result")).toContainText(
      "fp-mock-auriga-node-0123456789abcdef",
    );
    await expect(page.getByTestId("host-backup-restore-hint")).toContainText(
      'auri backup restore --input "D:/Backups/e2e-node.auribak"',
    );
    await expect(
      page.getByTestId("host-ops-backup-card").getByRole("button", { name: /恢复|restore/i }),
    ).toHaveCount(0);

    // 停机二次确认：先取消再确认。
    await page.getByTestId("host-shutdown-btn").click();
    await expect(page.getByTestId("host-shutdown-confirm-dialog")).toBeVisible();
    await page.getByTestId("host-shutdown-confirm-dialog-cancel").click();
    const shutdownBeforeConfirm = await page.evaluate(() =>
      (window.__aurigaMockHost?.getCommandCalls() ?? []).filter((c) => c.action === "host_shutdown"),
    );
    expect(shutdownBeforeConfirm).toHaveLength(0);

    await page.getByTestId("host-shutdown-btn").click();
    await page.getByTestId("host-shutdown-confirm-dialog-confirm").click();
    const shutdownAfterConfirm = await page.evaluate(() =>
      (window.__aurigaMockHost?.getCommandCalls() ?? []).filter((c) => c.action === "host_shutdown"),
    );
    expect(shutdownAfterConfirm).toHaveLength(1);

    // 4. RawInspector 抽屉：纯文本 <pre><code> 展示含 XSS 载荷条目、零脚本执行与 Escape 关闭。
    await page.getByTestId("nav-tab-chat").click();
    await page.evaluate(() => {
      window.__aurigaMockHost?.injectXssSamples("sess-alpha");
    });
    const xssInspectBtn = page.locator('[data-testid^="inspect-raw-xss-msg-"]').first();
    await expect(xssInspectBtn).toBeVisible();
    await xssInspectBtn.click();

    await expect(page.getByTestId("raw-inspector-drawer")).toBeVisible();
    await expect(page.getByTestId("raw-inspector-json")).toContainText(
      "<script>window.__aurigaXss=1</script>",
    );
    const rawXssFlag = await page.evaluate(
      () => (window as unknown as { __aurigaXss?: unknown }).__aurigaXss,
    );
    expect(rawXssFlag).toBeUndefined();

    await page.keyboard.press("Escape");
    await expect(page.getByTestId("raw-inspector-drawer")).toHaveCount(0);

    await xssInspectBtn.click();
    await page.getByTestId("raw-inspector-close-btn").click();
    await expect(page.getByTestId("raw-inspector-drawer")).toHaveCount(0);

    guards.assertZeroErrors();
  });

  test("WKBN-009: 关窗拦截确认弹窗、异常断连失败重试与重连重建及双内核新面板防溢出", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?scope=local_owner");
    await expect(page.getByTestId("host-status-badge")).toContainText("Connected (local_owner)");

    // 1. 关窗活跃拦截：先取消保活，再确认关窗。
    await page.evaluate(() => {
      window.__aurigaMockHost?.triggerCloseGuardWarning({
        activeRuns: 1,
        pendingApprovals: 2,
        shouldWarn: true,
      });
    });
    await expect(page.getByTestId("close-guard-confirm-dialog")).toBeVisible();
    await expect(page.getByTestId("close-guard-confirm-dialog")).toContainText("1 个运行中任务");
    await page.getByTestId("close-guard-confirm-dialog-cancel").click();
    await expect(page.getByTestId("close-guard-confirm-dialog")).toHaveCount(0);
    expect(
      await page.evaluate(() => window.__aurigaMockHost?.getConfirmCloseWindowCalls() ?? -1),
    ).toBe(0);

    await page.evaluate(() => {
      window.__aurigaMockHost?.triggerCloseGuardWarning({
        activeRuns: 1,
        pendingApprovals: 2,
        shouldWarn: true,
      });
    });
    await page.getByTestId("close-guard-confirm-dialog-confirm").click();
    await expect(page.getByTestId("close-guard-confirm-dialog")).toHaveCount(0);
    expect(
      await page.evaluate(() => window.__aurigaMockHost?.getConfirmCloseWindowCalls() ?? -1),
    ).toBe(1);

    // 2. 选中 Beta 会话后触发断连，先模拟 host.lock 占锁失败保留断开与重试，再模拟成功恢复重建。
    await page.getByTestId("session-select-sess-beta").click();
    await expect(page.getByTestId("active-session-header")).toContainText("Beta 历史只读排查");

    await page.evaluate(() => {
      window.__aurigaMockHost?.triggerHostDisconnect("模拟后台守护意外退出");
    });
    await expect(page.getByTestId("host-status-badge")).toHaveAttribute("data-state", "disconnected");
    await expect(page.getByTestId("host-disconnect-banner")).toContainText("模拟后台守护意外退出");

    await page.evaluate(() => {
      window.__aurigaMockHost?.setNextReconnectOutcome({
        ok: false,
        message: "host.lock 已被其他孤立进程占用",
      });
    });
    await page.getByTestId("reconnect-host-btn").click();
    await expect(page.getByTestId("host-disconnect-banner")).toBeVisible();
    await expect(page.getByTestId("workbench-banner")).toContainText("host.lock");
    await expect(page.getByTestId("reconnect-host-btn")).toBeEnabled();

    await page.evaluate(() => {
      window.__aurigaMockHost?.setNextReconnectOutcome({ ok: true });
    });
    await page.getByTestId("reconnect-host-btn").click();
    await expect(page.getByTestId("host-status-badge")).toHaveAttribute("data-state", "connected");
    await expect(page.getByTestId("host-disconnect-banner")).toHaveCount(0);
    await expect(page.getByTestId("active-session-header")).toContainText("Beta 历史只读排查");
    expect(await page.evaluate(() => window.__aurigaMockHost?.getReconnectHostCalls() ?? -1)).toBe(2);

    // 3. 窄视口 (390x600) 下验证外部会话、宿主运维（含超长备份路径）与 RawInspector（超长 JSON）三平台零溢出。
    await page.setViewportSize({ width: 390, height: 600 });
    await page.evaluate(() => {
      window.__aurigaMockHost?.injectWideOverflowSamples("sess-beta");
    });
    await page.locator('[data-testid^="inspect-raw-wide-msg-"]').first().click();
    await expect(page.getByTestId("raw-inspector-drawer")).toBeVisible();
    await assertZeroOverflow(page);
    await page.getByTestId("raw-inspector-close-btn").click();

    await page.getByTestId("nav-tab-external").click();
    await page.getByTestId("external-workspace-input").fill(
      `D:/VeryLongUnbreakableWorkspacePath/${"SEGMENT_".repeat(25)}End`,
    );
    await page.getByTestId("external-list-fetch-btn").click();
    await assertZeroOverflow(page);

    await page.getByTestId("nav-tab-ops").click();

    // 2.1 在 ops 视图停留下验证断连重连失败时 workbench-banner 可见，重连成功后 HostOpsPanel 持新 transport 可直接调用 host_doctor。
    await page.evaluate(() => {
      window.__aurigaMockHost?.triggerHostDisconnect("ops 视图断连回归");
      window.__aurigaMockHost?.setNextReconnectOutcome({
        ok: false,
        message: "ops-lock-busy",
      });
    });
    await page.getByTestId("reconnect-host-btn").click();
    await expect(page.getByTestId("workbench-banner")).toContainText("ops-lock-busy");
    await page.evaluate(() => {
      window.__aurigaMockHost?.setNextReconnectOutcome({ ok: true });
    });
    await page.getByTestId("reconnect-host-btn").click();
    await expect(page.getByTestId("host-status-badge")).toHaveAttribute("data-state", "connected");
    await page.getByTestId("host-doctor-btn").click();
    await expect(page.getByTestId("host-doctor-result")).toContainText("OS: windows");

    await page.getByTestId("host-backup-path-input").fill(
      `D:/VeryLongBackupDir/${"A".repeat(120)}/backup.auribak`,
    );
    await page.getByTestId("host-backup-create-btn").click();
    await expect(page.getByTestId("host-backup-result")).toBeVisible();

    const trigger = page.getByTestId("platform-select-trigger");
    for (const label of ["macOS", "Windows", "Linux"]) {
      await trigger.click();
      await page.getByRole("option", { name: label }).click();
      await assertZeroOverflow(page);
    }

    await expect(page.locator("select")).toHaveCount(0);
    guards.assertZeroErrors();
  });
});

function buildTestPairingCode(payload: Record<string, unknown>): string {
  const json = JSON.stringify(payload);
  const b64 = Buffer.from(json, "utf8")
    .toString("base64")
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/g, "");
  return `auriga-pair:v1:${b64}`;
}

test.describe("WKBN-011~013: M4 多节点、纯远程引导与宿主远程运维双内核验证", () => {
  test("WKBN-011: 首次启动引导、纯远程切回本机、多节点分组权限裁剪与 Blob 参数兼容", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    const requestedUrls: string[] = [];

    await page.route("**/__mock_blobs/*", async (route) => {
      requestedUrls.push(route.request().url());
      const body = "REMOTE_NODE_BLOB_RANGE_OK\nline-2";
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

    // 1. 首次启动 pending_mode_choice 弹窗 -> 选择纯远程 -> 点击开启本机宿主
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?mode=pending_mode_choice");
    await expect(page.getByTestId("startup-mode-dialog")).toBeVisible();
    await expect(page.getByTestId("host-disconnect-banner")).toHaveCount(0);

    await page.getByTestId("startup-choose-remote-only-btn").click();
    await expect(page.getByTestId("startup-mode-dialog")).toHaveCount(0);
    await expect(page.getByTestId("remote-only-empty-view")).toBeVisible();
    await expect(page.getByTestId("nav-tab-ops")).toHaveCount(0);
    await expect(page.getByTestId("nav-tab-external")).toHaveCount(0);
    await expect(page.getByTestId("enable-local-host-btn")).toBeVisible();

    await page.getByTestId("enable-local-host-btn").click();
    await expect(page.getByTestId("remote-only-empty-view")).toHaveCount(0);
    await expect(page.getByTestId("nav-tab-ops")).toBeVisible();
    await expect(page.getByTestId("host-status-badge")).toHaveAttribute("data-state", "connected");

    // 对照 mode=local_host 不弹窗
    await page.goto("/?mode=local_host");
    await expect(page.getByTestId("startup-mode-dialog")).toHaveCount(0);

    // 2. 多节点分组侧栏、权限裁剪与单段 /__mock_blobs/<id>?nodeId= 兼容验证
    await page.goto("/?multinode=1");
    await expect(page.getByTestId("node-group-auriga-preview")).toBeVisible();
    await expect(page.getByTestId("node-group-remote-gpu-1")).toBeVisible();
    await expect(page.getByTestId("node-group-remote-notify-2")).toBeVisible();

    await page.getByTestId("node-select-remote-gpu-1").click();
    await expect(page.getByTestId("nav-tab-ops")).toHaveCount(0);
    await expect(page.getByTestId("active-session-header")).toContainText("远端多节点训练会话");

    // 触发远程节点 Blob 分片读取并核验单段兼容 URL + nodeId 参数
    await page.getByTestId("tool-expand-remote-tool-remote-gpu-1").click();
    const blobBtn = page.getByTestId("tool-load-blob-blob-remote-demo-1");
    await expect(blobBtn).toBeVisible();
    await blobBtn.click();
    expect(requestedUrls.some((u) => u.includes("/__mock_blobs/blob-remote-demo-1?nodeId=remote-gpu-1"))).toBe(
      true,
    );

    // 切换至 remote_notifier 节点：禁止读写会话且无运维入口
    await page.getByTestId("node-select-remote-notify-2").click();
    await expect(page.getByTestId("workbench-prompt-input")).toHaveCount(0);
    await expect(page.getByTestId("nav-tab-ops")).toHaveCount(0);

    // 3. 窄视口 (390x600) 防溢出与零 select
    await page.setViewportSize({ width: 390, height: 600 });
    await assertZeroOverflow(page);
    await expect(page.locator("select")).toHaveCount(0);
    guards.assertZeroErrors();
  });

  test("WKBN-012: 远程配对码防泄露预检、2A 轮询状态、四类断连分类与高频系统事件节流", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?mode=remote_only");

    await page.getByTestId("open-add-remote-node-btn").click();
    await expect(page.getByTestId("remote-pairing-modal")).toBeVisible();

    // 1. 非法输入与明文 http/ws、非 64-hex SPKI 全部前端拦截（submit 调用次数 === 0）
    await page.getByTestId("pairing-submit-btn").click();
    await expect(page.getByTestId("pairing-validation-error")).toBeVisible();

    const validSpki = "0123456789abcdef".repeat(4);
    const badSamples = [
      "http://127.0.0.1:8443",
      "auriga-pair:v1:not_valid_base64!!!",
      buildTestPairingCode({
        v: 1,
        url: "http://10.0.0.2:8080",
        nodeId: "node_plain_http",
        spkiSha256: validSpki,
        pairingToken: "tok_bad_http",
        expiresAtMs: Date.now() + 60_000,
      }),
      buildTestPairingCode({
        v: 1,
        url: "ws://10.0.0.2:8080",
        nodeId: "node_plain_ws",
        spkiSha256: validSpki,
        pairingToken: "tok_bad_ws",
        expiresAtMs: Date.now() + 60_000,
      }),
      buildTestPairingCode({
        v: 1,
        url: "https://10.0.0.2:8443",
        nodeId: "node_bad_spki",
        spkiSha256: "deadbeef",
        pairingToken: "tok_bad_spki",
        expiresAtMs: Date.now() + 60_000,
      }),
    ];
    for (const bad of badSamples) {
      await page.getByTestId("pairing-code-input").fill(bad);
      await expect(page.getByTestId("pairing-validation-error")).toBeVisible();
    }
    expect(await page.evaluate(() => window.__aurigaMockHost?.getPairingSubmitCalls() ?? -1)).toBe(
      0,
    );

    // 2. 粘贴 wss:// 与 https:// 配对码，校验分段 SPKI 展示及弹窗 DOM 零出现 pairingToken / auriga-pair:v1:
    const secretTokWss = "ultra_secret_wss_token_9911";
    const validWssCode = buildTestPairingCode({
      v: 1,
      url: "wss://10.8.0.12:8443",
      nodeId: "node-wss-check",
      spkiSha256: validSpki,
      pairingToken: secretTokWss,
      expiresAtMs: Date.now() + 180_000,
    });
    await page.getByTestId("pairing-code-input").fill(validWssCode);
    await expect(page.getByTestId("pairing-preview-url")).toContainText("wss://10.8.0.12:8443");
    await expect(page.getByTestId("pairing-preview-spki")).toContainText("0123 4567 89ab cdef");

    const secretTokHttps = "ultra_secret_https_token_7744";
    const validHttpsCode = buildTestPairingCode({
      v: 1,
      url: "https://10.8.0.15:8443",
      nodeId: "node-remote-paired",
      spkiSha256: validSpki,
      pairingToken: secretTokHttps,
      expiresAtMs: Date.now() + 180_000,
    });
    await page.getByTestId("pairing-code-input").fill(validHttpsCode);
    await page.getByTestId("pairing-label-input").fill("北京集群主机");
    await expect(page.getByTestId("pairing-preview-url")).toContainText("https://10.8.0.15:8443");

    const domSecretsExposed = await page.evaluate(
      ([tok1, tok2]) => {
        const modal = document.querySelector('[data-testid="remote-pairing-modal"]');
        if (!modal) return "missing_modal";
        const chunks: string[] = [modal.textContent ?? ""];
        modal.querySelectorAll("*").forEach((el) => {
          for (const attr of Array.from(el.attributes)) {
            chunks.push(attr.value);
          }
          if (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) {
            chunks.push(el.value);
          }
        });
        const joined = chunks.join("\n");
        if (joined.includes("auriga-pair:v1:")) return "leaked_prefix";
        if (joined.includes(tok1 ?? "") || joined.includes(tok2 ?? "")) return "leaked_token";
        return "clean";
      },
      [secretTokWss, secretTokHttps],
    );
    expect(domSecretsExposed).toBe("clean");

    // 提交配对并等待 2A 轮询批准入列
    await page.getByTestId("pairing-submit-btn").click();
    await expect(page.getByTestId("node-group-node-remote-paired")).toBeVisible({ timeout: 5000 });

    // 测试 rejected / expired 负向轮询反馈
    for (const outcome of ["rejected", "expired"] as const) {
      await page.evaluate((nextOut) => {
        window.__aurigaMockHost?.setNextPairingOutcome(nextOut);
      }, outcome);
      await page.getByTestId("open-add-remote-node-btn").click();
      await page.getByTestId("pairing-code-input").fill(
        buildTestPairingCode({
          v: 1,
          url: "https://10.8.0.99:8443",
          nodeId: `node-${outcome}`,
          spkiSha256: validSpki,
          pairingToken: `tok_${outcome}`,
          expiresAtMs: Date.now() + 120_000,
        }),
      );
      await page.getByTestId("pairing-submit-btn").click();
      await expect(page.getByTestId("pairing-poll-error")).toBeVisible({ timeout: 5000 });
      await page.getByTestId("pairing-modal-cancel-btn").click();
    }

    // 3. 四类断连分类提示 + 手动断开/重连/移除
    for (const [cat, expectedKeyword] of [
      ["network_unreachable", "network_unreachable"],
      ["tls_spki_mismatch", "tls_spki_mismatch"],
      ["auth_rejected", "auth_rejected"],
      ["self_loopback", "self_loopback"],
    ] as const) {
      await page.evaluate((category) => {
        window.__aurigaMockHost?.injectRemoteNodeState({
          nodeId: "node-remote-paired",
          status: "disconnected",
          disconnectCategory: category,
          errorMessage: category,
        });
      }, cat);
      await expect(page.getByTestId("node-disconnect-category-node-remote-paired")).toContainText(
        expectedKeyword,
      );
    }

    await page.getByTestId("node-reconnect-node-remote-paired").click();
    await expect(page.getByTestId("node-disconnect-category-node-remote-paired")).toHaveCount(0);
    await page.getByTestId("node-disconnect-node-remote-paired").click();
    await expect(page.getByTestId("node-reconnect-node-remote-paired")).toBeVisible();

    // 4. 300ms 内连续派发 5 次系统唤醒事件，节流断言仅触发 1 次探活调用
    const baselineProbes = await page.evaluate(
      () => window.__aurigaMockHost?.getProbeRemoteConnectionsCalls() ?? 0,
    );
    await page.evaluate(async () => {
      for (let i = 0; i < 5; i += 1) {
        window.dispatchEvent(new Event("online"));
        window.dispatchEvent(new Event("focus"));
        document.dispatchEvent(new Event("visibilitychange"));
        await new Promise((r) => setTimeout(r, 20));
      }
    });
    const afterProbes = await page.evaluate(
      () => window.__aurigaMockHost?.getProbeRemoteConnectionsCalls() ?? 0,
    );
    expect(afterProbes - baselineProbes).toBe(1);

    // 窄视口防溢出并测移除节点
    await page.setViewportSize({ width: 390, height: 600 });
    await assertZeroOverflow(page);
    await page.getByTestId("node-remove-node-remote-paired").click();
    await expect(page.getByTestId("node-group-node-remote-paired")).toHaveCount(0);
    await expect(page.locator("select")).toHaveCount(0);
    guards.assertZeroErrors();
  });

  test("WKBN-013: HostOpsPanel 远程网关热开关、配对码签发、2A 审批与设备撤销交互", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);

    // 1. 权限裁剪对照：remote_client 与 remote_notifier 彻底隐藏远程运维；local_admin 默认进入 ops 且可见远程运维
    for (const scope of ["remote_client", "remote_notifier"]) {
      await page.goto(`/?scope=${scope}`);
      await expect(page.getByTestId("nav-tab-ops")).toHaveCount(0);
      await expect(page.getByTestId("host-ops-remote-card")).toHaveCount(0);
    }

    await page.goto("/?scope=local_admin");
    await expect(page.getByTestId("host-ops-remote-card")).toBeVisible();

    // 2. local_owner 下进入 ops 面板测试远程网关热开关
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?scope=local_owner");
    await page.getByTestId("nav-tab-ops").click();
    await expect(page.getByTestId("host-ops-remote-card")).toBeVisible();

    // 留空监听地址以自签名开启 -> 确认弹窗展示默认 127.0.0.1:0、SelfSignedSpkiPinned 与 SPKI，点取消零调用
    await page.getByTestId("remote-enable-btn").click();
    const enableDialog = page.getByTestId("remote-enable-confirm-dialog");
    await expect(enableDialog).toContainText("127.0.0.1:0");
    await expect(enableDialog).toContainText("SelfSignedSpkiPinned");
    await expect(enableDialog).toContainText("1234 5678 90ab cdef");
    await page.getByTestId("remote-enable-confirm-dialog-cancel").click();
    expect(
      await page.evaluate(() => window.__aurigaMockHost?.getRemoteGatewayEnableCalls() ?? -1),
    ).toBe(0);

    // 切换自定义 PEM -> 先预检叶证书 SPKI 再确认开启
    await page.getByTestId("remote-tls-mode-select-trigger").click();
    await page.getByRole("option", { name: /自定义 PEM/ }).click();
    await page.getByTestId("remote-listen-addr-input").fill("127.0.0.1:9443");
    await page.getByTestId("remote-cert-pem-input").fill("D:/Certs/server.crt");
    await page.getByTestId("remote-key-pem-input").fill("D:/Certs/server.key");
    await page.getByTestId("remote-enable-btn").click();
    await expect(enableDialog).toContainText("fedc ba98 7654 3210");
    await expect(enableDialog).toContainText("127.0.0.1:9443");
    await page.getByTestId("remote-enable-confirm-dialog-confirm").click();

    await expect(page.getByTestId("remote-gateway-listen-addr")).toContainText("127.0.0.1:9443");
    await expect(page.getByTestId("remote-disable-btn")).toBeVisible();

    // 3. 短期配对码签发：TTL 越界前端拦截 -> 合法签发显示倒计时与无中继提示及安全复制
    await expect(page.getByTestId("remote-pairing-issue-section")).toContainText("无中心中继");
    await page.getByTestId("remote-pairing-ttl-input").fill("15");
    await page.getByTestId("remote-issue-pairing-code-btn").click();
    await expect(page.getByTestId("remote-ops-error")).toBeVisible();

    await page.getByTestId("remote-pairing-ttl-input").fill("601");
    await page.getByTestId("remote-issue-pairing-code-btn").click();
    await expect(page.getByTestId("remote-ops-error")).toBeVisible();

    await page.getByTestId("remote-pairing-ttl-input").fill("300");
    await page.getByTestId("remote-issue-pairing-code-btn").click();
    await expect(page.getByTestId("remote-issued-pairing-card")).toBeVisible();
    await expect(page.getByTestId("remote-pairing-countdown")).toContainText("秒");
    await page.getByTestId("remote-copy-pairing-code-btn").click();
    await expect(page.getByTestId("remote-copy-feedback")).toBeVisible();

    // 4. 2A 待审队列按真实字段展示并完成批准与拒绝
    const reqAlpha = page.getByTestId("pending-pairing-req-pair-alpha");
    await expect(reqAlpha).toContainText("dev_mobile_alpha");
    await expect(reqAlpha).toContainText("aaaa 1111 bbbb 2222");

    await page.getByTestId("pairing-approve-btn-req-pair-alpha").click();
    const approveDialog = page.getByTestId("pairing-approve-confirm-dialog");
    await expect(approveDialog).toContainText("dev_mobile_alpha");
    await page.getByTestId("pairing-approve-confirm-dialog-confirm").click();
    await expect(page.getByTestId("pending-pairing-req-pair-alpha")).toHaveCount(0);

    await page.getByTestId("pairing-reject-btn-req-pair-beta").click();
    await expect(page.getByTestId("pending-pairing-req-pair-beta")).toHaveCount(0);

    // 5. 已配对设备列表二次确认撤销并检验窄视口无溢出
    await expect(page.getByTestId("paired-device-dev_mobile_alpha")).toBeVisible();
    await page.getByTestId("device-revoke-btn-dev_mobile_alpha").click();
    await page.getByTestId("device-revoke-confirm-dialog-cancel").click();
    await expect(page.getByTestId("device-status-pill-dev_mobile_alpha")).toContainText("已授权");

    await page.getByTestId("device-revoke-btn-dev_mobile_alpha").click();
    await page.getByTestId("device-revoke-confirm-dialog-confirm").click();
    await expect(page.getByTestId("device-status-pill-dev_mobile_alpha")).toContainText("已撤销");

    // 关闭远程网关 + 窄视口 390x600 防溢出检查
    await page.getByTestId("remote-disable-btn").click();
    await expect(page.getByTestId("remote-enable-btn")).toBeVisible();

    await page.setViewportSize({ width: 390, height: 600 });
    await assertZeroOverflow(page);
    await expect(page.locator("select")).toHaveCount(0);
    guards.assertZeroErrors();
  });

  test("WKBN-014: 多节点存储拆解账单、软水位提醒、二次确认瘦身与远程权限严格裁剪", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);

    // 1. 本机 local_owner：先在 1280x800 下加载多节点工作台，核验顶栏软水位徽标、HostOpsPanel 存储账单与二次确认瘦身
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?multinode=1");
    await expect(page.getByTestId("host-status-badge")).toContainText("Connected (local_owner)");
    await expect(page.getByTestId("node-storage-warning-pill")).toBeVisible();
    await expect(page.locator("select")).toHaveCount(0);

    await page.getByTestId("nav-tab-ops").click();
    await expect(page.getByTestId("host-ops-panel")).toBeVisible();
    await expect(page.getByTestId("host-ops-storage-card")).toBeVisible();
    await expect(page.getByTestId("node-storage-panel")).toBeVisible();

    // 校验存储拆解核心指标、Freelist、子代理万分比占比、blobs 四分类、本机参考目录路径与纯提示软水位横幅
    await expect(page.getByTestId("storage-managed-total")).toContainText("MiB");
    await expect(page.getByTestId("storage-disk-available")).toContainText("2 GiB");
    await expect(page.getByTestId("storage-control-db-bytes")).toContainText("128 KiB");
    await expect(page.getByTestId("storage-transcript-db-bytes")).toContainText("6 MiB");
    await expect(page.getByTestId("storage-transcript-wal-bytes")).toContainText("512 KiB");
    await expect(page.getByTestId("storage-transcript-pages-summary")).toContainText("空闲 64 页");
    await expect(page.getByTestId("storage-subagent-share")).toContainText("24.50%");
    await expect(page.getByTestId("storage-blobs-attachments")).toContainText("1 MiB");
    await expect(page.getByTestId("storage-blobs-inline-media")).toContainText("2 MiB");
    await expect(page.getByTestId("storage-blobs-offloaded-text")).toContainText("3 MiB");
    await expect(page.getByTestId("storage-blobs-ephemeral")).toContainText("128 KiB");
    await expect(page.getByTestId("storage-native-path-codex")).toContainText("C:\\Users\\demo\\.codex");
    await expect(page.getByTestId("storage-native-path-codex")).toHaveAttribute("data-redacted", "false");
    await expect(page.getByTestId("storage-soft-warning-banner")).toBeVisible();

    // 窄视口 900x700 核验 HostOpsPanel + NodeStoragePanel 无溢出
    await page.setViewportSize({ width: 900, height: 700 });
    await assertZeroOverflow(page);

    // 点击一键瘦身先取消（零派发 storage_compact_cold），再确认执行瘦身并刷新账单
    const compactBeforeCancel = await page.evaluate(
      () =>
        (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
          (c) => c.action === "storage_compact_cold",
        ).length,
    );
    expect(compactBeforeCancel).toBe(0);

    await page.getByTestId("storage-compact-btn").click();
    const compactDialog = page.getByTestId("storage-compact-confirm-dialog");
    await expect(compactDialog).toBeVisible();
    await expect(compactDialog).toContainText(
      "仅折叠已归档会话与已完结子代理过程输出，永久保留全部主对话与图像附件",
    );
    await page.getByTestId("storage-compact-confirm-dialog-cancel").click();
    await expect(compactDialog).toHaveCount(0);

    const compactAfterCancel = await page.evaluate(
      () =>
        (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
          (c) => c.action === "storage_compact_cold",
        ).length,
    );
    expect(compactAfterCancel).toBe(0);

    const statsCountBeforeCompact = await page.evaluate(
      () =>
        (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
          (c) => c.action === "storage_stats" && c.nodeId === "auriga-preview",
        ).length,
    );

    await page.getByTestId("storage-compact-btn").click();
    await page.getByTestId("storage-compact-confirm-dialog-confirm").click();
    await expect(compactDialog).toHaveCount(0);
    await expect(page.getByTestId("storage-compact-result")).toContainText("已完成冷态瘦身");
    await expect(page.getByTestId("storage-compact-result")).toContainText("释放逻辑正文");
    await expect(page.getByTestId("storage-compaction-counts")).toContainText("0 会话 · 0 子代理");
    // 确认 cm-* 图像附件体积永久保留不被扣减
    await expect(page.getByTestId("storage-blobs-inline-media")).toContainText("2 MiB");

    const statsCountAfterCompact = await page.evaluate(
      () =>
        (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
          (c) => c.action === "storage_stats" && c.nodeId === "auriga-preview",
        ).length,
    );
    expect(statsCountAfterCompact).toBeGreaterThan(statsCountBeforeCompact);

    // 2. 切换至 remote_client 远程节点 (remote-gpu-1)：进入独立节点存储视图、验证路径脱敏与本机运维零渲染
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.getByTestId("nav-tab-chat").click();
    await page.getByTestId("node-select-remote-gpu-1").click();

    await expect(page.getByTestId("nav-tab-ops")).toHaveCount(0);
    await expect(page.getByTestId("host-ops-panel")).toHaveCount(0);
    await expect(page.getByTestId("nav-tab-storage")).toBeVisible();
    await expect(page.getByTestId("node-storage-warning-pill")).toBeVisible();

    await page.getByTestId("nav-tab-storage").click();
    await expect(page.getByTestId("remote-storage-view")).toBeVisible();
    await expect(page.getByTestId("node-storage-panel")).toBeVisible();
    await expect(page.getByTestId("storage-soft-warning-banner")).toBeVisible();
    await expect(page.getByTestId("storage-subagent-share")).toContainText("31.25%");
    await expect(page.getByTestId("storage-native-path-codex")).toHaveAttribute("data-redacted", "true");
    await expect(page.getByTestId("storage-native-path-codex")).toContainText("已脱敏隐藏宿主机路径");
    await expect(page.getByTestId("storage-native-path-pi")).toHaveAttribute("data-redacted", "true");

    // 严禁在 remote_client 视图 DOM 全文出现任何宿主机绝对路径或本机专属运维入口/按钮
    const remoteDomAudit = await page.evaluate(() => {
      const bodyText = document.body.innerText ?? "";
      const hostOnlyTestIds = [
        "host-ops-panel",
        "host-ops-remote-card",
        "remote-enable-btn",
        "remote-disable-btn",
        "remote-issue-pairing-code-btn",
        "remote-pending-requests-section",
        "remote-paired-devices-section",
        "host-ops-backup-card",
        "host-backup-create-btn",
        "host-ops-shutdown-card",
        "host-shutdown-btn",
        "host-doctor-btn",
      ];
      const leakedCounts = Object.fromEntries(
        hostOnlyTestIds.map((id) => [id, document.querySelectorAll(`[data-testid="${id}"]`).length]),
      );
      return {
        hasWindowsAbsPath: /[A-Za-z]:\\Users\\/i.test(bodyText),
        hasPosixAbsPath: /\/(?:home|Users)\//i.test(bodyText),
        leakedCounts,
      };
    });
    expect(remoteDomAudit.hasWindowsAbsPath).toBe(false);
    expect(remoteDomAudit.hasPosixAbsPath).toBe(false);
    for (const [id, count] of Object.entries(remoteDomAudit.leakedCounts)) {
      expect(count, `remote_client 下禁止渲染本机专属元素 ${id}`).toBe(0);
    }

    // 900x700 窄视口验证 remote-storage-view 零溢出，并执行一次远程节点二次确认瘦身
    await page.setViewportSize({ width: 900, height: 700 });
    await assertZeroOverflow(page);

    await page.getByTestId("storage-compact-btn").click();
    await expect(page.getByTestId("storage-compact-confirm-dialog")).toBeVisible();
    await page.getByTestId("storage-compact-confirm-dialog-confirm").click();
    await expect(page.getByTestId("storage-compact-result")).toContainText("已完成冷态瘦身");
    await expect(page.getByTestId("storage-compaction-counts")).toContainText("0 会话 · 0 子代理");
    await page.getByTestId("storage-refresh-btn").click();
    await expect(page.getByTestId("remote-storage-view")).toBeVisible();

    const remoteCalls = await page.evaluate(() =>
      (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
        (c) => c.nodeId === "remote-gpu-1",
      ),
    );
    expect(remoteCalls.some((c) => c.action === "storage_compact_cold")).toBe(true);
    expect(remoteCalls.filter((c) => c.action === "storage_stats").length).toBeGreaterThanOrEqual(2);

    // 3. 切换至 remote_notifier 节点：自动回退安全视图，无存储入口、无软水位徽标、零存储指令请求
    await page.getByTestId("nav-tab-chat").click();
    await page.getByTestId("node-select-remote-notify-2").click();
    await expect(page.getByTestId("nav-tab-storage")).toHaveCount(0);
    await expect(page.getByTestId("nav-tab-ops")).toHaveCount(0);
    await expect(page.getByTestId("node-storage-panel")).toHaveCount(0);
    await expect(page.getByTestId("node-storage-warning-pill")).toHaveCount(0);

    const notifierStorageCalls = await page.evaluate(() =>
      (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
        (c) =>
          c.nodeId === "remote-notify-2" &&
          (c.action === "storage_stats" || c.action === "storage_compact_cold"),
      ),
    );
    expect(notifierStorageCalls).toHaveLength(0);

    // 4. 窄视口 900x700 & 标准视口 1280x800 最终溢出、零 select 与零错误守卫
    await assertZeroOverflow(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await assertZeroOverflow(page);
    await expect(page.locator("select")).toHaveCount(0);
    guards.assertZeroErrors();
  });
});

test.describe("WKBN-015: 桌面工作台无阻塞后台预热、纯浏览零拉起与双内核验证", () => {
  test("WKBN-015: 新建挂流后异步预热、冷历史零预热、手势聚焦/首字防抖、静默降级与防溢出", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });

    // 1. 只读与管理态（local_admin / remote_notifier）零预热与零写入口。
    for (const scope of ["local_admin", "remote_notifier"]) {
      await page.goto(`/?scope=${scope}`);
      await expect(page.getByTestId("workbench-prompt-input")).toHaveCount(0);
      const prewarmCalls = await page.evaluate(() =>
        (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
          (c) => c.action === "session_prewarm",
        ),
      );
      expect(prewarmCalls).toHaveLength(0);
    }

    // 2. 新建会话：注入 300ms session_prewarm 延迟，验证 session_create -> Subscribe(CursorStream) -> session_prewarm 序且不阻塞实时流。
    await page.goto("/?scope=local_owner");
    await expect(page.getByTestId("host-status-badge")).toHaveAttribute("data-state", "connected");
    await page.evaluate(() => {
      window.__aurigaMockHost?.setPrewarmOptions({ delayMs: 300 });
    });
    await page.getByTestId("open-create-session-btn").click();
    await page.getByTestId("create-title-input").fill("预热挂流顺序验证");
    await page.getByTestId("submit-create-session-btn").click();
    await expect(page.getByTestId("active-session-header")).toContainText("预热挂流顺序验证");

    const createFlowInfo = await page.evaluate(() => {
      const calls = window.__aurigaMockHost?.getCommandCalls() ?? [];
      const createdCall = calls.find((c) => c.action === "session_create");
      const trace = window.__aurigaMockHost?.getFrameTrace() ?? [];
      const createIdx = trace.indexOf("command:session_create");
      const subIdx = trace.findIndex((t) => t.startsWith("subscribe:cursor_stream:sess-created-"));
      const prewarmIdx = trace.lastIndexOf("command:session_prewarm");
      const streamTarget = subIdx >= 0 ? trace[subIdx]?.replace("subscribe:cursor_stream:", "") : "";
      if (streamTarget) {
        window.__aurigaMockHost?.pushDeltaItem(
          streamTarget,
          "live-during-prewarm-delay",
          "预热延迟期间首屏增量实时抵达",
        );
      }
      return {
        createdCount: createdCall ? 1 : 0,
        createIdx,
        subIdx,
        prewarmIdx,
        streamTarget,
      };
    });
    expect(createFlowInfo.createdCount).toBe(1);
    expect(createFlowInfo.createIdx).toBeGreaterThanOrEqual(0);
    expect(createFlowInfo.subIdx).toBeGreaterThan(createFlowInfo.createIdx);
    expect(createFlowInfo.prewarmIdx).toBeGreaterThan(createFlowInfo.subIdx);
    // 在 prewarm 尚未返回期间，CursorStream 增量必须已经立即渲染。
    await expect(page.getByTestId("timeline-item-live-during-prewarm-delay")).toBeVisible();
    await page.waitForTimeout(350);

    // 3. 点击侧栏既有冷会话 sess-beta 纯浏览多页历史并等待自动聚焦抑制窗口经过：零触发 session_prewarm 与零进程拉起。
    const beforeColdBrowse = await page.evaluate(() => ({
      spawned: window.__aurigaMockHost?.getSpawnedProcessCount() ?? 0,
      prewarms: (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
        (c) => c.action === "session_prewarm",
      ).length,
    }));
    await page.getByTestId("session-select-sess-beta").click();
    await expect(page.getByTestId("timeline-item-beta-msg-1")).toBeVisible();
    await page.getByTestId("load-older-turns-btn").click();
    await expect(page.getByTestId("timeline-item-beta-older-0")).toBeVisible();
    await page.waitForTimeout(320);

    const afterColdBrowse = await page.evaluate(() => ({
      spawned: window.__aurigaMockHost?.getSpawnedProcessCount() ?? 0,
      prewarms: (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
        (c) => c.action === "session_prewarm",
      ).length,
    }));
    expect(afterColdBrowse).toEqual(beforeColdBrowse);

    // 4. 程序性聚焦（无手势 el.focus()）与空白字符输入均零触发；随后输入首个非空字符触发单次预热；运行态不触发。
    await page.evaluate(() => {
      const el = document.querySelector('[data-testid="workbench-prompt-input"]');
      if (el instanceof HTMLInputElement) {
        el.focus();
      }
    });
    await page.keyboard.type("   ");
    await page.waitForTimeout(50);
    const afterProgFocusAndSpaces = await page.evaluate(() =>
      (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
        (c) => c.action === "session_prewarm",
      ).length,
    );
    expect(afterProgFocusAndSpaces).toBe(beforeColdBrowse.prewarms);

    await page.keyboard.type("a");
    await expect
      .poll(() =>
        page.evaluate(() =>
          (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
            (c) => c.action === "session_prewarm",
          ).length,
        ),
      )
      .toBe(beforeColdBrowse.prewarms + 1);

    // 冷却窗内继续输入多个字符绝不重复发送。
    await page.keyboard.type("bcde");
    await page.waitForTimeout(50);
    const afterMoreChars = await page.evaluate(() =>
      (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
        (c) => c.action === "session_prewarm",
      ).length,
    );
    expect(afterMoreChars).toBe(beforeColdBrowse.prewarms + 1);

    // 5. 全新页面：冷会话通过真实用户点击主动聚焦触发单次预热，且切换至运行态会话后零触发预热。
    await page.goto("/?scope=local_owner");
    await page.getByTestId("session-select-sess-beta").click();
    await expect(page.getByTestId("timeline-item-beta-msg-1")).toBeVisible();
    await page.waitForTimeout(300);

    await page.getByTestId("workbench-prompt-input").click();
    await expect
      .poll(() =>
        page.evaluate(() =>
          (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
            (c) => c.action === "session_prewarm",
          ).length,
        ),
      )
      .toBe(1);

    // 通过 session_prompt 进入运行态，确认运行态下再次聚焦/输入不发送 session_prewarm。
    await page.getByTestId("workbench-prompt-input").fill("进入运行态");
    await page.getByTestId("workbench-send-btn").click();
    await expect(page.getByTestId("active-running-indicator")).toBeVisible();

    await page.getByTestId("workbench-prompt-input").click();
    await page.getByTestId("workbench-prompt-input").fill("运行中排队输入");
    await page.waitForTimeout(60);
    const prewarmsDuringRunning = await page.evaluate(() =>
      (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
        (c) => c.action === "session_prewarm",
      ).length,
    );
    expect(prewarmsDuringRunning).toBe(1);

    // 6. 全新页面：通过 Tab 键盘手势聚焦冷会话并注入预热失败，验证静默降级（无 banner/断连）且后续可正常发送。
    await page.goto("/?scope=local_owner");
    await page.getByTestId("session-select-sess-beta").click();
    await expect(page.getByTestId("timeline-item-beta-msg-1")).toBeVisible();
    await page.waitForTimeout(300);
    await page.evaluate(() => {
      window.__aurigaMockHost?.setPrewarmOptions({ failNext: true });
    });
    await page.getByTestId("attach-file-btn").focus();
    await page.keyboard.press("Tab");
    await expect
      .poll(() =>
        page.evaluate(() =>
          (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
            (c) => c.action === "session_prewarm",
          ).length,
        ),
      )
      .toBe(1);
    await page.waitForTimeout(80);
    await expect(page.getByTestId("workbench-banner")).toHaveCount(0);
    await expect(page.getByTestId("host-disconnect-banner")).toHaveCount(0);

    await page.getByTestId("workbench-prompt-input").fill("预热失败降级后继续发送");
    await page.getByTestId("workbench-send-btn").click();
    await expect(page.getByTestId("timeline-scroll-region")).toContainText("预热失败降级后继续发送");

    // 7. 窄视口 (390x600) 与宽视口 (1280x800) 零溢出与零原生 select 核验。
    await assertZeroOverflow(page);
    await page.setViewportSize({ width: 390, height: 600 });
    await assertZeroOverflow(page);
    await expect(page.locator("select")).toHaveCount(0);
    guards.assertZeroErrors();
  });

  test("WKBN-016: Antigravity (agy) 全入口预设、HostOpsPanel 护栏配置、BYOK 推荐、熔断重置及权限裁剪双内核回归", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);

    // 1. 权限裁剪对照：remote_client 与 remote_notifier 即便注入 circuitOpen=agy 也彻底隐藏所有运维与熔断入口
    for (const scope of ["remote_client", "remote_notifier"]) {
      await page.goto(`/?scope=${scope}&circuitOpen=agy`);
      await expect(page.getByTestId("nav-tab-ops")).toHaveCount(0);
      await expect(page.getByTestId("host-ops-harness-card")).toHaveCount(0);
      await expect(page.getByTestId("topbar-harness-circuit-banner")).toHaveCount(0);
    }

    // 2. local_owner 下验证新建会话、外部原生会话与常用预设三处受控选择器均内置 Antigravity (agy)
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?scope=local_owner");

    await page.getByTestId("open-create-session-btn").click();
    await page.getByTestId("create-harness-select-trigger").click();
    await page.getByRole("option", { name: "Antigravity (agy)" }).click();
    await page.getByTestId("create-workspace-input").fill("D:/Workspace/AgyApp");
    await page.getByTestId("create-title-input").fill("Agy E2E 会话");
    await page.getByTestId("submit-create-session-btn").click();
    await expect(page.getByTestId("active-session-header")).toContainText("agy");

    await page.getByTestId("nav-tab-external").click();
    await page.getByTestId("external-harness-select-trigger").click();
    await page.getByRole("option", { name: "Antigravity (agy)" }).click();
    await page.getByTestId("external-workspace-input").fill("D:/Workspace/AgyApp");
    await page.getByTestId("external-list-fetch-btn").click();
    expect(
      await page.evaluate(
        () =>
          window.__aurigaMockHost
            ?.getCommandCalls()
            .some(
              (c) =>
                c.action === "external_sessions_list" &&
                (c.payload as { harnessId?: string }).harnessId === "agy",
            ) ?? false,
      ),
    ).toBe(true);

    // 3. 切回 ops 验证常用预设与本地 Harness 配置卡片（仅 1/2/3 受控选项）、扩展 Doctor 及远程 BYOK 提示
    await page.getByTestId("nav-tab-ops").click();
    await page.getByTestId("preset-harness-select-trigger").click();
    await page.getByRole("option", { name: "Antigravity (agy)" }).click();
    await page.getByTestId("preset-path-input").fill("D:/Workspace/AgyPreset");
    await page.getByTestId("preset-add-btn").click();
    await expect(page.getByTestId("host-ops-presets-card")).toContainText("agy");

    const harnessCard = page.getByTestId("host-ops-harness-card");
    await expect(harnessCard).toBeVisible();
    await expect(page.getByTestId("harness-runtime-item-codex")).toBeVisible();
    await expect(page.getByTestId("harness-runtime-item-pi")).toBeVisible();
    await expect(page.getByTestId("harness-runtime-item-agy")).toBeVisible();

    await page.getByTestId("harness-agy-concurrency-select-trigger").click();
    await expect(page.getByRole("option")).toHaveCount(3);
    await page.getByRole("option", { name: /3 进程/ }).click();

    const longAgyPath = `C:/VeryLongDirectoryForOverflowVerification/${"SEGMENT_".repeat(16)}bin/agy.exe`;
    await page.getByTestId("harness-agy-custom-path-input").fill(longAgyPath);
    await page.getByTestId("harness-agy-save-btn").click();
    await expect(page.getByTestId("harness-agy-save-note")).toBeVisible();
    await expect(page.getByTestId("harness-runtime-item-agy")).toContainText("0/3");
    await expect(page.getByTestId("harness-runtime-item-agy")).toContainText("VeryLongDirectory");

    await page.getByTestId("host-doctor-btn").click();
    await expect(page.getByTestId("doctor-harness-agy")).toBeVisible();
    await expect(page.getByTestId("host-ops-doctor-card")).toContainText("脱敏核验通过");

    // 开启远程网关后验证触发 BYOK 推荐引导
    await page.getByTestId("remote-enable-btn").click();
    await page.getByTestId("remote-enable-confirm-dialog-confirm").click();
    await expect(page.getByTestId("harness-agy-byok-advisory")).toBeVisible();

    // 4. 熔断开启联动（顶栏 + HostOpsPanel）及手动重置闭环
    await page.goto("/?scope=local_owner&circuitOpen=agy");
    await expect(page.getByTestId("topbar-harness-circuit-banner")).toContainText("tos_restricted");
    await page.getByTestId("nav-tab-ops").click();
    await expect(page.getByTestId("ops-harness-circuit-banner")).toContainText("tos_restricted");

    // 点击面板（或顶栏）手动重置按钮后两处横幅同步消失，恢复 closed 态
    await page.getByTestId("ops-reset-circuit-agy").click();
    await expect(page.getByTestId("ops-harness-circuit-banner")).toHaveCount(0);
    await expect(page.getByTestId("topbar-harness-circuit-banner")).toHaveCount(0);
    await expect(page.getByTestId("harness-runtime-item-agy")).toContainText("closed");

    // 5. 窄视口 390x600 在展开超长路径与诊断结果下零水平/垂直溢出、零 <select>、零脚本错误
    await page.getByTestId("harness-agy-custom-path-input").fill(longAgyPath);
    await page.getByTestId("harness-agy-save-btn").click();
    await page.getByTestId("host-doctor-btn").click();
    await expect(page.getByTestId("doctor-harness-agy")).toBeVisible();
    await page.setViewportSize({ width: 390, height: 600 });
    await assertZeroOverflow(page);
    await expect(page.locator("select")).toHaveCount(0);
    guards.assertZeroErrors();
  });

  test("WKBN-017: HostOpsPanel RemoteNotifier 2A 角色审批警示、推送绑定脱敏摘要、分级撤销及视图隔离", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);

    // 1. remote_client 与 remote_notifier 严格隔离，HostOpsPanel 及远程治理控件计数必须为 0
    for (const scope of ["remote_client", "remote_notifier"]) {
      await page.goto(`/?scope=${scope}`);
      await expect(page.getByTestId("host-ops-panel")).toHaveCount(0);
      await expect(page.getByTestId("remote-pending-requests-section")).toHaveCount(0);
      await expect(page.getByTestId("remote-paired-devices-section")).toHaveCount(0);
      await expect(page.getByTestId("remote-devices-role-counts")).toHaveCount(0);
    }

    // 2. local_owner 下加载多端推送绑定治理测试夹具并校验 2A 待审角色警示与弹窗
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?scope=local_owner");
    await page.getByTestId("nav-tab-ops").click();
    await expect(page.getByTestId("host-ops-remote-card")).toBeVisible();

    const secrets = await page.evaluate(() => window.__aurigaMockHost?.injectPushGovernanceFixture());
    expect(secrets).toBeTruthy();

    await expect(page.getByTestId("pending-role-badge-req-pair-alpha")).toContainText("client");
    await expect(page.getByTestId("pending-role-warning-req-pair-alpha")).toHaveCount(0);
    await expect(page.getByTestId("pending-role-badge-req-pair-beta")).toContainText("notifier");
    await expect(page.getByTestId("pending-role-warning-req-pair-beta")).toContainText(
      "RemoteNotifier",
    );

    // 点击批准 notifier 弹出确认弹窗：验证最小作用域提示 + 分段 SPKI 指纹，先取消再确认批准
    await page.getByTestId("pairing-approve-btn-req-pair-beta").click();
    const approveDialog = page.getByTestId("pairing-approve-confirm-dialog");
    await expect(approveDialog).toContainText("RemoteNotifier");
    await expect(approveDialog).toContainText("AttentionDigest");
    await expect(approveDialog).toContainText("9999 8888 7777 6666");
    await page.getByTestId("pairing-approve-confirm-dialog-cancel").click();
    await expect(page.getByTestId("pending-pairing-req-pair-beta")).toBeVisible();

    await page.getByTestId("pairing-approve-btn-req-pair-beta").click();
    await page.getByTestId("pairing-approve-confirm-dialog-confirm").click();
    await expect(page.getByTestId("pending-pairing-req-pair-beta")).toHaveCount(0);

    // 3. 验证已配对设备角色分布计数与脱敏推送绑定徽章，及 paired_devices 实时 Watch 推送刷新
    await expect(page.getByTestId("remote-devices-role-counts")).toContainText(
      "客户端 2 · 通知中继 1（有效 1）",
    );
    await expect(page.getByTestId("device-push-binding-badge-dev_notifier_beta")).toContainText(
      "托管推送目标：1 台",
    );
    await expect(page.getByTestId("device-push-binding-badge-dev_mobile_bound")).toContainText(
      "推送已绑定中继：dev_notifier_beta",
    );

    await page.evaluate(() => {
      window.__aurigaMockHost?.pushPairedDevicesWatchSnapshot([
        {
          deviceId: "dev_existing_workstation",
          role: "client",
          revoked: false,
          authGeneration: 1,
          publicKeyFingerprint: "abcdef0123456789".repeat(4),
          pushTargetConfigured: false,
          pushBindingNotifierId: null,
        },
        {
          deviceId: "dev_mobile_bound",
          role: "client",
          revoked: false,
          authGeneration: 2,
          publicKeyFingerprint: "1122334455667788".repeat(4),
          pushTargetConfigured: true,
          pushBindingNotifierId: "dev_notifier_beta",
        },
        {
          deviceId: "dev_notifier_beta",
          role: "notifier",
          revoked: false,
          authGeneration: 1,
          publicKeyFingerprint: "9999888877776666555544443333222211110000aaaabbbbccccddddeeeeffff",
          boundPushTargetCount: 2,
        },
      ]);
    });
    await expect(page.getByTestId("device-push-binding-badge-dev_notifier_beta")).toContainText(
      "托管推送目标：2 台",
    );

    // 4. 全量 DOM 与属性零泄漏核验：原始 HPKE 公钥与 pt_<32hex> 出现次数严格为 0
    const domAudit = await page.evaluate(
      ({ pub, pt }) => {
        const html = document.documentElement.outerHTML;
        const text = document.body.innerText;
        return {
          hasPub: html.includes(pub) || text.includes(pub),
          hasPt:
            html.includes(pt) ||
            text.includes(pt) ||
            /pt_[0-9a-f]{32}/i.test(html) ||
            /pt_[0-9a-f]{32}/i.test(text),
        };
      },
      {
        pub: secrets!.secretHpkePubkey,
        pt: secrets!.secretPushTargetId,
      },
    );
    expect(domAudit).toEqual({ hasPub: false, hasPt: false });

    // 5. 分级撤销弹窗核验：client 强调清除 HPKE 公钥 -> 取消 -> notifier 强调级联擦除并联动刷新
    await page.getByTestId("device-revoke-btn-dev_mobile_bound").click();
    const revokeDialog = page.getByTestId("device-revoke-confirm-dialog");
    await expect(revokeDialog).toContainText("HPKE 公钥");
    await page.getByTestId("device-revoke-confirm-dialog-cancel").click();
    await expect(page.getByTestId("device-status-pill-dev_mobile_bound")).toContainText("已授权");

    await page.getByTestId("device-revoke-btn-dev_notifier_beta").click();
    await expect(revokeDialog).toContainText("级联擦除");
    await page.getByTestId("device-revoke-confirm-dialog-confirm").click();

    await expect(page.getByTestId("device-status-pill-dev_notifier_beta")).toContainText("已撤销");
    await expect(page.getByTestId("device-push-binding-badge-dev_notifier_beta")).toContainText(
      "托管推送目标：0 台",
    );
    await expect(page.getByTestId("device-push-binding-badge-dev_mobile_bound")).toContainText(
      "推送绑定：未配置",
    );
    await expect(page.getByTestId("remote-devices-role-counts")).toContainText("有效 0");

    // 6. 窄视口 390x600 跨内核防溢出、零原生 <select> 与零控制台报错核验
    await page.setViewportSize({ width: 390, height: 600 });
    await assertZeroOverflow(page);
    await expect(page.locator("select")).toHaveCount(0);
    guards.assertZeroErrors();
  });

  test("WKBN-018: 运行中排队提示词取消后 FIFO 留痕徽标、历史回放与 XSS 零执行及窄屏防溢出", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/");
    await expect(page.getByTestId("desktop-shell")).toBeVisible();

    // 1. 切换冷会话 sess-beta 并展开历史页：验证正常历史 user_prompt 无取消徽标，
    //    历史 cancelled_queued 条目显示“已取消（未派发）”徽标且 XSS 载荷仅纯文本展示、零脚本执行。
    await page.getByTestId("session-select-sess-beta").click();
    await expect(page.getByTestId("timeline-item-beta-msg-1")).toBeVisible();
    await page.getByTestId("load-older-turns-btn").click();

    const normalHistCard = page.getByTestId("timeline-item-beta-older-0");
    await expect(normalHistCard).toBeVisible();
    await expect(normalHistCard).not.toContainText("已取消（未派发）");
    expect(await normalHistCard.getAttribute("data-prompt-status")).toBeNull();

    const cancelledHistCard = page.getByTestId("timeline-item-beta-older-cancelled-1");
    await expect(cancelledHistCard).toBeVisible();
    await expect(cancelledHistCard).toHaveAttribute("data-prompt-status", "cancelled_queued");
    await expect(
      page.getByTestId("timeline-prompt-status-beta-older-cancelled-1"),
    ).toContainText("已取消（未派发）");
    await expect(cancelledHistCard).toContainText("<script>window.__aurigaXss=2821</script>");

    // 2. 启动运行中回合后连发两条排队提示词：排队等待期绝不提前出现在时间线，仅运行指示条累加排队计数。
    const input = page.getByTestId("workbench-prompt-input");
    await input.fill("正常执行启动词");
    await page.getByTestId("workbench-send-btn").click();
    await expect(page.getByTestId("active-running-indicator")).toBeVisible();

    const queuedXssPayload =
      '实时排队未派发-Alpha <script>window.__aurigaXss=2823</script> [xss](javascript:window.__aurigaXss=2824)';
    const queuedSecondPayload = "实时排队未派发-Beta";

    await input.fill(queuedXssPayload);
    await page.getByTestId("workbench-send-btn").click();
    await expect(page.getByTestId("active-running-indicator")).toContainText("排队 1");

    await input.fill(queuedSecondPayload);
    await page.getByTestId("workbench-send-btn").click();
    await expect(page.getByTestId("active-running-indicator")).toContainText("排队 2");

    const timeline = page.getByTestId("timeline-scroll-region");
    await expect(timeline).not.toContainText("实时排队未派发-Alpha");
    await expect(timeline).not.toContainText("实时排队未派发-Beta");

    // 3. 点击“取消运行”，两条未派发排队提示词按 FIFO 落上墙并携带“已取消（未派发）”徽标且保留原文本。
    await page.getByTestId("workbench-cancel-run-btn").click();
    await expect(page.getByTestId("active-running-indicator")).toHaveCount(0);

    const cancelledCards = timeline.locator('[data-prompt-status="cancelled_queued"]');
    // 含历史 beta-older-cancelled-1 + 实时两条取消排队提示词，共 3 条。
    await expect(cancelledCards).toHaveCount(3);
    await expect(cancelledCards.nth(1)).toContainText("已取消（未派发）");
    await expect(cancelledCards.nth(1)).toContainText("实时排队未派发-Alpha");
    await expect(cancelledCards.nth(1)).toContainText("<script>window.__aurigaXss=2823</script>");
    await expect(cancelledCards.nth(2)).toContainText("已取消（未派发）");
    await expect(cancelledCards.nth(2)).toContainText("实时排队未派发-Beta");

    const xssGlobal = await page.evaluate(
      () => (window as unknown as { readonly __aurigaXss?: unknown }).__aurigaXss ?? null,
    );
    expect(xssGlobal).toBeNull();

    // 4. 标准与窄视口 390x600 零横向溢出、零原生 <select>、零控制台或页面异常。
    await assertZeroOverflow(page);
    await page.setViewportSize({ width: 390, height: 600 });
    await assertZeroOverflow(page);
    await expect(page.locator("select")).toHaveCount(0);
    guards.assertZeroErrors();
  });
});
