import { expect, test } from "@playwright/test";
import { openAgentSession } from "../support/agent-session";

for (const platform of ["windows", "macos", "linux"]) {
  test("VPRD-002 正式入口安全区与五区断点 " + platform, async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    const { button, errors } = await openAgentSession(page, "daylight", false, [], undefined, "tauri-" + platform);
    await expect(page.locator("html")).toHaveAttribute("data-platform", "tauri-" + platform);
    const safe = await page.evaluate(() => {
      const css = getComputedStyle(document.documentElement);
      return ["top", "right", "bottom", "left"].map(edge => parseFloat(css.getPropertyValue("--safe-" + edge)));
    });
    expect(safe).toEqual(platform === "windows" ? [0, 102, 0, 0] : platform === "macos" ? [28, 0, 0, 72] : [0, 0, 0, 0]);
    const checkCorner = async (selector: string) => {
      if (platform !== "windows") return;
      const header = await page.locator(selector).evaluate(el => ({
        height: el.getBoundingClientRect().height,
        background: getComputedStyle(el).backgroundColor,
        border: getComputedStyle(el).borderBottom,
      }));
      const corner = () => page.locator(".right-rail").evaluate(el => {
        const cap = getComputedStyle(el, "::after");
        return {
          height: parseFloat(cap.height),
          background: cap.backgroundColor,
          border: cap.borderBottom,
          divider: parseFloat(getComputedStyle(el, "::before").top),
        };
      });
      await expect.poll(corner).toEqual({ ...header, divider: header.height });
      const controls = page.getByRole("group", { name: "窗口控制" });
      const bounds = await controls.boundingBox();
      expect(bounds?.height).toBe(header.height);
      return { bounds, firstTool: await page.locator(".right-rail button").first().boundingBox() };
    };
    const collapsed = await checkCorner(".chat-header");
    await button("子代理").click();
    const expanded = await checkCorner(".stage-chrome");
    expect(expanded).toEqual(collapsed);
    const widths = () => page.locator(".workbench").evaluate(el =>
      [".rail", ".sidebar", ".stage", ".right-rail"].map(s => el.querySelector(s)?.getBoundingClientRect().width ?? 0));
    await expect.poll(widths).toEqual([48, 264, 340, 40]);
    const divider = page.getByRole("separator", { name: "调整会话栏" });
    const bounds = (await divider.boundingBox())!;
    await page.mouse.move(bounds.x + bounds.width / 2, bounds.y + 100);
    await page.mouse.down();
    await page.mouse.move(bounds.x + bounds.width / 2 + 16, bounds.y + 100);
    await page.mouse.up();
    await expect(divider).toHaveAttribute("aria-valuenow", "280");
    for (const width of [1140, 1139, 809, 808, 768, 767, 640, 639, 390, 1440]) {
      await page.setViewportSize({ width, height: 600 });
      await expect.poll(async () => {
        const [left, , , right] = await widths();
        return [left, right, await page.locator(".workbench").evaluate(el =>
          [el, document.documentElement].every(node => node.scrollWidth <= node.clientWidth && node.scrollHeight <= node.clientHeight))];
      }).toEqual([width < 768 ? 42 : 48, width < 640 ? 0 : width < 768 ? 36 : 40, true]);
    }
    await expect(divider).toHaveAttribute("aria-valuenow", "280");
    expect(errors).toEqual([]);
  });
}

