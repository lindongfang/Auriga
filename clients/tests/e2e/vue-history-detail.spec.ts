import { expect, test, type Locator, type Page } from "@playwright/test";
import type { HistoryDetailParams } from "@auriga/contract-client";

type Scenario = "batch" | "retained" | "long" | "facts" | "messages" | "live" | "inline" | "reference";
type Probe = { calls: HistoryDetailParams[]; copies: number[]; writes: string[] };
const action = (root: Page | Locator, name: string) => root.getByRole("button", { name, exact: true });

async function open(page: Page, scenario: Scenario) {
  const errors: string[] = [];
  page.on("pageerror", () => errors.push("page"));
  page.on("console", msg => { if (msg.type() === "error" || msg.text().includes("private-marker")) errors.push("console"); });
  await page.addInitScript(mode => {
    const events = new Map<string, number>();
    const listeners = new Map<number, (event: object) => void>();
    const deliver = (payload: object) => listeners.get(events.get("auriga://server-frame")!)!({ payload });
    const row = { sessionId: "s", title: "Atlas", isRunning: mode === "live" || mode === "batch", generation: "g",
      capabilities: { supportsRevert: true } };
    const calls: HistoryDetailParams[] = [];
    const copies: number[] = [];
    const writes: string[] = [];
    const bodies = new Map<string, string>();
    const encoder = new TextEncoder();
    const size = mode === "inline" ? 4096 : mode === "reference" ? 4097 : 0;
    const raw = (n: number) => {
      if (size) {
        const head = "  " + "x".repeat(1600) + "\n**中段**" + n;
        const tail = "\n末尾" + n + "  ";
        return head + "y".repeat(size - encoder.encode(head + tail).length) + tail;
      }
      return "  " + "x".repeat(65533) + "🌳中段" + n + "\n<img src=x onerror=alert(1)>" +
        ((mode === "long" || mode === "batch") && n === 1 ? "y".repeat(3 * 65536) : "") + "\n末尾" + n + "  ";
    };
    const item = (n: number, kind: string, field: HistoryDetailParams["field"] = "message", text = raw(n)) => {
      const revision = [n, n, 0].join("-");
      if (size && encoder.encode(text).length !== size) throw Error("消息字节数错配");
      bodies.set(revision, text);
      return { kind, itemKey: "same", turnIndex: n, isComplete: true, text: mode === "inline" ? text : text.slice(0, 1024),
        stamp: { generation: "g", eventSeq: n, anchorSeq: n }, mergeMode: "replace",
        details: mode === "inline" ? null : [{ field, revision, rawBytes: encoder.encode(text).length, status: "available" }] };
    };
    function retained(n: number, kind: string) {
      // HSEG-001 两批实际保留字节。按已知窗口切原始输入，不从预览或正文标识推断范围。
      const source = [1, 2].map(seq => "part-" + seq + "界🌱".repeat(50_000) + "尾-" + seq).join("");
      const bytes = encoder.encode(source);
      const decoder = new TextDecoder("utf-8", { fatal: true });
      const text = decoder.decode(bytes.subarray(0, 104841)) + "\n...[truncated by auriga-transcript]...\n" +
        decoder.decode(bytes.subarray(-157260));
      const anchorSeq = n * 2 - 1, eventSeq = n * 2;
      const revision = [anchorSeq, eventSeq, 0].join("-");
      bodies.set(revision, text);
      return { kind, itemKey: "same", turnIndex: n, isComplete: true, text: "预览",
        stamp: { generation: "g", anchorSeq, eventSeq }, mergeMode: "replace",
        details: [{ field: "message", revision, status: "truncated", rawBytes: encoder.encode(text).length,
          discardedBytes: bytes.length - 104841 - 157260 }] };
    }
    const items = mode === "retained" ? [retained(1, "unknown"), retained(2, "tool_call")] : mode === "facts" ? [
      { ...item(1, "reasoning_block", "reasoning", "公开摘要"), display: { reasoningSource: "summary", blockIndex: 0 } },
      { ...item(2, "tool_call", "tool_input", "工具原始输入"),
        display: { input: "<img src=x>", output: "工具输出预览", category: "test", exitCode: 0, testCount: 0,
          outputLoss: { field: "tool_output", revision: "2-2-0", status: "truncated", discardedBytes: 7 } } },
      item(3, "file_diff", "diff_text", "历史补丁"),
    ] : [
      item(1, mode === "live" || mode === "batch" ? "assistant_message" : "user_prompt"),
      item(2, "assistant_message"),
      ...(mode === "messages" ? [{ ...item(3, "user_prompt"), promptStatus: "cancelled_queued" }] : []),
    ];
    let stream = "", seq = mode === "retained" ? 4 : items.length, fault = "";
    let release: ((failure?: string) => void) | undefined;
    function part(p: HistoryDetailParams) {
      const bytes = encoder.encode(bodies.get(p.revision)!);
      const end = Math.min(bytes.length, p.offset + 65536);
      let binary = "";
      for (const byte of bytes.subarray(p.offset, end)) binary += String.fromCharCode(byte);
      if (fault === "empty") return { status: "complete", dataBase64: "" };
      if (fault === "short") return { status: "complete", dataBase64: btoa(binary) };
      return { status: fault === "available" ? "available" : "complete", dataBase64: btoa(binary),
        ...(end < bytes.length && { nextOffset: fault === "skip" || (fault === "broken-third" && p.offset === 131072) ? end + 1 : end }) };
    }
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: {
      async writeText(value: string) {
        if (fault === "deny-copy") throw Error("private-marker");
        copies.push([1, 2, 3].find(n => value === raw(n)) ?? -1);
      },
    } });
    Object.assign(window, {
      isTauri: true, __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(fn: (event: object) => void) { listeners.set(listeners.size + 1, fn); return listeners.size; },
        async invoke(cmd: string, args: { event: string; handler: number;
          frame: { type: string; target: { kind: string }; subscriptionId: string; requestId: string;
            command: { action: string; payload: HistoryDetailParams } } }) {
          if (cmd === "plugin:event|listen") { events.set(args.event, args.handler); return args.handler; }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { nodeId: "L", grantedScope: "local_owner", connected: true,
            protocolVersion: 1, productVersion: "1", acceptedFeatures: [] };
          if (cmd === "desktop_remote_nodes_list") return [];
          const f = args.frame;
          if (f.type === "subscribe" && f.target.kind === "cursor_stream") stream = f.subscriptionId;
          if (f.type !== "command") return;
          const { action, payload } = f.command;
          const detail = action === "history_detail";
          if (detail) calls.push(payload);
          if (action === "session_prompt" || action === "session_revert") writes.push(action);
          const data = action === "session_list" ? { sessions: [row] }
            : action === "session_history_page" ? { sessionId: "s", generation: "g", items,
              boundarySeq: seq, persistedWatermarkSeq: seq, nextCursorTurn: null, nextContinuation: null,
              firstTurn: 1, lastTurn: items.length, firstTurnComplete: true, lastTurnComplete: true, hasWriteGap: false }
            : action === "session_subagents_list" ? { sessionId: "s", generation: "g", subagents: [] }
            : detail ? fault === "broken" ? { dataBase64: "/w==", status: "complete" } : part(payload) : {};
          const reply = () => deliver({ type: "command_result", requestId: f.requestId,
            outcome: { status: "ok", response: { action, data } } });
          if (detail && (fault === "delay" || (fault === "delay-end" && payload.offset > 0))) release = reply;
          else if (detail && fault === "hold-third" && payload.offset === 131072) {
            release = failure => failure ? deliver({ type: "command_result", requestId: f.requestId,
              outcome: { status: "err", category: failure === "deny" ? "unauthorized" : "internal_unavailable",
                message: failure === "restart" ? "history_restart_required" : "private-marker" } }) : reply();
          } else reply();
        },
      },
      detailProbe(command: string) {
        if (["release", "deny", "restart", "busy"].includes(command)) {
          release?.(command === "release" ? undefined : command);
          release = undefined;
          fault = "";
        } else if (command === "append" || command === "replace" || command === "other") {
          const anchorSeq = command === "other" ? 2 : 1;
          const eventSeq = ++seq;
          bodies.set([anchorSeq, eventSeq, 0].join("-"), raw(anchorSeq) + "新增");
          deliver({ type: "stream_delta", subscriptionId: stream, frame: { streamId: "s",
            mergeMode: command === "replace" ? "replace" : "append", stamp: { generation: "g", eventSeq, anchorSeq },
            delta: { itemKey: "same", turnIndex: anchorSeq, kind: "assistant_message", isComplete: true,
              textDelta: command === "replace" ? "完整替换" : "新增" } } });
        } else if (command) fault = command;
        return { calls, copies, writes };
      },
      matchesSource(text: string, n: number) { return text === raw(n); },
      matchesBody(text: string, revision: string) { return text === bodies.get(revision); },
    });
  }, scenario);
  const probe = (cmd = "") => page.evaluate(value =>
    (window as typeof window & { detailProbe(command: string): Probe }).detailProbe(value), cmd);
  const matches = (source: Locator, n: number) => source.evaluate((node, index) =>
    (window as typeof window & { matchesSource(text: string, n: number): boolean })
      .matchesSource((node as HTMLTextAreaElement).value, index), n);
  await page.goto("/");
  await action(page, "Atlas").click();
  const article = (n: number) => page.locator('article[aria-posinset="' + n + '"]');
  await expect(article(1)).toBeVisible();
  expect((await probe()).calls).toHaveLength(0);
  async function check() {
    expect((await probe()).writes).toEqual([]);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await expect(page.locator(".history-detail img, .history-detail script, .history-detail [onerror]")).toHaveCount(0);
    await expect(page.locator("body")).not.toContainText("private-marker");
    expect(errors).toEqual([]);
  }
  return { article, probe, matches, check };
}

