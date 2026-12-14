/**
 * 纯 ES2023 弹性输入坞逻辑模型与状态机辅助（零 DOM 与零 `@tauri-apps/*` 耦合）。
 */

import type {
  HarnessCapabilities,
  HarnessPermissionModeWire,
  PlanChecklistItem,
  PlanChecklistPayload,
  SessionTimelineState,
  WorkspaceFileChangeKind,
  WorkspaceFileEntryWire,
} from "@auriga/contract-client";
import { MAX_EPHEMERAL_BLOB_BYTES } from "../platform-port.js";
import { formatHarnessDisplayName } from "../../components/harness-presentation.js";
import type {
  PendingAttachmentChip,
  WorkspaceMentionChip,
} from "../workbench-store.js";

/** 兼容协议 `WorkspaceFileEntryWire` 与可选前端/夹具 `isBinary` 标记的候选文件描述。 */
export type WorkspaceFileCandidate = WorkspaceFileEntryWire & {
  readonly isBinary?: boolean | null | undefined;
};

/** 服务端托管只读排队提示词展示项。 */
export interface QueuedPromptDisplayItem {
  readonly id: string;
  readonly text: string;
  readonly refCount?: number | undefined;
  readonly attachmentCount?: number | undefined;
}

/** 节点已启用驱动简明信息，用于分叉/跨驱动新建 Worktree 引导菜单。 */
export interface EnabledHarnessOption {
  readonly harnessId: string;
  readonly label?: string | undefined;
  readonly defaultModel?: string | null | undefined;
}

/** 由 `HarnessCapabilities` 计算得出的动态能力门控与当前有效配置。 */
export interface CapabilityGateState {
  readonly showModelSelector: boolean;
  readonly showEffortSelector: boolean;
  readonly showPermissionSelector: boolean;
  readonly supportsSteer: boolean;
  readonly supportsFork: boolean;
  readonly effectiveModel: string | null;
  readonly effectiveEffort: string | null;
  readonly effectivePermissionMode: HarnessPermissionModeWire | null;
}

/** 任务清单上方进度条聚合摘要。 */
export interface PlanBarSummary {
  readonly total: number;
  readonly completed: number;
  readonly percent: number;
  readonly currentItem: PlanChecklistItem | null;
  readonly allCompleted: boolean;
  readonly shouldHide: boolean;
}

/** 输入坞右下角动作区模式枚举。 */
export type ComposerActionMode =
  | "archived"
  | "offline"
  | "active_with_draft"
  | "active_stop_only"
  | "external_send"
  | "external_register"
  | "idle_send";

/** 输入坞编辑锁定原因。 */
export type ComposerLockReason = "archived" | "offline" | "readonly" | null;

/** 输入坞统一编辑锁控状态。 */
export interface ComposerLockState {
  readonly isLocked: boolean;
  readonly reason: ComposerLockReason;
}

/** 顶部全局断连横幅展示裁决结果（与输入坞内嵌重连条去重）。 */
export interface TopDisconnectBannerState {
  readonly showLocalHostDisconnectBanner: boolean;
  readonly showActiveRemoteDisconnectBanner: boolean;
}

/** 动态动作区解析结果。 */
export interface ComposerActionState {
  readonly mode: ComposerActionMode;
  readonly stopLabel: "停止" | "取消本轮";
  readonly canSteer: boolean;
  readonly canSubmit: boolean;
}

/** 常见二进制及媒体资源扩展名集合（用于未携带 `isBinary` 标记时的线协议文件名兜底过滤）。 */
const BINARY_EXTENSION_SET = new Set<string>([
  "png",
  "jpg",
  "jpeg",
  "gif",
  "webp",
  "bmp",
  "ico",
  "avif",
  "tiff",
  "pdf",
  "zip",
  "tar",
  "gz",
  "tgz",
  "bz2",
  "xz",
  "7z",
  "rar",
  "wasm",
  "exe",
  "dll",
  "so",
  "dylib",
  "lib",
  "a",
  "o",
  "obj",
  "bin",
  "dat",
  "db",
  "sqlite",
  "sqlite3",
  "woff",
  "woff2",
  "ttf",
  "otf",
  "eot",
  "mp3",
  "wav",
  "ogg",
  "mp4",
  "mov",
  "webm",
  "pyc",
  "class",
  "jar",
]);

