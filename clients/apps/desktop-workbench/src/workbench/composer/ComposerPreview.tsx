/**
 * F-05 弹性输入坞独立双内核验证沙盒（挂载于 `/?composer-preview=1`）。
 *
 * 直连真实 `createWorkbenchStore`、`createMockWorkbenchTransport` 与 `<EscapeStackProvider>`，
 * 在不改写旧 `DesktopWorkbenchApp.tsx` 的前提下完整实测全部交互、协议调用、焦点栈与零溢出边界。
 */

import {
  For,
  Show,
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
  onMount,
  untrack,
} from "solid-js";
import {
  makeSessionKey,
  type HarnessCapabilities,
  type PlanChecklistPayload,
  type SessionSummary,
  type TimelineGenerationToken,
} from "@auriga/contract-client";
import {
  THEME_SCHEMES,
  applyDesktopThemeAttributes,
  type CanonicalThemeScheme,
  type DesktopPlatformTag,
} from "../../styles/theme.js";
import { EscapeStackProvider, createEscapeStack } from "../layout/index.js";
import { createMockWorkbenchTransport } from "../mock-transport.js";
import { createDesktopHello } from "../shell.js";
import {
  canWriteSessions,
  createWorkbenchStore,
  type PendingAttachmentChip,
} from "../workbench-store.js";
import { ComposerDock, type OutboundComposerPrompt } from "./ComposerDock.js";
import type {
  EnabledHarnessOption,
  QueuedPromptDisplayItem,
  WorkspaceFileCandidate,
} from "./composer-model.js";

type PreviewScenarioId =
  | "codex"
  | "agy"
  | "no_effort"
  | "pi"
  | "archived"
  | "external_preview"
  | "offline"
  | "readonly";

type PreviewTurnPhase = "idle" | "running" | "blocked";
type PreviewPlanMode = "none" | "active" | "completed";
type PreviewStageWidth = "720" | "narrow";

export interface PreviewCommandLogEntry {
  readonly action: string;
  readonly summary: Record<string, unknown>;
}

export interface ComposerPreviewMetrics {
  readonly scenario: PreviewScenarioId;
  readonly turnPhase: PreviewTurnPhase;
  readonly commandCount: number;
  readonly steerCount: number;
  readonly cancelCount: number;
  readonly configUpdateCount: number;
  readonly unarchiveCount: number;
  readonly blobReleaseCount: number;
  readonly releasedBlobIds: readonly string[];
  readonly lastCommand: PreviewCommandLogEntry | null;
  readonly commands: readonly PreviewCommandLogEntry[];
  readonly forkEvents: readonly string[];
  readonly openedFileRefs: readonly string[];
}

declare global {
  interface Window {
    __aurigaComposerPreviewMetrics?: () => ComposerPreviewMetrics;
  }
}

const PREVIEW_NODE_ID = "auriga-preview";
const PREVIEW_GEN = "gen-composer-preview" as TimelineGenerationToken;

const NO_EFFORT_CAPABILITIES: HarnessCapabilities = {
  driverTrack: "standard_acp",
  supportsEffort: false,
  supportedEfforts: [],
  supportsSteer: false,
  supportsFork: false,
  supportsRevert: false,
  supportsReview: false,
  supportsStructuredDiff: false,
  supportsUsageTelemetry: false,
  supportsInteractiveApproval: true,
  supportsElicitation: true,
  supportsNativeResume: false,
  supportsExternalSessions: false,
  supportsExternalPreview: false,
  supportsImageAttachments: false,
  models: ["acp-default-model", "acp-fast-model"],
  defaultModel: "acp-default-model",
  permissionModes: [
    {
      id: "ask",
      label: "受控审批",
      description: "高危工具需人工批准",
      dangerous: false,
    },
    {
      id: "auto-edit",
      label: "自动编辑",
      description: "允许自动修改工作区文件",
      dangerous: true,
    },
  ],
  defaultPermissionMode: "ask",
  optionDescriptors: [],
};

