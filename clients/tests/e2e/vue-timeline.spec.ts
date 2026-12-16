import { expect, test, type Page } from "@playwright/test";

async function open(page: Page, large = false) {
  const errors: string[] = [];
  page.on("console", msg => { if (msg.type() === "error") errors.push(msg.type()); });
  page.on("pageerror", error => errors.push(error.message));
  await page.addInitScript(big => {
    const handlers = new Map<number, (event: unknown) => void>();
    const events = new Map<string, number>();
    function emit(name: string, payload: unknown) { handlers.get(events.get("auriga://" + name)!)!({ payload }); }
    const remote = { nodeId: "R", label: "远程", connectionGeneration: 1, status: "connected",
      grantedScope: "remote_client", acceptedFeatures: [] };
    const rows = ["A", "B"].map(id => ({ sessionId: id, generation: "g", title: id, isRunning: id === "A" }));
    const streams = new Map<string, { subscriptionId: string; connectionGeneration: number }>();
    const calls: string[] = [];
    let seq = 200;
    let copied = "";
    let reject = false;
    let delayed = false;
    let resume: (() => void) | undefined;
    const md = "# Title\r\n\r\n- **bold**\n- *italic*\n\n> quote\n\nA|B\n---|---\na|b\n\n" +
      "<img src=x onerror=alert(1)> <script>throw Error()</script> [safe](https://example.org) http://example.org\n" +
      "[js](javascript:bad) [data](data:bad) [vb](vbscript:bad) [file](file:bad) `inline`\n\n```ts\nconst n = 1;";
    // 长历史首屏为最近十轮，每轮 11 项。更早的第 0 轮有 30 项。
    const turn = (n: number) => big ? Math.max(0, Math.ceil((n - 30) / 11)) : n;
    const item = (n: number, text: string, kind = "assistant_message") => ({
      itemKey: "k" + n, kind, text, turnIndex: turn(n), mergeMode: "replace", isComplete: false,
      stamp: { generation: "g", eventSeq: n, anchorSeq: n },
    });
    function history(id: string, older: boolean) {
      const items = big ? Array.from({ length: older ? 30 : 110 }, (_, i) => {
        const n = older ? i + 1 : i + 31;
        return item(n, "row-" + n + " " + "variable ".repeat(1 + n % 9));
      }) : id === "A" ? [
        item(1, md),
        { ...item(2, "reasoning text", "reasoning_block"), isComplete: true },
        { ...item(3, "tool output", "tool_call"), isComplete: true },
        { ...item(4, "", "approval_card"), approvalCard: { approvalId: "p", toolName: "tool", status: "pending" } },
        { ...item(5, "", "elicitation_card"), elicitationCard: { elicitationId: "q", questions: [{}], status: "pending" } },
      ] : [item(1, "B-only")];
      return { sessionId: id, generation: "g", items, boundarySeq: seq, persistedWatermarkSeq: seq, hasWriteGap: false,
        firstTurn: items[0]!.turnIndex, lastTurn: items.at(-1)!.turnIndex, firstTurnComplete: true, lastTurnComplete: true,
        nextCursorTurn: big && !older ? 0 : null, nextContinuation: null };
    }
    function deliver(frame: object, connectionGeneration: number) {
      emit("remote-server-frame", { nodeId: "R", connectionGeneration, frame });
    }
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: {
      async writeText(text: string) { if (reject) throw Error(); copied = text; },
    } });
    Object.assign(window, {
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(handler: (event: unknown) => void) {
          handlers.set(handlers.size + 1, handler);
          return handlers.size;
        },
        async invoke(cmd: string, args: { event: string; handler: number; connectionGeneration: number;
          frame: { type: string; subscriptionId: string; target: { kind: string; streamId: string };
            command: { action: string; payload: { sessionId: string; cursorTurn: number | null } }; requestId: string } }) {
          if (cmd === "plugin:event|listen") { events.set(args.event, args.handler); return args.handler; }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { ...remote, nodeId: "L", grantedScope: "local_admin", connected: true };
          if (cmd === "desktop_remote_nodes_list") return [remote];
          const f = args.frame;
          if (f.type === "subscribe") {
            if (f.target.kind === "cursor_stream") {
              streams.set(f.target.streamId, { subscriptionId: f.subscriptionId, connectionGeneration: args.connectionGeneration });
              calls.push("follow-" + f.target.streamId);
            }
            return;
          }
          if (f.type === "unsubscribe") { calls.push("stop"); return; }
          const { action, payload } = f.command;
          calls.push(action);
          const data = action === "session_list" ? { sessions: rows }
            : action === "session_subagents_list" ? { sessionId: payload.sessionId, generation: "g", subagents: [] }
            : history(payload.sessionId, payload.cursorTurn != null);
          const reply = () => deliver({ type: "command_result", requestId: f.requestId,
            outcome: { status: "ok", response: { action, data } } }, args.connectionGeneration);
          if (delayed && action === "session_list") resume = reply;
          else reply();
        },
      },
      timelineProbe(mode: string, key: number, text: string) {
        if (mode === "reject") reject = true;
        if (mode === "offline") emit("remote-node-state", { ...remote, status: "disconnected" });
        if (mode === "online") {
          delayed = true;
          emit("remote-node-state", { ...remote, connectionGeneration: 2 });
        }
        if (mode === "ready") { delayed = false; resume!(); }
        if (mode === "append" || mode === "replace") deliver({ type: "stream_delta", subscriptionId: streams.get("A")?.subscriptionId,
          frame: { streamId: "A", mergeMode: mode, stamp: { generation: "g", eventSeq: ++seq, anchorSeq: key },
            delta: { itemKey: "k" + key, kind: "assistant_message", textDelta: text, isComplete: false, turnIndex: turn(key) } } }, streams.get("A")!.connectionGeneration);
        return { calls, copied };
      },
    });
  }, large);
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const probe = (mode = "", key = 1, text = "") => page.evaluate(([m, k, t]) =>
    (window as Window & { timelineProbe?: (mode: string, key: number, text: string) =>
      { calls: string[]; copied: string } }).timelineProbe!(String(m), Number(k), String(t)), [mode, key, text]);
  await page.goto("http://127.0.0.1:4175");
  await expect(button("切换节点")).toContainText("远程");
  await button("A").click();
  await expect(page.locator(".chat-resume-hint")).toBeVisible();
  return { button, probe, errors };
}

