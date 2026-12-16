import { createPinia, setActivePinia } from "pinia";
import { expect, it } from "vitest";
import { useSessionDefaults } from "../../apps/desktop-workbench/vue/models";
import { useWorktreeToggle } from "../../apps/desktop-workbench/vue/models/sessionDefaults";
import { isMacPlatform, shortcutList, versionInfo } from "../../apps/desktop-workbench/vue/shared/settings";
import type { DirectoryNode } from "../../apps/desktop-workbench/vue/shared/directory";

const remote = { generation: 1, added: 9, status: "connected", fingerprint: "key", reason: "" } as const;
const node: DirectoryNode = { nodeId: "r", label: "Test", epoch: "1", status: "ready", settings: "remote",
  local: false, sessions: [], remote };

it("VSET-001 只保留当前窗口同一登记身份的显式选择", () => {
  setActivePinia(createPinia());
  const defaults = useSessionDefaults();
  const toggle = useWorktreeToggle();
  expect(Object.keys(defaults)).toEqual(["enabled"]);
  expect(defaults.enabled(node)).toBe(false);
  toggle(node);
  expect(defaults.enabled({ ...node, epoch: "2" })).toBe(true);
  expect(defaults.enabled({ ...node, nodeId: "other" })).toBe(false);
  expect(defaults.enabled({ ...node, remote: { ...remote, added: 10 } })).toBe(false);
  expect(defaults.enabled({ ...node, remote: { ...remote, fingerprint: "new" } })).toBe(false);
  expect(defaults.enabled({ ...node, settings: "basic" })).toBe(false);
  toggle({ ...node, status: "restricted" });
  expect(defaults.enabled(node)).toBe(true);
  setActivePinia(createPinia());
  expect(useSessionDefaults().enabled(node)).toBe(false);
});

it("VSET-002 仅显示角色可用操作", () => {
  expect(shortcutList(false, true).flatMap(g => g.items.map(i => i[0]))).toEqual(["⌘ + ,", "Esc"]);
  expect(shortcutList(true, false).flatMap(g => g.items.map(i => i[0]))).toContain("Ctrl + J");
  expect(isMacPlatform("tauri-windows", "Macintosh; Intel Mac OS X 10_15_7")).toBe(false);
  expect(isMacPlatform("tauri-macos", "Windows NT 10.0")).toBe(true);
  expect(isMacPlatform("", "Macintosh; Intel Mac OS X 10_15_7")).toBe(true);
  expect(isMacPlatform("", "Windows NT 10.0")).toBe(false);
});

it("VSET-003 只复制版本和许可", () => {
  expect(versionInfo("1.2.3", "2.0.0")[1][1]).toBe("2.0.0");
  for (const value of ["", "host/path", "name 001", "Bearer secret", "1.2\nsecret"]) {
    expect(versionInfo(undefined, value)[1][1]).toBe("未提供");
  }
});
