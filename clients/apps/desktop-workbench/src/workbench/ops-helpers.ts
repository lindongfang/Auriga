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

export const DEFAULT_WORKSPACE_PRESETS: readonly WorkspacePreset[] = [
  {
    id: "preset-auriga-codex",
    label: "Auriga (Codex)",
    workspacePath: "D:/Workspace/Auriga",
    harnessId: "codex",
  },
  {
    id: "preset-docs-pi",
    label: "Docs (Pi)",
    workspacePath: "D:/Workspace/Docs",
    harnessId: "pi",
  },
];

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
  "maxConcurrentProcesses",
  "activeProcesses",
  "circuitState",
  "circuitReason",
  "circuitOpenedAtMs",
  "deploymentAdvisory",
  "guardrailNotice",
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
    lines.push(
      `Harness[${h.harnessId}]: enabled=${h.enabled} found=${h.binaryFound} concurrency=${h.activeProcesses}/${h.maxConcurrentProcesses} circuit=${h.circuitState}(${h.circuitReason}) advisory=${h.deploymentAdvisory}`,
    );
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

export type SessionPrewarmTrigger = "post_create" | "composer_focus" | "composer_first_input";

export const DEFAULT_PREWARM_COOLDOWN_MS = 30_000;

export interface SessionPrewarmGateInput {
  readonly nodeId: string | null | undefined;
  readonly sessionId: string | null | undefined;
  readonly connected: boolean;
  readonly canWrite: boolean;
  readonly isRunning: boolean;
  readonly trigger: SessionPrewarmTrigger;
  readonly isUserInitiatedFocus: boolean;
  readonly suppressFocusPrewarm: boolean;
  readonly prevDraftText: string;
  readonly nextDraftText: string;
  readonly inFlightKeys: ReadonlySet<string>;
  readonly warmedAtByKey: ReadonlyMap<string, number>;
  readonly nowMs: number;
  readonly cooldownMs?: number | undefined;
}

/** 构造按 `(nodeId, sessionId)` 隔离的预热防重与冷却作用域键。 */
export function buildPrewarmScopeKey(
  nodeId: string | null | undefined,
  sessionId: string | null | undefined,
): string | null {
  const nid = nodeId?.trim();
  const sid = sessionId?.trim();
  if (!nid || !sid) {
    return null;
  }
  return `${nid}\u0000${sid}`;
}

/** 纯逻辑判定当前是否应当异步触发 `session_prewarm`（严格拦截纯浏览自动聚焦、空白首字、在途并发与冷却期重复请求）。 */
export function shouldTriggerSessionPrewarm(input: SessionPrewarmGateInput): boolean {
  if (!input.connected || !input.canWrite || input.isRunning) {
    return false;
  }
  const key = buildPrewarmScopeKey(input.nodeId, input.sessionId);
  if (!key) {
    return false;
  }
  if (input.inFlightKeys.has(key)) {
    return false;
  }
  const cooldownMs = input.cooldownMs ?? DEFAULT_PREWARM_COOLDOWN_MS;
  const lastWarmedAt = input.warmedAtByKey.get(key);
  if (lastWarmedAt !== undefined && input.nowMs - lastWarmedAt < cooldownMs) {
    return false;
  }
  switch (input.trigger) {
    case "post_create":
      return true;
    case "composer_focus":
      return input.isUserInitiatedFocus && !input.suppressFocusPrewarm;
    case "composer_first_input":
      return input.prevDraftText.trim().length === 0 && input.nextDraftText.trim().length > 0;
  }
}
