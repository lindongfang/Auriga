import { expect, type Page } from "@playwright/test";
import type { SessionSummary, TimelineDelta, TimelineHistoryItem } from "@auriga/contract-client";

interface PromptScenario {
  row: Partial<SessionSummary>;
  alternate?: Partial<SessionSummary>;
  remote?: Partial<SessionSummary>;
  holdUpload?: boolean;
  history?: TimelineHistoryItem[];
  holdReread?: boolean;
}

export async function open(page: Page, review = false, context = false, scenario?: PromptScenario) {
  const errors: string[] = [];
  page.on("console", msg => { if (msg.type() === "error") errors.push(msg.type()); });
  page.on("pageerror", e => errors.push(e.name));
  await page.addInitScript(({ supportsReview, context, scenario }: {
    supportsReview: boolean; context: boolean; scenario: PromptScenario | undefined;
  }) => {
    const handlers = new Map<number, (payload: unknown) => void>();
    const events = new Map<string, number>();
    const commands: { action: string; payload: { sessionId?: string; attachmentBlobIds?: string[]; text?: string; includeArchived?: boolean } }[] = [];
    const uploads: string[] = [];
    let watch = "", stream = "", revision = 0, subscriptions = 0;
    let resumeUpload: (() => void) | undefined;
    let resumeHistory: (() => void) | undefined;
    let historyRequests = 0;
    const items = scenario?.history ?? (context ? ["cancelled_queued", "queued"].map((promptStatus, i) => ({
      kind: "user_prompt", turnIndex: i + 1, itemKey: "p" + i, promptStatus, mergeMode: "replace", isComplete: true,
      text: i ? "queued" : " first\nsecond ", attachments: [{ name: "old.txt" }],
      stamp: { generation: "g", anchorSeq: i + 1, eventSeq: i + 1 },
    })) : []);
    const row = { isRunning: false, generation: "g",
      capabilities: { supportsReview, supportsImageAttachments: true, supportsSteer: true },
      ...scenario?.row, sessionId: "s", title: "Test" };
    const others = scenario?.alternate ? [{ isRunning: false, generation: "g", ...scenario.alternate,
      sessionId: "b", title: "Other" }] : [];
    const remote = { nodeId: "R", label: "远端", connectionGeneration: 1,
      status: "connected", grantedScope: "remote_client", acceptedFeatures: [] };
    const sameId = { ...row, isRunning: false, ...scenario?.remote, title: "Remote" };
    const archived = { ...row, sessionId: "stored", title: "Stored", archived: true, isRunning: false };
    let seq = items.length;
    const deliver = (payload: object, name = "server-frame") => handlers.get(events.get("auriga://" + name)!)!({ payload });
    let ack = "";
    Object.assign(window, {
      revokePromptAccess() {
        deliver({ ...remote, connectionGeneration: 2, grantedScope: "remote_notifier" }, "remote-node-state");
      },
      contextUpdate(change: object) {
        deliver({ type: "watch_update", subscriptionId: watch, revision: ++revision,
          state: { topic: "sessions_summary", snapshot: [{ ...row, ...change }, ...others] } });
      },
      contextDelta(delta: TimelineDelta, anchor?: number) {
        if (!stream) throw Error("未订阅主会话");
        deliver({ type: "stream_delta", subscriptionId: stream, frame: {
          streamId: "s", mergeMode: "replace",
          stamp: { generation: row.generation, eventSeq: ++seq, anchorSeq: anchor ?? seq }, delta,
        } });
      },
      resumeHistory() {
        if (!resumeHistory) throw Error("没有待返回的重读结果");
        resumeHistory();
        resumeHistory = undefined;
      },
      resumeUpload() {
        if (!resumeUpload) throw Error("没有待完成的上传");
        resumeUpload();
        resumeUpload = undefined;
      },
      telemetryEvent() {
        const baseSeq = items.length;
        const deltas = [
          {
            itemKey: "usage-1",
            kind: "turn_usage",
            turnIndex: 1,
            isComplete: true,
            createdAtMs: 1_700_000_000_000,
            turnUsage: {
              last: { inputTokens: 20_000, cachedInputTokens: 0, outputTokens: 400 },
              total: { inputTokens: 20_000, cachedInputTokens: 0, outputTokens: 400 },
              modelContextWindow: 200_000,
            },
          },
          {
            itemKey: "usage-2",
            kind: "turn_usage",
            turnIndex: 2,
            isComplete: true,
            createdAtMs: 1_700_000_030_000,
            turnUsage: {
              last: { inputTokens: 25_000, cachedInputTokens: 20_000, outputTokens: 500 },
              total: { inputTokens: 45_000, cachedInputTokens: 20_000, outputTokens: 900 },
              modelContextWindow: 200_000,
            },
          },
          {
            itemKey: "diff-1",
            kind: "file_diff",
            turnIndex: 2,
            isComplete: true,
            fileDiff: {
              files: [{ path: "src/app.ts", preview: "@@ -1,1 +1,2 @@\n-old\n+new1\n+new2", truncated: false }],
            },
          },
        ];
        deltas.forEach((delta, idx) => {
          const seq = baseSeq + idx + 1;
          deliver({
            type: "stream_delta",
            subscriptionId: stream,
            frame: {
              streamId: "s",
              mergeMode: "replace",
              stamp: { generation: "g", eventSeq: seq, anchorSeq: seq },
              delta,
            },
          });
        });
      },
      reviewEvent(event: string) {
        if (event === "confirm" || event === "reject") {
          deliver({ type: "command_result", requestId: ack, outcome: event === "confirm"
            ? { status: "ok", response: { action: "session_review", data: { sessionId: "s", generation: "g", runId: "run" } } }
            : { status: "err", category: "invalid_request", message: "private-marker" } });
        } else if (event === "result") {
          for (const [i, delta] of [
            { kind: "assistant_message", textDelta: "review output" },
            { kind: "file_diff", fileDiff: { files: [{ path: "reviewed.ts", preview: "+ done" }] } },
          ].entries()) deliver({ type: "stream_delta", subscriptionId: stream, frame: {
            streamId: "s", mergeMode: "replace", stamp: { generation: "g", eventSeq: i + 1, anchorSeq: i + 1 },
            delta: { itemKey: "review-" + i, isComplete: true, turnIndex: 1, ...delta },
          } });
        } else deliver({ type: "watch_update", subscriptionId: watch, revision: ++revision,
          state: { topic: "sessions_summary", snapshot: [{ ...row, queuedInputs: Number(event === "queue"),
            pendingApprovals: Number(event === "approval"), isRunning: event === "running",
            capabilities: { ...row.capabilities, supportsReview: event !== "unsupported" } }] } });
      },
      isTauri: true, __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(fn: (data: unknown) => void) { handlers.set(handlers.size + 1, fn); return handlers.size; },
        async invoke(cmd: string, args: { event: string; handler: number; byteLength: number; nodeId?: string; connectionGeneration?: number;
          frame: { type: string; target: { kind: string }; subscriptionId: string; requestId: string;
            command: typeof commands[number] } }, options?: { headers: Record<string, string> }) {
          if (cmd === "plugin:event|listen") { events.set(args.event, args.handler); return args.handler; }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { nodeId: "L", grantedScope: "local_owner", connected: true,
            protocolVersion: 1, productVersion: "1", acceptedFeatures: [] };
          if (cmd === "desktop_remote_nodes_list") return scenario?.remote ? [remote] : [];
          if (cmd === "desktop_stage_ephemeral_blob") {
            const headers = options!.headers;
            if (headers["x-auriga-node-id"] !== "L" || !(args instanceof Uint8Array)) throw Error();
            const blobId = headers["x-auriga-blob-id"]!;
            uploads.push(blobId);
            if (scenario?.holdUpload) await new Promise<void>(resolve => { resumeUpload = resolve; });
            return { blobId, isEphemeral: true, byteLen: args.byteLength };
          }
          const f = args.frame;
          if (f.type === "subscribe") {
            subscriptions++;
            if (args.nodeId) return;
            if (f.target.kind === "watch") watch = f.subscriptionId;
            else stream = f.subscriptionId;
            return;
          }
          if (f.type !== "command") return;
          commands.push(f.command);
          const { action } = f.command;
          if (action === "session_review") { ack = f.requestId; return; }
          const id = f.command.payload.sessionId ?? "s";
          const source = args.nodeId ? [sameId] : [row, ...others];
          const history = !args.nodeId && context && id === "s" ? items : [];
          const generation = history.length ? row.generation : null;
          const data = action === "session_list"
            ? { sessions: scenario && f.command.payload.includeArchived ? [archived] : source }
            : action === "harness_config_list" ? { harnesses: [{ harnessId: scenario?.row.harnessId ?? "test", enabled: true }] }
            : action === "session_history_page" ? { sessionId: id, generation, items: history,
              boundarySeq: history.length, persistedWatermarkSeq: history.length, nextCursorTurn: null, nextContinuation: null,
              firstTurn: history[0]?.turnIndex ?? null, lastTurn: history.at(-1)?.turnIndex ?? null,
              firstTurnComplete: true, lastTurnComplete: true, hasWriteGap: false }
            : action === "session_subagents_list" ? { sessionId: id, generation, subagents: [] }
            : action === "workspace_files_list" ? { sessionId: "s", truncated: false, files: [{ path: "folder/" + "a".repeat(130) + ".ts" }] }
            : action === "session_prompt" ? { sessionId: "s", runId: "run" } : { accepted: true };
          const frame = { type: "command_result", requestId: f.requestId, outcome: { status: "ok", response: { action, data } } };
          if (args.nodeId) deliver({ nodeId: args.nodeId, connectionGeneration: args.connectionGeneration, frame }, "remote-server-frame");
          else if (action === "session_history_page" && id === "s" && scenario?.holdReread && ++historyRequests === 2) {
            resumeHistory = () => deliver(frame);
          } else deliver(frame);
        },
      },
      prompts(n: number) {
        if (n >= 0) deliver({ type: "watch_update", subscriptionId: watch, revision: ++revision,
          state: { topic: "sessions_summary", snapshot: [{ ...row, isRunning: true, queuedInputs: n }] } });
        if (n === -2) for (let i = 1; i <= 100; i++) deliver({ type: "stream_delta", subscriptionId: stream,
          frame: { streamId: "s", mergeMode: "append", stamp: { generation: "g", eventSeq: i, anchorSeq: 1 },
            delta: { itemKey: "key", kind: "assistant_message", textDelta: "x", isComplete: false, turnIndex: 1 } } });
        return { commands, uploads, subscriptions };
      },
    });
  }, { supportsReview: review, context, scenario });
  const probe = (n = -1) => page.evaluate(k => (window as typeof window & { prompts: (x: number) =>
    { commands: { action: string; payload: { attachmentBlobIds?: string[]; text?: string; blobId?: string } }[];
      uploads: string[]; subscriptions: number } }).prompts(k), n);
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  await page.goto("http://127.0.0.1:4175");
  await button("Test").click();
  const input = page.getByRole("textbox", { name: "消息正文" });
  await expect(page.locator(".chat-resume-hint")).toBeVisible();
  const signal = (event: string) => page.evaluate(value =>
    (window as typeof window & { reviewEvent(s: string): void }).reviewEvent(value), event);
  const update = (change: object) => page.evaluate(value =>
    (window as typeof window & { contextUpdate(change: object): void }).contextUpdate(value), change);
  const push = (delta: TimelineDelta, anchor?: number) => page.evaluate(({ delta, anchor }) =>
    (window as typeof window & { contextDelta(d: TimelineDelta, n?: number): void }).contextDelta(delta, anchor),
  { delta, anchor });
  const resumeHistory = () => page.evaluate(() => (window as typeof window & { resumeHistory(): void }).resumeHistory());
  const resumeUpload = () => page.evaluate(() => (window as typeof window & { resumeUpload(): void }).resumeUpload());
  const revoke = () => page.evaluate(() => (window as typeof window & { revokePromptAccess(): void }).revokePromptAccess());
  return { input, button, probe, errors, signal, update, push, resumeUpload, resumeHistory, revoke };
}
