import { expect, test, type Page } from "@playwright/test";
import type {
  ClientFrame, CommandResponse, ServerFrame, SessionHistoryPageResult, SessionSummary,
  TimelineGenerationToken, WelcomeFrame,
} from "@auriga/contract-client";
import { capabilities } from "../support/contract-capabilities";

const sessionId = "cold-session";
const boot = "boot" as TimelineGenerationToken;
const actual = "history" as TimelineGenerationToken;
const cold: SessionSummary = {
  sessionId, generation: boot, title: "冷会话", workspacePath: "/sample", harnessId: "sample",
  isRunning: false, archived: false, pendingApprovals: 0, queuedInputs: 0,
  capabilities: { ...capabilities, supportsNativeResume: true }, isWorktree: false, worktreeCleaned: false,
};
const followed = { ...cold, generation: actual, gitBranch: "active-branch" };

function history(firstTurn: number, lastTurn: number, boundarySeq: number): SessionHistoryPageResult {
  return {
    sessionId, generation: actual, firstTurn, lastTurn, firstTurnComplete: true, lastTurnComplete: true,
    boundarySeq, persistedWatermarkSeq: boundarySeq, hasWriteGap: false, nextContinuation: null,
    nextCursorTurn: firstTurn === 0 ? null : firstTurn - 1,
    items: Array.from({ length: lastTurn - firstTurn + 1 }, (_, i) => {
      const turnIndex = firstTurn + i;
      const seq = turnIndex + 1;
      return {
        itemKey: "answer-" + seq, kind: "assistant_message", text: "第 " + seq + " 轮回复",
        turnIndex, isComplete: true, mergeMode: "replace",
        stamp: { generation: actual, anchorSeq: seq, eventSeq: seq },
      };
    }),
  };
}

interface Host {
  frames: ClientFrame[];
  deliver(frame: ServerFrame): void;
}

async function open(page: Page) {
  const welcome: WelcomeFrame = {
    nodeId: "local", protocolVersion: 1, productVersion: "1", grantedScope: "local_owner", acceptedFeatures: [],
  };
  await page.addInitScript(welcome => {
    const callbacks = new Map<number, (event: unknown) => void>();
    const listeners = new Map<string, number>();
    const host: Host = {
      frames: [],
      deliver(payload) { callbacks.get(listeners.get("auriga://server-frame")!)!({ payload }); },
    };
    Object.assign(window, {
      isTauri: true, coldHost: host, __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(fn: (event: unknown) => void) { callbacks.set(callbacks.size + 1, fn); return callbacks.size; },
        async invoke(cmd: string, args: { event: string; handler: number; frame: ClientFrame }) {
          if (cmd === "plugin:event|listen") { listeners.set(args.event, args.handler); return args.handler; }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { ...welcome, connected: true };
          if (cmd === "desktop_remote_nodes_list") return [];
          if (cmd !== "desktop_send_frame") throw Error("非预期的桌面操作");
          const frame = args.frame;
          host.frames.push(frame);
          if (frame.type === "unsubscribe") {
            host.deliver({ type: "subscription_closed", subscriptionId: frame.subscriptionId, reason: "unsubscribed" });
          }
        },
      },
    });
  }, welcome);
  await page.goto("/");
  const host = await page.evaluateHandle(() => (window as typeof window & { coldHost: Host }).coldHost);
  const frames = () => host.evaluate(h => h.frames);
  const deliver = (frame: ServerFrame) => host.evaluate((h, f) => h.deliver(f), frame);
  const commands = async () => (await frames()).filter(f => f.type === "command");
  const actions = async () => (await commands()).map(f => f.command.action);
  const streams = async () => (await frames()).filter(f => f.type === "subscribe").filter(f => f.target.kind === "cursor_stream");
  async function reply(response: CommandResponse) {
    const request = (await commands()).findLast(f => f.command.action === response.action)!;
    await deliver({ type: "command_result", requestId: request.requestId, outcome: { status: "ok", response } });
  }
  await expect.poll(actions).toEqual(["session_list"]);
  const watches = (await frames()).filter(f => f.type === "subscribe");
  const watch = (topic: string) => watches.find(f => f.target.kind === "watch" && f.target.topic === topic)!.subscriptionId;
  let revision = 0;
  const publish = (row: SessionSummary) => deliver({
    type: "watch_update", subscriptionId: watch("sessions_summary"), revision: ++revision,
    state: { topic: "sessions_summary", snapshot: [row] },
  });
  await deliver({ type: "watch_update", subscriptionId: watch("host_status"), revision: 1, state: {
    topic: "host_status", snapshot: { nodeId: welcome.nodeId, protocolVersion: welcome.protocolVersion,
      productVersion: welcome.productVersion, remoteGatewayEnabled: false, activeSessions: 0,
      trustTamperedCount: 0, keyProtection: "unknown", effectiveLogLevel: "info", logLevelElevated: false },
  } });
  await publish(cold);
  await reply({ action: "session_list", data: { sessions: [cold] } });
  return { frames, commands, actions, streams, publish, reply };
}

