import {
  FORBIDDEN_HTML_SINKS,
  FORBIDDEN_NATIVE_SELECT,
  findViolations,
} from "../support/source-scan.mjs";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, test } from "vitest";
import type {
  ExternalNativeSessionSummary,
  HarnessCapabilities,
  HarnessRuntimeConfigItem,
  SessionSummary,
  TimelineGenerationToken,
} from "@auriga/contract-client";
import { createWorkbenchStore, type WorkbenchNodeEntry } from "../../apps/desktop-workbench/src/workbench/workbench-store.js";
import {
  SIDEBAR_VIEW_MODE_STORAGE_KEY,
  applyExternalQueryError,
  applyExternalQuerySuccess,
  buildSidebarPriorityModel,
  buildSidebarTreeModel,
  canBrowseDirectoryExternalSessions,
  clampContextMenuPosition,
  createClosedDirectoryExternalState,
  disambiguateDirectoryNames,
  extractPathBasename,
  filterUnadoptedExternalSessions,
  loadPersistedSidebarViewMode,
  mergeExternalSessionPage,
  middleTruncatePath,
  resolveDirectoryExternalDisabledReason,
  resolveSidebarFooterAlert,
  savePersistedSidebarViewMode,
  shouldRenderSidebarNodeGroup,
  splitPathSegments,
} from "../../apps/desktop-workbench/src/workbench/sidebar/sidebar-model.js";
import * as sessionModalsModel from "../../apps/desktop-workbench/src/workbench/modals/session-modals-model.js";
import {
  buildDefaultForkTitle,
  collectKnownWorkspacesForNode,
  filterWritableNewSessionNodes,
  formatForkWorktreePreviewPath,
  resolveCapabilitiesForNodeHarness,
  resolveConfiguredDefaultPermissionModeForNodeHarness,
  resolveForkExecutionMode,
  resolveInitialSessionModel,
  resolveNodeHarnessOptions,
  resolvePreferredNewSessionNodeId,
  resolveSubmittedSessionModel,
  resolveSubmittedSessionPermissionMode,
  resolveWorkspacePathOnNodeSwitch,
  suggestForkBranchName,
  validateForkBranchName,
} from "../../apps/desktop-workbench/src/workbench/modals/session-modals-model.js";

const GEN = "gen-unit-1" as TimelineGenerationToken;

function makeCaps(supportsFork: boolean): HarnessCapabilities {
  return {
    driverTrack: supportsFork ? "native" : "standard_acp",
    supportsEffort: true,
    supportedEfforts: ["low", "medium", "high"],
    supportsSteer: supportsFork,
    supportsFork,
    supportsRevert: supportsFork,
    supportsReview: supportsFork,
    supportsStructuredDiff: true,
    supportsUsageTelemetry: true,
    supportsInteractiveApproval: true,
    supportsElicitation: true,
    supportsNativeResume: supportsFork,
    supportsExternalSessions: supportsFork,
    supportsExternalPreview: supportsFork,
    supportsImageAttachments: supportsFork,
    models: [],
    permissionModes: [],
    defaultModel: null,
    defaultPermissionMode: null,
    optionDescriptors: [],
  };
}

function makeSession(overrides: Partial<SessionSummary> & { readonly sessionId: string }): SessionSummary {
  return {
    sessionId: overrides.sessionId,
    workspacePath: overrides.workspacePath ?? "~/projects/Auriga",
    harnessId: overrides.harnessId ?? "codex",
    title: overrides.title ?? "测试会话",
    generation: GEN,
    isRunning: overrides.isRunning ?? false,
    pendingApprovals: overrides.pendingApprovals ?? 0,
    queuedInputs: overrides.queuedInputs ?? 0,
    archived: overrides.archived ?? false,
    capabilities: overrides.capabilities ?? makeCaps(true),
    model: null,
    permissionMode: null,
    gitBranch: overrides.gitBranch ?? "main",
    isWorktree: overrides.isWorktree ?? false,
    worktreePath: overrides.worktreePath ?? null,
    worktreeCleaned: overrides.worktreeCleaned ?? false,
  };
}

