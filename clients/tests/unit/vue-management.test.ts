import { expect, it } from "vitest";
import { setup, history, row, side, values, second, tick } from "../support/session-bridge";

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

it("PROT-061 迟到的改名回执不覆盖较新订阅", async () => {
  const f = await setup();
  try {
    void f.actions.read(row);
    await f.actions.edit("rename");
    const pending = f.actions.submit(values);
    const latest = { ...row, title: "更新后的标题" };
    f.push([latest]);
    f.reply("session_rename", { sessionId: row.sessionId });
    await tick();
    f.reply("session_list", { sessions: [latest] });
    await pending;
    expect(f.node().sessions[0]?.title).toBe(latest.title);
    expect(f.commands().filter(c => c.command.action === "session_rename")).toHaveLength(1);
  } finally { f.dispose(); }
});

it("PROT-062 创建结果未知时核实列表，新连接不会复用旧请求", async () => {
  const ids = new Set(["wb-1"]);
  for (const title of ["Name", "Name", "Other"]) {
    const f = await setup();
    try {
      expect(f.commands().some(c => c.command.action === "session_create")).toBe(false);
      const opening = f.actions.edit("create");
      f.reply("harness_config_list", { harnesses: [{ enabled: true, harnessId: "custom" }] });
      await opening;
      const pending = f.actions.submit({ ...values, title });
      const request = f.commands().at(-1)!;
      expect(request.command.action).toBe("session_create");
      f.deliver({ type: "command_result", requestId: request.requestId,
        outcome: { status: "err", category: "receipt_unavailable", message: "请核实操作结果" } });
      await pending;
      expect(f.s.warning).toContain("核对");
      expect(f.commands().filter(c => c.command.action === "session_create")).toHaveLength(1);
      for (const frame of f.commands()) {
        expect(ids.has(frame.requestId)).toBe(false);
        ids.add(frame.requestId);
      }
    } finally { f.dispose(); }
  }
});
