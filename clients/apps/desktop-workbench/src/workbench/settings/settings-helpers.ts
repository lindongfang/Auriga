/**
 * F-07 设置中心纯逻辑校验器、四级 `AccessScope` 权限裁剪矩阵与脱敏辅助。
 *
 * 严格零 DOM / 零 `@tauri-apps/*` 耦合，供设置组件与 Vitest 单元测试共用。
 */

import type {
  AccessScope,
  HarnessCapabilities,
  HarnessCatalogEntry,
  HarnessIntegrationSource,
  HarnessReloadEnvResult,
  HarnessRuntimeConfigItem,
  HostDoctorSummary,
  PairedDeviceSummary,
  RemotePeerRole,
} from "@auriga/contract-client";
import {
  CHAT_DISPLAY_MODES,
  type ChatDisplayMode,
  type ChatDisplayModeMeta,
} from "../../components/timeline/density.js";
import { formatSpkiGrouped, parsePairingCodeClientSide } from "../pairing-helpers.js";
import { validateDoctorRedaction } from "../ops-helpers.js";

/** 设置中心六个标签页标识（严格保持「环境节点 → Harness → 会话与权限 → 外观与排版 → 快捷键 → 维护与诊断」顺序）。 */
export type SettingsTabId =
  | "environments"
  | "harnesses"
  | "policy"
  | "appearance"
  | "shortcuts"
  | "diagnostics";

export interface SettingsTabMeta {
  readonly id: SettingsTabId;
  readonly group: "环境与驱动" | "会话与偏好";
  readonly label: string;
}

/** 设置中心固定有序标签页清单。 */
export const SETTINGS_TABS: readonly SettingsTabMeta[] = [
  { id: "environments", group: "环境与驱动", label: "环境节点" },
  { id: "harnesses", group: "环境与驱动", label: "Harness" },
  { id: "policy", group: "会话与偏好", label: "会话与权限" },
  { id: "appearance", group: "会话与偏好", label: "外观与排版" },
  { id: "shortcuts", group: "会话与偏好", label: "快捷键" },
  { id: "diagnostics", group: "会话与偏好", label: "维护与诊断" },
];

/** 对话展示密度选项（1:1 对齐时间线 4 档过程展示模式，消除有损映射）。 */
export type ChatDisplayDensity = ChatDisplayMode;

export type ChatDensityMeta = ChatDisplayModeMeta;

export const CHAT_DISPLAY_DENSITIES: readonly ChatDensityMeta[] = CHAT_DISPLAY_MODES;

/** 归一化展示密度值（兼容旧版 `detailed` / `standard` 别名）。 */
export function normalizeChatDisplayMode(raw: unknown): ChatDisplayMode {
  switch (raw) {
    case "expanded":
    case "detailed":
      return "expanded";
    case "all":
    case "standard":
      return "all";
    case "compact":
      return "compact";
    case "zen":
      return "zen";
    default:
      return "all";
  }
}

/** 居中阅读列宽可选档位（px）。 */
export type ReadingWidthPx = 720 | 780 | 920;

export const DEFAULT_READING_WIDTH_PX: ReadingWidthPx = 780;

export const READING_WIDTH_OPTIONS: readonly ReadingWidthPx[] = [720, 780, 920];

export const READING_WIDTH_STORAGE_KEY = "auriga.workbench.readingWidthPx";

/** 归一化阅读列宽，仅放行 `720 | 780 | 920`，异常值回退默认 `780`。 */
export function normalizeReadingWidthPx(raw: unknown): ReadingWidthPx {
  const num = typeof raw === "number" ? raw : typeof raw === "string" ? Number(raw.trim()) : NaN;
  if (num === 720 || num === 780 || num === 920) {
    return num;
  }
  return DEFAULT_READING_WIDTH_PX;
}

/** 从本地存储读取并归一化居中阅读列宽。 */
export function loadPersistedReadingWidth(
  storage: Pick<Storage, "getItem"> | null | undefined,
): ReadingWidthPx {
  if (!storage) {
    return DEFAULT_READING_WIDTH_PX;
  }
  try {
    return normalizeReadingWidthPx(storage.getItem(READING_WIDTH_STORAGE_KEY));
  } catch {
    return DEFAULT_READING_WIDTH_PX;
  }
}

