/**
 * Rank 3 右侧检视面板与双源/不可变快照数据模型（`src/workbench/inspector/inspector-model.ts`）。
 *
 * 严格遵守：
 * - 通过 `HostPlatformPort.resolveBlobUrl` 与 `SessionTransportPort.sendCommand` 解耦宿主与平台协议差异；
 * - 实时工作区加载对 `content` 与 `baseContent` 各自独立 `!= null` 判空并按需并行拉取 Blob；
 * - 不可变历史轮次快照模型完全独立于实时工作区文件树，不受后续还原或覆写影响。
 */

import { nextRequestId } from "../request-id.js";
import {
  WORKSPACE_READ_FILE_MAX_BYTES,
  collectSessionTreePendingGates,
  type FileDiffEntry,
  type FileDiffPayload,
  type HostPlatformPort,
  type ProjectedTimelineItem,
  type SessionSubagentsListResult,
  type SessionSummary,
  type SessionTimelineState,
  type SessionTransportPort,
  type SubagentIndexEntry,
  type SubagentStatus,
  type SubagentTimelineState,
  type WorkspaceFileChangeKind,
  type WorkspaceFileEntryWire,
} from "@auriga/contract-client";
import {
  computeLineDiff,
  computeSplitDiffPairs,
  normalizeFileChangeKind,
  parseLineRefSpec,
  parseUnifiedDiffToSplitModel,
  toSourceCodeLines,
  type LineDiffRow,
  type NormalizedChangeKind,
  type SourceCodeLine,
  type SplitDiffPair,
} from "../../components/code/diff-engine.js";
import { summarizeSubagentLatestText } from "../../components/timeline/helpers.js";

/** 受控受鉴权 Blob UTF-8 文本加载器接口。 */
export type BlobTextLoader = (
  nodeId: string,
  blobId: string,
  signal?: AbortSignal,
) => Promise<string>;

/** 目录树文件节点。 */
export interface WorkspaceTreeFileNode {
  readonly kind: "file";
  readonly name: string;
  readonly path: string;
  readonly changeKind: NormalizedChangeKind;
  readonly rawChangeKind: WorkspaceFileChangeKind | null;
  readonly additions: number;
  readonly deletions: number;
}

/** 目录树文件夹变更统计汇总。 */
export interface DirectoryChangeAggregate {
  readonly changedCount: number;
  readonly modifiedCount: number;
  readonly addedCount: number;
  readonly deletedCount: number;
  readonly additions: number;
  readonly deletions: number;
}

/** 目录树文件夹节点。 */
export interface WorkspaceTreeDirNode {
  readonly kind: "dir";
  readonly name: string;
  readonly path: string;
  readonly children: readonly WorkspaceTreeNode[];
  readonly stats: DirectoryChangeAggregate;
}

/** 目录树联合节点。 */
export type WorkspaceTreeNode = WorkspaceTreeDirNode | WorkspaceTreeFileNode;

/** 已加载的可供 `SourceCodeView` / `SplitDiffView` 渲染的只读文档模型。 */
export interface LoadedCodeDocument {
  readonly mode: "live" | "snapshot";
  readonly path: string;
  readonly changeKind: NormalizedChangeKind;
  readonly lines: readonly SourceCodeLine[];
  readonly addedLineNumbers: ReadonlySet<number>;
  readonly diffRows: readonly LineDiffRow[];
  readonly splitPairs: readonly SplitDiffPair[];
  readonly additions: number;
  readonly deletions: number;
  readonly isBinary: boolean;
  readonly exceedsSizeLimit: boolean;
  readonly byteLen: number;
  readonly sourceKind: "inline" | "blob" | "guarded" | "snapshot_preview" | "snapshot_blob";
  readonly isFallbackPreview: boolean;
}

/** 不可变历史轮次文件变更快照捆绑结构（与实时工作区完全隔离）。 */
export interface CodeReviewSnapshotBundle {
  readonly turnEventId: string;
  readonly itemId: string;
  readonly files: readonly WorkspaceFileEntryWire[];
  readonly docsByPath: Readonly<Record<string, LoadedCodeDocument>>;
  readonly totalRawBytes: number;
}

