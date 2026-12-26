import { expect, test, type Page } from "@playwright/test";
import { openAgentSession } from "../support/agent-session";
import { gateItems } from "../support/gate-data";

const assistant = (text: string) => ({ kind: "assistant_message", text });

async function checkParserIsolation(page: Page) {
  const marker = "**合成目标** [正常链接](https://example.invalid) [危险链接](javascript:bad)";
  const text = marker + "\n<img src=x onerror=alert(1)> <script>throw Error()</script>";
  const root = [assistant("**前一条**"), assistant(text), assistant("`后一条`"),
    { kind: "approval_card", text: "echo demo", approvalCard: gateItems()[0].approvalCard }];
  const { errors, button, probe } = await openAgentSession(page, "daylight", false, [], { root, agents: [], children: {} });
  const messages = page.locator(".reader article .prose");
  const target = messages.nth(1);
  const gate = page.locator(".reader .decision");
  const checkNeighbors = async () => {
    await expect(messages).toHaveCount(3);
    await expect(messages.first().locator("strong", { hasText: "前一条" })).toBeVisible();
    await expect(messages.last().locator("code", { hasText: "后一条" })).toBeVisible();
    await expect(gate.getByText("echo demo")).toBeVisible();
    await expect(gate.getByRole("button", { name: "取消本轮" })).toBeEnabled();
    await expect(page.locator(".notice")).toContainText("待审批 1");
    await expect(page.locator(".reader img,.reader script,.reader [onerror]")).toHaveCount(0);
  };
  await checkNeighbors();
  await expect(target.locator("strong")).toHaveText("合成目标");
  await expect(target.locator("a")).toHaveAttribute("href", "https://example.invalid");

  // 只在真实 parseSafeInlineNodes 分词这一行时抛一次，其他消息与 Vue 的回退路径保持原样。
  const replacement = text + "\n新增尾行";
  const fault = await page.evaluateHandle(({ marker, replacement }) => {
    const original = String.prototype.matchAll;
    let throws = 0;
    String.prototype.matchAll = function (this: string, pattern: RegExp) {
      if (String(this) === marker && pattern instanceof RegExp && pattern.source.includes("javascript|data|vbscript|file")) {
        String.prototype.matchAll = original;
        throws++;
        throw new Error("VTLM-001");
      }
      return original.call(this, pattern);
    };
    (window as typeof window & { cardUpdate(index: number, change: object): void })
      .cardUpdate(1, { kind: "assistant_message", textDelta: replacement });
    return () => ({ throws, restored: String.prototype.matchAll === original });
  }, { marker, replacement });
  await expect(target.locator(":scope > span")).toBeVisible();
  expect(await fault.evaluate(read => read())).toEqual({ throws: 1, restored: true });
  await fault.dispose();
  expect(await target.textContent()).toBe(replacement);
  await expect(target.locator("*")).toHaveCount(1);
  await checkNeighbors();
  const rows = page.locator(".reader article");
  for (const [index, text] of [[0, "**前一条**"], [2, "`后一条`"]] as const) {
    await rows.nth(index).getByLabel("复制消息").click();
    expect((await probe()).copied).toBe(text);
  }
  await button("定位待办").click();
  await expect(gate).toBeFocused();
  await button("更多选项").click();
  await expect(button("总是拒绝")).toBeEnabled();
  await button("收起选项").click();
  await checkNeighbors();
  expect((await probe()).calls).toEqual(["session_list/", "session_history_page/", "session_subagents_list/"]);
  expect(errors).toEqual([]);
}

