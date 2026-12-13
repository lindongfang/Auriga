import { expect, test, type Page } from "@playwright/test";

async function candidate(page: Page) {
  const errors: string[] = [];
  page.on("pageerror", e => errors.push(e.message));
  page.on("console", e => { if (e.type() === "error" || e.text().includes("file-marker")) errors.push(e.type()); });
  await page.addInitScript(() => {
    const callbacks = new Map<number, (event: unknown) => void>();
    const listeners = new Map<string, number>();
    const emit = (name: string, payload: unknown) => callbacks.get(listeners.get("auriga://" + name)!)!({ payload });
    const remote = { nodeId: "R", label: "远端", status: "connected", grantedScope: "remote_client",
      connectionGeneration: 1, acceptedFeatures: [] };
    const row = { sessionId: "a", title: "Atlas", generation: "g", isRunning: false };
    const files = ["src/a.ts", "slow", "removed", "binary", "large", "blob", "@scope/a.ts", "scope/a.ts"].map(path => ({
      path, changeKind: path === "removed" ? "deleted" : "modified",
    }));
    const calls: string[] = [];
    let release: (() => void) | undefined;
    let copied = "";
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (text: string) => { copied = text; } } });
    const base = Array.from({ length: 22 }, (_, i) => "row-" + (i + 1)).join("\n");
    const content = base.replace("row-2\n", "file-marker<img src=x>\n").replace("row-19", "changed");
    const patch = "@@ -1 +1 @@\n-old\n+past\n";
    const deliver = (frame: object) => emit("server-frame", frame);
    const nativeFetch = window.fetch;
    window.fetch = async (url, init) => {
      if (!String(url).includes("/nodes/L/")) return nativeFetch(url, init);
      const text = String(url).endsWith("/new") ? "新版正文" : String(url).endsWith("/old") ? "旧版正文" : patch;
      return new Response(text);
    };
    Object.assign(window, {
      fileProbe(releaseSlow: boolean) {
        if (releaseSlow) release?.();
        return { calls, copied };
      },
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(handler: (data: unknown) => void) {
          callbacks.set(callbacks.size + 1, handler);
          return callbacks.size;
        },
        async invoke(cmd: string, args: { event: string; handler: number; nodeId?: string;
          frame: { type: string; subscriptionId: string; target: { kind: string }; requestId: string;
            command: { action: string; payload: { sessionId: string; path: string; includeBase: boolean; includeArchived?: boolean } } } }) {
          if (cmd === "plugin:event|listen") {
            listeners.set(args.event, args.handler);
            return args.handler;
          }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { ...remote, nodeId: "L", grantedScope: "local_owner", connected: true };
          if (cmd === "desktop_remote_nodes_list") return [];
          const f = args.frame;
          if (f.type !== "command") return;
          const { action, payload } = f.command;
          calls.push(action);
          const { sessionId, path } = payload;
          const data = action === "session_list" ? { sessions: payload.includeArchived
            ? [{ ...row, archived: true, title: "Stored", sessionId: "arch" }]
            : [row, { ...row, title: "Other", sessionId: "b" }] }
            : action === "session_history_page" ? { sessionId, generation: "g", persistedWatermarkSeq: 1,
              nextCursorTurn: null, hasWriteGap: false, items: [{ itemKey: "diff", kind: "file_diff", text: "",
                turnIndex: 1, stamp: { generation: "g", eventSeq: 1, anchorSeq: 1 },
                fileDiff: { files: [{ path: "src/a.ts", preview: "", kind: "update", truncated: true, diffBlobId: "df" }] } }] }
            : action === "session_subagents_list" ? { sessionId, generation: "g", subagents: [] }
            : action === "workspace_files_list" ? { sessionId, files, truncated: true }
            : { sessionId, path, isBinary: path === "binary", exceedsSizeLimit: path === "large",
              ...(path === "blob" ? { contentBlobId: "new", baseContentBlobId: "old" } :
              { content: path === "removed" ? "" : path === "slow" ? "late" : content,
                baseContent: payload.includeBase ? base : null }) };
          const reply = () => deliver({ type: "command_result", requestId: f.requestId,
            outcome: { status: "ok", response: { action, data } } });
          if (path === "slow") release = reply;
          else reply();
        },
      },
    });
  });
  await page.goto("http://127.0.0.1:4175");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  await button("管理会话").click();
  await button("Atlas").click();
  await expect(button("跟随")).toBeVisible();
  const probe = (release = false) => page.evaluate(r => (window as Window & {
    fileProbe(release: boolean): { calls: string[]; copied: string }
  }).fileProbe(r), release);
  const stage = page.locator(".stage");
  const open = async (tab = "文件") => {
    if (page.viewportSize()!.width < 640) {
      await button("打开协作区").click();
      await stage.getByRole("button", { name: tab, exact: true }).click();
    } else await button(tab).click();
  };
  return { open, button, errors, probe, stage };
}

