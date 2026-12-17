import { expect, test } from "@playwright/test";
import { open } from "../support/prompt-session";

for (const viewport of [{ width: 1280, height: 800 }, { width: 390, height: 600 }]) {
  test.describe(String(viewport.width), () => {
    test.use({ viewport });
    test.afterEach(async ({ page }) => {
      expect(await page.evaluate(() => [document.documentElement, ...document.querySelectorAll(".dock,.tools")]
        .every(el => el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight))).toBe(true);
    });

    test("草稿输入框随内容伸缩，长文本在框内滚动", async ({ page }) => {
      const { input } = await open(page);
      await expect(input).toHaveCSS("height", "42px");
      await input.fill("一行\n二行");
      expect((await input.boundingBox())!.height).toBeGreaterThan(42);
      await input.fill("多行文本\n".repeat(15));
      await expect(input).toHaveCSS("height", "148px");
      expect(await input.evaluate(el => el.scrollHeight > el.clientHeight)).toBe(true);
      await input.clear();
      await expect(input).toHaveCSS("height", "42px");
    });

    test("VPRM-005 输入、排队和停止", async ({ page }) => {
      const { button, input, probe, errors } = await open(page);
      await button("工作区详情").click();
      await button("跟随").click();
      await page.keyboard.press("Escape");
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

    test("附件预览限制长文本并保留无法显示的附件", async ({ page }) => {
      const { button, input, probe, errors } = await open(page);
      await input.fill("保留草稿");
      await page.getByLabel("选择附件").setInputFiles([
        { name: "long.txt", mimeType: "text/plain", buffer: Buffer.from("行\n".repeat(33000) + "正文末尾") },
        { name: "sample.bin", mimeType: "application/octet-stream", buffer: Buffer.from([0, 1, 2]) },
      ]);
      const dialog = page.getByRole("dialog", { name: "附件预览" });
      await button("预览附件 long.txt").click();
      await expect(dialog).toContainText("仅预览前 128 KiB");
      await expect(dialog.locator("pre")).not.toContainText("正文末尾");
      await page.keyboard.press("Escape");
      await button("预览附件 sample.bin").click();
      await expect(dialog).toContainText("暂不支持预览此二进制文件");
      await button("关闭附件预览").click();
      await expect(button("预览附件 sample.bin")).toBeFocused();
      await expect(input).toHaveValue("保留草稿");
      await expect(page.locator(".chips .chip-pair")).toHaveCount(2);
      const { commands, uploads } = await probe();
      expect(uploads).toHaveLength(2);
      expect(commands.filter(c => ["session_prompt", "blob_lease_release"].includes(c.action))).toEqual([]);
      expect(errors).toEqual([]);
    });

    test("WKBN-049 图片选择、粘贴与大小上限受当前会话能力约束", async ({ page }) => {
      const { input, button, probe, errors } = await open(page);
      const picker = page.getByLabel("选择附件", { exact: true });
      const notice = page.locator(".dock-status");
      const image = { name: "shot.png", mimeType: "image/png", buffer: Buffer.from("png") };
      const update = (capabilities: object) => page.evaluate(value =>
        (window as typeof window & { contextUpdate(change: object): void }).contextUpdate({ capabilities: value }), capabilities);
      const paste = (large = false) => input.evaluate((el, large) => {
        const files = new DataTransfer();
        files.items.add(large
          ? new File([new Uint8Array(16 * 1024 ** 2 + 1)], "large.txt", { type: "text/plain" })
          : new File(["png"], "paste.png", { type: "image/png" }));
        const event = new Event("paste", { bubbles: true, cancelable: true });
        Object.defineProperty(event, "clipboardData", { value: files });
        return !el.dispatchEvent(event);
      }, large);

      await expect(picker).toHaveAttribute("accept", /image\/\*/);
      await input.fill("保留正文");
      for (const capabilities of [{ supportsImageAttachments: false }, {}]) {
        await update(capabilities);
        await expect(picker).toHaveAttribute("accept", /\.txt/);
        await expect(picker).not.toHaveAttribute("accept", /image\/\*/);
        await picker.setInputFiles(image);
        await expect(notice).toContainText("当前会话未声明支持图片");
        expect(await paste(true)).toBe(true);
        await expect(notice).toContainText("不超过 16 MiB");
        expect(await paste()).toBe(true);
        await expect(notice).toContainText("当前会话未声明支持图片");
        await picker.evaluate(el => {
          const files = new DataTransfer();
          files.items.add(new File([new Uint8Array(16 * 1024 ** 2 + 1)], "large.txt", { type: "text/plain" }));
          (el as HTMLInputElement).files = files.files;
          el.dispatchEvent(new Event("change", { bubbles: true }));
        });
        await expect(notice).toContainText("不超过 16 MiB");
        expect((await probe()).uploads).toEqual([]);
        await expect(page.locator(".chip-pair")).toHaveCount(0);
        await expect(input).toHaveValue("保留正文");
        await update({ supportsImageAttachments: true });
        await expect(picker).toHaveAttribute("accept", /image\/\*/);
      }
      await update({ supportsImageAttachments: false });
      await expect(picker).not.toHaveAttribute("accept", /image\/\*/);
      await picker.setInputFiles({ name: "allowed.txt", mimeType: "text/plain", buffer: Buffer.from("ok") });
      await expect(button("allowed.txt 移除附件")).toBeEnabled();
      await update({ supportsImageAttachments: true });
      await expect(picker).toHaveAttribute("accept", /image\/\*/);
      await picker.setInputFiles(image);
      await expect(button("shot.png 移除附件")).toBeEnabled();
      expect(await paste()).toBe(true);
      await expect(button("paste.png 移除附件")).toBeEnabled();
      const { uploads, commands } = await probe();
      expect(uploads).toHaveLength(3);
      expect(commands.some(c => c.action === "session_prompt" || c.action === "blob_lease_release")).toBe(false);
      await button("发送").click();
      await expect(input).toHaveValue("");
      expect((await probe()).commands.filter(c => c.action === "session_prompt")).toEqual([
        { action: "session_prompt", payload: { sessionId: "s", text: "保留正文", attachmentBlobIds: uploads } },
      ]);
      expect(errors).toEqual([]);
    });

    test("VPRM-006 文件、图片与长名称", async ({ page }) => {
      const { button, input, probe, errors } = await open(page);
      await input.fill("@");
      await expect(page.locator(".choices button")).toHaveCount(1);
      await input.press("Escape");
      await expect(page.locator(".choices")).toHaveCount(0);
      await input.fill("");
      await expect(button("引用文件")).toHaveCount(0);
      await input.pressSequentially("@");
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
      await page.getByRole("button", { name: /^预览附件 / }).click();
      const dialog = page.getByRole("dialog", { name: "附件预览" });
      await expect(dialog.locator("pre")).toHaveText("a");
      await expect(dialog.locator("img")).toHaveCount(0);
      await page.keyboard.press("Escape");
      await expect(dialog).toHaveCount(0);
      await page.getByRole("button", { name: / 移除附件$/ }).click();
      await input.evaluate(el => {
        const data = new DataTransfer();
        const png = document.createElement("canvas").toDataURL().split(",")[1]!;
        data.items.add(new File([Uint8Array.from(atob(png), c => c.charCodeAt(0))], "paste.png", { type: "image/png" }));
        const event = new Event("paste", { bubbles: true, cancelable: true });
        Object.defineProperty(event, "clipboardData", { value: data });
        el.dispatchEvent(event);
      });
      await expect(page.locator(".chips")).toContainText("paste.png");
      await button("预览附件 paste.png").click();
      await expect(dialog.getByRole("img", { name: "paste.png" })).toBeVisible();
      await button("关闭附件预览").click();
      await expect(button("预览附件 paste.png")).toBeVisible();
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
