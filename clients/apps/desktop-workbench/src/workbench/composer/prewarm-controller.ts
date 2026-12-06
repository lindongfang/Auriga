/**
 * 按 `(nodeId, sessionId)` 隔离的冷会话非阻塞防抖 `session_prewarm` 控制器（零 DOM 依赖）。
 *
 * 复用 `ops-helpers.ts` 的 `shouldTriggerSessionPrewarm` 冷却/在途门控，并叠加：
 * - 归档（`archived === true`）与外部只读预览（`isExternalPreview === true`）硬拦截；
 * - 防抖窗口内连击第 2 字符不丢失首个触发的 pendingTrigger 保护；
 * - `dispose()` 确定性清理全部挂起定时器。
 */

import {
  DEFAULT_PREWARM_COOLDOWN_MS,
  buildPrewarmScopeKey,
  shouldTriggerSessionPrewarm,
  type SessionPrewarmTrigger,
} from "../ops-helpers.js";

/** 单次聚焦或输入触发预热检查时传入的实时会话上下文快照。 */
export interface PrewarmSessionContext {
  readonly nodeId: string | null | undefined;
  readonly sessionId: string | null | undefined;
  readonly connected: boolean;
  readonly canWrite: boolean;
  readonly isRunning: boolean;
  readonly archived: boolean;
  readonly isExternalPreview: boolean;
  readonly draftText: string;
}

/** `createComposerPrewarmController` 创建参数（支持注入时钟、定时器与防抖毫秒数以供单测确定性校验）。 */
export interface ComposerPrewarmControllerOptions {
  readonly dispatchPrewarm: (nodeId: string, sessionId: string) => Promise<void> | void;
  readonly readLatestContext?: (() => PrewarmSessionContext | null) | undefined;
  readonly cooldownMs?: number | undefined;
  readonly debounceMs?: number | undefined;
  readonly now?: (() => number) | undefined;
  readonly gestureWindowMs?: number | undefined;
}

/** 独立冷会话防抖预热控制器对外接口。 */
export interface ComposerPrewarmController {
  markPointerGesture(nowMs?: number): void;
  markTabGesture(nowMs?: number): void;
  suppressFocusWindow(durationMs: number, nowMs?: number): void;
  handleFocus(ctx: PrewarmSessionContext): boolean;
  handleDraftInput(
    ctx: PrewarmSessionContext & { readonly prevDraftText: string; readonly nextDraftText: string },
  ): boolean;
  triggerPostCreate(ctx: PrewarmSessionContext): boolean;
  clearSession(nodeId: string | null | undefined, sessionId: string | null | undefined): void;
  clearNode(nodeId: string | null | undefined): void;
  isInFlight(nodeId: string | null | undefined, sessionId: string | null | undefined): boolean;
  getWarmedAt(nodeId: string | null | undefined, sessionId: string | null | undefined): number | undefined;
  dispose(): void;
}