/** 右侧子 Agent 检视条目与详情弹窗统一视图模型。 */
export interface InspectorSubagentViewEntry {
  readonly delegationId: string;
  readonly subagentSessionId: string;
  readonly parentSessionId: string;
  readonly title: string;
  readonly status: SubagentStatus;
  readonly driverId: string;
  readonly modelLabel: string;
  readonly summaryText: string;
  readonly toolScopeText: string;
  readonly touchedFiles: readonly string[];
  readonly pendingApprovals: number;
  readonly pendingElicitations: number;
  readonly hasHistory: boolean;
}

function createAbortError(message = "文件加载请求已取消"): Error {
  const err = new Error(message);
  err.name = "AbortError";
  return err;
}

export function isAbortError(err: unknown): boolean {
  return err instanceof Error && err.name === "AbortError";
}

/** 生产路径 `HostPlatformPort` Blob 文本适配器配置。 */
export interface HostBlobTextLoaderOptions {
  readonly fetchImpl?: typeof fetch | undefined;
  readonly maxBytes?: number | undefined;
}

/**
 * 默认宿主平台 Blob 文本加载适配器：
 * 1. 通过 `hostPort.resolveBlobUrl(nodeId, blobId)` 构造三平台兼容 URL；
 * 2. 透传 `AbortSignal` 发起只读拉取；
 * 3. 拦截非 2xx HTTP 状态码与超出安全字节上限的载荷。
 */
export function createHostBlobTextLoader(
  hostPort: HostPlatformPort,
  options?: HostBlobTextLoaderOptions,
): BlobTextLoader {
  const fetchFn = options?.fetchImpl ?? globalThis.fetch;
  const maxBytes = options?.maxBytes ?? WORKSPACE_READ_FILE_MAX_BYTES * 2;

  return async (nodeId, blobId, signal) => {
    if (signal?.aborted) {
      throw createAbortError();
    }
    const url = hostPort.resolveBlobUrl(nodeId, blobId);
    const response = await fetchFn(
      url,
      signal !== undefined ? { signal } : undefined,
    );
    if (!response.ok) {
      throw new Error(`Blob 加载失败 (${response.status} ${response.statusText || "Error"})`);
    }
    const contentLenRaw = response.headers.get("content-length");
    if (contentLenRaw) {
      const parsedLen = Number.parseInt(contentLenRaw, 10);
      if (Number.isFinite(parsedLen) && parsedLen > maxBytes) {
        throw new Error(
          `Blob 载荷体积 (${parsedLen} B) 超出安全读取上限 (${maxBytes} B)`,
        );
      }
    }
    const buf = await response.arrayBuffer();
    if (buf.byteLength > maxBytes) {
      throw new Error(
        `Blob 载荷体积 (${buf.byteLength} B) 超出安全读取上限 (${maxBytes} B)`,
      );
    }
    return new TextDecoder("utf-8", { fatal: false }).decode(buf);
  };
}

