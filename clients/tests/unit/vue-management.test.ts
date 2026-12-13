import { expect, it } from "vitest";
import type { ClientFrame } from "@auriga/contract-client";
import { sessionActions } from "../../apps/desktop-workbench/vue/actions/management";
import { startDirectory } from "../../apps/desktop-workbench/vue/app/runtime/directory";
import type { DirectoryBridge } from "../../apps/desktop-workbench/vue/backend/desktop";

const tick = () => new Promise(resolve => setTimeout(resolve, 0));
const row = { sessionId: "s", generation: "g", isRunning: false, title: "same" };
const second = { ...row, sessionId: "b" };
const values = { path: "/sample", title: "Name", driver: "custom" };
const history = (key = "second", cursor: number | null = 8) => ({
  sessionId: "s", generation: "g", nextCursorTurn: cursor, persistedWatermarkSeq: 11, hasWriteGap: false,
  items: [{ itemKey: key, kind: "tool_call", text: key, turnIndex: 1,
    stamp: { anchorSeq: key === "second" ? 2 : 1, eventSeq: 2, generation: "g" },
    approvalCard: { raw: { extra: 1 } }, payloadRawBytes: 10 }],
});
const side = { sessionId: "s", generation: "g", subagents: [{ delegationId: "child", parentAnchorSeq: 1 }] };

