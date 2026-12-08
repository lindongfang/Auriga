/**
 * 纯 ES2023 宿主运维、工作区预设、脱敏诊断核验与备份路径辅助模块（零 DOM 依赖）。
 */

import type { HostDoctorSummary } from "@auriga/contract-client";

export interface WorkspacePreset {
  readonly id: string;
  readonly label: string;
  readonly workspacePath: string;
  readonly harnessId: string;
}

export interface StoragePort {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

export const WORKSPACE_PRESETS_STORAGE_KEY = "auriga.desktop.workspacePresets.v1";

export const DEFAULT_WORKSPACE_PRESETS: readonly WorkspacePreset[] = [];

function isValidPreset(raw: unknown): raw is WorkspacePreset {
  if (!raw || typeof raw !== "object") {
    return false;
  }
  const obj = raw as Record<string, unknown>;
  return (
    typeof obj.id === "string" &&
    obj.id.trim().length > 0 &&
    typeof obj.label === "string" &&
    obj.label.trim().length > 0 &&
    typeof obj.workspacePath === "string" &&
    obj.workspacePath.trim().length > 0 &&
    typeof obj.harnessId === "string" &&
    obj.harnessId.trim().length > 0
  );
}

/** 从可选存储端口读取工作区预设；存储缺失或数据损坏时优雅降级为默认内存预设。 */
export function loadWorkspacePresets(
  storage?: StoragePort | null,
): readonly WorkspacePreset[] {
  if (!storage) {
    return [...DEFAULT_WORKSPACE_PRESETS];
  }
  try {
    const raw = storage.getItem(WORKSPACE_PRESETS_STORAGE_KEY);
    if (!raw) {
      return [...DEFAULT_WORKSPACE_PRESETS];
    }
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) {
      return [...DEFAULT_WORKSPACE_PRESETS];
    }
    const valid = parsed.filter(isValidPreset);
    return valid.length > 0 ? valid : [...DEFAULT_WORKSPACE_PRESETS];
  } catch {
    return [...DEFAULT_WORKSPACE_PRESETS];
  }
}

/** 将工作区预设列表写入可选存储端口（只读或受限环境吞掉写入错误不阻塞面板）。 */
export function saveWorkspacePresets(
  storage: StoragePort | null | undefined,
  presets: readonly WorkspacePreset[],
): boolean {
  if (!storage) {
    return false;
  }
  try {
    storage.setItem(WORKSPACE_PRESETS_STORAGE_KEY, JSON.stringify(presets));
    return true;
  } catch {
    return false;
  }
}

export type AddPresetResult =
  | { readonly ok: true; readonly presets: readonly WorkspacePreset[]; readonly added: WorkspacePreset }
  | { readonly ok: false; readonly message: string };

/** 新增常用工作区与 Harness 预设，按规范化 `workspacePath + harnessId` 去重。 */
export function addWorkspacePreset(
  presets: readonly WorkspacePreset[],
  input: {
    readonly label?: string | null | undefined;
    readonly workspacePath: string;
    readonly harnessId: string;
  },
): AddPresetResult {
  const workspacePath = input.workspacePath.trim();
  const harnessId = input.harnessId.trim();
  if (!workspacePath) {
    return { ok: false, message: "工作区路径不能为空" };
  }
  if (!harnessId) {
    return { ok: false, message: "Harness 标识不能为空" };
  }
  const normalizedPath = workspacePath.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  const normalizedHarness = harnessId.toLowerCase();
  const dup = presets.some(
    (p) =>
      p.workspacePath.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase() === normalizedPath &&
      p.harnessId.toLowerCase() === normalizedHarness,
  );
  if (dup) {
    return { ok: false, message: "相同工作区路径与 Harness 的预设已存在" };
  }

  const label = (input.label ?? "").trim() || `${workspacePath} (${harnessId})`;
  const slug = `${normalizedHarness}-${presets.length + 1}-${Date.now().toString(36)}`
    .replace(/[^a-z0-9-]/g, "-");
  const added: WorkspacePreset = {
    id: `preset-${slug}`,
    label,
    workspacePath,
    harnessId,
  };
  return { ok: true, presets: [...presets, added], added };
}

/** 按预设标识删除对应工作区预设。 */
export function removeWorkspacePreset(
  presets: readonly WorkspacePreset[],
  presetId: string,
): readonly WorkspacePreset[] {
  return presets.filter((p) => p.id !== presetId);
}

export const NODE_RECENT_WORKSPACES_STORAGE_KEY = "auriga.desktop.nodeRecentWorkspaces.v1";

export type NodeRecentWorkspacesMap = Readonly<Record<string, readonly string[]>>;