/** 将 `WorkspaceFileEntryWire[]` 构建为按目录聚合、排序稳定的目录树。 */
export function buildWorkspaceFileTree(
  entries: readonly WorkspaceFileEntryWire[],
): readonly WorkspaceTreeNode[] {
  interface MutableDir {
    readonly name: string;
    readonly path: string;
    readonly dirs: Map<string, MutableDir>;
    readonly files: WorkspaceTreeFileNode[];
  }

  const root: MutableDir = {
    name: "",
    path: "",
    dirs: new Map(),
    files: [],
  };

  for (const entry of entries) {
    const cleanPath = entry.path.replace(/\\/g, "/").replace(/^\/+/, "");
    const parts = cleanPath.split("/").filter(Boolean);
    if (parts.length === 0) continue;

    let cur = root;
    let prefix = "";
    for (let i = 0; i < parts.length - 1; i += 1) {
      const seg = parts[i]!;
      prefix = prefix ? `${prefix}/${seg}` : seg;
      let nextDir = cur.dirs.get(seg);
      if (!nextDir) {
        nextDir = {
          name: seg,
          path: prefix,
          dirs: new Map(),
          files: [],
        };
        cur.dirs.set(seg, nextDir);
      }
      cur = nextDir;
    }

    const fileName = parts[parts.length - 1] ?? cleanPath;
    cur.files.push({
      kind: "file",
      name: fileName,
      path: cleanPath,
      changeKind: normalizeFileChangeKind(entry.changeKind),
      rawChangeKind: entry.changeKind ?? null,
      additions: entry.additions ?? 0,
      deletions: entry.deletions ?? 0,
    });
  }

  const freezeDir = (dir: MutableDir): readonly WorkspaceTreeNode[] => {
    const dirNodes: WorkspaceTreeDirNode[] = [...dir.dirs.values()]
      .sort((a, b) => a.name.localeCompare(b.name))
      .map((sub) => {
        const children = freezeDir(sub);
        return {
          kind: "dir",
          name: sub.name,
          path: sub.path,
          children,
          stats: aggregateChildrenChanges(children),
        };
      });

    const fileNodes = [...dir.files].sort((a, b) => a.name.localeCompare(b.name));
    return [...dirNodes, ...fileNodes];
  };

  return freezeDir(root);
}

function aggregateChildrenChanges(
  children: readonly WorkspaceTreeNode[],
): DirectoryChangeAggregate {
  let changedCount = 0;
  let modifiedCount = 0;
  let addedCount = 0;
  let deletedCount = 0;
  let additions = 0;
  let deletions = 0;

  for (const child of children) {
    if (child.kind === "dir") {
      changedCount += child.stats.changedCount;
      modifiedCount += child.stats.modifiedCount;
      addedCount += child.stats.addedCount;
      deletedCount += child.stats.deletedCount;
      additions += child.stats.additions;
      deletions += child.stats.deletions;
    } else if (child.changeKind !== null) {
      changedCount += 1;
      if (child.changeKind === "modified") modifiedCount += 1;
      else if (child.changeKind === "added") addedCount += 1;
      else if (child.changeKind === "deleted") deletedCount += 1;
      additions += child.additions;
      deletions += child.deletions;
    }
  }

  return {
    changedCount,
    modifiedCount,
    addedCount,
    deletedCount,
    additions,
    deletions,
  };
}

/** 按「仅看会话变更」与路径关键字递归过滤目录树，同时剪除空目录。 */
export function filterWorkspaceFileTree(
  nodes: readonly WorkspaceTreeNode[],
  options: {
    readonly changedOnly: boolean;
    readonly query: string;
  },
): readonly WorkspaceTreeNode[] {
  const q = options.query.trim().toLowerCase();
  const walk = (list: readonly WorkspaceTreeNode[]): WorkspaceTreeNode[] => {
    const out: WorkspaceTreeNode[] = [];
    for (const node of list) {
      if (node.kind === "dir") {
        const filteredChildren = walk(node.children);
        if (filteredChildren.length === 0) continue;
        out.push({
          ...node,
          children: filteredChildren,
          stats: aggregateChildrenChanges(filteredChildren),
        });
      } else {
        if (options.changedOnly && node.changeKind === null) continue;
        if (
          q &&
          !node.path.toLowerCase().includes(q) &&
          !node.name.toLowerCase().includes(q)
        ) {
          continue;
        }
        out.push(node);
      }
    }
    return out;
  };
  return walk(nodes);
}

/** 扁平化目录树为深度优先有序文件列表（用于 `[` / `]` 文件导航）。 */
export function flattenWorkspaceTreeFiles(
  nodes: readonly WorkspaceTreeNode[],
): readonly WorkspaceTreeFileNode[] {
  const out: WorkspaceTreeFileNode[] = [];
  const walk = (list: readonly WorkspaceTreeNode[]) => {
    for (const node of list) {
      if (node.kind === "dir") {
        walk(node.children);
      } else {
        out.push(node);
      }
    }
  };
  walk(nodes);
  return out;
}

