import { createPinia } from "pinia";
import { expect, it } from "vitest";
import { TimelineIndex } from "@auriga/contract-client";
import { useAppearance, type Message } from "../../apps/desktop-workbench/vue/models";
import { display } from "../../apps/desktop-workbench/vue/features/timeline/display";

it("VAPP-001、VAPP-002 按应用隔离临时选择", () => {
  const window = createPinia();
  const first = useAppearance(window);
  first.cycleTheme();
  first.width = 920;
  first.mode = "compact";
  expect(useAppearance(window)).toMatchObject({ theme: "obsidian", width: 920, mode: "compact" });
  expect(useAppearance(createPinia())).toMatchObject({ theme: "daylight", width: 780, mode: "all" });
});

it("VAPP-003 连续只读工具保留消息键，运行或出错时不合并", () => {
  const gates = new TimelineIndex("L", "s").gates;
  const tools = ["a", "b"].map(itemKey => Object.freeze({ itemKey, text: "read_file " + itemKey,
    isComplete: true, approvalCard: null, kind: "tool_call" } as Message));
  expect(display(tools, "all", gates, null)[0]?.kind).toBe("readonly_tool_group");
  expect(display(tools, "expanded", gates, null).map(entry => entry.key)).toEqual(["a", "b"]);
  expect(display(tools, "compact", gates, null)[0]?.kind).toBe("compact_work_fold");
  expect(display(tools, "zen", gates, null)).toEqual([]);
  const active = [{ ...tools[0]!, isComplete: false }, { ...tools[1]!, text: "read_file failed" }];
  for (const mode of ["expanded", "all", "compact", "zen"] as const) {
    expect(display(active, mode, gates, null).map(entry => entry.key)).toEqual(["a", "b"]);
  }
});
