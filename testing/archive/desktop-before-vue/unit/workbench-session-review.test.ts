import { describe, expect, test } from "vitest";
import {
  PROTOCOL_VERSION,
  type AccessScope,
  type HarnessCapabilities,
  type SessionSummary,
  type TimelineDelta,
  type TimelineGenerationToken,
} from "@auriga/contract-client";
import {
  buildReviewTargetPayload,
  buildReviewTargetSummary,
  formatReviewTargetLabel,
  resolveSessionReviewGate,
} from "../../apps/desktop-workbench/src/workbench/modals/session-review-model.js";
import {
  buildCommandCenterItems,
  filterCommandCenterItems,
} from "../../apps/desktop-workbench/src/workbench/modals/command-center-model.js";
import { createMockWorkbenchTransport } from "../../apps/desktop-workbench/src/workbench/mock-transport.js";

const GEN1 = "gen-rev-test-1" as TimelineGenerationToken;

function makeHello() {
  return {
    protocolVersion: PROTOCOL_VERSION,
    productVersion: "0.1.0",
    clientKind: "local_workbench" as const,
    features: ["cursor_stream", "sessions_summary"],
  };
}

function makeCaps(supportsReview: boolean): HarnessCapabilities {
  return {
    driverTrack: supportsReview ? "native" : "standard_acp",
    supportsEffort: supportsReview,
    supportedEfforts: supportsReview ? ["low", "medium", "high"] : [],
    supportsSteer: supportsReview,
    supportsFork: supportsReview,
    supportsRevert: supportsReview,
    supportsReview,
    supportsStructuredDiff: supportsReview,
    supportsUsageTelemetry: supportsReview,
    supportsInteractiveApproval: true,
    supportsElicitation: true,
    supportsNativeResume: supportsReview,
    supportsExternalSessions: supportsReview,
    supportsExternalPreview: supportsReview,
    supportsImageAttachments: supportsReview,
    models: ["gpt-5-codex"],
    permissionModes: [],
    optionDescriptors: [],
  };
}

function makeSession(overrides: Partial<SessionSummary> = {}): SessionSummary {
  return {
    sessionId: "sess-review-1",
    workspacePath: "D:/Workspace/Auriga",
    harnessId: "codex",
    title: "Review Target Session",
    generation: GEN1,
    isRunning: false,
    pendingApprovals: 0,
    queuedInputs: 0,
    archived: false,
    capabilities: makeCaps(true),
    model: "gpt-5-codex",
    permissionMode: null,
    gitBranch: "main",
    isWorktree: false,
    worktreePath: null,
    worktreeCleaned: false,
    ...overrides,
  };
}