/** 构造实时工作区只读文件文档模型（提取内联文本后调用 Diff 引擎）。 */
export function buildLiveCodeDocument(options: {
  readonly path: string;
  readonly changeKind: NormalizedChangeKind;
  readonly currentText: string;
  readonly baseText: string | null;
  readonly isBinary: boolean;
  readonly exceedsSizeLimit: boolean;
  readonly byteLen: number;
  readonly sourceKind: LoadedCodeDocument["sourceKind"];
}): LoadedCodeDocument {
  if (options.isBinary || options.exceedsSizeLimit) {
    return {
      mode: "live",
      path: options.path,
      changeKind: options.changeKind,
      lines: [],
      addedLineNumbers: new Set<number>(),
      diffRows: [],
      splitPairs: [],
      additions: 0,
      deletions: 0,
      isBinary: options.isBinary,
      exceedsSizeLimit: options.exceedsSizeLimit,
      byteLen: options.byteLen,
      sourceKind: "guarded",
      isFallbackPreview: false,
    };
  }

  const lines =
    options.changeKind === "deleted" ? [] : toSourceCodeLines(options.currentText);
  const effectiveChangeKind: NormalizedChangeKind =
    options.changeKind ??
    (options.baseText !== null && options.baseText !== options.currentText
      ? "modified"
      : null);

  let diffRows: readonly LineDiffRow[] = [];
  let splitPairs: readonly SplitDiffPair[] = [];
  const addedLineNumbers = new Set<number>();
  let additions = 0;
  let deletions = 0;

  if (effectiveChangeKind === "added") {
    diffRows = computeLineDiff("", options.currentText, "added");
    splitPairs = computeSplitDiffPairs(diffRows);
    for (const row of diffRows) {
      if (row.type === "add" && row.newLineNumber !== null) {
        addedLineNumbers.add(row.newLineNumber);
        additions += 1;
      }
    }
  } else if (effectiveChangeKind === "deleted") {
    const baseStr = options.baseText ?? "";
    diffRows = computeLineDiff(baseStr, "", "deleted");
    splitPairs = computeSplitDiffPairs(diffRows);
    deletions = diffRows.filter((r) => r.type === "del").length;
  } else if (options.baseText !== null && effectiveChangeKind === "modified") {
    diffRows = computeLineDiff(options.baseText, options.currentText, "modified");
    splitPairs = computeSplitDiffPairs(diffRows);
    for (const row of diffRows) {
      if (row.type === "add" && row.newLineNumber !== null) {
        addedLineNumbers.add(row.newLineNumber);
        additions += 1;
      } else if (row.type === "del") {
        deletions += 1;
      }
    }
  }

  return {
    mode: "live",
    path: options.path,
    changeKind: effectiveChangeKind,
    lines,
    addedLineNumbers,
    diffRows,
    splitPairs,
    additions,
    deletions,
    isBinary: false,
    exceedsSizeLimit: false,
    byteLen: options.byteLen,
    sourceKind: options.sourceKind,
    isFallbackPreview: false,
  };
}

/**
 * 实时工作区透明双源加载：
 * - 先经 `workspace_read_file` 获取内联文本或只读 Blob 指针；
 * - 若判定二进制或超出 512 KiB 硬上限，立即短路返回拦截态；
 * - `content` 与 `baseContent` 各自独立 `!= null` 判空并按需并行通过 `loadBlobText` 拉取，透传 `AbortSignal`。
 */
