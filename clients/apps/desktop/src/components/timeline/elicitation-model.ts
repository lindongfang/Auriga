/**
 * 多子题结构化提问卡（`ElicitationCard`）纯 TypeScript 状态机与校验模型。
 *
 * 设计要点：
 * - 严格区分「推荐预选」与「已确认」进度计数：初始化根据 `recommended: true` 填入预选，但 `reviewed` 均为 `false`；
 * - 单选与多选点击已选项时均可自由取消最后一项（清空后自动取消该题 `reviewed` 标记）；
 * - 当 `allowCustomInput === false` 时禁止自定义文本并强制提交载荷 `customNote: null`；
 * - 单题或携带有合法推荐预选项时允许直接提交（仅当所有题目均无选中且无有效补充说明时禁止提交）。
 */

import type {
  ElicitationCardPayload,
  ElicitationDecisionInput,
  ElicitationQuestionWire,
} from "@auriga/contract-client";

/** 单个子问题的草稿态。 */
export interface ElicitationQuestionDraftState {
  readonly selectedIds: readonly string[];
  readonly reviewed: boolean;
}

/** 整张提问卡的草稿态。 */
export interface ElicitationDraftState {
  readonly activeIndex: number;
  readonly byQuestionId: Readonly<Record<string, ElicitationQuestionDraftState>>;
  readonly customNote: string;
}

/** 提问卡进度与提交校验摘要。 */
export interface ElicitationProgressSummary {
  readonly totalCount: number;
  readonly reviewedCount: number;
  readonly answeredCount: number;
  readonly allReviewed: boolean;
  readonly hasRecommendedDefaults: boolean;
  readonly canSubmit: boolean;
}

/** 提交按钮视觉主次形态。 */
export type ElicitationSubmitVariant = "primary" | "preselected" | "default";

/** 底部引导操作按钮动作描述。 */
export type ElicitationNextAction =
  | { readonly kind: "next"; readonly targetIndex: number; readonly label: string }
  | { readonly kind: "confirm_current"; readonly nextUnreviewedIndex: number; readonly label: string }
  | { readonly kind: "jump_unreviewed"; readonly targetIndex: number; readonly label: string }
  | { readonly kind: "none" };

/** 底部操作条展示与交互决策摘要。 */
export interface ElicitationFooterPlan {
  readonly activeIndex: number;
  readonly totalCount: number;
  readonly isCurrentReviewed: boolean;
  readonly firstUnreviewedOtherIndex: number;
  readonly nextAction: ElicitationNextAction;
  readonly submitVariant: ElicitationSubmitVariant;
  readonly submitLabel: string;
}

/** 根据服务端 `ElicitationCardPayload` 初始化草稿：填充 `recommended` 预选但保持 `reviewed: false`。 */
export function createInitialElicitationDraft(
  payload: ElicitationCardPayload,
): ElicitationDraftState {
  const byQuestionId: Record<string, ElicitationQuestionDraftState> = {};
  for (const q of payload.questions) {
    const recommendedIds = q.options
      .filter((opt) => opt.recommended)
      .map((opt) => opt.id);
    const initialIds = q.multiSelect
      ? recommendedIds
      : recommendedIds.slice(0, 1);
    byQuestionId[q.id] = {
      selectedIds: initialIds,
      reviewed: false,
    };
  }
  return {
    activeIndex: 0,
    byQuestionId,
    customNote: "",
  };
}

/** 判定单个子问题是否存在有效选项或卡片级补充说明。 */
export function hasEffectiveQuestionAnswer(
  draft: ElicitationDraftState,
  questionId: string,
  allowCustomInput: boolean,
): boolean {
  const entry = draft.byQuestionId[questionId];
  if (entry && entry.selectedIds.length > 0) {
    return true;
  }
  return allowCustomInput && draft.customNote.trim().length > 0;
}

/**
 * 切换某子题选项：
 * - 单选：已选中再次点击则取消最后一项（变空）；否则替换为仅选中该项并标记 `reviewed: true`；
 * - 多选：已选中则移除该项，否则追加，只要仍有选中或有效 `customNote` 标为 `reviewed: true`，清空则重置 `reviewed: false`。
 */