for (const width of [1280, 390]) test.describe(String(width), () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });

  test("VFIL-001 切换文件、读取双源和限制", async ({ page }) => {
    const { open, button, probe, errors, stage } = await candidate(page);
    expect((await probe()).calls).not.toContain("workspace_files_list");
    await open();
    await expect(stage).toContainText("清单已截断");
    const filter = page.getByLabel("筛选文件");
    await filter.fill("src");
    await expect(button("slow")).toHaveCount(0);
    await filter.fill("");
    await button("slow").click();
    await button("src/a.ts").click();
    await probe(true);
    await expect(stage.locator(".code")).toContainText("file-marker<img src=x>");
    await expect(stage.locator("img")).toHaveCount(0);
    await button("binary").click();
    await expect(stage).toContainText("二进制");
    await button("large").click();
    await expect(stage).toContainText("512 KiB");
    await button("blob").click();
    await button("Split").click();
    await expect(stage.locator(".code")).toContainText("新版正文");
    await expect(stage.locator(".code")).toContainText("旧版正文");
    expect(errors).toEqual([]);
  });

  test("VFIL-002 快照与实时差异导航", async ({ page }) => {
    const { open, button, probe, errors, stage } = await candidate(page);
    await open("变更");
    await stage.locator("summary").click();
    await button("审阅快照").click();
    await expect(stage).toContainText("历史轮次快照");
    await expect(stage.locator(".code")).toContainText("past");
    expect((await probe()).calls.some(c => c.startsWith("workspace_"))).toBe(false);
    await page.keyboard.press("Escape");
    await expect(button("审阅快照")).toBeFocused();
    await button("关闭协作区").click();
    await open();
    await button("src/a.ts").click();
    await button("Split").click();
    await button("下一处变更").click();
    await expect(stage.locator(".hit")).toContainText("file-marker");
    await button("下一处变更").click();
    await expect(stage.locator(".hit")).toContainText("changed");
    await button("展开上下文").click();
    await expect(stage.locator(".code")).toContainText("row-10");
    await button("换行").click();
    await expect(stage.locator(".wrap")).toBeVisible();
    await button("页内搜索").click();
    await page.getByLabel("查找代码").fill("row-10");
    await expect(stage.locator(".hit")).toContainText("row-10");
    await button("removed").click();
    await button("文件已删除，查看旧版差异").click();
    await expect(stage.locator(".code")).toContainText("row-1");
    await expect(stage.locator(".code button[aria-label]")).toHaveCount(0);
    expect(errors).toEqual([]);
  });

  test("VFIL-003 文件名保留首个 @，归档只能查看", async ({ page }) => {
    const { open, button, stage, errors } = await candidate(page);
    await open();
    await button("@scope/a.ts").click();
    await button("新版第 2 行").click();
    await button("引用回对话").click();
    await button("@@scope/a.ts:L2").click();
    await expect(button("@scope/a.ts")).toHaveAttribute("aria-current", "true");
    await expect(stage.locator(".chosen")).toHaveCount(1);
    await button("关闭协作区").click();
    await button("返回列表").click();
    await button("Other").click();
    await expect(page.getByLabel("消息正文")).toHaveValue("");
    await expect(button("@@scope/a.ts:L2")).toHaveCount(0);
    await button("返回列表").click();
    await button("已归档").click();
    await button("Stored").click();
    await open();
    await button("src/a.ts").click();
    await button("新版第 2 行").click();
    await expect(button("引用回对话")).toBeDisabled();
    await expect(button("引用整份文件")).toBeDisabled();
    await expect(page.getByLabel("消息正文")).toHaveCount(0);
    expect(errors).toEqual([]);
  });

  test("VFIL-003 选区、复制、引用和逐层返回", async ({ page }) => {
    const { open, button, probe, stage, errors } = await candidate(page);
    const input = page.getByLabel("消息正文");
    await input.fill("draft");
    await open();
    await button("src/a.ts").click();
    await button("新版第 5 行").click();
    await expect(stage).toContainText("@src/a.ts:L5");
    await button("新版第 2 行").click({ modifiers: ["Shift"] });
    await button("复制选区").click();
    expect((await probe()).copied).toBe("file-marker<img src=x>\nrow-3\nrow-4\nrow-5");
    await page.getByLabel("追问问题").fill("explain");
    await button("追问选区").click();
    await expect(input).toHaveValue("draft\nexplain");
    await expect(input).toBeFocused();
    await button("@src/a.ts:L2-L5").click();
    await expect(stage.locator(".chosen")).toHaveCount(4);
    await button("Split").click();
    await stage.locator(".del span").first().click();
    await expect(stage).toContainText("@src/a.ts:L2-L5");
    await button("页内搜索").click();
    await page.getByLabel("筛选文件").focus();
    await page.keyboard.press("Escape");
    await expect(page.getByLabel("查找代码")).toHaveCount(0);
    await expect(stage).toContainText("@src/a.ts:L2-L5 · 4 行");
    await button("关闭协作区").focus();
    await page.keyboard.press("Escape");
    await expect(stage.locator(".chosen")).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(button("src/a.ts")).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(button("@src/a.ts:L2-L5")).toBeFocused();
    expect((await probe()).calls).not.toContain("session_prompt");
    expect(errors).toEqual([]);
  });
});
