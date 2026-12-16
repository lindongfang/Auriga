import { describe, expect, it, vi } from "vitest";
import { effectScope, nextTick, shallowRef } from "vue";
import { TimelineIndex, type ProjectedTimelineItem, type TimelineGenerationToken } from "@auriga/contract-client";
import { useStepDurations } from "../../apps/desktop/vue/features/timeline/useStepDurations";
import { buildTimelineDisplayEntries } from "../../apps/desktop/code/density.js";
import {
  computeStepDurations,
  formatStepDuration,
  sumStepDurations,
  syncLiveStepTimings,
  type StepTimingRecord,
  type TimedTimelineItem,
} from "../../apps/desktop/vue/shared/timing";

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
  it("IVW-019 有真实起止时间按宿主样本显示，倒序时不伪造", () => {
    const start = makeItem({ itemKey: "tool", kind: "tool_call", createdAtMs: 500,
      display: { startedAtMs: 1000, endedAtMs: 2400 } });
    const next = makeItem({ itemKey: "next", kind: "assistant_message", createdAtMs: 9000 });
    expect([...computeStepDurations([start, next], new Map()).values()]).toEqual([{ ms: 1400, live: false }]);
    const reversed = { ...start, display: { startedAtMs: 2400, endedAtMs: 1000 } };
    expect(computeStepDurations([reversed, next], new Map()).size).toBe(0);
  });

  it("IVW-019 单个阅读窗口共用一个时钟，完成、同索引换代、换节点与卸载释放", async () => {
    const scope = effectScope();
    vi.useFakeTimers();
    try {
      vi.setSystemTime(1000);
      let index = new TimelineIndex("L", "s");
      index.reset("g" as TimelineGenerationToken);
      const live = makeItem({ itemKey: "work", kind: "tool_call", isComplete: false });
      const other = { ...live, anchorSeq: 2, kind: "reasoning_block" as const };
      const rows = shallowRef<readonly ProjectedTimelineItem[]>([live, other]);
      const ui = scope.run(() => useStepDurations(rows, () => index))!;
      expect(vi.getTimerCount()).toBe(1);
      vi.advanceTimersByTime(600);
      expect(ui.itemDuration("1:work")).toBe("0.60s");
      expect(ui.groupDuration(["1:work", "2:work"])).toBe("1.2s");
      vi.setSystemTime(2400);
      const done = { ...live, isComplete: true };
      rows.value = [done];
      await nextTick();
      expect(vi.getTimerCount()).toBe(0);
      vi.setSystemTime(9000);
      expect(ui.itemDuration("1:work")).toBe("1.4s");
      index.reset("next" as TimelineGenerationToken);
      rows.value = [done];
      await nextTick();
      expect(ui.itemDuration("1:work")).toBe("");
      rows.value = [live];
      await nextTick();
      expect(vi.getTimerCount()).toBe(1);
      index = new TimelineIndex("R", "s");
      index.reset("next" as TimelineGenerationToken);
      rows.value = [done];
      await nextTick();
      expect(ui.itemDuration("1:work")).toBe("");
      expect(vi.getTimerCount()).toBe(0);
      rows.value = [other];
      await nextTick();
      expect(vi.getTimerCount()).toBe(1);
      scope.stop();
      expect(vi.getTimerCount()).toBe(0);
    } finally {
      scope.stop();
      vi.useRealTimers();
    }
  });

  it("IVW-019 相同键与锚点的主子观测独立，跨轮不得挪用运行时刻", () => {
    const live = makeItem({ itemKey: "same", kind: "tool_call", isComplete: false, createdAtMs: 1000 });
    const child = { ...live, subagentSessionId: "agent", createdAtMs: 1500 };
    const records = new Map<string, StepTimingRecord>();
    syncLiveStepTimings([live, child], records, 1600);
    expect([...computeStepDurations([live, child], records, 1600).values()])
      .toEqual([{ ms: 600, live: true }, { ms: 100, live: true }]);
    const other = { ...live, turnIndex: 2, isComplete: true };
    syncLiveStepTimings([other], records, 2400);
    expect(computeStepDurations([other], records, 9000).size).toBe(0);
    expect(records.size).toBe(0);
  });

  it("IVW-019 离开阅读窗口不再观测完成时刻，回来后不把间隔误记成耗时", () => {
    const live = makeItem({ itemKey: "moving", kind: "tool_call", isComplete: false });
    const records = new Map<string, StepTimingRecord>();
    syncLiveStepTimings([live], records, 1000);
    expect(syncLiveStepTimings([], records, 1600)).toBe(false);
    expect(records.size).toBe(0);
    const done = { ...live, isComplete: true };
    syncLiveStepTimings([done], records, 9000);
    expect(computeStepDurations([done], records, 9000).size).toBe(0);
  });

  it.each([NaN, Infinity, -3, 0, 1.5, Number.MAX_SAFE_INTEGER + 1])(
    "IVW-019 无效的历史起点 %s 不生成耗时", createdAtMs => {
      const one = makeItem({ itemKey: "one", kind: "tool_call", createdAtMs });
      const next = makeItem({ itemKey: "next", kind: "assistant_message", createdAtMs: createdAtMs + 10 });
      expect(computeStepDurations([one, next], new Map()).size).toBe(0);
    },
  );

  it("IVW-019 冷历史不跨域推导，不跳过倒序或缺失的同域步骤", () => {
    const one = makeItem({ itemKey: "one", kind: "tool_call", createdAtMs: 1000 });
    const next = makeItem({ itemKey: "next", kind: "assistant_message", createdAtMs: 2000 });
    const foreign = { ...next, subagentSessionId: "child" };
    expect(computeStepDurations([one, foreign], new Map()).size).toBe(0);
    expect([...computeStepDurations([one, foreign, next], new Map()).values()]).toEqual([{ ms: 1000, live: false }]);
    for (const createdAtMs of [900, null, 90_000_000]) {
      expect(computeStepDurations([one, { ...next, createdAtMs }, next], new Map()).size).toBe(0);
    }
  });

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
