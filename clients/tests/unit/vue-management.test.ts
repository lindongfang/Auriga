import { expect, it, vi } from "vitest";
import type { SessionCreatedResult, SessionMutationAck, TimelineGenerationToken } from "@auriga/contract-client";
import { sessionActions } from "../../apps/desktop/vue/actions/management";
import { setup, history, row, side, values, second, tick } from "../support/session-bridge";

const created = { sessionId: "created", generation: "new" as TimelineGenerationToken } satisfies SessionCreatedResult;
const added = { ...row, ...created, harnessId: values.driver, workspacePath: "/resolved" };

async function creating() {
  const f = await setup(true);
  const remember = vi.fn();
  const actions = sessionActions("R", f.directory.sessions("R", f.node().epoch)!,
    () => f.node().sessions, undefined, undefined, remember);
  const opened = actions.edit("create");
  f.reply("harness_config_list", { harnesses: [{ enabled: true, harnessId: values.driver }] });
  await opened;
  const pending = actions.submit(values);
  const commands = (action: string) => f.commands().filter(command => command.command.action === action);
  const done = () => { actions.dispose(); f.dispose(); };
  return { ...f, pending, remember, state: actions.state, done, commands };
}

it.each(["blank-id", "existing", "no-generation", "blank-generation", "wrong-generation", "wrong-driver",
  "missing", "refresh-failed", "denied", "unavailable", "disconnect"])(
  "IVW-003 创建未核实不记路径、不重发 %s", async issue => {
    const f = await creating();
    const request = f.commands("session_create")[0]!;
    if (issue === "disconnect") f.switchConnection();
    if (issue === "denied" || issue === "unavailable") {
      f.deliver({ type: "command_result", requestId: request.requestId, outcome: { status: "err",
        category: issue === "denied" ? "unauthorized" : "receipt_unavailable", message: "private-marker" } });
    } else {
      const bad: Record<string, object> = {
        "blank-id": { sessionId: " " }, existing: { sessionId: "s" }, "no-generation": { generation: undefined },
        "blank-generation": { generation: "  " },
      };
      f.reply("session_create", { ...created, ...bad[issue] });
    }
    await tick();
    if (f.commands("session_list").length > 1) {
      const next = { ...added, generation: issue === "wrong-generation" ? "later" : created.generation,
        harnessId: issue === "wrong-driver" ? "other" : values.driver };
      f.reply("session_list", { sessions: issue === "missing" ? [row] : [row, next] }, issue === "refresh-failed");
    }
    await f.pending;
    expect(f.remember).not.toHaveBeenCalled();
    expect(f.state.feedback).toBe("");
    expect(f.state.warning).not.toContain("private-marker");
    if (issue !== "disconnect") expect(f.state.warning).toContain(issue === "denied" ? "拒绝" : "核对");
    if (issue === "unavailable") expect(f.state.warning).toContain("未知");
    expect(f.commands("session_create")).toHaveLength(1);
    f.done();
  });

it.each(["query", "watch", "newer-generation", "during-confirm"])("IVW-003 创建后只信同代授权摘要与提交路径 %s", async source => {
  const f = await creating();
  const next = { ...added, title: "可信标题", generation: source === "newer-generation" ? "later" : "new" };
  if (source !== "query") f.push([row, next]);
  f.reply("session_create", created);
  if (source === "during-confirm") queueMicrotask(() => f.push([row, { ...next, generation: "later" }]));
  await tick();
  if (f.commands("session_list").length > 1)
    f.reply("session_list", { sessions: [row, source === "query" ? next : { ...added, title: "旧标题" }] });
  await f.pending;
  if (source === "newer-generation" || source === "during-confirm") {
    expect(f.remember).not.toHaveBeenCalled();
    expect(f.state.feedback).toBe("");
  } else {
    expect(f.remember).toHaveBeenCalledExactlyOnceWith("R", values.path);
    expect(f.state.feedback).toContain("已创建");
  }
  const summary = f.node().sessions.find(r => r.sessionId === created.sessionId);
  expect(summary?.title).toBe("可信标题");
  expect(summary?.options).toBeUndefined();
  f.done();
});

it.each(["mismatch", "newer-generation", "newer-title", "missing"])(
  "IVW-003 改名只确认原目标，晚到回执不能覆盖授权快照 %s", async issue => {
    const f = await setup(true);
    await f.actions.edit("rename", "", f.node().sessions[0]);
    const pending = f.actions.submit(values);
    const latest = { ...row, generation: issue === "newer-generation" ? "later" : "g", title: "更新的标题" };
    f.push(issue === "missing" ? [second] : [latest]);
    f.actions.reconcile();
    f.reply("session_rename", { sessionId: issue === "mismatch" ? "other" : row.sessionId } satisfies SessionMutationAck);
    await tick();
    if (f.commands().filter(c => c.command.action === "session_list").length > 1)
      f.reply("session_list", { sessions: [row] });
    await pending;
    expect(f.node().sessions[0]?.title).toBe(issue === "missing" ? second.title : latest.title);
    expect(f.s.feedback).toBe(issue === "newer-title" ? "会话已重命名" : "");
    expect(f.commands().filter(c => c.command.action === "session_rename")).toHaveLength(1);
    f.dispose();
  });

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
  f.reply("session_create", created);
  await tick();
  f.push([second, added]);
  f.reply("session_list", { sessions: [row] });
  await pending;
  expect(f.node().sessions).toMatchObject([second, added]);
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
  f.reply(action, kind === "rename" ? { sessionId: "s" } satisfies SessionMutationAck :
    { sessionId: "s", deleted: true, archived: kind === "archive" });
  await tick();
  f.reply("session_list", { sessions: kind === "rename" ? [{ ...row, title: "Name" }] : [] });
  await pending;
  expect(f.s.selected).toBeNull();
  f.dispose();
});

it("VSMS-005 无持久快照的新会话返回空历史", async () => {
  const f = await setup();
  const pending = f.actions.read(row);
  f.reply("session_history_page", history("empty", null));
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
  expect(f.s.warning).toContain("拒绝");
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
  const older = history("first", null);
  const latest = history();
  f.reply("session_history_page", { ...older, lastTurn: latest.lastTurn, items: [...older.items, ...latest.items] });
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
  f.reply("session_subagents_list", { ...side, sessionId: "b",
    subagents: side.subagents.map(entry => ({ ...entry, parentSessionId: "b" })) });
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
