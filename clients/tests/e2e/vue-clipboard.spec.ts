import { expect, test, type Page } from "@playwright/test";

/**
 * QA-FINAL-007 专项双内核回归（Chromium + WebKit）：
 * 1) 验证开启 `nativeClipboardWrite: true`（Windows 宿主能力）时，即使 WebView `navigator.clipboard.writeText`
 *    静默 resolve（复现 Chromium/WebView2 吞错陷阱），宿主返回 `clipboard_busy` 仍必须报错、绝不误报“已复制”；
 * 2) 验证窗口失焦（`document.hasFocus() === false`）在发往宿主前即被拒绝（零 IPC 调用）；
 * 3) 验证解锁并重获焦点后恢复写入、长消息跨 64 KiB 完整原文保真、异步读取挂起切换目标失效零写入；
 * 4) 逐一验证其余前端复制入口的成功反馈、失败反馈与敏感错误脱敏。
 */
async function setupNativeClipboardWorkbench(page: Page) {
  const errors: string[] = [];
  page.on("pageerror", e => errors.push("page:" + e.message));
  page.on("console", e => {
    if (e.type() === "error" || e.text().includes("SECRET_CLIP_SENTINEL")) errors.push("console:" + e.text());
  });

  const longBody = "  首段中文\n" + "L".repeat(66_000) + "\n中段标记_MID_" + "R".repeat(500) + "\n尾空白  ";

  await page.addInitScript(({ longText }: { longText: string }) => {
    const encoder = new TextEncoder();
    const longBytes = encoder.encode(longText);
    const handlers = new Map<number, (payload: unknown) => void>();
    const events = new Map<string, number>();
    const emit = (name: string, payload: unknown) => handlers.get(events.get("auriga://" + name)!)!({ payload });

    const nativeWrites: string[] = [];
    const browserWrites: string[] = [];
    let nativeMode: "ok" | "busy" | "unfocused" | "secret_err" = "ok";
    let docFocused = true;
    let holdDetail: (() => void) | undefined;
    let holdDetailEnabled = false;
    let holdNativeWrite: (() => void) | undefined;
    let holdNativeWriteEnabled = false;

    // 刻意令浏览器 navigator.clipboard.writeText 永远静默 resolve（模拟 Windows WebView2 独占吞错场景）：
    // 若任何生产入口绕过宿主通道直调 navigator.clipboard.writeText，本测试会立即检出！
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        writeText: async (text: string) => {
          browserWrites.push(text);
        },
      },
    });
    Object.defineProperty(document, "hasFocus", {
      configurable: true,
      value: () => docFocused,
    });

    const row = {
      sessionId: "s1",
      generation: "g1",
      title: "CopySession",
      workspacePath: "/workspace/copy-demo",
      gitBranch: "feat/copy",
      harnessId: "codex",
      model: "model-x",
      isRunning: false,
      archived: false,
      capabilities: { supportsRevert: true },
    };
    const otherRow = {
      ...row,
      sessionId: "s2",
      generation: "g2",
      title: "OtherSession",
      workspacePath: "/workspace/other-demo",
    };

    const itemsS1 = [
      {
        itemKey: "u-short",
        turnIndex: 1,
        kind: "user_prompt",
        isComplete: true,
        mergeMode: "replace",
        text: "  short-msg\n**bold**  ",
        stamp: { generation: "g1", anchorSeq: 1, eventSeq: 1 },
        createdAtMs: new Date(2026, 0, 3, 9, 30).getTime(),
      },
      {
        itemKey: "a-code",
        turnIndex: 1,
        kind: "assistant_message",
        isComplete: true,
        mergeMode: "replace",
        text: "结果如下：\n```ts\nconst answer = 42;\n```\n完成。",
        stamp: { generation: "g1", anchorSeq: 2, eventSeq: 2 },
        createdAtMs: new Date(2026, 0, 3, 9, 31).getTime(),
      },
      {
        itemKey: "u-long",
        turnIndex: 2,
        kind: "user_prompt",
        isComplete: true,
        mergeMode: "replace",
        text: longText.slice(0, 512),
        stamp: { generation: "g1", anchorSeq: 3, eventSeq: 3 },
        details: [{ field: "message", revision: "3-3-0", status: "available", rawBytes: longBytes.length }],
      },
      {
        itemKey: "u-unknown",
        turnIndex: 2,
        kind: "unknown",
        isComplete: true,
        mergeMode: "replace",
        text: "载荷记录",
        payloadRawBytes: 128,
        stamp: { generation: "g1", anchorSeq: 4, eventSeq: 4 },
      },
    ];

    const childItems = [
      {
        itemKey: "c1",
        turnIndex: 1,
        kind: "assistant_message",
        subagentSessionId: "child-1",
        isComplete: true,
        mergeMode: "replace",
        text: "child-body-line",
        stamp: { generation: "g1", anchorSeq: 5, eventSeq: 5 },
      },
    ];

    const key = "a".repeat(64);
    const expiresAtMs = Date.now() + 300_000;
    const advertiseUrl = "https://127.0.0.1:48443";
    const pairingCode = "auriga-pair:v1:" + btoa(JSON.stringify({
      v: 1, nodeId: "L", url: advertiseUrl, spkiSha256: key,
      pairingToken: "SECRET_CLIP_SENTINEL_PAIR", expiresAtMs,
    })).replace(/=+$/, "").replaceAll("+", "-").replaceAll("/", "_");

    function base64Slice(offset: number) {
      const end = Math.min(longBytes.length, offset + 65536);
      let bin = "";
      for (const b of longBytes.subarray(offset, end)) bin += String.fromCharCode(b);
      return {
        status: "complete",
        dataBase64: btoa(bin),
        ...(end < longBytes.length ? { nextOffset: end } : {}),
      };
    }

    Object.assign(window, {
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      clipProbe(action?: string, value?: string | boolean) {
        if (action === "nativeMode") nativeMode = value as typeof nativeMode;
        if (action === "focused") docFocused = Boolean(value);
        if (action === "holdDetail") holdDetailEnabled = Boolean(value);
        if (action === "releaseDetail") { holdDetail?.(); holdDetail = undefined; }
        if (action === "holdNativeWrite") holdNativeWriteEnabled = Boolean(value);
        if (action === "releaseNativeWrite") { holdNativeWrite?.(); holdNativeWrite = undefined; }
        return { nativeWrites: [...nativeWrites], browserWrites: [...browserWrites] };
      },
      __TAURI_INTERNALS__: {
        transformCallback(fn: (data: unknown) => void) {
          handlers.set(handlers.size + 1, fn);
          return handlers.size;
        },
        async invoke(
          cmd: string,
          args: {
            event?: string;
            handler?: number;
            text?: string;
            frame?: {
              type: string;
              requestId: string;
              command?: {
                action: string;
                payload: {
                  sessionId?: string;
                  subagentSessionId?: string | null;
                  offset?: number;
                  path?: string;
                };
              };
            };
          },
        ) {
          if (cmd === "plugin:event|listen" && args.event && args.handler != null) {
            events.set(args.event, args.handler);
            return args.handler;
          }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") {
            return {
              nodeId: "L",
              grantedScope: "local_owner",
              connected: true,
              platform: "tauri-windows",
              nativeClipboardWrite: true,
              protocolVersion: 1,
              productVersion: "0.1.0",
              acceptedFeatures: [],
            };
          }
          if (cmd === "desktop_remote_nodes_list") return [];
          if (cmd === "desktop_write_clipboard_text") {
            if (holdNativeWriteEnabled) {
              await new Promise<void>(resolve => { holdNativeWrite = resolve; });
            }
            if (nativeMode === "busy") throw "clipboard_busy";
            if (nativeMode === "unfocused") throw "clipboard_unfocused";
            if (nativeMode === "secret_err") throw new Error("SECRET_CLIP_SENTINEL_ERR");
            nativeWrites.push(String(args.text ?? ""));
            return;
          }

          const f = args.frame;
          if (!f || f.type !== "command" || !f.command) return;
          const { action, payload } = f.command;
          const respond = (data: unknown) => emit("server-frame", {
            type: "command_result",
            requestId: f.requestId,
            outcome: { status: "ok", response: { action, data } },
          });

          if (action === "session_list") return respond({ sessions: [row, otherRow] });
          if (action === "session_subagents_list") {
            return respond({
              sessionId: payload.sessionId,
              generation: payload.sessionId === "s1" ? "g1" : "g2",
              subagents: payload.sessionId === "s1"
                ? [{ delegationId: "d1", subagentSessionId: "child-1", title: "SubTask", status: "completed", parentSessionId: "s1", parentTurnIndex: 1, parentAnchorSeq: 1, hasHistory: true }]
                : [],
            });
          }
          if (action === "session_history_page") {
            if (payload.subagentSessionId === "child-1") {
              return respond({
                sessionId: "s1", generation: "g1", subagentSessionId: "child-1", items: childItems,
                boundarySeq: 5, persistedWatermarkSeq: 5, firstTurn: 1, lastTurn: 1,
                firstTurnComplete: true, lastTurnComplete: true, nextCursorTurn: null, nextContinuation: null, hasWriteGap: false,
              });
            }
            const isS1 = payload.sessionId === "s1";
            const items = isS1 ? itemsS1 : [{
              itemKey: "other-u", turnIndex: 1, kind: "user_prompt", isComplete: true, mergeMode: "replace",
              text: "other-session-text", stamp: { generation: "g2", anchorSeq: 1, eventSeq: 1 },
            }];
            return respond({
              sessionId: payload.sessionId, generation: isS1 ? "g1" : "g2", items,
              boundarySeq: items.length, persistedWatermarkSeq: items.length,
              firstTurn: 1, lastTurn: isS1 ? 2 : 1, firstTurnComplete: true, lastTurnComplete: true,
              nextCursorTurn: null, nextContinuation: null, hasWriteGap: false,
            });
          }
          if (action === "history_detail") {
            const offset = payload.offset ?? 0;
            if (holdDetailEnabled && offset > 0) {
              await new Promise<void>(resolve => { holdDetail = resolve; });
            }
            return respond(base64Slice(offset));
          }
          if (action === "workspace_files_list") {
            return respond({
              sessionId: payload.sessionId, changesAvailable: true, truncated: false,
              files: [{ path: "src/demo.ts", changeKind: "modified" }],
            });
          }
          if (action === "workspace_read_file") {
            return respond({
              sessionId: payload.sessionId, path: payload.path, isBinary: false, exceedsSizeLimit: false,
              content: "const line1 = 1;\nconst line2 = 2;\n", baseContent: "const line1 = 0;\n",
            });
          }
          if (action === "host_status") return respond({ nodeId: "L", identityFingerprint: key });
          if (action === "remote_status") {
            return respond({
              enabled: true, listenAddr: "127.0.0.1:48443", tlsMode: "self_signed_spki_pinned",
              tlsSpkiFingerprint: key, activeRemoteConnections: 0, activePairingWindows: 0,
            });
          }
          if (action === "pairing_requests_list") return respond({ requests: [] });
          if (action === "device_list") return respond({ devices: [] });
          if (action === "remote_pairing_code") {
            return respond({
              pairingCode, nodeId: "L", advertiseUrl: "https://127.0.0.1:48443",
              tlsSpkiFingerprint: key, expiresAtMs,
            });
          }
          respond({});
        },
      },
    });
  }, { longText: longBody });

  const probe = (action?: string, value?: string | boolean) =>
    page.evaluate(([a, v]) => (window as unknown as {
      clipProbe(action?: string, value?: string | boolean): { nativeWrites: string[]; browserWrites: string[] };
    }).clipProbe(a, v), [action, value] as const);

  await page.goto("http://127.0.0.1:4175");
  await page.getByRole("button", { name: "CopySession", exact: true }).click();
  await expect(page.getByRole("article").first()).toContainText("short-msg");

  return { probe, errors, longBody };
}