describe("Codex 超集 session_review 门控、载荷校验与命令中心单测 (WKBN-044)", () => {
  test("resolveSessionReviewGate: 覆盖全部 9 类隐藏与互斥禁用分支", () => {
    const idleSession = makeSession();
    const supportedCaps = makeCaps(true);

    // 1. 无会话
    expect(
      resolveSessionReviewGate({
        session: null,
        capabilities: supportedCaps,
        canWrite: true,
        nodeConnected: true,
        isExternalPreview: false,
      }),
    ).toEqual({
      visible: false,
      enabled: false,
      blockReason: "no_session",
      disabledMessage: null,
    });

    // 2. 驱动未声明 supportsReview（零驱动名称硬编码，即使 harnessId 为 codex 也须尊重能力标记）
    expect(
      resolveSessionReviewGate({
        session: makeSession({ harnessId: "codex" }),
        capabilities: makeCaps(false),
        canWrite: true,
        nodeConnected: true,
        isExternalPreview: false,
      }),
    ).toEqual({
      visible: false,
      enabled: false,
      blockReason: "capability_unsupported",
      disabledMessage: null,
    });

    // 3. 无写权限（remote_notifier / local_admin / unknown）
    expect(
      resolveSessionReviewGate({
        session: idleSession,
        capabilities: supportedCaps,
        canWrite: false,
        nodeConnected: true,
        isExternalPreview: false,
      }),
    ).toEqual({
      visible: false,
      enabled: false,
      blockReason: "readonly_scope",
      disabledMessage: null,
    });

    // 4. 外部只读预览态
    expect(
      resolveSessionReviewGate({
        session: idleSession,
        capabilities: supportedCaps,
        canWrite: true,
        nodeConnected: true,
        isExternalPreview: true,
      }),
    ).toEqual({
      visible: false,
      enabled: false,
      blockReason: "external_preview",
      disabledMessage: null,
    });

    // 5. 已归档会话
    expect(
      resolveSessionReviewGate({
        session: makeSession({ archived: true }),
        capabilities: supportedCaps,
        canWrite: true,
        nodeConnected: true,
        isExternalPreview: false,
      }),
    ).toEqual({
      visible: false,
      enabled: false,
      blockReason: "archived",
      disabledMessage: null,
    });

    // 6. 离线节点
    expect(
      resolveSessionReviewGate({
        session: idleSession,
        capabilities: supportedCaps,
        canWrite: true,
        nodeConnected: false,
        isExternalPreview: false,
      }),
    ).toEqual({
      visible: false,
      enabled: false,
      blockReason: "offline",
      disabledMessage: null,
    });

    // 7. 活跃回合运行中 -> 可见但禁用
    const busyGate = resolveSessionReviewGate({
      session: makeSession({ isRunning: true }),
      capabilities: supportedCaps,
      canWrite: true,
      nodeConnected: true,
      isExternalPreview: false,
    });
    expect(busyGate.visible).toBe(true);
    expect(busyGate.enabled).toBe(false);
    expect(busyGate.blockReason).toBe("turn_busy");
    expect(busyGate.disabledMessage).toContain("回合运行中");

    // 8. 排队输入 -> 可见但禁用
    const queuedGate = resolveSessionReviewGate({
      session: makeSession({ queuedInputs: 2 }),
      capabilities: supportedCaps,
      canWrite: true,
      nodeConnected: true,
      isExternalPreview: false,
    });
    expect(queuedGate.visible).toBe(true);
    expect(queuedGate.enabled).toBe(false);
    expect(queuedGate.blockReason).toBe("queued_inputs");
    expect(queuedGate.disabledMessage).toContain("排队");

    // 9a. 待决审批 -> 可见但禁用
    const approvalGate = resolveSessionReviewGate({
      session: makeSession({ pendingApprovals: 1 }),
      capabilities: supportedCaps,
      canWrite: true,
      nodeConnected: true,
      isExternalPreview: false,
    });
    expect(approvalGate.visible).toBe(true);
    expect(approvalGate.enabled).toBe(false);
    expect(approvalGate.blockReason).toBe("pending_gates");

    // 9b. 待决追问 -> 可见但禁用
    const elicitGate = resolveSessionReviewGate({
      session: idleSession,
      capabilities: supportedCaps,
      canWrite: true,
      nodeConnected: true,
      isExternalPreview: false,
      pendingElicitationsCount: 1,
    });
    expect(elicitGate.visible).toBe(true);
    expect(elicitGate.enabled).toBe(false);
    expect(elicitGate.blockReason).toBe("pending_gates");

    // 10. 全部条件满足（即使非 codex 名称但能力声明 supportsReview: true 仍放行）
    expect(
      resolveSessionReviewGate({
        session: makeSession({ harnessId: "custom-acp-review" }),
        capabilities: supportedCaps,
        canWrite: true,
        nodeConnected: true,
        isExternalPreview: false,
        pendingElicitationsCount: 0,
      }),
    ).toEqual({
      visible: true,
      enabled: true,
      blockReason: null,
      disabledMessage: null,
    });
  });

  test("buildReviewTargetPayload: 精确构造 4 类 ReviewTargetWire 并拦截空白输入", () => {
    expect(
      buildReviewTargetPayload({
        kind: "uncommittedChanges",
        baseBranch: "",
        commitSha: "",
        commitTitle: "",
        customInstructions: "",
      }),
    ).toEqual({
      valid: true,
      target: { type: "uncommittedChanges" },
      error: null,
    });

    const badBranch = buildReviewTargetPayload({
      kind: "baseBranch",
      baseBranch: "   ",
      commitSha: "",
      commitTitle: "",
      customInstructions: "",
    });
    expect(badBranch.valid).toBe(false);
    expect(badBranch.error).toContain("分支");

    expect(
      buildReviewTargetPayload({
        kind: "baseBranch",
        baseBranch: "  release/v2  ",
        commitSha: "",
        commitTitle: "",
        customInstructions: "",
      }),
    ).toEqual({
      valid: true,
      target: { type: "baseBranch", branch: "release/v2" },
      error: null,
    });

    const badCommit = buildReviewTargetPayload({
      kind: "commit",
      baseBranch: "main",
      commitSha: "   ",
      commitTitle: "ignored",
      customInstructions: "",
    });
    expect(badCommit.valid).toBe(false);
    expect(badCommit.error).toContain("SHA");

    // 空标题时省略 title 属性（遵守 exactOptionalPropertyTypes）
    const commitWithoutTitle = buildReviewTargetPayload({
      kind: "commit",
      baseBranch: "main",
      commitSha: " abc1234 ",
      commitTitle: "   ",
      customInstructions: "",
    });
    expect(commitWithoutTitle).toEqual({
      valid: true,
      target: { type: "commit", sha: "abc1234" },
      error: null,
    });
    if (commitWithoutTitle.valid && commitWithoutTitle.target.type === "commit") {
      expect("title" in commitWithoutTitle.target).toBe(false);
    }

    const commitWithTitle = buildReviewTargetPayload({
      kind: "commit",
      baseBranch: "main",
      commitSha: "def5678",
      commitTitle: "  fix race condition  ",
      customInstructions: "",
    });
    expect(commitWithTitle).toEqual({
      valid: true,
      target: { type: "commit", sha: "def5678", title: "fix race condition" },
      error: null,
    });

    const badCustom = buildReviewTargetPayload({
      kind: "custom",
      baseBranch: "main",
      commitSha: "",
      commitTitle: "",
      customInstructions: "\n\t ",
    });
    expect(badCustom.valid).toBe(false);
    expect(badCustom.error).toContain("审查指令");

    expect(
      buildReviewTargetPayload({
        kind: "custom",
        baseBranch: "main",
        commitSha: "",
        commitTitle: "",
        customInstructions: "  检查并发取消安全与错误处理  ",
      }),
    ).toEqual({
      valid: true,
      target: { type: "custom", instructions: "检查并发取消安全与错误处理" },
      error: null,
    });

    expect(formatReviewTargetLabel("baseBranch")).toBe("对比基准分支");
    expect(buildReviewTargetSummary({ type: "custom", instructions: "x".repeat(80) })).toContain(
      "…",
    );
  });

  test("buildCommandCenterItems: act:review 严格受 AccessScope 与 canReviewActiveSession 门控", () => {
    const scopes: readonly AccessScope[] = [
      "local_owner",
      "remote_client",
      "local_admin",
      "remote_notifier",
      "unknown",
    ];
    for (const scope of scopes) {
      const enabledItems = buildCommandCenterItems({
        grantedScope: scope,
        sessions: [],
        workspaceFiles: [],
        canReviewActiveSession: true,
      });
      const hasReview = enabledItems.some((item) => item.id === "act:review");
      expect(hasReview).toBe(scope === "local_owner" || scope === "remote_client");

      const hiddenItems = buildCommandCenterItems({
        grantedScope: scope,
        sessions: [],
        workspaceFiles: [],
        canReviewActiveSession: false,
      });
      expect(hiddenItems.some((item) => item.id === "act:review")).toBe(false);
    }

    const ownerItems = buildCommandCenterItems({
      grantedScope: "local_owner",
      sessions: [],
      workspaceFiles: [],
      canReviewActiveSession: true,
      reviewActiveSessionHint: "当前回合运行中，请等待本轮结束后再启动代码审查。",
    });
    const matched = filterCommandCenterItems(ownerItems, "Code Review");
    expect(matched).toHaveLength(1);
    expect(matched[0]?.action).toEqual({ kind: "review_session" });
    expect(matched[0]?.subtitle).toContain("回合运行中");
  });

  test("mock-transport session_review: 校验权限、能力、归档、忙碌与空白参数，并下发合成流式增量", async () => {
    const notifierMock = createMockWorkbenchTransport("remote_notifier");
    await notifierMock.transport.handshake(makeHello());
    await expect(
      notifierMock.transport.sendCommand("rn-rev", "session_review", {
        sessionId: "sess-alpha",
        target: { type: "uncommittedChanges" },
      }),
    ).rejects.toMatchObject({ category: "unauthorized" });

    const ownerMock = createMockWorkbenchTransport("local_owner");
    await ownerMock.transport.handshake(makeHello());

    // 不支持审查的 pi 会话
    await expect(
      ownerMock.transport.sendCommand("ow-rev-pi", "session_review", {
        sessionId: "sess-beta",
        target: { type: "uncommittedChanges" },
      }),
    ).rejects.toMatchObject({ category: "capability_unsupported" });

    // 已归档会话拒绝
    await expect(
      ownerMock.transport.sendCommand("ow-rev-arch", "session_review", {
        sessionId: "sess-archived",
        target: { type: "uncommittedChanges" },
      }),
    ).rejects.toMatchObject({ category: "invalid_request" });

    // 新建一个空闲 codex 会话测试空白拦截、正常 4 类目标以及忙碌拦截
    const created = await ownerMock.transport.sendCommand("ow-create", "session_create", {
      workspacePath: "D:/Workspace/Auriga",
      harnessId: "codex",
      title: "Review Target",
    });

    await expect(
      ownerMock.transport.sendCommand("ow-bad-branch", "session_review", {
        sessionId: created.sessionId,
        target: { type: "baseBranch", branch: "   " },
      }),
    ).rejects.toMatchObject({ category: "invalid_request" });

    await expect(
      ownerMock.transport.sendCommand("ow-bad-sha", "session_review", {
        sessionId: created.sessionId,
        target: { type: "commit", sha: " " },
      }),
    ).rejects.toMatchObject({ category: "invalid_request" });

    await expect(
      ownerMock.transport.sendCommand("ow-bad-custom", "session_review", {
        sessionId: created.sessionId,
        target: { type: "custom", instructions: " \t " },
      }),
    ).rejects.toMatchObject({ category: "invalid_request" });

    // 订阅时间线流，验证下发 user_prompt + assistant_message + file_diff
    const receivedKinds: string[] = [];
    const receivedTexts: string[] = [];
    const unsub = ownerMock.transport.subscribeStream<TimelineDelta>(created.sessionId, {
      onFrame(frame) {
        receivedKinds.push(frame.delta.kind);
        if (frame.delta.textDelta) {
          receivedTexts.push(frame.delta.textDelta);
        }
      },
    });

    const revRes = await ownerMock.transport.sendCommand("ow-rev-commit", "session_review", {
      sessionId: created.sessionId,
      target: { type: "commit", sha: "deadbeef", title: "check safety" },
    });
    expect(revRes.sessionId).toBe(created.sessionId);
    expect(revRes.runId).toContain("run-review-");
    expect(receivedKinds).toEqual(["user_prompt", "assistant_message", "file_diff"]);
    expect(receivedTexts.some((t) => t.includes("deadbeef") && t.includes("check safety"))).toBe(
      true,
    );

    // custom 提示在合成摘要中脱敏
    await ownerMock.transport.sendCommand("ow-rev-custom", "session_review", {
      sessionId: created.sessionId,
      target: { type: "custom", instructions: "SECRET_PROMPT_BODY_SHOULD_BE_REDACTED" },
    });
    expect(receivedTexts.some((t) => t.includes("SECRET_PROMPT_BODY_SHOULD_BE_REDACTED"))).toBe(
      false,
    );

    unsub();

    // 活跃回合运行中拒绝并发 session_review
    await ownerMock.transport.sendCommand("ow-prompt", "session_prompt", {
      sessionId: created.sessionId,
      text: "run task",
      attachmentBlobIds: [],
    });
    await expect(
      ownerMock.transport.sendCommand("ow-rev-busy", "session_review", {
        sessionId: created.sessionId,
        target: { type: "uncommittedChanges" },
      }),
    ).rejects.toMatchObject({ category: "invalid_request" });
  });
});
