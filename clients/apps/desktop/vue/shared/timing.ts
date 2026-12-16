/**
 * 时间线执行步骤耗时追踪与格式化纯逻辑工具（零框架与零 DOM 依赖）。
 *
 * 耗时来源按可信度严格分级，绝不编造缺失耗时：
 * 1. 优先使用宿主记录的步骤起止时间。
 * 2. 此窗口观察到的步骤用宿主起点或首次观察时刻计时，完成时停止。
 * 3. 旧记录仅凭同轮同域的下一条时间戳推导，缺失则省略。
 */

import { rowKey } from "./row";

export interface TimedTimelineItem {
  readonly itemKey: string;
  readonly anchorSeq?: number;
  readonly turnIndex: number;
  readonly kind: string;
  readonly isComplete: boolean;
  readonly subagentSessionId?: string | null | undefined;
  readonly createdAtMs?: number | null | undefined;
  readonly display?: { readonly startedAtMs?: number | null; readonly endedAtMs?: number | null } | null | undefined;
  readonly delegation?: { readonly status: string } | null | undefined;
}

export function timingKey(item: TimedTimelineItem) {
  const key = item.anchorSeq === undefined ? item.itemKey : rowKey({ itemKey: item.itemKey, anchorSeq: item.anchorSeq });
  return item.subagentSessionId == null ? key : JSON.stringify([item.subagentSessionId, key]);
}

function observationKey(item: TimedTimelineItem) {
  return JSON.stringify([item.turnIndex, item.kind, timingKey(item)]);
}

export interface StepTimingRecord {
  startedAtMs: number;
  completedAtMs: number | null;
}

export interface StepDurationSample {
  readonly ms: number;
  readonly live: boolean;
}

const MAX_DERIVED_STEP_MS = 24 * 3600 * 1000;

/** 判定时间线条目是否属于需要追踪与展示耗时的执行过程步骤。 */
export function isTimedStepKind(kind: string): boolean {
  return (
    kind === "reasoning_block" ||
    kind === "tool_call" ||
    kind === "plan_checklist" ||
    kind === "subagent_delegation"
  );
}

/** 判定单个执行步骤当前是否仍处于进行中（需要实时跳表计时）。 */
export function isStepInProgress(item: TimedTimelineItem): boolean {
  if (item.kind === "subagent_delegation") {
    return item.delegation?.status === "running";
  }
  if (item.kind === "reasoning_block" || item.kind === "tool_call" || item.kind === "plan_checklist") {
    return item.isComplete === false;
  }
  return false;
}

function validMs(value: number | null | undefined): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value > 0;
}

function startOf(item: TimedTimelineItem) {
  const start = item.display?.startedAtMs;
  return validMs(start) ? start : item.createdAtMs;
}

/**
 * 在时间线更新时同步运行期步骤起止时刻表。
 * 返回当前列表中是否仍存在至少一条正在进行中的步骤（用于按需启停实时跳表定时器）。
 */
export function syncLiveStepTimings(
  items: readonly TimedTimelineItem[],
  records: Map<string, StepTimingRecord>,
  nowMs = Date.now(),
): boolean {
  let hasLive = false;
  const visible = new Set<string>();
  for (const item of items) {
    if (!isTimedStepKind(item.kind)) continue;
    const running = isStepInProgress(item);
    const key = observationKey(item);
    visible.add(key);
    const existing = records.get(key);
    if (running) {
      hasLive = true;
      if (!existing || existing.completedAtMs !== null) {
        const origin = startOf(item);
        const start = validMs(origin) && origin <= nowMs ? origin : nowMs;
        if (validMs(start)) records.set(key, { startedAtMs: start, completedAtMs: null });
      }
    } else if (existing && existing.completedAtMs === null) {
      if (validMs(nowMs) && nowMs >= existing.startedAtMs) existing.completedAtMs = nowMs;
      else records.delete(key);
    }
  }
  // 离开可见窗口后无法得知完成时刻，返回时不能把离开期间算入一次连续观测。
  for (const key of records.keys()) if (!visible.has(key)) records.delete(key);
  return hasLive;
}

/**
 * 基于完整未过滤时间线条目序列与运行期计时记录，计算每一步的耗时样本。
 */
export function computeStepDurations(
  rawItems: readonly TimedTimelineItem[],
  records: ReadonlyMap<string, StepTimingRecord>,
  nowMs = Date.now(),
): ReadonlyMap<string, StepDurationSample> {
  const out = new Map<string, StepDurationSample>();
  for (let i = 0; i < rawItems.length; i++) {
    const item = rawItems[i]!;
    if (!isTimedStepKind(item.kind)) continue;
    const running = isStepInProgress(item);
    const rec = records.get(observationKey(item));

    if (running) {
      const start = rec?.startedAtMs ?? startOf(item);
      if (validMs(nowMs) && validMs(start) && nowMs >= start) {
        out.set(timingKey(item), { ms: nowMs - start, live: true });
      }
      continue;
    }

    const { startedAtMs, endedAtMs } = item.display ?? {};
    if (validMs(startedAtMs) && validMs(endedAtMs)) {
      if (endedAtMs >= startedAtMs) out.set(timingKey(item), { ms: endedAtMs - startedAtMs, live: false });
      continue;
    }

    if (rec && rec.completedAtMs !== null) {
      out.set(timingKey(item), { ms: Math.max(0, rec.completedAtMs - rec.startedAtMs), live: false });
      continue;
    }

    if (!validMs(item.createdAtMs)) continue;
    const scope = item.subagentSessionId ?? null;
    for (let j = i + 1; j < rawItems.length; j++) {
      const next = rawItems[j]!;
      if ((next.subagentSessionId ?? null) !== scope) continue;
      if (next.turnIndex !== item.turnIndex) break;
      if (!validMs(next.createdAtMs)) break;
      const diff = next.createdAtMs - item.createdAtMs;
      if (diff >= 0 && diff <= MAX_DERIVED_STEP_MS) {
        out.set(timingKey(item), { ms: diff, live: false });
      }
      break;
    }
  }
  return out;
}

/** 汇总一组步骤的累计耗时（若组内无任何可信耗时样本则返回 `null`）。 */
export function sumStepDurations(
  keys: readonly string[],
  durations: ReadonlyMap<string, StepDurationSample>,
): StepDurationSample | null {
  let total = 0;
  let found = false;
  let live = false;
  for (const key of keys) {
    const sample = durations.get(key);
    if (!sample) continue;
    total += sample.ms;
    found = true;
    if (sample.live) live = true;
  }
  return found ? { ms: total, live } : null;
}

/**
 * 将耗时毫秒数格式化为紧凑等宽展示文案（对齐原型 `.dur` 风格：如 `0.42s`、`1.6s`、`1m 12s`）。
 * 无效值返回空串，绝不伪造耗时。
 */
export function formatStepDuration(ms: number | null | undefined): string {
  if (typeof ms !== "number" || !Number.isFinite(ms) || ms < 0) return "";
  if (ms < 10) return "<0.01s";
  if (ms < 1000) return (ms / 1000).toFixed(2) + "s";
  if (ms < 60_000) return (ms / 1000).toFixed(1) + "s";
  const minutes = Math.floor(ms / 60_000);
  const seconds = Math.floor((ms % 60_000) / 1000);
  return `${minutes}m ${seconds}s`;
}
