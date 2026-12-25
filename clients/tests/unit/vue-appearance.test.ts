import { createPinia } from "pinia";
import { expect, it } from "vitest";
import { TimelineIndex } from "@auriga/contract-client";
import { themeNames, themeAliases, themes, useAppearance, type Message } from "../../apps/desktop/vue/models";
import { display } from "../../apps/desktop/vue/features/timeline/display";

it("IVW-020 主题共用新名称，保留原标识与旧名检索", () => {
  expect(themes.map(id => [id, themeNames[id], themeAliases[id]])).toEqual([
    ["daylight", "明亮白昼", "日光"],
    ["obsidian", "深空黑", "黑曜石"],
    ["slate", "深海蓝灰", "岩灰"],
  ]);
});

it("VAPP-001、VAPP-002 按应用隔离临时选择", () => {
  const window = createPinia();
  const first = useAppearance(window);
  first.cycleTheme();
  first.selectWidth(920);
  first.selectMode("compact");
  expect(useAppearance(window)).toMatchObject({ theme: "obsidian", width: 920, mode: "compact" });
  expect(useAppearance(createPinia())).toMatchObject({ theme: "daylight", width: 780, mode: "all" });
});

it("VAPP-003 主消息更新仅使用祖先待办汇总，无需读取万行子历史", () => {
  const index = new TimelineIndex("L", "s");
  let seq = 0;
  const anchors = new Map<string, number>();
  function push(scope: string | null, key: string, kind: string, extra = {}) {
    if (!anchors.has(key)) anchors.set(key, seq + 1);
    index.apply({ streamId: "s", mergeMode: "replace", stamp: { generation: "g", eventSeq: ++seq, anchorSeq: anchors.get(key) },
      delta: { itemKey: key, kind, subagentSessionId: scope, textDelta: "sample", turnIndex: 1,
        isComplete: true, ...extra } } as never);
  }
  push(null, "work", "subagent_delegation", { delegation: { subagentSessionId: "child", status: "completed" } });
  push(null, "missing", "subagent_delegation", { delegation: { subagentSessionId: "constructor", status: "completed" } });
  for (let i = 0; i < 10000; i++) push("child", "history-" + i, "assistant_message");
  const before = index.metrics;
  for (const mode of ["compact", "zen"] as const) {
    push(null, "reply", "assistant_message");
    const entries = display(index.range(null, 0, 80).items, mode, index.gates);
    expect(entries.map(entry => entry.key)).toEqual(mode === "zen" ? ["reply"] : ["wf:work", "reply"]);
  }
  expect(index.metrics.fullReads).toBe(before.fullReads);
  expect(index.metrics.gatePasses).toBe(before.gatePasses);
  push("child", "approval", "approval_card", { approvalCard: { approvalId: "a", status: "pending" } });
  for (const mode of ["compact", "zen"] as const) {
    expect(display(index.range(null, 0, 80).items, mode, index.gates)[0]?.key).toBe("work");
  }
  push(null, "another", "subagent_delegation", { delegation: { subagentSessionId: "__proto__", status: "completed" } });
  push("constructor", "approval2", "approval_card", { approvalCard: { approvalId: "b", status: "pending" } });
  push("__proto__", "question", "elicitation_card", { elicitationCard: { elicitationId: "e", status: "pending" } });
  expect(index.gates.pendingApprovalCountBySubagent["constructor"]).toBe(1);
  expect(index.gates.pendingElicitationCountBySubagent["__proto__"]).toBe(1);
  for (const mode of ["compact", "zen"] as const) {
    expect(display(index.range(null, 0, 80).items, mode, index.gates).map(entry => entry.key))
      .toEqual(["work", "missing", "reply", "another"]);
  }
});

it("VAPP-003 连续只读工具保留消息键，运行或出错时不合并", () => {
  const gates = new TimelineIndex("L", "s").gates;
  const tools = ["a", "b"].map(itemKey => Object.freeze({ itemKey, text: "read_file " + itemKey,
    isComplete: true, approvalCard: null, kind: "tool_call" } as Message));
  expect(display(tools, "all", gates)[0]?.kind).toBe("readonly_tool_group");
  expect(display(tools, "expanded", gates).map(entry => entry.key)).toEqual(["a", "b"]);
  expect(display(tools, "compact", gates)[0]?.kind).toBe("compact_work_fold");
  expect(display(tools, "zen", gates)).toEqual([]);
  const active = [{ ...tools[0]!, isComplete: false }, { ...tools[1]!, text: "read_file failed" }];
  for (const mode of ["expanded", "all", "compact", "zen"] as const) {
    expect(display(active, mode, gates).map(entry => entry.key)).toEqual(["a", "b"]);
  }
});
