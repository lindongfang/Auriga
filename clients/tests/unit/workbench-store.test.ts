import { describe, expect, it } from "vitest";
import {
  FrameSessionTransport,
  PROTOCOL_VERSION,
  applyStreamDelta,
  applySubagentsList,
  createEmptySessionTimeline,
  makeSessionKey,
  type ClientFrame,
  type ElicitationCardPayload,
  type HarnessCapabilities,
  type RawFrameChannel,
  type ServerFrame,
  type SessionSummary,
  type TimelineDelta,
  type TimelineGenerationToken,
} from "@auriga/contract-client";
import {
  canKeepActiveThreadPinned,
  canManageHost,
  canReadSessions,
  canWriteSessions,
  computeThreadLifecycleStatus,
  createWorkbenchStore,
  hasLiveRunningWork,
  isThreadActiveTurn,
  isThreadBlockedOnUser,
  makeExternalPreviewKey,
  matchesSidebarFilter,
  type BlobLeaseReleaseReason,
} from "../../apps/desktop/src/workbench/workbench-store.js";
import {
  createMockWorkbenchTransport,
  parseMockScopeFromSearch,
} from "../../apps/desktop/src/workbench/mock-transport.js";

const GEN1 = "gen-test-1" as TimelineGenerationToken;

const EMPTY_CAPS: HarnessCapabilities = {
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
  permissionModes: [],
  optionDescriptors: [],
};

function makeSummary(
  sessionId: string,
  overrides: Partial<SessionSummary> = {},
): SessionSummary {
  return {
    sessionId,
    workspacePath: "D:/Workspace/Test",
    harnessId: "codex",
    title: sessionId,
    generation: GEN1,
    isRunning: false,
    pendingApprovals: 0,
    queuedInputs: 0,
    archived: false,
    capabilities: EMPTY_CAPS,
    isWorktree: false,
    worktreeCleaned: false,
    ...overrides,
  };
}

function makeElicitation(
  elicitationId: string,
  status: ElicitationCardPayload["status"],
  subagentSessionId: string | null = null,
): ElicitationCardPayload {
  return {
    elicitationId,
    status,
    allowCustomInput: true,
    subagentSessionId,
    submittedAnswer:
      status === "submitted"
        ? { answers: [{ questionId: "q1", selectedOptionIds: ["o1"] }], customNote: null }
        : null,
    questions: [
      {
        id: "q1",
        shortStem: "确认",
        prompt: "请选择分支策略",
        multiSelect: false,
        options: [{ id: "o1", label: "Worktree", description: null, recommended: true }],
      },
    ],
  };
}

function makeHello() {
  return {
    protocolVersion: PROTOCOL_VERSION,
    productVersion: "0.1.0",
    clientKind: "local_workbench" as const,
    features: ["cursor_stream", "sessions_summary"],
  };
}

function createRemoteNodeTransport(
  host: ReturnType<typeof createMockWorkbenchTransport>["host"],
  targetNodeId: string,
): FrameSessionTransport {
  const bridge = host.createBridgeTestControl();
  const listeners = new Set<(f: ServerFrame) => void>();
  bridge.subscribeRemoteServerFrame?.((ev) => {
    if (ev.nodeId === targetNodeId) {
      for (const l of listeners) {
        l(ev.frame);
      }
    }
  });
  const channel: RawFrameChannel = {
    preAuthorizedWelcome: async () => ({
      nodeId: targetNodeId,
      protocolVersion: PROTOCOL_VERSION,
      productVersion: "0.1.0",
      grantedScope:
        targetNodeId === "remote-notify-2" ? "remote_notifier" : "remote_client",
      acceptedFeatures: ["cursor_stream", "sessions_summary"],
    }),
    async send(frame: ClientFrame) {
      await bridge.onSendRemoteFrame?.(targetNodeId, frame);
    },
    onFrame(handler) {
      listeners.add(handler);
      return () => listeners.delete(handler);
    },
  };
  return new FrameSessionTransport(channel);
}

describe("WP2 workbench permissions, reconnect state & mock scope parser", () => {
  it("严格区分会话读取、会话写入与宿主管理三元权限矩阵", () => {
    expect(canReadSessions("local_owner")).toBe(true);
    expect(canReadSessions("remote_client")).toBe(true);
    expect(canReadSessions("local_admin")).toBe(false);
    expect(canReadSessions("remote_notifier")).toBe(false);
    expect(canReadSessions("unknown")).toBe(false);

    expect(canWriteSessions("local_owner")).toBe(true);
    expect(canWriteSessions("remote_client")).toBe(true);
    expect(canWriteSessions("local_admin")).toBe(false);
    expect(canWriteSessions("remote_notifier")).toBe(false);
    expect(canWriteSessions("unknown")).toBe(false);

    expect(canManageHost("local_owner")).toBe(true);
    expect(canManageHost("local_admin")).toBe(true);
    expect(canManageHost("remote_client")).toBe(false);
    expect(canManageHost("remote_notifier")).toBe(false);
    expect(canManageHost("unknown")).toBe(false);
  });

  it("resetForReconnect 复位连接状态与错误提示同时保留 selectedSessionId", () => {
    const store = createWorkbenchStore();
    store.setConnected("node-1", "local_owner");
    store.selectSession("sess-alpha");
    store.setDisconnected("daemon exited");
    store.setStatusBanner("old error");
    store.setHostStatus({
      nodeId: "node-1",
      protocolVersion: 1,
      productVersion: "0.1.0",
      activeSessions: 2,
      remoteGatewayEnabled: false,
      keyProtection: "os_protected_user_store",
      trustTamperedCount: 0,
      effectiveLogLevel: "info",
      logLevelElevated: false,
    });

    store.resetForReconnect();
    expect(store.state.connected).toBe(false);
    expect(store.state.disconnectReason).toBeNull();
    expect(store.state.statusBanner).toBeNull();
    expect(store.state.hostStatus).toBeNull();
    expect(store.state.selectedSessionId).toBe("sess-alpha");
  });

  it("正确解析预览 URL 中的 scope 查询参数", () => {
    expect(parseMockScopeFromSearch("")).toBe("local_owner");
    expect(parseMockScopeFromSearch("?scope=local_admin")).toBe("local_admin");
    expect(parseMockScopeFromSearch("?scope=remote_notifier")).toBe("remote_notifier");
    expect(parseMockScopeFromSearch("?scope=invalid")).toBe("local_owner");
  });
});

