type Probe = {
  paged: boolean;
  cursor: number;
  retired: WeakRef<Element>[];
  cards: Map<string, WeakRef<object>>;
  bridge: () => number[];
  child: () => void;
  active: () => number;
  histories: number;
  historyPages: number;
  follows: number;
  tick: (n: number) => void;
};

declare global {
  interface Window { bench: Probe }
}

export function install(soak = false) {
  const callbacks = new Map<number, (event: unknown) => void>();
  const listeners = new Map<string, number>();
  const streams = new Map<string, string>();
  const emit = (payload: object) => callbacks.get(listeners.get("auriga://server-frame")!)!({ payload });
  const sessions = Array.from({ length: 20 }, (_, i) => ({
    sessionId: "s" + i, title: "Bench" + i, workspacePath: "/case/" + i, isRunning: true, generation: "g",
  }));
  const base = Array.from({ length: 8000 }, (_, i) => "line-" + i).join("\n");
  function approval(sessionId: string) {
    const approvalCard = { approvalId: "root", toolName: "read", status: "pending", options: [] };
    window.bench.cards.set(sessionId, new WeakRef(approvalCard));
    return { kind: "approval_card", approvalCard };
  }
  const pending = new Map<string, { token: string; end: number }>();
  let tokenId = 0;
  function response(action: string, { sessionId, path, cursorTurn, continuation, direction, generation, subagentSessionId }: {
    sessionId: string; path: string; cursorTurn?: number | null; continuation?: string;
    direction?: string; generation?: string | null; subagentSessionId?: string | null;
  }) {
    switch (action) {
      case "session_list": return { sessions };
      case "session_subagents_list": return { sessionId, generation: "g", subagents: soak ? [{
        delegationId: "d", subagentSessionId: "child", parentSessionId: sessionId,
        parentAnchorSeq: 1, parentTurnIndex: 0, status: "running", title: "Child", hasHistory: true,
      }] : [] };
      case "session_history_page": {
        if (direction !== "backward_from_latest" || subagentSessionId != null || (generation != null && generation !== "g")) {
          throw Error("Unexpected benchmark history scope");
        }
        window.bench.historyPages++;
        if (continuation == null) window.bench.histories++;
        if (window.bench.paged) {
          if (continuation != null || (cursorTurn != null && cursorTurn !== 9)) throw Error("Unexpected turn cursor");
          const start = cursorTurn == null ? 10 : 0;
          return { sessionId, generation: "g", boundarySeq: 20, persistedWatermarkSeq: 20, hasWriteGap: false,
            firstTurn: start, lastTurn: start + 9, firstTurnComplete: true, lastTurnComplete: true,
            nextCursorTurn: start ? 9 : null, nextContinuation: null, items: Array.from({ length: 10 }, (_, i) => {
              const turn = start + i;
              return { itemKey: "k" + turn, kind: "assistant_message", turnIndex: turn, mergeMode: "replace",
                text: "row-" + turn + "\n\n" + ("**Markdown** " + turn + "\n\n").repeat(4 + turn % 6),
                stamp: { generation: "g", eventSeq: turn + 1, anchorSeq: turn + 1 }, isComplete: true };
            }) };
        }
        // 同轮一万项从最新锚点倒序取页。每帧先达到 1000 项上限，帧内正序。
        const prior = pending.get(sessionId);
        if (cursorTurn != null || (continuation ?? null) !== (prior?.token ?? null)) throw Error("Unexpected history continuation");
        const end = prior?.end ?? 10000;
        const start = end - 1000;
        const nextContinuation = start > 0 ? (++tokenId).toString(16).padStart(32, "0") : null;
        if (nextContinuation) pending.set(sessionId, { token: nextContinuation, end: start });
        else pending.delete(sessionId);
        return { sessionId, generation: "g", boundarySeq: 10000, persistedWatermarkSeq: 10000, hasWriteGap: false,
          firstTurn: 0, lastTurn: 0, firstTurnComplete: start === 0, lastTurnComplete: end === 10000,
          nextCursorTurn: null, nextContinuation, items: Array.from({ length: end - start }, (_, offset) => {
            const i = start + offset;
            return { itemKey: "k" + i, kind: "assistant_message", turnIndex: 0, mergeMode: "replace",
              text: sessionId + "-row-" + i, ...(soak && i === 1 ? approval(sessionId) : {}),
              stamp: { generation: "g", eventSeq: i + 1, anchorSeq: i + 1 }, isComplete: i !== 9999 };
          }) };
      }
      case "workspace_files_list":
        return { sessionId, truncated: false, files: Array.from({ length: 50000 }, (_, i) =>
          ({ path: "src/file-" + i + ".ts", changeKind: "modified" })) };
      case "workspace_read_file":
        return { sessionId, path, isBinary: false, exceedsSizeLimit: false, baseContent: base,
          content: base.replace(/line-\d+00\b/g, match => "changed-" + match) };
      default: throw new Error("Unexpected benchmark command " + action);
    }
  }
  window.bench = {
    paged: false,
    cursor: 0, retired: [], cards: new Map(), bridge: () => [listeners.size, callbacks.size],
    child() {
      emit({ type: "stream_delta", subscriptionId: streams.get("s0"), frame: {
        streamId: "s0", mergeMode: "replace", stamp: { generation: "g", eventSeq: 10001, anchorSeq: 1 },
        delta: { itemKey: "gate", subagentSessionId: "child", kind: "approval_card", turnIndex: 0,
          isComplete: false, textDelta: "", approvalCard: {
            approvalId: "pending-child", toolName: "read", status: "pending", options: [],
          } },
      } });
    },
    active: () => streams.size, histories: 0, historyPages: 0, follows: 0,
    tick(n) {
      for (const [streamId, subscriptionId] of streams) {
        emit({ type: "stream_delta", subscriptionId, frame: { streamId, mergeMode: soak ? "replace" : "append",
          stamp: { generation: "g", eventSeq: 10000 + n, anchorSeq: 10000 },
          delta: { itemKey: "k9999", turnIndex: 0, kind: "assistant_message", isComplete: false,
            textDelta: "\n- **" + streamId + "-step-" + n + "**" } } });
      }
    },
  };
  Object.assign(window, {
    isTauri: true,
    __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
    __TAURI_INTERNALS__: {
      transformCallback(handler: (event: unknown) => void) {
        callbacks.set(callbacks.size + 1, handler);
        return callbacks.size;
      },
      async invoke(cmd: string, args: { event: string; handler: number;
        frame: { type: string; subscriptionId: string; target: { kind: string; streamId: string;
          resumeCursor: { generation: string; lastEventSeq: number } | null };
          command: { action: string; payload: { sessionId: string; path: string } }; requestId: string } }) {
        if (cmd === "plugin:event|listen") { listeners.set(args.event, args.handler); return args.handler; }
        if (cmd === "plugin:event|unlisten") return;
        if (cmd === "desktop_bootstrap_state") return { nodeId: "L", grantedScope: "local_owner",
          connected: true, protocolVersion: 1, productVersion: "1", acceptedFeatures: [] };
        if (cmd === "desktop_remote_nodes_list") return [];
        const f = args.frame;
        if (f.type === "subscribe" && f.target.kind === "cursor_stream") {
          if (f.target.streamId === "s0" && f.target.resumeCursor?.generation === "g") {
            window.bench.cursor = f.target.resumeCursor.lastEventSeq;
          } else if (f.target.streamId === "s0") window.bench.cursor = -1;
          window.bench.follows++;
          streams.set(f.target.streamId, f.subscriptionId);
        }
        if (f.type === "unsubscribe") {
          for (const [id, sub] of streams) if (sub === f.subscriptionId) streams.delete(id);
        }
        if (f.type !== "command") return;
        const { action, payload } = f.command;
        emit({ type: "command_result", requestId: f.requestId,
          outcome: { status: "ok", response: { action, data: response(action, payload) } } });
      },
    },
  });
}
