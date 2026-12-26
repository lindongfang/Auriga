import { expect, type Page } from "@playwright/test";

export async function openAgentSession(page: Page, theme = "daylight", sample = false, tools: string[] = [], scenario?: { root: object[]; agents: object[]; children: Record<string, object[]>; extraSession?: { sessionId: string; title: string; root: object[] } }, platform?: string) {
  const errors: string[] = [];
  page.on("pageerror", e => errors.push(e.message));
  page.on("console", e => { if (e.type() === "error" || e.text().includes("child-marker")) errors.push(e.type()); });
  const scenarioData = scenario;
  await page.addInitScript(({ rich, tools, scenario, platform }: { platform: string | undefined; rich: boolean; tools: string[]; scenario: typeof scenarioData }) => {
    const callbacks = new Map<number, (event: unknown) => void>();
    const listeners = new Map<string, number>();
    const emit = (payload: object) => callbacks.get(listeners.get("auriga://server-frame")!)!({ payload });
    const a = { delegationId: "id-a", subagentSessionId: "child-a", title: "Research", status: "running",
      parentSessionId: "root", parentTurnIndex: 1, parentAnchorSeq: 1, hasHistory: true };
    const b = { delegationId: "id-b", subagentSessionId: "child-b", parentSessionId: "root", title: "Review", status: "completed" };
    const calls: string[] = [];
    let delay = false;
    let stream = "", copied = "", fail = false;
    let release: (() => void) | undefined;
    const stamp = (n: number) => ({ generation: "g", eventSeq: n, anchorSeq: n });
    const patch = (label: string) => ({ files: ["common.ts", label + ".ts"].map(path => ({
      path, preview: "@@ -1 +1 @@\n-old\n+" + label + "\n", kind: "update", truncated: false,
    })) });
    const cards = tools.map((text, i) => ({ text, kind: "tool_call", isComplete: i !== 1 }));
    const child = [
      { kind: "approval_card", approvalCard: { approvalId: "early", options: [], status: "pending", toolName: "early-task" } },
      ...Array.from({ length: 81 }, () => ({ kind: "reasoning_block", text: "prior" })),
      { kind: "user_prompt", text: "@src/child.ts child-marker<img src=x>" },
      ...cards, { kind: "tool_call", text: "one" }, { kind: "tool_call", text: "two" },
      { kind: "tool_call", text: "running", isComplete: false }, { kind: "tool_call", text: "failed" },
      { kind: "approval_card", approvalCard: { approvalId: "a", options: [], status: "pending", toolName: "tool" } },
      { kind: "elicitation_card", elicitationCard: { elicitationId: "e", status: "pending", mode: "url",
        urlAuth: { displayHost: "example.test" }, questions: [] } },
      { kind: "file_diff", fileDiff: patch("first") }, { kind: "file_diff", fileDiff: patch("second") },
      { kind: "assistant_message", text: "intermediate" }, { kind: "assistant_message", text: "final" },
    ];
    const main = [
      ...Array.from({ length: 90 }, (_, i) => ({ kind: "user_prompt", text: "line-" + i })),
      { kind: "tool_call", text: "read_file first" }, { kind: "tool_call", text: "read_file second" },
      ...child.slice(85, 89), { kind: "reasoning_block", text: "thought" },
      ...Array.from({ length: 22 }, (_, i) => ({ kind: "user_prompt", text: "tail-" + i })),
    ];
    const root = scenario?.root ?? (rich ? main : [{ kind: "user_prompt", text: "root-only" }, ...cards]);
    const children: Record<string, object[]> = scenario?.children ?? {
      "child-a": child, "child-b": [{ kind: "assistant_message", text: "other-only" }],
    };
    // 父子共享根事件序列。根项从 3 开始，与 cardUpdate 复用的锚点相同。
    let seq = root.length + 2;
    const anchors = new Map<string, number>();
    for (const [scope, rows] of Object.entries(children)) {
      if (scope === "child-b") continue;
      anchors.set(scope, seq + 1);
      seq += rows.length + Number(scope === "child-a");
    }
    if (rich) {
      Object.defineProperty(window, "sessionStorage", { get() { calls.push("sessionStorage"); return undefined; } });
    }
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (s: string) => { copied = s; } } });
    Object.assign(window, {
      cardUpdate(index: number, change: object, scope?: string) {
        const start = scope ? anchors.get(scope) : 3;
        if (start == null) throw Error("未登记的子代理");
        emit({ type: "stream_delta", subscriptionId: stream, frame: {
          streamId: "root", stamp: { ...stamp(++seq), anchorSeq: index + start }, mergeMode: "replace",
          delta: { itemKey: (scope ?? "k") + index, subagentSessionId: scope, turnIndex: 2,
            isComplete: true, textDelta: "", ...change },
        } });
      },
      agentProbe(mode: string) {
        if (mode === "delay") delay = true;
        if (mode === "fail") fail = true;
        if (mode === "release") release?.();
        if (mode === "child-insert" || mode === "child-pending") {
          const scope = "child-a";
          const last = children[scope]!.length - 1;
          const push = (itemKey: string, delta: object, anchor?: number) => {
            const next = stamp(++seq);
            emit({ type: "stream_delta", subscriptionId: stream, frame: {
              streamId: "root", stamp: { ...next, anchorSeq: anchor ?? next.anchorSeq }, mergeMode: "replace",
              delta: { subagentSessionId: scope, itemKey, turnIndex: 9, isComplete: true, textDelta: "", ...delta },
            } });
          };
          push(scope + last, { kind: "assistant_message", textDelta: mode, isComplete: false }, anchors.get(scope)! + last);
          if (mode === "child-insert") {
            push("new-line", { kind: "assistant_message", textDelta: "new child line" });
          } else {
            push("new-approval", { kind: "approval_card",
              approvalCard: { approvalId: "new", options: [], status: "pending", toolName: "live-child" } });
            push("new-question", { kind: "elicitation_card",
              elicitationCard: { elicitationId: "new", status: "pending", mode: "url",
                urlAuth: { displayHost: "question.test" }, questions: [] } });
          }
        }
        if (mode === "delegate") {
          emit({ type: "stream_delta", subscriptionId: stream, frame: {
            streamId: "root", stamp: stamp(++seq), mergeMode: "replace", delta: { itemKey: "agent-b",
              kind: "subagent_delegation", delegation: b, isComplete: true, textDelta: "", turnIndex: 2 },
          } });
          anchors.set("child-b", ++seq);
        }
        return { calls, copied };
      },
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(handler: (data: unknown) => void) {
          callbacks.set(callbacks.size + 1, handler);
          return callbacks.size;
        },
        async invoke(cmd: string, args: { event: string; handler: number;
          frame: { type: string; subscriptionId: string; target: { kind: string }; requestId: string;
            command: { action: string; payload: { sessionId: string; subagentSessionId?: string; cursorTurn?: number;
              direction: string; generation?: string } } } }) {
          if (cmd === "plugin:event|listen") {
            listeners.set(args.event, args.handler);
            return args.handler;
          }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { platform, nodeId: "L", grantedScope: "local_owner", connected: true, acceptedFeatures: [], connectionGeneration: 1 };
          if (cmd === "desktop_remote_nodes_list") return [];
          const f = args.frame;
          if (f.type === "subscribe" && f.target.kind !== "watch") stream = f.subscriptionId;
          if (rich && f.type !== "command") calls.push(f.type);
          if (f.type !== "command") return;
          const { action, payload } = f.command;
          const { sessionId, subagentSessionId: scope, cursorTurn } = payload;
          calls.push(action + "/" + (scope ?? ""));
          if (action === "session_history_page" && ((sessionId !== "root" && sessionId !== scenario?.extraSession?.sessionId) ||
              payload.direction !== (scope ? "forward_from_first" : "backward_from_latest") ||
              (scope && payload.generation !== "g") || (cursorTurn != null && (scope !== "child-a" || cursorTurn !== 10)))) {
            throw Error("Unexpected history request");
          }
          const isExtra = Boolean(scenario?.extraSession && sessionId === scenario.extraSession.sessionId);
          const later = cursorTurn === 10;
          const body = isExtra ? scenario!.extraSession!.root : later ? [{ kind: "user_prompt", text: "later-only" }] : scope ? children[scope]! : root;
          const start = scope ? anchors.get(scope)! + (later ? child.length : 0) : 3;
          const items = body.map((row, i) => ({ stamp: stamp(start + i), itemKey: later ? "later" : (scope ?? "k") + i,
            text: "", isComplete: true, mergeMode: "replace", subagentSessionId: scope,
            turnIndex: later ? 10 : scope === "child-a" ? Math.min(i, 9) : 2, ...row }));
          const data = action === "workspace_files_list" ? { sessionId, files: [{ path: "working.ts" }], truncated: false }
            : action === "session_list" ? { sessions: [
              { sessionId: "root", title: "Atlas", generation: "g", isRunning: true },
              ...(scenario?.extraSession ? [{ sessionId: scenario.extraSession.sessionId, title: scenario.extraSession.title, generation: "g", isRunning: false }] : []),
            ] }
            : action === "session_history_page" ? { sessionId, generation: "g", subagentSessionId: scope, items,
              nextCursorTurn: !isExtra && !later && scope === "child-a" ? 10 : null, nextContinuation: null,
              firstTurn: items[0]?.turnIndex ?? null, lastTurn: items.at(-1)?.turnIndex ?? null,
              firstTurnComplete: true, lastTurnComplete: true, boundarySeq: seq, persistedWatermarkSeq: seq, hasWriteGap: scope === "child-b" }
            : { sessionId, generation: "g", subagents: isExtra ? [] : (scenario?.agents ?? [a,
              { ...a, delegationId: "no", subagentSessionId: "", parentAnchorSeq: 2, hasHistory: false }]) };
          const reply = () => emit({ type: "command_result", requestId: f.requestId,
            outcome: { status: "ok", response: { action, data } } });
          if (scope && fail) {
            fail = false;
            emit({ type: "command_result", requestId: f.requestId,
              outcome: { status: "err", category: "invalid_request", message: "child-marker-error" } });
            return;
          }
          if (scope && delay) { delay = false; release = reply; }
          else if (cursorTurn && !release) release = reply;
          else reply();
        },
      },
    });
  }, { rich: sample, tools, platform, scenario: scenarioData });
  await page.goto("http://127.0.0.1:4175");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const probe = (mode = "") => page.evaluate(key => (window as typeof window & {
    agentProbe(value: string): { calls: string[]; copied: string }
  }).agentProbe(key), mode);
  const stage = page.locator(".stage");
  await button("Atlas").click();
  await expect(page.locator(".chat-resume-hint")).toBeVisible();
  for (const current of ["daylight", "obsidian", "slate"]) {
    if (current === theme) break;
    await button("切换主题 · " + current).click();
  }
  await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
  return { errors, probe, button, stage };
}
