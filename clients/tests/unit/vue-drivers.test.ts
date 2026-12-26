import { expect, it } from "vitest";
import { setup, tick } from "../support/session-bridge";
import { settingsActions } from "../../apps/desktop/vue/actions/system";
import { draftFor, driverUpdate } from "../../apps/desktop/vue/shared/drivers";

const capabilities = { driverTrack: "standard_acp", defaultPermissionMode: "danger",
  permissionModes: [{ id: "danger", dangerous: true, label: "高危" }] };
const list = { harnesses: [
  { harnessId: "one", enabled: true, capabilities, customArgs: ["a b"], removable: true, source: "builtin_plugin" },
  { harnessId: "two", enabled: false, capabilities: { driverTrack: "native" }, removable: true, source: "declarative_acp" },
  { harnessId: "three", enabled: true, capabilities: { driverTrack: "native" } },
] };
async function fixture() {
  const f = await setup();
  const settings = settingsActions(f.directory.system(f.node().nodeId, f.node().epoch));
  const drivers = settings.drivers;
  const commands = (name: string) => f.commands().filter(c => c.command.action === name);
  async function load() {
    const pending = settings.select("智能体驱动");
    f.reply("harness_config_list", list);
    await pending;
  }
  return { ...f, settings, drivers, commandsFor: commands, load, state: drivers.state };
}

it.each(["tab", "node"])("VDRV-001 过期列表 %s", async cause => {
  const f = await fixture();
  const pending = f.settings.select("智能体驱动");
  if (cause === "tab") f.settings.select("通用");
  else f.settings.dispose();
  f.reply("harness_config_list", list);
  await pending;
  expect(f.state.list).toBeNull();
  f.dispose();
});

it("VDRV-001 远程管理端口拒绝所有驱动操作", async () => {
  const f = await setup(true);
  const api = f.directory.system(f.node().nodeId, f.node().epoch)!;
  await settingsActions(api).select("智能体驱动");
  await expect(api.drivers.list()).rejects.toThrow();
  await expect(api.drivers.update({ harnessId: "one", enabled: true })).rejects.toThrow();
  await expect(api.drivers.remove("one")).rejects.toThrow();
  await expect(api.drivers.reload()).rejects.toThrow();
  expect(f.commands()).toHaveLength(1);
  f.dispose();
});

it("VDRV-002 仅按已配置的值生成参数，区分清空与未修改", async () => {
  const f = await fixture();
  await f.load();
  const rows = f.state.list!.rows;
  expect(rows.map(row => [row.custom, row.removable, row.args])).toEqual([
    [false, false, ["a b"]], [true, true, []], [false, false, undefined],
  ]);
  const row = rows[0]!;
  const draft = draftFor(row);
  const expected = { harnessId: "one", enabled: true, customProgram: null, defaultPermissionMode: null };
  expect(driverUpdate(draft, row)).toEqual(expected);
  expect(driverUpdate({ ...draft, args: "[]" }, row)).toEqual({ ...expected, customArgs: [] });
  expect(driverUpdate({ ...draft, permission: "unknown" }, row)).toEqual(expect.any(String));
  f.dispose();
});

it.each([{ program: "file.CmD" }, { program: "'file.bAt'" }, { program: "file\n" }, { args: "{}" },
  { args: "oops" }, { args: "[1]" }, { args: '["\\u0007"]' }, { args: JSON.stringify(Array(65).fill("")) },
  { args: JSON.stringify(["汉".repeat(341) + "ab"]) }, { name: "汉".repeat(43) }, { id: "one" }, { id: "bad-" + "a".repeat(29) },
])("VDRV-002 非法配置不派发 %#", async values => {
  const f = await fixture();
  await f.load();
  expect(f.drivers.save({ ...draftFor(), id: "custom", ...values })).toEqual(expect.any(String));
  expect(f.commandsFor("harness_config_update")).toHaveLength(0);
  f.dispose();
});

it("VDRV-002 UTF-8 上限与参数边界", () => {
  const customArgs = ["汉".repeat(341) + "a", "a b", ...Array(62).fill("")];
  const displayName = "汉".repeat(42) + "ab";
  expect(driverUpdate({ ...draftFor(), name: displayName, id: "acp", args: JSON.stringify(customArgs) }))
    .toMatchObject({ customArgs, displayName, source: "declarative_acp" });
});