const EFFORT_METADATA: Record<string, { readonly label: string; readonly description: string }> = {
  low: { label: "low", description: "快速响应，适度推理开销" },
  medium: { label: "medium", description: "平衡速度与代码推理深度" },
  high: { label: "high", description: "深度推理，适合复杂排障与重构" },
  xhigh: { label: "xhigh", description: "极限推理预算，适合高难度根因定位" },
};

/** 将内部驱动标识格式化为面向用户展示的标准名称。 */
export function canonicalHarnessLabel(harnessId: string | null | undefined): string {
  return formatHarnessDisplayName(harnessId, { emptyFallback: "未绑定驱动" });
}

/** 获取推理强度档位的展示文案（未知档位按原样透传）。 */
export function formatEffortMeta(effort: string): {
  readonly id: string;
  readonly label: string;
  readonly description: string;
} {
  const clean = effort.trim();
  const known = EFFORT_METADATA[clean.toLowerCase()];
  if (known) {
    return { id: clean, label: known.label, description: known.description };
  }
  return { id: clean, label: clean, description: "由当前驱动声明支持的推理强度档位" };
}

/** 严格依据 `HarnessCapabilities` 权威字段计算三类选择器显隐、动态动作门控与当前有效默认项。 */
export function resolveCapabilityGateState(
  capabilities: HarnessCapabilities | null | undefined,
  currentModel?: string | null | undefined,
  currentEffort?: string | null | undefined,
  currentPermissionModeId?: string | null | undefined,
): CapabilityGateState {
  if (!capabilities) {
    return {
      showModelSelector: false,
      showEffortSelector: false,
      showPermissionSelector: false,
      supportsSteer: false,
      supportsFork: false,
      effectiveModel: null,
      effectiveEffort: null,
      effectivePermissionMode: null,
    };
  }

  const models = capabilities.models;
  const modelTrimmed = currentModel?.trim() || "";
  const showModelSelector = models.length > 0 || modelTrimmed.length > 0;
  let effectiveModel: string | null = null;
  if (modelTrimmed) {
    // 严格保留服务端或用户观测到的真实模型名，即使其不在静态枚举列表内也不回退掩盖
    effectiveModel = modelTrimmed;
  } else if (models.length > 0) {
    if (capabilities.defaultModel && models.includes(capabilities.defaultModel)) {
      effectiveModel = capabilities.defaultModel;
    } else {
      effectiveModel = models[0] ?? null;
    }
  } else {
    effectiveModel = capabilities.defaultModel ?? null;
  }

  const efforts = capabilities.supportedEfforts;
  const showEffortSelector = capabilities.supportsEffort && efforts.length > 0;
  let effectiveEffort: string | null = null;
  if (showEffortSelector) {
    const effortTrimmed = currentEffort?.trim() || "";
    if (effortTrimmed && efforts.includes(effortTrimmed)) {
      effectiveEffort = effortTrimmed;
    }
  }

  const permModes = capabilities.permissionModes;
  const showPermissionSelector = permModes.length > 0;
  let effectivePermissionMode: HarnessPermissionModeWire | null = null;
  if (showPermissionSelector) {
    const permTrimmed = currentPermissionModeId?.trim() || "";
    effectivePermissionMode =
      permModes.find((m) => m.id === permTrimmed) ??
      permModes.find((m) => m.id === capabilities.defaultPermissionMode) ??
      permModes[0] ??
      null;
  }

  return {
    showModelSelector,
    showEffortSelector,
    showPermissionSelector,
    supportsSteer: Boolean(capabilities.supportsSteer),
    supportsFork: Boolean(capabilities.supportsFork),
    effectiveModel,
    effectiveEffort,
    effectivePermissionMode,
  };
}

/** 从当前会话主时间线逆序查找最新的 `PlanChecklistPayload`。 */
export function extractLatestPlanChecklist(
  timeline: SessionTimelineState | null | undefined,
): PlanChecklistPayload | null {
  if (!timeline) {
    return null;
  }
  for (let i = timeline.mainItems.length - 1; i >= 0; i -= 1) {
    const item = timeline.mainItems[i];
    if (item?.planChecklist && item.planChecklist.items.length > 0) {
      return item.planChecklist;
    }
  }
  return null;
}