describe("F-03 侧栏跨平台路径、同名消歧、三级树分组与防竞态合并", () => {
  test("WKBN-028: 正确解析 Windows 盘符、UNC 与 POSIX 路径并按节点完成多级同名目录消歧", () => {
    expect(extractPathBasename("D:\\work\\Auriga")).toBe("Auriga");
    expect(extractPathBasename("\\\\wsl$\\Ubuntu\\home\\dev\\Auriga\\")).toBe("Auriga");
    expect(extractPathBasename("/Users/dev/projects/Auriga/")).toBe("Auriga");
    expect(extractPathBasename("~/sandbox/Auriga")).toBe("Auriga");
    expect(splitPathSegments("C:\\repo\\sub").segments).toEqual(["C:", "repo", "sub"]);

    const twoLevel = disambiguateDirectoryNames([
      "~/projects/Auriga",
      "~/sandbox/Auriga",
      "~/work/PCB-Agent",
    ]);
    expect(twoLevel.get("~/projects/Auriga")).toBe("projects/Auriga");
    expect(twoLevel.get("~/sandbox/Auriga")).toBe("sandbox/Auriga");
    expect(twoLevel.get("~/work/PCB-Agent")).toBe("PCB-Agent");

    // 深层同父名消歧（2 段仍碰撞时自动扩展至 3 段）
    const deepLevel = disambiguateDirectoryNames([
      "/team-a/sub/Auriga",
      "/team-b/sub/Auriga",
    ]);
    expect(deepLevel.get("/team-a/sub/Auriga")).toBe("team-a/sub/Auriga");
    expect(deepLevel.get("/team-b/sub/Auriga")).toBe("team-b/sub/Auriga");

    // Windows 仅盘符不同场景回退带前缀压缩路径
    const driveCollision = disambiguateDirectoryNames([
      "C:\\work\\Auriga",
      "D:\\work\\Auriga",
    ]);
    expect(driveCollision.get("C:\\work\\Auriga")).toBe("C:/work/Auriga");
    expect(driveCollision.get("D:\\work\\Auriga")).toBe("D:/work/Auriga");
    expect(middleTruncatePath("/very/long/root/workspace/folder/Auriga", 24)).toContain("…");
  });

  test("WKBN-028: 三级树精确计算状态筛选计数、目录置顶、状态优先级排序与超 3 条折叠", () => {
    const store = createWorkbenchStore();
    store.setConnected("local-1", "local_owner");
    store.setSessions([
      makeSession({ sessionId: "s-done-1", workspacePath: "~/projects/Auriga", title: "已完成1" }),
      makeSession({
        sessionId: "s-run-1",
        workspacePath: "~/projects/Auriga",
        title: "运行中",
        isRunning: true,
      }),
      makeSession({
        sessionId: "s-appr-1",
        workspacePath: "~/projects/Auriga",
        title: "待审批",
        pendingApprovals: 1,
      }),
      makeSession({ sessionId: "s-done-2", workspacePath: "~/projects/Auriga", title: "已完成2" }),
      makeSession({
        sessionId: "s-pinned-dir",
        workspacePath: "~/sandbox/Auriga",
        title: "沙盒会话",
      }),
      makeSession({
        sessionId: "s-arch-1",
        workspacePath: "~/projects/Auriga",
        title: "归档会话",
        archived: true,
      }),
    ]);

    const collapsedTree = buildSidebarTreeModel({
      nodeOrder: store.state.nodeOrder,
      nodesById: store.state.nodesById,
      timelinesByKey: store.state.timelinesByKey,
      statusFilter: "all",
      nodeScope: "all",
      searchQuery: "",
      collapsedNodes: {},
      collapsedDirs: {},
      pinnedDirs: { "local-1::~/sandbox/Auriga": true },
      expandedDirMore: {},
    });

    expect(collapsedTree.counts).toEqual({
      all: 5,
      blocked: 1,
      approval: 1,
      question: 0,
      running: 1,
      done: 3,
      archived: 1,
    });

    const dirs = collapsedTree.nodes[0]!.directories;
    // 置顶目录优先排在最前，且同名目录已完成消歧
    expect(dirs.map((d) => d.workspacePath)).toEqual([
      "~/sandbox/Auriga",
      "~/projects/Auriga",
    ]);
    expect(dirs[0]!.displayName).toBe("sandbox/Auriga");
    expect(dirs[1]!.displayName).toBe("projects/Auriga");

    // 默认单目录最多显示 3 条，并按待审批 > 运行 > 空闲/完成排序
    const projectsDir = dirs[1]!;
    expect(projectsDir.totalCount).toBe(4);
    expect(projectsDir.hiddenCount).toBe(1);
    expect(projectsDir.visibleSessions.map((s) => s.summary.sessionId)).toEqual([
      "s-appr-1",
      "s-run-1",
      "s-done-1",
    ]);

    // 有搜索关键字时自动展开命中目录并匹配对应记录
    const searchedTree = buildSidebarTreeModel({
      nodeOrder: store.state.nodeOrder,
      nodesById: store.state.nodesById,
      timelinesByKey: store.state.timelinesByKey,
      statusFilter: "all",
      nodeScope: "all",
      searchQuery: "已完成",
      collapsedNodes: {},
      collapsedDirs: {},
      pinnedDirs: {},
      expandedDirMore: {},
    });
    expect(searchedTree.totalMatchingSessions).toBe(2);
    expect(searchedTree.nodes[0]!.directories[0]!.hiddenCount).toBe(0);
  });

  test("Issue #455: buildSidebarPriorityModel 状态分区排序、跨节点目录消歧、筛选联动、归档分流与模式持久化", () => {
    const store = createWorkbenchStore();
    store.setConnected("local-1", "local_owner", "本机工作站");
    store.upsertRemoteNodeSnapshot({
      nodeId: "remote-1",
      label: "远程 GPU",
      url: "https://10.0.0.2:48443",
      spkiSha256: "a".repeat(64),
      spkiGroupedFingerprint: "aaaa aaaa",
      status: "connected",
      disconnectCategory: null,
      errorMessage: null,
      grantedScope: "remote_client",
      acceptedFeatures: ["sessions_summary"],
      addedAtMs: 1000,
      autoReconnectAttempts: 0,
      connectionGeneration: 1,
      pingSentCount: 0,
    });

    store.setSessions(
      [
        makeSession({
          sessionId: "s-done-old",
          workspacePath: "D:/Workspace/Auriga",
          title: "较早完成",
        }),
        makeSession({
          sessionId: "s-run-new",
          workspacePath: "D:/Workspace/Auriga",
          title: "最新运行中",
          isRunning: true,
        }),
        makeSession({
          sessionId: "s-appr-1",
          workspacePath: "D:/Sandbox/Auriga",
          title: "待审批任务",
          pendingApprovals: 1,
        }),
        makeSession({
          sessionId: "s-arch-hidden",
          workspacePath: "D:/Workspace/Auriga",
          title: "归档冷会话",
          archived: true,
        }),
      ],
      "local-1",
    );

    store.setSessions(
      [
        makeSession({
          sessionId: "s-quest-1",
          workspacePath: "/home/dev/Auriga",
          title: "待提问任务",
        }),
        makeSession({
          sessionId: "s-run-old",
          workspacePath: "/home/dev/OtherRepo",
          title: "较早运行中",
          isRunning: true,
        }),
        makeSession({
          sessionId: "s-done-new",
          workspacePath: "/home/dev/Auriga",
          title: "最近完成",
        }),
      ],
      "remote-1",
    );

    // 通过时间线注入结构化待提问及最近活跃时间戳
    store.mergeHistoryPage("remote-1", {
      sessionId: "s-quest-1",
      generation: GEN,
      subagentSessionId: null,
      persistedWatermarkSeq: 1,
      hasWriteGap: false,
      nextCursorTurn: null,
      items: [
        {
          stamp: { generation: GEN, eventSeq: 1, anchorSeq: 1 },
          turnIndex: 0,
          itemKey: "elicit:q1",
          kind: "elicitation_card",
          mergeMode: "replace",
          isComplete: false,
          text: "请选择分支策略",
          subagentSessionId: null,
          createdAtMs: 5000,
          elicitationCard: {
            elicitationId: "q1",
            title: "配置",
            prompt: "请选择分支策略",
            status: "pending",
            questions: [
              {
                id: "q-1",
                prompt: "目标",
                multiSelect: false,
                allowCustomInput: false,
                options: [{ id: "opt1", label: "main" }],
              },
            ],
            answers: [],
          },
        },
      ],
    });
    store.mergeHistoryPage("local-1", {
      sessionId: "s-done-old",
      generation: GEN,
      subagentSessionId: null,
      persistedWatermarkSeq: 1,
      hasWriteGap: false,
      nextCursorTurn: null,
      items: [
        {
          stamp: { generation: GEN, eventSeq: 1, anchorSeq: 1 },
          turnIndex: 0,
          itemKey: "m-old",
          kind: "assistant_message",
          mergeMode: "replace",
          isComplete: true,
          text: "ok",
          subagentSessionId: null,
          createdAtMs: 1000,
        },
      ],
    });
    store.mergeHistoryPage("remote-1", {
      sessionId: "s-done-new",
      generation: GEN,
      subagentSessionId: null,
      persistedWatermarkSeq: 1,
      hasWriteGap: false,
      nextCursorTurn: null,
      items: [
        {
          stamp: { generation: GEN, eventSeq: 1, anchorSeq: 1 },
          turnIndex: 0,
          itemKey: "m-new",
          kind: "assistant_message",
          mergeMode: "replace",
          isComplete: true,
          text: "ok",
          subagentSessionId: null,
          createdAtMs: 4000,
        },
      ],
    });

    const fullPriority = buildSidebarPriorityModel({
      nodeOrder: store.state.nodeOrder,
      nodesById: store.state.nodesById,
      timelinesByKey: store.state.timelinesByKey,
      statusFilter: "all",
      nodeScope: "all",
      collapsedSections: { idle_done: true },
      sessionUpdatedAtMs: {
        "local-1::s-run-new": 9000,
        "remote-1::s-run-old": 3000,
      },
    });

    expect(fullPriority.attentionCount).toBe(2);
    expect(fullPriority.counts).toEqual({
      all: 6,
      blocked: 2,
      approval: 1,
      question: 1,
      running: 2,
      done: 2,
      archived: 1,
    });
    expect(fullPriority.sections.map((s) => s.id)).toEqual([
      "needs_attention",
      "running",
      "idle_done",
    ]);

    // 待决策：approval 优先于 question
    expect(fullPriority.sections[0]!.items.map((i) => i.summary.sessionId)).toEqual([
      "s-appr-1",
      "s-quest-1",
    ]);
    // 运行中：按最近活跃倒序
    expect(fullPriority.sections[1]!.items.map((i) => i.summary.sessionId)).toEqual([
      "s-run-new",
      "s-run-old",
    ]);
    // 空闲/已完成：沉底且支持折叠、按最近活跃倒序
    expect(fullPriority.sections[2]!.collapsed).toBe(true);
    expect(fullPriority.sections[2]!.items.map((i) => i.summary.sessionId)).toEqual([
      "s-done-new",
      "s-done-old",
    ]);
    // 已归档不会混入优先级视图
    const allPriorityIds = fullPriority.sections.flatMap((s) =>
      s.items.map((i) => i.summary.sessionId),
    );
    expect(allPriorityIds).not.toContain("s-arch-hidden");

    // 跨节点同名目录消歧
    const apprItem = fullPriority.sections[0]!.items[0]!;
    const questItem = fullPriority.sections[0]!.items[1]!;
    const runOldItem = fullPriority.sections[1]!.items[1]!;
    expect(apprItem.directoryDisplayName).toBe("Sandbox/Auriga");
    expect(questItem.directoryDisplayName).toBe("dev/Auriga");
    expect(runOldItem.directoryDisplayName).toBe("OtherRepo");

    // 节点范围 + 状态筛选联动
    const remoteRunning = buildSidebarPriorityModel({
      nodeOrder: store.state.nodeOrder,
      nodesById: store.state.nodesById,
      timelinesByKey: store.state.timelinesByKey,
      statusFilter: "running",
      nodeScope: "remote-1",
      collapsedSections: {},
    });
    expect(remoteRunning.sections.map((s) => s.id)).toEqual(["running"]);
    expect(remoteRunning.sections[0]!.items.map((i) => i.summary.sessionId)).toEqual([
      "s-run-old",
    ]);

    // localStorage 持久化：冷启动不保留归档箱视图，切入归档箱不覆写常用视图
    const backing = new Map<string, string>();
    const fakeStorage = {
      getItem: (k: string) => backing.get(k) ?? null,
      setItem: (k: string, v: string) => {
        backing.set(k, v);
      },
    };
    expect(loadPersistedSidebarViewMode(fakeStorage)).toBe("hierarchy");
    savePersistedSidebarViewMode(fakeStorage, "priority");
    expect(loadPersistedSidebarViewMode(fakeStorage)).toBe("priority");
    savePersistedSidebarViewMode(fakeStorage, "archived");
    expect(backing.get(SIDEBAR_VIEW_MODE_STORAGE_KEY)).toBe("priority");
    backing.set(SIDEBAR_VIEW_MODE_STORAGE_KEY, "archived");
    expect(loadPersistedSidebarViewMode(fakeStorage)).toBe("hierarchy");
  });

  test("WKBN-029: 外部会话分页合并去重、过滤已接管条目与上下文菜单坐标视口钳位", () => {
    const initial = createClosedDirectoryExternalState("codex");
    expect(initial.open).toBe(false);
    expect(initial.items).toEqual([]);

    const page1: ExternalNativeSessionSummary[] = [
      {
        harnessId: "codex",
        nativeSessionId: "ext-1",
        workspacePath: "~/projects/Auriga",
        title: "外部 1",
        registeredSessionId: null,
      },
      {
        harnessId: "codex",
        nativeSessionId: "ext-2",
        workspacePath: "~/projects/Auriga",
        title: "外部 2",
        registeredSessionId: "sess-reg-2",
      },
    ];
    const page2: ExternalNativeSessionSummary[] = [
      {
        harnessId: "codex",
        nativeSessionId: "ext-2",
        workspacePath: "~/projects/Auriga",
        title: "重复 2",
        registeredSessionId: "sess-reg-2",
      },
      {
        harnessId: "codex",
        nativeSessionId: "ext-3",
        workspacePath: "~/projects/Auriga",
        title: "外部 3",
        registeredSessionId: null,
      },
    ];

    const merged = mergeExternalSessionPage(
      mergeExternalSessionPage([], page1, false),
      page2,
      true,
    );
    expect(merged.map((m) => m.nativeSessionId)).toEqual(["ext-1", "ext-2", "ext-3"]);

    const unadopted = filterUnadoptedExternalSessions(
      merged,
      [makeSession({ sessionId: "sess-reg-2" })],
      new Set(["ext-1"]),
    );
    expect(unadopted.map((m) => m.nativeSessionId)).toEqual(["ext-3"]);

    // 递增 requestToken 乱序防护：过期慢请求结果与异常不得覆盖当前驱动状态
    const activeState = {
      ...createClosedDirectoryExternalState("pi"),
      open: true,
      requestToken: 3,
      unsupportedMessage: "Pi 当前暂不支持枚举外部历史会话",
    };
    const staleSuccess = applyExternalQuerySuccess(activeState, 2, page1, "cursor-2", false);
    expect(staleSuccess).toBe(activeState);
    const staleError = applyExternalQueryError(
      activeState,
      1,
      "agy",
      false,
      "过期网络错误",
    );
    expect(staleError).toBe(activeState);
    const matchedSuccess = applyExternalQuerySuccess(
      { ...createClosedDirectoryExternalState("codex"), open: true, requestToken: 4 },
      4,
      page1,
      "ext-page-2",
      false,
    );
    expect(matchedSuccess.items.map((x) => x.nativeSessionId)).toEqual(["ext-1", "ext-2"]);
    expect(matchedSuccess.nextCursor).toBe("ext-page-2");

    expect(clampContextMenuPosition(1000, 700, 390, 600)).toEqual({ x: 194, y: 412 });

    // 目录外部会话入口权限矩阵（仅在线且具会话读权限时开放）
    expect(canBrowseDirectoryExternalSessions(true, "local_owner")).toBe(true);
    expect(canBrowseDirectoryExternalSessions(true, "remote_client")).toBe(true);
    expect(canBrowseDirectoryExternalSessions(true, "local_admin")).toBe(false);
    expect(canBrowseDirectoryExternalSessions(true, "remote_notifier")).toBe(false);
    expect(canBrowseDirectoryExternalSessions(true, "unknown")).toBe(false);
    expect(canBrowseDirectoryExternalSessions(false, "local_owner")).toBe(false);

    expect(resolveDirectoryExternalDisabledReason(true, "local_owner")).toBeNull();
    expect(resolveDirectoryExternalDisabledReason(true, "remote_client")).toBeNull();
    expect(resolveDirectoryExternalDisabledReason(false, "local_owner")).toContain("离线");
    expect(resolveDirectoryExternalDisabledReason(true, "remote_notifier")).toContain("读取权限");
    expect(resolveDirectoryExternalDisabledReason(true, "local_admin")).toContain("读取权限");
  });
});