/** 将居中阅读列宽写入本地存储。 */
export function savePersistedReadingWidth(
  storage: Pick<Storage, "setItem"> | null | undefined,
  width: ReadingWidthPx,
): void {
  if (!storage) {
    return;
  }
  try {
    storage.setItem(READING_WIDTH_STORAGE_KEY, String(normalizeReadingWidthPx(width)));
  } catch {
    // 存储空间受限或无痕模式异常时静默降级，仅保持内存态生效。
  }
}

/** 在文档根节点同步注入 `--aw-reading-max-width` CSS 变量。 */
export function applyReadingWidthCssVariable(
  root: Pick<HTMLElement, "style"> | null | undefined,
  width: ReadingWidthPx,
): void {
  root?.style.setProperty("--aw-reading-max-width", `${normalizeReadingWidthPx(width)}px`);
}

export interface ResolveEffectiveSettingsScopeInput {
  readonly activeNodeScope: AccessScope;
  readonly localHostScope?: AccessScope | null | undefined;
}

/**
 * 解耦设置中心与命令中心的本机管理权限和当前激活会话节点权限：
 * 只要本机宿主节点具备管理权（`local_owner` / `local_admin`），
 * 左栏切往任意远程节点会话时仍保留本机宿主管理范围；其余场景按激活节点裁剪。
 */
export function resolveEffectiveSettingsScope(
  input: ResolveEffectiveSettingsScopeInput,
): AccessScope {
  if (
    input.localHostScope === "local_owner" ||
    input.localHostScope === "local_admin"
  ) {
    return input.localHostScope;
  }
  return input.activeNodeScope;
}

/** 官方只读终端安装命令指引表（严禁内置安装/更新按钮与自定义凭证表单）。 */
export interface OfficialHarnessInstallHint {
  readonly harnessId: string;
  readonly displayName: string;
  readonly summary: string;
  readonly command: string;
}

export const OFFICIAL_HARNESS_INSTALL_HINTS: Readonly<
  Record<string, OfficialHarnessInstallHint>
> = {
  codex: {
    harnessId: "codex",
    displayName: "Codex",
    summary: "OpenAI 官方终端编码代理（复用宿主机 CLI 登录态）",
    command: "npm install -g @openai/codex && codex login",
  },
  agy: {
    harnessId: "agy",
    displayName: "Antigravity (agy)",
    summary: "Google Antigravity 桌面随附 CLI（单租户本机认证）",
    command: "agy --version  # 请通过 Antigravity 桌面端 Command Palette 安装 CLI 到 PATH",
  },
  pi: {
    harnessId: "pi",
    displayName: "Pi",
    summary: "轻量级多模型终端 Agent（复用宿主机 CLI 配置）",
    command: "npm install -g @mariozechner/pi-coding-agent && pi --version",
  },
};

export function resolveOfficialHarnessInstallHint(
  harnessId: string,
): OfficialHarnessInstallHint {
  const clean = harnessId.trim().toLowerCase();
  const known = OFFICIAL_HARNESS_INSTALL_HINTS[clean];
  if (known) {
    return known;
  }
  return {
    harnessId: clean || "unknown",
    displayName: harnessId || "未知驱动",
    summary: "请使用官方受管终端安装并确认可执行文件位于系统 PATH 中",
    command: `${clean || "harness"} --version`,
  };
}

/** 四级 `AccessScope` 能力裁剪结果模型。 */
export interface SettingsAccessCapabilities {
  readonly scope: AccessScope;
  readonly canManageLocalHost: boolean;
  readonly canViewLocalGateway: boolean;
  readonly canManageHarnesses: boolean;
  readonly canRunHostDoctor: boolean;
  readonly canAccessStorage: boolean;
  readonly canViewStorageHostPath: boolean;
  readonly canCreateBackup: boolean;
  readonly canAccessSessions: boolean;
  readonly visibleTabs: readonly SettingsTabId[];
}