/** 计算输入坞上方 `PlanChecklist` 进度条摘要与全部完成且回合结束时的自动隐藏标志。 */
export function computePlanBarSummary(
  checklist: PlanChecklistPayload | null | undefined,
  isActiveTurn: boolean,
): PlanBarSummary {
  const items = checklist?.items ?? [];
  const total = items.length;
  if (total === 0) {
    return {
      total: 0,
      completed: 0,
      percent: 0,
      currentItem: null,
      allCompleted: false,
      shouldHide: true,
    };
  }
  let completed = 0;
  let inProgressItem: PlanChecklistItem | null = null;
  for (const item of items) {
    if (item.status === "completed") {
      completed += 1;
    } else if (item.status === "in_progress" && !inProgressItem) {
      inProgressItem = item;
    }
  }
  const allCompleted = completed === total;
  const percent = Math.round((completed / total) * 100);
  const currentItem = inProgressItem ?? items[items.length - 1] ?? null;
  const shouldHide = allCompleted && !isActiveTurn;

  return {
    total,
    completed,
    percent,
    currentItem,
    allCompleted,
    shouldHide,
  };
}

/** 任务清单栏收敛标题与可选副标题。 */
export interface PlanBarHeading {
  readonly title: string;
  readonly subtitle: string | null;
}

const DEFAULT_PLAN_BAR_TITLES = new Set([
  "任务清单",
  "本轮任务清单",
  "本轮任务规划清单",
]);

/**
 * 精简输入坞任务清单栏默认标题：
 * - 默认主标题统一收敛为 `"任务清单"`；
 * - 若载荷携带非默认业务标题，则作为紧凑副标题展示；默认占位标题不重复透出。
 */
export function resolvePlanBarHeading(
  rawTitle: string | null | undefined,
): PlanBarHeading {
  const trimmed = rawTitle?.trim() ?? "";
  if (!trimmed || DEFAULT_PLAN_BAR_TITLES.has(trimmed)) {
    return { title: "任务清单", subtitle: null };
  }
  return { title: "任务清单", subtitle: trimmed };
}

/** 判定候选工作区文件是否为二进制文件（优先读取显式 `isBinary`，否则按扩展名兜底）。 */
export function isBinaryWorkspaceFile(file: WorkspaceFileCandidate): boolean {
  if (file.isBinary === true) {
    return true;
  }
  const normalized = file.path.replace(/\\/g, "/");
  const baseName = normalized.split("/").pop() ?? normalized;
  const dotIdx = baseName.lastIndexOf(".");
  if (dotIdx <= 0 || dotIdx === baseName.length - 1) {
    return false;
  }
  const ext = baseName.slice(dotIdx + 1).toLowerCase();
  return BINARY_EXTENSION_SET.has(ext);
}

/** 过滤可用于 `@` 引用浮层的候选工作区文件（强剔除二进制与 `deleted` 已删文件）。 */
export function filterEligibleAtFiles(
  files: readonly WorkspaceFileCandidate[],
  query = "",
): WorkspaceFileCandidate[] {
  const cleanQuery = query.trim().toLowerCase();
  const eligible: WorkspaceFileCandidate[] = [];

  for (const file of files) {
    if (isBinaryWorkspaceFile(file) || file.changeKind === "deleted") {
      continue;
    }
    if (!cleanQuery) {
      eligible.push(file);
      continue;
    }
    const pathLower = file.path.toLowerCase();
    const nameLower = (file.path.replace(/\\/g, "/").split("/").pop() ?? file.path).toLowerCase();
    if (pathLower.includes(cleanQuery) || nameLower.includes(cleanQuery)) {
      eligible.push(file);
    }
  }
  return eligible;
}

/** 从输入框内容与光标位置检测当前是否处于 `@query` 触发态。 */
export function detectAtMentionTrigger(
  text: string,
  cursorPos: number,
): { readonly startPos: number; readonly query: string } | null {
  const clampedCursor = Math.max(0, Math.min(cursorPos, text.length));
  const beforeCursor = text.slice(0, clampedCursor);
  const match = beforeCursor.match(/(?:^|\s)@([^\s@]*)$/);
  if (!match) {
    return null;
  }
  const startPos = beforeCursor.lastIndexOf("@");
  if (startPos < 0) {
    return null;
  }
  return {
    startPos,
    query: match[1] ?? "",
  };
}

