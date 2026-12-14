import { expect } from "vitest";
import type { ClientFrame } from "@auriga/contract-client";
import { sessionActions } from "../../apps/desktop-workbench/vue/actions/management";
import { startDirectory } from "../../apps/desktop-workbench/vue/app/runtime/directory";
import type { DirectoryBridge } from "../../apps/desktop-workbench/vue/backend/desktop";

const tick = () => new Promise(resolve => setTimeout(resolve, 0));
const row = { sessionId: "s", generation: "g", isRunning: false, title: "same" };
const second = { ...row, sessionId: "b" };
const values = { path: "/sample", title: "Name", driver: "custom" };
const history = (key = "second", cursor: number | null = 8) => ({
  sessionId: "s", generation: "g", nextCursorTurn: cursor, persistedWatermarkSeq: 11, boundarySeq: 11, firstTurnComplete: true, lastTurnComplete: true, hasWriteGap: false,
  items: [{ itemKey: key, kind: "tool_call", text: key, turnIndex: 1,
    stamp: { anchorSeq: key === "second" ? 2 : 1, eventSeq: 2, generation: "g" },
    approvalCard: { raw: { extra: 1 } }, payloadRawBytes: 10 }],
});
const side = { sessionId: "s", generation: "g", subagents: [{ delegationId: "child", parentAnchorSeq: 1 }] };

async function setup(remote = false, stage?: NonNullable<DirectoryBridge["stage"]>, scope = "remote_client") {
  const frames: { id: string; frame: ClientFrame }[] = [];
  const handlers = new Map<string, (data: unknown) => void>();
  const snapshot = { nodeId: "R", status: "connected" as const, grantedScope: scope,
    label: "Test", acceptedFeatures: [], connectionGeneration: 1 };
  const bridge: DirectoryBridge = {
    ...(stage && { stage }),
    async on(name, receive) {
      handlers.set(name, receive as (v: unknown) => void);
      return () => { handlers.delete(name); };
    },
    async send(id, frame) { frames.push({ id: id ?? "L", frame }); },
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
    if (remote) fire("remote-server-frame", { nodeId: id, frame });
    else fire("server-frame", frame);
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
  function push(rows: typeof row[]) {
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
  return { actions, directory, frames, fire, handlers, deliver, snapshot, s: actions.state, commands, reply, push, node, dispose, switchConnection };
}

export { setup, history, row, side, values, second, tick };