test("IVW-006 双锚分段展开、淘汰和滚动回看不串行", async ({ page }) => {
  const { article, probe, check } = await open(page, "long");
  const first = article(1), second = article(2);
  const text = first.getByLabel("正文原文");
  await action(first, "展开正文").press("Enter");
  await expect(first).toContainText("已读 65536");
  const [call] = (await probe()).calls;
  const { subagentSessionId, ...root } = call!;
  expect(subagentSessionId == null).toBe(true);
  expect(root).toEqual({ sessionId: "s", generation: "g", itemKey: "same", field: "message", revision: "1-1-0", offset: 0 });
  await action(second, "展开正文").click();
  await action(second, "继续读取").click();
  await expect(second.getByLabel("正文原文")).toContainText("🌳中段2");
  await expect(first).toContainText("已读 65536");
  await action(first, "继续读取").click();
  await expect(text).toContainText("🌳中段1");
  await action(first, "完整展开").click();
  await expect(first).toContainText("读取完成");
  await expect(text).toContainText("末尾1");
  await expect(text.locator("span")).toHaveCount(4);
  expect((await probe()).calls.filter(c => c.revision === "1-1-0").map(c => c.offset))
    .toEqual([0, 65536, 131072, 196608, 262144]);
  await text.evaluate(el => { el.scrollTop = 0; });
  await expect.poll(async () => (await probe()).calls.at(-1)?.offset).toBe(0);
  await expect(text).not.toContainText("末尾1");
  await expect(text).not.toContainText("�");
  await action(first, "收起正文").click();
  await action(first, "展开正文").click();
  await expect(first).toContainText("已读 65536");
  await expect(second.getByLabel("正文原文")).toContainText("末尾2");
  await check();
});

