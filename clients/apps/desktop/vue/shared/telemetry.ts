export interface TurnTokenSample {
  readonly inputTokens?: number | null;
  readonly cachedInputTokens?: number | null;
  readonly outputTokens?: number | null;
}

export interface TurnUsageSnapshot {
  readonly last: TurnTokenSample;
  readonly total: TurnTokenSample;
  readonly modelContextWindow?: number | null;
}

export interface TelemetryPatchFile {
  readonly path: string;
  readonly preview?: string | null;
  readonly addedLines?: number | null;
  readonly deletedLines?: number | null;
}

export interface TelemetryTimelineItem {
  readonly subagentSessionId?: string | null;
  readonly createdAtMs?: number | null;
  readonly turnUsage?: TurnUsageSnapshot | null;
  readonly fileDiff?: {
    readonly files: readonly TelemetryPatchFile[];
  } | null;
}

export interface SessionCacheMetrics {
  readonly continuousHitRate: number;
  readonly continuousTurnCount: number;
  readonly warmingOnly: boolean;
  readonly latestHitRate: number;
  readonly latestCached: number;
  readonly latestInput: number;
  readonly totalReusedTokens: number;
  readonly isHealthy: boolean;
  readonly note: string;
}

export interface ContextWindowMetrics {
  readonly known: boolean;
  readonly percent: number;
  readonly label: string;
  readonly level: "" | "is-high" | "is-critical";
  readonly used: number;
  readonly capacity: number;
  readonly remaining: number;
  readonly note: string;
}

export interface SessionDiffSummary {
  readonly fileCount: number;
  readonly add: number;
  readonly del: number;
}

const COLD_GAP_MS = 3600 * 1000;

/** 格式化紧凑 Token 数字（如 12.4k / 1.25M）。 */
export function formatTokenShort(value: number): string {
  const n = Math.max(0, Number(value) || 0);
  if (n >= 1_000_000) {
    return (n / 1_000_000).toFixed(n >= 10_000_000 ? 1 : 2).replace(/\.0+$/, "") + "M";
  }
  if (n >= 1_000) {
    return (n / 1_000).toFixed(n >= 100_000 ? 0 : 1).replace(/\.0$/, "") + "k";
  }
  return String(Math.round(n));
}

/** 格式化带千分位的精确 Token 数字。 */
export function formatTokenExact(value: number): string {
  const n = Math.max(0, Math.round(Number(value) || 0));
  return n.toLocaleString("en-US");
}

export type HarnessNameMap = ReadonlyMap<string, string> | Readonly<Record<string, string>>;

function isReadonlyNameMap(value: HarnessNameMap): value is ReadonlyMap<string, string> {
  return value instanceof Map;
}

/**
 * 格式化驱动纯文本展示名：优先按完整 harnessId 精确匹配所属节点当前连接代次的可信目录 displayName；
 * 目录未加载、无匹配或名称无效时原样返回完整 harnessId（保留大小写与冒号后缀），无 ID 时返回缺省文案。
 */
export function formatHarnessLabel(harnessId?: string | null, names?: HarnessNameMap | null): string {
  if (typeof harnessId !== "string" || !harnessId.trim()) return "智能体";
  let raw: string | undefined;
  if (names) {
    if (isReadonlyNameMap(names)) raw = names.get(harnessId);
    else if (Object.hasOwn(names, harnessId)) raw = names[harnessId];
  }
  const displayName = typeof raw === "string" ? raw.trim() : "";
  return displayName || harnessId;
}