export async function loadLiveWorkspaceFile(options: {
  readonly transport: Pick<SessionTransportPort, "sendCommand">;
  readonly nodeId: string;
  readonly sessionId: string;
  readonly path: string;
  readonly changeKindHint?: NormalizedChangeKind | undefined;
  readonly includeBase?: boolean | undefined;
  readonly loadBlobText: BlobTextLoader;
  readonly signal?: AbortSignal | undefined;
}): Promise<LoadedCodeDocument> {
  if (options.signal?.aborted) {
    throw createAbortError();
  }
  const includeBase = options.includeBase ?? true;
  const reqId = nextRequestId();
  const result = await options.transport.sendCommand(
    reqId,
    "workspace_read_file",
    {
      sessionId: options.sessionId,
      path: options.path,
      includeBase,
    },
  );

  if (options.signal?.aborted) {
    throw createAbortError();
  }

  if (result.isBinary || result.exceedsSizeLimit) {
    return buildLiveCodeDocument({
      path: result.path,
      changeKind: options.changeKindHint ?? null,
      currentText: "",
      baseText: null,
      isBinary: result.isBinary,
      exceedsSizeLimit: result.exceedsSizeLimit,
      byteLen: result.byteLen,
      sourceKind: "guarded",
    });
  }

  let usedBlob = false;
  const contentPromise: Promise<string | null> =
    result.content != null
      ? Promise.resolve(result.content)
      : result.contentBlobId
        ? (() => {
            usedBlob = true;
            return options.loadBlobText(
              options.nodeId,
              result.contentBlobId,
              options.signal,
            );
          })()
        : Promise.resolve(null);

  const basePromise: Promise<string | null> = !includeBase
    ? Promise.resolve(null)
    : result.baseContent != null
      ? Promise.resolve(result.baseContent)
      : result.baseContentBlobId
        ? (() => {
            usedBlob = true;
            return options.loadBlobText(
              options.nodeId,
              result.baseContentBlobId,
              options.signal,
            );
          })()
        : Promise.resolve(null);

  const [resolvedContent, resolvedBase] = await Promise.all([
    contentPromise,
    basePromise,
  ]);

  if (options.signal?.aborted) {
    throw createAbortError();
  }

  const inferredKind: NormalizedChangeKind =
    options.changeKindHint ??
    (resolvedContent === "" && resolvedBase != null && resolvedBase.length > 0
      ? "deleted"
      : resolvedContent != null && resolvedBase === null && includeBase
        ? "added"
        : resolvedBase != null &&
            resolvedContent != null &&
            resolvedBase !== resolvedContent
          ? "modified"
          : null);

  return buildLiveCodeDocument({
    path: result.path,
    changeKind: inferredKind,
    currentText: resolvedContent ?? "",
    baseText: resolvedBase,
    isBinary: false,
    exceedsSizeLimit: false,
    byteLen: result.byteLen,
    sourceKind: usedBlob ? "blob" : "inline",
  });
}

function mapNormalizedKindToWireKind(
  kind: NormalizedChangeKind,
): WorkspaceFileChangeKind | null {
  switch (kind) {
    case "added":
      return "added";
    case "deleted":
      return "deleted";
    case "modified":
      return "modified";
    case null:
    default:
      return null;
  }
}

/**
 * 加载不可变历史轮次 `FileDiffPayload` 快照（支持内联 `preview` 与 `truncated && diffBlobId` 旁路）：
 * 生成独立不可变 `CodeReviewSnapshotBundle`，绝不查询或修改当前实时工作区树。
 */