/** 选中 `@` 候选文件后剥离输入框内 `@query` 并保持自然空格分隔与光标定位。 */
export function stripAtQueryOnSelect(
  text: string,
  startPos: number,
  cursorPos: number,
): { readonly nextText: string; readonly nextCursorPos: number } {
  const safeStart = Math.max(0, Math.min(startPos, text.length));
  const safeCursor = Math.max(safeStart, Math.min(cursorPos, text.length));
  const rawBefore = text.slice(0, safeStart);
  const rawAfter = text.slice(safeCursor);

  let merged = rawBefore + rawAfter;
  let nextCursorPos = rawBefore.length;

  // 若前后恰产生连续空白则合并为一个空格，并修正新光标位置
  if (/\s$/.test(rawBefore) && /^\s/.test(rawAfter)) {
    merged = rawBefore + rawAfter.replace(/^\s+/, "");
  } else if (!rawBefore && /^\s/.test(rawAfter)) {
    merged = rawAfter.replace(/^\s+/, "");
    nextCursorPos = 0;
  }

  return {
    nextText: merged,
    nextCursorPos: Math.min(nextCursorPos, merged.length),
  };
}

/** 解析并规范化 `path[:Lstart[-Lend]]` 引用串；拒绝包含 `..` 路径穿越或绝对前缀的非法路径。 */
export function parseWorkspaceRefSpec(rawSpec: string): {
  readonly path: string;
  readonly lineRange: string | null;
  readonly canonical: string;
} | null {
  const trimmed = rawSpec.trim();
  if (!trimmed) {
    return null;
  }
  const lineMatch = trimmed.match(/^(.*?)(?::L?(\d+)(?:-L?(\d+))?)?$/);
  if (!lineMatch) {
    return null;
  }
  const rawPath = (lineMatch[1] ?? "").replace(/\\/g, "/").replace(/^\.\//, "");
  if (!rawPath || rawPath.startsWith("/") || /^[A-Za-z]:/.test(rawPath)) {
    return null;
  }
  const segments = rawPath.split("/");
  if (segments.some((seg) => seg === "" || seg === "." || seg === "..")) {
    return null;
  }
  const startLine = lineMatch[2];
  const endLine = lineMatch[3];
  const lineRange = startLine
    ? endLine
      ? `:L${startLine}-L${endLine}`
      : `:L${startLine}`
    : null;
  return {
    path: rawPath,
    lineRange,
    canonical: lineRange ? `${rawPath}${lineRange}` : rawPath,
  };
}

/** 仅用于紧凑芯片展示的中间路径截断（完整路径仍保存在芯片模型与 tooltip 中）。 */
export function middleTruncateWorkspacePath(rawRef: string, maxLen = 34): string {
  const parsed = parseWorkspaceRefSpec(rawRef);
  const basePath = parsed ? parsed.path : rawRef;
  const suffix = parsed?.lineRange ?? "";
  if (basePath.length <= maxLen) {
    return `${basePath}${suffix}`;
  }
  const keepHead = Math.max(8, Math.floor((maxLen - 3) * 0.42));
  const keepTail = Math.max(10, maxLen - 3 - keepHead);
  return `${basePath.slice(0, keepHead)}...${basePath.slice(basePath.length - keepTail)}${suffix}`;
}

/**
 * 提交前解析手打 `@path[:Lstart[-Lend]]` 引用：
 * - 先精确匹配候选文件完整相对路径；
 * - 若为裸文件名（不含 `/`），仅当全局无重名唯一命中时补全完整相对路径；
 * - Monorepo 存在多个同名文件时拒绝猜测并保留原文，避免误吞用户输入或归属错包。
 */
export function extractInlineHandTypedRefs(
  rawText: string,
  eligibleFiles: readonly WorkspaceFileCandidate[],
): {
  readonly cleanedText: string;
  readonly extractedChips: WorkspaceMentionChip[];
} {
  const preservedText = rawText.trim().length === 0 ? "" : rawText;
  if (!rawText.includes("@") || eligibleFiles.length === 0) {
    return {
      cleanedText: preservedText,
      extractedChips: [],
    };
  }

  const normalizedFiles = eligibleFiles.map((file) => {
    const normPath = file.path.replace(/\\/g, "/").replace(/^\.\//, "");
    const fileName = normPath.split("/").pop() ?? normPath;
    return { file, normPath, fileName };
  });

  const extractedChips: WorkspaceMentionChip[] = [];
  const seenPaths = new Set<string>();
  const pattern = /(^|\s)@([A-Za-z0-9_./\\-]+(?::L?\d+(?:-L?\d+)?)?)(?=\s|$)/g;
  let match: RegExpExecArray | null = pattern.exec(rawText);
  while (match !== null) {
    const spec = match[2] ?? "";
    const parsed = parseWorkspaceRefSpec(spec);
    if (parsed) {
      let matched = normalizedFiles.find((entry) => entry.normPath === parsed.path);
      if (!matched && !parsed.path.includes("/")) {
        const byName = normalizedFiles.filter((entry) => entry.fileName === parsed.path);
        if (byName.length === 1) {
          matched = byName[0];
        }
      }

      if (matched) {
        const fullRef = parsed.lineRange
          ? `${matched.normPath}${parsed.lineRange}`
          : matched.normPath;
        if (!seenPaths.has(fullRef)) {
          seenPaths.add(fullRef);
          extractedChips.push({
            path: fullRef,
            label: matched.fileName,
            changeKind: matched.file.changeKind ?? null,
          });
        }
      }
    }
    match = pattern.exec(rawText);
  }

  // 完整保留原文多行换行、代码缩进与句中 `@path` 原始语序，不做静默改写或折叠空白
  return {
    cleanedText: preservedText,
    extractedChips,
  };
}

/** 按规范化 `path` 去重合并 `@` 引用芯片并保持先后顺序。 */
export function mergeMentionChips(
  existing: readonly WorkspaceMentionChip[],
  added: readonly WorkspaceMentionChip[],
): WorkspaceMentionChip[] {
  const seen = new Set<string>();
  const result: WorkspaceMentionChip[] = [];
  for (const item of [...existing, ...added]) {
    if (!seen.has(item.path)) {
      seen.add(item.path);
      result.push({ ...item });
    }
  }
  return result;
}

/** 判定当前草稿（文本、工作区 `@` 引用或待发附件）是否具备有效发送载荷。 */
export function hasComposerPayload(
  text: string,
  mentions: readonly WorkspaceMentionChip[],
  attachments: readonly PendingAttachmentChip[],
): boolean {
  return text.trim().length > 0 || mentions.length > 0 || attachments.length > 0;
}

/**
 * 构造发往 `session_prompt` / `session_steer` / `external_session_prompt` 的出站正文与附件 ID 列表。
 *
 * - 将结构化 `@` 芯片序列化为完整相对路径与行号引用前置行，保证纯芯片无正文可发送；
 * - 常规会话与实时插话在纯附件无正文时不静默编造正文；仅当 `requireNonEmptyText: true`
 *   （外部会话接管协议约束有附件时 `text` 须非空）时生成最小附件说明。
 */
export function buildOutboundPromptPayload(args: {
  readonly cleanedText: string;
  readonly mentions: readonly WorkspaceMentionChip[];
  readonly attachments: readonly PendingAttachmentChip[];
  readonly requireNonEmptyText?: boolean | undefined;
}): { readonly text: string; readonly attachmentBlobIds: string[] } {
  const body = args.cleanedText.trim().length > 0 ? args.cleanedText : "";
  const attachmentBlobIds = args.attachments.map((att) => att.blobId);
  const refsLine =
    args.mentions.length > 0
      ? `[引用工作区文件: ${args.mentions.map((m) => `@${m.path}`).join(", ")}]`
      : "";

  if (refsLine && body) {
    return { text: `${refsLine}\n\n${body}`, attachmentBlobIds };
  }
  if (refsLine) {
    return { text: refsLine, attachmentBlobIds };
  }
  if (body) {
    return { text: body, attachmentBlobIds };
  }
  if (args.attachments.length > 0 && args.requireNonEmptyText === true) {
    const names = args.attachments.map((att) => att.name).join("、");
    return {
      text: `已附加 ${args.attachments.length} 个附件：${names}`,
      attachmentBlobIds,
    };
  }
  return { text: "", attachmentBlobIds };
}

const COMPOSER_DOCUMENT_ACCEPT = ".pdf,.log,.txt,.json,.csv,.md";
const IMAGE_FILE_EXTENSIONS = new Set([
  ".png",
  ".jpg",
  ".jpeg",
  ".gif",
  ".webp",
  ".bmp",
  ".svg",
  ".ico",
  ".avif",
  ".heic",
  ".heif",
]);

/** 判断待附带文件是否属于图像类别（按 MIME 前缀或常见图片扩展名识别）。 */
export function isImageAttachmentFile(file: {
  readonly name?: string | null | undefined;
  readonly type?: string | null | undefined;
}): boolean {
  const mime = file.type?.trim().toLowerCase() ?? "";
  if (mime.startsWith("image/")) {
    return true;
  }
  const cleanName = file.name?.trim().toLowerCase() ?? "";
  const dotIdx = cleanName.lastIndexOf(".");
  if (dotIdx < 0) {
    return false;
  }
  return IMAGE_FILE_EXTENSIONS.has(cleanName.slice(dotIdx));
}

/** 依据 `supportsImageAttachments` 动态生成 `<input type="file" accept>` 白名单。 */
export function composerFileAccept(supportsImageAttachments: boolean): string {
  return supportsImageAttachments
    ? `image/*,${COMPOSER_DOCUMENT_ACCEPT}`
    : COMPOSER_DOCUMENT_ACCEPT;
}

/** 校验待上传文件是否符合驱动图片能力约束、非空及 `16 MiB` 单文件硬上限约束。 */
export function validateAttachmentFile(
  file: { readonly name: string; readonly size: number; readonly type?: string | null | undefined },
  maxBytes: number = MAX_EPHEMERAL_BLOB_BYTES,
  capabilities?: Pick<HarnessCapabilities, "supportsImageAttachments"> | null | undefined,
): { readonly ok: true } | { readonly ok: false; readonly message: string } {
  const cleanName = file.name.trim() || "未命名文件";
  if (
    capabilities !== undefined &&
    capabilities !== null &&
    !capabilities.supportsImageAttachments &&
    isImageAttachmentFile(file)
  ) {
    return {
      ok: false,
      message: `当前驱动不支持图片附件（已拦截 ${cleanName}），请改用 .txt / .md / .pdf 等文档附件`,
    };
  }
  if (!Number.isFinite(file.size) || file.size <= 0) {
    return {
      ok: false,
      message: `附件 ${cleanName} 为空文件（0 字节），无法上传`,
    };
  }
  if (file.size > maxBytes) {
    return {
      ok: false,
      message: `附件 ${cleanName} 体积超过 16 MiB 单文件上限（当前 ${formatByteSize(file.size)}）`,
    };
  }
  return { ok: true };
}

/** 将字节数格式化为紧凑可读体积文本。 */
export function formatByteSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return "0 B";
  }
  if (bytes < 1024) {
    return `${bytes} B`;
  }
  const kb = bytes / 1024;
  if (kb < 1024) {
    return `${Math.max(1, Math.round(kb))} KB`;
  }
  const mb = kb / 1024;
  return `${mb.toFixed(mb >= 10 ? 1 : 2)} MiB`;
}