test("QA-FINAL-007 原生只写通道：独占拒绝不误报、失焦零调用、解锁恢复、长文保真与异步失效", async ({ page }) => {
  const { probe, errors, longBody } = await setupNativeClipboardWorkbench(page);
  const articles = page.getByRole("article");
  const shortRow = articles.nth(0);
  const longRow = articles.nth(2);

  // 1) 系统独占拒绝（nativeMode = busy），而 navigator.clipboard.writeText 故意设为静默 resolve：
  // 修复后必须走宿主通道并真实报错，绝不能误报“已复制”
  await probe("nativeMode", "busy");
  await shortRow.hover();
  await shortRow.getByRole("button", { name: "复制消息", exact: true }).click();
  await expect(shortRow.getByRole("status")).toContainText("复制失败");
  await expect(shortRow.getByRole("status")).not.toContainText("已复制");
  expect(await probe()).toEqual({ nativeWrites: [], browserWrites: [] });

  // 2) 窗口失焦拒绝（document.hasFocus() === false）：即使宿主为 ok，前端失焦门禁也阻止写入（零 IPC）
  await probe("nativeMode", "ok");
  await probe("focused", false);
  await shortRow.getByRole("button", { name: "复制消息", exact: true }).click();
  await expect(shortRow.getByRole("status")).toContainText("复制失败");
  expect(await probe()).toEqual({ nativeWrites: [], browserWrites: [] });

  // 3) 重获焦点并解除锁定后恢复正常复制，逐字节保真含首尾空白
  await probe("focused", true);
  await shortRow.getByRole("button", { name: "复制消息", exact: true }).click();
  await expect(shortRow.getByRole("status")).toHaveText("已复制");
  expect((await probe()).nativeWrites).toEqual(["  short-msg\n**bold**  "]);
  expect((await probe()).browserWrites).toEqual([]);

  // 4) 跨 64 KiB 长消息完整原文复制
  await longRow.hover();
  await longRow.getByRole("button", { name: "复制消息", exact: true }).click();
  await expect(longRow.getByRole("status")).toHaveText("已复制");
  expect((await probe()).nativeWrites.at(-1) === longBody).toBe(true);

  // 5) 异步读取末段期间切换会话，放行旧读取后零剪贴板写入
  const beforeSwitchCount = (await probe()).nativeWrites.length;
  await probe("holdDetail", true);
  await longRow.hover();
  await longRow.getByRole("button", { name: "复制消息", exact: true }).click();
  await page.getByRole("button", { name: "OtherSession", exact: true }).click();
  await expect(page.getByRole("article").first()).toContainText("other-session-text");
  await probe("holdDetail", false);
  await probe("releaseDetail");
  expect((await probe()).nativeWrites.length).toBe(beforeSwitchCount);

  // 6) 宿主返回含敏感标记的异常时界面与控制台均零泄漏
  await probe("nativeMode", "secret_err");
  const otherRow = page.getByRole("article").first();
  await otherRow.hover();
  await otherRow.getByRole("button", { name: "复制消息", exact: true }).click();
  await expect(otherRow.getByRole("status")).toContainText("复制失败");
  await expect(page.locator("body")).not.toContainText("SECRET_CLIP_SENTINEL");
  expect(errors).toEqual([]);
});