test("IVW-006 展示来源、缺失信息和原始字段保留纯文本", async ({ page }) => {
  const { article, probe, check } = await open(page, "facts");
  await expect(article(1)).toContainText("公开推理摘要");
  await article(2).getByText("展示信息", { exact: true }).click();
  await expect(article(2)).toContainText("原文已裁剪 · 丢弃 7 字节");
  await expect(article(2)).toContainText("<img src=x>");
  expect((await probe()).calls).toEqual([]);
  for (const [n, name] of ["公开推理", "工具输入", "差异文本"].entries()) {
    await action(article(n + 1), "展开" + name).click();
    await expect(article(n + 1)).toContainText("读取完成");
  }
  expect((await probe()).calls.map(c => c.field)).toEqual(["reasoning", "tool_input", "diff_text"]);
  await check();
});

test("HSEG-007 两类过程正文只读展开，错段不推进，裁剪提示始终保留", async ({ page }) => {
  const { article, probe, check } = await open(page, "retained");
  const warning = "原文已裁剪 · 丢弃 437921 字节";
  for (const n of [1, 2]) {
    const row = article(n);
    const detail = row.getByLabel("正文详情");
    const revision = n === 1 ? "1-2-0" : "3-4-0";
    await expect(detail).toContainText(warning);
    await expect(detail).toContainText("262141 字节");
    await action(detail, "展开保留正文").click();
    await expect(detail).toContainText("已读 65536");
    await expect(detail).toContainText(warning);
    const text = detail.getByLabel("保留正文", { exact: true });
    const initial = await text.textContent();
    for (const [i, fault] of ["available", "empty", "skip", "short"].entries()) {
      await probe(fault);
      await action(detail, i ? "重试" : "继续读取").click();
      await expect(action(detail, "重试")).toBeVisible();
      await expect(detail).toContainText("已读 65536");
      expect(await text.textContent() === initial).toBe(true);
    }
    await probe("ok");
    await action(detail, "重试").click();
    await expect(detail).toContainText("已读 131072");
    await action(detail, "展开全部保留内容").click();
    await expect(detail).toContainText("保留内容读取完成 · 262141 字节");
    await expect(detail).toContainText(warning);
    expect(await text.evaluate((el, rev) =>
      (window as typeof window & { matchesBody(body: string, rev: string): boolean })
        .matchesBody(el.textContent ?? "", rev), revision)).toBe(true);
    const calls = (await probe()).calls.filter(call => call.revision === revision);
    expect(calls.map(({ subagentSessionId, ...call }) => ({ ...call, subagentSessionId: subagentSessionId ?? null })))
      .toEqual([0, 65536, 65536, 65536, 65536, 65536, 131072, 196608].map(offset => ({
        sessionId: "s", generation: "g", subagentSessionId: null, itemKey: "same", field: "message", revision, offset,
      })));
    for (const title of ["复制消息", "重新编辑", "重新编辑未发送消息"]) await expect(action(row, title)).toHaveCount(0);
    await action(detail, "收起保留正文").click();
    await expect(detail).toContainText(warning);
  }
  expect((await probe()).copies).toEqual([]);
  await check();
});

