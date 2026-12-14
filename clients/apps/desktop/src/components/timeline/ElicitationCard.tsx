/**
 * 左右翻页多子题结构化提问卡（`ElicitationCard`）：
 * - 严格区分「推荐预选」与「已确认」计数；
 * - 支持顶部题号 Tab 与底部上一题/下一题翻页、单/多选自由取消最后一项、受 `allowCustomInput` 门控的补充说明框；
 * - 提交或跳过后立即终态锁定，支持「全部对照 / 左右翻看」完整回显所提交答案。
 */

import { For, Show, createEffect, createMemo, createSignal, untrack } from "solid-js";
import type {
  ElicitationCardPayload,
  ElicitationDecisionInput,
  ElicitationQuestionWire,
} from "@auriga/contract-client";
import { Icon } from "../ui/Icon.js";
import { createApprovalSubmitGuard } from "./helpers.js";
import {
  buildElicitationSubmitDecision,
  confirmCurrentElicitationQuestion,
  createInitialElicitationDraft,
  getElicitationProgress,
  isUrlAuthElicitation,
  navigateElicitationQuestion,
  resolveElicitationFooterPlan,
  toggleElicitationOption,
  updateElicitationCustomNote,
  type ElicitationDraftState,
} from "./elicitation-model.js";

export interface ElicitationCardProps {
  readonly itemKey: string;
  readonly elicitation: ElicitationCardPayload;
  readonly canInteract: boolean;
  readonly isLocalOwner?: boolean | undefined;
  readonly showIcons?: boolean | undefined;
  readonly onRespond?:
    | ((elicitationId: string, decision: ElicitationDecisionInput) => Promise<void>)
    | undefined;
  readonly onOpenUrl?: ((elicitationId: string) => Promise<void>) | undefined;
  readonly onJumpToSubagent?: ((subagentSessionId: string) => void) | undefined;
}

function resolveQuestionShortLabel(
  question: ElicitationQuestionWire,
  index: number,
): string {
  const stem = question.shortStem?.trim();
  if (stem && stem.length > 0) {
    return stem;
  }
  return `问题 ${index + 1}`;
}