/** 创建独立隔离的冷会话非阻塞防抖 `session_prewarm` 控制器。 */
export function createComposerPrewarmController(
  options: ComposerPrewarmControllerOptions,
): ComposerPrewarmController {
  const inFlightKeys = new Set<string>();
  const warmedAtByKey = new Map<string, number>();
  const nowFn = options.now ?? (() => Date.now());
  const cooldownMs = options.cooldownMs ?? DEFAULT_PREWARM_COOLDOWN_MS;
  const debounceMs = options.debounceMs ?? 120;
  const gestureWindowMs = options.gestureWindowMs ?? 250;

  let lastPointerGestureMs = -Infinity;
  let lastTabGestureMs = -Infinity;
  let suppressFocusUntilMs = -Infinity;
  let disposed = false;

  let debounceTimer: ReturnType<typeof setTimeout> | null = null;
  let pendingTrigger: {
    readonly trigger: SessionPrewarmTrigger;
    readonly scopeKey: string;
    readonly fallbackContext: PrewarmSessionContext;
  } | null = null;

  const clearPendingTimer = () => {
    if (debounceTimer !== null) {
      clearTimeout(debounceTimer);
      debounceTimer = null;
    }
    pendingTrigger = null;
  };

  const canAttemptPrewarm = (
    ctx: PrewarmSessionContext,
    trigger: SessionPrewarmTrigger,
    opts?: {
      readonly isUserInitiatedFocus?: boolean;
      readonly suppressFocusPrewarm?: boolean;
      readonly prevDraftText?: string;
      readonly nextDraftText?: string;
    },
  ): boolean => {
    if (disposed || ctx.archived || ctx.isExternalPreview) {
      return false;
    }
    return shouldTriggerSessionPrewarm({
      nodeId: ctx.nodeId,
      sessionId: ctx.sessionId,
      connected: ctx.connected,
      canWrite: ctx.canWrite,
      isRunning: ctx.isRunning,
      trigger,
      isUserInitiatedFocus: opts?.isUserInitiatedFocus ?? false,
      suppressFocusPrewarm: opts?.suppressFocusPrewarm ?? false,
      prevDraftText: opts?.prevDraftText ?? "",
      nextDraftText: opts?.nextDraftText ?? ctx.draftText,
      inFlightKeys,
      warmedAtByKey,
      nowMs: nowFn(),
      cooldownMs,
    });
  };

  const executeDispatch = (ctx: PrewarmSessionContext): boolean => {
    const nid = ctx.nodeId?.trim();
    const sid = ctx.sessionId?.trim();
    const key = buildPrewarmScopeKey(nid, sid);
    if (!nid || !sid || !key || disposed) {
      return false;
    }
    inFlightKeys.add(key);
    try {
      const result = options.dispatchPrewarm(nid, sid);
      if (
        result !== null &&
        typeof result === "object" &&
        "then" in result &&
        typeof result.then === "function"
      ) {
        void Promise.resolve(result)
          .then(() => {
            inFlightKeys.delete(key);
            if (!disposed) {
              warmedAtByKey.set(key, nowFn());
            }
          })
          .catch(() => {
            // 预热失败静默降级：清理在途与冷却标记允许后续重试，严禁阻塞输入或发送
            inFlightKeys.delete(key);
            warmedAtByKey.delete(key);
          });
      } else {
        inFlightKeys.delete(key);
        warmedAtByKey.set(key, nowFn());
      }
    } catch {
      inFlightKeys.delete(key);
      warmedAtByKey.delete(key);
    }
    return true;
  };

  const scheduleDebouncedDispatch = (
    trigger: SessionPrewarmTrigger,
    ctx: PrewarmSessionContext,
  ): boolean => {
    const key = buildPrewarmScopeKey(ctx.nodeId, ctx.sessionId);
    if (!key || disposed) {
      return false;
    }
    if (debounceMs <= 0) {
      clearPendingTimer();
      return executeDispatch(ctx);
    }
    // 若防抖窗口内已登记同会话的待发触发，保留原触发器仅刷新最新上下文快照，避免连击第 2 字符丢失首字触发
    if (pendingTrigger && pendingTrigger.scopeKey === key) {
      pendingTrigger = {
        trigger: pendingTrigger.trigger,
        scopeKey: key,
        fallbackContext: ctx,
      };
      return true;
    }
    clearPendingTimer();
    pendingTrigger = {
      trigger,
      scopeKey: key,
      fallbackContext: ctx,
    };
    debounceTimer = setTimeout(() => {
      const captured = pendingTrigger;
      debounceTimer = null;
      pendingTrigger = null;
      if (!captured || disposed) {
        return;
      }
      const latest = options.readLatestContext?.() ?? captured.fallbackContext;
      const latestKey = buildPrewarmScopeKey(latest.nodeId, latest.sessionId);
      if (latestKey !== captured.scopeKey) {
        return;
      }
      if (latest.archived || latest.isExternalPreview) {
        return;
      }
      // 防抖到期再次复核实时状态：若为输入触发则确保草稿仍非空
      const allowed = shouldTriggerSessionPrewarm({
        nodeId: latest.nodeId,
        sessionId: latest.sessionId,
        connected: latest.connected,
        canWrite: latest.canWrite,
        isRunning: latest.isRunning,
        trigger: captured.trigger === "composer_first_input" ? "composer_first_input" : captured.trigger,
        isUserInitiatedFocus: captured.trigger === "composer_focus",
        suppressFocusPrewarm: nowFn() < suppressFocusUntilMs,
        prevDraftText: "",
        nextDraftText: captured.trigger === "composer_first_input" ? latest.draftText : "",
        inFlightKeys,
        warmedAtByKey,
        nowMs: nowFn(),
        cooldownMs,
      });
      if (!allowed) {
        return;
      }
      executeDispatch(latest);
    }, debounceMs);
    return true;
  };

  return {
    markPointerGesture(nowMs?: number) {
      lastPointerGestureMs = nowMs ?? nowFn();
    },
    markTabGesture(nowMs?: number) {
      lastTabGestureMs = nowMs ?? nowFn();
    },
    suppressFocusWindow(durationMs: number, nowMs?: number) {
      const base = nowMs ?? nowFn();
      suppressFocusUntilMs = Math.max(suppressFocusUntilMs, base + Math.max(0, durationMs));
    },
    handleFocus(ctx: PrewarmSessionContext): boolean {
      const now = nowFn();
      const isUserInitiatedFocus =
        now - lastPointerGestureMs <= gestureWindowMs ||
        now - lastTabGestureMs <= gestureWindowMs;
      const suppressFocusPrewarm = now < suppressFocusUntilMs;
      if (
        !canAttemptPrewarm(ctx, "composer_focus", {
          isUserInitiatedFocus,
          suppressFocusPrewarm,
        })
      ) {
        return false;
      }
      return scheduleDebouncedDispatch("composer_focus", ctx);
    },
    handleDraftInput(
      ctx: PrewarmSessionContext & { readonly prevDraftText: string; readonly nextDraftText: string },
    ): boolean {
      const key = buildPrewarmScopeKey(ctx.nodeId, ctx.sessionId);
      if (!key || disposed) {
        return false;
      }
      // 防抖窗口内连续按键时，保留已经通过首次检验的 pendingTrigger
      if (pendingTrigger && pendingTrigger.scopeKey === key && ctx.nextDraftText.trim().length > 0) {
        pendingTrigger = {
          trigger: pendingTrigger.trigger,
          scopeKey: key,
          fallbackContext: { ...ctx, draftText: ctx.nextDraftText },
        };
        return true;
      }
      if (
        !canAttemptPrewarm(
          { ...ctx, draftText: ctx.nextDraftText },
          "composer_first_input",
          {
            prevDraftText: ctx.prevDraftText,
            nextDraftText: ctx.nextDraftText,
          },
        )
      ) {
        return false;
      }
      return scheduleDebouncedDispatch("composer_first_input", {
        ...ctx,
        draftText: ctx.nextDraftText,
      });
    },
    triggerPostCreate(ctx: PrewarmSessionContext): boolean {
      if (!canAttemptPrewarm(ctx, "post_create")) {
        return false;
      }
      return executeDispatch(ctx);
    },
    clearSession(nodeId: string | null | undefined, sessionId: string | null | undefined) {
      const key = buildPrewarmScopeKey(nodeId, sessionId);
      if (!key) return;
      inFlightKeys.delete(key);
      warmedAtByKey.delete(key);
      if (pendingTrigger?.scopeKey === key) {
        clearPendingTimer();
      }
    },
    clearNode(nodeId: string | null | undefined) {
      const nid = nodeId?.trim();
      if (!nid) return;
      const prefix = `${nid}\u0000`;
      for (const k of [...inFlightKeys]) {
        if (k.startsWith(prefix)) inFlightKeys.delete(k);
      }
      for (const k of [...warmedAtByKey.keys()]) {
        if (k.startsWith(prefix)) warmedAtByKey.delete(k);
      }
      if (pendingTrigger?.scopeKey.startsWith(prefix)) {
        clearPendingTimer();
      }
    },
    isInFlight(nodeId: string | null | undefined, sessionId: string | null | undefined): boolean {
      const key = buildPrewarmScopeKey(nodeId, sessionId);
      return key ? inFlightKeys.has(key) : false;
    },
    getWarmedAt(
      nodeId: string | null | undefined,
      sessionId: string | null | undefined,
    ): number | undefined {
      const key = buildPrewarmScopeKey(nodeId, sessionId);
      return key ? warmedAtByKey.get(key) : undefined;
    },
    dispose() {
      disposed = true;
      clearPendingTimer();
      inFlightKeys.clear();
    },
  };
}
