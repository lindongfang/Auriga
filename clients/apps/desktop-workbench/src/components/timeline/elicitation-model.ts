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