export function ElicitationCard(props: ElicitationCardProps) {
  const [draft, setDraft] = createSignal<ElicitationDraftState>(
    untrack(() => createInitialElicitationDraft(props.elicitation)),
  );
  const [submitting, setSubmitting] = createSignal(false);
  const [errorMsg, setErrorMsg] = createSignal<string | null>(null);
  const [echoMode, setEchoMode] = createSignal<"all" | "paged">("all");
  const [echoIndex, setEchoIndex] = createSignal(0);
  const submitGuard = createApprovalSubmitGuard();

  let lastInitId = untrack(() => props.elicitation.elicitationId);
  createEffect(() => {
    const nextId = props.elicitation.elicitationId;
    if (nextId !== lastInitId) {
      lastInitId = nextId;
      setDraft(createInitialElicitationDraft(props.elicitation));
      setErrorMsg(null);
      setEchoIndex(0);
    }
  });

  const isPending = () => props.elicitation.status === "pending";
  const isCancelled = () => props.elicitation.status === "cancelled";
  const isUrlMode = () =>
    isUrlAuthElicitation(props.elicitation) && Boolean(props.elicitation.urlAuth);
  const [openingUrl, setOpeningUrl] = createSignal(false);
  const canOperateUrlAuth = () =>
    Boolean(isPending() && props.canInteract && props.isLocalOwner === true);
  const totalQuestions = () => props.elicitation.questions.length;
  const progress = createMemo(() =>
    getElicitationProgress(props.elicitation, draft()),
  );
  const activeQuestionIndex = createMemo(() => {
    const len = props.elicitation.questions.length;
    if (len === 0) {
      return 0;
    }
    return Math.max(0, Math.min(len - 1, draft().activeIndex));
  });
  const activeQuestion = createMemo(() => {
    const questions = props.elicitation.questions;
    return questions[activeQuestionIndex()];
  });
  const footerPlan = createMemo(() =>
    resolveElicitationFooterPlan(props.elicitation, draft(), props.canInteract),
  );
  const nextStepAction = createMemo(() => {
    const act = footerPlan().nextAction;
    return act.kind === "next" ? act : null;
  });
  const confirmCurrentAction = createMemo(() => {
    const act = footerPlan().nextAction;
    return act.kind === "confirm_current" ? act : null;
  });
  const jumpUnreviewedAction = createMemo(() => {
    const act = footerPlan().nextAction;
    return act.kind === "jump_unreviewed" ? act : null;
  });
  const submitVariantClass = () => {
    switch (footerPlan().submitVariant) {
      case "primary":
        return "desktop-button tl-btn-compact tl-elicit-btn-submit-primary";
      case "preselected":
        return "desktop-button tl-btn-compact tl-elicit-btn-submit-preselected";
      default:
        return "desktop-button tl-btn-compact tl-elicit-btn-submit-secondary";
    }
  };

  const submitDecision = async (decision: ElicitationDecisionInput) => {
    if (
      !isPending() ||
      !props.canInteract ||
      !props.onRespond ||
      !submitGuard.tryBegin()
    ) {
      return;
    }
    setSubmitting(true);
    setErrorMsg(null);
    try {
      await props.onRespond(props.elicitation.elicitationId, decision);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      submitGuard.finish();
      setSubmitting(false);
    }
  };

  const handleSubmit = () => {
    if (!progress().canSubmit) {
      return;
    }
    const decision = buildElicitationSubmitDecision(props.elicitation, draft());
    void submitDecision(decision);
  };

  const handleOpenExternalBrowser = async () => {
    if (!canOperateUrlAuth() || !props.onOpenUrl || openingUrl()) {
      return;
    }
    setOpeningUrl(true);
    setErrorMsg(null);
    try {
      await props.onOpenUrl(props.elicitation.elicitationId);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setOpeningUrl(false);
    }
  };

  const resolveOptionLabels = (
    q: ElicitationQuestionWire,
    selectedIds: readonly string[],
  ): readonly string[] => {
    const byId = new Map(q.options.map((o) => [o.id, o.label]));
    return selectedIds.map((id) => byId.get(id) ?? id);
  };

  const echoRecords = createMemo(() => {
    const snap = props.elicitation.submittedAnswer;
    const ansMap = new Map(
      (snap?.answers ?? []).map((a) => [a.questionId, a.selectedOptionIds]),
    );
    return props.elicitation.questions.map((q, idx) => {
      const selectedIds = ansMap.get(q.id) ?? [];
      return {
        index: idx,
        question: q,
        selectedLabels: resolveOptionLabels(q, selectedIds),
      };
    });
  });

  const activeEchoRecord = createMemo(() => {
    const recs = echoRecords();
    const idx = Math.max(0, Math.min(recs.length - 1, echoIndex()));
    return recs[idx];
  });

  const badgeText = () => {
    const p = progress();
    if (p.allReviewed) {
      return `已确认 ${p.totalCount}/${p.totalCount}`;
    }
    return p.hasRecommendedDefaults
      ? `已确认 ${p.reviewedCount}/${p.totalCount} · 含推荐预选`
      : `已确认 ${p.reviewedCount}/${p.totalCount}`;
  };

  return (
    <section
      class={
        isUrlMode()
          ? "tl-card tl-card-elicitation tl-card-elicitation-url"
          : "tl-card tl-card-elicitation"
      }
      data-testid={`elicitation-card-${props.elicitation.elicitationId}`}
      data-elicitation-status={props.elicitation.status}
      data-elicitation-mode={isUrlMode() ? "url" : "form"}
    >
      <Show
        when={!isUrlMode()}
        fallback={
          <Show when={props.elicitation.urlAuth}>
            {(urlAuth) => (
              <div
                class="tl-elicit-url-card"
                data-testid={`elicitation-url-panel-${props.elicitation.elicitationId}`}
              >
                <header class="tl-card-header tl-elicit-header">
                  <div class="tl-elicit-title-row">
                    <Show when={props.showIcons}>
                      <Icon
                        name={isCancelled() ? "shield-x" : "shield-alert"}
                        size={15}
                      />
                    </Show>
                    <strong class="tl-elicit-title">外部网页安全授权确认</strong>
                    <span
                      class="tl-elicit-status-pill"
                      data-testid={`elicitation-status-${props.elicitation.elicitationId}`}
                    >
                      {isPending()
                        ? "待本机确认"
                        : isCancelled()
                          ? "已取消授权"
                          : "已完成授权"}
                    </span>
                    <Show when={props.elicitation.subagentSessionId}>
                      {(subId) => (
                        <span class="tl-subagent-tag">子会话: {subId()}</span>
                      )}
                    </Show>
                  </div>
                  <Show when={props.elicitation.subagentSessionId && props.onJumpToSubagent}>
                    <button
                      type="button"
                      class="desktop-button tl-btn-compact"
                      onClick={() => {
                        const subId = props.elicitation.subagentSessionId;
                        if (subId) props.onJumpToSubagent?.(subId);
                      }}
                    >
                      查看子会话
                    </button>
                  </Show>
                </header>

                <Show when={urlAuth().message}>
                  {(msg) => (
                    <p class="tl-elicit-url-message selectable-content">{msg()}</p>
                  )}
                </Show>

                <div class="tl-elicit-url-target" role="region" aria-label="外部授权目标主机信息">
                  <div class="tl-elicit-url-target-row">
                    <span class="tl-elicit-url-label">目标主机</span>
                    <strong
                      class="tl-elicit-url-host selectable-content"
                      data-testid={`elicitation-url-host-${props.elicitation.elicitationId}`}
                    >
                      {urlAuth().displayHost}
                    </strong>
                    <span class="tl-elicit-url-scheme">{urlAuth().scheme}</span>
                  </div>
                  <div class="tl-elicit-url-meta-row">
                    <span class="tl-elicit-url-label">规范源站</span>
                    <code class="tl-elicit-url-code">{urlAuth().displayOrigin}</code>
                  </div>
                  <div class="tl-elicit-url-meta-row">
                    <span class="tl-elicit-url-label">授权路径</span>
                    <code class="tl-elicit-url-code">
                      {urlAuth().displayPath}
                      {urlAuth().hasQueryParams ? "（含认证查询参数，已在宿主机隔离保护）" : ""}
                    </code>
                  </div>
                </div>

                <Show when={isPending()}>
                  <Show
                    when={props.isLocalOwner === true && props.canInteract}
                    fallback={
                      <div
                        class="tl-elicit-url-readonly-banner"
                        role="status"
                        data-testid={`elicitation-url-readonly-${props.elicitation.elicitationId}`}
                      >
                        <Show when={props.showIcons}>
                          <Icon name="shield-alert" size={14} />
                        </Show>
                        <span>
                          {props.isLocalOwner === false
                            ? "该外部网页授权仅限在宿主机本地桌面端操作，当前非本地桌面所有者连接只读展示。"
                            : "当前会话处于只读受限模式，无法触发外部网页授权。"}
                        </span>
                      </div>
                    }
                  >
                    <div class="tl-elicit-url-security-tip">
                      请先核对上方目标主机与路径确认可信后再打开系统默认浏览器；切勿轻信不明外部站点授权请求。
                    </div>
                    <Show when={urlAuth().browserOpened}>
                      <div
                        class="tl-elicit-url-opened-flag"
                        data-testid={`elicitation-url-opened-${props.elicitation.elicitationId}`}
                      >
                        已在宿主机默认浏览器打开授权页，完成后请点击“我已完成授权”。
                      </div>
                    </Show>
                    <Show when={errorMsg()}>
                      {(err) => <div class="tl-elicit-error">{err()}</div>}
                    </Show>
                    <footer class="tl-elicit-url-actions">
                      <button
                        type="button"
                        class="desktop-button tl-btn-compact tl-elicit-btn-cancel"
                        data-testid={`elicitation-url-cancel-${props.elicitation.elicitationId}`}
                        disabled={submitting() || openingUrl() || !props.onRespond}
                        onClick={() => void submitDecision({ kind: "cancelled" })}
                      >
                        取消授权
                      </button>
                      <button
                        type="button"
                        class="desktop-button tl-btn-compact"
                        data-testid={`elicitation-open-url-${props.elicitation.elicitationId}`}
                        disabled={submitting() || openingUrl() || !props.onOpenUrl}
                        onClick={() => void handleOpenExternalBrowser()}
                      >
                        <Show when={props.showIcons}>
                          <Icon name="arrow-up-right" size={13} />
                        </Show>
                        <span>
                          {openingUrl()
                            ? "正在打开浏览器…"
                            : urlAuth().browserOpened
                              ? "重新打开浏览器授权"
                              : "打开浏览器授权"}
                        </span>
                      </button>
                      <button
                        type="button"
                        class="desktop-button tl-btn-compact tl-elicit-btn-submit-primary"
                        data-testid={`elicitation-url-complete-${props.elicitation.elicitationId}`}
                        disabled={submitting() || !props.onRespond}
                        onClick={() =>
                          void submitDecision({ kind: "url_auth_completed" })
                        }
                      >
                        {submitting() ? "确认提交中…" : "我已完成授权"}
                      </button>
                    </footer>
                  </Show>
                </Show>
              </div>
            )}
          </Show>
        }
      >
      <Show
        when={isPending()}
        fallback={
          <div class="tl-elicit-locked">
            <header class="tl-card-header tl-elicit-header">
              <div class="tl-elicit-title-row">
                <Show when={props.showIcons}>
                  <Icon
                    name={isCancelled() ? "slash" : "check-circle-2"}
                    size={15}
                  />
                </Show>
                <strong class="tl-elicit-title">
                  {isCancelled() ? "已跳过本次提问" : "已提交结构化回答"}
                </strong>
                <span
                  class="tl-elicit-status-pill"
                  data-testid={`elicitation-status-${props.elicitation.elicitationId}`}
                >
                  {isCancelled() ? "已跳过" : "已锁定"}
                </span>
                <Show when={props.elicitation.subagentSessionId}>
                  {(subId) => (
                    <span class="tl-subagent-tag">子会话: {subId()}</span>
                  )}
                </Show>
              </div>
              <Show when={totalQuestions() > 1}>
                <div class="tl-elicit-echo-switch">
                  <button
                    type="button"
                    class={
                      echoMode() === "all"
                        ? "desktop-button tl-btn-compact tl-btn-active"
                        : "desktop-button tl-btn-compact"
                    }
                    data-testid={`elicitation-echo-all-${props.elicitation.elicitationId}`}
                    onClick={() => setEchoMode("all")}
                  >
                    全部对照
                  </button>
                  <button
                    type="button"
                    class={
                      echoMode() === "paged"
                        ? "desktop-button tl-btn-compact tl-btn-active"
                        : "desktop-button tl-btn-compact"
                    }
                    data-testid={`elicitation-echo-paged-${props.elicitation.elicitationId}`}
                    onClick={() => setEchoMode("paged")}
                  >
                    左右翻看
                  </button>
                </div>
              </Show>
            </header>

            <Show
              when={echoMode() === "all" || totalQuestions() <= 1}
              fallback={
                <Show when={activeEchoRecord()}>
                  {(rec) => (
                    <div
                      class="tl-elicit-echo-paged"
                      data-testid={`elicitation-echo-paged-body-${props.elicitation.elicitationId}`}
                    >
                      <div class="tl-elicit-echo-paged-bar">
                        <button
                          type="button"
                          class="desktop-button tl-btn-compact"
                          data-testid={`elicitation-echo-prev-${props.elicitation.elicitationId}`}
                          disabled={echoIndex() === 0}
                          onClick={() =>
                            setEchoIndex((v) => Math.max(0, v - 1))
                          }
                        >
                          上一题
                        </button>
                        <span class="tl-meta-muted tl-tabular">
                          {echoIndex() + 1} / {totalQuestions()}
                        </span>
                        <button
                          type="button"
                          class="desktop-button tl-btn-compact"
                          data-testid={`elicitation-echo-next-${props.elicitation.elicitationId}`}
                          disabled={echoIndex() >= totalQuestions() - 1}
                          onClick={() =>
                            setEchoIndex((v) =>
                              Math.min(totalQuestions() - 1, v + 1),
                            )
                          }
                        >
                          下一题
                        </button>
                      </div>
                      <div class="tl-elicit-echo-row">
                        <div class="tl-elicit-echo-q selectable-content">
                          {rec().index + 1}. {rec().question.prompt}
                        </div>
                        <div class="tl-elicit-echo-a">
                          <Show
                            when={!isCancelled()}
                            fallback={
                              <span class="tl-meta-muted">已跳过</span>
                            }
                          >
                            <Show
                              when={rec().selectedLabels.length > 0}
                              fallback={
                                <span class="tl-meta-muted">仅补充说明</span>
                              }
                            >
                              <For each={rec().selectedLabels}>
                                {(lbl) => (
                                  <span class="tl-elicit-answer-chip">
                                    {lbl}
                                  </span>
                                )}
                              </For>
                            </Show>
                          </Show>
                        </div>
                      </div>
                    </div>
                  )}
                </Show>
              }
            >
              <div
                class="tl-elicit-echo-list"
                data-testid={`elicitation-echo-list-${props.elicitation.elicitationId}`}
              >
                <For each={echoRecords()}>
                  {(rec) => (
                    <div class="tl-elicit-echo-row">
                      <div class="tl-elicit-echo-q selectable-content">
                        {rec.index + 1}. {rec.question.prompt}
                      </div>
                      <div class="tl-elicit-echo-a">
                        <Show
                          when={!isCancelled()}
                          fallback={<span class="tl-meta-muted">已跳过</span>}
                        >
                          <Show
                            when={rec.selectedLabels.length > 0}
                            fallback={
                              <span class="tl-meta-muted">仅补充说明</span>
                            }
                          >
                            <For each={rec.selectedLabels}>
                              {(lbl) => (
                                <span class="tl-elicit-answer-chip">{lbl}</span>
                              )}
                            </For>
                          </Show>
                        </Show>
                      </div>
                    </div>
                  )}
                </For>
              </div>
            </Show>

            <Show
              when={
                !isCancelled() &&
                props.elicitation.submittedAnswer?.customNote
              }
            >
              {(note) => (
                <div
                  class="tl-elicit-echo-note selectable-content"
                  data-testid={`elicitation-echo-note-${props.elicitation.elicitationId}`}
                >
                  补充说明：{note()}
                </div>
              )}
            </Show>
          </div>
        }
      >
        <div class="tl-elicit-pending">
          <header class="tl-card-header tl-elicit-header">
            <div class="tl-elicit-title-row">
              <Show when={props.showIcons}>
                <Icon name="message-circle-question" size={15} />
              </Show>
              <strong class="tl-elicit-title">Agent 向你提问</strong>
              <span
                class="tl-elicit-progress-pill tl-tabular"
                data-testid={`elicitation-progress-${props.elicitation.elicitationId}`}
              >
                {badgeText()}
              </span>
              <Show when={props.elicitation.subagentSessionId}>
                {(subId) => (
                  <span class="tl-subagent-tag">
                    子会话: {subId()}
                  </span>
                )}
              </Show>
            </div>

            <div class="tl-elicit-header-actions">
              <Show when={props.elicitation.subagentSessionId && props.onJumpToSubagent}>
                <button
                  type="button"
                  class="desktop-button tl-btn-compact"
                  data-testid={`elicitation-jump-subagent-${props.elicitation.elicitationId}`}
                  onClick={() => {
                    const sid = props.elicitation.subagentSessionId;
                    if (sid) {
                      props.onJumpToSubagent?.(sid);
                    }
                  }}
                >
                  查看子 Agent
                </button>
              </Show>
              <Show when={totalQuestions() > 1}>
                <div class="tl-elicit-stepper tl-tabular">
                  <button
                    type="button"
                    class="tl-icon-btn-sm"
                    data-testid={`elicitation-step-prev-${props.elicitation.elicitationId}`}
                    aria-label="上一题"
                    disabled={activeQuestionIndex() === 0}
                    onClick={() =>
                      setDraft((d) =>
                        navigateElicitationQuestion(
                          d,
                          props.elicitation,
                          d.activeIndex - 1,
                          props.canInteract,
                        ),
                      )
                    }
                  >
                    <Show when={props.showIcons} fallback={<span>‹</span>}>
                      <Icon name="chevron-left" size={14} />
                    </Show>
                  </button>
                  <span>
                    {activeQuestionIndex() + 1} / {totalQuestions()}
                  </span>
                  <button
                    type="button"
                    class="tl-icon-btn-sm"
                    data-testid={`elicitation-step-next-${props.elicitation.elicitationId}`}
                    aria-label="下一题"
                    disabled={activeQuestionIndex() >= totalQuestions() - 1}
                    onClick={() =>
                      setDraft((d) =>
                        navigateElicitationQuestion(
                          d,
                          props.elicitation,
                          d.activeIndex + 1,
                          props.canInteract,
                        ),
                      )
                    }
                  >
                    <Show when={props.showIcons} fallback={<span>›</span>}>
                      <Icon name="chevron-right" size={14} />
                    </Show>
                  </button>
                </div>
              </Show>
            </div>
          </header>

          <Show when={totalQuestions() > 1}>
            <div
              class="tl-elicit-tabs scroll-region"
              role="tablist"
              aria-label="问题列表"
            >
              <For each={props.elicitation.questions}>
                {(q, idx) => {
                  const isActive = () => draft().activeIndex === idx();
                  const isReviewed = () =>
                    Boolean(draft().byQuestionId[q.id]?.reviewed);
                  return (
                    <button
                      type="button"
                      role="tab"
                      aria-selected={isActive()}
                      class={
                        isActive()
                          ? "tl-elicit-tab tl-elicit-tab-active"
                          : isReviewed()
                            ? "tl-elicit-tab tl-elicit-tab-reviewed"
                            : "tl-elicit-tab"
                      }
                      data-testid={`elicitation-tab-${props.elicitation.elicitationId}-${idx()}`}
                      onClick={() =>
                        setDraft((d) =>
                          navigateElicitationQuestion(
                            d,
                            props.elicitation,
                            idx(),
                            props.canInteract,
                          ),
                        )
                      }
                    >
                      <Show
                        when={isReviewed()}
                        fallback={<span class="tl-tabular">{idx() + 1}</span>}
                      >
                        <Show when={props.showIcons} fallback={<span>✓</span>}>
                          <Icon name="check" size={12} />
                        </Show>
                      </Show>
                      <span>{resolveQuestionShortLabel(q, idx())}</span>
                    </button>
                  );
                }}
              </For>
            </div>
          </Show>

          <Show when={activeQuestion()}>
            {(q) => (
              <div class="tl-elicit-question-body">
                <div class="tl-elicit-prompt-row">
                  <div class="tl-elicit-prompt-main">
                    <span
                      class="tl-elicit-q-badge tl-tabular"
                      data-testid={`elicitation-q-badge-${props.elicitation.elicitationId}`}
                    >
                      Q{activeQuestionIndex() + 1}
                    </span>
                    <p class="tl-elicit-prompt selectable-content">
                      {q().prompt}
                    </p>
                  </div>
                  <span class="tl-elicit-mode-pill">
                    {q().multiSelect ? "多选" : "单选"}
                  </span>
                </div>

                <div class="tl-elicit-options">
                  <For each={q().options}>
                    {(opt) => {
                      const isSelected = () =>
                        Boolean(
                          draft().byQuestionId[q().id]?.selectedIds.includes(
                            opt.id,
                          ),
                        );
                      return (
                        <button
                          type="button"
                          class={
                            isSelected()
                              ? "tl-elicit-option tl-elicit-option-selected"
                              : "tl-elicit-option"
                          }
                          data-testid={`elicitation-option-${props.elicitation.elicitationId}-${q().id}-${opt.id}`}
                          aria-pressed={isSelected()}
                          disabled={!props.canInteract || submitting()}
                          onClick={() =>
                            setDraft((d) =>
                              toggleElicitationOption(
                                d,
                                q(),
                                opt.id,
                                props.elicitation.allowCustomInput,
                              ),
                            )
                          }
                        >
                          <div class="tl-elicit-option-row">
                            <Show
                              when={q().multiSelect}
                              fallback={
                                <span
                                  class={
                                    isSelected()
                                      ? "tl-elicit-option-indicator tl-elicit-indicator-radio is-selected"
                                      : "tl-elicit-option-indicator tl-elicit-indicator-radio"
                                  }
                                  data-indicator-kind="radio"
                                  aria-hidden="true"
                                >
                                  <Show when={isSelected()}>
                                    <span class="tl-elicit-radio-dot" />
                                  </Show>
                                </span>
                              }
                            >
                              <span
                                class={
                                  isSelected()
                                    ? "tl-elicit-option-indicator tl-elicit-indicator-checkbox is-selected"
                                    : "tl-elicit-option-indicator tl-elicit-indicator-checkbox"
                                }
                                data-indicator-kind="checkbox"
                                aria-hidden="true"
                              >
                                <Show when={isSelected()}>
                                  <Show when={props.showIcons} fallback={<span>✓</span>}>
                                    <Icon name="check" size={11} strokeWidth={2.4} />
                                  </Show>
                                </Show>
                              </span>
                            </Show>
                            <div class="tl-elicit-option-content">
                              <div class="tl-elicit-option-head">
                                <span class="tl-elicit-option-label">
                                  {opt.label}
                                </span>
                                <Show when={opt.recommended}>
                                  <span class="tl-elicit-rec-badge">推荐</span>
                                </Show>
                              </div>
                              <Show when={opt.description}>
                                {(desc) => (
                                  <span class="tl-elicit-option-desc">
                                    {desc()}
                                  </span>
                                )}
                              </Show>
                            </div>
                          </div>
                        </button>
                      );
                    }}
                  </For>
                </div>
              </div>
            )}
          </Show>

          <Show when={props.elicitation.allowCustomInput}>
            <div class="tl-elicit-custom-note">
              <label
                class="tl-meta-muted"
                for={`elicit-note-${props.elicitation.elicitationId}`}
              >
                补充说明（可选）
              </label>
              <textarea
                id={`elicit-note-${props.elicitation.elicitationId}`}
                class="tl-elicit-textarea"
                rows={2}
                placeholder="可输入补充约束或偏好说明…"
                data-testid={`elicitation-note-${props.elicitation.elicitationId}`}
                disabled={!props.canInteract || submitting()}
                value={draft().customNote}
                onInput={(ev) =>
                  setDraft((d) =>
                    updateElicitationCustomNote(
                      d,
                      ev.currentTarget.value,
                      props.elicitation.allowCustomInput,
                    ),
                  )
                }
              />
            </div>
          </Show>

          <Show when={!props.canInteract}>
            <div class="tl-meta-muted">
              当前连接为只读视图，仅本机所有者或具备写权限客户端可提交回答。
            </div>
          </Show>

          <Show when={errorMsg()}>
            {(msg) => <div class="tl-error-note">{msg()}</div>}
          </Show>

          <footer class="tl-elicit-footer">
            <button
              type="button"
              class="desktop-button tl-btn-compact tl-elicit-btn-skip"
              data-testid={`elicitation-skip-${props.elicitation.elicitationId}`}
              disabled={!props.canInteract || submitting() || !props.onRespond}
              onClick={() => void submitDecision({ kind: "cancelled" })}
            >
              跳过提问
            </button>

            <div class="tl-elicit-actions">
              <Show when={totalQuestions() > 1}>
                <button
                  type="button"
                  class="desktop-button tl-btn-compact tl-elicit-btn-nav"
                  data-testid={`elicitation-prev-${props.elicitation.elicitationId}`}
                  disabled={activeQuestionIndex() === 0}
                  onClick={() =>
                    setDraft((d) =>
                      navigateElicitationQuestion(
                        d,
                        props.elicitation,
                        d.activeIndex - 1,
                        props.canInteract,
                      ),
                    )
                  }
                >
                  <Show when={props.showIcons} fallback={<span>←</span>}>
                    <Icon name="arrow-left" size={13} />
                  </Show>
                  <span>上一题</span>
                </button>
              </Show>

              <Show when={nextStepAction()}>
                {(act) => (
                  <button
                    type="button"
                    class="desktop-button tl-btn-compact tl-elicit-btn-step"
                    data-testid={`elicitation-next-${props.elicitation.elicitationId}`}
                    disabled={activeQuestionIndex() >= totalQuestions() - 1}
                    onClick={() =>
                      setDraft((d) =>
                        navigateElicitationQuestion(
                          d,
                          props.elicitation,
                          act().targetIndex,
                          props.canInteract,
                        ),
                      )
                    }
                  >
                    <span>{act().label}</span>
                    <Show when={props.showIcons} fallback={<span>→</span>}>
                      <Icon name="arrow-right" size={13} />
                    </Show>
                  </button>
                )}
              </Show>

              <Show when={confirmCurrentAction()}>
                {(act) => (
                  <button
                    type="button"
                    class="desktop-button tl-btn-compact tl-elicit-btn-step"
                    data-testid={`elicitation-confirm-current-${props.elicitation.elicitationId}`}
                    disabled={!props.canInteract || submitting()}
                    onClick={() =>
                      setDraft((d) =>
                        confirmCurrentElicitationQuestion(d, props.elicitation),
                      )
                    }
                  >
                    <Show when={props.showIcons} fallback={<span>✓</span>}>
                      <Icon name="check-circle-2" size={13} />
                    </Show>
                    <span>{act().label}</span>
                  </button>
                )}
              </Show>

              <Show when={jumpUnreviewedAction()}>
                {(act) => (
                  <button
                    type="button"
                    class="desktop-button tl-btn-compact tl-elicit-btn-step"
                    data-testid={`elicitation-jump-unreviewed-${props.elicitation.elicitationId}`}
                    onClick={() =>
                      setDraft((d) =>
                        navigateElicitationQuestion(
                          d,
                          props.elicitation,
                          act().targetIndex,
                          props.canInteract,
                        ),
                      )
                    }
                  >
                    <span>{act().label}</span>
                    <Show when={props.showIcons} fallback={<span>↗</span>}>
                      <Icon name="arrow-up-right" size={13} />
                    </Show>
                  </button>
                )}
              </Show>

              <button
                type="button"
                class={submitVariantClass()}
                data-testid={`elicitation-submit-${props.elicitation.elicitationId}`}
                data-submit-variant={footerPlan().submitVariant}
                disabled={
                  !props.canInteract ||
                  submitting() ||
                  !props.onRespond ||
                  !progress().canSubmit
                }
                onClick={handleSubmit}
              >
                <Show when={!submitting()}>
                  <Show when={props.showIcons} fallback={<span>✓</span>}>
                    <Icon name="check" size={13} />
                  </Show>
                </Show>
                <span>{submitting() ? "提交中…" : footerPlan().submitLabel}</span>
              </button>
            </div>
          </footer>
        </div>
      </Show>
      </Show>
    </section>
  );
}
