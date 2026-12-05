/**
 * 纯 ES2023 多节点存储账单格式化、软水位摘要与路径脱敏辅助模块（零 DOM / 零 Tauri 依赖）。
 *
 * 严格遵循 `styles -> components -> workbench` 单向分层与严格模式 TypeScript 约束，
 * 可直接在 Vitest `node` 环境下执行完整单元测试。
 */

import type {
  AccessScope,
  NativeHarnessStorageRef,
  StorageCompactColdResult,
  StorageSoftWarningKind,
  StorageStatsResult,
} from "@auriga/contract-client";

const KIB = 1024;
const BYTE_UNITS = ["KiB", "MiB", "GiB", "TiB"] as const;

/** 校验给定权限范围是否允许读取节点存储账单与触发无损冷态瘦身。 */
export function canAccessNodeStorage(scope: AccessScope | null | undefined): boolean {
  return scope === "local_owner" || scope === "local_admin" || scope === "remote_client";
}

/**
 * 将字节数格式化为人类可读的二进制单位字符串（B / KiB / MiB / GiB / TiB）。
 * 对负数、`NaN` 与 `Infinity` 安全降级为 `"0 B"`。
 */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return "0 B";
  }
  if (bytes < KIB) {
    return `${Math.round(bytes)} B`;
  }
  let value = bytes / KIB;
  let unitIndex = 0;
  while (value >= KIB && unitIndex < BYTE_UNITS.length - 1) {
    value /= KIB;
    unitIndex += 1;
  }
  const unit = BYTE_UNITS[unitIndex] ?? "TiB";
  const formatted = value.toFixed(2).replace(/\.?0+$/, "");
  return `${formatted} ${unit}`;
}

/**
 * 将万分比数值（`0..=10000` bps）格式化为百分比字符串（例如 `2450` -> `"24.50%"`）。
 * 对越界或非有限输入执行安全钳制。
 */
export function formatBpsPercent(bps: number): string {
  if (!Number.isFinite(bps) || bps <= 0) {
    return "0.00%";
  }
  const clamped = Math.min(10_000, Math.max(0, bps));
  return `${(clamped / 100).toFixed(2)}%`;
}

/** 判断已知外部原生目录条目是否处于路径脱敏隐藏状态。 */
export function isRedactedNativePath(entry: NativeHarnessStorageRef): boolean {
  return entry.displayPath === null || entry.displayPath.trim().length === 0;
}

/**
 * 获取已知外部原生目录的展示路径文本。
 * 当 `displayPath === null`（例如 `RemoteClient` 视角）时返回明确脱敏占位说明，绝不拼接宿主机路径。
 */
export function formatNativePathDisplay(entry: NativeHarnessStorageRef): string {
  if (isRedactedNativePath(entry)) {
    return "已脱敏隐藏宿主机路径";
  }
  return entry.displayPath!.trim();
}

/** 单条纯提示性软水位告警展示模型。 */
export interface SoftWarningItemSummary {
  readonly kind: StorageSoftWarningKind;
  readonly title: string;
  readonly detail: string;
  readonly actualFormatted: string;
  readonly thresholdFormatted: string;
  readonly isUnknownKind: boolean;
}

/** 节点存储软水位聚合摘要模型（纯提示，绝不阻塞操作）。 */
export interface SoftWarningSummary {
  readonly hasWarnings: boolean;
  readonly count: number;
  readonly pillLabel: string;
  readonly bannerSummary: string;
  readonly items: readonly SoftWarningItemSummary[];
}

function resolveSoftWarningTitle(kind: StorageSoftWarningKind): {
  readonly title: string;
  readonly isUnknownKind: boolean;
} {
  switch (kind) {
    case "snapshot_exceeds_soft_limit":
      return { title: "快照与附件总占用超出软水位阈值", isUnknownKind: false };
    case "disk_low_space":
      return { title: "数据目录所在卷可用空间偏低", isUnknownKind: false };
    case "unknown":
    default:
      return { title: "存储提示告警（未知告警类型，已安全降级）", isUnknownKind: true };
  }
}

/**
 * 汇总 `StorageStatsResult.softWarnings` 为稳定的前端展示摘要。
 * 对未知 `kind: "unknown"`（以及未来扩展枚举）安全降级为通用提示，不抛出异常。
 */
export function summarizeSoftWarnings(stats: StorageStatsResult): SoftWarningSummary {
  const items: SoftWarningItemSummary[] = stats.softWarnings.map((warning) => {
    const resolved = resolveSoftWarningTitle(warning.kind);
    const actualFormatted = formatBytes(warning.actualBytes);
    const thresholdFormatted = formatBytes(warning.thresholdBytes);
    const cleanMsg = warning.message.trim();
    const detail =
      cleanMsg.length > 0
        ? cleanMsg
        : `当前观测值 ${actualFormatted}，参考阈值 ${thresholdFormatted}（纯提示，不阻塞任何操作）`;

    return {
      kind: warning.kind,
      title: resolved.title,
      detail,
      actualFormatted,
      thresholdFormatted,
      isUnknownKind: resolved.isUnknownKind,
    };
  });

  if (items.length === 0) {
    return {
      hasWarnings: false,
      count: 0,
      pillLabel: "",
      bannerSummary: "",
      items: [],
    };
  }

  return {
    hasWarnings: true,
    count: items.length,
    pillLabel: `存储软水位提示 (${items.length})`,
    bannerSummary: items.map((item) => `${item.title}：${item.detail}`).join("；"),
    items,
  };
}

/** 格式化 L1 冷态瘦身执行反馈摘要文本。 */
export function formatCompactResultFeedback(result: StorageCompactColdResult): string {
  const skippedSuffix =
    result.skippedActiveSessions > 0
      ? `，安全跳过 ${result.skippedActiveSessions} 个活跃运行中会话`
      : "";
  if (result.compactedItems === 0 && result.freedBlobFiles === 0 && result.vacuumReclaimedPages === 0) {
    return `当前无可折叠的冷态过程条目（已扫描全部符合条件归档会话与子代理${skippedSuffix}）。`;
  }
  return (
    `已完成冷态瘦身：折叠 ${result.compactedItems} 条过程输出` +
    `（覆盖 ${result.compactedSessions} 个归档会话、${result.compactedSubagents} 个子代理），` +
    `释放逻辑正文 ${formatBytes(result.freedLogicalBytes)}，` +
    `清理 ${result.freedBlobFiles} 个独占压缩文件（${formatBytes(result.freedBlobBytes)}），` +
    `增量回收 ${result.vacuumReclaimedPages} 个空闲页${skippedSuffix}。`
  );
}

/** 格式化 `transcript.db` 有效页与 Freelist 空闲页摘要。 */
export function formatTranscriptPagesSummary(stats: StorageStatsResult): string {
  const usedPages = Math.max(0, stats.transcriptPageCount - stats.transcriptFreelistPages);
  return (
    `有效 ${usedPages} 页（${formatBytes(stats.transcriptUsedBytes)}） / ` +
    `空闲 ${stats.transcriptFreelistPages} 页（${formatBytes(stats.transcriptFreelistBytes)}），` +
    `页大小 ${formatBytes(stats.transcriptPageSize)}`
  );
}