const ENABLED_HARNESSES: readonly EnabledHarnessOption[] = [
  { harnessId: "codex", label: "Codex", defaultModel: "gpt-5-codex" },
  { harnessId: "agy", label: "Antigravity", defaultModel: "gemini-2.5-pro" },
  { harnessId: "pi", label: "Pi", defaultModel: "claude-sonnet-4" },
];

const EXTRA_WORKSPACE_FIXTURES: readonly WorkspaceFileCandidate[] = [
  { path: "packages/a/index.ts", changeKind: "modified", additions: 8, deletions: 2 },
  { path: "packages/b/index.ts", changeKind: "added", additions: 14, deletions: 0 },
  { path: "clients/apps/desktop-workbench/src/app.ts", changeKind: null },
  { path: "assets/logo.png", changeKind: "added", isBinary: true },
  { path: "docs/obsolete-draft.md", changeKind: "deleted", additions: 0, deletions: 12 },
];

const SCENARIO_BUTTONS: readonly (readonly [PreviewScenarioId, string])[] = [
  ["codex", "Codex 全能力"],
  ["agy", "Agy"],
  ["no_effort", "无推理预设"],
  ["pi", "Pi 无推理无权限"],
  ["archived", "已归档锁定"],
  ["external_preview", "外部只读预览"],
  ["offline", "节点离线"],
  ["readonly", "只读权限"],
];
const TURN_BUTTONS: readonly PreviewTurnPhase[] = ["idle", "running", "blocked"];
const PLAN_BUTTONS: readonly PreviewPlanMode[] = ["none", "active", "completed"];
const PLATFORM_BUTTONS: readonly DesktopPlatformTag[] = ["tauri-windows", "tauri-macos"];
const WIDTH_BUTTONS: readonly PreviewStageWidth[] = ["720", "narrow"];

function hasExpandedExternalPopperLayer(): boolean {
  if (typeof document === "undefined") {
    return false;
  }
  return (
    document.querySelector(
      '[data-popper-positioner], [role="listbox"][data-expanded], [role="menu"][data-expanded]',
    ) !== null
  );
}

function buildPlanChecklist(mode: PreviewPlanMode): PlanChecklistPayload | null {
  if (mode === "none") {
    return null;
  }
  if (mode === "completed") {
    return {
      title: "本轮执行任务清单",
      items: [
        { id: "p1", text: "校验 HarnessCapabilities 显隐矩阵", status: "completed" },
        { id: "p2", text: "挂载 @ 文件引用浮层与租约芯片", status: "completed" },
        { id: "p3", text: "完成 Chromium + WebKit 零溢出验证", status: "completed" },
      ],
    };
  }
  return {
    title: "本轮执行任务清单",
    items: [
      { id: "p1", text: "校验 HarnessCapabilities 显隐矩阵", status: "completed" },
      { id: "p2", text: "挂载 @ 文件引用浮层与租约芯片", status: "in_progress" },
      { id: "p3", text: "完成 Chromium + WebKit 零溢出验证", status: "pending" },
    ],
  };
}

