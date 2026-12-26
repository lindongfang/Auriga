import { expect, test } from "@playwright/test";
import { openAgentSession } from "../support/agent-session";

test("VPRD-004 Markdown 表格列对齐、转义、未闭合回退与窄窗", async ({ page }) => {
  const text = [
    "| 左 | 中 | 右 |", "| :--- | :---: | ---: |",
    "| **粗体** | a\\|b | <img src=x> |",
    "| 长内容 | " + "a".repeat(180) + " | 3 |",
  ].join("\n");
  const { errors } = await openAgentSession(page, "daylight", false, [], {
    root: [{ kind: "assistant_message", text }, { kind: "assistant_message", text: "| 未闭合 |\n| :-", isComplete: false }],
    agents: [], children: {},
  });
  const table = page.getByRole("table");
  await expect(table).toHaveCount(1);
  for (const [i, alignment] of ["left", "center", "right"].entries())
    await expect(table.locator("th").nth(i)).toHaveCSS("text-align", alignment);
  await expect(table.locator("strong")).toHaveText("粗体");
  await expect(table).toContainText("a|b");
  await expect(table).toContainText("<img src=x>");
  await expect(table.locator("img")).toHaveCount(0);
  await expect(page.getByText(/未闭合/)).toBeVisible();
  await page.setViewportSize({ width: 390, height: 600 });
  await expect(table).toBeVisible();
  await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  expect(errors).toEqual([]);
});