export async function loadSnapshotFileDiff(options: {
  readonly turnEventId: string;
  readonly payload: FileDiffPayload;
  readonly nodeId: string;
  readonly loadBlobText?: BlobTextLoader | undefined;
  readonly signal?: AbortSignal | undefined;
}): Promise<CodeReviewSnapshotBundle> {
  if (options.signal?.aborted) {
    throw createAbortError();
  }

  const entries: readonly FileDiffEntry[] = options.payload.files;
  const loadedEntries = await Promise.all(
    entries.map(async (entry) => {
      const normalizedKind = normalizeFileChangeKind(entry.kind);
      let rawDiff = entry.preview;
      let usedBlob = false;
      if (entry.truncated && entry.diffBlobId && options.loadBlobText) {
        rawDiff = await options.loadBlobText(
          options.nodeId,
          entry.diffBlobId,
          options.signal,
        );
        usedBlob = true;
      }
      if (options.signal?.aborted) {
        throw createAbortError();
      }
      const parsed = parseUnifiedDiffToSplitModel(rawDiff, normalizedKind);
      const addedSet = new Set<number>();
      for (const row of parsed.diffRows) {
        if (row.type === "add" && row.newLineNumber !== null) {
          addedSet.add(row.newLineNumber);
        }
      }

      const displayPath = entry.path || "(turn-diff)";
      const doc: LoadedCodeDocument = {
        mode: "snapshot",
        path: displayPath,
        changeKind: normalizedKind,
        lines: parsed.newLines,
        addedLineNumbers: addedSet,
        diffRows: parsed.diffRows,
        splitPairs: parsed.splitPairs,
        additions: parsed.additions,
        deletions: parsed.deletions,
        isBinary: false,
        exceedsSizeLimit: false,
        byteLen: entry.byteLen,
        sourceKind: usedBlob ? "snapshot_blob" : "snapshot_preview",
        isFallbackPreview: parsed.isFallbackPreview,
      };
      const fileWire: WorkspaceFileEntryWire = {
        path: displayPath,
        changeKind: mapNormalizedKindToWireKind(normalizedKind),
        additions: parsed.additions,
        deletions: parsed.deletions,
      };
      return { fileWire, doc };
    }),
  );

  const files: WorkspaceFileEntryWire[] = [];
  const docsByPath: Record<string, LoadedCodeDocument> = {};
  for (const item of loadedEntries) {
    files.push(item.fileWire);
    docsByPath[item.fileWire.path] = item.doc;
  }

  return {
    turnEventId: options.turnEventId,
    itemId: options.payload.itemId,
    files,
    docsByPath,
    totalRawBytes: options.payload.totalRawBytes,
  };
}

function extractTouchedFilesFromSubagentItems(
  items: readonly ProjectedTimelineItem[],
): readonly string[] {
  const seen = new Set<string>();
  for (const item of items) {
    if (item.fileDiff) {
      for (const f of item.fileDiff.files) {
        if (f.path.trim()) seen.add(f.path.trim());
      }
    }
  }
  return [...seen];
}

function extractToolScopeFromItems(
  items: readonly ProjectedTimelineItem[],
): string {
  const toolNames = new Set<string>();
  for (const item of items) {
    if (item.kind === "tool_call") {
      const m = /^\[([^\]]+)\]/.exec(item.text.trim());
      if (m?.[1]) {
        toolNames.add(m[1].trim());
      }
    }
  }
  return toolNames.size > 0
    ? [...toolNames].slice(0, 5).join(" · ")
    : "只读上下文 · 随根会话作用域";
}