export function toggleElicitationOption(
  draft: ElicitationDraftState,
  question: ElicitationQuestionWire,
  optionId: string,
  allowCustomInput: boolean,
): ElicitationDraftState {
  const current = draft.byQuestionId[question.id] ?? {
    selectedIds: [],
    reviewed: false,
  };
  const alreadySelected = current.selectedIds.includes(optionId);
  let nextSelected: string[];

  if (question.multiSelect) {
    nextSelected = alreadySelected
      ? current.selectedIds.filter((id) => id !== optionId)
      : [...current.selectedIds, optionId];
  } else {
    nextSelected = alreadySelected ? [] : [optionId];
  }

  const hasValue =
    nextSelected.length > 0 ||
    (allowCustomInput && draft.customNote.trim().length > 0);

  return {
    ...draft,
    byQuestionId: {
      ...draft.byQuestionId,
      [question.id]: {
        selectedIds: nextSelected,
        reviewed: hasValue,
      },
    },
  };
}

/** 更新卡片级补充说明（受 `allowCustomInput` 门控）。 */
export function updateElicitationCustomNote(
  draft: ElicitationDraftState,
  note: string,
  allowCustomInput: boolean,
): ElicitationDraftState {
  if (!allowCustomInput) {
    return draft.customNote === "" ? draft : { ...draft, customNote: "" };
  }
  return {
    ...draft,
    customNote: note,
  };
}

/**
 * 切换当前焦点子题，并在离开原题时若原题已有有效回答或默认预选，则将其标为已确认（`reviewed: true`）。
 */
export function navigateElicitationQuestion(
  draft: ElicitationDraftState,
  payload: ElicitationCardPayload,
  nextIndex: number,
  markCurrentReviewed = true,
): ElicitationDraftState {
  const total = payload.questions.length;
  if (total === 0) {
    return draft;
  }
  const clamped = Math.max(0, Math.min(total - 1, nextIndex));
  const currentQ = payload.questions[draft.activeIndex];
  let nextByQ = draft.byQuestionId;

  if (markCurrentReviewed && currentQ) {
    const canMark = hasEffectiveQuestionAnswer(
      draft,
      currentQ.id,
      payload.allowCustomInput,
    );
    const curState = draft.byQuestionId[currentQ.id] ?? {
      selectedIds: [],
      reviewed: false,
    };
    if (canMark && !curState.reviewed) {
      nextByQ = {
        ...draft.byQuestionId,
        [currentQ.id]: {
          ...curState,
          reviewed: true,
        },
      };
    }
  }

  return {
    ...draft,
    activeIndex: clamped,
    byQuestionId: nextByQ,
  };
}

/** 计算进度计数与提交可用性。 */
export function getElicitationProgress(
  payload: ElicitationCardPayload,
  draft: ElicitationDraftState,
): ElicitationProgressSummary {
  const totalCount = payload.questions.length;
  const noteReady =
    payload.allowCustomInput && draft.customNote.trim().length > 0;
  let reviewedCount = 0;
  let answeredCount = 0;
  let hasRecommendedDefaults = false;

  for (const q of payload.questions) {
    if (q.options.some((opt) => opt.recommended)) {
      hasRecommendedDefaults = true;
    }
    const state = draft.byQuestionId[q.id];
    const hasSelection = Boolean(state && state.selectedIds.length > 0);
    if (hasSelection || noteReady) {
      answeredCount += 1;
      if (state?.reviewed) {
        reviewedCount += 1;
      }
    }
  }

  // 允许单题或带预选项的卡片直接提交，只要所有子题至少已有选择或存在有效补充说明。
  const allQuestionsAnswered =
    totalCount > 0 && answeredCount === totalCount;

  return {
    totalCount,
    reviewedCount,
    answeredCount,
    allReviewed: totalCount > 0 && reviewedCount === totalCount,
    hasRecommendedDefaults,
    canSubmit: allQuestionsAnswered || noteReady,
  };
}

/**
 * 确认当前焦点子题并自动定位到下一道尚未确认的题目（若无则停留在当前题）。
 */
export function confirmCurrentElicitationQuestion(
  draft: ElicitationDraftState,
  payload: ElicitationCardPayload,
): ElicitationDraftState {
  const total = payload.questions.length;
  if (total === 0) {
    return draft;
  }
  const activeIndex = Math.max(0, Math.min(total - 1, draft.activeIndex));
  const currentQ = payload.questions[activeIndex];
  if (!currentQ) {
    return draft;
  }

  const canMark = hasEffectiveQuestionAnswer(
    draft,
    currentQ.id,
    payload.allowCustomInput,
  );
  const curState = draft.byQuestionId[currentQ.id] ?? {
    selectedIds: [],
    reviewed: false,
  };
  const nextByQ =
    canMark && !curState.reviewed
      ? {
          ...draft.byQuestionId,
          [currentQ.id]: {
            ...curState,
            reviewed: true,
          },
        }
      : draft.byQuestionId;

  const firstUnreviewedOtherIndex = payload.questions.findIndex((q, idx) => {
    if (idx === activeIndex) {
      return false;
    }
    const entry = nextByQ[q.id];
    const hasVal =
      Boolean(entry && entry.selectedIds.length > 0) ||
      (payload.allowCustomInput && draft.customNote.trim().length > 0);
    return !(entry?.reviewed && hasVal);
  });

  return {
    ...draft,
    activeIndex: firstUnreviewedOtherIndex !== -1 ? firstUnreviewedOtherIndex : activeIndex,
    byQuestionId: nextByQ,
  };
}