export function ComposerPreview() {
  const escapeStack = createEscapeStack();
  const mock = createMockWorkbenchTransport("local_owner");
  let reqSeq = 0;
  let blobSeq = 0;

  const [theme, setTheme] = createSignal<CanonicalThemeScheme>("obsidian");
  const [platform, setPlatform] = createSignal<DesktopPlatformTag>("tauri-windows");
  const [stageWidth, setStageWidth] = createSignal<PreviewStageWidth>("720");
  const [scenario, setScenario] = createSignal<PreviewScenarioId>("codex");
  const [turnPhase, setTurnPhase] = createSignal<PreviewTurnPhase>("idle");
  const [planMode, setPlanMode] = createSignal<PreviewPlanMode>("none");
  const [injectDuplicateFiles, setInjectDuplicateFiles] = createSignal(true);
  const [workspaceFiles, setWorkspaceFiles] = createSignal<readonly WorkspaceFileCandidate[]>([]);
  const [queuedItems, setQueuedItems] = createSignal<readonly QueuedPromptDisplayItem[]>([]);
  const [commandLog, setCommandLog] = createSignal<readonly PreviewCommandLogEntry[]>([]);
  const [forkEvents, setForkEvents] = createSignal<readonly string[]>([]);
  const [openedFileRefs, setOpenedFileRefs] = createSignal<readonly string[]>([]);
  const [focusHandle, setFocusHandle] = createSignal<{
    readonly focusProgrammatically: () => void;
    readonly focusUser: () => void;
  } | null>(null);

  const nextRequestId = () => `cmp-req-${++reqSeq}`;

  const appendLog = (action: string, summary: Record<string, unknown>) => {
    setCommandLog((prev) => [...prev, { action, summary }]);
  };

  const store = createWorkbenchStore({
    releaseBlobLease: async (_nid, blobId, reason) => {
      await mock.transport.sendCommand(nextRequestId(), "blob_lease_release", { blobId });
      appendLog("blob_lease_release", { blobId, reason });
    },
  });

  const [baseSessions, setBaseSessions] = createSignal<SessionSummary[]>([]);
  const [readonlyForce, setReadonlyForce] = createSignal(false);
  const [offlineForce, setOfflineForce] = createSignal(false);
  const [ready, setReady] = createSignal(false);

  let filesSeq = 0;
  createEffect(() => {
    void store.state.selectedSessionId;
    filesSeq++;
    setWorkspaceFiles([]);
  });
  const refreshWorkspaceFiles = async (sessionId: string) => {
    const seq = ++filesSeq;
    const current = () => seq === filesSeq && store.state.selectedSessionId === sessionId;
    try {
      const res = await mock.transport.sendCommand(nextRequestId(), "workspace_files_list", {
        sessionId,
        changedOnly: false,
        pathPrefix: null,
      });
      if (current() && res.sessionId === sessionId) setWorkspaceFiles(res.files);
    } catch {
      if (current()) setWorkspaceFiles([]);
    }
  };

  const loadInitialPreviewState = async () => {
    await mock.transport.handshake(createDesktopHello("0.1.0"));
    const listRes = await mock.transport.sendCommand(nextRequestId(), "session_list", {
      includeArchived: true,
    });
    const sanitizedList = listRes.sessions.map((s) =>
      s.sessionId === "sess-alpha" ? { ...s, isRunning: false, pendingApprovals: 0 } : s,
    );
    await mock.transport.sendCommand(nextRequestId(), "elicitation_respond", {
      sessionId: "sess-alpha",
      elicitationId: "elicit-alpha-1",
      decision: { kind: "cancelled" },
    });
    const withAgy: SessionSummary[] = [
      ...sanitizedList,
      {
        sessionId: "sess-agy",
        workspacePath: "D:/Workspace/Auriga",
        harnessId: "agy",
        title: "Antigravity ACP 标准能力会话",
        generation: PREVIEW_GEN,
        isRunning: false,
        pendingApprovals: 0,
        queuedInputs: 0,
        archived: false,
        capabilities: {
          driverTrack: "standard_acp",
          supportsEffort: true,
          supportedEfforts: ["low", "medium", "high"],
          supportsSteer: false,
          supportsFork: false,
          supportsRevert: false,
          supportsReview: false,
          supportsStructuredDiff: false,
          supportsUsageTelemetry: false,
          supportsInteractiveApproval: true,
          supportsElicitation: true,
          supportsNativeResume: true,
          supportsExternalSessions: true,
          supportsExternalPreview: true,
          supportsImageAttachments: false,
          models: ["gemini-2.5-pro", "gemini-2.5-flash"],
          defaultModel: "gemini-2.5-pro",
          permissionModes: [
            {
              id: "ask",
              label: "受控审批",
              description: "高危工具需人工批准",
              dangerous: false,
            },
            {
              id: "auto-edit",
              label: "自动编辑",
              description: "允许自动修改工作区文件",
              dangerous: true,
            },
          ],
          defaultPermissionMode: "ask",
          optionDescriptors: [],
        },
        model: "gemini-2.5-pro",
        permissionMode: "ask",
        gitBranch: "main",
        isWorktree: false,
        worktreeCleaned: false,
      },
      {
        sessionId: "sess-no-effort",
        workspacePath: "D:/Workspace/Auriga",
        harnessId: "acp-basic",
        title: "无推理强度能力会话",
        generation: PREVIEW_GEN,
        isRunning: false,
        pendingApprovals: 0,
        queuedInputs: 0,
        archived: false,
        capabilities: NO_EFFORT_CAPABILITIES,
        model: "acp-default-model",
        permissionMode: "ask",
        gitBranch: "main",
        isWorktree: false,
        worktreeCleaned: false,
      },
    ];
    mock.host.setSessionsSummary(withAgy);
    setBaseSessions(withAgy);
    store.setIncludeArchived(true);
    store.setConnected(PREVIEW_NODE_ID, "local_owner");
    store.setSessions(withAgy);
    store.selectSession("sess-alpha");
    await refreshWorkspaceFiles("sess-alpha");
    setReady(true);
  };

  onMount(() => {
    if (typeof document !== "undefined") {
      applyDesktopThemeAttributes(document.documentElement, platform(), theme());
    }
    void loadInitialPreviewState();

    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        const topActiveTier = escapeStack.snapshot().find((item) => item.active)?.tier;
        if (hasExpandedExternalPopperLayer() && topActiveTier !== "floating_menu") {
          return;
        }
        escapeStack.handleKeyDown(event);
      }
    };
    window.addEventListener("keydown", onKeyDown, { capture: true });
    onCleanup(() => {
      window.removeEventListener("keydown", onKeyDown, { capture: true });
      filesSeq++;
      mock.transport.dispose();
    });

    if (typeof window !== "undefined") {
      const readMetrics = (): ComposerPreviewMetrics =>
        untrack(() => {
          const logs = commandLog();
          return {
            scenario: scenario(),
            turnPhase: turnPhase(),
            commandCount: logs.length,
            steerCount: logs.filter((c) => c.action === "session_steer").length,
            cancelCount: logs.filter((c) => c.action === "session_cancel").length,
            configUpdateCount: logs.filter((c) => c.action === "session_config_update").length,
            unarchiveCount: logs.filter((c) => c.action === "session_archive").length,
            blobReleaseCount: logs.filter((c) => c.action === "blob_lease_release").length,
            releasedBlobIds: mock.host.getReleasedBlobIds(),
            lastCommand: logs[logs.length - 1] ?? null,
            commands: logs,
            forkEvents: forkEvents(),
            openedFileRefs: openedFileRefs(),
          };
        });
      window.__aurigaComposerPreviewMetrics = readMetrics;
    }
  });

  createEffect(() => {
    if (typeof document !== "undefined") {
      applyDesktopThemeAttributes(document.documentElement, platform(), theme());
    }
  });

  const applyTurnPhase = (next: PreviewTurnPhase) => {
    setTurnPhase(next);
    const sid = untrack(() => activeSession()?.sessionId);
    if (sid) {
      updateLocalSession(sid, (s) => ({
        ...s,
        isRunning: next === "running",
        pendingApprovals: next === "blocked" ? 1 : 0,
      }));
    }
  };

  const applyScenario = (next: PreviewScenarioId) => {
    setScenario(next);
    setReadonlyForce(next === "readonly");
    setOfflineForce(next === "offline");

    if (next === "external_preview") {
      store.openExternalPreviewThread({
        nodeId: PREVIEW_NODE_ID,
        harnessId: "codex",
        nativeSessionId: "ext-native-100",
        workspacePath: "D:/Workspace/Auriga",
        title: "外部原生历史预览会话",
        items: [{ kind: "user_prompt", text: "历史上下文", isComplete: true }],
        truncated: false,
      });
      setTurnPhase("idle");
      return;
    }

    store.clearExternalPreviewThread();
    const targetSessionId =
      next === "agy"
        ? "sess-agy"
        : next === "no_effort"
          ? "sess-no-effort"
          : next === "pi"
            ? "sess-beta"
            : next === "archived"
              ? "sess-archived"
              : "sess-alpha";
    store.selectSession(targetSessionId);
    const phase = untrack(() => turnPhase());
    updateLocalSession(targetSessionId, (s) => ({
      ...s,
      isRunning: phase === "running",
      pendingApprovals: phase === "blocked" ? 1 : 0,
    }));
  };

  const activeSession = createMemo<SessionSummary | null>(() => {
    const sid = store.state.selectedSessionId;
    return baseSessions().find((s) => s.sessionId === sid) ?? baseSessions()[0] ?? null;
  });

  const activeScopeKey = createMemo(() => {
    const ext = store.state.externalPreviewThread;
    if (ext) return ext.key;
    const sid = activeSession()?.sessionId ?? "sess-alpha";
    return makeSessionKey(PREVIEW_NODE_ID, sid);
  });

  const activeDraft = createMemo(() => store.getComposerDraft(activeScopeKey()));

  const activeCapabilities = createMemo<HarnessCapabilities>(() => {
    if (store.state.externalPreviewThread) {
      return baseSessions()[0]?.capabilities ?? NO_EFFORT_CAPABILITIES;
    }
    return activeSession()?.capabilities ?? NO_EFFORT_CAPABILITIES;
  });

  const isActiveTurn = createMemo(
    () => !store.state.externalPreviewThread && turnPhase() !== "idle",
  );
  const isBlockedOnUser = createMemo(
    () => !store.state.externalPreviewThread && turnPhase() === "blocked",
  );
  const isArchived = createMemo(
    () => !store.state.externalPreviewThread && Boolean(activeSession()?.archived),
  );
  const effectiveConnected = createMemo(() => !offlineForce());
  const effectiveCanWrite = createMemo(
    () => !readonlyForce() && canWriteSessions(store.state.grantedScope),
  );

  const mergedWorkspaceFiles = createMemo<WorkspaceFileCandidate[]>(() => {
    const base = workspaceFiles();
    if (!injectDuplicateFiles()) {
      return [...base];
    }
    const existingPaths = new Set(base.map((f) => f.path));
    return [
      ...base,
      ...EXTRA_WORKSPACE_FIXTURES.filter((extra) => !existingPaths.has(extra.path)),
    ];
  });

  const updateLocalSession = (
    sessionId: string,
    updater: (cur: SessionSummary) => SessionSummary,
  ) => {
    const next = baseSessions().map((s) => (s.sessionId === sessionId ? updater(s) : s));
    setBaseSessions(next);
    mock.host.setSessionsSummary(next);
    store.setSessions(next);
  };

  const handleEnsureWorkspaceFiles = () => {
    const sid = untrack(() => activeSession()?.sessionId);
    if (sid && untrack(() => workspaceFiles().length) === 0) {
      void refreshWorkspaceFiles(sid);
    }
  };

  const handleUploadAttachment = (file: File): PendingAttachmentChip => {
    if (!untrack(() => effectiveConnected()) || !untrack(() => effectiveCanWrite())) {
      throw new Error("当前节点离线或处于只读权限，禁止上传附件租约");
    }
    const chip: PendingAttachmentChip = {
      blobId: `blob-preview-${++blobSeq}`,
      name: file.name,
      mediaType: file.type || "application/octet-stream",
      byteLen: file.size,
    };
    store.addPendingAttachment(chip, untrack(() => activeScopeKey()));
    return chip;
  };

  const handleChangeModel = async (nextModel: string) => {
    const sid = untrack(() => activeSession()?.sessionId);
    if (!sid) return;
    const updated = await mock.transport.sendCommand(
      nextRequestId(),
      "session_config_update",
      { sessionId: sid, model: nextModel, permissionMode: null },
    );
    updateLocalSession(sid, () => updated);
    appendLog("session_config_update", { sessionId: sid, model: nextModel });
  };

  const handleChangePermissionMode = async (nextPermId: string) => {
    const sid = untrack(() => activeSession()?.sessionId);
    if (!sid) return;
    const updated = await mock.transport.sendCommand(
      nextRequestId(),
      "session_config_update",
      { sessionId: sid, model: null, permissionMode: nextPermId },
    );
    updateLocalSession(sid, () => updated);
    appendLog("session_config_update", { sessionId: sid, permissionMode: nextPermId });
  };

  const handleSendPrompt = async (payload: OutboundComposerPrompt) => {
    const sid = untrack(() => activeSession()?.sessionId);
    const scope = untrack(() => activeScopeKey());
    const activeNow = untrack(() => isActiveTurn());
    if (!sid) return;
    await mock.transport.sendCommand(nextRequestId(), "session_prompt", {
      sessionId: sid,
      text: payload.text,
      attachmentBlobIds: payload.attachmentBlobIds,
      effort: payload.effort,
    });
    if (activeNow) {
      setQueuedItems((prev) => [
        ...prev,
        {
          id: `q-${prev.length + 1}`,
          text: payload.text,
          attachmentCount: payload.attachmentBlobIds.length,
        },
      ]);
    }
    store.consumeComposerDraft(scope);
    appendLog("session_prompt", {
      sessionId: sid,
      text: payload.text,
      attachmentBlobIds: payload.attachmentBlobIds,
      effort: payload.effort,
      queued: activeNow,
    });
  };

  const handleSteerPrompt = async (payload: OutboundComposerPrompt) => {
    const sid = untrack(() => activeSession()?.sessionId);
    const scope = untrack(() => activeScopeKey());
    if (!sid) return;
    await mock.transport.sendCommand(nextRequestId(), "session_steer", {
      sessionId: sid,
      text: payload.text,
      attachmentBlobIds: payload.attachmentBlobIds,
    });
    store.consumeComposerDraft(scope);
    appendLog("session_steer", {
      sessionId: sid,
      text: payload.text,
      attachmentBlobIds: payload.attachmentBlobIds,
      effort: payload.effort,
    });
  };

  const handleCancelRun = async () => {
    const sid = untrack(() => activeSession()?.sessionId);
    if (!sid) return;
    await mock.transport.sendCommand(nextRequestId(), "session_cancel", {
      sessionId: sid,
    });
    setQueuedItems([]);
    applyTurnPhase("idle");
    appendLog("session_cancel", { sessionId: sid });
  };

  const handleUnarchive = async () => {
    const sid = untrack(() => activeSession()?.sessionId);
    if (!sid) return;
    await mock.transport.sendCommand(nextRequestId(), "session_archive", {
      sessionId: sid,
      archived: false,
      cleanupWorktree: false,
    });
    updateLocalSession(sid, (cur) => ({ ...cur, archived: false }));
    appendLog("session_archive", {
      sessionId: sid,
      archived: false,
      cleanupWorktree: false,
    });
  };

  const handleRegisterExternal = async () => {
    const ext = store.state.externalPreviewThread;
    if (!ext) return;
    const res = await mock.transport.sendCommand(
      nextRequestId(),
      "external_session_prompt",
      {
        workspacePath: ext.workspacePath,
        harnessId: ext.harnessId,
        nativeSessionId: ext.nativeSessionId,
        title: ext.title,
        text: null,
        attachmentBlobIds: [],
        effort: null,
      },
    );
    appendLog("external_session_prompt", {
      mode: "register_only",
      textIsNull: true,
      effort: null,
      attachmentCount: 0,
    });
    if (res.sessionId) {
      const listRes = await mock.transport.sendCommand(
        nextRequestId(),
        "session_list",
        { includeArchived: true },
      );
      setBaseSessions(listRes.sessions);
      store.setSessions(listRes.sessions);
      store.adoptExternalPreviewThread(res.sessionId);
      setScenario("codex");
    }
  };

  const handleSendExternal = async (payload: OutboundComposerPrompt) => {
    const ext = store.state.externalPreviewThread;
    const scope = untrack(() => activeScopeKey());
    if (!ext) return;
    const res = await mock.transport.sendCommand(
      nextRequestId(),
      "external_session_prompt",
      {
        workspacePath: ext.workspacePath,
        harnessId: ext.harnessId,
        nativeSessionId: ext.nativeSessionId,
        title: ext.title,
        text: payload.text,
        attachmentBlobIds: payload.attachmentBlobIds,
        effort: payload.effort,
      },
    );
    store.consumeComposerDraft(scope);
    appendLog("external_session_prompt", {
      mode: "send_and_adopt",
      text: payload.text,
      effort: payload.effort,
      attachmentBlobIds: payload.attachmentBlobIds,
    });
    if (res.sessionId) {
      const listRes = await mock.transport.sendCommand(
        nextRequestId(),
        "session_list",
        { includeArchived: true },
      );
      setBaseSessions(listRes.sessions);
      store.setSessions(listRes.sessions);
      store.adoptExternalPreviewThread(res.sessionId);
      setScenario("codex");
    }
  };

  return (
    <EscapeStackProvider stack={escapeStack}>
      <div
        class="awc-preview-page"
        data-testid="composer-preview-page"
        data-ready={ready() ? "true" : "false"}
      >
        <div class="awc-preview-controls" data-testid="composer-preview-controls">
          <div class="awc-preview-group">
            <span>场景：</span>
            <For each={SCENARIO_BUTTONS}>
              {(entry) => (
                <button
                  type="button"
                  class="awc-preview-chip-btn"
                  data-active={scenario() === entry[0] ? "true" : "false"}
                  data-testid={`preview-scenario-${entry[0]}`}
                  onClick={() => applyScenario(entry[0])}
                >
                  {entry[1]}
                </button>
              )}
            </For>
          </div>

          <div class="awc-preview-group">
            <span>回合：</span>
            <For each={TURN_BUTTONS}>
              {(p) => (
                <button
                  type="button"
                  class="awc-preview-chip-btn"
                  data-active={turnPhase() === p ? "true" : "false"}
                  data-testid={`preview-turn-${p}`}
                  onClick={() => applyTurnPhase(p)}
                >
                  {p}
                </button>
              )}
            </For>
          </div>

          <div class="awc-preview-group">
            <span>任务条：</span>
            <For each={PLAN_BUTTONS}>
              {(m) => (
                <button
                  type="button"
                  class="awc-preview-chip-btn"
                  data-active={planMode() === m ? "true" : "false"}
                  data-testid={`preview-plan-${m}`}
                  onClick={() => setPlanMode(m)}
                >
                  {m}
                </button>
              )}
            </For>
          </div>

          <div class="awc-preview-group">
            <span>主题：</span>
            <For each={THEME_SCHEMES}>
              {(t) => (
                <button
                  type="button"
                  class="awc-preview-chip-btn"
                  data-active={theme() === t ? "true" : "false"}
                  data-testid={`preview-theme-${t}`}
                  onClick={() => setTheme(t)}
                >
                  {t}
                </button>
              )}
            </For>
          </div>

          <div class="awc-preview-group">
            <span>平台：</span>
            <For each={PLATFORM_BUTTONS}>
              {(plat) => (
                <button
                  type="button"
                  class="awc-preview-chip-btn"
                  data-active={platform() === plat ? "true" : "false"}
                  data-testid={`preview-platform-${plat}`}
                  onClick={() => setPlatform(plat)}
                >
                  {plat}
                </button>
              )}
            </For>
          </div>

          <div class="awc-preview-group">
            <span>列宽：</span>
            <For each={WIDTH_BUTTONS}>
              {(w) => (
                <button
                  type="button"
                  class="awc-preview-chip-btn"
                  data-active={stageWidth() === w ? "true" : "false"}
                  data-testid={`preview-width-${w}`}
                  onClick={() => setStageWidth(w)}
                >
                  {w === "720" ? "720px列宽" : "自适应窄宽"}
                </button>
              )}
            </For>
          </div>

          <div class="awc-preview-group">
            <button
              type="button"
              class="awc-preview-chip-btn"
              data-testid="preview-programmatic-focus-btn"
              onClick={() => focusHandle()?.focusProgrammatically()}
            >
              程序自动聚焦
            </button>
            <button
              type="button"
              class="awc-preview-chip-btn"
              data-active={injectDuplicateFiles() ? "true" : "false"}
              data-testid="preview-toggle-dup-files-btn"
              onClick={() => setInjectDuplicateFiles((prev) => !prev)}
            >
              Monorepo同名夹具
            </button>
          </div>
        </div>

        <div class="awc-preview-stage" data-width={stageWidth()} data-testid="composer-preview-stage">
          <div class="awc-preview-metrics" data-testid="preview-metrics">
            commands={commandLog().length} | steer=
            {commandLog().filter((c) => c.action === "session_steer").length} | cancel=
            {commandLog().filter((c) => c.action === "session_cancel").length} | config=
            {commandLog().filter((c) => c.action === "session_config_update").length} | unarchive=
            {commandLog().filter((c) => c.action === "session_archive").length} | blobRelease=
            {commandLog().filter((c) => c.action === "blob_lease_release").length} | last=
            {commandLog()[commandLog().length - 1]?.action ?? "none"}
          </div>

          <ComposerDock
            scopeKey={activeScopeKey()}
            nodeId={PREVIEW_NODE_ID}
            sessionId={
              store.state.externalPreviewThread ? null : (activeSession()?.sessionId ?? null)
            }
            platform={platform()}
            nodeLabel="本机宿主"
            nodeConnected={effectiveConnected()}
            isRemoteNode={false}
            disconnectCategory={effectiveConnected() ? null : "network_unreachable"}
            canWrite={effectiveCanWrite()}
            archived={isArchived()}
            isRunning={turnPhase() === "running"}
            activeTurn={isActiveTurn()}
            blockedOnUser={isBlockedOnUser()}
            isExternalPreview={Boolean(store.state.externalPreviewThread)}
            harnessId={
              store.state.externalPreviewThread?.harnessId ??
              activeSession()?.harnessId ??
              "codex"
            }
            capabilities={activeCapabilities()}
            enabledHarnesses={ENABLED_HARNESSES}
            currentModel={activeSession()?.model}
            currentPermissionModeId={activeSession()?.permissionMode}
            planChecklist={buildPlanChecklist(planMode())}
            queuedCount={queuedItems().length}
            queuedItems={queuedItems()}
            draftText={activeDraft().text}
            mentions={activeDraft().mentions}
            attachments={activeDraft().pendingAttachments}
            workspaceFiles={mergedWorkspaceFiles()}
            onEnsureWorkspaceFiles={handleEnsureWorkspaceFiles}
            onOpenFileRef={(refPath) => {
              setOpenedFileRefs((prev) => [...prev, refPath]);
            }}
            onDraftTextChange={(nextText) => store.setDraftText(nextText, activeScopeKey())}
            onAddMention={(chip) => store.addMentionChip(chip, activeScopeKey())}
            onRemoveMention={(path) => store.removeMentionChip(path, activeScopeKey())}
            onUploadAttachment={handleUploadAttachment}
            onRemoveAttachment={(blobId) => store.removePendingAttachment(blobId, activeScopeKey())}
            onChangeModel={handleChangeModel}
            onChangePermissionMode={handleChangePermissionMode}
            onSendPrompt={handleSendPrompt}
            onSteerPrompt={handleSteerPrompt}
            onCancelRun={handleCancelRun}
            onUnarchive={handleUnarchive}
            onRegisterExternal={handleRegisterExternal}
            onSendExternal={handleSendExternal}
            onReconnectNode={() => {
              setOfflineForce(false);
              setScenario("codex");
              appendLog("reconnect_probe", { nodeId: PREVIEW_NODE_ID });
            }}
            onForkSameDriver={() => {
              setForkEvents((prev) => [...prev, `same:${activeSession()?.sessionId ?? ""}`]);
            }}
            onLaunchCrossDriverWorktree={(targetHarnessId) => {
              setForkEvents((prev) => [...prev, `cross:${targetHarnessId}`]);
            }}
            onOpenHarnessSettings={() => {
              setForkEvents((prev) => [...prev, "settings:harness"]);
            }}
            onRegisterFocusHandle={(h) => setFocusHandle(h)}
          />
        </div>

        <Show when={forkEvents().length > 0 || openedFileRefs().length > 0}>
          <div class="awc-preview-metrics" data-testid="preview-side-callbacks">
            forks={forkEvents().join(",") || "none"} | openedRefs={openedFileRefs().join(",") || "none"}
          </div>
        </Show>
      </div>
    </EscapeStackProvider>
  );
}
