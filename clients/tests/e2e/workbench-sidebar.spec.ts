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

async function assertZeroOverflow(page: Page) {
  const metrics = await page.evaluate(() => {
    const doc = document.documentElement;
    const shell = document.querySelector('[data-testid="workbench-shell"]');
    if (!shell) {
      throw new Error("missing workbench-shell");
    }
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
  expect(metrics.docScrollW).toBeLessThanOrEqual(metrics.docClientW);
  expect(metrics.docScrollH).toBeLessThanOrEqual(metrics.docClientH);
  expect(metrics.shellScrollW).toBeLessThanOrEqual(metrics.shellClientW);
  expect(metrics.shellScrollH).toBeLessThanOrEqual(metrics.shellClientH);
}

test.describe("F-03: 左侧三级导航树、单驱动外部会话懒加载与四类受控弹窗双内核验收", () => {
  test("WKBN-028: 三级树折叠、同名目录消歧、置顶、超 3 条折叠、状态筛选、断连探针与底部设置入口", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?sidebar-preview=1");

    await expect(page.getByTestId("workbench-sidebar")).toBeVisible();
    await expect(page.locator("select")).toHaveCount(0);

    // 同节点同名目录自动补齐父路径段消歧
    await expect(
      page.getByTestId("sidebar-dir-label-auriga-preview::D:/Workspace/Auriga"),
    ).toHaveText("Workspace/Auriga");
    await expect(
      page.getByTestId("sidebar-dir-label-auriga-preview::D:/Sandbox/Auriga"),
    ).toHaveText("Sandbox/Auriga");

    // 单目录默认最多展示 3 条，隐藏其余 1 条
    await expect(page.getByTestId("sidebar-session-sess-alpha")).toBeVisible();
    await expect(page.getByTestId("sidebar-session-sess-done-2")).toHaveCount(0);
    await page.getByTestId("sidebar-dir-expand-more-auriga-preview::D:/Workspace/Auriga").click();
    await expect(page.getByTestId("sidebar-session-sess-done-2")).toBeVisible();
    await page.getByTestId("sidebar-dir-collapse-more-auriga-preview::D:/Workspace/Auriga").click();
    await expect(page.getByTestId("sidebar-session-sess-done-2")).toHaveCount(0);

    // 会话行简洁展示，不含代码增删行数噪音（如 +12 / -4）；并补齐状态文字胶囊（#401）
    const sessionRowText = await page.getByTestId("sidebar-session-sess-alpha").innerText();
    expect(sessionRowText).not.toMatch(/\+\d+\s*\/?\s*-\d+/);
    await expect(page.getByTestId("sidebar-session-status-pill-sess-alpha")).toHaveText("待审批");
    await expect(page.getByTestId("sidebar-session-status-pill-sess-run-1")).toHaveText("运行中");
    await expect(page.getByTestId("sidebar-session-status-pill-sess-done-1")).toHaveCount(0);

    // #401: 修复会话行 Harness 右对齐错位 & 悬停渐显 ... 按钮与行内按钮 & 文件夹展开/收缩色阶
    await page.mouse.move(700, 20);
    const threadAlignMetrics = await page.evaluate(() => {
      const row = document.querySelector('[data-testid="sidebar-session-sess-done-1"]');
      const driver = row?.querySelector(".aw-thread-driver");
      const menuBtn = document.querySelector(
        '[data-testid="sidebar-session-menu-sess-done-1"]',
      );
      const pinBtn = document.querySelector(
        '[data-testid="sidebar-dir-pin-auriga-preview::D:/Workspace/Auriga"]',
      );
      if (!row || !driver || !menuBtn || !pinBtn) {
        throw new Error("missing thread row alignment elements");
      }
      const rowRect = row.getBoundingClientRect();
      const driverRect = driver.getBoundingClientRect();
      const menuStyle = getComputedStyle(menuBtn);
      const pinStyle = getComputedStyle(pinBtn);
      return {
        rightDiff: Math.abs(rowRect.right - driverRect.right),
        menuPosition: menuStyle.position,
        menuOpacity: menuStyle.opacity,
        pinOpacity: pinStyle.opacity,
      };
    });
    expect(threadAlignMetrics.rightDiff).toBeLessThanOrEqual(14);
    expect(threadAlignMetrics.menuPosition).toBe("absolute");
    expect(threadAlignMetrics.menuOpacity).toBe("0");
    expect(threadAlignMetrics.pinOpacity).toBe("0");

    await page.getByTestId("sidebar-session-sess-done-1").hover();
    await expect
      .poll(() =>
        page
          .getByTestId("sidebar-session-menu-sess-done-1")
          .evaluate((el) => getComputedStyle(el).opacity),
      )
      .toBe("1");

    // 文件夹色阶：展开 vs 收缩颜色区分，置顶后文件夹图标保持展开色不重复染紫
    const expandedFolderColor = await page
      .locator('[data-testid="sidebar-dir-toggle-auriga-preview::D:/Sandbox/Auriga"] svg')
      .evaluate((el) => getComputedStyle(el).color);
    await page.getByTestId("sidebar-dir-toggle-auriga-preview::D:/Sandbox/Auriga").click();
    const collapsedFolderColor = await page
      .locator('[data-testid="sidebar-dir-toggle-auriga-preview::D:/Sandbox/Auriga"] svg')
      .evaluate((el) => getComputedStyle(el).color);
    expect(collapsedFolderColor).not.toBe(expandedFolderColor);
    await page.getByTestId("sidebar-dir-toggle-auriga-preview::D:/Sandbox/Auriga").click();

    // 目录置顶后排在最前，且置顶按钮立即变为高亮色（即使鼠标仍悬停在按钮上），置顶按钮常驻可见、文件夹颜色不染紫
    const pinTargetBtn = page.getByTestId(
      "sidebar-dir-pin-auriga-preview::D:/Sandbox/Auriga",
    );
    await pinTargetBtn.click();
    const firstDirTestId = await page
      .locator('[data-testid="sidebar-node-auriga-preview"] [data-testid^="sidebar-dir-label-"]')
      .first()
      .getAttribute("data-testid");
    expect(firstDirTestId).toBe("sidebar-dir-label-auriga-preview::D:/Sandbox/Auriga");

    await pinTargetBtn.hover();
    const hoveredPinnedColor = await page.evaluate(() => {
      const pinBtn = document.querySelector(
        '[data-testid="sidebar-dir-pin-auriga-preview::D:/Sandbox/Auriga"]',
      );
      if (!pinBtn) {
        throw new Error("missing pinned dir button");
      }
      const probeAccent = document.createElement("span");
      probeAccent.style.color = "var(--accent)";
      const probeText = document.createElement("span");
      probeText.style.color = "var(--text-primary)";
      document.body.append(probeAccent, probeText);
      const accentColor = getComputedStyle(probeAccent).color;
      const textPrimaryColor = getComputedStyle(probeText).color;
      probeAccent.remove();
      probeText.remove();
      return {
        isHovered: pinBtn.matches(":hover"),
        color: getComputedStyle(pinBtn).color,
        accentColor,
        textPrimaryColor,
      };
    });
    expect(hoveredPinnedColor.isHovered).toBe(true);
    expect(hoveredPinnedColor.color).toBe(hoveredPinnedColor.accentColor);
    expect(hoveredPinnedColor.color).not.toBe(hoveredPinnedColor.textPrimaryColor);

    await page.mouse.move(700, 20);
    const pinnedDirMetrics = await page.evaluate(() => {
      const pinBtn = document.querySelector(
        '[data-testid="sidebar-dir-pin-auriga-preview::D:/Sandbox/Auriga"]',
      );
      const folderSvg = document.querySelector(
        '[data-testid="sidebar-dir-toggle-auriga-preview::D:/Sandbox/Auriga"] svg',
      );
      if (!pinBtn || !folderSvg) {
        throw new Error("missing pinned dir elements");
      }
      return {
        pinOpacity: getComputedStyle(pinBtn).opacity,
        pinColor: getComputedStyle(pinBtn).color,
        folderColor: getComputedStyle(folderSvg).color,
      };
    });
    expect(pinnedDirMetrics.pinOpacity).toBe("1");
    expect(pinnedDirMetrics.pinColor).toBe(hoveredPinnedColor.accentColor);
    expect(pinnedDirMetrics.folderColor).toBe(expandedFolderColor);

    // #401: 左侧栏不再保留重复的本地漏斗过滤按钮
    await expect(page.getByTestId("sidebar-toggle-search")).toHaveCount(0);

    // #455: 顶部状态筛选收敛为单行 4 项（全部 / 待介入 / 运行 / 已完成），「已归档」迁入最左侧 Activity Bar
    await expect(page.getByTestId("sidebar-filter-archived")).toHaveCount(0);
    await expect(page.getByTestId("sidebar-activity-bar")).toBeVisible();
    const filterOverflowMetrics = await page.evaluate(() => {
      const sidebar = document.querySelector('[data-testid="aw-left-sidebar"]');
      const filters = document.querySelector('[data-testid="sidebar-status-filters"]');
      const pillEls = Array.from(
        document.querySelectorAll('[data-testid="sidebar-status-filters"] [data-testid^="sidebar-filter-"]'),
      );
      const doneFilterDot = document.querySelector(
        '[data-testid="sidebar-filter-done"] .aw-status-dot',
      );
      const doneSessionDot = document.querySelector(
        '[data-testid="sidebar-session-sess-done-1"] .aw-status-dot',
      );
      if (!sidebar || !filters || pillEls.length !== 4 || !doneFilterDot || !doneSessionDot) {
        throw new Error(`missing filter layout metrics (pills=${pillEls.length})`);
      }
      const sbRect = sidebar.getBoundingClientRect();
      const tops = pillEls.map((el) => el.getBoundingClientRect().top);
      const maxTopDiff = Math.max(...tops) - Math.min(...tops);
      const maxRight = Math.max(...pillEls.map((el) => el.getBoundingClientRect().right));
      return {
        sidebarWidth: Math.round(sbRect.width),
        filtersScrollW: filters.scrollWidth,
        filtersClientW: filters.clientWidth,
        maxTopDiff,
        maxRight,
        sidebarRight: sbRect.right,
        doneFilterDotColor: getComputedStyle(doneFilterDot).backgroundColor,
        doneSessionDotColor: getComputedStyle(doneSessionDot).backgroundColor,
      };
    });
    expect(filterOverflowMetrics.sidebarWidth).toBe(276);
    expect(filterOverflowMetrics.filtersScrollW).toBeLessThanOrEqual(
      filterOverflowMetrics.filtersClientW,
    );
    expect(filterOverflowMetrics.maxTopDiff).toBeLessThanOrEqual(2);
    expect(filterOverflowMetrics.maxRight).toBeLessThanOrEqual(
      filterOverflowMetrics.sidebarRight,
    );
    expect(filterOverflowMetrics.doneSessionDotColor).toBe(
      filterOverflowMetrics.doneFilterDotColor,
    );

    // 4 胶囊状态筛选与 Activity Bar 归档箱切换
    await page.getByTestId("sidebar-filter-blocked").click();
    await expect(page.getByTestId("sidebar-session-sess-alpha")).toBeVisible();
    await expect(page.getByTestId("sidebar-session-sess-run-1")).toHaveCount(0);
    await page.getByTestId("activity-bar-mode-archived").click();
    await expect(page.getByTestId("sidebar-archived-header")).toBeVisible();
    await expect(page.getByTestId("sidebar-status-filters")).toHaveCount(0);
    await expect(page.getByTestId("sidebar-session-sess-archived")).toBeVisible();
    await page.getByTestId("activity-bar-mode-hierarchy").click();
    await page.getByTestId("sidebar-filter-all").click();

    // 一键折叠/展开全部目录
    await page.getByTestId("sidebar-toggle-collapse-all").click();
    await expect(page.getByTestId("sidebar-session-sess-alpha")).toHaveCount(0);
    await page.getByTestId("sidebar-toggle-collapse-all").click();
    await expect(page.getByTestId("sidebar-session-sess-alpha")).toBeVisible();

    // 断连节点一键发送重连探针
    await page.getByTestId("sidebar-probe-node-remote-offline").click();
    await expect
      .poll(async () => page.evaluate(() => window.__aurigaSidebarPreview?.getProbedNodeIds() ?? []))
      .toContain("remote-offline");

    // 主树保持极简：目录底部无常驻「加载外部历史会话」按钮
    await expect(page.locator('[data-testid^="dir-load-external-"]')).toHaveCount(0);

    // #400 & #398: 底栏沉底贴合左栏底边，重构为整行无边框 Ghost 设置按钮并移除常驻摘要（仅异常时按需告警）
    await expect(page.getByTestId("sidebar-footer-node")).toHaveCount(0);
    await expect(page.getByTestId("sidebar-footer-drivers")).toHaveCount(0);
    await expect(page.getByTestId("sidebar-footer-alert")).toContainText("1 节点断连");

    const footerMetrics = await page.evaluate(() => {
      const sidebar = document.querySelector('[data-testid="aw-left-sidebar"]');
      const footer = document.querySelector('[data-testid="sidebar-footer"]');
      const btn = document.querySelector('[data-testid="sidebar-open-settings"]');
      if (!sidebar || !footer || !btn) {
        throw new Error("missing footer elements");
      }
      const sbRect = sidebar.getBoundingClientRect();
      const ftRect = footer.getBoundingClientRect();
      const btnRect = btn.getBoundingClientRect();
      const btnStyle = getComputedStyle(btn);
      return {
        bottomDiff: Math.abs(ftRect.bottom - sbRect.bottom),
        btnBorderTop: btnStyle.borderTopWidth,
        btnWidthDiff: Math.abs(ftRect.width - btnRect.width),
      };
    });
    expect(footerMetrics.bottomDiff).toBeLessThanOrEqual(2);
    expect(footerMetrics.btnBorderTop).toBe("0px");
    expect(footerMetrics.btnWidthDiff).toBeLessThanOrEqual(20);

    // 节点全部恢复在线后，右侧异常告警消失保持留白
    await page.evaluate(() => {
      window.__aurigaSidebarPreview?.setNodeOnline("remote-offline", true);
    });
    await expect(page.getByTestId("sidebar-footer-alert")).toHaveCount(0);

    // 整行 Ghost 按钮左右两端任意热区均可点击打开设置中心
    const settingsBtnBox = await page.getByTestId("sidebar-open-settings").boundingBox();
    expect(settingsBtnBox).not.toBeNull();
    await page.mouse.click(
      settingsBtnBox!.x + 20,
      settingsBtnBox!.y + settingsBtnBox!.height / 2,
    );
    await page.mouse.click(
      settingsBtnBox!.x + settingsBtnBox!.width - 20,
      settingsBtnBox!.y + settingsBtnBox!.height / 2,
    );
    await expect
      .poll(async () => page.evaluate(() => window.__aurigaSidebarPreview?.getSettingsOpenCount() ?? 0))
      .toBe(2);

    await assertZeroOverflow(page);
    guards.assertZeroErrors();
  });

  test("WKBN-029: 零自动扫描、单驱动懒加载与乱序防护、Pi 降级、零落库预览与双路径接管", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?sidebar-preview=1");

    const countExternalListCalls = () =>
      page.evaluate(
        () =>
          (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
            (c) => c.action === "external_sessions_list",
          ).length,
      );

    // 首屏加载与切换节点范围/状态筛选时，external_sessions_list 调用次数严格为 0
    expect(await countExternalListCalls()).toBe(0);
    await page.getByTestId("sidebar-node-scope-trigger").click();
    await page.getByRole("option", { name: /离线构建机/ }).click();
    await page.getByTestId("sidebar-node-scope-trigger").click();
    await page.getByRole("option", { name: /全部环境/ }).click();
    await page.getByTestId("sidebar-filter-blocked").click();
    await page.getByTestId("sidebar-filter-all").click();
    expect(await countExternalListCalls()).toBe(0);

    // 目录底部不渲染常驻「加载外部历史会话」按钮
    await expect(page.locator('[data-testid^="dir-load-external-"]')).toHaveCount(0);

    // 离线节点目录菜单中的「浏览 / 导入外部会话…」为禁用态且点击不触发请求
    const offlineDirKey = "remote-offline::/srv/builds/Auriga";
    await page.getByTestId(`sidebar-dir-menu-${offlineDirKey}`).click();
    await expect(page.getByTestId("directory-context-menu")).toBeVisible();
    await expect(page.getByTestId("dir-context-menu-browse-external")).toBeDisabled();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("directory-context-menu")).toHaveCount(0);
    expect(await countExternalListCalls()).toBe(0);

    // 支持目录行右键打开菜单并由 Escape 单层关闭
    const dirKey = "auriga-preview::D:/Workspace/Auriga";
    await page.getByTestId(`sidebar-dir-toggle-${dirKey}`).click({ button: "right" });
    await expect(page.getByTestId("directory-context-menu")).toBeVisible();
    await expect(page.getByTestId("dir-context-menu-browse-external")).toBeEnabled();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("directory-context-menu")).toHaveCount(0);
    expect(await countExternalListCalls()).toBe(0);

    // 通过目录右侧「更多（...）」菜单打开外部历史会话受控弹窗 -> 单驱动单次查询
    await page.getByTestId(`sidebar-dir-menu-${dirKey}`).click();
    await expect(page.getByTestId("directory-context-menu")).toBeVisible();
    await page.getByTestId("dir-context-menu-browse-external").click();
    await expect(page.getByTestId("modal-external-sessions")).toBeVisible();
    await expect(page.getByTestId("modal-external-sessions")).not.toContainText("单驱动查询");
    await expect(page.locator("select")).toHaveCount(0);
    const modalBackdrop = await page.evaluate(() => {
      const overlay = document.querySelector(".aw-modal-overlay");
      return overlay ? getComputedStyle(overlay).backdropFilter : "missing";
    });
    expect(modalBackdrop).toBe("none");
    await expect(page.getByTestId("dir-external-item-ext-nat-xss")).toBeVisible();
    expect(await countExternalListCalls()).toBe(1);

    // 游标加载更多
    await page.getByTestId(`dir-external-more-${dirKey}`).click();
    await expect(page.getByTestId("dir-external-item-ext-nat-page2")).toBeVisible();

    // 快切驱动模拟前序慢响应晚归（requestToken 乱序防护）
    await page.evaluate(() => window.__aurigaSidebarPreview?.setExternalListDelayMs(180));
    await page.getByTestId(`dir-external-driver-${dirKey}-agy`).click();
    await page.evaluate(() => window.__aurigaSidebarPreview?.setExternalListDelayMs(0));
    await page.getByTestId(`dir-external-driver-${dirKey}-pi`).click();

    // Pi 返回 capability_unsupported 友好降级提示，且不被延迟的 agy 响应覆盖
    await expect(page.getByTestId(`dir-external-unsupported-${dirKey}`)).toBeVisible();
    await page.waitForTimeout(240);
    await expect(page.getByTestId(`dir-external-unsupported-${dirKey}`)).toBeVisible();

    // 切回 Codex：点击预览条目后弹窗自动关闭，验证零落库、零 XSS 执行
    await page.getByTestId(`dir-external-driver-${dirKey}-codex`).click();
    await expect(page.getByTestId("dir-external-item-ext-nat-xss")).toBeVisible();
    const sessionsBeforePreview = await page.evaluate(
      () => window.__aurigaSidebarPreview?.getStoreSnapshot().sessionIds.length ?? 0,
    );

    await page.getByTestId("dir-external-item-ext-nat-xss").click();
    await expect(page.getByTestId("modal-external-sessions")).toHaveCount(0);
    await expect(page.getByTestId("external-preview-thread-card")).toBeVisible();
    expect(await page.evaluate(() => (window as unknown as { __aurigaXss?: unknown }).__aurigaXss)).toBeUndefined();
    expect(
      await page.evaluate(
        () => window.__aurigaSidebarPreview?.getStoreSnapshot().sessionIds.length ?? 0,
      ),
    ).toBe(sessionsBeforePreview);

    // 验证外部只读预览卡片自身 Fork 被锁定，但左栏常规会话右键菜单仍可直接发起 Fork 并退出预览
    await page.getByTestId("external-preview-fork-locked-btn").click();
    await expect(page.getByTestId("modal-fork-session")).toHaveCount(0);

    await page.getByTestId("sidebar-session-menu-sess-alpha").click();
    await expect(page.getByTestId("context-menu-fork")).toBeEnabled();
    await page.getByTestId("context-menu-fork").click();
    await expect(page.getByTestId("modal-fork-session")).toBeVisible();
    await expect(page.getByTestId("fork-external-locked-alert")).toHaveCount(0);
    await expect(page.getByTestId("external-preview-thread-card")).toHaveCount(0);
    await page.getByTestId("fork-cancel-btn").click();

    // 重新从目录菜单打开弹窗进入外部只读预览以继续验证双路径接管
    await page.getByTestId(`sidebar-dir-menu-${dirKey}`).click();
    await page.getByTestId("dir-context-menu-browse-external").click();
    await expect(page.getByTestId("dir-external-item-ext-nat-xss")).toBeVisible();
    await page.getByTestId("dir-external-item-ext-nat-xss").click();
    await expect(page.getByTestId("modal-external-sessions")).toHaveCount(0);
    await expect(page.getByTestId("external-preview-thread-card")).toBeVisible();

    // 路径 1：登记并接管（external_session_prompt 传 text: null）
    await page.getByTestId("external-adopt-only-btn").click();
    await expect(page.getByTestId("external-preview-thread-card")).toHaveCount(0);
    await expect
      .poll(async () =>
        page.evaluate(() => {
          const calls = (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
            (c) => c.action === "external_session_prompt",
          );
          const last = calls[calls.length - 1]?.payload as
            | { text?: string | null }
            | undefined;
          if (!last) {
            return "NO_CALL";
          }
          return last.text === undefined ? "UNDEFINED" : last.text;
        }),
      )
      .toBeNull();

    // 路径 2：重新打开弹窗加载第 2 页含 truncated: true 条目并直接发消息接管
    await page.getByTestId(`sidebar-dir-menu-${dirKey}`).click();
    await page.getByTestId("dir-context-menu-browse-external").click();
    await expect(page.getByTestId(`dir-external-more-${dirKey}`)).toBeVisible();
    await page.getByTestId(`dir-external-more-${dirKey}`).click();
    await expect(page.getByTestId("dir-external-item-ext-nat-page2")).toBeVisible();
    await page.getByTestId("dir-external-item-ext-nat-page2").click();
    await expect(page.getByTestId("modal-external-sessions")).toHaveCount(0);
    await expect(page.getByTestId("external-preview-truncated")).toBeVisible();
    await page.getByTestId("external-adopt-prompt-input").fill("继续处理第二页外部会话");
    await page.getByTestId("external-adopt-send-btn").click();
    await expect(page.getByTestId("external-preview-thread-card")).toHaveCount(0);
    await expect
      .poll(async () =>
        page.evaluate(() => {
          const calls = (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
            (c) => c.action === "external_session_prompt",
          );
          const last = calls[calls.length - 1]?.payload as { text?: string | null } | undefined;
          return last?.text ?? null;
        }),
      )
      .toBe("继续处理第二页外部会话");

    // 390×600 窄视口下展开左栏抽屉 -> 打开目录菜单 -> 打开外部会话弹窗 -> Escape 逐层关闭保留抽屉与零溢出
    await page.setViewportSize({ width: 390, height: 600 });
    await page.getByTestId("aw-toggle-sidebar-btn").click();
    await expect(page.getByTestId("workbench-sidebar")).toBeVisible();
    await page.getByTestId(`sidebar-dir-menu-${dirKey}`).click();
    await expect(page.getByTestId("directory-context-menu")).toBeVisible();
    await page.getByTestId("dir-context-menu-browse-external").click();
    await expect(page.getByTestId("modal-external-sessions")).toBeVisible();
    await assertZeroOverflow(page);
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("modal-external-sessions")).toHaveCount(0);
    await expect(page.getByTestId("workbench-sidebar")).toBeVisible();
    await assertZeroOverflow(page);

    guards.assertZeroErrors();
  });

  test("WKBN-030: 上下文菜单、四类受控弹窗、Fork 降级护栏、默认不清理 Worktree 与 390×600 零溢出", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?sidebar-preview=1");

    // 0. 右键 contextmenu 触发上下文菜单并验证 Escape 单层关闭
    await page.getByTestId("sidebar-session-sess-done-1").click({ button: "right" });
    await expect(page.getByTestId("session-context-menu")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("session-context-menu")).toHaveCount(0);

    // 1. 三点菜单打开重命名弹窗：先验证自定义重命名，再验证空白提交恢复默认名（title: null）
    await page.getByTestId("sidebar-session-menu-sess-done-1").click();
    await expect(page.getByTestId("session-context-menu")).toBeVisible();
    await page.getByTestId("context-menu-rename").click();
    await expect(page.getByTestId("modal-rename-session")).toBeVisible();
    await page.getByTestId("rename-session-input").fill("Gamma 重命名后标题");
    await page.getByTestId("rename-session-submit").click();
    await expect(page.getByTestId("modal-rename-session")).toHaveCount(0);
    await expect(page.getByTestId("sidebar-session-sess-done-1")).toContainText(
      "Gamma 重命名后标题",
    );
    await expect
      .poll(async () =>
        page.evaluate(() => {
          const calls = (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
            (c) => c.action === "session_rename",
          );
          return calls[calls.length - 1]?.payload ?? null;
        }),
      )
      .toEqual({ sessionId: "sess-done-1", title: "Gamma 重命名后标题" });

    // 空白提交恢复默认展示名（title: null）
    await page.getByTestId("sidebar-session-menu-sess-done-1").click();
    await page.getByTestId("context-menu-rename").click();
    await page.getByTestId("rename-session-input").fill("   ");
    await page.getByTestId("rename-session-submit").click();
    await expect(page.getByTestId("modal-rename-session")).toHaveCount(0);
    await expect
      .poll(async () =>
        page.evaluate(() => {
          const calls = (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
            (c) => c.action === "session_rename",
          );
          return calls[calls.length - 1]?.payload ?? null;
        }),
      )
      .toEqual({ sessionId: "sess-done-1", title: null });

    // 2. 新建会话弹窗：测试离线节点强拦截 + 前往环境设置回调 + 弹窗内下拉 Escape 放行 + 预设切换与后台广播不重置表单
    await page.getByTestId("sidebar-header-new-session").click();
    await expect(page.getByTestId("modal-new-session")).toBeVisible();
    await page.getByTestId("new-session-node-remote-offline").click();
    await expect(page.getByTestId("new-session-offline-alert")).toBeVisible();
    await expect(page.getByTestId("new-session-submit")).toBeDisabled();
    await page.getByTestId("new-session-open-env-settings").click();
    await expect(page.getByTestId("modal-new-session")).toHaveCount(0);
    await expect
      .poll(async () =>
        page.evaluate(() => window.__aurigaSidebarPreview?.getEnvSettingsTargetNodeId()),
      )
      .toBe("remote-offline");

    // 重新打开新建弹窗：确认无冗余工作区预设芯片区、直接输入路径验证后台刷新不重置表单并提交
    await page.getByTestId("sidebar-header-new-session").click();
    await expect(page.locator('[data-testid^="new-session-preset-"]')).toHaveCount(0);
    await expect(page.getByTestId("modal-new-session")).toContainText(
      "支持浏览宿主机目录或手动输入（支持 ~/）",
    );
    await expect(page.getByTestId("modal-new-session")).not.toContainText("或选择预设");
    await page.getByTestId("new-session-worktree-switch").click();
    await page.getByTestId("new-session-base-branch-trigger").click();
    await expect(page.getByTestId("new-session-base-branch-content")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("new-session-base-branch-content")).toHaveCount(0);
    await expect(page.getByTestId("modal-new-session")).toBeVisible();

    await page.getByTestId("new-session-title-input").fill("新建 Worktree 会话");
    await page.getByTestId("new-session-dir-input").fill("D:/Sandbox/Auriga");
    await expect(page.getByTestId("new-session-dir-input")).toHaveValue("D:/Sandbox/Auriga");

    // 触发后台 sessions_summary 广播，验证用户输入与 Worktree 开关不被静默重置（F03-R1-02）
    await page.evaluate(() =>
      window.__aurigaSidebarPreview?.triggerBackgroundSessionsRefresh(),
    );
    await expect(page.getByTestId("new-session-title-input")).toHaveValue("新建 Worktree 会话");
    await expect(page.getByTestId("new-session-dir-input")).toHaveValue("D:/Sandbox/Auriga");
    await expect(page.getByTestId("new-session-worktree-input")).toBeChecked();

    await page.getByTestId("new-session-dir-input").fill("D:/Workspace/Auriga");
    await page.getByTestId("new-session-submit").click();
    await expect(page.getByTestId("modal-new-session")).toHaveCount(0);

    // 验证从侧栏目录行 + 打开弹窗时自动预填该目录，且同样不渲染工作区预设芯片
    await page.getByTestId("sidebar-dir-new-auriga-preview::D:/Sandbox/Auriga").click();
    await expect(page.getByTestId("modal-new-session")).toBeVisible();
    await expect(page.getByTestId("new-session-dir-input")).toHaveValue("D:/Sandbox/Auriga");
    await expect(page.locator('[data-testid^="new-session-preset-"]')).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("modal-new-session")).toHaveCount(0);

    // 3. Fork 弹窗：非法与重名拦截 -> 同驱动原生 session_fork -> 异构驱动降级 session_create
    await page.getByTestId("sidebar-session-menu-sess-alpha").click();
    await page.getByTestId("context-menu-fork").click();
    await expect(page.getByTestId("modal-fork-session")).toBeVisible();
    await expect(page.getByTestId("fork-mode-badge")).toContainText("原生分叉");

    // 非法 Git 引用字符拦截
    await page.getByTestId("fork-branch-input").fill("bad..branch");
    await expect(page.getByTestId("fork-branch-error")).toBeVisible();
    await expect(page.getByTestId("fork-submit-btn")).toBeDisabled();

    // 重名分支拦截
    await page.getByTestId("fork-branch-input").fill("feat/sidebar-tree");
    await expect(page.getByTestId("fork-branch-error")).toBeVisible();
    await expect(page.getByTestId("fork-submit-btn")).toBeDisabled();
    await page.getByTestId("fork-reset-branch-btn").click();
    await expect(page.getByTestId("fork-submit-btn")).toBeEnabled();
    await page.getByTestId("fork-submit-btn").click();
    await expect(page.getByTestId("modal-fork-session")).toHaveCount(0);
    await expect
      .poll(async () =>
        page.evaluate(() => {
          const calls = (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
            (c) => c.action === "session_fork",
          );
          return calls[calls.length - 1]?.payload ?? null;
        }),
      )
      .toMatchObject({
        sessionId: "sess-alpha",
        useWorktree: true,
        baseBranch: "feat/sidebar-tree",
      });

    // 再次打开 Fork 弹窗切换异构驱动 agy，并验证后台刷新不重置驱动选择后提交 session_create
    await page.getByTestId("sidebar-session-menu-sess-alpha").click();
    await page.getByTestId("context-menu-fork").click();
    await page.getByTestId("fork-harness-agy").click();
    await expect(page.getByTestId("fork-mode-badge")).toContainText("独立 Worktree 全新会话");
    await page.evaluate(() =>
      window.__aurigaSidebarPreview?.triggerBackgroundSessionsRefresh(),
    );
    await expect(page.getByTestId("fork-mode-badge")).toContainText("独立 Worktree 全新会话");
    await page.getByTestId("fork-submit-btn").click();
    await expect(page.getByTestId("modal-fork-session")).toHaveCount(0);
    await expect
      .poll(async () =>
        page.evaluate(() => {
          const calls = (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
            (c) => c.action === "session_create",
          );
          return calls[calls.length - 1]?.payload ?? null;
        }),
      )
      .toMatchObject({
        workspacePath: "D:/Workspace/Auriga",
        harnessId: "agy",
        useWorktree: true,
      });

    // 4. 归档与彻底删除确认弹窗：每次打开 cleanupWorktree 强制默认不勾选（false）
    await page.getByTestId("sidebar-session-menu-sess-alpha").click();
    await page.getByTestId("context-menu-archive").click();
    await expect(page.getByTestId("modal-archive-delete-session")).toBeVisible();
    await expect(page.getByTestId("archive-cleanup-worktree-input")).not.toBeChecked();
    await page.getByTestId("archive-delete-confirm-btn").click();
    await expect(page.getByTestId("modal-archive-delete-session")).toHaveCount(0);
    await expect
      .poll(async () =>
        page.evaluate(() => {
          const calls = (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
            (c) => c.action === "session_archive",
          );
          const last = calls[calls.length - 1]?.payload as
            | { cleanupWorktree?: boolean; archived?: boolean }
            | undefined;
          return last?.cleanupWorktree ?? null;
        }),
      )
      .toBe(false);

    // 切到 Activity Bar 归档箱并取消归档，切回层级树再打开彻底删除弹窗：验证初始未勾选，然后显式勾选清理提交
    await page.getByTestId("activity-bar-mode-archived").click();
    await page.getByTestId("sidebar-session-menu-sess-alpha").click();
    await page.getByTestId("context-menu-unarchive").click();
    await page.getByTestId("activity-bar-mode-hierarchy").click();
    await page.getByTestId("sidebar-filter-all").click();

    await page.getByTestId("sidebar-session-menu-sess-alpha").click();
    await page.getByTestId("context-menu-delete-hard").click();
    await expect(page.getByTestId("archive-cleanup-worktree-input")).not.toBeChecked();
    await page.getByTestId("archive-cleanup-worktree-checkbox").click();
    await expect(page.getByTestId("archive-cleanup-worktree-input")).toBeChecked();
    await page.getByTestId("archive-delete-confirm-btn").click();
    await expect(page.getByTestId("modal-archive-delete-session")).toHaveCount(0);
    await expect(page.getByTestId("sidebar-session-sess-alpha")).toHaveCount(0);
    await expect
      .poll(async () =>
        page.evaluate(() => {
          const calls = (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
            (c) => c.action === "session_delete_hard",
          );
          const last = calls[calls.length - 1]?.payload as
            | { cleanupWorktree?: boolean }
            | undefined;
          return last?.cleanupWorktree ?? null;
        }),
      )
      .toBe(true);

    // 5. 390×600 窄视口全覆盖：
    //    5a. 抽屉内验证无重复漏斗按钮、外置 Activity Bar 收起而抽屉内模式切换可见且单行状态筛选零溢出
    await page.setViewportSize({ width: 390, height: 600 });
    await page.getByTestId("aw-toggle-sidebar-btn").click();
    await expect(page.getByTestId("workbench-sidebar")).toBeVisible();
    await expect(page.getByTestId("sidebar-toggle-search")).toHaveCount(0);
    await expect(page.getByTestId("aw-activity-bar-slot")).toHaveCount(0);
    await expect(page.getByTestId("sidebar-inline-mode-switcher")).toBeVisible();
    await expect(page.getByTestId("sidebar-filter-all")).toBeVisible();
    await assertZeroOverflow(page);

    //    5b. 窄视口抽屉内上下文菜单零溢出
    await page.getByTestId("sidebar-session-menu-sess-sandbox-1").click();
    await expect(page.getByTestId("session-context-menu")).toBeVisible();
    await assertZeroOverflow(page);

    //    5c. 窄视口下依次打开 Rename / Fork / Archive / New 弹窗并注入超长不可换行文本验证零溢出
    const longToken = "UNBREAKABLE_SEGMENT_".repeat(5);

    // Rename 弹窗
    await page.getByTestId("context-menu-rename").click();
    await expect(page.getByTestId("modal-rename-session")).toBeVisible();
    await page.getByTestId("rename-session-input").fill(longToken);
    await assertZeroOverflow(page);
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("modal-rename-session")).toHaveCount(0);

    // Fork 弹窗（超长分支名）
    await page.getByTestId("sidebar-session-menu-sess-sandbox-1").click();
    await page.getByTestId("context-menu-fork").click();
    await expect(page.getByTestId("modal-fork-session")).toBeVisible();
    await page.getByTestId("fork-branch-input").fill(`fork/${longToken}`);
    await assertZeroOverflow(page);
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("modal-fork-session")).toHaveCount(0);

    // Archive 弹窗
    await page.getByTestId("sidebar-session-menu-sess-sandbox-1").click();
    await page.getByTestId("context-menu-archive").click();
    await expect(page.getByTestId("modal-archive-delete-session")).toBeVisible();
    await assertZeroOverflow(page);
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("modal-archive-delete-session")).toHaveCount(0);

    // New 弹窗（超长路径 + 无模糊遮罩）
    await page.getByTestId("sidebar-header-new-session").click();
    await expect(page.getByTestId("modal-new-session")).toBeVisible();
    await page.getByTestId("new-session-dir-input").fill(`/srv/${longToken}`);
    const modalBackdropFilter = await page.evaluate(() => {
      const overlay = document.querySelector(".aw-modal-overlay");
      return overlay ? getComputedStyle(overlay).backdropFilter : "missing";
    });
    expect(modalBackdropFilter).toBe("none");
    await assertZeroOverflow(page);

    await expect(page.locator("select")).toHaveCount(0);
    guards.assertZeroErrors();
  });

  test("Issue #395 / #402: NewSessionModal 过滤 remote_notifier 只读哨兵节点且清理工作区预设芯片区", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/?multinode=1");

    await expect(page.getByTestId("workbench-sidebar")).toBeVisible();

    // 1. 打开新建会话弹窗：验证只读哨兵节点 remote-notify-2 已被过滤，可写节点保留
    await page.getByTestId("sidebar-header-new-session").click();
    await expect(page.getByTestId("modal-new-session")).toBeVisible();
    await expect(page.getByTestId("new-session-node-auriga-preview")).toBeVisible();
    await expect(page.getByTestId("new-session-node-remote-gpu-1")).toBeVisible();
    await expect(page.getByTestId("new-session-node-remote-notify-2")).toHaveCount(0);

    // 2. 验证本机节点与远程在线节点下均不渲染冗余工作区预设芯片区，保留目录浏览能力
    await expect(page.locator('[data-testid^="new-session-preset-"]')).toHaveCount(0);
    await expect(page.getByTestId("modal-new-session")).toContainText(
      "支持浏览宿主机目录或手动输入（支持 ~/",
    );
    await expect(page.getByTestId("modal-new-session")).not.toContainText("或选择预设");

    await page.getByTestId("new-session-node-remote-gpu-1").click();
    await expect(page.locator('[data-testid^="new-session-preset-"]')).toHaveCount(0);
    await expect(page.getByTestId("new-session-browse-dir-btn")).toBeEnabled();
    await page.getByTestId("new-session-browse-dir-btn").click();
    await expect(page.getByTestId("modal-directory-browser")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("modal-directory-browser")).toHaveCount(0);

    await page.keyboard.press("Escape");
    await expect(page.getByTestId("modal-new-session")).toHaveCount(0);

    // 3. 从左侧栏目录行 + 打开新建弹窗时仍自动预填对应项目目录且无预设芯片
    await page.getByTestId("sidebar-dir-new-auriga-preview::D:/Workspace/Auriga").click();
    await expect(page.getByTestId("modal-new-session")).toBeVisible();
    await expect(page.getByTestId("new-session-dir-input")).toHaveValue("D:/Workspace/Auriga");
    await expect(page.locator('[data-testid^="new-session-preset-"]')).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("modal-new-session")).toHaveCount(0);

    // 4. 全程未向 remote-notify-2 发出 session_create，且页面顶部无残留全局错误横幅
    const notifyCreateCalls = await page.evaluate(() =>
      (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
        (c) => c.action === "session_create" && c.nodeId === "remote-notify-2",
      ).length,
    );
    expect(notifyCreateCalls).toBe(0);
    await expect(page.getByTestId("workbench-banner")).toHaveCount(0);
    await expect(page.locator("select")).toHaveCount(0);

    await assertZeroOverflow(page);
    guards.assertZeroErrors();
  });

  test("Issue #455: Activity Bar 三视图切换、状态优先级分区、持久化偏好、窄视口模式切换与 #400 底栏沉底回归", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?sidebar-preview=1");

    // 1. 最左侧 Activity Bar 与待决策计数角标可见，默认处于 hierarchy 层级树模式
    await expect(page.getByTestId("aw-activity-bar-slot")).toBeVisible();
    await expect(page.getByTestId("sidebar-activity-bar")).toBeVisible();
    await expect(page.getByTestId("activity-bar-mode-hierarchy")).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    await expect(page.getByTestId("activity-bar-attention-badge")).toHaveText("1");
    await expect(page.getByTestId("sidebar-filter-archived")).toHaveCount(0);

    // 验证 #400 侧栏底栏在挂入 Activity Bar 后依然沉底贴合左栏下边缘
    const footerMetrics = await page.evaluate(() => {
      const sidebar = document.querySelector('[data-testid="aw-left-sidebar"]');
      const footer = document.querySelector('[data-testid="sidebar-footer"]');
      const activitySlot = document.querySelector('[data-testid="aw-activity-bar-slot"]');
      if (!sidebar || !footer || !activitySlot) {
        throw new Error("missing activity bar or footer");
      }
      const sbRect = sidebar.getBoundingClientRect();
      const ftRect = footer.getBoundingClientRect();
      const actRect = activitySlot.getBoundingClientRect();
      return {
        bottomDiff: Math.abs(ftRect.bottom - sbRect.bottom),
        activityWidth: Math.round(actRect.width),
        activityLeftOfSidebar: actRect.right <= sbRect.left + 1,
      };
    });
    expect(footerMetrics.bottomDiff).toBeLessThanOrEqual(2);
    expect(footerMetrics.activityWidth).toBe(42);
    expect(footerMetrics.activityLeftOfSidebar).toBe(true);

    // 2. 切换至模式 2 — 状态优先级视图（priority）
    await page.getByTestId("activity-bar-mode-priority").click();
    await expect(page.getByTestId("activity-bar-mode-priority")).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    await expect(page.getByTestId("sidebar-priority-list")).toBeVisible();

    const sectionIds = await page
      .locator('[data-testid^="sidebar-priority-section-"]')
      .evaluateAll((els) => els.map((el) => el.getAttribute("data-section")));
    expect(sectionIds).toEqual(["needs_attention", "running", "idle_done"]);

    // 优先级视图每条会话展示紧凑环境+消歧目录徽标，绝不渲染代码增删行数噪音
    await expect(page.getByTestId("sidebar-priority-env-sess-alpha")).toBeVisible();
    await expect(page.getByTestId("sidebar-priority-dir-sess-alpha")).toHaveText(
      "Workspace/Auriga",
    );
    await expect(page.getByTestId("sidebar-priority-dir-sess-sandbox-1")).toHaveText(
      "Sandbox/Auriga",
    );
    const priorityRowText = await page.getByTestId("sidebar-session-sess-alpha").innerText();
    expect(priorityRowText).not.toMatch(/\+\d+\s*\/?\s*-\d+/);

    // 折叠与展开空闲/已完成分区，并验证 4 项活跃状态筛选在 priority 模式下实时联动
    await page.getByTestId("sidebar-priority-toggle-idle_done").click();
    await expect(page.getByTestId("sidebar-session-sess-done-1")).toHaveCount(0);
    await page.getByTestId("sidebar-priority-toggle-idle_done").click();
    await expect(page.getByTestId("sidebar-session-sess-done-1")).toBeVisible();

    await page.getByTestId("sidebar-filter-running").click();
    const runningOnlySections = await page
      .locator('[data-testid^="sidebar-priority-section-"]')
      .evaluateAll((els) => els.map((el) => el.getAttribute("data-section")));
    expect(runningOnlySections).toEqual(["running"]);
    await page.getByTestId("sidebar-filter-all").click();

    // 3. 刷新后冷启动持久化保持 priority 偏好
    await page.reload();
    await expect(page.getByTestId("sidebar-priority-list")).toBeVisible();
    await expect(page.getByTestId("activity-bar-mode-priority")).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    // 4. 切换至模式 3 — 归档箱（archived），隐藏活跃筛选胶囊并支持右键取消归档恢复
    await page.getByTestId("activity-bar-mode-archived").click();
    await expect(page.getByTestId("sidebar-archived-header")).toBeVisible();
    await expect(page.getByTestId("sidebar-status-filters")).toHaveCount(0);
    await expect(page.getByTestId("sidebar-session-sess-archived")).toBeVisible();

    await page.getByTestId("sidebar-session-menu-sess-archived").click();
    await page.getByTestId("context-menu-unarchive").click();
    await expect
      .poll(() =>
        page.evaluate(() => {
          const calls = (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
            (c) => c.action === "session_archive",
          );
          const last = calls[calls.length - 1]?.payload as { archived?: boolean } | undefined;
          return last?.archived ?? null;
        }),
      )
      .toBe(false);

    // 停留在归档箱刷新后，冷启动自动恢复最近常用的 priority（绝不停留在低频归档箱）
    await page.reload();
    await expect(page.getByTestId("sidebar-priority-list")).toBeVisible();
    await expect(page.getByTestId("activity-bar-mode-priority")).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    // 5. 窄视口（390x600）下收起外置固定条、在左栏抽屉内切换模式并保证零水平溢出
    await page.setViewportSize({ width: 390, height: 600 });
    await page.getByTestId("aw-toggle-sidebar-btn").click();
    await expect(page.getByTestId("aw-activity-bar-slot")).toHaveCount(0);
    await expect(page.getByTestId("sidebar-inline-mode-switcher")).toBeVisible();
    await page.getByTestId("activity-bar-mode-hierarchy").click();
    await expect(page.getByTestId("sidebar-node-auriga-preview")).toBeVisible();
    await assertZeroOverflow(page);

    guards.assertZeroErrors();
  });

  test("WKBN-049: 外部会话弹窗非阻断能力标识显隐且未声明驱动仍可点击切换", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?sidebar-preview=1");

    const dirKey = "auriga-preview::D:/Workspace/Auriga";
    await expect(page.getByTestId(`sidebar-dir-menu-${dirKey}`)).toBeVisible();
    await page.getByTestId(`sidebar-dir-menu-${dirKey}`).click();
    await page.getByTestId("dir-context-menu-browse-external").click();
    await expect(page.getByTestId("modal-external-sessions")).toBeVisible();

    // 已声明 supportsExternalSessions=true 的 Codex 不展示未声明角标
    const codexPill = page.getByTestId(`dir-external-driver-${dirKey}-codex`);
    await expect(codexPill).toHaveAttribute("data-capability-supported", "true");
    await expect(
      page.getByTestId(`dir-external-driver-unsupported-${dirKey}-codex`),
    ).toHaveCount(0);

    // 未声明支持外部列表的 Pi 展示非阻断轻量标识，但按钮依然启用且可点击触发真实查询报错
    const piPill = page.getByTestId(`dir-external-driver-${dirKey}-pi`);
    await expect(piPill).toBeEnabled();
    await expect(piPill).toHaveAttribute("data-capability-supported", "false");
    await expect(
      page.getByTestId(`dir-external-driver-unsupported-${dirKey}-pi`),
    ).toContainText("未声明支持");

    await piPill.click();
    await expect(page.getByTestId(`dir-external-cap-hint-${dirKey}`)).toBeVisible();
    await expect(page.getByTestId(`dir-external-unsupported-${dirKey}`)).toBeVisible();

    // 切回已声明驱动恢复正常外部列表并隐藏未声明提示
    await codexPill.click();
    await expect(page.getByTestId(`dir-external-cap-hint-${dirKey}`)).toHaveCount(0);
    await expect(page.getByTestId("dir-external-item-ext-nat-xss")).toBeVisible();

    guards.assertZeroErrors();
  });
});
