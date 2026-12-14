import { expect, it } from "vitest";
import { commandFile, sessionCommands } from "../../apps/desktop-workbench/vue/shared/commands";
import { settingsSections } from "../../apps/desktop-workbench/vue/shared/settings";
import { row, setup, second, tick } from "../support/session-bridge";

it("VCMD-001 会话同名分支检索保留代次，活动优先", () => {
  const results = sessionCommands([{ ...row, gitBranch: "feat/input" }], [row, second]);
  expect(results.map(item => item.archived)).toEqual([false, true]);
  expect(results[0]?.hint).toContain("feat/input");
  expect(new Set(results.map(item => item.id)).size).toBe(2);
});

it("VCMD-002 归档二次核对迟到、关窗和活动代次变化均不可跳转", async () => {
  const f = await setup();
  const first = f.actions.commandSession();
  const target = { ...row, sessionId: "old", archived: true };
  const late = first.jump(target, true);
  first.close();
  f.reply("session_list", { sessions: [target] });
  expect(await late).toBe(false);
  const secondPanel = f.actions.commandSession();
  const invalid = secondPanel.jump(target, true);
  f.reply("session_list", { sessions: [{ ...target, generation: "other" }] });
  expect(await invalid).toBe(false);
  f.push([{ ...row, generation: "new" }]);
  await tick();
  expect(await secondPanel.jump(row, false)).toBe(false);
  expect(f.s.selected).toBeNull();
  expect(f.s.archived).toBe(false);
  expect(f.commands().map(c => c.command.action)).toEqual(["session_list", "session_list", "session_list"]);
  f.dispose();
});

it("VCMD-003 二进制和不受信路径无入口，设置沿用节点权限", () => {
  for (const path of ["../a", "/etc", "C:/dir", "pic.PNG", "test.exe", "a//b", "a\\b", "a\nb"]) {
    expect(commandFile({ path })).toBe(false);
  }
  expect(commandFile({ path: "data", isBinary: true })).toBe(false);
  expect(commandFile({ path: "@scope/文档.md" })).toBe(true);
  const tabs = (scope: "local" | "remote" | "basic") => settingsSections(scope).flatMap(group => group.tabs);
  expect(tabs("local")).toHaveLength(12);
  expect(tabs("remote")).not.toContain("智能体驱动");
  expect(tabs("basic")).toEqual(["外观", "通知", "快捷键", "关于"]);
});