for (const path of ["timer", "cancel", "broken", "busy", "deny", "replace", "restart"] as const) {
  test("HSEG-007 自动展开的待显示段 " + path, async ({ page }) => {
    await page.clock.install({ time: new Date("2026-12-16T10:00:00Z") });
    const switching = path === "replace";
    const { article, probe, check } = await open(page, switching ? "batch" : "retained");
    const row = article(1);
    const body = row.getByLabel(switching ? "正文原文" : "保留正文", { exact: true });
    await action(row, switching ? "展开正文" : "展开保留正文").click();
    await expect(row).toContainText("已读 65536");
    await page.clock.pauseAt(new Date("2026-12-16T10:00:30Z"));
    await probe(path === "broken" ? "broken-third" : "hold-third");
    await action(row, switching ? "完整展开" : "展开全部保留内容").dispatchEvent("click");
    const offsets = async () => (await probe()).calls.map(call => call.offset);
    const first = [0, 65536, 131072];
    await expect.poll(offsets).toEqual(first);
    if (path === "timer") {
      await page.clock.runFor(119);
      await expect(row).toContainText("已读 65536");
      await page.clock.runFor(1);
      await expect(row).toContainText("已读 131072");
      await probe("release");
    } else if (path === "cancel" || path === "broken" || path === "busy") {
      if (path === "cancel") await action(row, "取消读取").dispatchEvent("click");
      if (path === "busy") await probe("busy");
      const reason = { cancel: "已取消读取", broken: "分段或字节位置不一致", busy: "原文传输失败" };
      await expect(row).toContainText(reason[path]);
      await expect(row).toContainText("已读 131072");
      await probe(path === "cancel" ? "release" : "ok");
      await page.clock.runFor(150);
      expect(await offsets()).toEqual(first);
      await expect(row).toContainText("已读 131072");
      await action(row, "重试").dispatchEvent("click");
    } else {
      if (switching) {
        await probe("replace");
        await expect(row).toContainText("完整替换");
      }
      await probe(path === "restart" ? "restart" : "deny");
      await page.clock.runFor(150);
      await expect(body).toHaveCount(0);
      await expect(row).toContainText(switching ? "完整替换" : "原消息或读取权限已变化");
      expect(await offsets()).toEqual(first);
      if (path === "restart") {
        await action(row, "重试").dispatchEvent("click");
        await expect(row).toContainText("已读 65536");
        expect(await offsets()).toEqual([...first, 0]);
      }
      await check();
      return;
    }
    await expect(row).toContainText("保留内容读取完成 · 262141 字节");
    await expect(row).toContainText("原文已裁剪 · 丢弃 437921 字节");
    expect(await offsets()).toEqual([...first, ...(path === "timer" ? [] : [131072]), 196608]);
    expect(await body.evaluate(el => (window as typeof window & { matchesBody(text: string, rev: string): boolean })
      .matchesBody(el.textContent ?? "", "1-2-0"))).toBe(true);
    await check();
  });
}

