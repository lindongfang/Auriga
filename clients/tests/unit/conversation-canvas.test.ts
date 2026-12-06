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
    expect(summary.items[0]?.kind).toBe("elicitation");
    expect(summary.items[0]?.id).toBe("el-1");
    expect(summary.items[1]?.id).toBe("ap-main");
    expect(summary.items[1]?.highRisk).toBe(true);
    expect(summary.items[2]?.id).toBe("ap-grand");
    expect(summary.items[2]?.ancestryPath).toEqual(["sub-1", "sub-nested-2"]);
    expect(summary.items[2]?.sourceLabel).toBe("孙子代理");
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
});
