import { expect, it } from "vitest";
import type { SessionCreatedResult, SessionForkedResult, TimelineGenerationToken } from "@auriga/contract-client";
import { setup, row, values, tick } from "../support/session-bridge";
import { worktree, managedPath, canFork } from "../../apps/desktop/vue/shared/worktree";

const source = { ...row, workspacePath: "/sample", harnessId: "custom", capabilities: { supportsFork: true },
  gitBranch: "main", isWorktree: true, worktreePath: "/managed", worktreeCleaned: false };
const drivers = { harnesses: ["custom", "other"].map(harnessId => ({ harnessId, enabled: true })) };
const form = { ...values, branch: " feat/team " };
const tree = { useWorktree: true, newBranch: "feat/team", baseBranch: null };
const ack = { sourceSessionId: "s", forkedSessionId: "fork",
  generation: "new" as TimelineGenerationToken } satisfies SessionForkedResult;
const next = { ...source, sessionId: "fork", generation: "new" };

async function start(native = true) {
  const f = await setup(true);
  f.push([{ ...source, capabilities: { supportsFork: native } }]);
  void f.actions.read(f.node().sessions[0]!);
  const open = f.actions.edit("fork");
  f.reply("harness_config_list", drivers);
  await open;
  return f;
}

it.each(["native", "different", "unsupported"])("VFRK-001 正确分流和来源锁定 %s", async mode => {
  const f = await start(mode !== "unsupported");
  const driver = mode === "different" ? "other" : "custom";
  const pending = f.actions.submit({ ...form, path: "/not-source", driver });
  await f.actions.submit(form);
  f.reply("harness_config_list", drivers);
  await tick();
  const action = mode === "native" ? "session_fork" : "session_create";
  expect(f.commands().filter(c => c.command.action === action)).toHaveLength(1);
  expect(f.commands().at(-1)?.command.payload).toEqual(mode === "native" ? { ...tree, sessionId: "s" } :
    { ...tree, workspacePath: "/sample", harnessId: driver, title: "Name" });
  f.reply(action, mode === "native" ? ack : { sessionId: "fork", generation: ack.generation } satisfies SessionCreatedResult);
  await tick();
  f.reply("session_list", { sessions: [source, { ...next, harnessId: driver }] });
  await pending;
  expect(f.s.selected?.sessionId).toBe("fork");
  f.dispose();
});

it.each(["disabled", "capability", "rejected", "source", "same", "blank", "same-generation", "missing", "generation", "disconnect"])(
  "VFRK-001 状态变化与错误回执 %s", async issue => {
    const f = await start();
    const pending = f.actions.submit(form);
    if (issue === "capability") f.push([{ ...source, capabilities: { supportsFork: false } }]);
    f.reply("harness_config_list", issue === "disabled" ? { harnesses: [] } : drivers);
    await tick();
    const sent = !["disabled", "capability"].includes(issue);
    if (sent) {
      if (issue === "disconnect") f.switchConnection();
      else f.reply("session_fork", { ...ack, ...(issue === "source" && { sourceSessionId: "bad" }),
        ...(issue === "same" && { forkedSessionId: "s" }), ...(issue === "blank" && { generation: "" }),
        ...(issue === "same-generation" && { generation: source.generation }) }, issue === "rejected");
      await tick();
      if (issue === "missing" || issue === "generation") {
        f.reply("session_list", { sessions: issue === "missing" ? [source] : [source, { ...next, generation: "other" }] });
      }
    }
    await pending;
    expect(f.commands().filter(c => c.command.action === "session_fork")).toHaveLength(Number(sent));
    expect(f.commands().some(c => c.command.action === "session_create")).toBe(false);
    expect(f.s.selected?.sessionId).not.toBe("fork");
    f.dispose();
  });

it("VFRK-002 分支校验与同目录冲突", () => {
  for (const name of ["", " ", "HEAD", "a..b", "x/.hidden", "a.lock/x", "-x", "a.", "a./b", "a//b", "a b",
    "x".repeat(256), "x\\b", "Main", "BASE"]) {
    expect(typeof worktree("/sample/", "base", name, [source])).toBe("string");
  }
  expect(worktree("/other", "", "main", [source])).toEqual({ ...tree, newBranch: "main" });
  expect(typeof worktree("C:/Repo", "", "main", [{ ...source, workspacePath: "c:\\repo\\" }])).toBe("string");
  expect(canFork(source, true)).toBe(false);
  expect(managedPath({ ...source, worktreeCleaned: true })).toBeNull();
  expect(managedPath({ ...source, isWorktree: false })).toBeNull();
});

it.each(["archive", "delete"] as const)("VFRK-003 默认保留受管工作树 %s", async kind => {
  const f = await setup();
  f.push([source]);
  void f.actions.read(f.node().sessions[0]!);
  await f.actions.edit(kind);
  const pending = f.actions.submit(values);
  const action = kind === "archive" ? "session_archive" : "session_delete_hard";
  expect(f.commands().at(-1)?.command.payload).toMatchObject({ sessionId: "s", cleanupWorktree: false });
  f.reply(action, { sessionId: "s", archived: true, deleted: true });
  await tick();
  f.reply("session_list", { sessions: [] });
  await pending;
  f.dispose();
});

it.each(["removed", "disconnected"])("VFRK-003 清理前会话消失或断线 %s", async issue => {
  const f = await setup(true);
  f.push([source]);
  void f.actions.read(f.node().sessions[0]!);
  await f.actions.edit("delete");
  const pending = f.actions.submit({ ...values, cleanup: true });
  if (issue === "removed") f.reply("session_list", { sessions: [] });
  else f.switchConnection();
  await pending;
  expect(f.commands().some(c => c.command.action === "session_delete_hard")).toBe(false);
  f.dispose();
});

it.each(["archive", "delete"] as const)("VFRK-003 清理时重核路径 %s", async kind => {
  const f = await setup();
  f.push([source]);
  void f.actions.read(f.node().sessions[0]!);
  await f.actions.edit(kind);
  const pending = f.actions.submit({ ...values, cleanup: true });
  f.reply("session_list", { sessions: [{ ...source, worktreePath: "/replaced" }] });
  await pending;
  expect(f.commands().some(c => /archive|delete/.test(c.command.action))).toBe(false);
  expect(f.s.editor?.error).toContain("变化");
  f.dispose();
});
