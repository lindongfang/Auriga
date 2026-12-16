import { expect, test } from "@playwright/test";
import { candidate } from "../support/file-session";

test("VPRD-002 D-08 独立调宽协作区与审阅，临时缩窗保留宽度", async ({ page }) => {
  const resize = (width: number) => page.setViewportSize({ width, height: width < 1140 ? 600 : 900 });
  await resize(1800);
  const { open, button, stage, errors } = await candidate(page);
  const divider = page.getByRole("separator", { name: "调整协作区" });
  await open();
  await expect(stage).toHaveCSS("width", "340px");
  await divider.press("ArrowLeft");
  await expect(stage).toHaveCSS("width", "348px");
  await button("src/a.ts").click();
  await expect(stage).toHaveCSS("width", "660px");
  await expect(divider).toHaveAttribute("aria-valuemax", "700");
  await expect(divider).toHaveAttribute("aria-valuemin", "260");
  const box = (await divider.boundingBox())!;
  await page.mouse.move(box.x + 0.5, box.y + 35);
  await page.mouse.down();
  await page.mouse.move(box.x - 160, box.y + 35);
  await page.mouse.up();
  await expect(stage).toHaveCSS("width", "700px");
  await expect(divider).toHaveAttribute("aria-valuenow", "700");
  for (const width of [1140, 1139, 390, 1800]) {
    await resize(width);
    await expect(divider).toHaveCount(Number(width >= 1140));
    await expect.poll(async () => (await stage.boundingBox())!.width)
      .toBe(width === 1140 ? 306 : width === 390 ? 348 : 700);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  }
  await button("返回文件列表").click();
  await expect(stage).toHaveCSS("width", "348px");
  await button("src/a.ts").click();
  await expect(stage).toHaveCSS("width", "700px");
  expect(errors).toEqual([]);
});