for (const viewport of [{ width: 1280, height: 800 }, { width: 390, height: 600 }]) {
  test.describe(String(viewport.width), () => {
    test.use({ viewport });
    test.afterEach(async ({ page }) => {
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    });

    test("VTLM-007 安全 Markdown、过程卡与复制", async ({ page }) => {
      const { probe, button, errors } = await open(page);
      await expect(page.locator("article h1")).toHaveText("Title");
      await expect(page.locator("article li")).toHaveCount(2);
      await expect(page.locator("article td")).toHaveCount(2);
      await expect(page.locator("article blockquote")).toContainText("quote");
      await expect(page.locator("article img, article script, article [onerror]")).toHaveCount(0);
      await expect(page.locator("article a")).toHaveCount(2);
      await expect(page.locator("article a:not([href^='http'])")).toHaveCount(0);
      await expect(page.locator("article .tok-kw")).toHaveText("const");
      await expect(page.getByText("输出中…")).toBeVisible();
      await button("复制代码").click();
      await expect(button("已复制")).toBeVisible();
      expect((await probe("reject")).copied).toBe("const n = 1;");
      await button("已复制").click();
      await expect(button("复制失败，请手动复制")).toBeVisible();
      await probe("append", 1, "\n```");
      await expect(page.getByText("输出中…")).toHaveCount(0);
      for (const [i, text] of ["reasoning text", "tool output"].entries()) {
        const card = page.locator("details").nth(i);
        await card.locator("summary").click();
        await expect(card.getByText(text)).toBeVisible();
        await card.locator("summary").click();
        await expect(card.getByText(text)).toBeHidden();
      }
      await expect(page.locator(".notice")).toContainText("待审批 1 · 待回答 1");
      expect((await probe()).calls).toEqual(["session_list", "session_history_page", "session_subagents_list", "follow-A"]);
      expect(errors).toEqual([]);
    });

    test("VTLM-008 后台跟随、重连与停止", async ({ page }) => {
      const { button, probe, errors } = await open(page);
      if (viewport.width === 390) await button("返回列表").click();
      await button("B").click();
      await button("工作区详情").click();
      await expect(button("跟随")).toBeVisible();
      expect((await probe("replace", 1, "background")).calls).not.toContain("follow-B");
      await expect(page.locator("article")).toHaveText(/B-only/);
      await button("跟随").click();
      await page.keyboard.press("Escape");
      if (viewport.width === 390) await button("返回列表").click();
      await button("A").click();
      await expect(page.getByText("background")).toBeVisible();
      const before = (await probe("offline")).calls;
      await expect(page.locator("article")).toHaveCount(0);
      await probe("online");
      await expect.poll(async () => (await probe()).calls.filter(c => c === "session_list").length).toBe(2);
      expect((await probe()).calls.filter(c => c === "session_history_page")).toHaveLength(2);
      await probe("ready");
      await expect.poll(async () => (await probe()).calls.filter(c => c.startsWith("follow")).length).toBe(4);
      expect(before.filter(c => c.startsWith("follow"))).toEqual(["follow-A", "follow-B"]);
      await button("A").click();
      await probe("replace", 1, "current");
      await expect(page.getByText("current")).toBeVisible();
      await button("工作区详情").click();
      await button("停止跟随").click();
      await page.keyboard.press("Escape");
      await probe("replace", 1, "obsolete");
      await expect(page.getByText("current")).toBeVisible();
      expect((await probe()).calls.at(-1)).toBe("stop");
      expect(errors).toEqual([]);
    });

    test("VTLM-009 长历史、变高锚点与跟底", async ({ page }) => {
      const { button, probe, errors } = await open(page, true);
      const box = page.locator(".reader");
      const articles = page.locator("article");
      const bottom = () => box.evaluate(el => el.scrollHeight - el.clientHeight - el.scrollTop);
      await expect(articles).toHaveCount(80);
      await expect.poll(bottom).toBeLessThan(3);
      await probe("append", 141, "row-141");
      await expect(articles.last()).toContainText("row-141");
      await expect.poll(bottom).toBeLessThan(3);
      await button("上一组消息").click();
      await expect(articles.first()).toContainText("row-31");
      const before = page.locator("article").filter({ hasText: "row-31 " });
      const y = (await before.boundingBox())!.y;
      await button("加载更早消息").click();
      await expect(articles.first()).toContainText("row-1 ");
      expect(Math.abs((await before.boundingBox())!.y - y)).toBeLessThan(2);
      await box.evaluate(el => { el.scrollTop = 630; });
      await expect(button("回到最新")).toBeVisible();
      const anchor = () => box.evaluate(el => {
        const top = el.getBoundingClientRect().top;
        const row = [...el.querySelectorAll("article")].find(r => r.getBoundingClientRect().bottom > top)!;
        return { text: row.textContent, y: row.getBoundingClientRect().top - top };
      });
      const original = await anchor();
      await probe("append", 142, "row-142");
      await probe("replace", 1, "taller ".repeat(300));
      await expect(articles.first()).toContainText("taller");
      const adjusted = await anchor();
      expect(adjusted.text).toBe(original.text);
      expect(Math.abs(adjusted.y - original.y)).toBeLessThanOrEqual(1);
      console.log("VTLM-009", { mounted: await articles.count(), offset: adjusted.y - original.y });
      await button("下一组消息").click();
      await button("回到最新").click();
      await probe("append", 143, "row-143");
      await expect(articles.last()).toContainText("row-143");
      await expect.poll(bottom).toBeLessThan(3);
      await expect(articles).toHaveCount(80);
      expect(errors).toEqual([]);
    });
  });
}
