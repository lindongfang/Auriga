import { expect, type Page } from "@playwright/test";

export async function openAgentSession(page: Page, theme = "daylight", sample = false, tools: string[] = [], scenario?: { root: object[]; agents: object[]; children: Record<string, object[]> }, platform?: string) {
  const errors: string[] = [];
  page.on("pageerror", e => errors.push(e.message));
  page.on("console", e => { if (e.type() === "error" || e.text().includes("child-marker")) errors.push(e.type()); });
  const scenarioData = scenario;
  await page.addInitScript(({ rich, tools, scenario, platform }: { platform: string | undefined; rich: boolean; tools: string[]; scenario: typeof scenarioData }) => {
    const callbacks = new Map<number, (event: unknown) => void>();
    const listeners = new Map<string, number>();
    const emit = (payload: object) => callbacks.get(listeners.get("auriga://server-frame")!)!({ payload });
    const a = { delegationId: "id-a", subagentSessionId: "child-a", title: "Research", status: "running", parentAnchorSeq: 1 };
    const b = { ...a, delegationId: "id-b", subagentSessionId: "child-b", title: "Review", status: "completed" };
    const calls: string[] = [];
    let seq = 30, delay = false;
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
    if (rich) {
      Object.defineProperty(window, "sessionStorage", { get() { calls.push("sessionStorage"); return undefined; } });
    }
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (s: string) => { copied = s; } } });
    Object.assign(window, {
      cardUpdate(index: number, change: object) {
        emit({ type: "stream_delta", subscriptionId: stream, frame: {
          streamId: "root", stamp: { ...stamp(++seq), anchorSeq: index + 3 }, mergeMode: "replace",
          delta: { itemKey: "k" + index, turnIndex: 2, isComplete: true, textDelta: "", ...change },
        } });
      },
      agentProbe(mode: string) {
        if (mode === "delay") delay = true;
        if (mode === "fail") fail = true;
        if (mode === "release") release?.();
        if (mode === "delegate") emit({ type: "stream_delta", subscriptionId: stream, frame: {
          streamId: "root", stamp: stamp(30), mergeMode: "replace", delta: { itemKey: "agent-b",
            kind: "subagent_delegation", delegation: b, isComplete: true, textDelta: "", turnIndex: 1 },
        } });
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
            command: { action: string; payload: { sessionId: string; subagentSessionId?: string; cursorTurn?: number } } } }) {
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
          const body = scenario ? (scope ? scenario.children[scope] ?? [] : scenario.root) : !scope && rich ? main : !scope ? [{ kind: "user_prompt", text: "root-only" }, ...cards]
            : scope === "child-b" ? [{ kind: "assistant_message", text: "other-only" }]
            : cursorTurn ? [{ kind: "user_prompt", text: "next-child-row", turnIndex: 3 }] : child;
          const items = body.map((row, i) => ({ stamp: stamp(cursorTurn ? 130 : i + 3), itemKey: cursorTurn ? "next-child-row" : (scenario && scope ? scope : "k") + i,
            text: "", isComplete: true, turnIndex: 2, subagentSessionId: scope, ...row }));
          const data = action === "session_list" ? { sessions: [
            { sessionId: "root", title: "Atlas", generation: "g", isRunning: true }] }
            : action === "session_history_page" ? { sessionId, generation: "g", subagentSessionId: scope, items,
              nextCursorTurn: !cursorTurn && scope === "child-a" ? 3 : null, persistedWatermarkSeq: scope ? 130 : 20, boundarySeq: scope ? 130 : 20, firstTurnComplete: true, lastTurnComplete: true, hasWriteGap: scope === "child-b" }
            : { sessionId, generation: "g", subagents: scenario?.agents ?? [a, { ...a, delegationId: "no", subagentSessionId: "" }] };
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
  const probe = (mode = "") => page.evaluate(key => (window as Window & {
    agentProbe(value: string): { calls: string[]; copied: string }
  }).agentProbe(key), mode);
  const stage = page.locator(".stage");
  await button("管理会话").click();
  await button("Atlas").click();
  await expect(button("停止跟随")).toBeVisible();
  for (const current of ["daylight", "obsidian", "slate"]) {
    if (current === theme) break;
    await button("切换主题 · " + current).click();
  }
  await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
  return { errors, probe, button, stage };
}
