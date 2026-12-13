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
    if (!shell) throw new Error("missing workbench-shell");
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

test.describe("F-01: 三主题设计令牌、三栏可拖拽壳层与 LIFO Escape 焦点栈双内核验证", () => {
  test("WKBN-019: 三主题切换、三平台安全区计算样式、受控单色 SVG 与无模糊遮罩红线", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?shell-preview=1");

    const shell = page.getByTestId("workbench-shell");
    await expect(shell).toBeVisible();
    await expect(page.locator("select")).toHaveCount(0);

    // 验证顶栏具有无边框拖拽属性
    await expect(page.getByTestId("aw-topbar")).toHaveAttribute("data-tauri-drag-region", "");

    // 验证三套主题切换后 html[data-theme] 与语义令牌计算值变化
    await expect(page.locator("html")).toHaveAttribute("data-theme", "obsidian");
    const obsidianTokens = await page.evaluate(() => {
      const st = getComputedStyle(document.documentElement);
      return {
        bgCanvas: st.getPropertyValue("--bg-canvas").trim(),
        accent: st.getPropertyValue("--accent").trim(),
      };
    });
    expect(obsidianTokens.bgCanvas).toBe("#151519");
    expect(obsidianTokens.accent).toBe("#7c6ef6");

    await page.getByTestId("preview-theme-slate").click();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "slate");
    const slateTokens = await page.evaluate(() => {
      const st = getComputedStyle(document.documentElement);
      return {
        bgCanvas: st.getPropertyValue("--bg-canvas").trim(),
        accent: st.getPropertyValue("--accent").trim(),
      };
    });
    expect(slateTokens.bgCanvas).toBe("#162038");
    expect(slateTokens.accent).toBe("#38bdf8");

    await page.getByTestId("preview-theme-daylight").click();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "daylight");
    const daylightTokens = await page.evaluate(() => {
      const st = getComputedStyle(document.documentElement);
      return {
        bgCanvas: st.getPropertyValue("--bg-canvas").trim(),
        accent: st.getPropertyValue("--accent").trim(),
      };
    });
    expect(daylightTokens.bgCanvas).toBe("#ffffff");
    expect(daylightTokens.accent).toBe("#5b4ee6");

    // 切换三平台（macOS / Windows / Linux）验证 --safe-* 变量、顶栏 padding 与快捷键提示
    const platformTrigger = page.getByTestId("platform-select-trigger");

    await platformTrigger.click();
    await page.getByRole("option", { name: "macOS" }).click();
    await expect(page.locator("html")).toHaveAttribute("data-platform", "tauri-macos");
    await expect(page.getByTestId("aw-cmd-kbd")).toHaveText("⌘K");
    await expect(page.getByTestId("aw-right-kbd")).toHaveText("⌘J");
    const macSafe = await page.evaluate(() => {
      const root = getComputedStyle(document.documentElement);
      const topbar = document.querySelector('[data-testid="aw-topbar"]');
      if (!topbar) throw new Error("missing aw-topbar");
      const topStyle = getComputedStyle(topbar);
      return {
        safeTop: root.getPropertyValue("--safe-top").trim(),
        safeLeft: root.getPropertyValue("--safe-left").trim(),
        safeRight: root.getPropertyValue("--safe-right").trim(),
        padTop: Number.parseFloat(topStyle.paddingTop),
        padLeft: Number.parseFloat(topStyle.paddingLeft),
      };
    });
    expect(macSafe.safeTop).toBe("28px");
    expect(macSafe.safeLeft).toBe("72px");
    expect(macSafe.safeRight).toBe("0px");
    expect(macSafe.padTop).toBeGreaterThanOrEqual(28);
    expect(macSafe.padLeft).toBeGreaterThanOrEqual(84);

    await platformTrigger.click();
    await page.getByRole("option", { name: "Windows" }).click();
    await expect(page.locator("html")).toHaveAttribute("data-platform", "tauri-windows");
    await expect(page.getByTestId("aw-cmd-kbd")).toHaveText("Ctrl+K");
    await expect(page.getByTestId("aw-right-kbd")).toHaveText("Ctrl+J");
    const winSafe = await page.evaluate(() => {
      const root = getComputedStyle(document.documentElement);
      const topbar = document.querySelector('[data-testid="aw-topbar"]');
      if (!topbar) throw new Error("missing aw-topbar");
      const topStyle = getComputedStyle(topbar);
      return {
        safeTop: root.getPropertyValue("--safe-top").trim(),
        safeLeft: root.getPropertyValue("--safe-left").trim(),
        safeRight: root.getPropertyValue("--safe-right").trim(),
        padRight: Number.parseFloat(topStyle.paddingRight),
      };
    });
    expect(winSafe.safeTop).toBe("0px");
    expect(winSafe.safeLeft).toBe("0px");
    expect(winSafe.safeRight).toBe("138px");
    expect(winSafe.padRight).toBeGreaterThanOrEqual(150);

    await platformTrigger.click();
    await page.getByRole("option", { name: "Linux" }).click();
    await expect(page.locator("html")).toHaveAttribute("data-platform", "tauri-linux");
    await expect(page.getByTestId("aw-cmd-kbd")).toHaveText("Ctrl+K");
    await expect(page.getByTestId("aw-right-kbd")).toHaveText("Ctrl+J");
    const linuxSafe = await page.evaluate(() => {
      const root = getComputedStyle(document.documentElement);
      const topbar = document.querySelector('[data-testid="aw-topbar"]');
      if (!topbar) throw new Error("missing aw-topbar");
      const topStyle = getComputedStyle(topbar);
      return {
        safeTop: root.getPropertyValue("--safe-top").trim(),
        safeLeft: root.getPropertyValue("--safe-left").trim(),
        safeRight: root.getPropertyValue("--safe-right").trim(),
        padLeft: Number.parseFloat(topStyle.paddingLeft),
        padRight: Number.parseFloat(topStyle.paddingRight),
      };
    });
    expect(linuxSafe.safeTop).toBe("0px");
    expect(linuxSafe.safeLeft).toBe("0px");
    expect(linuxSafe.safeRight).toBe("0px");
    expect(linuxSafe.padLeft).toBeLessThan(24);
    expect(linuxSafe.padRight).toBeLessThan(24);

    // 验证受控单色 SVG 图标默认 aria-hidden="true"，而传入 label 时切换为 role="img" + aria-label
    await expect(page.getByTestId("driver-icon-codex")).toHaveAttribute("aria-hidden", "true");
    await expect(page.getByTestId("driver-icon-codex")).not.toHaveAttribute("role", "img");
    await expect(page.getByTestId("driver-icon-agy")).toHaveAttribute("aria-hidden", "true");
    await expect(page.getByTestId("driver-icon-pi")).toHaveAttribute("aria-hidden", "true");

    const labeledIcon = page.getByTestId("preview-labeled-icon");
    await expect(labeledIcon).toHaveAttribute("role", "img");
    await expect(labeledIcon).toHaveAttribute("aria-label", "状态标识");
    await expect(labeledIcon).not.toHaveAttribute("aria-hidden", "true");

    // 验证动态更改 Icon strokeWidth 时 SVG 与内部 <path> 继承响应变更
    await page.getByTestId("preview-bump-stroke-btn").click();
    const dynamicStroke = await page.evaluate(() => {
      const svg = document.querySelector('[data-testid="preview-dynamic-stroke-icon"]');
      if (!svg) throw new Error("missing dynamic stroke icon");
      const path = svg.querySelector("path");
      if (!path) throw new Error("missing child path");
      return {
        svgAttr: svg.getAttribute("stroke-width"),
        pathAttr: path.getAttribute("stroke-width"),
        pathComputed: getComputedStyle(path).strokeWidth,
      };
    });
    expect(dynamicStroke.svgAttr).toBe("3.2");
    expect(dynamicStroke.pathAttr).toBeNull();
    expect(dynamicStroke.pathComputed).toBe("3.2px");

    // 验证模态遮罩禁止 backdrop-filter blur（WebKitGTK 性能红线）
    await page.getByTestId("preview-open-stack-btn").click();
    const modalBackdropFilter = await page.evaluate(() => {
      const el = document.querySelector('[data-testid="preview-modal"]');
      if (!el) throw new Error("missing modal");
      const st = getComputedStyle(el);
      return {
        backdropFilter: st.backdropFilter || "none",
        backgroundColor: st.backgroundColor,
      };
    });
    expect(modalBackdropFilter.backdropFilter).toBe("none");
    expect(modalBackdropFilter.backgroundColor).not.toBe("rgba(0, 0, 0, 0)");

    guards.assertZeroErrors();
  });

  test("WKBN-020-A: 1280x800 三栏左右分隔条拖拽钳位、双击复位、LIFO Escape 焦点栈与 Kobalte 下拉放行", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?shell-preview=1");

    const leftSidebar = page.getByTestId("aw-left-sidebar");
    const rightPanel = page.getByTestId("aw-right-panel");
    const sashLeft = page.getByTestId("aw-sash-left");
    const sashRight = page.getByTestId("aw-sash-right");

    await expect(leftSidebar).toBeVisible();
    await expect(rightPanel).toBeVisible();

    // 验证宽屏三栏下 rightPanel 与 modals 均严格仅构造与挂载 1 次（无幽灵实例）
    const wideSlotMetrics = await page.evaluate(() => window.__aurigaShellPreviewMetrics?.());
    expect(wideSlotMetrics).toEqual({
      rightInitCount: 1,
      rightMountCount: 1,
      modalsInitCount: 1,
      modalsMountCount: 1,
    });

    const getWidths = async () =>
      page.evaluate(() => {
        const left = document.querySelector('[data-testid="aw-left-sidebar"]') as HTMLElement | null;
        const right = document.querySelector('[data-testid="aw-right-panel"]') as HTMLElement | null;
        return {
          left: left ? Math.round(left.getBoundingClientRect().width) : 0,
          right: right ? Math.round(right.getBoundingClientRect().width) : 0,
        };
      });

    expect(await getWidths()).toEqual({ left: 276, right: 288 });

    // 左栏向右拖拽超过最大值 -> 钳位至 360px
    const sashLeftBox = await sashLeft.boundingBox();
    if (!sashLeftBox) throw new Error("missing sash-left boundingBox");
    const lx = sashLeftBox.x + sashLeftBox.width / 2;
    const ly = sashLeftBox.y + sashLeftBox.height / 2;
    await page.mouse.move(lx, ly);
    await page.mouse.down();
    await page.mouse.move(lx + 220, ly);
    await page.mouse.up();
    expect((await getWidths()).left).toBe(360);

    // 左栏向左拖拽超过最小值 -> 钳位至 240px
    const sashLeftBox2 = await sashLeft.boundingBox();
    if (!sashLeftBox2) throw new Error("missing sash-left boundingBox after drag");
    const lx2 = sashLeftBox2.x + sashLeftBox2.width / 2;
    await page.mouse.move(lx2, ly);
    await page.mouse.down();
    await page.mouse.move(lx2 - 220, ly);
    await page.mouse.up();
    expect((await getWidths()).left).toBe(240);

    // 双击左分隔条复位 276px
    await sashLeft.dblclick();
    expect((await getWidths()).left).toBe(276);

    // 右栏向左拖拽 150px -> 288 + 150 = 438px（范围 240..=640）
    const sashRightBox = await sashRight.boundingBox();
    if (!sashRightBox) throw new Error("missing sash-right boundingBox");
    const rx = sashRightBox.x + sashRightBox.width / 2;
    const ry = sashRightBox.y + sashRightBox.height / 2;
    await page.mouse.move(rx, ry);
    await page.mouse.down();
    await page.mouse.move(rx - 150, ry);
    await page.mouse.up();
    expect((await getWidths()).right).toBe(438);

    // 双击右分隔条复位 288px
    await sashRight.dblclick();
    expect((await getWidths()).right).toBe(288);

    // 验证 LIFO Escape 焦点栈：floating_menu -> modal_substate -> modal -> inline_edit -> input blur
    await page.getByTestId("preview-open-stack-btn").click();
    await expect(page.getByTestId("preview-floating-menu")).toBeVisible();
    await expect(page.getByTestId("preview-modal-substate")).toBeVisible();
    await expect(page.getByTestId("preview-modal")).toBeVisible();
    await expect(page.getByTestId("preview-inline-edit")).toBeVisible();

    const focusInput = page.getByTestId("preview-focus-input");
    await focusInput.focus();

    await page.keyboard.press("Escape");
    await expect(page.getByTestId("preview-floating-menu")).toHaveCount(0);
    await expect(page.getByTestId("preview-modal-substate")).toBeVisible();

    await page.keyboard.press("Escape");
    await expect(page.getByTestId("preview-modal-substate")).toHaveCount(0);
    await expect(page.getByTestId("preview-modal")).toBeVisible();

    await page.keyboard.press("Escape");
    await expect(page.getByTestId("preview-modal")).toHaveCount(0);
    await expect(page.getByTestId("preview-inline-edit")).toBeVisible();

    await page.keyboard.press("Escape");
    await expect(page.getByTestId("preview-inline-edit")).toHaveCount(0);

    // 再次聚焦输入框后按 Escape：栈空时仅失焦，绝不误杀后台运行回合
    await focusInput.focus();
    await expect(focusInput).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(focusInput).not.toBeFocused();
    await expect(page.getByTestId("preview-running-badge")).toContainText("后台回合运行中");

    // 验证 ⌘K / Ctrl+K 触发回调并打开模态；再注册一条停用态（active: false）floating_menu 后，
    // 展开模态内 Kobalte 下拉仍能放行优先收起下拉，不误关底层 modal
    await page.getByTestId("preview-register-inactive-floating-btn").click();
    await page.keyboard.press("Control+k");
    await expect(page.getByTestId("preview-cmd-count")).toContainText("cmd=1");
    await expect(page.getByTestId("preview-modal")).toBeVisible();

    await page.getByTestId("preview-modal-select-trigger").click();
    await expect(page.getByTestId("preview-modal-select-content")).toBeVisible();
    // 第一次 Escape 仅关闭 Kobalte 下拉弹出层，底层模态保持打开
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("preview-modal-select-content")).toHaveCount(0);
    await expect(page.getByTestId("preview-modal")).toBeVisible();
    // 第二次 Escape 再关闭模态
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("preview-modal")).toHaveCount(0);

    // 注入超宽字符串后确认 1280x800 零溢出
    await page.getByTestId("preview-inject-wide-btn").click();
    await assertZeroOverflow(page);

    guards.assertZeroErrors();
  });

  test("WKBN-020-B: 窄视口断点自适应、捕获阶段防冒泡抢跑、外围守护与 RemoteNotifier 分流", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);

    // 1. 1000x800 下自动收起右栏，左栏保持固定展示，且 rightPanel 零幽灵实例化
    await page.setViewportSize({ width: 1000, height: 800 });
    await page.goto("/?shell-preview=1");
    await expect(page.getByTestId("aw-left-sidebar")).toBeVisible();
    await expect(page.getByTestId("aw-right-panel")).toHaveCount(0);
    const compactMetrics = await page.evaluate(() => window.__aurigaShellPreviewMetrics?.());
    expect(compactMetrics).toEqual({
      rightInitCount: 0,
      rightMountCount: 0,
      modalsInitCount: 1,
      modalsMountCount: 1,
    });

    // 2. 390x600 窄视口下左栏转为默认收起抽屉、右栏切换按钮隐藏，注入超宽内容仍零溢出
    await page.setViewportSize({ width: 390, height: 600 });
    await expect(page.getByTestId("aw-left-sidebar")).toHaveCount(0);
    await expect(page.getByTestId("aw-toggle-right-btn")).toHaveCount(0);
    await page.getByTestId("preview-inject-wide-btn").click();
    await assertZeroOverflow(page);

    // 展开抽屉并验证实色半透明遮罩（无 backdrop-filter）
    await page.getByTestId("aw-toggle-sidebar-btn").click();
    await expect(page.getByTestId("aw-left-sidebar")).toBeVisible();
    const drawerBackdropFilter = await page.evaluate(() => {
      const el = document.querySelector('[data-testid="aw-sidebar-backdrop"]');
      if (!el) throw new Error("missing sidebar backdrop");
      return getComputedStyle(el).backdropFilter || "none";
    });
    expect(drawerBackdropFilter).toBe("none");
    await assertZeroOverflow(page);

    // 抽屉打开时若在抽屉内部展开 Kobalte 下拉，按 Escape 优先关闭下拉而不误关抽屉
    await page.getByTestId("preview-sidebar-select-trigger").click();
    await expect(page.getByTestId("preview-sidebar-select-content")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("preview-sidebar-select-content")).toHaveCount(0);
    await expect(page.getByTestId("aw-left-sidebar")).toBeVisible();

    // 再次 Escape 收起窄视口左栏抽屉
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("aw-left-sidebar")).toHaveCount(0);

    // 3. 验证 RawInspectorDrawer 与 floating_menu 叠加时捕获阶段阻断冒泡抢跑
    await page.getByTestId("preview-open-inspector-with-menu-btn").click();
    await expect(page.getByTestId("raw-inspector-drawer")).toBeVisible();
    await expect(page.getByTestId("preview-floating-menu")).toBeVisible();

    // 首次 Escape 仅剥离 floating_menu，RawInspectorDrawer 保持可见（未冒泡抢跑）
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("preview-floating-menu")).toHaveCount(0);
    await expect(page.getByTestId("raw-inspector-drawer")).toBeVisible();

    // 再次 Escape 关闭 RawInspectorDrawer
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("raw-inspector-drawer")).toHaveCount(0);

    // 4. 验证 CloseGuard（取消 / 确认按钮）
    await page.getByTestId("preview-open-close-guard-btn").click();
    await expect(page.getByTestId("close-guard-confirm-dialog")).toBeVisible();
    await page.getByTestId("close-guard-confirm-dialog-cancel").click();
    await expect(page.getByTestId("close-guard-confirm-dialog")).toHaveCount(0);
    await expect(page.getByTestId("preview-close-guard-outcome")).toHaveText("cancelled");

    await page.getByTestId("preview-open-close-guard-btn").click();
    await page.getByTestId("close-guard-confirm-dialog-confirm").click();
    await expect(page.getByTestId("close-guard-confirm-dialog")).toHaveCount(0);
    await expect(page.getByTestId("preview-close-guard-outcome")).toHaveText("confirmed");

    // 5. 壳层默认无引导弹窗，且 CloseGuard 在 busy: true 时不可按 Escape 误关且屏蔽 Ctrl+K
    await expect(page.getByTestId("startup-mode-dialog")).toHaveCount(0);
    await expect(page.getByTestId("preview-open-startup-btn")).toHaveCount(0);
    await page.getByTestId("preview-open-close-guard-busy-btn").click();
    await expect(page.getByTestId("close-guard-confirm-dialog")).toBeVisible();
    await page.keyboard.press("Control+k");
    await expect(page.getByTestId("preview-cmd-count")).toContainText("cmd=0");
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("close-guard-confirm-dialog")).toBeVisible();

    // 6. RemoteNotifier 受限视图分流（即便传入 raw=1 也物理屏蔽 rawInspector，隐藏三栏与全部顶栏操作按钮且 rightPanel 零实例化）
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?shell-preview=1&scope=remote_notifier&raw=1");
    await expect(page.getByTestId("aw-remote-notifier-view")).toBeVisible();
    await expect(page.getByTestId("aw-workspace")).toHaveCount(0);
    await expect(page.getByTestId("aw-toggle-sidebar-btn")).toHaveCount(0);
    await expect(page.getByTestId("aw-open-cmd-btn")).toHaveCount(0);
    await expect(page.getByTestId("aw-toggle-right-btn")).toHaveCount(0);
    await expect(page.getByTestId("raw-inspector-drawer")).toHaveCount(0);
    const notifierMetrics = await page.evaluate(() => window.__aurigaShellPreviewMetrics?.());
    expect(notifierMetrics).toEqual({
      rightInitCount: 0,
      rightMountCount: 0,
      modalsInitCount: 1,
      modalsMountCount: 1,
    });
    await assertZeroOverflow(page);

    await expect(page.locator("select")).toHaveCount(0);
    guards.assertZeroErrors();
  });

  test("Issue #400: 1440x900 多节点工作台下左侧栏底栏固定沉底贴合左栏下边缘", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/?multinode=1");

    const leftSidebar = page.getByTestId("aw-left-sidebar");
    const sidebarFooter = page.getByTestId("sidebar-footer");
    await expect(leftSidebar).toBeVisible();
    await expect(sidebarFooter).toBeVisible();

    const leftBox = await leftSidebar.boundingBox();
    const footerBox = await sidebarFooter.boundingBox();
    expect(leftBox).not.toBeNull();
    expect(footerBox).not.toBeNull();
    expect(Math.abs(footerBox!.y + footerBox!.height - (leftBox!.y + leftBox!.height))).toBeLessThanOrEqual(
      2,
    );

    await assertZeroOverflow(page);
    guards.assertZeroErrors();
  });

  test("Issue #454: Windows 单顶栏自绘窗口三键、拖拽区穿透、受限视图与窄视口零溢出", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?shell-preview=1&winControls=1");

    await expect(page.locator("html")).toHaveAttribute("data-platform", "tauri-windows");
    await expect(page.getByTestId("aw-topbar")).toHaveAttribute("data-tauri-drag-region", "");
    await expect(page.locator(".aw-brand-group")).toHaveAttribute("data-tauri-drag-region", "deep");
    await expect(page.getByTestId("aw-window-controls")).toBeVisible();
    await expect(page.getByTestId("aw-window-controls")).toHaveAttribute(
      "data-tauri-drag-region",
      "false",
    );

    const winCtrlRects = await page.evaluate(() => {
      const box = document.querySelector('[data-testid="aw-window-controls"]')?.getBoundingClientRect();
      const topbar = document.querySelector('[data-testid="aw-topbar"]')?.getBoundingClientRect();
      if (!box || !topbar) throw new Error("missing window controls or topbar");
      return {
        width: Math.round(box.width),
        rightDiff: Math.abs(box.right - topbar.right),
      };
    });
    expect(winCtrlRects.width).toBe(138);
    expect(winCtrlRects.rightDiff).toBeLessThanOrEqual(1);

    await page.getByTestId("aw-win-minimize-btn").click();
    await expect(page.getByTestId("preview-win-ctrl-action")).toHaveText("minimize");

    await page.getByTestId("aw-win-maximize-btn").click();
    await expect(page.getByTestId("preview-win-ctrl-action")).toHaveText("maximize");
    await expect(page.getByTestId("aw-win-maximize-btn")).toHaveAttribute("aria-label", "还原窗口");

    await page.getByTestId("aw-win-maximize-btn").click();
    await expect(page.getByTestId("preview-win-ctrl-action")).toHaveText("restore");
    await expect(page.getByTestId("aw-win-maximize-btn")).toHaveAttribute("aria-label", "最大化窗口");

    await page.getByTestId("aw-win-close-btn").click();
    await expect(page.getByTestId("preview-win-ctrl-action")).toHaveText("close");

    // 窄视口（390x600）下窗口三键保持可见且不引发水平溢出
    await page.setViewportSize({ width: 390, height: 600 });
    await expect(page.getByTestId("aw-window-controls")).toBeVisible();
    await assertZeroOverflow(page);

    // RemoteNotifier 受限视图下窗口三键仍必须可见
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?shell-preview=1&winControls=1&scope=remote_notifier");
    await expect(page.getByTestId("aw-remote-notifier-view")).toBeVisible();
    await expect(page.getByTestId("aw-window-controls")).toBeVisible();
    await assertZeroOverflow(page);

    await expect(page.locator("select")).toHaveCount(0);
    guards.assertZeroErrors();
  });
});