function normalizeRecentWorkspaceKey(rawPath: string): string {
  const trimmed = rawPath.trim();
  const isWindowsStyle = /^[a-zA-Z]:/.test(trimmed) || trimmed.startsWith("\\\\");
  const normalized = trimmed.replace(/[\\/]+/g, "/").replace(/\/+$/, "");
  return isWindowsStyle ? normalized.toLowerCase() : normalized;
}

/** 从存储读取按 `nodeId` 隔离的近期工作区路径记录；异常或损坏时降级为空映射。 */
export function loadNodeRecentWorkspaces(
  storage?: StoragePort | null,
): NodeRecentWorkspacesMap {
  if (!storage) {
    return {};
  }
  try {
    const raw = storage.getItem(NODE_RECENT_WORKSPACES_STORAGE_KEY);
    if (!raw) {
      return {};
    }
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return {};
    }
    const result: Record<string, readonly string[]> = {};
    for (const [nodeId, list] of Object.entries(parsed as Record<string, unknown>)) {
      const cleanNodeId = nodeId.trim();
      if (!cleanNodeId || !Array.isArray(list)) {
        continue;
      }
      const seen = new Set<string>();
      const cleaned: string[] = [];
      for (const item of list) {
        if (typeof item !== "string") {
          continue;
        }
        const trimmed = item.trim();
        if (!trimmed) {
          continue;
        }
        const key = normalizeRecentWorkspaceKey(trimmed);
        if (seen.has(key)) {
          continue;
        }
        seen.add(key);
        cleaned.push(trimmed);
      }
      if (cleaned.length > 0) {
        result[cleanNodeId] = cleaned;
      }
    }
    return result;
  } catch {
    return {};
  }
}

/** 将按 `nodeId` 隔离的近期工作区记录写入可选存储端口（受限环境吞错返回 `false`）。 */
export function saveNodeRecentWorkspaces(
  storage: StoragePort | null | undefined,
  map: NodeRecentWorkspacesMap,
): boolean {
  if (!storage) {
    return false;
  }
  try {
    storage.setItem(NODE_RECENT_WORKSPACES_STORAGE_KEY, JSON.stringify(map));
    return true;
  } catch {
    return false;
  }
}

/** 记录指定 `nodeId` 下最新使用的工作区路径（置顶去重、上限截断，绝不串染其他节点）。 */
export function recordNodeRecentWorkspace(
  map: NodeRecentWorkspacesMap,
  nodeId: string,
  workspacePath: string,
  maxPerNode = 6,
): NodeRecentWorkspacesMap {
  const cleanNodeId = nodeId.trim();
  const cleanPath = workspacePath.trim();
  if (!cleanNodeId || !cleanPath || maxPerNode <= 0) {
    return map;
  }
  const targetKey = normalizeRecentWorkspaceKey(cleanPath);
  const existing = map[cleanNodeId] ?? [];
  const filtered = existing.filter(
    (entry) => normalizeRecentWorkspaceKey(entry) !== targetKey,
  );
  return {
    ...map,
    [cleanNodeId]: [cleanPath, ...filtered].slice(0, maxPerNode),
  };
}

const ALLOWED_DOCTOR_KEYS = new Set<string>([
  "os",
  "arch",
  "dataDirOk",
  "pathEntriesCount",
  "keyringAvailable",
  "keyProtection",
  "keyDegraded",
  "identityFingerprint",
  "trustTamperedCount",
  "harnesses",
]);

const ALLOWED_HARNESS_DOCTOR_KEYS = new Set<string>([
  "harnessId",
  "enabled",
  "binaryFound",
  "binaryPath",
  "acpProbeOk",
  "versionSummary",
  "capabilities",
]);

const ALLOWED_HARNESS_CAPABILITY_KEYS = new Set<string>([
  "driverTrack",
  "supportsEffort",
  "supportedEfforts",
  "supportsSteer",
  "supportsFork",
  "supportsRevert",
  "supportsReview",
  "supportsStructuredDiff",
  "supportsUsageTelemetry",
  "models",
  "defaultModel",
  "permissionModes",
  "defaultPermissionMode",
]);

const SENSITIVE_DOCTOR_PATTERN = /(sk-[A-Za-z0-9_-]{8,}|Bearer\s+[A-Za-z0-9._-]+|-----BEGIN\s+[A-Z ]*PRIVATE KEY-----)/i;