async function setup(remote = false) {
  const frames: { id: string; frame: ClientFrame }[] = [];
  const handlers = new Map<string, (data: unknown) => void>();
  const snapshot = { nodeId: "R", status: "connected" as const, grantedScope: "remote_client",
    label: "Test", acceptedFeatures: [], connectionGeneration: 1 };
  const bridge: DirectoryBridge = {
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
    const watch = frames.filter(x => x.id === id && x.frame.type === "subscribe").at(-1)!.frame;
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
  function dispose() {
    actions.dispose();
    directory.dispose();
    expect(commands().some(c => /probe|prompt|warm|resume|start/.test(c.command.action))).toBe(false);
  }
  function switchConnection() {
    actions.dispose();
    fire("remote-node-state", { ...snapshot, connectionGeneration: 2 });
  }
  return { actions, s: actions.state, commands, reply, push, node, dispose, switchConnection };
}

it.each([true, false])("VSMS-001 按节点取配置，纯净建会话 %s", async remote => {
  const f = await setup(remote);
  const a = f.actions;
  const open = a.edit("create");
  f.reply("harness_config_list", { harnesses: [{ enabled: false, harnessId: "off" },
    { enabled: true, harnessId: "default" }, { enabled: true, harnessId: "custom", defaultPermissionMode: "observed" }] });
  await open;
  expect(f.s.editor?.drivers?.map(d => d.id)).toEqual(["default", "custom"]);
  await a.submit({ ...values, path: " " });
  await a.submit({ ...values, driver: "off" });
  const title = remote ? "Name" : "";
  const pending = a.submit({ ...values, title });
  await a.submit(values);
  expect(f.commands().map(c => c.command.action)).toEqual(["session_list", "harness_config_list", "session_create"]);
  expect(f.commands().at(-1)?.command.payload).toEqual({ workspacePath: "/sample", harnessId: "custom", title: title || null });
  f.reply("session_create", { sessionId: "created" });
  await tick();
  f.push([second]);
  f.reply("session_list", { sessions: [row] });
  await pending;
  expect(f.node().sessions).toEqual([second]);
  f.dispose();
});

it.each(["rename", "archive", "restore", "delete"] as const)("VSMS-002 确认和去重 %s", async kind => {
  const f = await setup();
  const a = f.actions;
  if (kind === "restore") {
    f.push([second]);
    const listing = a.list(true);
    f.reply("session_list", { sessions: [{ ...row, archived: true }, second] });
    await listing;
    expect(f.s.archives).toEqual([row]);
  }
  void a.read(row);
  await a.edit(kind);
  a.cancel();
  await a.submit(values);
  await a.edit(kind);
  if (kind === "rename") await a.submit({ ...values, title: " " });
  const pending = a.submit(values);
  await a.submit(values);
  const action = kind === "rename" ? "session_rename" : kind === "delete" ? "session_delete_hard" : "session_archive";
  const commands = f.commands().filter(c => c.command.action === action);
  expect(commands).toHaveLength(1);
  expect(commands[0]?.command.payload).toEqual(kind === "rename" ? { sessionId: "s", title: "Name" } :
    { sessionId: "s", cleanupWorktree: false, ...(kind === "delete" ? {} : { archived: kind === "archive" }) });
  f.reply(action, { sessionId: "s", deleted: true, archived: kind === "archive" });
  await tick();
  f.reply("session_list", { sessions: [] });
  await pending;
  expect(f.s.selected).toBeNull();
  f.dispose();
});

it("VSMS-005 无持久快照的新会话返回空历史", async () => {
  const f = await setup();
  const pending = f.actions.read(row);
  f.reply("session_history_page", { ...history("empty", null), generation: null, items: [] });
  f.reply("session_subagents_list", { ...side, generation: null, subagents: [] });
  await pending;
  expect(f.s.history?.mainItems).toEqual([]);
  expect(f.s.readError).toBe(false);
  f.dispose();
});

it("VSMS-003 写入拒绝及换代，旧确认不能重放", async () => {
  const f = await setup(true);
  void f.actions.read(row);
  await f.actions.edit("rename");
  const pending = f.actions.submit(values);
  f.reply("session_rename", {}, true);
  await pending;
  expect(f.s.warning).toContain("未获确认");
  expect(f.s.warning).not.toContain("private-marker");
  await f.actions.edit("delete");
  f.switchConnection();
  await f.actions.submit(values);
  expect(f.commands().some(c => c.command.action === "session_delete_hard")).toBe(false);
  f.dispose();
});

it.each(["config", "archive", "write"] as const)("VSMS-003 迟到结果 %s", async kind => {
  const f = await setup(true);
  if (kind === "write") {
    void f.actions.read(row);
    await f.actions.edit("rename");
  }
  const pending = kind === "config" ? f.actions.edit("create") :
    kind === "archive" ? f.actions.list(true) : f.actions.submit(values);
  f.switchConnection();
  await pending;
  expect(f.s.editor).toBeNull();
  expect(f.s.feedback + f.s.warning).toBe("");
  expect(f.s.archives).toEqual([]);
  f.dispose();
});

it("VSMS-004 冷会话摘要与持久快照分代，重叠页、结构化投影、游标", async () => {
  const f = await setup();
  const cold = { ...row, generation: "host-boot-fallback" };
  f.push([cold]);
  const first = f.actions.read(cold);
  f.reply("session_subagents_list", side);
  f.reply("session_history_page", history());
  await first;
  expect(f.s.history?.generation).toBe("g");
  const earlier = f.actions.read(cold, true);
  await f.actions.read(cold, true);
  f.reply("session_history_page", { ...history("first", null), items: [...history("first").items, ...history().items] });
  await earlier;
  await f.actions.read(cold, true);
  expect(f.commands().slice(1).map(c => c.command.action)).toEqual(["session_history_page", "session_subagents_list", "session_history_page"]);
  expect(f.commands().at(-1)?.command.payload).toMatchObject({ cursorTurn: 8, turnsPerPage: 10, generation: "g",
    direction: "backward_from_latest", subagentSessionId: null });
  expect(f.s.history?.mainItems.map(x => x.itemKey)).toEqual(["first", "second"]);
  expect(f.s.history?.mainItems[0]?.approvalCard).toEqual({ raw: { extra: 1 } });
  expect(f.s.history?.subagentIndex).toHaveLength(1);
  f.dispose();
});

it.each(["page", "side", "generation", "next"])("VSMS-005 冲突及缺口 %s", async kind => {
  const f = await setup();
  const first = f.actions.read(row);
  f.reply("session_history_page", history(), kind === "page");
  f.reply("session_subagents_list", kind === "generation" ? { ...side, generation: "old" } : side, kind === "side");
  await first;
  if (kind === "next") {
    const next = f.actions.read(row, true);
    const page = history("first", null);
    page.items[0]!.stamp.generation = "new";
    f.reply("session_history_page", { ...page, generation: "new" });
    await next;
    expect(f.s.history?.mainItems).toHaveLength(1);
  }
  expect(f.s.readError).toBe(true);
  const retry = f.actions.read(row);
  f.reply("session_history_page", { ...history(), hasWriteGap: true });
  f.reply("session_subagents_list", side);
  await retry;
  expect(f.s.history?.hasWriteGap).toBe(true);
  expect(f.s.readError).toBe(false);
  f.dispose();
});

it("VSMS-005 旧页和已移除的详情失效", async () => {
  const f = await setup();
  const old = f.actions.read(row);
  const fresh = f.actions.read(second);
  f.reply("session_history_page", { ...history(), sessionId: "b" });
  f.reply("session_subagents_list", { ...side, sessionId: "b" });
  await fresh;
  f.reply("session_history_page", history(), false, 0);
  f.reply("session_subagents_list", side, false, 0);
  await old;
  expect(f.s.history?.sessionId).toBe("b");
  f.push([row]);
  f.actions.reconcile();
  expect(f.s.history).toBeNull();
  f.dispose();
});

it("VSMS-001 空配置和取消时没有写入", async () => {
  const f = await setup();
  const empty = f.actions.edit("create");
  f.reply("harness_config_list", { harnesses: [] });
  await empty;
  expect(f.s.editor?.drivers).toEqual([]);
  await f.actions.submit(values);
  f.actions.cancel();
  const cancelled = f.actions.edit("create");
  f.actions.cancel();
  f.reply("harness_config_list", { harnesses: [{ enabled: true, harnessId: "custom" }] });
  await cancelled;
  await f.actions.submit(values);
  expect(f.commands().map(c => c.command.action)).toEqual(["session_list", "harness_config_list", "harness_config_list"]);
  f.dispose();
});
