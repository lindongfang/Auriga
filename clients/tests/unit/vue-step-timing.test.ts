import { describe, expect, it } from "vitest";
import type { ProjectedTimelineItem } from "@auriga/contract-client";
import { buildTimelineDisplayEntries } from "../../apps/desktop-workbench/code/density.js";
import {
  computeStepDurations,
  formatStepDuration,
  sumStepDurations,
  syncLiveStepTimings,
  type StepTimingRecord,
  type TimedTimelineItem,
} from "../../apps/desktop-workbench/vue/shared/timing";

function makeItem(
  overrides: Partial<ProjectedTimelineItem> & { itemKey: string; kind: ProjectedTimelineItem["kind"] },
): ProjectedTimelineItem {
  return {
    anchorSeq: 1,
    lastItemEventSeq: 1,
    turnIndex: 1,
    isComplete: true,
    text: "",
    subagentSessionId: null,
    delegation: null,
    approvalCard: null,
    promptStatus: null,
    fileDiff: null,
    turnUsage: null,
    compactedAtMs: null,
    createdAtMs: null,
    payloadRawBytes: null,
    planChecklist: null,
    elicitationCard: null,
    diagnosticNotice: null,
    ...overrides,
  };
}

describe("步骤耗时追踪与格式化 (timing.ts)", () => {
  it("按原型格式输出等宽耗时，缺失或非法值返回空串", () => {
    expect(formatStepDuration(null)).toBe("");
    expect(formatStepDuration(undefined)).toBe("");
    expect(formatStepDuration(-1)).toBe("");
    expect(formatStepDuration(0)).toBe("<0.01s");
    expect(formatStepDuration(420)).toBe("0.42s");
    expect(formatStepDuration(1620)).toBe("1.6s");
    expect(formatStepDuration(72_400)).toBe("1m 12s");
  });

  it("运行期实时跳表并在步骤完成瞬间定格精确耗时", () => {
    const records = new Map<string, StepTimingRecord>();
    const running: TimedTimelineItem[] = [
      { itemKey: "r1", turnIndex: 1, kind: "reasoning_block", isComplete: false, createdAtMs: 1000 },
    ];
    expect(syncLiveStepTimings(running, records, 1250)).toBe(true);
    expect(computeStepDurations(running, records, 1600).get("r1")).toEqual({ ms: 600, live: true });

    const done: TimedTimelineItem[] = [
      { itemKey: "r1", turnIndex: 1, kind: "reasoning_block", isComplete: true, createdAtMs: 1000 },
    ];
    expect(syncLiveStepTimings(done, records, 2400)).toBe(false);
    // 完成后即使时钟继续推进，耗时仍定格在 1400ms
    expect(computeStepDurations(done, records, 9000).get("r1")).toEqual({ ms: 1400, live: false });
  });

  it("冷历史基于同轮后续条目 createdAtMs 推导单步耗时，跨轮或缺失时间戳不伪造", () => {
    const records = new Map<string, StepTimingRecord>();
    const history: TimedTimelineItem[] = [
      { itemKey: "u1", turnIndex: 1, kind: "user_prompt", isComplete: true, createdAtMs: 1000 },
      { itemKey: "r1", turnIndex: 1, kind: "reasoning_block", isComplete: true, createdAtMs: 1200 },
      { itemKey: "t1", turnIndex: 1, kind: "tool_call", isComplete: true, createdAtMs: 2800 },
      { itemKey: "a1", turnIndex: 1, kind: "assistant_message", isComplete: true, createdAtMs: 3220 },
      { itemKey: "r2", turnIndex: 2, kind: "reasoning_block", isComplete: true, createdAtMs: 9000 },
      { itemKey: "u3", turnIndex: 3, kind: "user_prompt", isComplete: true, createdAtMs: 15000 },
      { itemKey: "r3", turnIndex: 3, kind: "reasoning_block", isComplete: true, createdAtMs: null },
    ];
    const map = computeStepDurations(history, records, 20000);
    expect(map.get("r1")).toEqual({ ms: 1600, live: false });
    expect(map.get("t1")).toEqual({ ms: 420, live: false });
    // r2 后面是不同轮次 u3，不跨轮误算
    expect(map.get("r2")).toBeUndefined();
    // r3 无 createdAtMs，不伪造
    expect(map.get("r3")).toBeUndefined();
    expect(sumStepDurations(["r1", "t1"], map)).toEqual({ ms: 2020, live: false });
    expect(sumStepDurations(["r2", "r3"], map)).toBeNull();
  });
});

describe("四档模式流式全过程与精简两段折叠", () => {
  it("进行中的思考过程在全部四种模式下均实时外露，不折叠也不隐藏", () => {
    const items = [
      makeItem({ itemKey: "u1", kind: "user_prompt", anchorSeq: 1, text: "你好" }),
      makeItem({ itemKey: "r1", kind: "reasoning_block", anchorSeq: 2, isComplete: false, text: "正在流式思考..." }),
    ];
    for (const mode of ["expanded", "all", "compact", "zen"] as const) {
      const entries = buildTimelineDisplayEntries(items, mode, { deferCompactTail: true });
      expect(entries.map(e => e.kind === "item" ? e.item.itemKey : e.kind)).toEqual(["u1", "r1"]);
    }
  });

  it("精简模式在活跃过程区间先按单步输出（各自单独折叠），回合完成后再整体折叠", () => {
    const streaming = [
      makeItem({ itemKey: "u1", kind: "user_prompt", anchorSeq: 1, text: "排查问题" }),
      makeItem({ itemKey: "r1", kind: "reasoning_block", anchorSeq: 2, isComplete: true, text: "思考完毕" }),
      makeItem({ itemKey: "t1", kind: "tool_call", anchorSeq: 3, isComplete: false, text: "[bash] cargo check" }),
    ];
    const duringRun = buildTimelineDisplayEntries(streaming, "compact", { deferCompactTail: true });
    expect(duringRun.map(e => e.kind === "item" ? e.item.itemKey : e.kind)).toEqual(["u1", "r1", "t1"]);

    const finished = [
      makeItem({ itemKey: "u1", kind: "user_prompt", anchorSeq: 1, text: "排查问题" }),
      makeItem({ itemKey: "r1", kind: "reasoning_block", anchorSeq: 2, isComplete: true, text: "思考完毕" }),
      makeItem({ itemKey: "t1", kind: "tool_call", anchorSeq: 3, isComplete: true, text: "[bash] cargo check\nok" }),
      makeItem({ itemKey: "a1", kind: "assistant_message", anchorSeq: 4, isComplete: true, text: "已完成" }),
    ];
    const afterRun = buildTimelineDisplayEntries(finished, "compact", { deferCompactTail: false });
    expect(afterRun.map(e => e.kind === "item" ? e.item.itemKey : e.kind)).toEqual(["u1", "compact_work_fold", "a1"]);
  });
});