/** 计算提问卡底部操作流（下一步/确认/跳转未读及提交按钮语义文案）。 */
export function resolveElicitationFooterPlan(
  payload: ElicitationCardPayload,
  draft: ElicitationDraftState,
  canInteract = true,
): ElicitationFooterPlan {
  const totalCount = payload.questions.length;
  const activeIndex =
    totalCount > 0 ? Math.max(0, Math.min(totalCount - 1, draft.activeIndex)) : 0;
  const progress = getElicitationProgress(payload, draft);

  const isQuestionReviewed = (q: ElicitationQuestionWire): boolean => {
    const entry = draft.byQuestionId[q.id];
    return Boolean(
      entry?.reviewed &&
        hasEffectiveQuestionAnswer(draft, q.id, payload.allowCustomInput),
    );
  };

  const currentQ = payload.questions[activeIndex];
  const curHasValue = currentQ
    ? hasEffectiveQuestionAnswer(draft, currentQ.id, payload.allowCustomInput)
    : false;
  const isCurrentReviewed = currentQ ? isQuestionReviewed(currentQ) : false;

  const firstUnreviewedOtherIndex = payload.questions.findIndex(
    (q, idx) => idx !== activeIndex && !isQuestionReviewed(q),
  );

  let nextAction: ElicitationNextAction = { kind: "none" };
  if (totalCount > 1 && activeIndex < totalCount - 1) {
    nextAction = {
      kind: "next",
      targetIndex: activeIndex + 1,
      label: canInteract
        ? `确认并下一题 (${activeIndex + 2}/${totalCount})`
        : `下一题 (${activeIndex + 2}/${totalCount})`,
    };
  } else if (!progress.allReviewed) {
    if (!isCurrentReviewed && curHasValue && canInteract) {
      let label = "确认选项";
      if (totalCount > 1) {
        label =
          firstUnreviewedOtherIndex !== -1
            ? `确认本题并看 Q${firstUnreviewedOtherIndex + 1}`
            : "确认本题";
      }
      nextAction = {
        kind: "confirm_current",
        nextUnreviewedIndex: firstUnreviewedOtherIndex,
        label,
      };
    } else if (totalCount > 1 && firstUnreviewedOtherIndex !== -1) {
      nextAction = {
        kind: "jump_unreviewed",
        targetIndex: firstUnreviewedOtherIndex,
        label: `查看未读 Q${firstUnreviewedOtherIndex + 1}`,
      };
    }
  }

  let submitVariant: ElicitationSubmitVariant = "default";
  let submitLabel = totalCount > 0 ? `提交回答 (${progress.reviewedCount}/${totalCount})` : "提交回答";

  if (progress.allReviewed) {
    submitVariant = "primary";
    submitLabel = `提交回答 (${totalCount}/${totalCount})`;
  } else if (progress.hasRecommendedDefaults && progress.canSubmit) {
    submitVariant = "preselected";
    submitLabel = `采用预选并提交 (已看 ${progress.reviewedCount}/${totalCount})`;
  }

  return {
    activeIndex,
    totalCount,
    isCurrentReviewed,
    firstUnreviewedOtherIndex,
    nextAction,
    submitVariant,
    submitLabel,
  };
}

/** 根据草稿生成符合契约的提交裁决输入（`allowCustomInput: false` 时强制 `customNote: null`）。 */
export function buildElicitationSubmitDecision(
  payload: ElicitationCardPayload,
  draft: ElicitationDraftState,
): ElicitationDecisionInput {
  const trimmedNote = payload.allowCustomInput ? draft.customNote.trim() : "";
  return {
    kind: "submit",
    answers: payload.questions.map((q) => ({
      questionId: q.id,
      selectedOptionIds: [...(draft.byQuestionId[q.id]?.selectedIds ?? [])],
    })),
    customNote: trimmedNote.length > 0 ? trimmedNote : null,
  };
}

/** 判定提问卡是否为 ACP `url` 模式外部网页授权确认请求。 */
export function isUrlAuthElicitation(payload: ElicitationCardPayload): boolean {
  return payload.mode === "url" || Boolean(payload.urlAuth);
}