/** 统一计算输入坞是否处于只读/离线/归档编辑锁定态及首要锁定原因（优先级：archived > offline > readonly）。 */
export function resolveComposerLockState(input: {
  readonly archived: boolean;
  readonly nodeConnected: boolean;
  readonly canWrite: boolean;
}): ComposerLockState {
  if (input.archived) {
    return { isLocked: true, reason: "archived" };
  }
  if (!input.nodeConnected) {
    return { isLocked: true, reason: "offline" };
  }
  if (!input.canWrite) {
    return { isLocked: true, reason: "readonly" };
  }
  return { isLocked: false, reason: null };
}

/**
 * 裁决顶部全局断连横幅是否展示：
 * 当激活会话对应的输入坞已内嵌展示同一节点的离线重连条时，收敛顶部同节点重复横幅；
 * 仅在无选中会话/空画布或后台非激活本机宿主断开时保留顶部兜底横幅。
 */
export function resolveTopDisconnectBannerState(input: {
  readonly localNodeId: string | null;
  readonly localConnected: boolean;
  readonly localDisconnectReason: string | null;
  readonly activeNodeId: string | null;
  readonly activeNodeKind: "local" | "remote" | null;
  readonly activeNodeStatus: string | null;
  readonly composerOfflineBannerNodeId: string | null;
}): TopDisconnectBannerState {
  const showLocalHostDisconnectBanner =
    input.localNodeId !== null &&
    !input.localConnected &&
    input.localDisconnectReason !== null &&
    input.composerOfflineBannerNodeId !== input.localNodeId;

  const showActiveRemoteDisconnectBanner =
    input.activeNodeKind === "remote" &&
    input.activeNodeStatus === "disconnected" &&
    input.activeNodeId !== null &&
    input.composerOfflineBannerNodeId !== input.activeNodeId;

  return {
    showLocalHostDisconnectBanner,
    showActiveRemoteDisconnectBanner,
  };
}