test("QA-FINAL-007 其余 8 处前端复制入口统一经公共通道区分成功与失败且不泄漏敏感信息", async ({ page }) => {
  const { probe, errors } = await setupNativeClipboardWorkbench(page);
  const button = (name: string) => page.getByRole("button", { name, exact: true });

  // #2 CodeFence 代码块：失败 -> 恢复成功
  await probe("nativeMode", "busy");
  await button("复制代码").click();
  await expect(button("复制失败，请手动复制")).toBeVisible();
  await probe("nativeMode", "ok");
  await button("复制失败，请手动复制").click();
  await expect(button("已复制")).toBeVisible();
  expect((await probe()).nativeWrites.at(-1)).toBe("const answer = 42;");

  // #3 SessionContext 工作区路径：失败可见提示 -> 恢复成功
  await button("工作区详情").click();
  const popover = page.getByRole("dialog", { name: "工作区详情" });
  await probe("nativeMode", "secret_err");
  await popover.getByRole("button", { name: "复制路径", exact: true }).click();
  await expect(popover.getByRole("status")).toContainText("复制失败");
  await probe("nativeMode", "ok");
  await popover.getByRole("button", { name: "复制失败", exact: true }).click();
  await expect(popover.getByRole("status")).toContainText("已复制路径");
  expect((await probe()).nativeWrites.at(-1)).toBe("/workspace/copy-demo");
  await page.keyboard.press("Escape");

  // #4 FileBrowser 复制路径 + #5 CodeReview 复制全文：均区分失败与成功
  await button("文件").click();
  await button("src/demo.ts").click();
  await expect(page.locator(".stage .code")).toContainText("const line1 = 1;");
  await probe("nativeMode", "busy");
  await button("复制文件路径").click();
  await expect(page.locator(".stage").getByRole("status").filter({ hasText: "复制路径失败" })).toBeVisible();
  await button("复制全文").click();
  await expect(page.locator(".stage .status-note")).toContainText("复制失败");
  await probe("nativeMode", "ok");
  await button("复制文件路径").click();
  await expect(button("复制文件路径")).toHaveAttribute("title", "已复制路径");
  expect((await probe()).nativeWrites.at(-1)).toBe("src/demo.ts");
  await button("复制全文").click();
  await expect(page.locator(".stage .status-note")).toHaveText("已复制");
  expect((await probe()).nativeWrites.at(-1)).toBe("const line1 = 1;\nconst line2 = 2;\n");

  // #6 ChildTimeline 复制已载入对话：失败 -> 恢复成功
  await button("子代理").click();
  await page.locator(".agent-browser button.agent").click();
  await probe("nativeMode", "busy");
  await button("复制已载入对话").click();
  await expect(page.locator(".stage .copy-status")).toContainText("复制失败");
  await probe("nativeMode", "ok");
  await button("复制已载入对话").click();
  await expect(page.locator(".stage .copy-status")).toHaveText("已复制已载入正文");
  expect((await probe()).nativeWrites.at(-1)).toBe("child-body-line");
  await button("关闭协作区").click();

  // #7 SessionStage 消息数据 JSON：失败可见提示 -> 恢复成功
  const rawArticle = page.locator("article").filter({ hasText: "载荷记录" });
  await rawArticle.press("Shift+F10");
  await rawArticle.getByRole("button", { name: "检查消息数据", exact: true }).press("Enter");
  await expect(page.locator(".inspect-json")).toBeVisible();
  await probe("nativeMode", "busy");
  await button("复制原始 JSON").click();
  await expect(page.locator(".stage .inspect-copy-status")).toContainText("复制失败");
  await probe("nativeMode", "ok");
  await button("复制原始 JSON").click();
  await expect(page.locator(".stage .inspect-copy-status")).toHaveText("已复制投影 JSON");
  expect((await probe()).nativeWrites.at(-1)).toContain('"u-unknown"');
  await page.keyboard.press("Escape");

  // #8 WorkbenchPanel 设置-关于复制版本 + #9 GatewayPanel 复制配对码互斥状态
  await button("设置").click();
  await button("关于").click();
  await probe("nativeMode", "secret_err");
  await button("复制信息").click();
  await expect(page.getByRole("dialog").getByRole("status")).toContainText("复制失败");
  await probe("nativeMode", "ok");
  await button("复制信息").click();
  await expect(page.getByRole("dialog").getByRole("status")).toContainText("版本信息已复制");

  await button("网关服务").click();
  await button("生成配对码").click();
  await button("复制配对码").click();
  await expect(page.getByRole("dialog").getByRole("status")).toContainText("已复制");
  await probe("nativeMode", "busy");
  await button("复制配对码").click();
  // 失败后旧成功状态必须清除，仅显示失败警报
  await expect(page.getByRole("dialog").getByRole("alert")).toContainText("复制失败");
  await expect(page.getByRole("dialog").getByRole("status")).toHaveCount(0);

  // 全程未回退浏览器静默写入，且无敏感标记泄漏
  expect((await probe()).browserWrites).toEqual([]);
  await expect(page.locator("body")).not.toContainText("SECRET_CLIP_SENTINEL");
  expect(errors).toEqual([]);
});