test.use({ viewport: { width: 1280, height: 800 } });
for (const reread of [false, true]) {
  test("VI-093 冷会话跟随无正文增量，" + (reread ? "重读时摘要回摆后仍可发送" : "摘要对齐后即可发送"), async ({ page }) => {
    const errors: string[] = [];
    page.on("pageerror", error => errors.push(error.name));
    page.on("console", message => { if (message.type() === "error") errors.push(message.type()); });
    const { frames, commands, actions, streams, publish, reply } = await open(page);
    const button = (name: string) => page.getByRole("button", { name, exact: true });
    const details = page.getByRole("dialog", { name: "工作区详情" });
    const input = page.getByRole("textbox", { name: "消息正文" });
    const reads = ["session_list"];
    const readBaseline = async (again: boolean) => {
      reads.push("session_history_page", "session_subagents_list");
      await expect.poll(actions).toEqual(reads);
      const [main, side] = (await commands()).slice(-2);
      expect(main!.command.payload).toMatchObject({ sessionId, generation: null, cursorTurn: null, subagentSessionId: null });
      expect(side!.command.payload).toMatchObject({ sessionId, generation: null, parentSessionId: null });
      if (again) {
        // 两个读取请求已发出，退订后的冷态摘要先于侧表和首页到达。
        await publish(cold);
        await expect(button("工作区详情")).toContainText("sample");
      }
      await reply({ action: "session_subagents_list", data: { sessionId, generation: actual, subagents: [] } });
      await reply({ action: "session_history_page", data: history(2, 11, again ? 14 : 12) });
      await expect(page.locator(".reader article")).toHaveCount(10);
    };
    const align = async (count: number, lastEventSeq: number) => {
      await expect.poll(async () => (await streams()).length).toBe(count);
      const stream = (await streams()).at(-1)!;
      expect(stream.target).toEqual({ kind: "cursor_stream", streamId: sessionId, resumeCursor: { generation: actual, lastEventSeq } });
      await publish(followed);
      await expect(button("工作区详情")).toContainText("active-branch");
      await button("工作区详情").click();
      await expect(details).toContainText("实时跟随");
      await expect(details).toContainText("在线");
      await page.keyboard.press("Escape");
      return stream.subscriptionId;
    };

    await button("冷会话").click();
    await readBaseline(false);
    await button("加载更早消息").click();
    reads.push("session_history_page");
    await expect.poll(actions).toEqual(reads);
    expect((await commands()).at(-1)!.command.payload).toMatchObject({ sessionId, generation: actual, cursorTurn: 1 });
    // 上翻返回更高水位，仍从已应用的主首屏位置跟随。
    await reply({ action: "session_history_page", data: history(0, 1, 13) });
    await expect(page.locator(".reader article")).toHaveCount(12);
    expect(await streams()).toHaveLength(0);
    await button("工作区详情").click();
    await button("跟随").click();
    const first = await align(1, 12);
    const draft = "cold-text";
    await input.click();
    await input.pressSequentially(draft);
    await expect(input).toBeFocused();
    await expect(input).toHaveValue(draft);
    if (reread) {
      await button("工作区详情").click();
      await details.getByRole("button", { name: "重新读取" }).click();
      expect((await frames()).filter(f => f.type === "unsubscribe")).toEqual([{ type: "unsubscribe", subscriptionId: first }]);
      await readBaseline(true);
      expect(await align(2, 14)).not.toBe(first);
    }
    await expect(input).toHaveValue(draft);
    await expect(button("发送")).toBeEnabled();
    expect(await actions()).toEqual(reads);
    await button("发送").click();
    await expect.poll(actions).toEqual([...reads, "session_prompt"]);
    expect((await commands()).at(-1)!.command.payload).toEqual({ sessionId, text: draft, attachmentBlobIds: [] });
    await expect(input).toHaveValue(draft);
    await reply({ action: "session_prompt", data: { sessionId, runId: "run" } });
    await expect(input).toHaveValue("");
    expect(await actions()).toEqual([...reads, "session_prompt"]);
    expect(errors).toEqual([]);
  });
}
