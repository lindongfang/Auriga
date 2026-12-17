// IVS-005 的旧入口对照。仅在隔离检出中复制到 clients/tests/e2e 后执行。
import { expect, test, type Page } from "@playwright/test";
import { markdown, observeDisplay, sample } from "../support/display-boundary";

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

test("IVS-005 HINTG-016 Solid 本机显示与拒绝回执计数", async ({ page, baseURL }) => {
  const finish = await observeDisplay(page, baseURL);
  await page.goto("/?multinode=1");
  const input = page.getByTestId("composer-input");
  await input.waitFor();
  await select(page, "sess-beta");
  await page.waitForFunction(() => window.__aurigaMockHost!.getFrameTrace()
    .includes("subscribe:cursor_stream:sess-beta"));
  await page.evaluate(({ markdown, refused }) => {
    const host = window.__aurigaMockHost!;
    Object.assign(window, { displayCalls: () => host.getCommandCalls() });
    host.pushDeltaItem("sess-beta", "selected-row", markdown);
    host.failNextPrompt({ category: "internal_unavailable", message: refused });
  }, { markdown, refused: sample.refused });
  await input.fill(sample.draft);
  await input.press("Enter");
  await page.getByTestId("composer-inline-error").waitFor();
  await finish("auriga-preview", "sess-beta");
});