describe("F-03 四类生命周期弹窗纯模型与 CSS 静态边界守卫", () => {
  test("WKBN-030: 已知工作区路径收集、Fork 双模式判定、规则分支名生成与非法/重名拦截", () => {
    const knownPaths = collectKnownWorkspacesForNode(
      [
        makeSession({ sessionId: "s1", workspacePath: "~/projects/Auriga" }),
        makeSession({ sessionId: "s2", workspacePath: "~/projects/Auriga" }),
        makeSession({ sessionId: "s3", workspacePath: "~/sandbox/Auriga" }),
      ],
      ["~/work/ExtraRepo"],
    );
    expect(knownPaths).toEqual([
      "~/work/ExtraRepo",
      "~/projects/Auriga",
      "~/sandbox/Auriga",
    ]);
    expect("collectWorkspacePresetsForNode" in sessionModalsModel).toBe(false);

    const codexSrc = makeSession({
      sessionId: "s-codex",
      harnessId: "codex",
      gitBranch: "feat/auth-flow",
      capabilities: makeCaps(true),
    });
    const agySrc = makeSession({
      sessionId: "s-agy",
      harnessId: "agy",
      gitBranch: "fix/bug-1",
      capabilities: makeCaps(false),
    });

    expect(
      resolveForkExecutionMode(codexSrc, "codex", { isExternalPreview: true }).mode,
    ).toBe("locked_external_preview");
    expect(resolveForkExecutionMode(codexSrc, "codex").mode).toBe("native_fork");
    expect(resolveForkExecutionMode(codexSrc, "agy").mode).toBe("fresh_worktree_fallback");
    expect(resolveForkExecutionMode(agySrc, "agy").mode).toBe("fresh_worktree_fallback");

    // 规则分支建议自动清洗前缀并避开已存在分支
    const suggested = suggestForkBranchName("feat/auth-flow", "codex", [
      "fork/auth-flow-codex-f1",
    ]);
    expect(suggested).toBe("fork/auth-flow-codex-f2");

    // 重名（大小写不敏感）与 Git 非法字符拦截
    expect(validateForkBranchName("FORK/AUTH-FLOW-CODEX-F1", ["fork/auth-flow-codex-f1"]).valid).toBe(
      false,
    );
    expect(validateForkBranchName("bad..branch", []).valid).toBe(false);
    expect(validateForkBranchName("bad branch", []).valid).toBe(false);
    expect(validateForkBranchName("feat/ok.lock", []).valid).toBe(false);
    expect(validateForkBranchName("fork/auth-flow-codex-f2", ["main"]).valid).toBe(true);

    // 跨平台 Worktree 预览路径保持原分隔符风格
    expect(formatForkWorktreePreviewPath("D:\\work\\Auriga\\", "fork/auth-f1")).toBe(
      "D:\\work\\Auriga.wt\\auth-f1",
    );
    expect(formatForkWorktreePreviewPath("~/projects/Auriga/", "fork/auth-f1")).toBe(
      "~/projects/Auriga.wt/auth-f1",
    );

    expect(buildDefaultForkTitle("认证重构 (Fork)", "codex", "agy", "Antigravity")).toBe(
      "认证重构 (Antigravity)",
    );
  });

  test("Issue #350: 新建会话严格按 nodeId 隔离 HarnessCapabilities 与启用过滤，支持顺延与全禁用拦截", () => {
    const localCodexCaps: HarnessCapabilities = {
      ...makeCaps(true),
      models: ["gpt-5-codex", "o3"],
      defaultModel: "gpt-5-codex",
    };
    const remoteCodexCaps: HarnessCapabilities = {
      ...makeCaps(false),
      models: ["gpu-codex-v2"],
      defaultModel: "gpu-codex-v2",
    };
    const remotePiCaps: HarnessCapabilities = {
      ...makeCaps(false),
      models: ["gpu-pi-reasoner"],
      defaultModel: "gpu-pi-reasoner",
    };

    const configsByNode: Record<string, readonly HarnessRuntimeConfigItem[]> = {
      "local-1": [
        {
          harnessId: "codex",
          enabled: true,
          customProgram: null,
          detectedProgram: null,
          defaultPermissionMode: "read-only",
          capabilities: localCodexCaps,
        },
        {
          harnessId: "agy",
          enabled: true,
          customProgram: null,
          detectedProgram: null,
          defaultPermissionMode: null,
          capabilities: makeCaps(false),
        },
        {
          harnessId: "pi",
          enabled: false,
          customProgram: null,
          detectedProgram: null,
          defaultPermissionMode: null,
          capabilities: makeCaps(false),
        },
      ],
      "remote-1": [
        {
          harnessId: "codex",
          enabled: false,
          customProgram: null,
          detectedProgram: null,
          defaultPermissionMode: "remote-supervised",
          capabilities: remoteCodexCaps,
        },
        {
          harnessId: "pi",
          enabled: true,
          customProgram: null,
          detectedProgram: null,
          defaultPermissionMode: null,
          capabilities: remotePiCaps,
        },
      ],
      "all-off": [
        {
          harnessId: "codex",
          enabled: false,
          customProgram: null,
          detectedProgram: null,
          defaultPermissionMode: null,
          capabilities: localCodexCaps,
        },
        {
          harnessId: "agy",
          enabled: false,
          customProgram: null,
          detectedProgram: null,
          defaultPermissionMode: null,
          capabilities: makeCaps(false),
        },
      ],
    };

    const remoteNodeEntry: WorkbenchNodeEntry = {
      nodeId: "remote-1",
      label: "Remote",
      kind: "remote",
      url: "https://remote.example",
      connected: true,
      disconnectCategory: null,
      errorMessage: null,
      grantedScope: "remote_client",
      sessions: [
        makeSession({
          sessionId: "rs-1",
          harnessId: "codex",
          capabilities: remoteCodexCaps,
        }),
      ],
      hostStatus: null,
      storageStats: null,
      selectedSessionId: null,
    };

    // 1. 本机与远程按 nodeId 严格隔离，已禁用项被过滤，codex 禁用时顺延至 pi
    const localRes = resolveNodeHarnessOptions("local-1", null, configsByNode);
    expect(localRes.allDisabled).toBe(false);
    expect(localRes.options.map((o) => o.harnessId)).toEqual(["codex", "agy"]);
    expect(localRes.defaultHarnessId).toBe("codex");
    expect(
      resolveCapabilitiesForNodeHarness("local-1", "codex", null, configsByNode)?.models,
    ).toEqual(["gpt-5-codex", "o3"]);

    const remoteRes = resolveNodeHarnessOptions("remote-1", remoteNodeEntry, configsByNode);
    expect(remoteRes.allDisabled).toBe(false);
    expect(remoteRes.options.map((o) => o.harnessId)).toEqual(["pi"]);
    expect(remoteRes.defaultHarnessId).toBe("pi");
    expect(
      resolveCapabilitiesForNodeHarness("remote-1", "pi", remoteNodeEntry, configsByNode)?.models,
    ).toEqual(["gpu-pi-reasoner"]);

    // 2. 权威配置存在且全禁用时标记 allDisabled 且 defaultHarnessId 为 null
    const allOffRes = resolveNodeHarnessOptions("all-off", null, configsByNode);
    expect(allOffRes.allDisabled).toBe(true);
    expect(allOffRes.options).toEqual([]);
    expect(allOffRes.defaultHarnessId).toBeNull();

    // 3. 无节点权威配置时返回空列表与空态标记（严禁静态回退 codex/agy/pi），且绝不跨节点借用其他节点配置
    const fallbackRemote = resolveNodeHarnessOptions("remote-1", remoteNodeEntry, undefined);
    expect(fallbackRemote.allDisabled).toBe(true);
    expect(fallbackRemote.options).toEqual([]);
    expect(fallbackRemote.defaultHarnessId).toBeNull();
    expect(
      resolveCapabilitiesForNodeHarness("remote-1", "codex", remoteNodeEntry, undefined)?.models,
    ).toEqual(["gpu-codex-v2"]);
    expect(
      resolveCapabilitiesForNodeHarness("remote-empty", "codex", null, {
        "local-1": configsByNode["local-1"]!,
      }),
    ).toBeNull();

    // 4. Issue #358: 按 nodeId 严格隔离查询已配置的 defaultPermissionMode，严禁跨节点串用
    expect(
      resolveConfiguredDefaultPermissionModeForNodeHarness("local-1", "codex", configsByNode),
    ).toBe("read-only");
    expect(
      resolveConfiguredDefaultPermissionModeForNodeHarness("remote-1", "codex", configsByNode),
    ).toBe("remote-supervised");
    expect(
      resolveConfiguredDefaultPermissionModeForNodeHarness("remote-1", "pi", configsByNode),
    ).toBeNull();
    expect(
      resolveConfiguredDefaultPermissionModeForNodeHarness("remote-empty", "codex", configsByNode),
    ).toBeNull();
  });

  test("Issue #357: 新建会话模型默认直接选中真实 defaultModel 并仅在显式切换非默认项时下发 model", () => {
    const codexCaps: HarnessCapabilities = {
      ...makeCaps(true),
      models: ["custom-proxy/gpt-5", "gpt-5.4", "gpt-5.4-mini"],
      defaultModel: "custom-proxy/gpt-5",
    };
    const noDefaultCaps: HarnessCapabilities = {
      ...makeCaps(true),
      models: ["gpt-5.4", "gpt-5.4-mini"],
      defaultModel: null,
    };

    expect(resolveInitialSessionModel(codexCaps)).toBe("custom-proxy/gpt-5");
    expect(resolveInitialSessionModel(noDefaultCaps)).toBe("gpt-5.4");
    expect(resolveInitialSessionModel(makeCaps(true))).toBeNull();
    expect(resolveInitialSessionModel(null)).toBeNull();

    // 未手动修改模型时，默认下发 null 静默沿用本机 Codex 配置
    expect(
      resolveSubmittedSessionModel({
        availableModels: codexCaps.models,
        defaultModel: codexCaps.defaultModel,
        selectedModel: "custom-proxy/gpt-5",
        userModifiedModel: false,
      }),
    ).toBeNull();

    // 显式改选非默认模型时，下发具体 model 值
    expect(
      resolveSubmittedSessionModel({
        availableModels: codexCaps.models,
        defaultModel: codexCaps.defaultModel,
        selectedModel: "gpt-5.4-mini",
        userModifiedModel: true,
      }),
    ).toBe("gpt-5.4-mini");

    // 显式切回 defaultModel 时，同样下发 null 沿用本机默认配置
    expect(
      resolveSubmittedSessionModel({
        availableModels: codexCaps.models,
        defaultModel: codexCaps.defaultModel,
        selectedModel: "custom-proxy/gpt-5",
        userModifiedModel: true,
      }),
    ).toBeNull();

    // 若驱动未声明 defaultModel 但用户手动改选了某项，透传所选值；未手动改选则传 null
    expect(
      resolveSubmittedSessionModel({
        availableModels: noDefaultCaps.models,
        defaultModel: noDefaultCaps.defaultModel,
        selectedModel: "gpt-5.4-mini",
        userModifiedModel: true,
      }),
    ).toBe("gpt-5.4-mini");
    expect(
      resolveSubmittedSessionModel({
        availableModels: noDefaultCaps.models,
        defaultModel: noDefaultCaps.defaultModel,
        selectedModel: "gpt-5.4",
        userModifiedModel: false,
      }),
    ).toBeNull();
  });

  test("Issue #362 & #398: 在线空节点可见性、底栏按需异常告警与切节点工作区路径隔离切换", () => {
    // 1. shouldRenderSidebarNodeGroup：无搜索且筛选为 all 时在线空节点可见；有搜索或非 all 筛选时隐藏
    expect(shouldRenderSidebarNodeGroup({ connected: true, directories: [] }, "all", "")).toBe(true);
    expect(shouldRenderSidebarNodeGroup({ connected: true, directories: [] }, "running", "")).toBe(
      false,
    );
    expect(shouldRenderSidebarNodeGroup({ connected: true, directories: [] }, "all", "gpu")).toBe(
      false,
    );
    expect(shouldRenderSidebarNodeGroup({ connected: false, directories: [] }, "blocked", "foo")).toBe(
      true,
    );

    // 2. resolveSidebarFooterAlert：仅在真实异常（0 节点 / 断连 / 可用驱动为 0）时告警，正常态保持留白（null）
    const makeNodeEntry = (
      nodeId: string,
      connected: boolean,
      sessions: readonly SessionSummary[],
    ): WorkbenchNodeEntry => ({
      nodeId,
      label: nodeId,
      kind: nodeId === "local-1" ? "local" : "remote",
      url: null,
      connected,
      disconnectCategory: null,
      errorMessage: null,
      grantedScope: nodeId === "local-1" ? "local_owner" : "remote_client",
      sessions,
      hostStatus: null,
      storageStats: null,
      selectedSessionId: null,
    });

    const configsByNode: Record<string, readonly HarnessRuntimeConfigItem[]> = {
      "local-1": [
        {
          harnessId: "codex",
          enabled: true,
          customProgram: null,
          detectedProgram: null,
          capabilities: makeCaps(true),
        },
        {
          harnessId: "pi",
          enabled: true,
          customProgram: null,
          detectedProgram: null,
          capabilities: makeCaps(false),
        },
      ],
      "remote-online": [
        {
          harnessId: "codex",
          enabled: true,
          customProgram: null,
          detectedProgram: null,
          capabilities: makeCaps(true),
        },
      ],
      "remote-zero-driver": [
        {
          harnessId: "codex",
          enabled: false,
          customProgram: null,
          detectedProgram: null,
          capabilities: makeCaps(true),
        },
      ],
    };

    const localNode = makeNodeEntry("local-1", true, [makeSession({ sessionId: "s1" })]);
    const remoteOnlineNode = makeNodeEntry("remote-online", true, []);
    const remoteUnknownNode = makeNodeEntry("remote-unknown", true, [
      makeSession({ sessionId: "rs1" }),
    ]);
    const remoteZeroDriverNode = makeNodeEntry("remote-zero-driver", true, []);
    const offlineNode = makeNodeEntry("remote-off", false, [
      makeSession({ sessionId: "os1" }),
    ]);

    expect(
      resolveSidebarFooterAlert({
        nodeOrder: [],
        nodesById: {},
        harnessConfigsByNode: configsByNode,
      }),
    ).toEqual({ severity: "warning", label: "未连接节点" });

    // 全部节点在线且均有启用驱动（含配置尚未拉取的远端节点不误报）时返回 null
    expect(
      resolveSidebarFooterAlert({
        nodeOrder: ["local-1", "remote-online", "remote-unknown"],
        nodesById: {
          "local-1": localNode,
          "remote-online": remoteOnlineNode,
          "remote-unknown": remoteUnknownNode,
        },
        harnessConfigsByNode: configsByNode,
      }),
    ).toBeNull();

    // 存在断连节点时优先上报断连计数
    expect(
      resolveSidebarFooterAlert({
        nodeOrder: ["local-1", "remote-off", "remote-zero-driver"],
        nodesById: {
          "local-1": localNode,
          "remote-off": offlineNode,
          "remote-zero-driver": remoteZeroDriverNode,
        },
        harnessConfigsByNode: configsByNode,
      }),
    ).toEqual({ severity: "error", label: "1 节点断连" });

    // 全部在线但某节点已知启用驱动数为 0 时提示未启用驱动
    expect(
      resolveSidebarFooterAlert({
        nodeOrder: ["local-1", "remote-zero-driver"],
        nodesById: {
          "local-1": localNode,
          "remote-zero-driver": remoteZeroDriverNode,
        },
        harnessConfigsByNode: configsByNode,
      }),
    ).toEqual({ severity: "warning", label: "未启用驱动" });

    // 未传 harnessConfigsByNode 时仅依据 fallbackEnabledDriverCount === 0 告警
    expect(
      resolveSidebarFooterAlert({
        nodeOrder: ["local-1"],
        nodesById: { "local-1": localNode },
        fallbackEnabledDriverCount: 0,
      }),
    ).toEqual({ severity: "warning", label: "未启用驱动" });
    expect(
      resolveSidebarFooterAlert({
        nodeOrder: ["local-1"],
        nodesById: { "local-1": localNode },
        fallbackEnabledDriverCount: 2,
      }),
    ).toBeNull();

    // 3. resolveWorkspacePathOnNodeSwitch：旧节点已知目录/初始目录自动切至目标节点近期路径或清空，用户手工新路径保留
    const localKnown = collectKnownWorkspacesForNode([], ["D:/Workspace/Auriga"]);
    const remoteKnown = collectKnownWorkspacesForNode([], ["/srv/gpu-train"]);
    expect(
      resolveWorkspacePathOnNodeSwitch({
        currentPath: "D:\\Workspace\\Auriga\\",
        previousNodeKnownPaths: localKnown,
        nextNodeKnownPaths: [],
      }),
    ).toBe("");
    expect(
      resolveWorkspacePathOnNodeSwitch({
        currentPath: "D:/Workspace/Auriga",
        previousNodeKnownPaths: localKnown,
        nextNodeKnownPaths: remoteKnown,
      }),
    ).toBe("/srv/gpu-train");
    expect(
      resolveWorkspacePathOnNodeSwitch({
        currentPath: "D:/Custom/OnlyInit",
        previousNodeKnownPaths: [],
        previousNodeInitialPath: "D:/Custom/OnlyInit",
        nextNodeKnownPaths: [],
      }),
    ).toBe("");
    expect(
      resolveWorkspacePathOnNodeSwitch({
        currentPath: "/srv/manual-typed-dir",
        previousNodeKnownPaths: localKnown,
        nextNodeKnownPaths: [],
      }),
    ).toBe("/srv/manual-typed-dir");
    expect(
      resolveWorkspacePathOnNodeSwitch({
        currentPath: "   ",
        previousNodeKnownPaths: localKnown,
        nextNodeKnownPaths: remoteKnown,
      }),
    ).toBe("/srv/gpu-train");
  });

  test("Issue #395 / #402: 新建会话节点按会话写权限严格过滤，只读哨兵节点与 local_admin 不得入选", () => {
    const makeNode = (
      nodeId: string,
      grantedScope: WorkbenchNodeEntry["grantedScope"],
      connected: boolean,
    ): WorkbenchNodeEntry => ({
      nodeId,
      label: nodeId,
      kind: nodeId === "local-1" ? "local" : "remote",
      url: null,
      connected,
      disconnectCategory: null,
      errorMessage: null,
      grantedScope,
      sessions: [],
      hostStatus: null,
      storageStats: null,
      selectedSessionId: null,
    });

    const nodesById: Record<string, WorkbenchNodeEntry> = {
      "local-admin": makeNode("local-admin", "local_admin", true),
      "remote-notify-2": makeNode("remote-notify-2", "remote_notifier", true),
      "remote-unknown": makeNode("remote-unknown", "unknown", true),
      "remote-offline": makeNode("remote-offline", "remote_client", false),
      "remote-gpu-1": makeNode("remote-gpu-1", "remote_client", true),
      "local-1": makeNode("local-1", "local_owner", true),
    };

    const filtered = filterWritableNewSessionNodes(
      [
        "local-admin",
        "remote-notify-2",
        "remote-unknown",
        "remote-offline",
        "remote-gpu-1",
        "local-1",
      ],
      nodesById,
    );
    expect(filtered.map((n) => n.nodeId)).toEqual([
      "remote-offline",
      "remote-gpu-1",
      "local-1",
    ]);

    // initialNodeId 指向被过滤的只读节点时自动跳过并选中首个在线可写节点
    expect(resolvePreferredNewSessionNodeId(filtered, "remote-notify-2")).toBe("remote-gpu-1");
    // initialNodeId 为可写节点（含离线节点）时精准命中
    expect(resolvePreferredNewSessionNodeId(filtered, "remote-offline")).toBe("remote-offline");
    // 全部可写节点均离线时回退首个可写节点
    expect(resolvePreferredNewSessionNodeId([nodesById["remote-offline"]!], null)).toBe(
      "remote-offline",
    );
    // 无任何可写节点时返回空串
    expect(resolvePreferredNewSessionNodeId([], "remote-notify-2")).toBe("");
  });

  test("WKBN-028: sidebar.css 零硬编码 #hex 色值、零 backdrop-filter 且 sidebar/modals 零原生 <select> 与 innerHTML", () => {
    const appRoot = resolve(import.meta.dirname, "../../apps/desktop-workbench/src");
    const sidebarCss = readFileSync(join(appRoot, "styles", "sidebar.css"), "utf8");
    const strippedCss = sidebarCss.replace(/\/\*[\s\S]*?\*\//g, "");

    expect(strippedCss).not.toMatch(/#[0-9a-fA-F]{3,8}\b/);
    expect(strippedCss).not.toMatch(/backdrop-filter\s*:/i);

    const scanDirs = ["workbench/sidebar", "workbench/modals"];
    for (const relDir of scanDirs) {
      const fullDir = join(appRoot, relDir);
      if (!existsSync(fullDir)) {
        continue;
      }
      for (const file of readdirSync(fullDir)) {
        if (!file.endsWith(".ts") && !file.endsWith(".tsx")) {
          continue;
        }
        const content = readFileSync(join(fullDir, file), "utf8");
        expect(findViolations(content, FORBIDDEN_NATIVE_SELECT, file)).toEqual([]);
        expect(findViolations(content, FORBIDDEN_HTML_SINKS, file)).toEqual([]);
      }
    }

    const externalSessionsSrc = readFileSync(
      join(appRoot, "workbench/sidebar/DirectoryExternalSessions.tsx"),
      "utf8",
    );
    expect(externalSessionsSrc).not.toContain("单驱动查询");
    expect(externalSessionsSrc).not.toContain("dir-load-external-");
  });

  test("Issue #427 (D1/D2/D3): 空模型隐藏兜底、permissionMode touched 透传以及声明式 displayName 透传", () => {
    const caps = {
      ...makeCaps(false),
      models: [],
      defaultModel: null,
      permissionModes: [
        { id: "read-only", label: "只读", description: null, dangerous: false },
        { id: "workspace-write", label: "工作区写入", description: null, dangerous: false },
        { id: "danger-full-access", label: "完全访问", description: null, dangerous: true },
      ],
      defaultPermissionMode: "workspace-write",
    };

    expect(resolveInitialSessionModel(caps)).toBeNull();
    expect(
      resolveSubmittedSessionModel({
        availableModels: [],
        defaultModel: null,
        selectedModel: "gpt-5-codex",
        userModifiedModel: true,
      }),
    ).toBeNull();

    // 1. 未修改且等于原生默认 -> null
    expect(
      resolveSubmittedSessionPermissionMode({
        availablePermissionModes: caps.permissionModes,
        driverDefaultPermissionMode: "workspace-write",
        configuredDefaultPermissionMode: null,
        selectedPermissionMode: "workspace-write",
        userModifiedPermissionMode: false,
      }),
    ).toBeNull();

    // 2. 用户改选非默认模式 -> 透传；再切回原生默认 -> 重新透传 null
    expect(
      resolveSubmittedSessionPermissionMode({
        availablePermissionModes: caps.permissionModes,
        driverDefaultPermissionMode: "workspace-write",
        configuredDefaultPermissionMode: null,
        selectedPermissionMode: "read-only",
        userModifiedPermissionMode: true,
      }),
    ).toBe("read-only");
    expect(
      resolveSubmittedSessionPermissionMode({
        availablePermissionModes: caps.permissionModes,
        driverDefaultPermissionMode: "workspace-write",
        configuredDefaultPermissionMode: null,
        selectedPermissionMode: "workspace-write",
        userModifiedPermissionMode: true,
      }),
    ).toBeNull();

    // 3. 用户在设置页持久化了不同于原生默认的覆写时，未手动修改沿用覆写值
    expect(
      resolveSubmittedSessionPermissionMode({
        availablePermissionModes: caps.permissionModes,
        driverDefaultPermissionMode: "workspace-write",
        configuredDefaultPermissionMode: "read-only",
        selectedPermissionMode: "read-only",
        userModifiedPermissionMode: false,
      }),
    ).toBe("read-only");

    // 4. 声明式驱动保留 displayName 透传
    const customResolved = resolveNodeHarnessOptions(
      "local-1",
      null,
      {
        "local-1": [
          {
            harnessId: "my-acp",
            enabled: true,
            customProgram: "/usr/local/bin/my-acp",
            detectedProgram: null,
            defaultPermissionMode: null,
            displayName: "My Custom Agent",
            capabilities: caps,
          },
        ],
      },
      null,
    );
    expect(customResolved.options[0]?.displayName).toBe("My Custom Agent");
  });
});