/** 基于主会话存量 TurnUsage 派生计算 Prompt 缓存命中率（对齐原型与 Issue #463）。 */
export function computeSessionCacheMetrics(items: readonly TelemetryTimelineItem[]): SessionCacheMetrics | null {
  const usages: {
    readonly last: TurnTokenSample;
    readonly total: TurnTokenSample;
    readonly createdAtMs: number | null | undefined;
  }[] = [];

  for (const item of items) {
    if (item.subagentSessionId == null && item.turnUsage) {
      usages.push({
        last: item.turnUsage.last,
        total: item.turnUsage.total,
        createdAtMs: item.createdAtMs,
      });
    }
  }
  if (usages.length < 2) return null;

  const samples: {
    inputTokens: number;
    cachedTokens: number;
    hitRate: number;
    gapMs: number;
    isColdWakeup: boolean;
  }[] = [];
  let totalReusedTokens = 0;

  for (let i = 1; i < usages.length; i++) {
    const prev = usages[i - 1]!;
    const curr = usages[i]!;
    const prevTotalIn = Number(prev.total.inputTokens ?? 0);
    const currTotalIn = Number(curr.total.inputTokens ?? 0);
    const prevTotalCached = Number(prev.total.cachedInputTokens ?? 0);
    const currTotalCached = Number(curr.total.cachedInputTokens ?? 0);

    const useDelta = currTotalIn > prevTotalIn && currTotalCached >= prevTotalCached;
    const inputTokens = useDelta ? currTotalIn - prevTotalIn : Number(curr.last.inputTokens ?? 0);
    const cachedTokens = useDelta ? currTotalCached - prevTotalCached : Number(curr.last.cachedInputTokens ?? 0);

    if (!Number.isFinite(inputTokens) || inputTokens <= 0) continue;
    const safeCached = Math.max(0, Math.min(inputTokens, Number.isFinite(cachedTokens) ? cachedTokens : 0));
    const hitRate = Math.max(0, Math.min(100, Math.round((safeCached / inputTokens) * 100)));
    const gapMs = (curr.createdAtMs ?? 0) > 0 && (prev.createdAtMs ?? 0) > 0
      ? Math.max(0, (curr.createdAtMs ?? 0) - (prev.createdAtMs ?? 0))
      : 0;
    const isColdWakeup = gapMs > COLD_GAP_MS;

    totalReusedTokens += safeCached;
    samples.push({ inputTokens, cachedTokens: safeCached, hitRate, gapMs, isColdWakeup });
  }

  if (!samples.length) return null;

  const continuous = samples.filter(s => !s.isColdWakeup);
  const latest = samples[samples.length - 1]!;
  let continuousHitRate = latest.hitRate;
  let continuousTurnCount = 0;
  let warmingOnly = false;

  if (continuous.length > 0) {
    const sumInput = continuous.reduce((acc, s) => acc + s.inputTokens, 0);
    const sumCached = continuous.reduce((acc, s) => acc + s.cachedTokens, 0);
    continuousHitRate = sumInput > 0 ? Math.max(0, Math.min(100, Math.round((sumCached / sumInput) * 100))) : 0;
    continuousTurnCount = continuous.length;
  } else {
    warmingOnly = true;
  }

  const gapHours = latest.gapMs > 0 ? (latest.gapMs / 3_600_000).toFixed(1).replace(/\.0$/, "") : null;
  const note = warmingOnly
    ? "暂无连续对话数据，显示最近一轮预热命中率。会话累计复用从第 2 轮起算。"
    : latest.isColdWakeup
      ? `最近一轮距上一轮约 ${gapHours} 小时，计入会话累计复用，未计入连续对话命中率。`
      : "从第 2 轮起按复用量占输入量比例计算；间隔超 1 小时的轮次仅计入累计复用。";

  return {
    continuousHitRate,
    continuousTurnCount,
    warmingOnly,
    latestHitRate: latest.hitRate,
    latestCached: latest.cachedTokens,
    latestInput: latest.inputTokens,
    totalReusedTokens,
    isHealthy: continuousHitRate >= 70 && !warmingOnly,
    note,
  };
}

