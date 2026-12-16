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

const declaredSession = { key: "shared", label: "共享", scope: "session", defaultValue: "base",
  choices: [{ value: "base", label: "原生" }, { value: "changed", label: "改动" }] } as const;
const declaredDriver = { ...config, capabilities: { ...capabilities, optionDescriptors: [declaredSession] } };

it.each(["changed", "base", "removed", "wrong-scope", "unknown"])("IVW-012 新建会话复核显式选项 %s", async mode => {
  const f = await setup(true);
  const open = f.actions.edit("create");
  f.reply("harness_config_list", { harnesses: [declaredDriver] });
  await open;
  const sessionOptions = { [mode === "unknown" ? "bad" : "shared"]: mode === "base" ? "base" : "changed" };
  const pending = f.actions.submit({ ...values, sessionOptions });
  await tick();
  if (f.commands().filter(c => c.command.action === "harness_config_list").length === 2) {
    const latest = mode === "removed" ? config : mode === "wrong-scope"
      ? { ...config, capabilities: { ...capabilities, optionDescriptors: [{ ...declaredSession, scope: "turn" }] } }
      : declaredDriver;
    f.reply("harness_config_list", { harnesses: [latest] });
    await tick();
  }
  const sent = f.commands().filter(c => c.command.action === "session_create");
  if (mode === "changed" || mode === "base") {
    expect(sent.map(c => c.command.payload)).toEqual([{ workspacePath: "/sample", harnessId: "custom", title: "Name",
      ...(mode === "changed" ? { sessionOptions } : {}) }]);
    const receipt = { sessionId: "new", generation: "g2" as TimelineGenerationToken } satisfies SessionCreatedResult;
    f.reply("session_create", receipt);
    await tick();
    f.reply("session_list", { sessions: [{ ...row, ...receipt, harnessId: values.driver }] });
  } else {
    expect(sent).toEqual([]);
    expect(f.s.editor?.error || f.s.warning).toBeTruthy();
  }
  await pending;
  f.dispose();
});

const declaredTurn = { ...declaredSession, scope: "turn" } as const;
const selectable = { ...active, capabilities: { ...capabilities, optionDescriptors: [declaredTurn] } };

it.each(["ok", "rejected", "unknown", "default"])("IVW-013 单轮选择与回执 %s", async mode => {
  const f = await fixture();
  f.push([selectable]);
  f.sync();
  const t = f.turn;
  const turnOptions = { shared: mode === "default" ? "base" : "changed" };
  t.pickOption("turn", turnOptions);
  t.edit("once");
  const first = t.submit();
  const prompts = () => f.commands().filter(c => c.command.action === "session_prompt").map(c => c.command.payload);
  expect(prompts()).toEqual([{ sessionId: "s", attachmentBlobIds: [], text: "once",
    ...(mode === "default" ? {} : { turnOptions }) }]);
  t.pickOption("turn", {});
  expect(t.state.turnOptions).toEqual(turnOptions);
  f.reply("session_prompt", { sessionId: mode === "unknown" ? "other" : "s", runId: "first" }, mode === "rejected");
  await first;
  expect(t.state.turnOptions).toEqual(mode === "rejected" ? turnOptions : {});
  if (mode === "unknown") {
    expect(t.state.uncertain).toBe(true);
    await t.submit();
    expect(prompts()).toHaveLength(1);
    t.checked();
  }
  t.edit("next");
  const next = t.submit();
  expect(prompts()[1]).toEqual({ sessionId: "s", attachmentBlobIds: [], text: "next",
    ...(mode === "rejected" ? { turnOptions } : {}) });
  f.reply("session_prompt", {}, true, 1);
  await next;
  f.finish();
});

it.each(["removed", "default", "choice", "scope", "generation", "driver"])(
  "IVW-013 能力变化时不能代发旧选择 %s", async mode => {
    const f = await fixture();
    f.push([selectable]);
    f.sync();
    f.turn.pickOption("turn", { shared: "changed" });
    const current = mode === "default" ? { ...declaredTurn, defaultValue: "changed" } :
      mode === "scope" ? declaredSession : mode === "choice"
        ? { ...declaredTurn, choices: [...declaredTurn.choices, { value: "alt", label: "另一项" }] } : declaredTurn;
    f.push([{ ...active, ...(mode === "generation" ? { generation: "g-new" } : {}),
      ...(mode === "driver" ? { harnessId: "other" } : {}),
      capabilities: { ...capabilities, optionDescriptors: mode === "removed" ? [] : [current] } }]);
    f.sync();
    if (mode === "generation" || mode === "driver") {
      expect(f.turn.state.turnOptions).toEqual({});
      expect(f.turn.state.notice).toContain("重新选择");
    } else {
      f.turn.edit("keep");
      await f.turn.submit();
      expect(f.turn.state.text).toBe("keep");
      expect(f.turn.state.notice).toContain("已变更");
    }
    expect(f.commands().filter(c => c.command.action === "session_prompt")).toHaveLength(0);
    f.finish();
  });

it.each(["ok", "rejected", "unknown"])("IVW-012 显式恢复会话默认值及观测隔离 %s", async mode => {
  const f = await fixture();
  const current = { ...active, sessionOptions: { shared: "changed" }, capabilities: declaredDriver.capabilities };
  f.push([current]);
  f.sync();
  const t = f.turn;
  const changes = () => f.commands().filter(c => c.command.action === "session_config_update");
  await t.configureNative();
  expect(changes()).toHaveLength(0);
  const sessionOptions = { shared: "base" };
  t.pickOption("session", sessionOptions);
  const submitted = t.configureNative();
  expect(changes().map(c => c.command.payload)).toEqual([{ sessionId: "s", sessionOptions }]);
  f.reply("session_config_update", { sessionId: mode === "unknown" ? "other" : "s" }, mode === "rejected");
  if (mode === "ok") {
    await tick();
    f.reply("session_list", { sessions: [current] });
  }
  await submitted;
  expect(t.state.row.sessionOptions).toEqual(current.sessionOptions);
  expect(t.state.sessionOptions).toEqual(mode === "rejected" ? sessionOptions : {});
  if (mode === "unknown") {
    expect(t.state.notice).toContain("未知");
    await t.configureNative();
    expect(changes()).toHaveLength(1);
  }
  f.finish();
});

it("IVW-013 声明变动后只按用户重新选择的键更新依据", async () => {
  const f = await fixture();
  const second = { ...declaredTurn, key: "second" };
  f.push([{ ...active, capabilities: { ...capabilities, optionDescriptors: [declaredTurn, second] } }]);
  f.sync();
  const t = f.turn;
  t.pickOption("turn", { shared: "changed", second: "changed" });
  const updated = { ...declaredTurn, choices: [...declaredTurn.choices, { value: "alt", label: "另一项" }] };
  f.push([{ ...active, capabilities: { ...capabilities, optionDescriptors: [updated, second] } }]);
  f.sync();
  t.pickOption("turn", { shared: "changed", second: "base" });
  t.edit("draft");
  await t.submit();
  expect(t.state.notice).toContain("已变更");
  expect(f.commands().filter(c => c.command.action === "session_prompt")).toHaveLength(0);
  t.pickOption("turn", { second: "changed" });
  t.pickOption("turn", { shared: "alt", second: "changed" });
  const next = t.submit();
  expect(f.commands().at(-1)?.command.payload).toEqual({
    sessionId: "s", attachmentBlobIds: [], text: "draft", turnOptions: { shared: "alt", second: "changed" },
  });
  f.reply("session_prompt", { sessionId: "s", runId: "ok" });
  await next;
  f.finish();
});
