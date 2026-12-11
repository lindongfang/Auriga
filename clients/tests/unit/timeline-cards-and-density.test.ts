import { describe, expect, it } from "vitest";
import type {
  ApprovalCardPayload,
  ElicitationCardPayload,
  FileDiffPayload,
  ProjectedTimelineItem,
  SubagentTimelineState,
} from "@auriga/contract-client";
import {
  resolveApprovalPayloadView,
  resolveApprovalSelectedLabel,
} from "../../apps/desktop-workbench/src/components/timeline/ApprovalCard.js";
import {
  buildTimelineDisplayEntries,
  isEmptyTurnEndSentinel,
} from "../../apps/desktop-workbench/src/components/timeline/density.js";
import {
  buildElicitationSubmitDecision,
  confirmCurrentElicitationQuestion,
  createInitialElicitationDraft,
  getElicitationProgress,
  navigateElicitationQuestion,
  resolveElicitationFooterPlan,
  toggleElicitationOption,
  updateElicitationCustomNote,
} from "../../apps/desktop-workbench/src/components/timeline/elicitation-model.js";
import {
  countDiffPreviewLines,
  summarizeFileDiffTotals,
} from "../../apps/desktop-workbench/src/components/timeline/TurnFileChangesCard.js";

function makeBaseItem(
  overrides: Partial<ProjectedTimelineItem> & { itemKey: string; kind: ProjectedTimelineItem["kind"] },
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
    diagnosticNotice: null,
    ...overrides,
  };
}