/** 判定当前会话状态与草稿组合对应的右下角动作区模式与权限门控。 */
export function resolveComposerActionState(input: {
  readonly archived: boolean;
  readonly nodeConnected: boolean;
  readonly canWrite: boolean;
  readonly activeTurn: boolean;
  readonly blockedOnUser: boolean;
  readonly isRunning?: boolean | undefined;
  readonly isExternalPreview: boolean;
  readonly hasDraft: boolean;
  readonly supportsSteer: boolean;
}): ComposerActionState {
  const stopLabel: "停止" | "取消本轮" = input.blockedOnUser ? "取消本轮" : "停止";
  const effectiveRunning = input.isRunning ?? (input.activeTurn && !input.blockedOnUser);
  const isBlockedWithoutRunning = input.blockedOnUser && !effectiveRunning;

  if (input.archived) {
    return {
      mode: "archived",
      stopLabel,
      canSteer: false,
      canSubmit: input.nodeConnected && input.canWrite,
    };
  }
  if (!input.nodeConnected || !input.canWrite) {
    return {
      mode: "offline",
      stopLabel,
      canSteer: false,
      canSubmit: false,
    };
  }
  if (input.activeTurn) {
    // 存在待决提问或审批门禁且后台模型未运行时，仅允许「取消本轮」，禁止入队或转向纠偏绕过门禁
    if (isBlockedWithoutRunning) {
      return {
        mode: "active_stop_only",
        stopLabel,
        canSteer: false,
        canSubmit: false,
      };
    }
    if (input.hasDraft) {
      return {
        mode: "active_with_draft",
        stopLabel,
        canSteer: input.supportsSteer,
        canSubmit: true,
      };
    }
    return {
      mode: "active_stop_only",
      stopLabel,
      canSteer: false,
      canSubmit: false,
    };
  }
  if (input.isExternalPreview) {
    return {
      mode: input.hasDraft ? "external_send" : "external_register",
      stopLabel,
      canSteer: false,
      canSubmit: true,
    };
  }
  return {
    mode: "idle_send",
    stopLabel,
    canSteer: false,
    canSubmit: input.hasDraft,
  };
}