test("VPRD-003 Windows 窗口控制三键与左轨三模式底栏顺序", async ({ page }) => {
  await page.addInitScript(() => {
    let maximized = false;
    const winCalls: string[] = [];
    const timer = setInterval(() => {
      const internals = (window as Window & {
        __TAURI_INTERNALS__?: {
          metadata?: object;
          invoke: (cmd: string, args: unknown) => Promise<unknown>;
        };
      }).__TAURI_INTERNALS__;
      if (!internals || internals.metadata) return;
      clearInterval(timer);
      internals.metadata = { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } };
      const rawInvoke = internals.invoke.bind(internals);
      internals.invoke = async (cmd: string, args: unknown) => {
        if (cmd.startsWith("plugin:window|")) {
          winCalls.push(cmd);
          if (cmd === "plugin:window|toggle_maximize") maximized = !maximized;
          if (cmd === "plugin:window|is_maximized") return maximized;
          return;
        }
        return rawInvoke(cmd, args);
      };
      Object.assign(window, { getWinCalls: () => winCalls });
    }, 1);
  });
  await page.setViewportSize({ width: 1280, height: 800 });
  const { button, errors } = await openAgentSession(page, "daylight", false, [], undefined, "tauri-windows");

  // 验证左轨上部三种模式（目录、会话、归档）、底部图标顺序与原型精确像素尺寸
  const rail = page.getByRole("navigation", { name: "主导航栏" });
  const railLabels = await rail.locator("button")
    .evaluateAll(buttons => buttons.map(btn => btn.getAttribute("aria-label")));
  expect(railLabels).toEqual(["目录", "会话", "归档", "切换主题 · daylight", "设置"]);

  const railSvgWidths = await rail.locator("svg")
    .evaluateAll(svgs => svgs.map(svg => Math.round(svg.getBoundingClientRect().width)));
  expect(railSvgWidths).toEqual([18, 17, 17, 16, 16, 16]);

  const leafHarnessWidth = await page.locator("aside .leaf-harness").first()
    .evaluate(el => Math.round(el.getBoundingClientRect().width));
  expect(leafHarnessWidth).toBe(13);

  await button("目录").hover();
  await expect(page.locator(".rail-tooltip")).toContainText("目录视图");

  // 验证对话顶栏双行拓扑、显示模式菜单及底部 30x30 圆形发送按钮
  await expect(button("工作区详情")).toContainText("本机 ·");
  await button("显示模式：标准").click();
  await page.getByRole("menuitemradio", { name: "精简" }).click();
  await expect(button("显示模式：精简")).toBeVisible();
  await button("显示模式：精简").click();
  await page.getByRole("menuitemradio", { name: "标准" }).click();
  const actionBox = await page.locator(".dock .main").boundingBox();
  expect(Math.round(actionBox?.width ?? 0)).toBe(30);
  expect(Math.round(actionBox?.height ?? 0)).toBe(30);

  // 验证 Windows 无边框窗口右上角 102px 控制栏与三键 IPC 行为
  const controls = page.getByRole("group", { name: "窗口控制" });
  await expect(controls).toBeVisible();
  expect((await controls.boundingBox())?.width).toBe(102);
  await button("最小化窗口").click();
  await button("最大化窗口").click();
  await expect(button("还原窗口")).toBeVisible();
  await button("还原窗口").click();
  await expect(button("最大化窗口")).toBeVisible();
  await button("关闭窗口").click();
  const winCalls = await page.evaluate(() => (window as Window & { getWinCalls?: () => string[] }).getWinCalls?.() ?? []);
  expect(winCalls).toContain("plugin:window|minimize");
  expect(winCalls).toContain("plugin:window|toggle_maximize");
  expect(winCalls).toContain("plugin:window|close");
  expect(winCalls).not.toContain("plugin:window|destroy");
  expect(errors).toEqual([]);
});

test("视觉与交互基线回归：遮罩层级、Windows 窄屏安全区、自绘复选框与平台快捷键", async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 700 });
  const { button, errors } = await openAgentSession(page, "daylight", false, [], undefined, "tauri-windows");

  // ISS-017: 无论内核 UA，tauri-windows 侧栏命令中心按钮统一显示 Ctrl+K
  await expect(page.locator(".search-kbd")).toHaveText("Ctrl+K");

  // ISS-013: Windows <1140px 下右轨顶栏盖帽高度与对话顶栏严格齐平
  await expect.poll(async () => page.evaluate(() => {
    const header = document.querySelector(".chat-header")?.getBoundingClientRect().height ?? 0;
    const cap = parseFloat(getComputedStyle(document.querySelector(".right-rail")!, "::after").height);
    return Math.abs(header - cap) <= 1;
  })).toBe(true);

  // ISS-011: 一级弹窗遮罩层 z-index 严格高于左轨，防止左轨穿透
  await button("设置").click();
  const dialog = page.getByRole("dialog", { name: "设置" });
  await expect(dialog).toBeVisible();
  const zOrder = await page.evaluate(() => ({
    backdrop: Number(getComputedStyle(document.querySelector(".backdrop")!).zIndex),
    rail: Number(getComputedStyle(document.querySelector(".rail")!).zIndex),
  }));
  expect(zOrder.backdrop).toBeGreaterThan(zOrder.rail);

  // ISS-012: Windows 390×600 窄屏设置弹窗顶部不与右上角窗口三键重叠（弹窗打开时背景进入 aria-hidden，按定位器核对几何）
  await page.setViewportSize({ width: 390, height: 600 });
  await expect.poll(async () => {
    const controls = await page.locator(".win-controls-dock").boundingBox();
    const modal = await dialog.boundingBox();
    return Boolean(controls && modal && modal.y >= controls.y + controls.height);
  }).toBe(true);
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);

  // ISS-003: 新建会话弹窗复选框保持 appearance: none 自绘一致
  await page.setViewportSize({ width: 1280, height: 800 });
  await button("新建会话").click();
  const checkboxAppearance = await page.locator('.modal input[type="checkbox"]').first()
    .evaluate(el => getComputedStyle(el).appearance);
  expect(checkboxAppearance).toBe("none");
  await page.keyboard.press("Escape");
  expect(errors).toEqual([]);
});

test("视觉与交互基线回归：macOS 顶部背景连续延展与快捷键提示", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { errors } = await openAgentSession(page, "daylight", false, [], undefined, "tauri-macos");
  await expect(page.locator(".search-kbd")).toHaveText("⌘K");
  const macGeometry = await page.evaluate(() => ({
    wbPadTop: parseFloat(getComputedStyle(document.querySelector(".workbench")!).paddingTop),
    railTop: Math.round(document.querySelector(".rail")!.getBoundingClientRect().top),
    sidebarTop: Math.round(document.querySelector(".sidebar")!.getBoundingClientRect().top),
  }));
  expect(macGeometry).toEqual({ wbPadTop: 0, railTop: 0, sidebarTop: 0 });
  expect(errors).toEqual([]);
});