/** 根据连接授权范围解析设置中心与命令中心的精确能力可见性矩阵。 */
export function resolveSettingsCapabilities(
  scope: AccessScope,
): SettingsAccessCapabilities {
  const isLocalAdmin = scope === "local_owner" || scope === "local_admin";
  const isRemoteClient = scope === "remote_client";
  const canAccessSessions = isLocalAdmin || isRemoteClient;
  const canAccessStorage = isLocalAdmin || isRemoteClient;

  const visibleTabs: SettingsTabId[] = isLocalAdmin
    ? ["environments", "harnesses", "policy", "appearance", "shortcuts", "diagnostics"]
    : isRemoteClient
      ? ["environments", "policy", "appearance", "shortcuts", "diagnostics"]
      : ["appearance", "shortcuts"];

  return {
    scope,
    canManageLocalHost: isLocalAdmin,
    canViewLocalGateway: isLocalAdmin,
    canManageHarnesses: isLocalAdmin,
    canRunHostDoctor: isLocalAdmin,
    canAccessStorage,
    canViewStorageHostPath: isLocalAdmin,
    canCreateBackup: isLocalAdmin,
    canAccessSessions,
    visibleTabs,
  };
}

/** 失败关闭配对码解析结果（展示预览不含 `pairingToken` 原文，仅供提交层消费内存引用）。 */
export interface FailClosedPairingPreview {
  readonly nodeId: string;
  readonly url: string;
  readonly spkiSha256: string;
  readonly spkiGroupedFingerprint: string;
  readonly expiresAtMs: number;
}

export type FailClosedPairingParseResult =
  | { readonly ok: true; readonly preview: FailClosedPairingPreview }
  | { readonly ok: false; readonly message: string; readonly hasPairingPrefix: boolean };

/** 判断原始输入是否携带 `auriga-pair:v1:` 前缀（用于强制擦除密码框 DOM）。 */
export function hasPairingCodePrefix(rawCode: string): boolean {
  return rawCode.trim().startsWith("auriga-pair:v1:");
}

/**
 * 失败关闭解析粘贴的 `auriga-pair:v1:` 配对码：
 * 仅允许无 query/fragment 的 `https://` 或 `wss://` 端点与完整 64 位 hex SPKI SHA-256 指纹，
 * 返回给 UI 状态的预览彻底剔除 `pairingToken`。
 */
export function parseFailClosedPairingCode(
  rawCode: string,
): FailClosedPairingParseResult {
  const hasPrefix = hasPairingCodePrefix(rawCode);
  const base = parsePairingCodeClientSide(rawCode);
  if (!base.ok) {
    return { ok: false, message: base.message, hasPairingPrefix: hasPrefix };
  }
  return {
    ok: true,
    preview: {
      nodeId: base.preview.nodeId,
      url: base.preview.url,
      spkiSha256: base.preview.spkiSha256,
      spkiGroupedFingerprint: formatSpkiGrouped(base.preview.spkiSha256),
      expiresAtMs: base.preview.expiresAtMs,
    },
  };
}

export type PairingRoleDecisionValidation =
  | { readonly ok: true; readonly grantedRole: RemotePeerRole }
  | { readonly ok: false; readonly message: string };

/** 获取某个待审 2A 请求合法的可授予角色列表（仅允许同级确认或向 `notifier` 单向降级）。 */
export function getAllowedGrantRoles(
  requestedRole: RemotePeerRole,
): readonly RemotePeerRole[] {
  if (requestedRole === "client") {
    return ["client", "notifier"];
  }
  if (requestedRole === "notifier") {
    return ["notifier"];
  }
  return [];
}

/** 校验 2A 审批授予角色：严禁将 `notifier` 越权提级为 `client`，并拒绝 `unknown`。 */
export function validatePairingGrantRole(
  requestedRole: RemotePeerRole,
  grantedRole: RemotePeerRole,
): PairingRoleDecisionValidation {
  if (requestedRole === "unknown" || grantedRole === "unknown") {
    return {
      ok: false,
      message: "安全策略拒绝未知角色（unknown）的配对审批",
    };
  }
  if (requestedRole === "notifier" && grantedRole === "client") {
    return {
      ok: false,
      message:
        "安全策略禁止将仅通知审批端（RemoteNotifier）申请越权提级为会话客户端（client）",
    };
  }
  return { ok: true, grantedRole };
}

export type CustomProgramValidation =
  | { readonly ok: true; readonly customProgram: string | null }
  | { readonly ok: false; readonly message: string };

