import { expect, test } from "@playwright/test";
import { open } from "../support/prompt-session";

for (const viewport of [{ width: 1280, height: 800 }, { width: 390, height: 600 }]) {
  test.describe(String(viewport.width), () => {
    test.use({ viewport });
    test.afterEach(async ({ page }) => {
      expect(await page.evaluate(() => [document.documentElement, ...document.querySelectorAll(".dock,.tools")]
        .every(el => el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight))).toBe(true);
    });

    test("VPRM-005 输入、排队和停止", async ({ page }) => {
      const { button, input, probe, errors } = await open(page);
      await button("跟随").click();
      await input.fill("草稿");
      await probe(-2);
      await expect(page.locator("article")).toContainText("x".repeat(100));
      await expect(input).toBeFocused();
      await expect(input).toHaveValue("草稿");
      await input.dispatchEvent("keydown", { key: "Enter", isComposing: true });
      for (const key of ["Shift+Enter", "Control+Enter", "Meta+Enter"]) await input.press(key);
      expect((await probe()).commands.some(c => c.action === "session_prompt")).toBe(false);
      await input.press("Enter");
      await expect(input).toHaveValue("");
      await probe(2);
      await input.fill("排队测试");
      await expect(button("排队")).toBeEnabled();
      await input.press("Control+c");
      await input.press("Enter");
      await expect(input).toHaveValue("");
      await probe(3);
      await input.fill("保留");
      await input.press("Enter");
      await expect(input).toHaveValue("保留");
      await expect(button("排队")).toBeDisabled();
      await input.fill(" ");
      await input.selectText();
      await input.press("Control+c");
      await input.fill("");
      for (const extra of [{ shiftKey: true }, { altKey: true }, { metaKey: true }, { repeat: true }]) {
        await input.dispatchEvent("keydown", { key: "c", ctrlKey: true, ...extra });
      }
      expect((await probe()).commands.filter(c => c.action === "session_cancel")).toHaveLength(0);
      await input.press("Control+c");
      expect((await probe()).commands.filter(c => c.action === "session_cancel")).toHaveLength(1);
      await button("停止").click();
      expect((await probe()).commands.map(c => c.action)).toEqual(["session_list", "session_history_page",
        "session_subagents_list", "session_prompt", "session_prompt", "session_cancel", "session_cancel"]);
      expect(errors).toEqual([]);
    });

    test("VPRM-006 文件、图片与长名称", async ({ page }) => {
      const { button, input, probe, errors } = await open(page);
      await input.fill("@");
      await expect(page.locator(".choices button")).toHaveCount(1);
      await input.press("Escape");
      await expect(page.locator(".choices")).toHaveCount(0);
      await input.fill("");
      await button("引用文件").click();
      await input.press("Enter");
      await expect(page.locator(".chips")).toContainText("folder/");
      await button("发送").click();
      await expect(page.locator(".chips")).toHaveCount(0);
      await page.getByLabel("选择附件").setInputFiles({ name: "<img onerror=x>" + "z".repeat(120) + ".txt",
        mimeType: "text/plain", buffer: Buffer.from("a") });
      await expect(page.locator(".chips")).toContainText("<img");
      await expect(page.locator(".dock img")).toHaveCount(0);
      await expect(button("发送")).toBeInViewport({ ratio: 1 });
      expect(await page.locator(".dock").evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true);
      await page.locator(".chips button").click();
      await input.evaluate(el => {
        const data = new DataTransfer();
        data.items.add(new File(["image"], "paste.png", { type: "image/png" }));
        const event = new Event("paste", { bubbles: true, cancelable: true });
        Object.defineProperty(event, "clipboardData", { value: data });
        el.dispatchEvent(event);
      });
      await expect(page.locator(".chips")).toContainText("paste.png");
      await button("发送").click();
      await expect(page.locator(".chips")).toHaveCount(0);
      const { commands, uploads } = await probe();
      const prompts = commands.filter(c => c.action === "session_prompt");
      expect(prompts).toHaveLength(2);
      expect(prompts[0]?.payload.text).toContain("@folder/");
      expect(prompts[1]?.payload.attachmentBlobIds).toEqual([uploads[1]]);
      expect(prompts[1]?.payload.text?.trim()).toBeTruthy();
      expect(commands.filter(c => c.action === "blob_lease_release").map(c => c.payload.blobId)).toEqual([uploads[0]]);
      expect(errors).toEqual([]);
    });
  });
}
