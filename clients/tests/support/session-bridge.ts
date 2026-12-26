import { expect } from "vitest";
import type { ClientFrame, SubscriptionTarget, SessionSubagentsListResult, TimelineGenerationToken } from "@auriga/contract-client";
import { sessionActions } from "../../apps/desktop/vue/actions/management";
import { startDirectory } from "../../apps/desktop/vue/app/runtime/directory";
import type { DirectoryBridge } from "../../apps/desktop/vue/backend/desktop";

type StreamFrame = Extract<ClientFrame, { type: "subscribe" }> & {
  target: Extract<SubscriptionTarget, { kind: "cursor_stream" }>;
};

export function isStream(frame: ClientFrame): frame is StreamFrame {
  return frame.type === "subscribe" && frame.target.kind === "cursor_stream";
}

const tick = () => new Promise(resolve => setTimeout(resolve, 0));
const row = { sessionId: "s", generation: "g", isRunning: false, title: "same" };
const second = { ...row, sessionId: "b" };
const values = { path: "/sample", title: "Name", driver: "custom" };
function history(key = "second", cursor: number | null = 8) {
  const turnIndex = key === "first" ? 8 : 9;
  const boundarySeq = key === "empty" ? 0 : 11;
  const items = key === "empty" ? [] : [{
    itemKey: key, kind: "tool_call", text: key, turnIndex, isComplete: true, mergeMode: "replace",
    stamp: { anchorSeq: key === "second" ? 2 : 1, eventSeq: 2, generation: "g" },
    approvalCard: { raw: { extra: 1 } }, payloadRawBytes: 10,
  }];
  return { sessionId: "s", generation: items.length ? "g" : null, nextCursorTurn: cursor, nextContinuation: null,
    boundarySeq, persistedWatermarkSeq: boundarySeq, hasWriteGap: false, items,
    firstTurn: items.at(0)?.turnIndex ?? null, lastTurn: items.at(-1)?.turnIndex ?? null,
    firstTurnComplete: true, lastTurnComplete: true };
}
const side = { sessionId: "s", generation: "g" as TimelineGenerationToken, subagents: [{ delegationId: "child", parentAnchorSeq: 1,
  parentSessionId: "s", parentTurnIndex: 8, subagentSessionId: "child", title: "child", status: "completed",
  hasHistory: false }] } satisfies SessionSubagentsListResult;

async function setup(remote = false, stage?: NonNullable<DirectoryBridge["stage"]>, scope = "remote_client") {
  const frames: { id: string; frame: ClientFrame; connectionGeneration: number | undefined }[] = [];
  const handlers = new Map<string, (data: unknown) => void>();
  const snapshot = { nodeId: "R", status: "connected" as const, grantedScope: scope,
    label: "Test", acceptedFeatures: [], connectionGeneration: 1 };
  const bridge: DirectoryBridge = {
    ...(stage && { stage }),
    async on(name, receive) {
      handlers.set(name, receive as (v: unknown) => void);
      return () => { handlers.delete(name); };
    },
    async send(id, frame, connectionGeneration?: number) { frames.push({ id: id ?? "L", frame, connectionGeneration }); },
    async bootstrap() {
      return { nodeId: "L", connected: true, protocolVersion: 1, productVersion: "1",
        grantedScope: "local_owner", acceptedFeatures: [] };
    },
    async remotes() { return [snapshot, { ...snapshot, nodeId: "N", grantedScope: "remote_notifier" }]; },
  };
  const directory = startDirectory(bridge);
  const id = remote ? "R" : "L";
  const node = () => directory.nodes.value.find(n => n.nodeId === id)!;
  const fire = (event: string, payload: unknown) => handlers.get("auriga://" + event)?.(payload);
  function deliver(frame: object) {
    if (!remote) return fire("server-frame", frame);
    const sent = frames.findLast(entry => entry.id === id && (
      ("requestId" in frame && entry.frame.type === "command" && entry.frame.requestId === frame.requestId) ||
      ("subscriptionId" in frame && entry.frame.type === "subscribe" && entry.frame.subscriptionId === frame.subscriptionId)));
    fire("remote-server-frame", { nodeId: id, connectionGeneration: sent?.connectionGeneration, frame });
  }
  function commands() {
    return frames.filter(x => x.id === id).map(x => x.frame).filter(f => f.type === "command");
  }
  function reply(action: string, data: object, error = false, index = -1) {
    const f = commands().filter(x => x.command.action === action).at(index)!;
    deliver({ type: "command_result", requestId: f.requestId, outcome: error
      ? { status: "err", category: "unauthorized", message: "private-marker" }
      : { status: "ok", response: { action, data } } });
  }
  let revision = 0;
  function push<T extends typeof row>(rows: readonly T[]) {
    const watch = frames.filter(x => x.id === id && x.frame.type === "subscribe" && x.frame.target.kind === "watch").at(-1)!.frame;
    if (watch.type !== "subscribe") throw new Error("no watch");
    deliver({ type: "watch_update", subscriptionId: watch.subscriptionId, revision: ++revision,
      state: { topic: "sessions_summary", snapshot: rows } });
  }
  await tick();
  expect(frames.some(x => x.id === "N")).toBe(false);
  expect(commands().map(c => c.command.action)).toEqual(["session_list"]);
  reply("session_list", { sessions: [row, second] });
  await tick();
  const actions = sessionActions(id, directory.sessions(id, node().epoch)!, () => node().sessions);
  function dispose(allowPrompt = false) {
    actions.dispose();
    directory.dispose();
    expect(commands().some(c => /probe|warm|resume|start|steer|config_update/.test(c.command.action) ||
      (!allowPrompt && /prompt/.test(c.command.action)))).toBe(false);
  }
  function switchConnection() {
    actions.dispose();
    fire("remote-node-state", { ...snapshot, connectionGeneration: 2 });
  }
  return { bridge, actions, directory, frames, fire, handlers, deliver, snapshot, s: actions.state, commands, reply, push, node, dispose, switchConnection };
}

export { setup, history, row, side, values, second, tick };