describe("WKBN-022: 状态机闭环、筛选防跳台、复合键草稿/租约隔离、零落库外部预览与 Mock 契约", () => {
  it("活跃回合状态机严格经历 question -> running -> approval -> done 收敛且空会话为 idle", () => {
    const idleSummary = makeSummary("s-life");
    const emptyTl = createEmptySessionTimeline("n1", "s-life", GEN1);
    expect(hasLiveRunningWork(idleSummary, emptyTl)).toBe(false);
    expect(isThreadBlockedOnUser(idleSummary, emptyTl)).toBe(false);
    expect(isThreadActiveTurn(idleSummary, emptyTl)).toBe(false);
    expect(computeThreadLifecycleStatus(idleSummary, emptyTl)).toBe("idle");

    // 时间线未载入时，回退参考 summary.pendingApprovals
    expect(
      isThreadBlockedOnUser(makeSummary("s-life", { pendingApprovals: 1 }), emptyTl),
    ).toBe(true);
    expect(
      computeThreadLifecycleStatus(makeSummary("s-life", { pendingApprovals: 1 }), emptyTl),
    ).toBe("approval");

    // 1. 待决提问 -> question
    let tl = applyStreamDelta(emptyTl, {
      streamId: "s-life",
      stamp: { generation: GEN1, eventSeq: 1, anchorSeq: 1 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "elicit-1",
        kind: "elicitation_card",
        turnIndex: 0,
        isComplete: false,
        textDelta: "请选择",
        subagentSessionId: null,
        elicitationCard: makeElicitation("el-1", "pending"),
      },
    });
    expect(hasLiveRunningWork(idleSummary, tl)).toBe(false);
    expect(isThreadBlockedOnUser(idleSummary, tl)).toBe(true);
    expect(isThreadActiveTurn(idleSummary, tl)).toBe(true);
    expect(computeThreadLifecycleStatus(idleSummary, tl)).toBe("question");

    // 2. 提问提交完结 + 工具/正文流式运行 -> running
    tl = applyStreamDelta(tl, {
      streamId: "s-life",
      stamp: { generation: GEN1, eventSeq: 2, anchorSeq: 1 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "elicit-1",
        kind: "elicitation_card",
        turnIndex: 0,
        isComplete: true,
        textDelta: "已提交",
        subagentSessionId: null,
        elicitationCard: makeElicitation("el-1", "submitted"),
      },
    });
    tl = applyStreamDelta(tl, {
      streamId: "s-life",
      stamp: { generation: GEN1, eventSeq: 3, anchorSeq: 2 },
      mergeMode: "append",
      coalesced: false,
      delta: {
        itemKey: "msg-live",
        kind: "assistant_message",
        turnIndex: 0,
        isComplete: false,
        textDelta: "正在执行...",
        subagentSessionId: null,
      },
    });
    expect(hasLiveRunningWork(idleSummary, tl)).toBe(true);
    expect(isThreadBlockedOnUser(idleSummary, tl)).toBe(false);
    expect(computeThreadLifecycleStatus(idleSummary, tl)).toBe("running");

    // 3. 子/孙层出现待决审批（即使仍在运行）-> approval
    tl = applySubagentsList(tl, {
      sessionId: "s-life",
      generation: GEN1,
      subagents: [
        {
          delegationId: "d1",
          subagentSessionId: "sub-1",
          parentSessionId: "s-life",
          parentAnchorSeq: 2,
          parentTurnIndex: 0,
          title: "sub",
          status: "running",
          hasHistory: true,
        },
      ],
    });
    tl = applyStreamDelta(tl, {
      streamId: "s-life",
      stamp: { generation: GEN1, eventSeq: 4, anchorSeq: 1 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "sub-appr",
        kind: "approval_card",
        turnIndex: 0,
        isComplete: false,
        textDelta: "审批",
        subagentSessionId: "sub-1",
        approvalCard: {
          approvalId: "appr-sub",
          toolCallId: "tc-1",
          toolName: "bash",
          status: "pending",
          selectedOptionId: null,
          options: [],
          subagentSessionId: "sub-1",
        },
      },
    });
    expect(computeThreadLifecycleStatus(idleSummary, tl)).toBe("approval");

    // 4. 全部门禁裁决且主/子时间线与子代理收敛完结 -> done（不再死锁在 running）
    tl = applyStreamDelta(tl, {
      streamId: "s-life",
      stamp: { generation: GEN1, eventSeq: 5, anchorSeq: 1 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "sub-appr",
        kind: "approval_card",
        turnIndex: 0,
        isComplete: true,
        textDelta: "已批准",
        subagentSessionId: "sub-1",
        approvalCard: {
          approvalId: "appr-sub",
          toolCallId: "tc-1",
          toolName: "bash",
          status: "approved",
          selectedOptionId: "allow_once",
          options: [],
          subagentSessionId: "sub-1",
        },
      },
    });
    tl = applyStreamDelta(tl, {
      streamId: "s-life",
      stamp: { generation: GEN1, eventSeq: 6, anchorSeq: 2 },
      mergeMode: "append",
      coalesced: false,
      delta: {
        itemKey: "msg-live",
        kind: "assistant_message",
        turnIndex: 0,
        isComplete: true,
        textDelta: " 完成",
        subagentSessionId: null,
      },
    });
    tl = applySubagentsList(tl, {
      sessionId: "s-life",
      generation: GEN1,
      subagents: [
        {
          delegationId: "d1",
          subagentSessionId: "sub-1",
          parentSessionId: "s-life",
          parentAnchorSeq: 2,
          parentTurnIndex: 0,
          title: "sub",
          status: "completed",
          hasHistory: true,
        },
      ],
    });
    expect(hasLiveRunningWork(idleSummary, tl)).toBe(false);
    expect(isThreadBlockedOnUser(idleSummary, tl)).toBe(false);
    expect(isThreadActiveTurn(idleSummary, tl)).toBe(false);
    expect(computeThreadLifecycleStatus(idleSummary, tl)).toBe("done");

    // 5. F02-ID-R1-01 回归：主时间线已加载且无待决审批、折叠子会话未加载进 subagentTimelines 但 summary.pendingApprovals > 0
    const mainLoadedNoPending = applyStreamDelta(emptyTl, {
      streamId: "s-life",
      stamp: { generation: GEN1, eventSeq: 10, anchorSeq: 1 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "main-msg-1",
        kind: "assistant_message",
        turnIndex: 0,
        isComplete: true,
        textDelta: "已委派子代理执行",
        subagentSessionId: null,
      },
    });
    const summaryWithCollapsedApproval = makeSummary("s-life", { pendingApprovals: 2 });
    expect(Object.keys(mainLoadedNoPending.subagentTimelines)).toEqual([]);
    expect(isThreadBlockedOnUser(summaryWithCollapsedApproval, mainLoadedNoPending)).toBe(true);
    expect(
      computeThreadLifecycleStatus(summaryWithCollapsedApproval, mainLoadedNoPending),
    ).toBe("approval");

    // 当 summary.pendingApprovals 归零且无运行任务后收敛为 "done"
    const summaryCleared = makeSummary("s-life", { pendingApprovals: 0 });
    expect(isThreadBlockedOnUser(summaryCleared, mainLoadedNoPending)).toBe(false);
    expect(computeThreadLifecycleStatus(summaryCleared, mainLoadedNoPending)).toBe("done");
  });

  it("canKeepActiveThreadPinned 仅校验节点在线/范围/归档态防止画布跳台，仅主动 applySidebarFilter 时重选", () => {
    const store = createWorkbenchStore();
    store.setConnected("local-1", "local_owner");
    const sBlocked = makeSummary("s-blocked", { pendingApprovals: 1 });
    const sDone = makeSummary("s-done");
    const sArchived = makeSummary("s-arch", { archived: true });
    store.setSessions([sBlocked, sDone, sArchived], "local-1");
    store.selectSession("s-blocked", "local-1");

    // 校验纯函数 canKeepActiveThreadPinned 对 sessionNodeId 与 nodeScope 的约束
    expect(
      canKeepActiveThreadPinned(sBlocked, "local-1", true, "blocked", "all"),
    ).toBe(true);
    expect(
      canKeepActiveThreadPinned(sBlocked, "local-1", true, "blocked", "local-1"),
    ).toBe(true);
    expect(
      canKeepActiveThreadPinned(sBlocked, "local-1", true, "blocked", "remote-a"),
    ).toBe(false);
    expect(
      canKeepActiveThreadPinned(sBlocked, "local-1", false, "blocked", "all"),
    ).toBe(false);
    expect(
      canKeepActiveThreadPinned(sBlocked, "local-1", true, "archived", "all"),
    ).toBe(false);
    expect(
      canKeepActiveThreadPinned(sArchived, "local-1", true, "archived", "all"),
    ).toBe(true);

    // 主动筛选至 "blocked"：命中 s-blocked
    store.applySidebarFilter("blocked", "all");
    expect(store.state.selectedSessionId).toBe("s-blocked");
    expect(store.state.pinnedSessionKey).toBe(makeSessionKey("local-1", "s-blocked"));

    // 审批完成导致 s-blocked 从 approval -> running -> done（不再满足 "blocked" 筛选）
    store.mergeHistoryPage("local-1", {
      sessionId: "s-blocked",
      generation: GEN1,
      subagentSessionId: null,
      persistedWatermarkSeq: 2,
      hasWriteGap: false,
      nextCursorTurn: null,
      items: [
        {
          stamp: { generation: GEN1, eventSeq: 2, anchorSeq: 1 },
          turnIndex: 0,
          itemKey: "m1",
          kind: "assistant_message",
          mergeMode: "replace",
          isComplete: true,
          text: "审批已处理完结",
          subagentSessionId: null,
        },
      ],
    });
    store.setSessions(
      [makeSummary("s-blocked", { pendingApprovals: 0 }), sDone, sArchived],
      "local-1",
    );
    expect(store.getActiveThreadLifecycleStatus()).toBe("done");
    expect(
      matchesSidebarFilter(
        makeSummary("s-blocked", { pendingApprovals: 0 }),
        store.state.timelinesByKey[makeSessionKey("local-1", "s-blocked")],
        "local-1",
        "blocked",
        "all",
      ),
    ).toBe(false);
    // 非主动换筛选期间 canKeepActiveThreadPinned 仍为 true，画布锁定 s-blocked 不跳台
    expect(
      canKeepActiveThreadPinned(
        makeSummary("s-blocked", { pendingApprovals: 0 }),
        "local-1",
        true,
        "blocked",
        "all",
      ),
    ).toBe(true);
    expect(store.state.selectedSessionId).toBe("s-blocked");

    // 只有用户主动切换筛选或范围（例如切换到 running 或 archived）才重选会话
    store.applySidebarFilter("archived", "all");
    expect(store.state.selectedSessionId).toBe("s-arch");

    store.applySidebarFilter("running", "all");
    expect(store.state.selectedSessionId).toBeNull();
    expect(store.state.pinnedSessionKey).toBeNull();
  });

  it("复合键隔离草稿/引用芯片/附件且发送仅消费当前会话，四类清理按 nodeId 释放租约并孤立吸收同步/异步异常", async () => {
    const releasedCalls: Array<{
      readonly nodeId: string;
      readonly blobId: string;
      readonly reason: BlobLeaseReleaseReason;
    }> = [];
    let throwSyncFor: string | null = null;
    let rejectAsyncFor: string | null = null;

    const store = createWorkbenchStore({
      releaseBlobLease(nodeId, blobId, reason) {
        releasedCalls.push({ nodeId, blobId, reason });
        if (throwSyncFor === blobId) {
          throw new Error(`sync boom for ${blobId}`);
        }
        if (rejectAsyncFor === blobId) {
          return Promise.reject(new Error(`async boom for ${blobId}`));
        }
      },
    });

    store.setConnected("local", "local_owner");
    store.setSessions([makeSummary("s1"), makeSummary("s2")], "local");
    store.upsertRemoteNodeSnapshot({
      nodeId: "remote-a",
      label: "Remote A",
      url: "https://10.0.0.9:8443",
      spkiSha256: "a".repeat(64),
      spkiGroupedFingerprint: "aaaa",
      status: "connected",
      grantedScope: "remote_client",
      acceptedFeatures: [],
      addedAtMs: 1,
      autoReconnectAttempts: 0,
      connectionGeneration: 1,
      pingSentCount: 0,
    });
    store.setSessions([makeSummary("s1")], "remote-a");

    // 1. 写入 local::s1、local::s2、remote-a::s1 独立草稿/引用/附件
    store.selectNodeAndSession("local", "s1");
    store.setDraftText("draft-local-s1");
    store.addMentionChip({ path: "src/a.ts" });
    store.addPendingAttachment({
      blobId: "blob-l1-a",
      name: "l1a.png",
      mediaType: "image/png",
      byteLen: 100,
    });
    store.addPendingAttachment({
      blobId: "blob-l1-b",
      name: "l1b.png",
      mediaType: "image/png",
      byteLen: 200,
    });
    expect(store.state.pendingAttachments.map((a) => a.blobId)).toEqual([
      "blob-l1-a",
      "blob-l1-b",
    ]);

    store.selectSession("s2", "local");
    store.setDraftText("draft-local-s2");
    store.addMentionChip({ path: "src/b.ts" });
    store.addPendingAttachment({
      blobId: "blob-l2-fail-sync",
      name: "l2a.txt",
      mediaType: "text/plain",
      byteLen: 50,
    });
    store.addPendingAttachment({
      blobId: "blob-l2-ok",
      name: "l2b.txt",
      mediaType: "text/plain",
      byteLen: 60,
    });

    store.selectNodeAndSession("remote-a", "s1");
    store.setDraftText("draft-remote-s1");
    store.addPendingAttachment({
      blobId: "blob-ra-1",
      name: "ra1.png",
      mediaType: "image/png",
      byteLen: 300,
    });
    store.addPendingAttachment({
      blobId: "blob-ra-2",
      name: "ra2.png",
      mediaType: "image/png",
      byteLen: 400,
    });

    // 来回切换校验零串台且绝不误清理原会话附件
    store.switchActiveNode("local");
    store.selectSession("s1", "local");
    expect(store.getComposerDraft().text).toBe("draft-local-s1");
    expect(store.getComposerDraft().mentions.map((m) => m.path)).toEqual(["src/a.ts"]);
    expect(store.state.pendingAttachments.map((a) => a.blobId)).toEqual([
      "blob-l1-a",
      "blob-l1-b",
    ]);
    expect(releasedCalls).toHaveLength(0);

    // 清理场景 ①：移除单个未发附件 -> "remove_attachment"
    store.removePendingAttachment("blob-l1-a");
    expect(store.state.pendingAttachments.map((a) => a.blobId)).toEqual(["blob-l1-b"]);
    expect(releasedCalls).toEqual([
      { nodeId: "local", blobId: "blob-l1-a", reason: "remove_attachment" },
    ]);

    // 发送消费仅清除当前 local::s1，不触发 releaseBlobLease，且不动 local::s2 与 remote-a::s1
    const consumed = store.consumeComposerDraft();
    expect(consumed.text).toBe("draft-local-s1");
    expect(consumed.mentions.map((m) => m.path)).toEqual(["src/a.ts"]);
    expect(consumed.pendingAttachments.map((a) => a.blobId)).toEqual(["blob-l1-b"]);
    expect(store.state.pendingAttachments).toEqual([]);
    expect(store.getComposerDraft(makeSessionKey("local", "s2")).text).toBe("draft-local-s2");
    expect(store.getComposerDraft(makeSessionKey("remote-a", "s1")).text).toBe(
      "draft-remote-s1",
    );

    // 清理场景 ②：session_delete_hard（第 1 个 blobId 同步 throw，第 2 个仍继续释放且本地清理完成）
    releasedCalls.length = 0;
    throwSyncFor = "blob-l2-fail-sync";
    store.removeSessionLocally("local", "s2");
    expect(releasedCalls).toEqual([
      { nodeId: "local", blobId: "blob-l2-fail-sync", reason: "session_delete_hard" },
      { nodeId: "local", blobId: "blob-l2-ok", reason: "session_delete_hard" },
    ]);
    expect(store.state.composerDraftsByKey[makeSessionKey("local", "s2")]).toBeUndefined();
    throwSyncFor = null;

    // 清理场景 ④：打开外部预览并添加附件，随后切回普通会话 -> "leave_external_preview"
    releasedCalls.length = 0;
    store.openExternalPreviewThread({
      nodeId: "remote-a",
      harnessId: "codex",
      nativeSessionId: "ext-99",
      workspacePath: "/srv/ws",
      title: "外部预览",
      items: [{ kind: "assistant_message", text: "hi", isComplete: true, subagentSessionId: null }],
      truncated: false,
    });
    const extKey = makeExternalPreviewKey("remote-a", "codex", "ext-99");
    expect(store.state.externalPreviewThread?.key).toBe(extKey);
    store.addPendingAttachment({
      blobId: "blob-ext-1",
      name: "ext.log",
      mediaType: "text/plain",
      byteLen: 12,
    });
    expect(store.state.pendingAttachments.map((a) => a.blobId)).toEqual(["blob-ext-1"]);
    store.selectSession("s1", "local");
    expect(store.state.externalPreviewThread).toBeNull();
    expect(releasedCalls).toEqual([
      { nodeId: "remote-a", blobId: "blob-ext-1", reason: "leave_external_preview" },
    ]);

    // 清理场景 ③：disconnectRemoteNode（第 1 个 blobId 异步 reject，同时置空归属该节点的外部预览）
    releasedCalls.length = 0;
    rejectAsyncFor = "blob-ra-1";
    store.openExternalPreviewThread({
      nodeId: "remote-a",
      harnessId: "codex",
      nativeSessionId: "ext-disc",
      workspacePath: "/srv/ws",
      items: [],
      truncated: false,
    });
    store.addPendingAttachment({
      blobId: "blob-ra-ext",
      name: "ext2.log",
      mediaType: "text/plain",
      byteLen: 20,
    });
    store.disconnectRemoteNode("remote-a", "manual");
    await Promise.resolve();
    expect(store.state.externalPreviewThread).toBeNull();
    expect(store.state.nodesById["remote-a"]?.connected).toBe(false);
    expect(store.state.composerDraftsByKey[makeSessionKey("remote-a", "s1")]).toBeUndefined();
    expect(
      releasedCalls.map((c) => [c.nodeId, c.blobId, c.reason]),
    ).toEqual([
      ["remote-a", "blob-ra-1", "remote_node_disconnect"],
      ["remote-a", "blob-ra-2", "remote_node_disconnect"],
      ["remote-a", "blob-ra-ext", "remote_node_disconnect"],
    ]);

    // removeRemoteNode -> "remote_node_remove"
    releasedCalls.length = 0;
    rejectAsyncFor = null;
    store.upsertRemoteNodeSnapshot({
      nodeId: "remote-b",
      label: "Remote B",
      url: "https://10.0.0.10:8443",
      spkiSha256: "b".repeat(64),
      spkiGroupedFingerprint: "bbbb",
      status: "connected",
      grantedScope: "remote_client",
      acceptedFeatures: [],
      addedAtMs: 1,
      autoReconnectAttempts: 0,
      connectionGeneration: 1,
      pingSentCount: 0,
    });
    store.setSessions([makeSummary("sb-1")], "remote-b");
    store.selectNodeAndSession("remote-b", "sb-1");
    store.addPendingAttachment({
      blobId: "blob-rb-1",
      name: "rb.png",
      mediaType: "image/png",
      byteLen: 50,
    });
    store.removeRemoteNode("remote-b");
    expect(store.state.nodesById["remote-b"]).toBeUndefined();
    expect(releasedCalls).toEqual([
      { nodeId: "remote-b", blobId: "blob-rb-1", reason: "remote_node_remove" },
    ]);
  });

  it("零落库外部预览不写入 sessions/timelinesByKey，adoptExternalPreviewThread 迁移草稿并删除 ext:: 键而不误释放租约", () => {
    const released: string[] = [];
    const store = createWorkbenchStore({
      releaseBlobLease: (_nid, blobId) => {
        released.push(blobId);
      },
    });
    store.setConnected("local-1", "local_owner");
    store.setSessions([makeSummary("s-existing")], "local-1");
    store.selectSession("s-existing", "local-1");

    const preview = store.openExternalPreviewThread({
      nodeId: "local-1",
      harnessId: "codex",
      nativeSessionId: "nat-1",
      workspacePath: "D:/Workspace/Test",
      title: "只读外部预览",
      items: [
        { kind: "user_prompt", text: "hello", isComplete: true, subagentSessionId: null },
      ],
      truncated: false,
    });
    expect(store.state.sessions.map((s) => s.sessionId)).toEqual(["s-existing"]);
    expect(store.state.nodesById["local-1"]?.sessions.map((s) => s.sessionId)).toEqual([
      "s-existing",
    ]);
    expect(Object.keys(store.state.timelinesByKey)).toEqual([]);

    store.setDraftText("来自外部预览的追问");
    store.addMentionChip({ path: "src/main.ts" });
    store.addPendingAttachment({
      blobId: "blob-adopt-1",
      name: "pic.png",
      mediaType: "image/png",
      byteLen: 88,
    });

    // 转正至新登记会话 s-adopted：迁入草稿与附件，删除 ext:: 键，零误发租约释放
    store.setSessions([makeSummary("s-existing"), makeSummary("s-adopted")], "local-1");
    store.adoptExternalPreviewThread("s-adopted");

    expect(store.state.externalPreviewThread).toBeNull();
    expect(store.state.selectedSessionId).toBe("s-adopted");
    expect(store.state.composerDraftsByKey[preview.key]).toBeUndefined();
    const adoptedDraft = store.getComposerDraft(makeSessionKey("local-1", "s-adopted"));
    expect(adoptedDraft.text).toBe("来自外部预览的追问");
    expect(adoptedDraft.mentions.map((m) => m.path)).toEqual(["src/main.ts"]);
    expect(adoptedDraft.pendingAttachments.map((a) => a.blobId)).toEqual(["blob-adopt-1"]);
    expect(store.state.pendingAttachments.map((a) => a.blobId)).toEqual(["blob-adopt-1"]);
    expect(released).toEqual([]);
  });

  it("mock-transport.ts 严格执行本机/远程权限矩阵、全部 C-01/C-02 新契约及三层子孙审批归属", async () => {
    const ownerMock = createMockWorkbenchTransport("local_owner", { multinode: true });
    await ownerMock.transport.handshake(makeHello());

    const adminMock = createMockWorkbenchTransport("local_admin");
    await adminMock.transport.handshake(makeHello());

    const remoteClientMock = createMockWorkbenchTransport("remote_client");
    await remoteClientMock.transport.handshake(makeHello());

    const notifierMock = createMockWorkbenchTransport("remote_notifier");
    await notifierMock.transport.handshake(makeHello());

    const gpuRemoteTransport = createRemoteNodeTransport(ownerMock.host, "remote-gpu-1");
    await gpuRemoteTransport.handshake(makeHello());

    const notifierRemoteTransport = createRemoteNodeTransport(
      ownerMock.host,
      "remote-notify-2",
    );
    await notifierRemoteTransport.handshake(makeHello());

    // 1. capabilities 差异化 models / defaultModel / permissionModes / defaultPermissionMode
    const cfgList = await ownerMock.transport.sendCommand("cfg-1", "harness_config_list", {});
    const codexItem = cfgList.harnesses.find((h) => h.harnessId === "codex");
    const agyItem = cfgList.harnesses.find((h) => h.harnessId === "agy");
    const piItem = cfgList.harnesses.find((h) => h.harnessId === "pi");
    expect(codexItem?.capabilities.models.length).toBeGreaterThan(0);
    expect(codexItem?.capabilities.defaultModel).toBe("gpt-5-codex");
    expect(codexItem?.capabilities.permissionModes.map((m) => m.id)).toContain(
      "workspace-write",
    );
    expect(agyItem?.capabilities.defaultModel).toBe("gemini-2.5-pro");
    expect(agyItem?.capabilities.permissionModes.map((m) => m.id)).toContain("auto-edit");
    expect(piItem?.capabilities.defaultModel).toBe("claude-sonnet-4");
    expect(piItem?.capabilities.permissionModes).toEqual([]);

    // 1b. Issue #350: 远程节点异构 Harness 配置脱敏查询与 session_create 能力校验隔离
    const gpuCfgList = await gpuRemoteTransport.sendCommand("gpu-cfg-1", "harness_config_list", {});
    const gpuCodex = gpuCfgList.harnesses.find((h) => h.harnessId === "codex");
    const gpuAgy = gpuCfgList.harnesses.find((h) => h.harnessId === "agy");
    expect(gpuCodex?.enabled).toBe(true);
    expect(gpuCodex?.customProgram).toBeNull();
    expect(gpuCodex?.detectedProgram).toBeNull();
    expect(gpuCodex?.capabilities.models).toEqual(["gpu-codex-v2", "gpu-codex-mini"]);
    expect(gpuCodex?.capabilities.permissionModes.map((m) => m.id)).toEqual([
      "remote-read-only",
      "remote-supervised",
    ]);
    expect(gpuAgy?.enabled).toBe(false);
    expect(gpuAgy?.detectedProgram).toBeNull();

    await expect(
      notifierRemoteTransport.sendCommand("not-cfg-1", "harness_config_list", {}),
    ).rejects.toMatchObject({ category: "unauthorized" });

    // 向 remote-gpu-1 提交禁用驱动 agy 或本机模型 gpt-5-codex 均被拒绝，提交远端合法参数成功
    await expect(
      gpuRemoteTransport.sendCommand("gpu-create-disabled", "session_create", {
        workspacePath: "/srv/gpu-train",
        harnessId: "agy",
        title: null,
        useWorktree: false,
      }),
    ).rejects.toMatchObject({ category: "capability_unsupported" });
    await expect(
      gpuRemoteTransport.sendCommand("gpu-create-cross-model", "session_create", {
        workspacePath: "/srv/gpu-train",
        harnessId: "codex",
        title: null,
        model: "gpt-5-codex",
        useWorktree: false,
      }),
    ).rejects.toMatchObject({ category: "invalid_request" });
    const gpuCreatedOk = await gpuRemoteTransport.sendCommand("gpu-create-ok", "session_create", {
      workspacePath: "/srv/gpu-train",
      harnessId: "codex",
      title: "GPU Valid Session",
      model: "gpu-codex-v2",
      permissionMode: "remote-read-only",
      useWorktree: false,
    });
    const readSummary = async (transport: typeof gpuRemoteTransport, requestId: string, sessionId: string) => {
      const list = await transport.sendCommand(requestId, "session_list", { includeArchived: true });
      const summary = list.sessions.find(item => item.sessionId === sessionId);
      if (!summary) throw new Error("missing session after receipt");
      return summary;
    };
    expect(gpuCreatedOk).not.toHaveProperty("capabilities");
    expect((await readSummary(gpuRemoteTransport, "gpu-created-list", gpuCreatedOk.sessionId)).capabilities.models).toEqual(["gpu-codex-v2", "gpu-codex-mini"]);

    // 2. 会话与工作区新契约：local_owner & remote_client (含 remote-gpu-1) 放行，local_admin & remote_notifier (含 remote-notify-2) 拦截
    for (const badTransport of [
      adminMock.transport,
      notifierMock.transport,
      notifierRemoteTransport,
    ]) {
      await expect(
        badTransport.sendCommand("u-hist", "session_history_page", {
          sessionId: "sess-alpha",
          generation: null,
          subagentSessionId: null,
          direction: "backward_from_latest",
          cursorTurn: null,
          turnsPerPage: 10,
        }),
      ).rejects.toMatchObject({ category: "unauthorized" });
      await expect(
        badTransport.sendCommand("u-sub", "session_subagents_list", {
          sessionId: "sess-alpha",
          generation: null,
          parentSessionId: null,
        }),
      ).rejects.toMatchObject({ category: "unauthorized" });
      await expect(
        badTransport.sendCommand("u-ren", "session_rename", {
          sessionId: "sess-alpha",
          title: "no",
        }),
      ).rejects.toMatchObject({ category: "unauthorized" });
      await expect(
        badTransport.sendCommand("u-cfg", "session_config_update", {
          sessionId: "sess-alpha",
          model: "o3",
        }),
      ).rejects.toMatchObject({ category: "unauthorized" });
      await expect(
        badTransport.sendCommand("u-fl", "workspace_files_list", {
          sessionId: "sess-alpha",
          changedOnly: false,
        }),
      ).rejects.toMatchObject({ category: "unauthorized" });
      await expect(
        badTransport.sendCommand("u-rf", "workspace_read_file", {
          sessionId: "sess-alpha",
          path: "src/app.ts",
          includeBase: false,
        }),
      ).rejects.toMatchObject({ category: "unauthorized" });
      await expect(
        badTransport.sendCommand("u-el", "elicitation_respond", {
          sessionId: "sess-alpha",
          elicitationId: "elicit-alpha-1",
          decision: { kind: "cancelled" },
        }),
      ).rejects.toMatchObject({ category: "unauthorized" });
      await expect(
        badTransport.sendCommand("u-bl", "blob_lease_release", { blobId: "blob-deny" }),
      ).rejects.toMatchObject({ category: "unauthorized" });
    }

    // 本机 local_owner 通道验证 session_rename / session_config_update / Worktree / fork / steer / review / revert
    const renamed = await ownerMock.transport.sendCommand("ow-ren", "session_rename", {
      sessionId: "sess-alpha",
      title: "  重命名后 Alpha  ",
    });
    expect(renamed).toEqual({ sessionId: "sess-alpha" });
    expect((await readSummary(ownerMock.transport, "renamed-list", renamed.sessionId)).title).toBe("重命名后 Alpha");
    const resetTitle = await ownerMock.transport.sendCommand("ow-ren-null", "session_rename", {
      sessionId: "sess-alpha",
      title: "   ",
    });
    expect(resetTitle).toEqual({ sessionId: "sess-alpha" });
    expect((await readSummary(ownerMock.transport, "resetTitle-list", resetTitle.sessionId)).title).toBeNull();

    const updatedCfg = await ownerMock.transport.sendCommand(
      "ow-cfg-ok",
      "session_config_update",
      {
        sessionId: "sess-alpha",
        model: "o3",
        permissionMode: "read-only",
      },
    );
    expect(updatedCfg).toEqual({ sessionId: "sess-alpha" });
    const latest = await readSummary(ownerMock.transport, "cfg-list", updatedCfg.sessionId);
    expect(latest.model).toBe("o3");
    expect(latest.permissionMode).toBe("read-only");
    await expect(
      ownerMock.transport.sendCommand("ow-cfg-pi-perm", "session_config_update", {
        sessionId: "sess-beta",
        permissionMode: "read-only",
      }),
    ).rejects.toMatchObject({ category: "capability_unsupported" });

    // Worktree 创建 / Fork / 归档清理 / 硬删除
    const wtCreated = await ownerMock.transport.sendCommand("ow-wt-create", "session_create", {
      workspacePath: "D:/Workspace/Auriga",
      harnessId: "codex",
      title: "WT Session",
      useWorktree: true,
      baseBranch: "main",
      newBranch: "feat/wt-test",
    });
    const forked = await ownerMock.transport.sendCommand("ow-fork", "session_fork", {
      sessionId: wtCreated.sessionId,
      useWorktree: true,
      newBranch: "feat/wt-fork",
    });
    expect(forked.sourceSessionId).toBe(wtCreated.sessionId);

    await ownerMock.transport.sendCommand("ow-arch-clean", "session_archive", {
      sessionId: wtCreated.sessionId,
      archived: true,
      cleanupWorktree: true,
    });
    const listAfterClean = await ownerMock.transport.sendCommand("ow-list-arch", "session_list", {
      includeArchived: true,
    });
    const cleanedWt = listAfterClean.sessions.find((s) => s.sessionId === wtCreated.sessionId);
    expect(cleanedWt?.archived).toBe(true);
    expect(cleanedWt?.isWorktree).toBe(true);
    expect(cleanedWt?.worktreeCleaned).toBe(true);

    const delRes = await ownerMock.transport.sendCommand("ow-del", "session_delete_hard", {
      sessionId: forked.forkedSessionId,
      cleanupWorktree: true,
    });
    expect(delRes.deleted).toBe(true);

    const steerRes = await ownerMock.transport.sendCommand("ow-steer", "session_steer", {
      sessionId: "sess-alpha",
      text: "steer input",
      attachmentBlobIds: [],
    });
    expect(steerRes.turnId).toContain("turn-steer-");

    const reviewRes = await ownerMock.transport.sendCommand("ow-rev", "session_review", {
      sessionId: "sess-alpha",
      target: { type: "uncommittedChanges" },
    });
    expect(reviewRes.runId).toContain("run-review-");

    const revertRes = await ownerMock.transport.sendCommand("ow-revt", "session_revert", {
      sessionId: "sess-alpha",
      beforeTurnIndex: 1,
    });
    expect(revertRes.filesystemUnchanged).toBe(true);

    // 远程通道（remote_client 与 remote-gpu-1）等价支持新契约及 blob_lease_release
    const rcRenamed = await remoteClientMock.transport.sendCommand("rc-ren", "session_rename", {
      sessionId: "sess-alpha",
      title: "Remote Renamed",
    });
    expect(rcRenamed).toEqual({ sessionId: "sess-alpha" });
    expect((await readSummary(remoteClientMock.transport, "rcRenamed-list", rcRenamed.sessionId)).title).toBe("Remote Renamed");

    const gpuRenamed = await gpuRemoteTransport.sendCommand("gpu-ren", "session_rename", {
      sessionId: "sess-gpu-1",
      title: "GPU Renamed",
    });
    expect(gpuRenamed).toEqual({ sessionId: "sess-gpu-1" });
    expect((await readSummary(gpuRemoteTransport, "gpuRenamed-list", gpuRenamed.sessionId)).title).toBe("GPU Renamed");

    await gpuRemoteTransport.sendCommand("gpu-blob-rel", "blob_lease_release", {
      blobId: "blob-gpu-temp-1",
    });
    expect(ownerMock.host.getReleasedBlobIds()).toContain("blob-gpu-temp-1");

    const gpuElicit = await gpuRemoteTransport.sendCommand("gpu-elicit", "elicitation_respond", {
      sessionId: "sess-gpu-1",
      elicitationId: "elicit-remote-remote-gpu-1",
      decision: {
        kind: "submit",
        answers: [{ questionId: "q-scope", selectedOptionIds: ["opt-full"] }],
        customNote: "remote ok",
      },
    });
    expect(gpuElicit.status).toBe("submitted");

    // 3. workspace_files_list & workspace_read_file 精确边界（含 remote-gpu-1）
    const changedFiles = await gpuRemoteTransport.sendCommand(
      "gpu-files",
      "workspace_files_list",
      { sessionId: "sess-gpu-1", changedOnly: true, pathPrefix: "fixtures/" },
    );
    expect(changedFiles.files.map((f) => f.path)).toEqual([
      "fixtures/large-inline-with-base.ts",
      "fixtures/medium-blob.ts",
    ]);

    const inlineRead = await ownerMock.transport.sendCommand("rf-inline", "workspace_read_file", {
      sessionId: "sess-beta",
      path: "src/app.ts",
      includeBase: true,
    });
    expect(inlineRead.content).toContain("appVersion = 2");
    expect(inlineRead.baseContent).toContain("appVersion = 1");
    expect(inlineRead.contentBlobId).toBeNull();
    expect(inlineRead.exceedsSizeLimit).toBe(false);

    // 80 KiB 文件：includeBase=false 时 <= 128 KiB 内联直返；includeBase=true 时总和 160 KiB > 128 KiB 走双 Blob 旁路
    const singleUnder128 = await ownerMock.transport.sendCommand(
      "rf-80k-single",
      "workspace_read_file",
      {
        sessionId: "sess-beta",
        path: "fixtures/large-inline-with-base.ts",
        includeBase: false,
      },
    );
    expect(singleUnder128.content).not.toBeNull();
    expect(singleUnder128.contentBlobId).toBeNull();

    const dualOver128 = await gpuRemoteTransport.sendCommand(
      "rf-80k-dual",
      "workspace_read_file",
      {
        sessionId: "sess-gpu-1",
        path: "fixtures/large-inline-with-base.ts",
        includeBase: true,
      },
    );
    expect(dualOver128.content).toBeNull();
    expect(dualOver128.baseContent).toBeNull();
    expect(dualOver128.contentBlobId).toBe("blob-ws-large-cur");
    expect(dualOver128.baseContentBlobId).toBe("blob-ws-large-base");
    expect(dualOver128.exceedsSizeLimit).toBe(false);

    const binRead = await ownerMock.transport.sendCommand("rf-bin", "workspace_read_file", {
      sessionId: "sess-beta",
      path: "assets/logo.png",
      includeBase: false,
    });
    expect(binRead.isBinary).toBe(true);
    expect(binRead.content).toBeNull();

    const over512 = await ownerMock.transport.sendCommand("rf-over512", "workspace_read_file", {
      sessionId: "sess-beta",
      path: "fixtures/oversize-file.log",
      includeBase: true,
    });
    expect(over512.exceedsSizeLimit).toBe(true);
    expect(over512.isBinary).toBe(false);
    expect(over512.content).toBeNull();
    expect(over512.contentBlobId).toBeNull();
    expect(over512.baseContent).toBeNull();
    expect(over512.baseContentBlobId).toBeNull();
    expect(over512.byteLen).toBe(600_000);

    await expect(
      ownerMock.transport.sendCommand("rf-traversal", "workspace_read_file", {
        sessionId: "sess-beta",
        path: "../secret.txt",
        includeBase: false,
      }),
    ).rejects.toMatchObject({ category: "invalid_request" });
    await expect(
      ownerMock.transport.sendCommand("rf-abs", "workspace_read_file", {
        sessionId: "sess-beta",
        path: "/etc/passwd",
        includeBase: false,
      }),
    ).rejects.toMatchObject({ category: "invalid_request" });

    // 4. 本机管理新契约权限矩阵（仅 local_owner / local_admin 放行，远程含 remote-gpu-1 拒绝）
    for (const remoteT of [
      remoteClientMock.transport,
      notifierMock.transport,
      gpuRemoteTransport,
      notifierRemoteTransport,
    ]) {
      await expect(
        remoteT.sendCommand("r-pair-deny", "pairing_request_decide", {
          requestId: "req-pair-alpha",
          approve: true,
        }),
      ).rejects.toMatchObject({ category: "unauthorized" });
    }

    // pairing_request_decide 角色降级许可 & 拒绝提级 / unknown
    await expect(
      adminMock.transport.sendCommand("ad-unk", "pairing_request_decide", {
        requestId: "req-pair-alpha",
        approve: true,
        grantedRole: "unknown",
      }),
    ).rejects.toMatchObject({ category: "invalid_request" });
    await expect(
      adminMock.transport.sendCommand("ad-esc", "pairing_request_decide", {
        requestId: "req-pair-beta",
        approve: true,
        grantedRole: "client",
      }),
    ).rejects.toMatchObject({ category: "invalid_request" });
    const downgraded = await adminMock.transport.sendCommand(
      "ad-downgrade",
      "pairing_request_decide",
      {
        requestId: "req-pair-alpha",
        approve: true,
        grantedRole: "notifier",
      },
    );
    expect(downgraded.status).toBe("approved");
    expect(downgraded.approvedDevice?.role).toBe("notifier");

    // 5. 全新 mock 实例验证：三层子孙审批归属、结构化夹具、elicitation_respond 及冒泡计数清零
    const freshMock = createMockWorkbenchTransport("local_owner");
    await freshMock.transport.handshake(makeHello());
    const initList = await freshMock.transport.sendCommand("f-list", "session_list", {
      includeArchived: true,
    });
    const alphaInit = initList.sessions.find((s) => s.sessionId === "sess-alpha");
    expect(alphaInit?.pendingApprovals).toBe(4);

    // 主会话历史不含 alpha-appr-sub，且完整包含 planChecklist/fileDiff/turnUsage/elicitationCard
    const alphaMain = await freshMock.transport.sendCommand("f-main", "session_history_page", {
      sessionId: "sess-alpha",
      generation: null,
      subagentSessionId: null,
      direction: "backward_from_latest",
      cursorTurn: null,
      turnsPerPage: 10,
    });
    expect(alphaMain.items.some((i) => i.itemKey === "alpha-appr-sub")).toBe(false);
    expect(alphaMain.items.find((i) => i.itemKey === "alpha-plan-1")?.planChecklist?.items).toHaveLength(3);
    expect(alphaMain.items.find((i) => i.itemKey === "alpha-file-diff-1")?.fileDiff?.files).toHaveLength(1);
    expect(alphaMain.items.find((i) => i.itemKey === "alpha-turn-usage-1")?.turnUsage?.total.totalTokens).toBe(8020);
    expect(alphaMain.items.find((i) => i.itemKey === "alpha-elicit-1")?.elicitationCard?.elicitationId).toBe(
      "elicit-alpha-1",
    );

    // 已归档会话携带冷态折叠元数据
    const archHist = await freshMock.transport.sendCommand("f-arch", "session_history_page", {
      sessionId: "sess-archived",
      generation: null,
      subagentSessionId: null,
      direction: "backward_from_latest",
      cursorTurn: null,
      turnsPerPage: 10,
    });
    expect(archHist.items[0]?.compactedAtMs).toBe(1_764_800_000_000);
    expect(archHist.items[0]?.payloadRawBytes).toBe(12_288);

    // session_subagents_list 按 parentSessionId 过滤
    const rootSubs = await freshMock.transport.sendCommand("f-subs-root", "session_subagents_list", {
      sessionId: "sess-alpha",
      generation: null,
      parentSessionId: null,
    });
    expect(rootSubs.subagents.map((s) => s.subagentSessionId)).toEqual(["sub-sec-1"]);

    const nestedSubs = await freshMock.transport.sendCommand(
      "f-subs-nested",
      "session_subagents_list",
      {
        sessionId: "sess-alpha",
        generation: null,
        parentSessionId: "sub-sec-1",
      },
    );
    expect(nestedSubs.subagents.map((s) => s.subagentSessionId)).toEqual(["sub-nested-2"]);

    // 拉取 sub-sec-1 与 sub-nested-2 历史页并用 Store 校验冒泡计数
    const sub1Page = await freshMock.transport.sendCommand("f-sub1", "session_history_page", {
      sessionId: "sess-alpha",
      generation: null,
      subagentSessionId: "sub-sec-1",
      direction: "forward_from_first",
      cursorTurn: 0,
      turnsPerPage: 10,
    });
    const sub2Page = await freshMock.transport.sendCommand("f-sub2", "session_history_page", {
      sessionId: "sess-alpha",
      generation: null,
      subagentSessionId: "sub-nested-2",
      direction: "forward_from_first",
      cursorTurn: 0,
      turnsPerPage: 10,
    });

    const store = createWorkbenchStore();
    store.setConnected("auriga-preview", "local_owner");
    store.setSessions(initList.sessions, "auriga-preview");
    store.mergeSubagentsList("auriga-preview", rootSubs);
    store.mergeSubagentsList("auriga-preview", nestedSubs);
    store.mergeHistoryPage("auriga-preview", alphaMain);
    store.mergeHistoryPage("auriga-preview", sub1Page);
    store.mergeHistoryPage("auriga-preview", sub2Page);

    const gatesBefore = store.getSessionPendingGates("auriga-preview", "sess-alpha");
    expect(gatesBefore.pendingApprovals.map((a) => a.approvalId)).toEqual([
      "appr-main-4",
      "appr-local-cancel",
      "appr-sub-2",
      "appr-grandchild-1",
    ]);
    expect(gatesBefore.pendingApprovalCountBySubagent).toEqual({
      "sub-sec-1": 2,
      "sub-nested-2": 1,
    });
    expect(gatesBefore.pendingElicitations.map((e) => e.elicitationId)).toEqual([
      "elicit-alpha-1",
    ]);

    // 订阅流并校验 approval_decide / resolveApprovalRemotely / elicitation_respond 外层 subagentSessionId 与冒泡清零
    const receivedSubIds: Array<{ itemKey: string; subagentSessionId: string | null | undefined }> =
      [];
    const unsub = freshMock.transport.subscribeStream<TimelineDelta>("sess-alpha", {
      onFrame(frame) {
        receivedSubIds.push({
          itemKey: frame.delta.itemKey,
          subagentSessionId: frame.delta.subagentSessionId,
        });
        store.mergeStreamDelta("auriga-preview", frame);
      },
    });

    await freshMock.transport.sendCommand("f-dec-grand", "approval_decide", {
      sessionId: "sess-alpha",
      approvalId: "appr-grandchild-1",
      decision: { outcome: "selected", optionId: "approve_read" },
    });
    freshMock.host.resolveApprovalRemotely("sess-alpha", "appr-sub-2", "cancelled");
    await freshMock.transport.sendCommand("f-elicit-sub", "elicitation_respond", {
      sessionId: "sess-alpha",
      elicitationId: "elicit-alpha-1",
      decision: {
        kind: "submit",
        answers: [{ questionId: "q-scope", selectedOptionIds: ["opt-full"] }],
        customNote: "all green",
      },
    });

    expect(receivedSubIds).toContainEqual({
      itemKey: "nested-appr-grandchild",
      subagentSessionId: "sub-nested-2",
    });
    expect(receivedSubIds).toContainEqual({
      itemKey: "alpha-appr-sub",
      subagentSessionId: "sub-sec-1",
    });
    expect(receivedSubIds).toContainEqual({
      itemKey: "alpha-elicit-1",
      subagentSessionId: null,
    });

    const gatesAfter = store.getSessionPendingGates("auriga-preview", "sess-alpha");
    expect(gatesAfter.pendingApprovalCountBySubagent).toEqual({});
    expect(gatesAfter.pendingElicitations).toEqual([]);
    unsub();
  });

  it("mergeStreamDelta 原位更新已存在主列表条目时同步并锁定首次非空 createdAtMs", () => {
    const store = createWorkbenchStore();
    store.setConnected("local-node", "local_owner");
    store.setSessions([makeSummary("sess-ts-inplace", { generation: GEN1 })], "local-node");

    // 1. 首帧 createdAtMs 为 null，插入主列表条目
    store.mergeStreamDelta("local-node", {
      streamId: "sess-ts-inplace",
      stamp: { generation: GEN1, eventSeq: 1, anchorSeq: 1 },
      mergeMode: "append",
      coalesced: false,
      delta: {
        itemKey: "msg-1",
        kind: "assistant_message",
        turnIndex: 0,
        isComplete: false,
        textDelta: "hello ",
        subagentSessionId: null,
        createdAtMs: null,
      },
    });
    expect(
      store.state.timelinesByKey["local-node::sess-ts-inplace"]?.mainItems[0]?.createdAtMs,
    ).toBeNull();

    // 2. 后续高 eventSeq 帧携带首次非空 createdAtMs，走原位更新分支补齐
    store.mergeStreamDelta("local-node", {
      streamId: "sess-ts-inplace",
      stamp: { generation: GEN1, eventSeq: 2, anchorSeq: 1 },
      mergeMode: "append",
      coalesced: false,
      delta: {
        itemKey: "msg-1",
        kind: "assistant_message",
        turnIndex: 0,
        isComplete: false,
        textDelta: "world",
        subagentSessionId: null,
        createdAtMs: 1_765_000_000_000,
      },
    });
    expect(
      store.state.timelinesByKey["local-node::sess-ts-inplace"]?.mainItems[0]?.createdAtMs,
    ).toBe(1_765_000_000_000);

    // 3. 更高 eventSeq 帧携带不同 createdAtMs 时，不得覆盖首次非空值
    store.mergeStreamDelta("local-node", {
      streamId: "sess-ts-inplace",
      stamp: { generation: GEN1, eventSeq: 3, anchorSeq: 1 },
      mergeMode: "append",
      coalesced: false,
      delta: {
        itemKey: "msg-1",
        kind: "assistant_message",
        turnIndex: 0,
        isComplete: true,
        textDelta: "!",
        subagentSessionId: null,
        createdAtMs: 1_765_999_999_000,
      },
    });
    const finalItem = store.state.timelinesByKey["local-node::sess-ts-inplace"]?.mainItems[0];
    expect(finalItem?.createdAtMs).toBe(1_765_000_000_000);
    expect(finalItem?.text).toBe("hello world!");
    expect(finalItem?.isComplete).toBe(true);
  });

  it("Issue #427 (D8): idleWarning 切会话/拉历史保活，收到新流式输出自动清除，Watch 更新为 null 同步清除", () => {
    const store = createWorkbenchStore();
    store.setConnected("local-node", "local_owner");
    store.setSessions(
      [
        makeSummary("sess-warn", {
          generation: GEN1,
          isRunning: true,
          idleWarning: { idleSecs: 600, triggeredAtMs: 1_765_000_000_000 },
        }),
        makeSummary("sess-other", { generation: GEN1 }),
      ],
      "local-node",
    );
    store.selectSession("sess-warn", "local-node");
    expect(store.state.sessions.find((s) => s.sessionId === "sess-warn")?.idleWarning?.idleSecs).toBe(
      600,
    );

    // 切往另一会话再切回，并合并历史快照页：idleWarning 必须保持存活
    store.selectSession("sess-other", "local-node");
    store.selectSession("sess-warn", "local-node");
    store.mergeHistoryPage("local-node", {
      sessionId: "sess-warn",
      generation: GEN1,
      subagentSessionId: null,
      items: [],
      hasWriteGap: false,
      nextCursorTurn: null,
      totalTurns: 1,
      persistedWatermarkSeq: 1,
    });
    expect(store.state.sessions.find((s) => s.sessionId === "sess-warn")?.idleWarning?.idleSecs).toBe(
      600,
    );

    // 收到新的实时流式文本增量：自动消退清除 idleWarning
    store.mergeStreamDelta("local-node", {
      streamId: "sess-warn",
      stamp: { generation: GEN1, eventSeq: 2, anchorSeq: 2 },
      mergeMode: "append",
      coalesced: false,
      delta: {
        itemKey: "asst-new-1",
        kind: "assistant_message",
        turnIndex: 0,
        isComplete: false,
        textDelta: "继续输出中…",
        subagentSessionId: null,
      },
    });
    expect(store.state.sessions.find((s) => s.sessionId === "sess-warn")?.idleWarning).toBeNull();
    expect(
      store.state.nodesById["local-node"]?.sessions.find((s) => s.sessionId === "sess-warn")
        ?.idleWarning,
    ).toBeNull();

    // 重新由 Watch 下发预警，随后 Watch 将字段省略（null/undefined）时 reconcile 正常同步清除
    store.setSessions(
      [
        makeSummary("sess-warn", {
          generation: GEN1,
          isRunning: true,
          idleWarning: { idleSecs: 620, triggeredAtMs: 1_765_000_010_000 },
        }),
      ],
      "local-node",
    );
    expect(store.state.sessions[0]?.idleWarning?.idleSecs).toBe(620);

    store.setSessions([makeSummary("sess-warn", { generation: GEN1, isRunning: false })], "local-node");
    expect(store.state.sessions[0]?.idleWarning).toBeNull();
  });
});
