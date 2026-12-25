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

    test("IVW-017 既有会话两图认领前后同返 capability_unsupported、本地中止、迟到拒绝与重选新图", async ({ page }) => {
      const errors: string[] = [];
      page.on("pageerror", e => errors.push(e.message));
      page.on("console", m => { if (m.type() === "error" || m.text().includes("private-marker")) errors.push(m.type()); });
      const pngA = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAADUlEQVR4AQECAP3/AAAAAgABfgUN0gAAAABJRU5ErkJggg==", "base64");
      const pngB = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAADUlEQVR4AQECAP3/AP8BAQEAYIcStQAAAABJRU5ErkJggg==", "base64");
      await page.addInitScript(() => {
        const handlers = new Map<number, (payload: unknown) => void>();
        const events = new Map<string, number>();
        const emit = (payload: unknown) => handlers.get(events.get("auriga://server-frame")!)!({ payload });
        const commands: { action: string; payload: { sessionId?: string; text?: string; attachmentBlobIds?: string[]; blobId?: string } }[] = [];
        const uploads: string[] = [];
        let mode: "reject_before" | "reject_after" | "hold_reject" | "ok" = "reject_before";
        let release: (() => void) | undefined;
        const rows = [
          { sessionId: "s1", title: "SessionOne", generation: "g1", isRunning: false, capabilities: { supportsImageAttachments: true } },
          { sessionId: "s2", title: "SessionTwo", generation: "g2", isRunning: false, capabilities: { supportsImageAttachments: true } },
        ];
        Object.assign(window, {
          ivw017(next?: typeof mode | "release") {
            if (next === "release") { release?.(); release = undefined; }
            else if (next) mode = next;
            return { commands, uploads };
          },
          isTauri: true,
          __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
          __TAURI_INTERNALS__: {
            transformCallback(fn: (d: unknown) => void) { handlers.set(handlers.size + 1, fn); return handlers.size; },
            async invoke(cmd: string, args: { event: string; handler: number; frame: { type: string; requestId: string; command: typeof commands[number] } },
              options?: { headers: Record<string, string> }) {
              if (cmd === "plugin:event|listen") { events.set(args.event, args.handler); return args.handler; }
              if (cmd === "plugin:event|unlisten") return;
              if (cmd === "desktop_bootstrap_state") return { nodeId: "L", grantedScope: "local_owner", connected: true, acceptedFeatures: [] };
              if (cmd === "desktop_remote_nodes_list") return [];
              if (cmd === "desktop_stage_ephemeral_blob") {
                const blobId = options!.headers["x-auriga-blob-id"]!;
                uploads.push(blobId);
                return { blobId, byteLen: (args as unknown as Uint8Array).byteLength, isEphemeral: true };
              }
              const f = args.frame;
              if (f.type !== "command") return;
              commands.push(f.command);
              const { action, payload } = f.command;
              const sid = payload.sessionId ?? "s1";
              const gen = sid === "s2" ? "g2" : "g1";
              if (action === "session_prompt") {
                const sendReject = () => emit({
                  type: "command_result", requestId: f.requestId,
                  outcome: { status: "err", category: "capability_unsupported", message: "private-marker" },
                });
                if (mode === "hold_reject") { release = sendReject; return; }
                if (mode === "reject_before" || mode === "reject_after") { sendReject(); return; }
                emit({ type: "command_result", requestId: f.requestId, outcome: { status: "ok", response: { action, data: { sessionId: sid, runId: "r-ok" } } } });
                return;
              }
              const data = action === "session_list" ? { sessions: rows }
                : action === "session_history_page" ? { sessionId: sid, generation: gen, items: [], boundarySeq: 0, persistedWatermarkSeq: 0, firstTurn: null, lastTurn: null, firstTurnComplete: true, lastTurnComplete: true, nextCursorTurn: null, nextContinuation: null, hasWriteGap: false }
                : action === "session_subagents_list" ? { sessionId: sid, generation: gen, subagents: [] }
                : { accepted: true };
              emit({ type: "command_result", requestId: f.requestId, outcome: { status: "ok", response: { action, data } } });
            },
          },
        });
      });
      const probe = (next?: string) => page.evaluate(m =>
        (window as typeof window & { ivw017(n?: string): { commands: { action: string; payload: { sessionId?: string; text?: string; attachmentBlobIds?: string[]; blobId?: string } }[]; uploads: string[] } }).ivw017(m), next);
      const button = (name: string) => page.getByRole("button", { name, exact: true });
      await page.goto("http://127.0.0.1:4175");
      await button("SessionOne").click();
      const input = page.getByLabel("消息正文");
      const picker = page.getByLabel("选择附件", { exact: true });

      // 1) 派发前本地中止：两图移除第一张，仅释放已移除的临时租约
      await picker.setInputFiles([
        { name: "abort-1.png", mimeType: "image/png", buffer: pngA },
        { name: "keep-1.png", mimeType: "image/png", buffer: pngB },
      ]);
      await expect(button("abort-1.png 移除附件")).toBeVisible();
      await expect(button("keep-1.png 移除附件")).toBeVisible();
      await button("abort-1.png 移除附件").click();
      const afterAbort = await probe();
      expect(afterAbort.commands.filter(c => c.action === "blob_lease_release").map(c => c.payload.blobId)).toEqual([afterAbort.uploads[0]]);

      // 2) 补齐第二图后，连续在认领前/认领后两轮均返回完全相同的 capability_unsupported
      await picker.setInputFiles({ name: "second-1.png", mimeType: "image/png", buffer: pngA });
      await expect(button("second-1.png 移除附件")).toBeVisible();
      await input.fill("  保留正文  ");
      await button("发送").click();
      await expect(page.locator(".dock-status")).toContainText("重新选择");
      await expect(page.locator("body")).not.toContainText("private-marker");
      await expect(input).toHaveValue("  保留正文  ");
      // 旧租约归属不明，禁止直接再提交，移除旧项不发送 blob_lease_release
      const afterFirstReject = await probe();
      const firstBatchIds = [afterFirstReject.uploads[1]!, afterFirstReject.uploads[2]!];
      expect(afterFirstReject.commands.filter(c => c.action === "session_prompt")).toHaveLength(1);
      expect(afterFirstReject.commands.filter(c => c.action === "blob_lease_release")).toHaveLength(1);
      await expect(button("发送")).toBeDisabled();
      expect((await probe()).commands.filter(c => c.action === "session_prompt")).toHaveLength(1);
      // 移除两张归属不明旧图，零额外释放，重选新图模拟第二次（认领后）返回相同 capability_unsupported
      await page.getByRole("button", { name: /keep-1\.png 移除附件/ }).click();
      await page.getByRole("button", { name: /second-1\.png 移除附件/ }).click();
      expect((await probe()).commands.filter(c => c.action === "blob_lease_release")).toHaveLength(1);
      await probe("reject_after");
      await picker.setInputFiles([
        { name: "fresh-a.png", mimeType: "image/png", buffer: pngA },
        { name: "fresh-b.png", mimeType: "image/png", buffer: pngB },
      ]);
      await expect(button("fresh-a.png 移除附件")).toBeVisible();
      await expect(button("fresh-b.png 移除附件")).toBeVisible();
      await button("发送").click();
      await expect(page.locator(".dock-status")).toContainText("重新选择");
      const afterSecondReject = await probe();
      const secondBatchIds = [afterSecondReject.uploads[3]!, afterSecondReject.uploads[4]!];
      expect(secondBatchIds.every(id => !firstBatchIds.includes(id))).toBe(true);
      expect(afterSecondReject.commands.filter(c => c.action === "session_prompt")[1]?.payload.attachmentBlobIds).toEqual(secondBatchIds);
      expect(afterSecondReject.commands.filter(c => c.action === "blob_lease_release")).toHaveLength(1);

      // 3) 再次移除旧图、重选新图发起提交并挂起，切换会话后放行迟到拒绝，再回原会话重选新图成功提交
      await page.getByRole("button", { name: /fresh-a\.png 移除附件/ }).click();
      await page.getByRole("button", { name: /fresh-b\.png 移除附件/ }).click();
      await probe("hold_reject");
      await picker.setInputFiles({ name: "late-c.png", mimeType: "image/png", buffer: pngA });
      await expect(button("late-c.png 移除附件")).toBeVisible();
      await button("发送").click();
      if (viewport.width < 809) await button("返回列表").click();
      await button("SessionTwo").click();
      await input.fill("s2-clean-draft");
      await probe("release");
      await expect(input).toHaveValue("s2-clean-draft");
      expect((await probe()).commands.filter(c => c.action === "blob_lease_release")).toHaveLength(1);
      if (viewport.width < 809) await button("返回列表").click();
      await button("SessionOne").click();
      await expect(input).toHaveValue("  保留正文  ");
      await page.getByRole("button", { name: /late-c\.png 移除附件/ }).click();
      await probe("ok");
      await picker.setInputFiles({ name: "final-ok.png", mimeType: "image/png", buffer: pngB });
      await expect(button("final-ok.png 移除附件")).toBeVisible();
      await button("发送").click();
      await expect(input).toHaveValue("");
      const finalProbe = await probe();
      const finalId = finalProbe.uploads.at(-1)!;
      expect(finalProbe.commands.filter(c => c.action === "session_prompt").at(-1)?.payload).toEqual({
        sessionId: "s1", text: "  保留正文  ", attachmentBlobIds: [finalId],
      });
      expect(finalProbe.commands.filter(c => c.action === "blob_lease_release")).toHaveLength(1);
      expect(errors).toEqual([]);
    });
  });
}