/** 核验 `host_doctor` 诊断摘要仅含允许的脱敏字段且无敏感凭据文本，返回问题列表。 */
export function validateDoctorRedaction(summary: HostDoctorSummary): readonly string[] {
  const issues: string[] = [];
  const rawRecord = summary as unknown as Record<string, unknown>;
  for (const key of Object.keys(rawRecord)) {
    if (!ALLOWED_DOCTOR_KEYS.has(key)) {
      issues.push(`发现未列入脱敏白名单的诊断字段：${key}`);
    }
  }
  if (typeof summary.os !== "string" || summary.os.trim().length === 0) {
    issues.push("诊断字段 os 不能为空");
  } else if (SENSITIVE_DOCTOR_PATTERN.test(summary.os)) {
    issues.push("诊断字段 os 疑似包含未脱敏凭据");
  }
  if (typeof summary.arch !== "string" || summary.arch.trim().length === 0) {
    issues.push("诊断字段 arch 不能为空");
  } else if (SENSITIVE_DOCTOR_PATTERN.test(summary.arch)) {
    issues.push("诊断字段 arch 疑似包含未脱敏凭据");
  }
  if (!Number.isInteger(summary.pathEntriesCount) || summary.pathEntriesCount < 0) {
    issues.push("诊断字段 pathEntriesCount 必须为非负整数");
  }
  if (rawRecord.harnesses !== undefined) {
    if (!Array.isArray(rawRecord.harnesses)) {
      issues.push("诊断字段 harnesses 必须为数组");
    } else {
      rawRecord.harnesses.forEach((entryRaw, idx) => {
        if (!entryRaw || typeof entryRaw !== "object" || Array.isArray(entryRaw)) {
          issues.push(`诊断字段 harnesses[${idx}] 必须为对象`);
          return;
        }
        const entryRec = entryRaw as Record<string, unknown>;
        for (const key of Object.keys(entryRec)) {
          if (!ALLOWED_HARNESS_DOCTOR_KEYS.has(key)) {
            issues.push(`发现未列入脱敏白名单的 Harness 诊断字段：harnesses[${idx}].${key}`);
          }
          const val = entryRec[key];
          if (typeof val === "string" && SENSITIVE_DOCTOR_PATTERN.test(val)) {
            issues.push(`Harness 诊断字段 harnesses[${idx}].${key} 疑似包含未脱敏凭据`);
          }
          if (key === "capabilities" && val !== undefined) {
            if (!val || typeof val !== "object" || Array.isArray(val)) {
              issues.push(`Harness 诊断字段 harnesses[${idx}].capabilities 必须为对象`);
            } else {
              for (const [capKey, capVal] of Object.entries(val as Record<string, unknown>)) {
                if (!ALLOWED_HARNESS_CAPABILITY_KEYS.has(capKey)) {
                  issues.push(
                    `发现未列入脱敏白名单的 Harness 能力字段：harnesses[${idx}].capabilities.${capKey}`,
                  );
                }
                if (typeof capVal === "string" && SENSITIVE_DOCTOR_PATTERN.test(capVal)) {
                  issues.push(
                    `Harness 能力字段 harnesses[${idx}].capabilities.${capKey} 疑似包含未脱敏凭据`,
                  );
                }
              }
            }
          }
        }
      });
    }
  }
  return issues;
}

/** 将 `host_doctor` 诊断摘要格式化为可读脱敏文本。 */
export function formatDoctorReportText(summary: HostDoctorSummary): string {
  const lines = [
    `OS: ${summary.os}`,
    `Arch: ${summary.arch}`,
    `DataDir: ${summary.dataDirOk ? "OK" : "Unavailable"}`,
    `PATH Entries: ${summary.pathEntriesCount}`,
    `Keyring: ${summary.keyringAvailable ? "Available" : "Unavailable"}`,
  ];
  const harnesses = summary.harnesses ?? [];
  for (const h of harnesses) {
    const details = [`enabled=${h.enabled}`, `found=${h.binaryFound}`];
    if (h.binaryPath) {
      details.push(`path=${h.binaryPath}`);
    }
    if (h.versionSummary) {
      details.push(`version=${h.versionSummary}`);
    }
    lines.push(`Harness[${h.harnessId}]: ${details.join(" ")}`);
  }
  return lines.join("\n");
}

export type BackupOutputPathValidation =
  | { readonly ok: true; readonly cleanPath: string }
  | { readonly ok: false; readonly message: string };

/** 校验一致性备份封包输出路径。 */
export function validateBackupOutputPath(rawPath: string): BackupOutputPathValidation {
  const clean = rawPath.trim();
  if (!clean) {
    return { ok: false, message: "请输入一致性备份封包输出路径" };
  }
  if (/[\0\r\n]/.test(clean)) {
    return { ok: false, message: "备份路径不得包含空字节或换行符" };
  }
  if (clean.endsWith("/") || clean.endsWith("\\")) {
    return { ok: false, message: "备份路径必须包含封包文件名（如 auriga-backup.auribak）" };
  }
  return { ok: true, cleanPath: clean };
}

/** 生成需在交互式终端运行的 `auri backup restore` 命令文本（遵守 ADR-0016 真人确认红线）。 */
export function buildTerminalRestoreCommand(bundlePath: string): string {
  const clean = bundlePath.trim();
  const escaped = clean.replace(/"/g, '\\"');
  return `auri backup restore --input "${escaped}"`;
}
