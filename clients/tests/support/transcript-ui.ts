import { expect, type Page } from "@playwright/test";
import { transcriptFrames } from "../transcript-frames";

export async function boot(page: Page) {
  await page.addInitScript(transcriptFrames, true);
  await page.goto("/");
  await enter(page);
}

export async function enter(page: Page, name = "本机") {
  const node = page.getByRole("region", { name, exact: true });
  await node.getByRole("button", { name: "管理会话" }).click();
}

export async function select(page: Page, id: string) {
  const title = id === "sess-alpha" ? "Alpha" : id === "sess-beta" ? "Beta" : "同名";
  const button = page.getByRole("button", { name: title, exact: true });
  if (!await button.isVisible() && await page.getByRole("button", { name: "返回列表" }).isVisible())
    await page.getByRole("button", { name: "返回列表" }).click();
  await button.click();
  await expect(page.getByTestId("composer-input")).toBeVisible();
  const follow = page.getByRole("button", { name: "跟随", exact: true });
  await expect(page.getByRole("button", { name: /^(停止)?跟随$/ })).toBeVisible();
  if (await follow.isVisible()) await follow.click();
}

export async function child(page: Page) {
  const button = page.getByTestId("subagent-toggle-sub-sec-1");
  const summary = button.locator("..").locator("summary");
  if (!await button.isVisible()) await summary.click();
  await button.click();
  await expect(page.getByTestId("subagent-modal-timeline-sub-sec-1")).toBeVisible();
}
