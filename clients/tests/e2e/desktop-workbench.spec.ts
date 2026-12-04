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
    await expect(page.getByTestId("approval-subagent-appr-sub-2")).toContainText("sub-sec-1");

    // 2. 设置模拟审批延迟，点击第 2 项并校验提交期间全部按钮禁用、防重只发 1 次且载荷精确匹配。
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

    // 预览含恶意 XSS 载荷的未登记会话，校验纯文本渲染且主会话零新增落库。
    await page.getByTestId("external-session-item-ext-nat-xss").click();
    await expect(page.getByTestId("external-preview-list")).toContainText(
      "<script>window.__aurigaXss=11</script>",
    );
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
