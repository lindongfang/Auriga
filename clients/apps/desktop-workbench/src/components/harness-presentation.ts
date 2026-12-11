/**
 * 全局共享的驱动（Harness）能力兜底常数与标准化名称展示助手：
 * - 集中维护官方展示名映射表与保守冷态默认能力，杜绝跨组件硬编码 `if/switch` 与 `"codex"` 假定兜底；
 * - 任何新接入声明式 ACP 或插件化驱动都能优先透传权威 `displayName`，缺失时安全退回自身标识。
 */

import type {
  HarnessCapabilities,
  HarnessRuntimeConfigItem,
} from "@auriga/contract-client";

/** 驱动尚未就绪或离线查询缺失时的严格保守能力基线（全部特化开关 `false`）。 */
export const FALLBACK_EMPTY_HARNESS_CAPABILITIES: HarnessCapabilities = {
  driverTrack: "standard_acp",
  supportsEffort: false,
  supportedEfforts: [],
  supportsSteer: false,
  supportsFork: false,
  supportsRevert: false,
  supportsReview: false,
  supportsStructuredDiff: false,
  supportsUsageTelemetry: false,
  supportsInteractiveApproval: false,
  supportsElicitation: false,
  supportsNativeResume: false,
  supportsExternalSessions: false,
  supportsExternalPreview: false,
  supportsImageAttachments: false,
  models: [],
  defaultModel: null,
  permissionModes: [],
  defaultPermissionMode: null,
  optionDescriptors: [],
};

const CANONICAL_HARNESS_LABELS: Readonly<Record<string, string>> = {
  codex: "Codex",
  agy: "Antigravity",
  antigravity: "Antigravity",
  pi: "Pi",
  claude: "Claude",
};

export interface FormatHarnessDisplayNameOptions {
  /** 运行时已声明的展示名（若非空则最高优先级直接透传）。 */
  readonly displayName?: string | null | undefined;
  /** 当 `harnessId` 为空或空白时的默认回退文案。 */
  readonly emptyFallback?: string | undefined;
  /** 可选调用方专用别名覆写表（小写键 -> 展示名）。 */
  readonly aliases?: Readonly<Record<string, string>> | undefined;
  /** 是否允许对带后缀衍生标识执行包含匹配（如子 Agent 路由标识）。 */
  readonly matchContains?: boolean | undefined;
}

/**
 * 将驱动标识规整为面向用户展示的名称；完全数据表驱动，绝不将未知驱动猜想回退为特定厂商。
 */
export function formatHarnessDisplayName(
  harnessId: string | null | undefined,
  options?: FormatHarnessDisplayNameOptions,
): string {
  const explicitName = options?.displayName?.trim();
  if (explicitName) {
    return explicitName;
  }
  const raw = harnessId?.trim() ?? "";
  if (!raw) {
    return options?.emptyFallback ?? "";
  }
  const base = raw.split(":")[0]?.trim().toLowerCase() ?? "";
  const alias = options?.aliases?.[base];
  if (alias) {
    return alias;
  }
  const mapped = CANONICAL_HARNESS_LABELS[base];
  if (mapped) {
    return mapped;
  }
  if (options?.matchContains) {
    const lower = raw.toLowerCase();
    for (const [key, label] of Object.entries(CANONICAL_HARNESS_LABELS)) {
      if (lower.includes(key)) {
        return label;
      }
    }
  }
  return raw;
}

/**
 * 从当前已启用的驱动配置列表中动态解析推荐默认驱动标识（不存在则返回空字符串 `""`）。
 */
export function selectFirstEnabledHarnessId(
  configs: readonly Pick<HarnessRuntimeConfigItem, "harnessId" | "enabled">[] | null | undefined,
): string {
  if (!configs || configs.length === 0) {
    return "";
  }
  return configs.find((item) => item.enabled)?.harnessId ?? "";
}