/**
 * 校验 Harness 自定义可执行路径：
 * 无 Shell 拉起下严禁配置 Windows `.cmd` / `.bat` 批处理包装脚本（含引号、大小写不敏感）。
 */
export function validateCustomProgramPath(raw: string): CustomProgramValidation {
  if (/[\0\r\n]/.test(raw)) {
    return { ok: false, message: "可执行文件路径不得包含控制字符或换行符" };
  }
  const trimmed = raw.trim();
  if (!trimmed) {
    return { ok: true, customProgram: null };
  }
  const unquoted = trimmed.replace(/^["']+/, "").replace(/["']+$/, "").trim();
  if (!unquoted) {
    return { ok: true, customProgram: null };
  }
  if (/\.(cmd|bat)$/i.test(unquoted)) {
    return {
      ok: false,
      message:
        "Windows 安全校验拦截：无 Shell 模式严禁配置 .cmd / .bat 批处理脚本，请填入原生 .exe 可执行文件路径或留空回退 PATH",
    };
  }
  return { ok: true, customProgram: trimmed };
}

export type PhysicalBackupPathValidation =
  | { readonly ok: true; readonly cleanPath: string }
  | { readonly ok: false; readonly message: string };

const POSIX_ABSOLUTE_FILE_RE = /^\/(?!\/).+/;
const WINDOWS_DRIVE_ABSOLUTE_FILE_RE = /^[A-Za-z]:[\\/].+/;
const WINDOWS_UNC_ABSOLUTE_FILE_RE = /^\\\\[^\\/]+\\[^\\/]+\\.+/;

/**
 * 校验一致性备份 `.auribak` 物理绝对路径：
 * - 严格拦截 `~`、`~/...`、`~\...`（后台守护不经过 Shell 展开波浪号）；
 * - 严格拦截相对路径（`./`、`../`、`backups/a.auribak`、盘符相对路径 `C:a.auribak`）；
 * - 严格拦截以 `/` 或 `\` 结尾的目录路径与空字节/换行；
 * - 仅放行 POSIX `/...`、Windows 盘符 `X:\...` / `X:/...` 与 UNC `\\host\share\...`。
 */
export function validatePhysicalAbsoluteBackupPath(
  rawPath: string,
): PhysicalBackupPathValidation {
  if (/[\0\r\n]/.test(rawPath)) {
    return { ok: false, message: "备份路径不得包含空字节或换行符" };
  }
  const clean = rawPath.trim();
  if (!clean) {
    return { ok: false, message: "请输入物理绝对备份路径（例如 C:\\Auriga\\backup.auribak 或 /var/backups/node.auribak）" };
  }
  if (clean === "~" || clean.startsWith("~/") || clean.startsWith("~\\")) {
    return {
      ok: false,
      message: "后台守护不经过 Shell 展开 `~`，请改用完整物理绝对路径",
    };
  }
  if (clean.endsWith("/") || clean.endsWith("\\")) {
    return {
      ok: false,
      message: "备份路径必须指向具体 .auribak 文件名，不能仅填写目录",
    };
  }
  const isValidAbsolute =
    POSIX_ABSOLUTE_FILE_RE.test(clean) ||
    WINDOWS_DRIVE_ABSOLUTE_FILE_RE.test(clean) ||
    WINDOWS_UNC_ABSOLUTE_FILE_RE.test(clean);
  if (!isValidAbsolute) {
    return {
      ok: false,
      message: "安全校验拦截：禁止相对路径，请填写以 `/`、`X:\\` 或 `\\\\host\\share\\` 开头的物理绝对路径",
    };
  }
  return { ok: true, cleanPath: clean };
}

/** 格式化单向脱敏的设备推送绑定摘要（严禁返回原始 HPKE 公钥或 `pt_*`）。 */
export function formatDesensitizedPushBindingSummary(
  device: PairedDeviceSummary,
): string {
  if (device.role === "notifier") {
    const count = device.boundPushTargetCount ?? 0;
    return `受委托客户端推送绑定计数：${count}（HPKE 公钥与路由令牌已脱敏隐藏）`;
  }
  if (device.pushTargetConfigured) {
    const relay = device.pushBindingNotifierId?.trim() || "已绑中继";
    return `已启用加密推送绑定（中继：${relay}，令牌已脱敏）`;
  }
  return "未配置推送绑定";
}

/** 根据授权设备角色生成分级二次确认撤销提示文本。 */
export function describeSettingsDeviceRevokePrompt(device: PairedDeviceSummary): {
  readonly title: string;
  readonly description: string;
} {
  if (device.role === "notifier") {
    const count = device.boundPushTargetCount ?? 0;
    return {
      title: `确认撤销通知审批端「${device.deviceId}」？`,
      description: `撤销后该 RemoteNotifier 中继连接将立即断开失效${
        count > 0 ? `，且其关联的 ${count} 个加密推送绑定将同步失效` : ""
      }。此操作不可撤销，重新接入需重新配对。`,
    };
  }
  return {
    title: `确认撤销会话客户端「${device.deviceId}」？`,
    description:
      "撤销后该远程桌面客户端的连接凭据与会话控制授权将立即吊销并从当前节点断线，本机已有会话数据不受影响。",
  };
}

/** 对 `host_doctor` 返回结果执行脱敏白名单审计（返回所有违规描述，空数组表示通过）。 */
export function checkDoctorReportRedaction(
  summary: HostDoctorSummary,
): readonly string[] {
  return validateDoctorRedaction(summary);
}

export type DefaultPermissionModeValidation =
  | { readonly ok: true; readonly defaultPermissionMode: string | null }
  | { readonly ok: false; readonly message: string };

/**
 * 校验特定 Harness 的默认权限模式配置：
 * - `null` / `undefined` / 纯空白统一归一化为 `null`（表示尚未在 Auriga 保存覆写，直接沿用驱动上报的原生默认模式）；
 * - 非空时不得包含控制字符，且必须命中目标驱动真实声明的 `permissionModes` 列表。
 */
export function validateHarnessDefaultPermissionMode(
  rawMode: string | null | undefined,
  capabilities: HarnessCapabilities | null | undefined,
): DefaultPermissionModeValidation {
  if (rawMode === null || rawMode === undefined) {
    return { ok: true, defaultPermissionMode: null };
  }
  if (/[\0\r\n]/.test(rawMode)) {
    return { ok: false, message: "默认权限模式标识不得包含控制字符或换行符" };
  }
  const trimmed = rawMode.trim();
  if (!trimmed) {
    return { ok: true, defaultPermissionMode: null };
  }
  const modes = capabilities?.permissionModes ?? [];
  if (modes.length === 0) {
    return {
      ok: false,
      message: "当前驱动未声明可用权限模式，不允许配置非空默认权限模式",
    };
  }
  if (!modes.some((m) => m.id === trimmed)) {
    return {
      ok: false,
      message: `权限模式「${trimmed}」不属于当前驱动声明的可用档位`,
    };
  }
  return { ok: true, defaultPermissionMode: trimmed };
}

/**
 * 根据驱动独立持久化配置 `defaultPermissionMode` 与实时 `HarnessCapabilities` 解析新建会话初始权限模式：
 * 1. 若驱动未声明任何可用 `permissionModes`（如 `pi`），返回 `null`；
 * 2. 若驱动独立配置 `configuredDefaultPermissionMode` 非空且存在于 `permissionModes`，直接回填之；
 * 3. 否则若驱动自身 `capabilities.defaultPermissionMode` 非空且存在于 `permissionModes`，回退之；
 * 4. 否则安全兜底返回首个非高危（`!dangerous`）档位，若全为高危且未显式配置则返回 `null`。
 */
export function resolveEffectivePermissionModeForHarness(
  configuredDefaultPermissionMode: string | null | undefined,
  capabilities: HarnessCapabilities | null | undefined,
): string | null {
  const modes = capabilities?.permissionModes ?? [];
  if (modes.length === 0) {
    return null;
  }

  const configured = configuredDefaultPermissionMode?.trim();
  if (configured && modes.some((m) => m.id === configured)) {
    return configured;
  }

  const driverDefault = capabilities?.defaultPermissionMode?.trim();
  if (driverDefault && modes.some((m) => m.id === driverDefault)) {
    return driverDefault;
  }

  return modes.find((m) => !m.dangerous)?.id ?? null;
}

/**
 * 解析「设置 → Harness 管理」界面当前应选中高亮的原生权限模式标识：
 * - 无可用 `permissionModes` 时返回 `null`；
 * - 若用户在本页已点选有效草稿，优先高亮草稿值；
 * - 否则高亮已保存覆写或驱动原生 `capabilities.defaultPermissionMode`（直接对齐原生默认模式）。
 */
export function resolveHarnessesTabActivePermissionMode(
  item: Pick<HarnessRuntimeConfigItem, "defaultPermissionMode" | "capabilities">,
  hasDraft: boolean,
  draftMode: string | null | undefined,
): string | null {
  const modes = item.capabilities.permissionModes;
  if (modes.length === 0) {
    return null;
  }
  if (hasDraft) {
    const draft = draftMode?.trim();
    if (draft && modes.some((m) => m.id === draft)) {
      return draft;
    }
  }
  return resolveEffectivePermissionModeForHarness(
    item.defaultPermissionMode,
    item.capabilities,
  );
}

/**
 * 解析「设置 → Harness 管理」保存或切换启停时应提交的 `defaultPermissionMode`：
 * - 无可用 `permissionModes` 时返回 `null`；
 * - 若用户在本页显式点选了合法原生模式草稿，提交该草稿值；
 * - 否则保留原有持久化值（尚未覆写时保持 `null`，避免仅切换启停或修改路径时意外固化覆写）。
 */
export function resolveHarnessesTabSubmittedPermissionMode(
  item: Pick<HarnessRuntimeConfigItem, "defaultPermissionMode" | "capabilities">,
  hasDraft: boolean,
  draftMode: string | null | undefined,
): string | null {
  const modes = item.capabilities.permissionModes;
  if (modes.length === 0) {
    return null;
  }
  if (hasDraft) {
    const draft = draftMode?.trim();
    if (draft && modes.some((m) => m.id === draft)) {
      return draft;
    }
  }
  const check = validateHarnessDefaultPermissionMode(
    item.defaultPermissionMode ?? null,
    item.capabilities,
  );
  return check.ok ? check.defaultPermissionMode : null;
}

/** 环境变量重载入口权限与节点隔离裁决结果（D9：仅本机管理/所有者节点允许）。 */
export interface HarnessEnvReloadPolicy {
  readonly allowed: boolean;
  readonly reason: string | null;
}

/**
 * 判定当前设置页目标节点是否允许触发 `harness_reload_env`：
 * 仅当具备本机管理权限（`local_owner` / `local_admin`）且当前查看本机节点时放行；
 * 远程节点或非本机管理权限下隐藏/禁用按钮并给出简洁中文说明。
 */
export function resolveHarnessEnvReloadPolicy(input: {
  readonly grantedScope: AccessScope;
  readonly targetNodeKind: "local" | "remote";
}): HarnessEnvReloadPolicy {
  const isLocalAdmin =
    input.grantedScope === "local_owner" || input.grantedScope === "local_admin";
  if (isLocalAdmin && input.targetNodeKind === "local") {
    return { allowed: true, reason: null };
  }
  return {
    allowed: false,
    reason: "仅支持在本机节点重载环境",
  };
}

export type DeclarativeHarnessIdValidation =
  | { readonly ok: true; readonly harnessId: string }
  | { readonly ok: false; readonly message: string };

const DECLARATIVE_HARNESS_ID_RE = /^[a-z0-9][a-z0-9_-]{0,31}$/;

/**
 * 校验声明式按需集成自定义驱动标识：
 * 仅允许小写字母、数字、连字符或下划线（1–32 字符，防路径/Shell 注入）且不得与既有已集成 ID 冲突。
 */
export function validateDeclarativeHarnessId(
  rawId: string,
  existingIds: readonly string[],
): DeclarativeHarnessIdValidation {
  const trimmed = rawId.trim();
  if (!trimmed) {
    return { ok: false, message: "请输入驱动标识（仅支持小写字母、数字、- 与 _）" };
  }
  if (!DECLARATIVE_HARNESS_ID_RE.test(trimmed)) {
    return {
      ok: false,
      message: "驱动标识格式不合法：须以小写字母或数字开头，仅含小写字母、数字、-、_，长度不超过 32",
    };
  }
  if (existingIds.some((id) => id.trim().toLowerCase() === trimmed)) {
    return {
      ok: false,
      message: `驱动标识「${trimmed}」已存在于当前集成清单中`,
    };
  }
  return { ok: true, harnessId: trimmed };
}

export type CustomArgsParseResult =
  | { readonly ok: true; readonly args: readonly string[] }
  | { readonly ok: false; readonly message: string };

/**
 * 解析并校验自定义启动参数输入文本（支持空格分隔与成对双引号/单引号片段，拒绝控制字符与未闭合引号）。
 */
export function parseCustomArgsInput(raw: string): CustomArgsParseResult {
  if (/[\0\r\n]/.test(raw)) {
    return { ok: false, message: "启动参数不得包含控制字符或换行符" };
  }
  const trimmed = raw.trim();
  if (!trimmed) {
    return { ok: true, args: [] };
  }
  const args: string[] = [];
  let current = "";
  let inToken = false;
  let quote: '"' | "'" | null = null;
  for (let i = 0; i < trimmed.length; i += 1) {
    const ch = trimmed[i] ?? "";
    if (quote !== null) {
      if (ch === quote) {
        quote = null;
      } else {
        current += ch;
      }
      continue;
    }
    if (ch === '"' || ch === "'") {
      quote = ch;
      inToken = true;
      continue;
    }
    if (/\s/.test(ch)) {
      if (inToken) {
        args.push(current);
        current = "";
        inToken = false;
      }
      continue;
    }
    current += ch;
    inToken = true;
  }
  if (quote !== null) {
    return { ok: false, message: "启动参数存在未闭合的引号，请补全后再保存" };
  }
  if (inToken) {
    args.push(current);
  }
  return { ok: true, args };
}

export function buildCatalogAddPayload(entry: HarnessCatalogEntry): HarnessConfigUpdateInput {
  // 目录推荐参数不等于用户覆写，来源和默认参数均由宿主解析。
  return {
    harnessId: entry.harnessId,
    enabled: true,
    customProgram: null,
    defaultPermissionMode: null,
    displayName: entry.displayName,
  };
}

export function resolveHarnessConfigFields(item: HarnessRuntimeConfigItem) {
  const isCustom = item.source === "declarative_acp";
  return {
    isCustom,
    showArgsField: isCustom || item.capabilities.driverTrack === "standard_acp"
      || (item.customArgs?.length ?? 0) > 0,
    canRemove: item.removable === true && item.source !== "builtin_plugin",
  };
}

export interface HarnessConfigUpdateInput {
  readonly harnessId: string;
  readonly enabled: boolean;
  readonly customProgram: string | null;
  readonly defaultPermissionMode: string | null;
  readonly displayName?: string | null | undefined;
  readonly customArgs?: readonly string[] | null | undefined;
  readonly source?: HarnessIntegrationSource | null | undefined;
}

/**
 * 构造切换驱动「启用/停用」开关时的 `harness_config_update` 请求载荷：
 * 严格仅提交该驱动已落盘的 `customProgram` 与已保存默认权限模式，绝不顺带提交页面未保存草稿。
 */
export function buildHarnessToggleUpdatePayload(
  item: HarnessRuntimeConfigItem,
): HarnessConfigUpdateInput {
  return {
    harnessId: item.harnessId,
    enabled: !item.enabled,
    customProgram: item.customProgram ?? null,
    defaultPermissionMode: resolveHarnessesTabSubmittedPermissionMode(item, false, null),
  };
}

/** 将 `harness_reload_env` 结果格式化为极简脱敏中文反馈（零环境变量原文与内部符号）。 */
export function formatHarnessReloadSummary(result: HarnessReloadEnvResult): string {
  const reloadedCount = result.reloadedHarnessIds.length;
  if (reloadedCount === 0) {
    return `环境已重载（修订 #${result.envRevision}，已检索 ${result.pathEntriesCount} 项系统路径，当前无需重启驱动）`;
  }
  return `环境已重载（修订 #${result.envRevision}，已检索 ${result.pathEntriesCount} 项系统路径，已平滑刷新 ${reloadedCount} 个驱动）`;
}
