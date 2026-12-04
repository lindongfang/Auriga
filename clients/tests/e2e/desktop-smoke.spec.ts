import { expect, test } from "@playwright/test";

test.describe("DESK-006: SolidJS 桌面壳五道样式防线与双内核回归", () => {
  test("安全区变量切换、Kobalte 弹出控件、受限滚动防溢出与高频更新焦点稳定性", async ({
    page,
  }) => {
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

    await page.setViewportSize({ width: 390, height: 600 });
    await page.goto("/?smoke=1");

    const shell = page.getByTestId("desktop-shell");
    await expect(shell).toBeVisible();
    await expect(page.getByTestId("host-status-badge")).toContainText("Connected");

    // 确认页面内绝无原生 <select> DOM 节点。
    await expect(page.locator("select")).toHaveCount(0);

    // a & b) 通过 Kobalte Select 弹出控件切换三平台并验证 --safe-* 变量与顶栏 padding 变化。
    const trigger = page.getByTestId("platform-select-trigger");
    await trigger.click();
    await expect(page.getByTestId("platform-select-content")).toBeVisible();
    await page.getByRole("option", { name: "macOS" }).click();
    await expect(page.locator("html")).toHaveAttribute("data-platform", "tauri-macos");

    const macMetrics = await page.evaluate(() => {
      const rootStyle = getComputedStyle(document.documentElement);
      const topbar = document.querySelector('[data-testid="topbar"]');
      if (!topbar) throw new Error("missing topbar");
      const topbarStyle = getComputedStyle(topbar);
      return {
        safeTop: rootStyle.getPropertyValue("--safe-top").trim(),
        safeLeft: rootStyle.getPropertyValue("--safe-left").trim(),
        safeRight: rootStyle.getPropertyValue("--safe-right").trim(),
        paddingLeft: Number.parseFloat(topbarStyle.paddingLeft),
        paddingTop: Number.parseFloat(topbarStyle.paddingTop),
      };
    });
    expect(macMetrics.safeTop).toBe("28px");
    expect(macMetrics.safeLeft).toBe("72px");
    expect(macMetrics.paddingLeft).toBeGreaterThanOrEqual(88);
    expect(macMetrics.paddingTop).toBeGreaterThanOrEqual(38);

    await trigger.click();
    await page.getByRole("option", { name: "Windows" }).click();
    await expect(page.locator("html")).toHaveAttribute("data-platform", "tauri-windows");

    const winMetrics = await page.evaluate(() => {
      const rootStyle = getComputedStyle(document.documentElement);
      const topbar = document.querySelector('[data-testid="topbar"]');
      if (!topbar) throw new Error("missing topbar");
      const topbarStyle = getComputedStyle(topbar);
      return {
        safeTop: rootStyle.getPropertyValue("--safe-top").trim(),
        safeLeft: rootStyle.getPropertyValue("--safe-left").trim(),
        safeRight: rootStyle.getPropertyValue("--safe-right").trim(),
        paddingRight: Number.parseFloat(topbarStyle.paddingRight),
      };
    });
    expect(winMetrics.safeTop).toBe("0px");
    expect(winMetrics.safeLeft).toBe("0px");
    expect(winMetrics.safeRight).toBe("138px");
    expect(winMetrics.paddingRight).toBeGreaterThanOrEqual(154);

    await trigger.click();
    await page.getByRole("option", { name: "Linux" }).click();
    await expect(page.locator("html")).toHaveAttribute("data-platform", "tauri-linux");

    const linuxMetrics = await page.evaluate(() => {
      const rootStyle = getComputedStyle(document.documentElement);
      const topbar = document.querySelector('[data-testid="topbar"]');
      if (!topbar) throw new Error("missing topbar");
      const topbarStyle = getComputedStyle(topbar);
      return {
        safeTop: rootStyle.getPropertyValue("--safe-top").trim(),
        safeRight: rootStyle.getPropertyValue("--safe-right").trim(),
        safeBottom: rootStyle.getPropertyValue("--safe-bottom").trim(),
        safeLeft: rootStyle.getPropertyValue("--safe-left").trim(),
        paddingLeft: Number.parseFloat(topbarStyle.paddingLeft),
        paddingRight: Number.parseFloat(topbarStyle.paddingRight),
      };
    });
    expect(linuxMetrics.safeTop).toBe("0px");
    expect(linuxMetrics.safeRight).toBe("0px");
    expect(linuxMetrics.safeBottom).toBe("0px");
    expect(linuxMetrics.safeLeft).toBe("0px");
    expect(linuxMetrics.paddingLeft).toBeLessThan(30);
    expect(linuxMetrics.paddingRight).toBeLessThan(30);

    // c) 向 .scroll-region 注入超宽不可换行长字符串，验证窄视口下根节点与外壳容器零溢出。
    await page.getByTestId("inject-wide-btn").click();
    await page.getByTestId("inject-wide-btn").click();
    const overflow = await page.evaluate(() => {
      const doc = document.documentElement;
      const shellEl = document.querySelector('[data-testid="desktop-shell"]');
      if (!shellEl) throw new Error("missing shell");
      return {
        docScrollW: doc.scrollWidth,
        docClientW: doc.clientWidth,
        docScrollH: doc.scrollHeight,
        docClientH: doc.clientHeight,
        shellScrollW: shellEl.scrollWidth,
        shellClientW: shellEl.clientWidth,
        shellScrollH: shellEl.scrollHeight,
        shellClientH: shellEl.clientHeight,
      };
    });
    expect(overflow.docScrollW).toBeLessThanOrEqual(overflow.docClientW);
    expect(overflow.docScrollH).toBeLessThanOrEqual(overflow.docClientH);
    expect(overflow.shellScrollW).toBeLessThanOrEqual(overflow.shellClientW);
    expect(overflow.shellScrollH).toBeLessThanOrEqual(overflow.shellClientH);

    // d) 高频响应式状态更新期间向输入框连续键入字符，验证焦点零丢失与字符零丢失。
    await page.getByTestId("toggle-burst-btn").click();
    const input = page.getByTestId("prompt-input");
    await input.focus();
    const text = "auriga-focus-stability-check-123456";
    await input.pressSequentially(text, { delay: 12 });
    const focusAndValue = await page.evaluate(() => {
      const el = document.querySelector('[data-testid="prompt-input"]') as HTMLInputElement | null;
      return {
        isFocused: document.activeElement === el,
        value: el?.value ?? "",
      };
    });
    expect(focusAndValue.isFocused).toBe(true);
    expect(focusAndValue.value).toBe(text);

    // 确认高频计数器确有推进且无原生 <select> 产生。
    await expect(page.getByTestId("tick-counter")).not.toHaveText("ticks=0");
    await expect(page.locator("select")).toHaveCount(0);

    // e) 全程零 console.error 与 zero pageerror。
    expect(consoleErrors).toEqual([]);
    expect(pageErrors).toEqual([]);
  });
});