test("IVW-007 取消和错段不推进，无关锚点更新保留进度，追加和替换废弃迟到段", async ({ page }) => {
  const { article, probe, check } = await open(page, "live");
  const first = article(1);
  await action(first, "展开正文").click();
  await probe("delay");
  await action(first, "继续读取").click();
  await action(first, "取消读取").click();
  await probe("release");
  await expect(first).toContainText("已取消读取");
  await probe("broken");
  await action(first, "重试").click();
  await expect(first).toContainText("分段或字节位置不一致");
  await probe("other");
  await expect(first).toContainText("已读 65536");
  await probe("delay");
  await action(first, "重试").click();
  await probe("append");
  await expect(first).toContainText("总长度未知");
  await probe("release");
  await expect(first.getByLabel("正文原文")).toHaveCount(0);
  await action(first, "展开正文").click();
  await expect(first).toContainText("已读 65536");
  expect((await probe()).calls.at(-1)).toMatchObject({ revision: "1-4-0", offset: 0 });
  await probe("replace");
  await expect(first).toContainText("完整替换");
  await expect(first.getByLabel("正文详情")).toHaveCount(0);
  await check();
});

for (const mode of ["inline", "reference"] as const) {
  test("VMSG-001 用户与已完成助手复制边界 " + (mode === "inline" ? 4096 : 4097), async ({ page }) => {
    const { article, probe, check } = await open(page, mode);
    expect((await probe()).copies).toEqual([]);
    const draft = page.getByLabel("消息正文");
    await draft.fill("保留草稿");
    for (const n of [1, 2]) {
      const selected = [1, 2].slice(0, n);
      await action(article(n), "复制消息").click();
      await expect.poll(async () => (await probe()).copies).toEqual(selected);
      const calls = (await probe()).calls;
      expect(calls.map(p => [p.field, p.itemKey, p.revision, p.offset])).toEqual(
        mode === "inline" ? [] : selected.map(i => ["message", "same", [i, i, 0].join("-"), 0]),
      );
      await expect(draft).toHaveValue("保留草稿");
    }
    await check();
  });
}

test("VMSG-001/002 和 VCTX-004 仅完整原文进入剪贴板、编辑区与空草稿", async ({ page }) => {
  const { article, probe, matches, check } = await open(page, "messages");
  for (const n of [1, 2]) {
    await action(article(n), "复制消息").click();
    await expect.poll(async () => (await probe()).copies.at(-1)).toBe(n);
  }
  await probe("broken");
  await action(article(1), "复制消息").click();
  await expect.poll(async () => (await probe()).calls.length).toBe(5);
  await probe("ok");
  await action(article(1), "重新编辑").click();
  const editor = page.getByLabel("编辑正文");
  await expect.poll(() => matches(editor, 1)).toBe(true);
  await page.keyboard.press("Escape");
  await probe("delay-end");
  const draft = page.getByLabel("消息正文");
  await action(article(3), "重新编辑未发送消息").click();
  await expect.poll(async () => (await probe()).calls.length).toBe(9);
  await expect(draft).toHaveValue("");
  await draft.fill("新稿");
  await probe("release");
  await expect(draft).toHaveValue("新稿");
  await draft.fill("");
  await action(article(3), "重新编辑未发送消息").click();
  await expect.poll(() => matches(draft, 3)).toBe(true);
  await expect(draft).toBeFocused();
  expect((await probe()).copies).toEqual([1, 2]);
  await check();
});