/** 聚合会话内子 Agent 委派列表与关联门禁/文件清单（供右侧栏与子 Agent 弹窗共用）。 */
export function deriveSubagentInspectorEntries(
  timeline: SessionTimelineState | null | undefined,
  session: SessionSummary | null | undefined,
  extraSubagents?: readonly SubagentIndexEntry[] | undefined,
): readonly InspectorSubagentViewEntry[] {
  if (!timeline) return [];

  const mergedById = new Map<string, SubagentIndexEntry>();
  for (const entry of timeline.subagentIndex) {
    mergedById.set(entry.subagentSessionId, entry);
  }
  if (extraSubagents) {
    for (const entry of extraSubagents) {
      mergedById.set(entry.subagentSessionId, entry);
    }
  }

  // 若仅有 subagentTimelines 或 mainItems 里的委派卡片也做兜底补齐（覆盖嵌套孙代理）。
  const registerFallbackDelegation = (
    parentId: string,
    item: ProjectedTimelineItem,
  ) => {
    if (item.kind === "subagent_delegation" && item.delegation) {
      const d = item.delegation;
      if (!mergedById.has(d.subagentSessionId)) {
        mergedById.set(d.subagentSessionId, {
          delegationId: d.delegationId,
          subagentSessionId: d.subagentSessionId,
          parentSessionId: d.parentSessionId || parentId,
          parentAnchorSeq: item.anchorSeq,
          parentTurnIndex: item.turnIndex,
          parentToolCallId: d.parentToolCallId ?? null,
          title: d.title,
          status: d.status,
          hasHistory: true,
        });
      }
    }
  };

  for (const item of timeline.mainItems) {
    registerFallbackDelegation(timeline.sessionId, item);
  }
  for (const [subId, subState] of Object.entries(timeline.subagentTimelines)) {
    for (const item of subState.items) {
      registerFallbackDelegation(subId, item);
    }
  }

  const gates = collectSessionTreePendingGates(timeline);
  const driverId = session?.harnessId ?? "";
  const modelLabel = session?.model?.trim() || "auto";

  return [...mergedById.values()]
    .sort((a, b) => a.parentAnchorSeq - b.parentAnchorSeq)
    .map((entry) => {
      const subState: SubagentTimelineState | undefined =
        timeline.subagentTimelines[entry.subagentSessionId];
      const items = subState?.items ?? [];
      return {
        delegationId: entry.delegationId,
        subagentSessionId: entry.subagentSessionId,
        parentSessionId: entry.parentSessionId,
        title: entry.title,
        status: entry.status,
        driverId,
        modelLabel,
        summaryText: summarizeSubagentLatestText(items, entry.title),
        toolScopeText: extractToolScopeFromItems(items),
        touchedFiles: extractTouchedFilesFromSubagentItems(items),
        pendingApprovals:
          gates.pendingApprovalCountBySubagent[entry.subagentSessionId] ?? 0,
        pendingElicitations:
          gates.pendingElicitationCountBySubagent[entry.subagentSessionId] ?? 0,
        hasHistory: entry.hasHistory || items.length > 0,
      };
    });
}

/** 供测试与模型层共享 `SessionSubagentsListResult` 归并辅助的类型引用。 */
export type SubagentListSnapshot = SessionSubagentsListResult;

/** 将代码审阅弹窗追问文本与主输入坞现有草稿正文以换行拼接合并（空白提问保持原草稿）。 */
export function mergeAskDraftText(existingText: string, question: string): string {
  const note = question.trim();
  if (!note) {
    return existingText;
  }
  const prev = existingText.trimEnd();
  return prev.length > 0 ? `${prev}\n${note}` : note;
}

const FALLBACK_FILE_REF_RE = /^(?:@)?(.+?)(?::L(\d+)(?:-L?(\d+))?)?$/i;

/** 解析文件引用芯片文本（支持 `@path:Lstart-Lend` / `path:Lstart` / 大小写宽容回退），返回纯净路径与可选正整数行区间。 */
export function resolveFileRefTarget(rawRefOrPath: string): {
  readonly path: string;
  readonly selection: { readonly start: number; readonly end: number } | null;
} {
  const parsed = parseLineRefSpec(rawRefOrPath);
  if (parsed) {
    return {
      path: parsed.path,
      selection:
        parsed.start !== null && parsed.end !== null
          ? { start: parsed.start, end: parsed.end }
          : null,
    };
  }
  const trimmed = rawRefOrPath.trim();
  const match = FALLBACK_FILE_REF_RE.exec(trimmed);
  if (!match) {
    return { path: trimmed.replace(/^@/, ""), selection: null };
  }
  const path = (match[1] ?? "").trim();
  if (!match[2]) {
    return { path, selection: null };
  }
  const a = Number.parseInt(match[2], 10);
  const b = match[3] ? Number.parseInt(match[3], 10) : a;
  if (!Number.isInteger(a) || !Number.isInteger(b) || a < 1 || b < 1) {
    return { path, selection: null };
  }
  return {
    path,
    selection: {
      start: Math.min(a, b),
      end: Math.max(a, b),
    },
  };
}
