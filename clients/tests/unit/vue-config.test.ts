import { expect, it } from "vitest";
import type { SessionCreatedResult, SessionMutationAck, TimelineGenerationToken } from "@auriga/contract-client";
import { setup, row, side, history, tick, values } from "../support/session-bridge";
import { windowTurns } from "../../apps/desktop/vue/actions/turn";
import { createFeed } from "../../apps/desktop/vue/actions/streams";

const capabilities = {
  models: ["base", "next"], defaultModel: "base", defaultPermissionMode: "full",
  permissionModes: [{ id: "full", dangerous: true, label: "完整" }, { id: "ask", dangerous: false, label: "询问" }],
  supportsEffort: true, supportedEfforts: ["deep"],
};
const config = { enabled: true, harnessId: "custom", defaultPermissionMode: "ask", capabilities };
const active = { ...row, capabilities, model: "base", permissionMode: "ask" };

it.each([{}, { model: "base", permissionMode: "ask" }, { model: "next" }, { model: "next", permissionMode: "full" }])(
  "VCFG-001 新建仅提交显式非默认项 %j", async choice => {
    const f = await setup(true);
    const open = f.actions.edit("create");
    f.reply("harness_config_list", { harnesses: [config] });
    await open;
    const pending = f.actions.submit({ ...values, ...choice });
    if (Object.keys(choice).length) f.reply("harness_config_list", { harnesses: [config] });
    await tick();
    expect(f.commands().at(-1)?.command.payload).toEqual({ workspacePath: "/sample", harnessId: "custom", title: "Name",
      ...("model" in choice && choice.model === "next" ? choice : {}) });
    const receipt = { sessionId: "new", generation: "g2" as TimelineGenerationToken } satisfies SessionCreatedResult;
    f.reply("session_create", receipt);
    await tick();
    f.reply("session_list", { sessions: [{ ...row, ...receipt, harnessId: values.driver }] });
    await pending;
    expect(f.s.feedback).toBe("会话已创建");
    expect(f.node().sessions[0]?.options).toBeUndefined();
    f.dispose();
  });

it("VCFG-001 提交前撤下选项时不建会话", async () => {
  const f = await setup();
  const open = f.actions.edit("create");
  f.reply("harness_config_list", { harnesses: [config] });
  await open;
  const pending = f.actions.submit({ ...values, model: "next" });
  f.reply("harness_config_list", { harnesses: [{ ...config, capabilities: { ...capabilities, models: [] } }] });
  await pending;
  expect(f.commands().some(c => c.command.action === "session_create")).toBe(false);
  f.dispose();
});

async function fixture(empty = false) {
  const f = await setup(true);
  f.push([active]);
  const turns = windowTurns();
  const api = f.directory.sessions("R", f.node().epoch)!;
  const feeds = new Map<string, ReturnType<typeof createFeed>>();
  const sync = () => turns.sync(f.node(), api, feeds);
  const feed = createFeed("R", f.node().sessions[0]!, api);
  const turn = sync()!(feed)!;
  const pending = feed.load(false);
  f.reply("session_history_page", empty ? history("empty", null) : history());
  f.reply("session_subagents_list", empty ? { ...side, generation: null, subagents: [] } : side);
  await pending;
  function finish() {
    expect(f.commands().map(c => c.command.action)).not.toContain("session_prewarm");
    turns.dispose();
    feed.dispose();
    f.actions.dispose();
    f.directory.dispose();
  }
  return { ...f, turn, sync, finish };
}

it("新会话无历史代际时允许同一摘要的配置，摘要换代后失效", async () => {
  const f = await fixture(true);
  expect(f.turn.configurable()).toBe(true);
  f.push([{ ...active, generation: "new" }]);
  f.sync();
  expect(f.turn.configurable()).toBe(false);
  f.finish();
});

it.each(["busy", "offline", "archived", "empty"])("VCFG-002 不可选或不可写 %s", async mode => {
  const f = await fixture();
  if (mode === "offline") f.fire("remote-node-state", { ...f.snapshot, status: "disconnected" });
  else {
    const update = { ...active, isRunning: mode === "busy", archived: mode === "archived",
      capabilities: mode === "empty" ? { ...capabilities, models: [], permissionModes: [] } : capabilities };
    f.push([update]);
  }
  f.sync();
  expect(f.turn.configurable()).toBe(mode === "empty");
  await f.turn.configure("model", "next");
  await f.turn.configure("permissionMode", "full");
  expect(f.commands().filter(c => c.command.action === "session_config_update")).toEqual([]);
  f.finish();
});

it.each(["mismatch", "rejected", "revoked", "generation", "success"])("VCFG-002 配置在途与回执 %s", async mode => {
  const f = await fixture();
  const t = f.turn;
  t.edit("draft");
  await t.configure("model", "invalid");
  await t.configure("model", "base");
  const pending = t.configure("model", "next");
  await t.configure("permissionMode", "full");
  await t.submit();
  const edits = () => f.commands().filter(c => /config_update|session_prompt/.test(c.command.action));
  expect(edits().map(c => c.command.payload)).toEqual([{ sessionId: "s", model: "next" }]);
  if (mode === "revoked") {
    f.fire("remote-node-state", { ...f.snapshot, grantedScope: "remote_notifier" });
    f.sync();
  }
  if (mode === "generation") { f.push([{ ...active, generation: "g2" }]); f.sync(); }
  f.reply("session_config_update", { sessionId: mode === "mismatch" ? "other" : "s" } satisfies SessionMutationAck,
    mode === "rejected");
  await tick();
  expect(f.commands().filter(c => c.command.action === "session_list")).toHaveLength(mode === "success" ? 2 : 1);
  if (mode === "success") f.reply("session_list", { sessions: [active] });
  await pending;
  expect(t.state.notice).not.toContain("private-marker");
  if (mode === "mismatch") expect(t.state.notice).toContain("未知");
  if (mode === "revoked" || mode === "generation") await t.configure("model", "next");
  expect(edits()).toHaveLength(1);
  f.finish();
});

it.each([{ supportsEffort: false }, { supportedEfforts: [] }, { supportedEfforts: ["other"] }])(
  "VCFG-003 能力收回 %j", async changes => {
    const f = await fixture();
    f.turn.effort("deep");
    expect(f.turn.state.effort).toBe("deep");
    f.push([{ ...active, capabilities: { ...capabilities, ...changes } }]);
    f.sync();
    f.turn.edit("test");
    const pending = f.turn.submit();
    expect(f.commands().at(-1)?.command.payload).toEqual({ sessionId: "s", attachmentBlobIds: [], text: "test" });
    f.reply("session_prompt", {}, true);
    await pending;
    f.finish();
  });