async function open(page: Page, large = false, shared = false) {
  const errors: string[] = [];
  page.on("console", msg => { if (msg.type() === "error") errors.push(msg.type()); });
  page.on("pageerror", error => errors.push(error.message));
  await page.addInitScript(({ big, shared }) => {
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
    const keyFor = (n: number) => shared && (n === 31 || n === 32) ? "shared" : "k" + n;
    const item = (n: number, text: string, kind = "assistant_message") => ({
      itemKey: keyFor(n), kind, text, turnIndex: turn(n), mergeMode: "replace", isComplete: false,
      stamp: { generation: "g", eventSeq: n, anchorSeq: n },
    });
    function history(id: string, older: boolean) {
      const items = big ? Array.from({ length: older ? 30 : 110 }, (_, i) => {
        const n = older ? i + 1 : i + 31;
        if (keyFor(n) === "shared") return item(n, "history");
        return item(n, "row-" + n + " " + "variable ".repeat(1 + n % 9));
      }) : id === "A" ? [
        item(1, md),
        { ...item(2, "reasoning text", "reasoning_block"), isComplete: true },
        { ...item(3, "tool output", "tool_call"), isComplete: true },
        { ...item(4, "", "approval_card"), approvalCard: { approvalId: "p", toolName: "tool", status: "pending" } },
        { ...item(5, "", "elicitation_card"), elicitationCard: { elicitationId: "q", questions: [{}], status: "pending" } },
        {
          ...item(6, "非文本载荷摘要", "unknown"),
          isComplete: true,
          payloadRawBytes: 512,
        },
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
            delta: { itemKey: keyFor(key), kind: "assistant_message", textDelta: text, isComplete: false, turnIndex: turn(key) } } }, streams.get("A")!.connectionGeneration);
        return { calls, copied };
      },
    });
  }, { big: large, shared });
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

    test("VTLM-001 单条解析异常回退原文，同屏前后消息和待审批卡仍可用", async ({ page }) => {
      await checkParserIsolation(page);
    });

    test("VTLM-001 真实消息组件的五种代码围栏与未闭合提示", async ({ page }) => {
      const root = ["sh\ncurl https://example.invalid/#id # text", "css\ncolor: #abc", "python\nimport sys",
        "rust\nfn f() {}", "ts\nconst x = 2"].map(code => assistant("```" + code));
      const { errors } = await openAgentSession(page, "daylight", false, [], { root, agents: [], children: {} });
      const blocks = page.locator(".reader article .fence");
      await expect(blocks.locator(".lang")).toHaveText(["sh", "css", "python", "rust", "ts"]);
      await expect(blocks.locator(".streaming")).toHaveCount(5);
      await expect(blocks.first().locator(".tok-plain")).toContainText("https://example.invalid/#id");
      await expect(blocks.locator(".tok-cmt")).toHaveText("# text");
      await expect(blocks.nth(1).locator(".tok-num")).toHaveText("#abc");
      await expect(blocks.locator(".tok-kw")).toHaveText(["curl", "import", "fn", "const"]);
      expect(errors).toEqual([]);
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
      // VTLM-007 补充：非文本结构条目类型明确展示，且原始结构数据完整保留不降级丢弃
      const rawArticle = page.locator("article").filter({ hasText: "非文本载荷摘要" });
      await expect(rawArticle.locator(".kind-label")).toHaveText("其他记录");
      await rawArticle.press("Shift+F10");
      await rawArticle.getByRole("button", { name: "检查消息数据", exact: true }).press("Enter");
      await expect(page.locator(".inspect-json")).toBeVisible();
      const rawJson = JSON.parse((await page.locator(".inspect-json").textContent()) ?? "{}");
      expect(rawJson).toMatchObject({
        kind: "unknown",
        text: "非文本载荷摘要",
        payloadRawBytes: 512,
      });
      await page.keyboard.press("Escape");
      expect((await probe()).calls).toEqual(["session_list", "session_history_page", "session_subagents_list", "follow-A"]);
      expect(errors).toEqual([]);
    });

    test("VTLM-002 摘要零订阅、归档禁跟随、运行异代延迟首屏与跨节点同名隔离", async ({ page }) => {
      const errors: string[] = [];
      page.on("console", msg => { if (msg.type() === "error") errors.push(msg.text()); });
      page.on("pageerror", err => errors.push(err.message));
      await page.addInitScript(() => {
        const handlers = new Map<number, (event: unknown) => void>();
        const events = new Map<string, number>();
        const emit = (name: string, payload: unknown) => handlers.get(events.get("auriga://" + name)!)?.({ payload });
        const follows: { node: string; streamId: string; cursor: unknown; subId: string }[] = [];
        let delayRun = true;
        const releaseRun: (() => void)[] = [];
        const localSessions = [
          { sessionId: "same-s", generation: "summary-g0", title: "运行异代会话", isRunning: true, archived: false },
          { sessionId: "normal-s", generation: "gN", title: "普通会话", isRunning: false, archived: false },
        ];
        const archivedSessions = [
          { sessionId: "arch-s", generation: "gA", title: "已归档会话", isRunning: false, archived: true },
        ];
        const remoteSessions = [
          { sessionId: "same-s", generation: "gR", title: "远端同名会话", isRunning: true, archived: false },
        ];
        const send = (node: "L" | "R", frame: object) => {
          if (node === "L") emit("server-frame", frame);
          else emit("remote-server-frame", { nodeId: "R", connectionGeneration: 1, frame });
        };
        Object.assign(window, {
          isTauri: true,
          __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
          __TAURI_INTERNALS__: {
            transformCallback(fn: (e: unknown) => void) { handlers.set(handlers.size + 1, fn); return handlers.size; },
            async invoke(cmd: string, args: Record<string, unknown>) {
              if (cmd === "plugin:event|listen") { events.set(String(args["event"]), Number(args["handler"])); return args["handler"]; }
              if (cmd === "plugin:event|unlisten" || cmd === "desktop_probe_remote_connections") return;
              if (cmd === "plugin:window|is_maximized") return false;
              if (cmd === "desktop_bootstrap_state") {
                return { nodeId: "L", connected: true, protocolVersion: 1, productVersion: "1", grantedScope: "local_owner", acceptedFeatures: [] };
              }
              if (cmd === "desktop_remote_nodes_list") {
                return [{ nodeId: "R", label: "远端R", connectionGeneration: 1, status: "connected", grantedScope: "remote_client", acceptedFeatures: [] }];
              }
              const node: "L" | "R" = cmd === "desktop_remote_send_frame" ? "R" : "L";
              const f = args["frame"] as Record<string, unknown>;
              if (f["type"] === "subscribe") {
                const t = f["target"] as Record<string, unknown>;
                if (t["kind"] === "cursor_stream") {
                  follows.push({ node, streamId: String(t["streamId"]), cursor: t["resumeCursor"] ?? null, subId: String(f["subscriptionId"]) });
                }
                return;
              }
              if (f["type"] !== "command") return;
              const c = f["command"] as { action: string; payload?: Record<string, unknown> };
              const reqId = String(f["requestId"]);
              const ok = (data: object) => send(node, { type: "command_result", requestId: reqId, outcome: { status: "ok", response: { action: c.action, data } } });
              if (c.action === "session_list") {
                ok({ sessions: c.payload?.["includeArchived"] ? archivedSessions : (node === "R" ? remoteSessions : localSessions) });
              } else if (c.action === "session_subagents_list") {
                const sid = String(c.payload?.["sessionId"]);
                const gen = node === "R" ? "gR" : sid === "same-s" ? "history-g1" : sid === "arch-s" ? "gA" : "gN";
                const run = () => ok({ sessionId: sid, generation: gen, subagents: [] });
                if (node === "L" && sid === "same-s" && delayRun) releaseRun.push(run);
                else run();
              } else if (c.action === "session_history_page") {
                const sid = String(c.payload?.["sessionId"]);
                const gen = node === "R" ? "gR" : sid === "same-s" ? "history-g1" : sid === "arch-s" ? "gA" : "gN";
                const run = () => ok({
                  sessionId: sid, generation: gen, boundarySeq: 10, persistedWatermarkSeq: 10, hasWriteGap: false,
                  firstTurn: 1, lastTurn: 1, firstTurnComplete: true, lastTurnComplete: true, nextCursorTurn: null, nextContinuation: null,
                  items: [{ itemKey: "k1", kind: "assistant_message", text: `${node}-${sid}-init`, turnIndex: 1, mergeMode: "replace", isComplete: true, stamp: { generation: gen, eventSeq: 10, anchorSeq: 1 } }],
                });
                if (node === "L" && sid === "same-s" && delayRun) releaseRun.push(run);
                else run();
              } else ok({});
            },
          },
          vtlm002: {
            follows,
            releaseRun() { delayRun = false; const q = releaseRun.splice(0); q.forEach(fn => fn()); },
            pushBg(text: string, seq: number) {
              const sub = follows.find(x => x.node === "L" && x.streamId === "same-s")!;
              send("L", { type: "stream_delta", subscriptionId: sub.subId, frame: { streamId: "same-s", mergeMode: "append", stamp: { generation: "history-g1", eventSeq: seq, anchorSeq: 1 }, delta: { itemKey: "k1", kind: "assistant_message", turnIndex: 1, textDelta: text, isComplete: false } } });
            },
          },
        });
      });
      await page.goto("http://127.0.0.1:4175");
      const button = (name: string) => page.getByRole("button", { name, exact: true });
      const getFollows = () => page.evaluate(() => (window as unknown as { vtlm002: { follows: { node: string; streamId: string; cursor: unknown }[] } }).vtlm002.follows);

      // 停留摘要页：零 cursor_stream 订阅
      expect(await getFollows()).toHaveLength(0);

      // 归档会话：不可自动跟随，且详情中无「跟随」入口
      await button("归档").click();
      await button("已归档会话").click();
      await expect(page.getByText("L-arch-s-init")).toBeVisible();
      await button("工作区详情").click();
      await expect(button("跟随")).toHaveCount(0);
      await page.keyboard.press("Escape");
      expect(await getFollows()).toHaveLength(0);

      // 回到活动列表，打开运行会话（摘要代际 summary-g0 与历史代际 history-g1 不同，首屏延迟期间零订阅）
      if (viewport.width === 390) await button("返回列表").click();
      await button("目录").click();
      await button("运行异代会话").click();
      expect(await getFollows()).toHaveLength(0);
      await page.evaluate(() => (window as unknown as { vtlm002: { releaseRun(): void } }).vtlm002.releaseRun());
      await expect(page.getByText("L-same-s-init")).toBeVisible();
      await expect.poll(async () => (await getFollows()).length).toBe(1);
      expect((await getFollows())[0]).toMatchObject({ node: "L", streamId: "same-s", cursor: { generation: "history-g1", lastEventSeq: 10 } });

      // 切换到远端同名会话，后台 L 追加增量不污染远端前台；切回 L 不重复订阅且已看到后台更新
      if (viewport.width === 390) await button("返回列表").click();
      await button("切换节点").click();
      await page.locator(".node-popover").getByRole("region", { name: "远端R", exact: true }).getByRole("button", { name: "远端R", exact: true }).click();
      await button("远端同名会话").click();
      await expect(page.getByText("R-same-s-init")).toBeVisible();
      await page.evaluate(() => (window as unknown as { vtlm002: { pushBg(t: string, s: number): void } }).vtlm002.pushBg("-BG11", 11));
      await expect(page.locator("body")).not.toContainText("-BG11");
      if (viewport.width === 390) await button("返回列表").click();
      await button("切换节点").click();
      await page.locator(".node-popover").getByRole("region", { name: "本机", exact: true }).getByRole("button", { name: "本机", exact: true }).click();
      await button("运行异代会话").click();
      await expect(page.getByText("L-same-s-init-BG11")).toBeVisible();
      expect((await getFollows()).filter(f => f.node === "L")).toHaveLength(1);
      expect(errors).toEqual([]);
    });

    test("VTLM-005 换代重建、异常中断脱敏提示与显式重读恢复", async ({ page }) => {
      const consoleLogs: string[] = [];
      page.on("console", msg => consoleLogs.push(msg.text()));
      page.on("pageerror", err => consoleLogs.push(err.message));
      const secretMarker = "VTLM005_ERR_AAA_BBB_000";
      await page.addInitScript((marker: string) => {
        const handlers = new Map<number, (event: unknown) => void>();
        const events = new Map<string, number>();
        const emit = (name: string, payload: unknown) => handlers.get(events.get("auriga://" + name)!)?.({ payload });
        const follows: { subId: string; cursor: unknown }[] = [];
        let historyCalls = 0;
        let mode: "g1" | "g2_delay" | "g2_fail" | "recover_ok" = "g1";
        const g2Pending: Array<() => void> = [];
        let staleOlderPending: (() => void) | undefined;
        const makePage = (gen: string, seq: number, text: string, nextCursorTurn: number | null = null) => ({
          sessionId: "s", generation: gen, boundarySeq: seq, persistedWatermarkSeq: seq, hasWriteGap: false,
          firstTurn: 1, lastTurn: 1, firstTurnComplete: true, lastTurnComplete: true, nextCursorTurn, nextContinuation: null,
          items: [{ itemKey: "k1", kind: "assistant_message", text, turnIndex: 1, mergeMode: "replace", isComplete: true, stamp: { generation: gen, eventSeq: seq, anchorSeq: 1 } }],
        });
        Object.assign(window, {
          isTauri: true,
          __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
          __TAURI_INTERNALS__: {
            transformCallback(fn: (e: unknown) => void) { handlers.set(handlers.size + 1, fn); return handlers.size; },
            async invoke(cmd: string, args: Record<string, unknown>) {
              if (cmd === "plugin:event|listen") { events.set(String(args["event"]), Number(args["handler"])); return args["handler"]; }
              if (cmd === "plugin:event|unlisten" || cmd === "desktop_probe_remote_connections") return;
              if (cmd === "plugin:window|is_maximized") return false;
              if (cmd === "desktop_bootstrap_state") {
                return { nodeId: "L", connected: true, protocolVersion: 1, productVersion: "1", grantedScope: "local_owner", acceptedFeatures: [] };
              }
              if (cmd === "desktop_remote_nodes_list") return [];
              const f = args["frame"] as Record<string, unknown>;
              if (f["type"] === "subscribe") {
                const t = f["target"] as Record<string, unknown>;
                if (t["kind"] === "cursor_stream") {
                  const subId = String(f["subscriptionId"]);
                  follows.push({ subId, cursor: t["resumeCursor"] ?? null });
                  // G2/3 续订后立刻按请求游标回放 4，再推 5
                  const cursor = t["resumeCursor"] as { generation?: string; lastEventSeq?: number } | null;
                  if (cursor?.generation === "g2" && cursor.lastEventSeq === 3) {
                    emit("server-frame", { type: "stream_delta", subscriptionId: subId, frame: { streamId: "s", mergeMode: "append", stamp: { generation: "g2", eventSeq: 4, anchorSeq: 1 }, delta: { itemKey: "k1", kind: "assistant_message", turnIndex: 1, textDelta: "-4", isComplete: false } } });
                    emit("server-frame", { type: "stream_delta", subscriptionId: subId, frame: { streamId: "s", mergeMode: "append", stamp: { generation: "g2", eventSeq: 5, anchorSeq: 1 }, delta: { itemKey: "k1", kind: "assistant_message", turnIndex: 1, textDelta: "-5", isComplete: false } } });
                  }
                }
                return;
              }
              if (f["type"] !== "command") return;
              const c = f["command"] as { action: string; payload?: Record<string, unknown> };
              const reqId = String(f["requestId"]);
              const ok = (data: object) => emit("server-frame", { type: "command_result", requestId: reqId, outcome: { status: "ok", response: { action: c.action, data } } });
              const err = () => emit("server-frame", { type: "command_result", requestId: reqId, outcome: { status: "err", category: "internal_unavailable", message: marker } });
              if (c.action === "session_list") ok({ sessions: [{ sessionId: "s", generation: "g1", title: "重置会话", isRunning: true, archived: false }] });
              else if (c.action === "session_subagents_list") {
                const g = mode === "g1" ? "g1" : "g2";
                const run = () => mode === "g2_fail" ? err() : ok({ sessionId: "s", generation: g, subagents: [] });
                if (mode === "g2_delay") g2Pending.push(run);
                else run();
              } else if (c.action === "session_history_page") {
                historyCalls++;
                if (c.payload?.["cursorTurn"] != null) {
                  staleOlderPending = () => ok(makePage("g1", 2, "STALE_OLDER_G1"));
                  return;
                }
                if (mode === "g1") ok(makePage("g1", 2, "G1-body", 0));
                else if (mode === "g2_delay") g2Pending.push(() => ok(makePage("g2", 3, "G2-body")));
                else if (mode === "g2_fail") err();
                else ok(makePage("g2", 6, "G2-reloaded"));
              }
            },
          },
          vtlm005: {
            state() { return { follows, historyCalls }; },
            triggerResetToG2() {
              mode = "g2_delay";
              const oldSub = follows.at(-1)!.subId;
              emit("server-frame", { type: "stream_reset", subscriptionId: oldSub, generation: "g2" });
              // 释放旧页与旧流帧，必须被忽略
              staleOlderPending?.();
              emit("server-frame", { type: "stream_delta", subscriptionId: oldSub, frame: { streamId: "s", mergeMode: "append", stamp: { generation: "g1", eventSeq: 9, anchorSeq: 1 }, delta: { itemKey: "k1", kind: "assistant_message", turnIndex: 1, textDelta: "STALE_G1_FRAME", isComplete: false } } });
            },
            releaseG2() { const q = g2Pending.splice(0); q.forEach(fn => fn()); },
            injectReject() {
              mode = "recover_ok";
              emit("server-frame", { type: "subscription_rejected", subscriptionId: follows.at(-1)!.subId, category: "unauthorized", message: marker });
            },
            injectClose() {
              mode = "recover_ok";
              emit("server-frame", { type: "subscription_closed", subscriptionId: follows.at(-1)!.subId, reason: marker });
            },
            setNextFail() { mode = "g2_fail"; },
            setNextOk() { mode = "recover_ok"; },
          },
        });
      }, secretMarker);

      await page.goto("http://127.0.0.1:4175");
      const button = (name: string) => page.getByRole("button", { name, exact: true });
      await button("重置会话").click();
      await expect(page.getByText("G1-body")).toBeVisible();
      await button("加载更早消息").click();

      // 在 G1 旧页在途时触发 stream_reset 到 G2，释放旧页和旧帧，确认旧行清空不复活
      await page.evaluate(() => (window as unknown as { vtlm005: { triggerResetToG2(): void } }).vtlm005.triggerResetToG2());
      await expect(page.locator("body")).not.toContainText("STALE_OLDER_G1");
      await expect(page.locator("body")).not.toContainText("STALE_G1_FRAME");
      await page.evaluate(() => (window as unknown as { vtlm005: { releaseG2(): void } }).vtlm005.releaseG2());
      await expect(page.getByText("G2-body-4-5")).toBeVisible();

      // 注入带敏感标记的 subscription_rejected：展示脱敏提示、零泄露原标记、不自动重读、点击重新读取恢复
      const countBefore = await page.evaluate(() => (window as unknown as { vtlm005: { state(): { historyCalls: number } } }).vtlm005.state().historyCalls);
      await page.evaluate(() => (window as unknown as { vtlm005: { injectReject(): void } }).vtlm005.injectReject());
      await expect(page.getByText("时间线同步中断，内容可能不完整，请重新读取。")).toBeVisible();
      await expect(page.locator("body")).not.toContainText(secretMarker);
      expect(consoleLogs.join("\n")).not.toContain(secretMarker);
      expect(await page.evaluate(() => (window as unknown as { vtlm005: { state(): { historyCalls: number } } }).vtlm005.state().historyCalls)).toBe(countBefore);

      // 重读失败场景同样脱敏不自动循环
      await page.evaluate(() => (window as unknown as { vtlm005: { setNextFail(): void } }).vtlm005.setNextFail());
      await button("重新读取").click();
      await expect(page.getByText("历史读取失败或版本已变化，请重新读取。")).toBeVisible();
      await expect(page.locator("body")).not.toContainText(secretMarker);

      // 恢复权限后点击重新读取恢复跟随，再测 subscription_closed
      await page.evaluate(() => (window as unknown as { vtlm005: { setNextOk(): void } }).vtlm005.setNextOk());
      await button("重新读取").click();
      await expect(page.getByText("G2-reloaded")).toBeVisible();
      await page.evaluate(() => (window as unknown as { vtlm005: { injectClose(): void } }).vtlm005.injectClose());
      await expect(page.getByText("时间线同步中断，内容可能不完整，请重新读取。")).toBeVisible();
      await expect(page.locator("body")).not.toContainText(secretMarker);
      await button("重新读取").click();
      await expect(page.getByText("G2-reloaded")).toBeVisible();
      expect(consoleLogs.join("\n")).not.toContain(secretMarker);
    });

    test("VTLM-006 双视口局部增量刷新、稳定块 DOM 复用与同键双锚隔离", async ({ page }) => {
      const { probe, errors } = await open(page, true, true);
      const articles = page.locator("article");
      await expect(articles).toHaveCount(80);

      // 记录首行与目标行稳定块 DOM 节点引用，验证高频尾部增量不重建无关行 DOM 且稳定块被复用
      await page.evaluate(() => {
        const rows = [...document.querySelectorAll("article")];
        (window as unknown as Record<string, unknown>)["__vtlm006_first_row"] = rows[0];
        (window as unknown as Record<string, unknown>)["__vtlm006_last_row"] = rows.at(-1);
      });
      await probe("append", 140, "\n\n# StableHeading\n\npara-1");
      await expect(articles.last().locator("h1")).toHaveText("StableHeading");
      await page.evaluate(() => {
        const last = [...document.querySelectorAll("article")].at(-1)!;
        (window as unknown as Record<string, unknown>)["__vtlm006_h1"] = last.querySelector("h1");
      });
      for (let i = 0; i < 6; i++) await probe("append", 140, `-t${i}`);
      await expect(articles.last()).toContainText("para-1-t0-t1-t2-t3-t4-t5");
      const reused = await page.evaluate(() => {
        const rows = [...document.querySelectorAll("article")];
        const w = window as unknown as Record<string, unknown>;
        return {
          firstSame: rows[0] === w["__vtlm006_first_row"],
          lastSame: rows.at(-1) === w["__vtlm006_last_row"],
          h1Same: rows.at(-1)?.querySelector("h1") === w["__vtlm006_h1"],
        };
      });
      expect(reused).toEqual({ firstSame: true, lastSame: true, h1Same: true });
      expect(errors).toEqual([]);
    });

    test("WKBN-002 Vue 下一请求、同键双锚重放与双节点前后台追页集成", async ({ page }) => {
      const errors: string[] = [];
      page.on("console", msg => { if (msg.type() === "error") errors.push(msg.text()); });
      page.on("pageerror", err => errors.push(err.message));
      await page.addInitScript(() => {
        const handlers = new Map<number, (event: unknown) => void>();
        const events = new Map<string, number>();
        const emit = (name: string, payload: unknown) => handlers.get(events.get("auriga://" + name)!)?.({ payload });
        const historyPayloads: { node: string; payload: Record<string, unknown> }[] = [];
        const follows: { node: string; subId: string; cursor: unknown }[] = [];
        const send = (node: "L" | "R", frame: object) => {
          if (node === "L") emit("server-frame", frame);
          else emit("remote-server-frame", { nodeId: "R", connectionGeneration: 1, frame });
        };
        Object.assign(window, {
          isTauri: true,
          __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
          __TAURI_INTERNALS__: {
            transformCallback(fn: (e: unknown) => void) { handlers.set(handlers.size + 1, fn); return handlers.size; },
            async invoke(cmd: string, args: Record<string, unknown>) {
              if (cmd === "plugin:event|listen") { events.set(String(args["event"]), Number(args["handler"])); return args["handler"]; }
              if (cmd === "plugin:event|unlisten" || cmd === "desktop_probe_remote_connections") return;
              if (cmd === "plugin:window|is_maximized") return false;
              if (cmd === "desktop_bootstrap_state") {
                return { nodeId: "L", connected: true, protocolVersion: 1, productVersion: "1", grantedScope: "local_owner", acceptedFeatures: [] };
              }
              if (cmd === "desktop_remote_nodes_list") {
                return [{ nodeId: "R", label: "远端R", connectionGeneration: 1, status: "connected", grantedScope: "remote_client", acceptedFeatures: [] }];
              }
              const node: "L" | "R" = cmd === "desktop_remote_send_frame" ? "R" : "L";
              const f = args["frame"] as Record<string, unknown>;
              if (f["type"] === "subscribe") {
                const t = f["target"] as Record<string, unknown>;
                if (t["kind"] === "cursor_stream") follows.push({ node, subId: String(f["subscriptionId"]), cursor: t["resumeCursor"] ?? null });
                return;
              }
              if (f["type"] !== "command") return;
              const c = f["command"] as { action: string; payload?: Record<string, unknown> };
              const reqId = String(f["requestId"]);
              const ok = (data: object) => send(node, { type: "command_result", requestId: reqId, outcome: { status: "ok", response: { action: c.action, data } } });
              if (c.action === "session_list") {
                ok({ sessions: [{ sessionId: "same", generation: node === "L" ? "gL" : "gR", title: node === "L" ? "本机S" : "远端S", isRunning: true, archived: false }] });
              } else if (c.action === "session_subagents_list") {
                ok({ sessionId: "same", generation: node === "L" ? "gL" : "gR", subagents: [] });
              } else if (c.action === "session_history_page") {
                const payload = c.payload ?? {};
                historyPayloads.push({ node, payload });
                const gen = node === "L" ? "gL" : "gR";
                if (payload["cursorTurn"] === 0) {
                  // 轮号 0 有效页
                  ok({
                    sessionId: "same", generation: gen, boundarySeq: 2, persistedWatermarkSeq: 2, hasWriteGap: false,
                    firstTurn: 0, lastTurn: 0, firstTurnComplete: true, lastTurnComplete: true, nextCursorTurn: null, nextContinuation: null,
                    items: [{ itemKey: "turn0", kind: "assistant_message", text: `${node}-turn0`, turnIndex: 0, mergeMode: "replace", isComplete: true, stamp: { generation: gen, eventSeq: 0, anchorSeq: 0 } }],
                  });
                } else {
                  ok({
                    sessionId: "same", generation: gen, boundarySeq: 2, persistedWatermarkSeq: 2, hasWriteGap: false,
                    firstTurn: 1, lastTurn: 1, firstTurnComplete: true, lastTurnComplete: true, nextCursorTurn: 0, nextContinuation: null,
                    items: [
                      { itemKey: "dup", kind: "assistant_message", text: `${node}-A1`, turnIndex: 1, mergeMode: "replace", isComplete: false, stamp: { generation: gen, eventSeq: 1, anchorSeq: 1 } },
                      { itemKey: "dup", kind: "assistant_message", text: `${node}-A2`, turnIndex: 1, mergeMode: "replace", isComplete: false, stamp: { generation: gen, eventSeq: 2, anchorSeq: 2 } },
                    ],
                  });
                }
              }
            },
          },
          wkbn002: {
            historyPayloads,
            follows,
            appendAnchors() {
              const sub = follows.find(x => x.node === "L")!;
              // 3->anchor1, 4->anchor2, 5->anchor2，并重放旧 seq 3 幂等不重复追加
              const deltas = [
                { seq: 3, anchor: 1, text: "-3" },
                { seq: 3, anchor: 1, text: "-3" },
                { seq: 4, anchor: 2, text: "-4" },
                { seq: 5, anchor: 2, text: "-5" },
              ];
              for (const d of deltas) {
                send("L", { type: "stream_delta", subscriptionId: sub.subId, frame: { streamId: "same", mergeMode: "append", stamp: { generation: "gL", eventSeq: d.seq, anchorSeq: d.anchor }, delta: { itemKey: "dup", kind: "assistant_message", turnIndex: 1, textDelta: d.text, isComplete: false } } });
              }
            },
          },
        });
      });
      await page.goto("http://127.0.0.1:4175");
      const button = (name: string) => page.getByRole("button", { name, exact: true });
      await button("本机S").click();
      await expect(page.getByText("L-A1")).toBeVisible();
      await expect(page.getByText("L-A2")).toBeVisible();
      await page.evaluate(() => (window as unknown as { wkbn002: { appendAnchors(): void } }).wkbn002.appendAnchors());
      await expect(page.getByText("L-A1-3", { exact: true })).toHaveCount(1);
      await expect(page.getByText("L-A2-4-5", { exact: true })).toHaveCount(1);

      // 核对 Vue 实际下一请求：无续读令牌时以 cursorTurn: 0 请求轮号 0
      await button("加载更早消息").click();
      await expect(page.getByText("L-turn0")).toBeVisible();
      const reqs = await page.evaluate(() => (window as unknown as { wkbn002: { historyPayloads: { node: string; payload: Record<string, unknown> }[] } }).wkbn002.historyPayloads);
      expect(reqs.filter(r => r.node === "L").at(-1)?.payload).toMatchObject({ cursorTurn: 0 });
      expect(reqs.filter(r => r.node === "L").at(-1)?.payload).not.toHaveProperty("continuation");

      // 切换至远端同名会话，验证两节点严格隔离
      if (viewport.width === 390) await button("返回列表").click();
      await button("切换节点").click();
      await page.locator(".node-popover").getByRole("region", { name: "远端R", exact: true }).getByRole("button", { name: "远端R", exact: true }).click();
      await button("远端S").click();
      await expect(page.getByText("R-A1")).toBeVisible();
      await expect(page.locator("body")).not.toContainText("L-A1-3");
      expect(errors).toEqual([]);
    });

    test("WKBN-006 三平台安全区、受控渲染与高频增量下持续键入不丢字不移焦", async ({ page }) => {
      const { probe, errors } = await open(page);
      // 生产根带历史预览参数 ?preview=1 不得启用预览模拟
      await page.goto("http://127.0.0.1:4175/?preview=1");
      expect(await page.evaluate(() => "__AURIGA_PREVIEW__" in window)).toBe(false);
      await page.getByRole("button", { name: "A", exact: true }).click();
      await expect(page.locator(".chat-resume-hint")).toBeVisible();

      for (const platform of ["tauri-windows", "tauri-macos", "tauri-linux"]) {
        await page.evaluate(p => document.documentElement.setAttribute("data-platform", p), platform);
        expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
      }

      const callsBefore = (await probe()).calls.length;
      const editor = page.getByLabel("消息正文", { exact: true });
      await editor.click();
      await expect(editor).toBeFocused();
      // 持续高频推送含标签和危险链接的增量，同时连续键入字符，断言零丢字、零移焦、零脚本执行与零额外桥请求
      const typed = "high-freq-input-0123456789";
      for (let i = 0; i < typed.length; i++) {
        await page.keyboard.type(typed[i]!);
        await probe("append", 1, `\n<img src=x onerror=window.__xss=1> [bad](javascript:void(0)) chunk-${i}`);
      }
      await expect(editor).toBeFocused();
      await expect(editor).toHaveValue(typed);
      expect(await page.evaluate(() => "__xss" in window)).toBe(false);
      await expect(page.locator("article img, article script, article [onerror]")).toHaveCount(0);
      expect((await probe()).calls.length).toBe(callsBefore);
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

    test("VTLM-009 VI-083 同键的第二锚点在反复变高时不累积位移", async ({ page }) => {
      const { button, probe, errors } = await open(page, true, true);
      const box = page.locator(".reader");
      const rows = box.locator("article");
      await button("上一组消息").click();
      await expect(rows.filter({ hasText: "history" })).toHaveCount(2);
      await probe("append", 31, "x");
      await probe("append", 32, "x");
      await probe("append", 32, "x");
      const second = rows.filter({ hasText: "historyxx" });
      await expect(second).toHaveCount(1);
      await expect(rows.nth(1)).toContainText("historyxx");
      const older = button("加载更早消息");
      await older.focus();
      // 先定位加载按钮再滚动阅读。用 Enter 前插，避免点击时浏览器把按钮滚回视口。
      await second.evaluate(row => {
        const el = row.closest(".reader")!;
        el.scrollTop += row.getBoundingClientRect().top - el.getBoundingClientRect().top + 5;
      });
      const sample = () => box.evaluate(async el => {
        for (let i = 0; i < 3; i++) await new Promise<void>(done => requestAnimationFrame(() => done()));
        const top = el.getBoundingClientRect().top;
        const rows = Array.from(el.querySelectorAll("article"));
        const first = rows.find(row => row.getBoundingClientRect().bottom > top)!;
        return { text: first.textContent, y: first.getBoundingClientRect().top - top, mounted: rows.length,
          height: rows[0]!.getBoundingClientRect().height };
      });
      const before = await sample();
      expect(before.text).toContain("historyxx");
      await expect(older).toBeFocused();
      await page.keyboard.press("Enter");
      await expect(rows.first()).toContainText("row-1 ");
      const check = async () => {
        const current = await sample();
        expect(current.text).toBe(before.text);
        expect(current.mounted).toBe(80);
        const offset = Math.abs(current.y - before.y);
        expect(offset).toBeLessThanOrEqual(1);
        return { height: current.height, offset };
      };
      await check();
      await probe("append", 141, "row-141");
      await probe("replace", 31, "new");
      await expect(rows.nth(30)).toContainText("new");
      await check();
      let peak = 0;
      const heights = new Set<number>();
      for (let i = 0; i < 24; i++) {
        await probe("replace", 1, "variable ".repeat(100 + 11 * (i % 6)));
        const { height, offset } = await check();
        heights.add(height);
        peak = Math.max(peak, offset);
      }
      expect(heights.size).toBeGreaterThan(1);
      console.log("VI-083", { itemKey: "shared", anchorSeq: 32, peak, heights: heights.size });
      await box.evaluate(el => { el.scrollTop = 0; });
      await expect(rows.first()).toBeInViewport();
      await button("下一组消息").click();
      await button("回到最新").click();
      await expect(rows.last()).toContainText("row-141");
      await probe("append", 142, "row-142");
      await expect(rows.last()).toContainText("row-142");
      await expect(rows.last()).toBeInViewport();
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