it.each([{ harnessId: "wrong", removed: true }, { harnessId: "two", removed: false }])(
  "VDRV-003 移除授权、过期确认、错配与未生效 %#", async result => {
    const f = await fixture();
    await f.load();
    for (const id of ["one", "three"]) {
      f.drivers.ask(id);
      f.drivers.confirm();
    }
    f.drivers.ask("two");
    f.settings.select("通用");
    f.drivers.confirm();
    expect(f.commandsFor("harness_config_remove")).toHaveLength(0);
    await f.load();
    f.drivers.ask("two");
    const pending = f.drivers.confirm();
    f.drivers.confirm();
    f.reply("harness_config_remove", result);
    await pending;
    expect(f.state.notice).toContain("未知");
    f.drivers.ask("two");
    f.drivers.confirm();
    expect(f.commandsFor("harness_config_remove")).toHaveLength(1);
    f.dispose();
  });

it.each([true, false])("VDRV-003 重载失败与回读失败分开 %s", async error => {
  const f = await fixture();
  await f.load();
  const pending = f.drivers.reload();
  f.drivers.reload();
  f.reply("harness_reload_env", { reloadedAtMs: 1, envRevision: 2, pathEntriesCount: 3, reloadedHarnessIds: [] }, error);
  await tick();
  if (!error) f.reply("harness_config_list", {}, true);
  await pending;
  expect(f.state.notice).toContain(error ? "宿主拒绝" : "刷新驱动列表失败");
  expect(JSON.stringify(f.state)).not.toContain("private-marker");
  f.drivers.reload();
  expect(f.commandsFor("harness_reload_env")).toHaveLength(1);
  f.dispose();
});

it("WKBN-048 移除驱动或清空自定义名称后立即失效，回读失败与旧读迟到不复用旧名称", async () => {
  const f = await fixture();
  const initial = {
    harnesses: [
      { harnessId: "one", enabled: true, displayName: "内置一号", capabilities, source: "builtin_plugin" },
      { harnessId: "two", enabled: true, displayName: "自定义二号", capabilities: { driverTrack: "standard_acp" }, removable: true, source: "declarative_acp" },
    ],
    availableCatalog: [
      { harnessId: "three", displayName: "未装三号", integrated: false, installed: false },
    ],
  };
  const open = f.settings.select("智能体驱动");
  f.reply("harness_config_list", initial);
  await open;
  expect(f.node().driverNames).toEqual({ one: "内置一号", two: "自定义二号" });
  expect(Object.hasOwn(f.node().driverNames!, "three")).toBe(false);

  // 1) 在途旧读挂起期间通过更新清空 displayName，即使回读失败也不保留旧名，且迟到旧读被忽略
  const sessionApi = f.directory.sessions(f.node().nodeId, f.node().epoch)!;
  const staleRead = sessionApi.drivers();
  const staleCmd = f.commandsFor("harness_config_list").at(-1)!;
  f.drivers.save({ ...draftFor(f.state.list!.rows[1]), name: "" }, "two");
  await tick();
  f.reply("harness_config_update", { harnessId: "two", enabled: true });
  await tick();
  f.reply("harness_config_list", {}, true);
  await tick();
  expect(f.node().driverNames).toEqual({ one: "内置一号" });
  // 迟到旧读携带旧名称返回，不得覆盖
  f.deliver({
    type: "command_result",
    requestId: staleCmd.requestId,
    outcome: { status: "ok", response: { action: "harness_config_list", data: initial } },
  });
  await staleRead;
  expect(f.node().driverNames).toEqual({ one: "内置一号" });

  // 2) 重新读回后卸载驱动 two，即使紧接着的回读失败也立刻清除 two 名称
  const reload = f.drivers.refresh();
  f.reply("harness_config_list", initial);
  await reload;
  expect(f.node().driverNames).toEqual({ one: "内置一号", two: "自定义二号" });
  f.drivers.ask("two");
  const removing = f.drivers.confirm();
  f.reply("harness_config_remove", { harnessId: "two", removed: true });
  await tick();
  f.reply("harness_config_list", {}, true);
  await removing;
  expect(f.node().driverNames).toEqual({ one: "内置一号" });
  expect(Object.hasOwn(f.node().driverNames!, "two")).toBe(false);
  expect(f.commands().some(c => /probe|warm|session_config_update|session_prompt/.test(c.command.action))).toBe(false);
  f.actions.dispose();
  f.directory.dispose();
});