describe("WP2 4 档展示密度、多题 Elicitation 状态机与卡片纯模型", () => {
  it("4 档展示密度过滤规则：zen 模式永不隐藏待审/待答/带待决门禁子代理/运行与失败工具", () => {
    const items: ProjectedTimelineItem[] = [
      makeBaseItem({ itemKey: "u1", kind: "user_prompt", anchorSeq: 1, text: "开始排查" }),
      makeBaseItem({ itemKey: "r1", kind: "reasoning_block", anchorSeq: 2, text: "思考中" }),
      makeBaseItem({ itemKey: "ro1", kind: "tool_call", anchorSeq: 3, text: "[read_file] a.ts" }),
      makeBaseItem({ itemKey: "ro2", kind: "tool_call", anchorSeq: 4, text: "[grep] foo" }),
      makeBaseItem({ itemKey: "a-mid", kind: "assistant_message", anchorSeq: 5, text: "中间过渡消息" }),
      makeBaseItem({
        itemKey: "tool-run",
        kind: "tool_call",
        anchorSeq: 6,
        isComplete: false,
        text: "[bash] cargo test",
      }),
      makeBaseItem({
        itemKey: "tool-fail",
        kind: "tool_call",
        anchorSeq: 7,
        isComplete: true,
        text: "[bash] exit failed: error code 1",
      }),
      makeBaseItem({
        itemKey: "err-unk",
        kind: "unknown",
        anchorSeq: 8,
        text: "异常：连接超时 failed",
      }),
      makeBaseItem({
        itemKey: "sub-gate",
        kind: "subagent_delegation",
        anchorSeq: 9,
        delegation: {
          delegationId: "d-gate",
          subagentSessionId: "sub-gate-1",
          parentSessionId: "sess-1",
          parentToolCallId: "tc-1",
          title: "子代理巡检",
          status: "completed",
        },
      }),
      makeBaseItem({
        itemKey: "sub-done",
        kind: "subagent_delegation",
        anchorSeq: 10,
        delegation: {
          delegationId: "d-done",
          subagentSessionId: "sub-done-1",
          parentSessionId: "sess-1",
          parentToolCallId: "tc-2",
          title: "已完成无待审子代理",
          status: "completed",
        },
      }),
      makeBaseItem({
        itemKey: "plan-1",
        kind: "plan_checklist",
        anchorSeq: 11,
        planChecklist: { title: "清单", items: [{ id: "1", text: "step", status: "completed" }] },
      }),
      makeBaseItem({
        itemKey: "diff-1",
        kind: "file_diff",
        anchorSeq: 12,
        fileDiff: { itemId: "turn-diff", totalRawBytes: 12, files: [] },
      }),
      makeBaseItem({
        itemKey: "appr-pending",
        kind: "approval_card",
        anchorSeq: 13,
        approvalCard: {
          approvalId: "ap-1",
          toolCallId: "tc-ap",
          toolName: "write_file",
          status: "pending",
          selectedOptionId: null,
          options: [],
          subagentSessionId: null,
        },
      }),
      makeBaseItem({
        itemKey: "elicit-pending",
        kind: "elicitation_card",
        anchorSeq: 14,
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
      makeBaseItem({
        itemKey: "usage-1",
        kind: "turn_usage",
        anchorSeq: 15,
        turnUsage: {
          last: {
            inputTokens: 100,
            cachedInputTokens: 40,
            cacheWriteInputTokens: 0,
            outputTokens: 50,
            reasoningOutputTokens: 0,
            totalTokens: 150,
          },
          total: {
            inputTokens: 100,
            cachedInputTokens: 40,
            cacheWriteInputTokens: 0,
            outputTokens: 50,
            reasoningOutputTokens: 0,
            totalTokens: 150,
          },
        },
      }),
      makeBaseItem({
        itemKey: "a-final",
        kind: "assistant_message",
        anchorSeq: 16,
        text: "最终结论",
      }),
    ];

    const subagentTimelines: Record<string, SubagentTimelineState> = {
      "sub-gate-1": {
        subagentSessionId: "sub-gate-1",
        hasLoadedHistory: true,
        hasWriteGap: false,
        nextCursorTurn: null,
        items: [
          makeBaseItem({
            itemKey: "sub-ap-item",
            kind: "approval_card",
            subagentSessionId: "sub-gate-1",
            approvalCard: {
              approvalId: "ap-sub",
              toolCallId: "tc-sub",
              toolName: "git_status",
              status: "pending",
              selectedOptionId: null,
              options: [],
              subagentSessionId: "sub-gate-1",
            },
          }),
        ],
      },
      "sub-done-1": {
        subagentSessionId: "sub-done-1",
        hasLoadedHistory: true,
        hasWriteGap: false,
        nextCursorTurn: null,
        items: [],
      },
    };

    const expandedEntries = buildTimelineDisplayEntries(items, "expanded", { subagentTimelines });
    expect(expandedEntries.some((e) => e.kind === "readonly_tool_group")).toBe(true);
    expect(expandedEntries.some((e) => e.kind === "compact_work_fold")).toBe(false);
    const finalInExpanded = expandedEntries.find(
      (e) => e.kind === "item" && e.item.itemKey === "a-final",
    );
    expect(
      finalInExpanded?.kind === "item" && finalInExpanded.associatedTurnUsage?.last.totalTokens,
    ).toBe(150);

    const allEntries = buildTimelineDisplayEntries(items, "all", { subagentTimelines });
    expect(allEntries.some((e) => e.kind === "readonly_tool_group")).toBe(true);
    const finalInAll = allEntries.find((e) => e.kind === "item" && e.item.itemKey === "a-final");
    expect(finalInAll?.kind === "item" && finalInAll.associatedTurnUsage?.last.totalTokens).toBe(150);

    const compactEntries = buildTimelineDisplayEntries(items, "compact", { subagentTimelines });
    expect(compactEntries.some((e) => e.kind === "compact_work_fold")).toBe(true);
    const compactItemKeys = compactEntries
      .filter((e) => e.kind === "item")
      .map((e) => e.item.itemKey);
    expect(compactItemKeys).toContain("tool-run");
    expect(compactItemKeys).toContain("tool-fail");
    expect(compactItemKeys).toContain("sub-gate");
    expect(compactItemKeys).not.toContain("sub-done");

    const zenEntries = buildTimelineDisplayEntries(items, "zen", { subagentTimelines });
    const zenKeys = zenEntries
      .filter((e) => e.kind === "item")
      .map((e) => e.item.itemKey);
    expect(zenKeys).toEqual([
      "u1",
      "a-mid", // 待决门禁/子代理门禁紧邻前序助手上下文必须保留
      "tool-run",
      "tool-fail",
      "err-unk",
      "sub-gate",
      "appr-pending",
      "elicit-pending",
      "a-final",
    ]);
    const finalInZen = zenEntries.find((e) => e.kind === "item" && e.item.itemKey === "a-final");
    expect(finalInZen?.kind === "item" && finalInZen.associatedTurnUsage).toBeUndefined();
  });

  it("ElicitationCard 状态机：区分推荐预选与已确认、自由取消最后一项与 allowCustomInput 门控", () => {
    const multiPayload: ElicitationCardPayload = {
      elicitationId: "el-multi",
      mode: "form",
      status: "pending",
      allowCustomInput: false,
      subagentSessionId: null,
      submittedAnswer: null,
      questions: [
        {
          id: "q1",
          shortStem: "范围",
          prompt: "选择验证范围",
          multiSelect: false,
          options: [
            { id: "opt-a", label: "核心", description: null, recommended: true },
            { id: "opt-b", label: "全量", description: null, recommended: false },
          ],
        },
        {
          id: "q2",
          shortStem: "标签",
          prompt: "选择特性标签",
          multiSelect: true,
          options: [
            { id: "tag-1", label: "Chromium", description: null, recommended: true },
            { id: "tag-2", label: "WebKit", description: null, recommended: false },
          ],
        },
      ],
    };

    let draft = createInitialElicitationDraft(multiPayload);
    const p0 = getElicitationProgress(multiPayload, draft);
    expect(p0.reviewedCount).toBe(0);
    expect(p0.hasRecommendedDefaults).toBe(true);
    expect(p0.canSubmit).toBe(true);

    // 即使 allowCustomInput: false 传入补充文本也应被忽略
    draft = updateElicitationCustomNote(draft, "should ignore", false);
    expect(draft.customNote).toBe("");

    // 单选允许取消最后一项
    draft = toggleElicitationOption(draft, multiPayload.questions[0]!, "opt-a", false);
    expect(draft.byQuestionId.q1?.selectedIds).toEqual([]);
    expect(draft.byQuestionId.q1?.reviewed).toBe(false);
    expect(getElicitationProgress(multiPayload, draft).canSubmit).toBe(false);

    // 选中并翻页到第 2 题，q1 标为已确认
    draft = toggleElicitationOption(draft, multiPayload.questions[0]!, "opt-b", false);
    draft = navigateElicitationQuestion(draft, multiPayload, 1);
    expect(draft.activeIndex).toBe(1);
    expect(getElicitationProgress(multiPayload, draft).reviewedCount).toBe(1);

    // 多选允许取消最后一项并在重新选中后提交
    draft = toggleElicitationOption(draft, multiPayload.questions[1]!, "tag-1", false);
    expect(draft.byQuestionId.q2?.selectedIds).toEqual([]);
    expect(draft.byQuestionId.q2?.reviewed).toBe(false);

    draft = toggleElicitationOption(draft, multiPayload.questions[1]!, "tag-2", false);
    const decision = buildElicitationSubmitDecision(multiPayload, draft);
    expect(decision).toEqual({
      kind: "submit",
      answers: [
        { questionId: "q1", selectedOptionIds: ["opt-b"] },
        { questionId: "q2", selectedOptionIds: ["tag-2"] },
      ],
      customNote: null,
    });
  });

  it("识别 ApprovalCard 命令/补丁双形态与 TurnFileChangesCard Diff 增删统计", () => {
    const baseApproval: ApprovalCardPayload = {
      approvalId: "ap-patch",
      toolCallId: "tc-1",
      toolName: "apply_patch",
      status: "pending",
      selectedOptionId: null,
      options: [],
      subagentSessionId: null,
    };

    expect(resolveApprovalPayloadView(baseApproval, "cargo test --workspace").mode).toBe(
      "command",
    );

    const diffPayload: FileDiffPayload = {
      itemId: "turn-diff",
      totalRawBytes: 120,
      files: [
        {
          path: "src/app.ts",
          kind: "update",
          movePath: null,
          byteLen: 120,
          truncated: false,
          diffBlobId: null,
          preview: "--- a/src/app.ts\n+++ b/src/app.ts\n@@ -1,2 +1,3 @@\n-old\n+new1\n+new2",
        },
      ],
    };

    expect(resolveApprovalPayloadView(baseApproval, null, diffPayload).mode).toBe("patch");
    expect(countDiffPreviewLines(diffPayload.files[0]!.preview)).toEqual({
      additions: 2,
      deletions: 1,
    });
    expect(summarizeFileDiffTotals(diffPayload)).toEqual({
      additions: 2,
      deletions: 1,
    });
  });

  it("ElicitationCard 底部操作流：推荐预选提交、确认并下一题、跳未读与只读浏览不误标已确认", () => {
    const payload: ElicitationCardPayload = {
      elicitationId: "el-flow",
      mode: "form",
      status: "pending",
      allowCustomInput: false,
      subagentSessionId: null,
      submittedAnswer: null,
      questions: [
        {
          id: "q1",
          shortStem: "范围",
          prompt: "选择范围",
          multiSelect: false,
          options: [{ id: "o1", label: "核心", description: null, recommended: true }],
        },
        {
          id: "q2",
          shortStem: "目标",
          prompt: "选择目标",
          multiSelect: true,
          options: [{ id: "o2", label: "Chromium", description: null, recommended: true }],
        },
      ],
    };

    let draft = createInitialElicitationDraft(payload);
    // 初始第 1 题：底部引导为「确认并下一题 (2/2)」，提交为「采用预选并提交 (已看 0/2)」
    const plan0 = resolveElicitationFooterPlan(payload, draft, true);
    expect(plan0.nextAction).toEqual({
      kind: "next",
      targetIndex: 1,
      label: "确认并下一题 (2/2)",
    });
    expect(plan0.submitVariant).toBe("preselected");
    expect(plan0.submitLabel).toBe("采用预选并提交 (已看 0/2)");

    // 只读态下显示中性「下一题 (2/2)」，且翻页不标记已确认
    const roPlan0 = resolveElicitationFooterPlan(payload, draft, false);
    expect(roPlan0.nextAction).toEqual({
      kind: "next",
      targetIndex: 1,
      label: "下一题 (2/2)",
    });

    // 跳至第 2 题但未确认第 1 题时：提示「确认本题并看 Q1」
    draft = navigateElicitationQuestion(draft, payload, 1, false);
    const planAtQ2WithoutQ1 = resolveElicitationFooterPlan(payload, draft, true);
    expect(planAtQ2WithoutQ1.nextAction).toEqual({
      kind: "confirm_current",
      nextUnreviewedIndex: 0,
      label: "确认本题并看 Q1",
    });

    // 确认第 2 题后自动跳回未读 Q1，随后在 Q1 显示「确认并下一题 (2/2)」，点下一步后全部已确认
    draft = confirmCurrentElicitationQuestion(draft, payload);
    expect(draft.activeIndex).toBe(0);
    const planBackAtQ1 = resolveElicitationFooterPlan(payload, draft, true);
    expect(planBackAtQ1.nextAction).toEqual({
      kind: "next",
      targetIndex: 1,
      label: "确认并下一题 (2/2)",
    });

    // 在末题 Q2 且 Q1 已确认时，显示「确认本题」
    let seqDraft = createInitialElicitationDraft(payload);
    seqDraft = navigateElicitationQuestion(seqDraft, payload, 1, true);
    const planAtLastWithQ1Done = resolveElicitationFooterPlan(payload, seqDraft, true);
    expect(planAtLastWithQ1Done.nextAction).toEqual({
      kind: "confirm_current",
      nextUnreviewedIndex: -1,
      label: "确认本题",
    });

    // 确认 Q1 后全部已确认，主提交按钮激活
    draft = navigateElicitationQuestion(draft, payload, 1, true);
    const planAllDone = resolveElicitationFooterPlan(payload, draft, true);
    expect(planAllDone.nextAction).toEqual({ kind: "none" });
    expect(planAllDone.submitVariant).toBe("primary");
    expect(planAllDone.submitLabel).toBe("提交回答 (2/2)");

    // 单题未确认但有预选时显示「确认选项」
    const singlePayload: ElicitationCardPayload = {
      ...payload,
      questions: [payload.questions[0]!],
    };
    const singleDraft = createInitialElicitationDraft(singlePayload);
    expect(resolveElicitationFooterPlan(singlePayload, singleDraft, true).nextAction).toEqual({
      kind: "confirm_current",
      nextUnreviewedIndex: -1,
      label: "确认选项",
    });
  });

  it("resolveApprovalSelectedLabel 优先回显选项中文 label，避免裸露内部 optionId", () => {
    const approved: ApprovalCardPayload = {
      approvalId: "ap-label",
      toolCallId: "tc-1",
      toolName: "shell_exec",
      status: "approved",
      selectedOptionId: "allow_once",
      options: [
        {
          optionId: "allow_once",
          optionIdRawJson: '"allow_once"',
          label: "仅本次允许",
          kind: "allow_once",
          rawJson: "{}",
        },
      ],
      subagentSessionId: null,
    };
    expect(resolveApprovalSelectedLabel(approved)).toBe("仅本次允许");
    expect(
      resolveApprovalSelectedLabel({
        ...approved,
        selectedOptionId: "custom_id",
      }),
    ).toBe("custom_id");
  });

  it("turn_usage 归属策略：同 turnIndex 优先、交互段内就近关联、绝不跨 user_prompt 误挂", () => {
    const makeUsage = (totalTokens: number) => ({
      last: {
        inputTokens: totalTokens - 50,
        cachedInputTokens: 20,
        cacheWriteInputTokens: 0,
        outputTokens: 50,
        reasoningOutputTokens: 0,
        totalTokens,
      },
      total: {
        inputTokens: totalTokens - 50,
        cachedInputTokens: 20,
        cacheWriteInputTokens: 0,
        outputTokens: 50,
        reasoningOutputTokens: 0,
        totalTokens,
      },
    });

    const items: ProjectedTimelineItem[] = [
      // 段 1：turnIndex 偏差（assistant=0, turn_usage=1），同段未跨 user_prompt 应就近归并
      makeBaseItem({ itemKey: "u-seg1", kind: "user_prompt", turnIndex: 0, anchorSeq: 1, text: "第一问" }),
      makeBaseItem({ itemKey: "a-seg1", kind: "assistant_message", turnIndex: 0, anchorSeq: 2, text: "第一答" }),
      makeBaseItem({
        itemKey: "tu-seg1-near",
        kind: "turn_usage",
        turnIndex: 1,
        anchorSeq: 3,
        turnUsage: makeUsage(320),
      }),
      // 段 2：跨 user_prompt 后只有纯工具无助手，绝不误挂到上一段 a-seg1，应保留独立 turn_usage
      makeBaseItem({ itemKey: "u-seg2", kind: "user_prompt", turnIndex: 2, anchorSeq: 4, text: "第二问" }),
      makeBaseItem({ itemKey: "t-seg2", kind: "tool_call", turnIndex: 2, anchorSeq: 5, text: "[bash] ls" }),
      makeBaseItem({
        itemKey: "tu-seg2-orphan",
        kind: "turn_usage",
        turnIndex: 2,
        anchorSeq: 6,
        turnUsage: makeUsage(480),
      }),
      // 段 3：同 turnIndex 精准匹配最后一个已完成助手
      makeBaseItem({ itemKey: "u-seg3", kind: "user_prompt", turnIndex: 3, anchorSeq: 7, text: "第三问" }),
      makeBaseItem({ itemKey: "a-seg3-first", kind: "assistant_message", turnIndex: 3, anchorSeq: 8, text: "草稿" }),
      makeBaseItem({ itemKey: "a-seg3-last", kind: "assistant_message", turnIndex: 3, anchorSeq: 9, text: "定稿" }),
      makeBaseItem({
        itemKey: "tu-seg3-exact",
        kind: "turn_usage",
        turnIndex: 3,
        anchorSeq: 10,
        turnUsage: makeUsage(960),
      }),
    ];

    const entries = buildTimelineDisplayEntries(items, "all");
    const keys = entries
      .filter((e) => e.kind === "item")
      .map((e) => e.item.itemKey);

    expect(keys).toEqual([
      "u-seg1",
      "a-seg1",
      "u-seg2",
      "t-seg2",
      "tu-seg2-orphan",
      "u-seg3",
      "a-seg3-first",
      "a-seg3-last",
    ]);

    const seg1Asst = entries.find((e) => e.kind === "item" && e.item.itemKey === "a-seg1");
    expect(seg1Asst?.kind === "item" && seg1Asst.associatedTurnUsage?.last.totalTokens).toBe(320);

    const seg3First = entries.find((e) => e.kind === "item" && e.item.itemKey === "a-seg3-first");
    expect(seg3First?.kind === "item" && seg3First.associatedTurnUsage).toBeUndefined();

    const seg3Last = entries.find((e) => e.kind === "item" && e.item.itemKey === "a-seg3-last");
    expect(seg3Last?.kind === "item" && seg3Last.associatedTurnUsage?.last.totalTokens).toBe(960);

    // zen 模式下仍隐藏独立 turn_usage 与所有 associatedTurnUsage
    const zenEntries = buildTimelineDisplayEntries(items, "zen");
    const zenKeys = zenEntries
      .filter((e) => e.kind === "item")
      .map((e) => e.item.itemKey);
    expect(zenKeys).not.toContain("tu-seg2-orphan");
  });

  it("过滤后端空正文 turn_end 哨兵并把 turn_usage 正确归并回真实助手消息", () => {
    const makeUsage = (totalTokens: number) => ({
      last: {
        inputTokens: totalTokens - 13,
        cachedInputTokens: 7552,
        cacheWriteInputTokens: 0,
        outputTokens: 13,
        reasoningOutputTokens: 0,
        totalTokens,
      },
      total: {
        inputTokens: totalTokens - 13,
        cachedInputTokens: 7552,
        cacheWriteInputTokens: 0,
        outputTokens: 13,
        reasoningOutputTokens: 0,
        totalTokens,
      },
    });

    const items: ProjectedTimelineItem[] = [
      makeBaseItem({
        itemKey: "t0:user",
        kind: "user_prompt",
        turnIndex: 0,
        anchorSeq: 1,
        text: "你好",
      }),
      makeBaseItem({
        itemKey: "t0:asst:1",
        kind: "assistant_message",
        turnIndex: 0,
        anchorSeq: 2,
        isComplete: true,
        text: "你好！今天想一起做点什么？",
      }),
      makeBaseItem({
        itemKey: "t0:turn_end",
        kind: "assistant_message",
        turnIndex: 0,
        anchorSeq: 13,
        isComplete: true,
        text: "",
      }),
      makeBaseItem({
        itemKey: "t0:usage",
        kind: "turn_usage",
        turnIndex: 0,
        anchorSeq: 14,
        turnUsage: makeUsage(22054),
      }),
      // 未完成流式空占位绝不应被过滤
      makeBaseItem({
        itemKey: "t1:user",
        kind: "user_prompt",
        turnIndex: 1,
        anchorSeq: 15,
        text: "下一轮提问",
      }),
      makeBaseItem({
        itemKey: "t1:asst:streaming",
        kind: "assistant_message",
        turnIndex: 1,
        anchorSeq: 16,
        isComplete: false,
        text: "",
      }),
    ];

    expect(isEmptyTurnEndSentinel(items[1]!)).toBe(false);
    expect(isEmptyTurnEndSentinel(items[2]!)).toBe(true);
    expect(isEmptyTurnEndSentinel(items[4]!)).toBe(false);

    for (const mode of ["expanded", "all", "compact", "zen"] as const) {
      const entries = buildTimelineDisplayEntries(items, mode);
      const itemKeys = entries
        .filter((e) => e.kind === "item")
        .map((e) => e.item.itemKey);
      expect(itemKeys).not.toContain("t0:turn_end");
      expect(itemKeys).toContain("t0:asst:1");
      expect(itemKeys).toContain("t1:asst:streaming");

      const realAsst = entries.find(
        (e) => e.kind === "item" && e.item.itemKey === "t0:asst:1",
      );
      if (mode === "zen") {
        expect(realAsst?.kind === "item" && realAsst.associatedTurnUsage).toBeUndefined();
      } else {
        expect(
          realAsst?.kind === "item" &&
            realAsst.associatedTurnUsage?.last.totalTokens,
        ).toBe(22054);
      }
    }
  });

  it("Issue #427 (D10a): resolveApprovalSelectedLabel 缺失 label 时按 kind 补中文默认文案", async () => {
    const { resolveApprovalSelectedLabel } = await import(
      "../../apps/desktop-workbench/src/components/timeline/ApprovalCard.js"
    );
    expect(
      resolveApprovalSelectedLabel({
        approvalId: "ap-1",
        toolCallId: "tc-1",
        toolName: "exec_command",
        status: "approved",
        selectedOptionId: "allow_once",
        options: [
          {
            optionId: "allow_once",
            optionIdRawJson: '"allow_once"',
            label: null,
            kind: "allow_once",
            rawJson: "{}",
          },
        ],
        subagentSessionId: null,
      }),
    ).toBe("仅本次允许");
  });

  it("Issue #420 (D10b): 密度模式永不隐藏 diagnostic_notice 与待决 url 授权卡，且外部预览映射完整", async () => {
    const { isUrlAuthElicitation } = await import(
      "../../apps/desktop-workbench/src/components/timeline/elicitation-model.js"
    );
    const { resolveExternalPreviewItemMeta } = await import(
      "../../apps/desktop-workbench/src/components/external-preview-model.js"
    );

    const urlCard: ElicitationCardPayload = {
      elicitationId: "el-url-density",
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
        message: "请完成网页认证",
        browserOpened: false,
      },
    };
    expect(isUrlAuthElicitation(urlCard)).toBe(true);
    expect(resolveExternalPreviewItemMeta("diagnostic_notice").label).toBe("诊断提示");

    const items: ProjectedTimelineItem[] = [
      makeBaseItem({
        itemKey: "t1:diag:1",
        kind: "diagnostic_notice",
        anchorSeq: 1,
        diagnosticNotice: {
          noticeId: "diag-1",
          kind: "unsupported_reverse_request",
          method: "experimental/unknownMethod",
          summary: "已返回 -32601，未阻断执行",
          subagentSessionId: null,
        },
      }),
      makeBaseItem({
        itemKey: "elicitation:el-url-density",
        kind: "elicitation_card",
        anchorSeq: 2,
        isComplete: false,
        elicitationCard: urlCard,
      }),
    ];

    for (const mode of ["expanded", "all", "compact", "zen"] as const) {
      const entries = buildTimelineDisplayEntries(items, mode);
      const keys = entries.filter((e) => e.kind === "item").map((e) => e.item.itemKey);
      expect(keys).toContain("t1:diag:1");
      expect(keys).toContain("elicitation:el-url-density");
    }
  });

  it("Issue #420 (D10b): mock-transport 严格执行 url 模式 LocalOwnerOnly 权鉴且拒绝时零消费待决卡片", async () => {
    const { createMockWorkbenchTransport } = await import(
      "../../apps/desktop-workbench/src/workbench/mock-transport.js"
    );
    const hello = {
      protocolVersion: 1 as const,
      productVersion: "0.1.0",
      clientKind: "remote_web" as const,
      features: ["cursor_stream", "sessions_summary", "host_status"] as const,
    };
    const urlCard: ElicitationCardPayload = {
      elicitationId: "el-url-unit-1",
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
        displayPath: "/oauth/authorize",
        hasQueryParams: true,
        message: "请在宿主机完成外部授权",
        browserOpened: false,
      },
    };

    const remoteMock = createMockWorkbenchTransport("remote_client");
    await remoteMock.transport.handshake(hello);
    remoteMock.host.injectUrlElicitationCard("sess-alpha", "unit-el-url-1", urlCard);

    await expect(
      remoteMock.transport.sendCommand("open-rem", "elicitation_open_url", {
        sessionId: "sess-alpha",
        elicitationId: "el-url-unit-1",
      }),
    ).rejects.toMatchObject({ category: "unauthorized" });
    await expect(
      remoteMock.transport.sendCommand("resp-rem", "elicitation_respond", {
        sessionId: "sess-alpha",
        elicitationId: "el-url-unit-1",
        decision: { kind: "url_auth_completed" },
      }),
    ).rejects.toMatchObject({ category: "unauthorized" });

    // 验证未授权调用未消费未决卡片
    const remotePage = await remoteMock.transport.sendCommand("hist-rem", "session_history_page", {
      sessionId: "sess-alpha",
      generation: null,
      subagentSessionId: null,
      direction: "backward_from_latest",
      cursorTurn: null,
      turnsPerPage: 20,
    });
    const stillPending = remotePage.items.find((it) => it.itemKey === "unit-el-url-1");
    expect(stillPending?.elicitationCard?.status).toBe("pending");
    expect(stillPending?.elicitationCard?.urlAuth?.browserOpened).toBe(false);

    // 验证本机桌面所有者顺序完成 browserOpened 与 url_auth_completed 裁决
    const ownerMock = createMockWorkbenchTransport("local_owner");
    await ownerMock.transport.handshake({ ...hello, clientKind: "local_workbench" });
    ownerMock.host.injectUrlElicitationCard("sess-alpha", "unit-el-url-owner", {
      ...urlCard,
      elicitationId: "el-url-unit-owner",
    });

    const openRes = await ownerMock.transport.sendCommand("open-own", "elicitation_open_url", {
      sessionId: "sess-alpha",
      elicitationId: "el-url-unit-owner",
    });
    expect(openRes.opened).toBe(true);

    const respRes = await ownerMock.transport.sendCommand("resp-own", "elicitation_respond", {
      sessionId: "sess-alpha",
      elicitationId: "el-url-unit-owner",
      decision: { kind: "url_auth_completed" },
    });
    expect(respRes.status).toBe("submitted");
  });
});