/** 提取最近一轮上报的上下文窗口占用百分比与 Token 容量明细。 */
export function computeContextUsage(items: readonly TelemetryTimelineItem[], modelOverrideActive = false): ContextWindowMetrics {
  let latestUsage: TurnUsageSnapshot | null = null;
  for (let i = items.length - 1; i >= 0; i--) {
    const item = items[i]!;
    if (item.subagentSessionId == null && item.turnUsage) {
      latestUsage = item.turnUsage;
      break;
    }
  }

  const used = Number(latestUsage?.last.inputTokens ?? NaN);
  const capacity = Number(latestUsage?.modelContextWindow ?? NaN);
  const known = !modelOverrideActive && Number.isFinite(used) && used >= 0 && Number.isFinite(capacity) && capacity > 0;
  const percent = known ? Math.floor((used * 1000) / capacity) / 10 : 0;
  const level = !known ? "" : percent >= 80 ? "is-critical" : percent >= 50 ? "is-high" : "";
  const label = known ? `${percent.toFixed(1)}%` : "—";
  const note = modelOverrideActive ? "已切换模型，等待下一轮上报上下文用量。" : "当前会话尚未上报上下文窗口用量。";

  return {
    known,
    percent,
    label,
    level,
    used: known ? used : 0,
    capacity: known ? capacity : 0,
    remaining: known ? Math.max(0, capacity - used) : 0,
    note,
  };
}

/** 解析单个或一组文件补丁的增删行数（数值型，用于彩色 +add / -del 徽标）。 */
export function countPatchLines(files: readonly TelemetryPatchFile[]): { add: number; del: number } {
  let add = 0;
  let del = 0;
  for (const file of files) {
    if (typeof file.addedLines === "number" || typeof file.deletedLines === "number") {
      add += Math.max(0, file.addedLines ?? 0);
      del += Math.max(0, file.deletedLines ?? 0);
      continue;
    }
    if (!file.preview) continue;
    let oldLeft = 0;
    let newLeft = 0;
    for (const line of file.preview.split(/\r\n?|\n/)) {
      const header = /^@@ -\d+(?:,(\d+))? \+\d+(?:,(\d+))? @@/.exec(line);
      if (header) {
        oldLeft = Number(header[1] ?? 1);
        newLeft = Number(header[2] ?? 1);
        continue;
      }
      if (line.startsWith("diff --git ")) oldLeft = newLeft = 0;
      if (line.startsWith("+")) {
        if (newLeft <= 0 && /^\+\+\+(?:\s|$)/.test(line)) continue;
        add++;
        newLeft--;
      } else if (line.startsWith("-")) {
        if (oldLeft <= 0 && /^---(?:\s|$)/.test(line)) continue;
        del++;
        oldLeft--;
      } else if (line.startsWith(" ")) {
        oldLeft--;
        newLeft--;
      }
    }
  }
  return { add, del };
}

/** 汇总当前会话所有文件变更条目的去重文件数与累计增删行数。 */
export function computeSessionDiffSummary(diffs: readonly TelemetryTimelineItem[]): SessionDiffSummary {
  const byPath = new Map<string, { add: number; del: number }>();
  let anonymousIndex = 0;
  for (const item of diffs) {
    for (const file of item.fileDiff?.files ?? []) {
      const key = file.path || `__patch_${anonymousIndex++}`;
      byPath.set(key, countPatchLines([file]));
    }
  }
  let add = 0;
  let del = 0;
  for (const stat of byPath.values()) {
    add += stat.add;
    del += stat.del;
  }
  return { fileCount: byPath.size, add, del };
}

/** 格式化单轮消息的简明 Token 消耗文案（用于助手消息底栏）。 */
export function formatTurnUsageBrief(usage: TurnUsageSnapshot | null | undefined): string {
  if (!usage) return "";
  const input = Number(usage.last.inputTokens ?? 0);
  const output = Number(usage.last.outputTokens ?? 0);
  const cached = Number(usage.last.cachedInputTokens ?? 0);
  if (input <= 0 && output <= 0) return "";
  const parts: string[] = [];
  if (input > 0) parts.push("入 " + formatTokenShort(input));
  if (input > 0 && cached > 0) {
    const rate = Math.min(100, Math.round((cached / input) * 100));
    if (rate > 0) parts.push("缓存 " + rate + "%");
  }
  if (output > 0) parts.push("出 " + formatTokenShort(output));
  return parts.join(" · ");
}
