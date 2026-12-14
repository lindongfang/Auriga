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
    expect(safe).toEqual(platform === "windows" ? [0, 138, 0, 0] : platform === "macos" ? [28, 0, 0, 72] : [0, 0, 0, 0]);
    await button("子代理").click();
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
