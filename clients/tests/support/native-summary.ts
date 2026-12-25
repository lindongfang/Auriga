import { expect, type Locator, type Page } from "@playwright/test";

// 按可见文字或图标的真实坐标点击。直接点 summary 中心可能只点到留白。
export async function clickSummaryPart(page: Page, title: Locator) {
  await title.scrollIntoViewIfNeeded();
  const box = await title.boundingBox();
  if (!box || !box.width || !box.height) throw new Error("摘要标题不可见");
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
}

export async function checkSummaryTraversal(page: Page, summary: Locator, next: Locator) {
  await expect(next).toBeVisible();
  await page.keyboard.press("Tab");
  await expect(next).toBeFocused();
  await page.keyboard.press("Shift+Tab");
  await expect(summary).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(next).toBeHidden();
}
