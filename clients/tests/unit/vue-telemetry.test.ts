import { describe, expect, it } from "vitest";
import {
  computeContextUsage,
  computeSessionCacheMetrics,
  computeSessionDiffSummary,
  countPatchLines,
  formatTokenExact,
  formatTokenShort,
  type TelemetryTimelineItem,
} from "../../apps/desktop-workbench/vue/shared/telemetry";

describe("会话级遥测与工作区变更统计", () => {
  it("第 1 轮不展示缓存率，第 2 轮起按增量计算连续命中率并过滤子会话条目", () => {
    const t0 = 1_700_000_000_000;
    const round1: TelemetryTimelineItem = {
      createdAtMs: t0,
      turnUsage: {
        last: { inputTokens: 10_000, cachedInputTokens: 0, outputTokens: 500 },
        total: { inputTokens: 10_000, cachedInputTokens: 0, outputTokens: 500 },
        modelContextWindow: 200_000,
      },
    };
    expect(computeSessionCacheMetrics([round1])).toBeNull();

    const childNoise: TelemetryTimelineItem = {
      subagentSessionId: "child-1",
      createdAtMs: t0 + 10_000,
      turnUsage: {
        last: { inputTokens: 90_000, cachedInputTokens: 0, outputTokens: 100 },
        total: { inputTokens: 90_000, cachedInputTokens: 0, outputTokens: 100 },
      },
    };
    const round2: TelemetryTimelineItem = {
      createdAtMs: t0 + 45_000,
      turnUsage: {
        last: { inputTokens: 12_000, cachedInputTokens: 9_600, outputTokens: 600 },
        total: { inputTokens: 22_000, cachedInputTokens: 9_600, outputTokens: 1_100 },
        modelContextWindow: 200_000,
      },
    };

    const metrics = computeSessionCacheMetrics([round1, childNoise, round2]);
    expect(metrics).not.toBeNull();
    expect(metrics?.continuousHitRate).toBe(80);
    expect(metrics?.continuousTurnCount).toBe(1);
    expect(metrics?.warmingOnly).toBe(false);
    expect(metrics?.isHealthy).toBe(true);
    expect(metrics?.totalReusedTokens).toBe(9_600);
  });

  it("超过 1 小时的冷唤醒轮次计入累计复用但剔除出连续对话命中率分母", () => {
    const t0 = 1_700_000_000_000;
    const items: TelemetryTimelineItem[] = [
      {
        createdAtMs: t0,
        turnUsage: {
          last: { inputTokens: 10_000, cachedInputTokens: 0 },
          total: { inputTokens: 10_000, cachedInputTokens: 0 },
        },
      },
      {
        createdAtMs: t0 + 30_000,
        turnUsage: {
          last: { inputTokens: 10_000, cachedInputTokens: 9_000 },
          total: { inputTokens: 20_000, cachedInputTokens: 9_000 },
        },
      },
      {
        createdAtMs: t0 + 3 * 3_600_000,
        turnUsage: {
          last: { inputTokens: 20_000, cachedInputTokens: 2_000 },
          total: { inputTokens: 40_000, cachedInputTokens: 11_000 },
        },
      },
    ];
    const metrics = computeSessionCacheMetrics(items);
    expect(metrics?.continuousHitRate).toBe(90);
    expect(metrics?.continuousTurnCount).toBe(1);
    expect(metrics?.latestHitRate).toBe(10);
    expect(metrics?.totalReusedTokens).toBe(11_000);
  });

  it("精确计算上下文窗口占用百分比、警戒等级与模型切换待上报态", () => {
    expect(computeContextUsage([]).known).toBe(false);
    expect(computeContextUsage([]).label).toBe("—");

    const items: TelemetryTimelineItem[] = [
      {
        turnUsage: {
          last: { inputTokens: 164_000, cachedInputTokens: 120_000 },
          total: { inputTokens: 164_000, cachedInputTokens: 120_000 },
          modelContextWindow: 200_000,
        },
      },
    ];
    const critical = computeContextUsage(items, false);
    expect(critical.known).toBe(true);
    expect(critical.percent).toBe(82);
    expect(critical.label).toBe("82.0%");
    expect(critical.level).toBe("is-critical");
    expect(critical.remaining).toBe(36_000);

    const switched = computeContextUsage(items, true);
    expect(switched.known).toBe(false);
    expect(switched.label).toBe("—");
    expect(switched.note).toContain("切换模型");
  });

  it("按 hunk 精确统计补丁增删行数并按路径去重会话总变更", () => {
    const patch = "--- a/f.ts\r\n+++ b/f.ts\r\n@@ -1,2 +1,3 @@\r\n same\r\n-old\r\n+new\r\n+++ more";
    expect(countPatchLines([{ path: "f.ts", preview: patch }])).toEqual({ add: 2, del: 1 });

    const summary = computeSessionDiffSummary([
      { fileDiff: { files: [{ path: "f.ts", preview: patch }, { path: "b.ts", addedLines: 5, deletedLines: 2 }] } },
      { fileDiff: { files: [{ path: "f.ts", addedLines: 10, deletedLines: 3 }] } },
    ]);
    expect(summary).toEqual({ fileCount: 2, add: 15, del: 5 });
    expect(formatTokenShort(12_400)).toBe("12.4k");
    expect(formatTokenExact(12_400)).toBe("12,400");
  });
});