/** 解析输入区键盘回车组合键对应的派发语义。 */
export function resolveEnterSubmitMode(args: {
  readonly metaKey: boolean;
  readonly ctrlKey: boolean;
  readonly shiftKey: boolean;
  readonly activeTurn: boolean;
  readonly supportsSteer: boolean;
  readonly isRunning?: boolean | undefined;
  readonly blockedOnUser?: boolean | undefined;
}): "newline" | "steer" | "queue" | "send" | "blocked" {
  if (args.shiftKey) {
    return "newline";
  }
  const blocked = args.blockedOnUser ?? false;
  const effectiveRunning = args.isRunning ?? (args.activeTurn && !blocked);
  if (blocked && !effectiveRunning) {
    return "blocked";
  }
  if ((args.metaKey || args.ctrlKey) && args.activeTurn && args.supportsSteer) {
    return "steer";
  }
  if (args.activeTurn) {
    return "queue";
  }
  return "send";
}

/** 返回工作区文件变更状态对应的简短标签（用于 `@` 浮层辅助展示）。 */
export function formatWorkspaceChangeLabel(kind: WorkspaceFileChangeKind | null | undefined): string {
  switch (kind) {
    case "added":
      return "新增";
    case "modified":
      return "修改";
    case "deleted":
      return "已删除";
    default:
      return "";
  }
}
