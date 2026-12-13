import { describe, expect, it } from "vitest";
import type {
  ProjectedTimelineItem,
  SessionSummary,
  SessionTimelineState,
} from "@auriga/contract-client";
import {
  buildPendingAttentionSummary,
  collectUnloadedSubagentIds,
  computePrependedScrollTop,
  deriveConversationHeaderStatus,
  deriveTurnIdleWarningView,
  resolveConversationStatusMeta,
  summarizeWorkspaceTopology,
} from "../../apps/desktop-workbench/src/workbench/conversation/conversation-model.js";

function makeItem(
  overrides: Partial<ProjectedTimelineItem> & {
    itemKey: string;
    kind: ProjectedTimelineItem["kind"];
  },
): ProjectedTimelineItem {
  return {
    anchorSeq: 1,
    lastItemEventSeq: 1,
    turnIndex: 0,
    isComplete: true,
    text: "",
    subagentSessionId: null,
    delegation: null,
    approvalCard: null,
    promptStatus: null,
    fileDiff: null,
    turnUsage: null,
    compactedAtMs: null,
    createdAtMs: null,
    payloadRawBytes: null,
    planChecklist: null,
    elicitationCard: null,
    ...overrides,
  };
}

describe("WP3 对话画布纯模型：提醒条聚合、折叠态预拉取与冷历史锚点", () => {
  it("正确汇总主/子/孙会话树待决提问与待决审批并携带 ancestryPath", () => {
    const timeline: SessionTimelineState = {
      nodeId: "local",
      sessionId: "sess-1",
      generation: { epoch: 1, uuid: "g1" },
      lastEventSeq: 41,
      hasWriteGap: false,
      mainNextCursorTurn: 0,
      mainItems: [
        makeItem({
          itemKey: "main-elicit",
          anchorSeq: 10,
          kind: "elicitation_card",
          elicitationCard: {
            elicitationId: "el-1",
            mode: "form",
            status: "pending",
            allowCustomInput: true,
            subagentSessionId: null,
            submittedAnswer: null,
            questions: [
              {
                id: "q1",
                shortStem: "验证范围",
                prompt: "选择范围",
                multiSelect: false,
                options: [],
              },
            ],
          },
        }),
        makeItem({
          itemKey: "main-appr",
          anchorSeq: 11,
          kind: "approval_card",
          approvalCard: {
            approvalId: "ap-main",
            toolCallId: "tc-1",
            toolName: "run_command",
            status: "pending",
            selectedOptionId: null,
            options: [],
            subagentSessionId: null,
          },
        }),
      ],
      subagentIndex: [
        {
          delegationId: "d1",
          subagentSessionId: "sub-1",
          parentSessionId: "sess-1",
          parentAnchorSeq: 5,
          parentTurnIndex: 0,
          parentToolCallId: "tc-s1",
          title: "巡检子代理",
          status: "completed",
          hasHistory: true,
        },
        {
          delegationId: "d2",
          subagentSessionId: "sub-nested-2",
          parentSessionId: "sub-1",
          parentAnchorSeq: 2,
          parentTurnIndex: 0,
          parentToolCallId: "tc-s2",
          title: "孙子代理",
          status: "completed",
          hasHistory: true,
        },
      ],
      subagentTimelines: {
        "sub-1": {
          subagentSessionId: "sub-1",
          hasLoadedHistory: true,
          hasWriteGap: false,
          nextCursorTurn: null,
          items: [],
        },
        "sub-nested-2": {
          subagentSessionId: "sub-nested-2",
          hasLoadedHistory: true,
          hasWriteGap: false,
          nextCursorTurn: null,
          items: [
            makeItem({
              itemKey: "grandchild-appr",
              anchorSeq: 2,
              lastItemEventSeq: 41,
              kind: "approval_card",
              subagentSessionId: "sub-nested-2",
              approvalCard: {
                approvalId: "ap-grand",
                toolCallId: "tc-g",
                toolName: "git_status",
                status: "pending",
                selectedOptionId: null,
                options: [],
                subagentSessionId: "sub-nested-2",
              },
            }),
          ],
        },
      },
    };

    const summary = buildPendingAttentionSummary(timeline);
    expect(summary.elicitationCount).toBe(1);
    expect(summary.approvalCount).toBe(2);
    expect(summary.totalCount).toBe(3);
    expect(summary.tone).toBe("rose");
    expect(summary.items[0]?.kind).toBe("elicitation");
    expect(summary.items[0]?.id).toBe("el-1");
    expect(summary.items[1]?.id).toBe("ap-main");
    expect(summary.items[1]?.highRisk).toBe(true);
    expect(summary.items[2]?.id).toBe("ap-grand");
    expect(summary.items[2]?.highRisk).toBe(false);
    expect(summary.items[2]?.ancestryPath).toEqual(["sub-1", "sub-nested-2"]);
    expect(summary.items[2]?.sourceLabel).toBe("孙子代理");
  });

  it("PendingAttentionSummary.tone 正确区分纯待提问 cyan、常规审批 amber 与高危审批 rose", () => {
    const baseTimeline: Omit<SessionTimelineState, "mainItems"> = {
      nodeId: "local",
      sessionId: "sess-tone",
      generation: { epoch: 1, uuid: "g-tone" },
      lastEventSeq: 10,
      hasWriteGap: false,
      mainNextCursorTurn: null,
      subagentIndex: [],
      subagentTimelines: {},
    };

    const cyanSummary = buildPendingAttentionSummary({
      ...baseTimeline,
      mainItems: [
        makeItem({
          itemKey: "el-only",
          kind: "elicitation_card",
          elicitationCard: {
            elicitationId: "el-only",
            mode: "form",
            status: "pending",
            allowCustomInput: false,
            subagentSessionId: null,
            submittedAnswer: null,
            questions: [
              {
                id: "q1",
                shortStem: "确认分支",
                prompt: "选择目标分支",
                multiSelect: false,
                options: [],
              },
            ],
          },
        }),
      ],
    });
    expect(cyanSummary.tone).toBe("cyan");

    const amberSummary = buildPendingAttentionSummary({
      ...baseTimeline,
      mainItems: [
        makeItem({
          itemKey: "ap-patch",
          kind: "approval_card",
          text: "请求应用常规补丁",
          approvalCard: {
            approvalId: "ap-patch",
            toolCallId: "tc-patch",
            toolName: "apply_patch: src/policy.ts",
            status: "pending",
            selectedOptionId: null,
            options: [
              {
                optionId: "allow_once",
                optionIdRawJson: '"allow_once"',
                label: "允许一次",
                kind: "allow_once",
                rawJson: "{}",
              },
            ],
            subagentSessionId: null,
          },
        }),
        makeItem({
          itemKey: "ap-write",
          kind: "approval_card",
          approvalCard: {
            approvalId: "ap-write",
            toolCallId: "tc-write",
            toolName: "write_temp_file",
            status: "pending",
            selectedOptionId: null,
            options: [],
            subagentSessionId: null,
          },
        }),
      ],
    });
    expect(amberSummary.tone).toBe("amber");
    expect(amberSummary.items.every((it) => !it.highRisk)).toBe(true);

    const roseDeleteSummary = buildPendingAttentionSummary({
      ...baseTimeline,
      mainItems: [
        makeItem({
          itemKey: "ap-del",
          kind: "approval_card",
          approvalCard: {
            approvalId: "ap-del",
            toolCallId: "tc-del",
            toolName: "delete_file: old.ts",
            status: "pending",
            selectedOptionId: null,
            options: [],
            subagentSessionId: null,
          },
        }),
      ],
    });
    expect(roseDeleteSummary.tone).toBe("rose");
    expect(roseDeleteSummary.items[0]?.highRisk).toBe(true);

    const roseDangerOptSummary = buildPendingAttentionSummary({
      ...baseTimeline,
      mainItems: [
        makeItem({
          itemKey: "ap-opt",
          kind: "approval_card",
          approvalCard: {
            approvalId: "ap-opt",
            toolCallId: "tc-opt",
            toolName: "workspace_tool",
            status: "pending",
            selectedOptionId: null,
            options: [
              {
                optionId: "full_access",
                optionIdRawJson: '"full_access"',
                label: "完全访问",
                kind: "danger",
                rawJson: "{}",
              },
            ],
            subagentSessionId: null,
          },
        }),
      ],
    });
    expect(roseDangerOptSummary.tone).toBe("rose");
    expect(roseDangerOptSummary.items[0]?.highRisk).toBe(true);
  });

  it("收集折叠态尚未加载的子/孙代理并过滤已加载与进行中标识", () => {
    const timeline: SessionTimelineState = {
      nodeId: "local",
      sessionId: "sess-1",
      generation: { epoch: 1, uuid: "g1" },
      lastEventSeq: 10,
      hasWriteGap: false,
      mainNextCursorTurn: null,
      mainItems: [],
      subagentIndex: [
        {
          delegationId: "d1",
          subagentSessionId: "sub-loaded",
          parentSessionId: "sess-1",
          parentAnchorSeq: 1,
          parentTurnIndex: 0,
          parentToolCallId: "t1",
          title: "已加载",
          status: "completed",
          hasHistory: true,
        },
        {
          delegationId: "d2",
          subagentSessionId: "sub-inflight",
          parentSessionId: "sess-1",
          parentAnchorSeq: 2,
          parentTurnIndex: 0,
          parentToolCallId: "t2",
          title: "预拉取中",
          status: "completed",
          hasHistory: true,
        },
        {
          delegationId: "d3",
          subagentSessionId: "sub-pending",
          parentSessionId: "sub-loaded",
          parentAnchorSeq: 3,
          parentTurnIndex: 0,
          parentToolCallId: "t3",
          title: "待预拉取孙子",
          status: "completed",
          hasHistory: true,
        },
      ],
      subagentTimelines: {
        "sub-loaded": {
          subagentSessionId: "sub-loaded",
          hasLoadedHistory: true,
          hasWriteGap: false,
          nextCursorTurn: null,
          items: [],
        },
      },
    };

    expect(
      collectUnloadedSubagentIds(
        timeline,
        undefined,
        new Set(["sub-inflight"]),
      ),
    ).toEqual(["sub-pending"]);
  });

  it("准确计算冷历史向上分页高度锚点与工作区拓扑摘要", () => {
    expect(computePrependedScrollTop(800, 220, 1340)).toBe(760);
    expect(computePrependedScrollTop(800, 0, 800)).toBe(0);

    const session: SessionSummary = {
      sessionId: "sess-wt",
      workspacePath: "D:/Repos/Auriga",
      harnessId: "codex",
      title: "Worktree 会话",
      generation: { epoch: 1, uuid: "g1" },
      isRunning: false,
      pendingApprovals: 0,
      queuedInputs: 0,
      archived: false,
      model: "gpt-5.3-codex",
      permissionMode: "on-request",
      gitBranch: "feat/f04",
      isWorktree: true,
      worktreePath: "D:/Repos/Auriga/.worktrees/f04",
      worktreeCleaned: false,
      capabilities: {
        driverTrack: "app_server",
        supportsEffort: true,
        supportedEfforts: ["medium", "high"],
        supportsSteer: true,
        supportsFork: true,
        supportsRevert: true,
        supportsReview: true,
        supportsStructuredDiff: true,
        supportsTurnUsage: true,
        supportsMultiQuestionElicitation: true,
        supportedPermissionModes: [],
        availableModels: [],
        defaultModel: "gpt-5.3-codex",
      },
    };

    const topology = summarizeWorkspaceTopology(session, [
      makeItem({
        itemKey: "fd-1",
        kind: "file_diff",
        fileDiff: {
          itemId: "turn-diff",
          totalRawBytes: 90,
          files: [
            {
              path: "src/a.ts",
              kind: "update",
              movePath: null,
              byteLen: 90,
              truncated: false,
              diffBlobId: null,
              preview: "--- a/src/a.ts\n+++ b/src/a.ts\n@@ -1 +1,2 @@\n-a\n+b\n+c",
            },
          ],
        },
      }),
    ]);

    expect(topology).toEqual({
      isWorktree: true,
      branchLabel: "feat/f04",
      physicalPath: "D:/Repos/Auriga/.worktrees/f04",
      worktreeCleaned: false,
      changedFileCount: 1,
      additions: 2,
      deletions: 1,
    });
  });

  it("deriveConversationHeaderStatus 按 approval > question > running > done > idle 严格分级并映射脉冲元数据", () => {
    const baseSession: SessionSummary = {
      sessionId: "sess-hdr",
      workspacePath: "D:/Repos/Auriga",
      harnessId: "codex",
      title: "顶栏状态测试",
      generation: { epoch: 1, uuid: "g-hdr" },
      isRunning: false,
      queuedInputs: 0,
      pendingApprovals: 0,
      createdAtMs: 1,
      updatedAtMs: 2,
      archived: false,
      isWorktree: false,
      worktreePath: null,
      worktreeCleaned: false,
      gitBranch: "main",
      model: "gpt-5.3-codex",
      permissionMode: null,
      capabilities: {
        supportedEfforts: [],
        supportsEffort: false,
        supportsSteer: true,
        supportsFork: true,
        supportsRevert: true,
        supportsReview: false,
        supportsStructuredDiff: true,
        supportsTurnUsage: true,
        supportsMultiQuestionElicitation: true,
        supportedPermissionModes: [],
        availableModels: [],
        defaultModel: "gpt-5.3-codex",
      },
    };

    const emptyTimeline: SessionTimelineState = {
      nodeId: "local",
      sessionId: "sess-hdr",
      generation: { epoch: 1, uuid: "g-hdr" },
      lastEventSeq: 1,
      hasWriteGap: false,
      mainNextCursorTurn: null,
      subagentIndex: [],
      subagentTimelines: {},
      mainItems: [],
    };

    expect(deriveConversationHeaderStatus(null, null, null)).toBe("idle");
    expect(deriveConversationHeaderStatus(baseSession, emptyTimeline)).toBe("idle");

    const doneTimeline: SessionTimelineState = {
      ...emptyTimeline,
      mainItems: [makeItem({ itemKey: "m-1", kind: "assistant_message", isComplete: true })],
    };
    expect(deriveConversationHeaderStatus(baseSession, doneTimeline)).toBe("done");

    expect(
      deriveConversationHeaderStatus({ ...baseSession, isRunning: true }, doneTimeline),
    ).toBe("running");

    const questionTimeline: SessionTimelineState = {
      ...doneTimeline,
      mainItems: [
        makeItem({
          itemKey: "el-1",
          kind: "elicitation_card",
          elicitationCard: {
            elicitationId: "el-1",
            mode: "form",
            status: "pending",
            allowCustomInput: false,
            subagentSessionId: null,
            submittedAnswer: null,
            questions: [
              { id: "q1", shortStem: "确认", prompt: "确认", multiSelect: false, options: [] },
            ],
          },
        }),
      ],
    };
    expect(
      deriveConversationHeaderStatus({ ...baseSession, isRunning: true }, questionTimeline),
    ).toBe("question");

    expect(
      deriveConversationHeaderStatus(
        { ...baseSession, isRunning: true, pendingApprovals: 1 },
        questionTimeline,
      ),
    ).toBe("approval");

    expect(resolveConversationStatusMeta("approval")).toEqual({
      status: "approval",
      label: "待审批",
      pulse: true,
    });
    expect(resolveConversationStatusMeta("question")).toEqual({
      status: "question",
      label: "待回答",
      pulse: true,
    });
    expect(resolveConversationStatusMeta("running")).toEqual({
      status: "running",
      label: "运行中",
      pulse: true,
    });
    expect(resolveConversationStatusMeta("idle")).toEqual({
      status: "idle",
      label: "空闲",
      pulse: false,
    });
    expect(resolveConversationStatusMeta("done")).toEqual({
      status: "done",
      label: "已完成",
      pulse: false,
    });
  });

  it("Issue #427 (D8): deriveTurnIdleWarningView 仅在运行中且无待决门禁时呈现 10 分钟静默轻提示", () => {
    const baseSession: SessionSummary = {
      sessionId: "sess-idle",
      workspacePath: "D:/Repos/Auriga",
      harnessId: "codex",
      title: "静默测试",
      generation: { epoch: 1, uuid: "g-idle" },
      isRunning: true,
      queuedInputs: 0,
      pendingApprovals: 0,
      archived: false,
      isWorktree: false,
      worktreePath: null,
      worktreeCleaned: false,
      gitBranch: "main",
      model: "gpt-5-codex",
      permissionMode: null,
      idleWarning: {
        idleSecs: 605,
        triggeredAtMs: 1_765_000_000_000,
      },
      capabilities: {
        driverTrack: "native",
        supportsEffort: true,
        supportedEfforts: [],
        supportsSteer: true,
        supportsFork: true,
        supportsRevert: true,
        supportsReview: true,
        supportsStructuredDiff: true,
        supportsUsageTelemetry: true,
        supportsInteractiveApproval: true,
        supportsElicitation: true,
        supportsNativeResume: true,
        supportsExternalSessions: true,
        supportsExternalPreview: true,
        supportsImageAttachments: true,
        models: [],
        defaultModel: null,
        permissionModes: [],
        defaultPermissionMode: null,
        optionDescriptors: [],
      },
    };

    const emptyTimeline: SessionTimelineState = {
      nodeId: "local",
      sessionId: "sess-idle",
      generation: { epoch: 1, uuid: "g-idle" },
      lastEventSeq: 1,
      hasWriteGap: false,
      mainNextCursorTurn: null,
      subagentIndex: [],
      subagentTimelines: {},
      mainItems: [],
    };

    const view = deriveTurnIdleWarningView(baseSession, emptyTimeline);
    expect(view).toEqual({
      idleSecs: 605,
      triggeredAtMs: 1_765_000_000_000,
      message: "已 10 分钟无新输出，若在执行长构建或深度思考可继续等待",
    });

    // 回合终结 / 归档 / 挂起审批或提问时自动消退
    expect(deriveTurnIdleWarningView({ ...baseSession, isRunning: false }, emptyTimeline)).toBeNull();
    expect(deriveTurnIdleWarningView({ ...baseSession, archived: true }, emptyTimeline)).toBeNull();
    expect(
      deriveTurnIdleWarningView({ ...baseSession, pendingApprovals: 1 }, emptyTimeline),
    ).toBeNull();

    const elicitationTimeline: SessionTimelineState = {
      ...emptyTimeline,
      mainItems: [
        makeItem({
          itemKey: "el-1",
          kind: "elicitation_card",
          elicitationCard: {
            elicitationId: "el-1",
            mode: "form",
            status: "pending",
            allowCustomInput: false,
            subagentSessionId: null,
            submittedAnswer: null,
            questions: [],
          },
        }),
      ],
    };
    expect(deriveTurnIdleWarningView(baseSession, elicitationTimeline)).toBeNull();
  });

  it("Issue #420 (D10b): 待决 url 授权卡计入待处理门禁并抑制长静默提示，只读 diagnostic_notice 零污染提醒计数", () => {
    const baseSession: SessionSummary = {
      sessionId: "sess-d10b-idle",
      workspacePath: "D:/Repos/Auriga",
      harnessId: "codex-app-server",
      title: "d10b 门禁与只读提示",
      generation: { epoch: 1, uuid: "g-d10b" },
      isRunning: true,
      queuedInputs: 0,
      pendingApprovals: 0,
      archived: false,
      isWorktree: false,
      worktreePath: null,
      worktreeCleaned: false,
      gitBranch: "main",
      model: "test-model",
      permissionMode: null,
      idleWarning: {
        idleSecs: 605,
        triggeredAtMs: 1_765_000_000_000,
      },
      capabilities: {
        driverTrack: "native",
        supportsEffort: true,
        supportedEfforts: [],
        supportsSteer: true,
        supportsFork: true,
        supportsRevert: true,
        supportsReview: true,
        supportsStructuredDiff: true,
        supportsUsageTelemetry: true,
        supportsInteractiveApproval: true,
        supportsElicitation: true,
        supportsNativeResume: true,
        supportsExternalSessions: true,
        supportsExternalPreview: true,
        supportsImageAttachments: true,
        models: [],
        defaultModel: null,
        permissionModes: [],
        defaultPermissionMode: null,
        optionDescriptors: [],
      },
    };
    const diagOnlyTimeline: SessionTimelineState = {
      nodeId: "local",
      sessionId: "sess-d10b-idle",
      generation: { epoch: 1, uuid: "g-d10b" },
      lastEventSeq: 2,
      hasWriteGap: false,
      mainNextCursorTurn: null,
      subagentIndex: [],
      subagentTimelines: {},
      mainItems: [
        makeItem({
          itemKey: "diag-xss",
          kind: "diagnostic_notice",
          diagnosticNotice: {
            noticeId: "diag-xss",
            kind: "blocked_external_url_auth",
            method: null,
            summary: '<img src=x onerror="alert(1)">',
            subagentSessionId: null,
          },
        }),
      ],
    };
    expect(buildPendingAttentionSummary(diagOnlyTimeline).totalCount).toBe(0);
    expect(deriveTurnIdleWarningView(baseSession, diagOnlyTimeline)).not.toBeNull();

    const urlPendingTimeline: SessionTimelineState = {
      ...diagOnlyTimeline,
      mainItems: [
        ...diagOnlyTimeline.mainItems,
        makeItem({
          itemKey: "el-url-pending",
          kind: "elicitation_card",
          isComplete: false,
          elicitationCard: {
            elicitationId: "el-url-pending",
            mode: "url",
            status: "pending",
            allowCustomInput: false,
            subagentSessionId: null,
            submittedAnswer: null,
            questions: [],
            urlAuth: {
              scheme: "https",
              displayOrigin: "https://auth.example.com",
              displayHost: "auth.example.com",
              displayPath: "/oauth",
              hasQueryParams: true,
              message: "请授权",
              browserOpened: false,
            },
          },
        }),
      ],
    };
    expect(buildPendingAttentionSummary(urlPendingTimeline).totalCount).toBe(1);
    expect(deriveTurnIdleWarningView(baseSession, urlPendingTimeline)).toBeNull();
  });
});
