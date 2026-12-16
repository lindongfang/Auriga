/**
 * `CursorStream` 慢流滞后（`StreamLagged`）恢复协调器与防重复/防错序订阅包装器（`ES2023` 纯标准库）。
 */

import type {
  CursorStreamFrame,
  SessionHistoryPageResult,
  SessionSubagentsListResult,
  StreamLaggedNotice,
  SubscriptionCloseReason,
  TimelineDelta,
  TimelineGenerationToken,
} from "./generated/contract.js";
import type { SessionTransportPort } from "./index.js";
import { ContractCommandError, type ContractSubscriptionError } from "./transport.js";

/** `recoverLaggedStream` 输入参数。 */
export interface RecoverLaggedStreamParams {
  readonly transport: SessionTransportPort;
  readonly sessionId: string;
  readonly notice: StreamLaggedNotice;
  readonly localAppliedSeq: number;
  readonly expandedSubagentIds?: readonly string[] | undefined;
  readonly turnsPerPage?: number | undefined;
  readonly maxPages?: number | undefined;
  readonly cancelled?: () => boolean;
  readonly createRequestId: () => string;
}

/** `recoverLaggedStream` 恢复执行结果。 */
export type RecoverLaggedStreamResult =
  | { readonly outcome: "paused"; readonly resume: () => Promise<RecoverLaggedStreamResult> }
  | { readonly outcome: "gap"; readonly hasWriteGap: true }
  | {
      readonly outcome: "recovered";
      readonly generation: TimelineGenerationToken;
      readonly resumeEventSeq: number;
      readonly pagesChronological: readonly SessionHistoryPageResult[];
      readonly subagentIndexResult: SessionSubagentsListResult | null;
      readonly subagentPages: readonly SessionHistoryPageResult[];
      readonly hasWriteGap: boolean;
    }
  | {
      readonly outcome: "reset";
      readonly newGeneration: TimelineGenerationToken;
    };

const DEFAULT_RECOVERY_MAX_PAGES = 64;

/** 单次补齐只使用一个固定边界。达到预算时保留暂存页和下一位置。 */
export async function recoverLaggedStream(
  params: RecoverLaggedStreamParams,
): Promise<RecoverLaggedStreamResult> {
  const { sessionId, notice, localAppliedSeq, createRequestId, transport } = params;
  const expanded = [...new Set(params.expandedSubagentIds ?? [])];
  const scopes = [null, ...expanded];
  const pages: SessionHistoryPageResult[] = [];
  const children: SessionHistoryPageResult[] = [];
  let scopeIndex = 0;
  let recoveryId: string | undefined;
  let boundary: number | undefined;
  let continuation: string | undefined;
  let required: SessionHistoryPageResult["requiredScopes"];
  const seen = new Set<string>();
  const gap = (): RecoverLaggedStreamResult => ({ outcome: "gap", hasWriteGap: true });
  const resume = async (): Promise<RecoverLaggedStreamResult> => {
    const budget = Math.max(1, params.maxPages ?? DEFAULT_RECOVERY_MAX_PAGES);
    for (let count = 0; count < budget && scopeIndex < scopes.length; count++) {
      if (params.cancelled?.()) return gap();
      const subagentSessionId = scopes[scopeIndex] ?? null;
      const page: SessionHistoryPageResult = await transport.sendCommand(
        createRequestId(), "session_history_page", {
          sessionId, generation: notice.generation, subagentSessionId,
          direction: subagentSessionId === null ? "backward_from_latest" : "forward_from_first",
          turnsPerPage: params.turnsPerPage ?? 10,
          ...(recoveryId === undefined
            ? { recoveryAfterSeq: localAppliedSeq, targetSeq: notice.watermarkEventSeq, expandedScopes: expanded }
            : { recoveryId }),
          ...(continuation === undefined ? {} : { continuation }),
        },
      );
      if (page.sessionId !== sessionId || (page.subagentSessionId ?? null) !== subagentSessionId) return gap();
      if (page.generation != null && page.generation !== notice.generation) {
        return { outcome: "reset", newGeneration: page.generation };
      }
      if (!page.generation || page.hasWriteGap !== false || !page.recoveryId?.trim() ||
          !Number.isSafeInteger(page.persistedWatermarkSeq) ||
          (page.nextContinuation != null && !page.nextContinuation.trim()) ||
          page.boundarySeq == null || !Number.isSafeInteger(page.boundarySeq) ||
          page.persistedWatermarkSeq < page.boundarySeq || page.boundarySeq < Math.max(localAppliedSeq, notice.watermarkEventSeq)) return gap();
      boundary ??= page.boundarySeq;
      recoveryId ??= page.recoveryId;
      required ??= page.requiredScopes;
      if (page.boundarySeq !== boundary || page.recoveryId !== recoveryId ||
          !required || required.length !== scopes.length || page.requiredScopes?.length !== required.length ||
          !scopes.every(scope => required?.some(r => (r.subagentSessionId ?? null) === scope))) return gap();
      const range = required.find(r => (r.subagentSessionId ?? null) === subagentSessionId);
      if (!range || !page.requiredScopes?.every((r, i) =>
            r.requiredFromTurn === required?.[i]?.requiredFromTurn &&
            r.requiredThroughTurn === required?.[i]?.requiredThroughTurn &&
            r.subagentSessionId === required?.[i]?.subagentSessionId) ||
          typeof page.firstTurnComplete !== "boolean" || typeof page.lastTurnComplete !== "boolean") return gap();
      const main = subagentSessionId === null;
      const empty = range.requiredFromTurn === null && range.requiredThroughTurn === null;
      if ((range.requiredFromTurn === null) !== (range.requiredThroughTurn === null) ||
          empty !== (page.items.length === 0) ||
          (empty && (page.firstTurn != null || page.lastTurn != null || !page.firstTurnComplete || !page.lastTurnComplete)) ||
          (!empty && (!Number.isSafeInteger(range.requiredFromTurn) || !Number.isSafeInteger(range.requiredThroughTurn) ||
            (range.requiredFromTurn ?? 0) < 0 || (range.requiredThroughTurn ?? 0) < (range.requiredFromTurn ?? 0))) ||
          page.items.some((item, i) => item.stamp.generation !== notice.generation ||
              !Number.isSafeInteger(item.turnIndex) || !Number.isSafeInteger(item.stamp.eventSeq) ||
              !Number.isSafeInteger(item.stamp.anchorSeq) || item.stamp.anchorSeq < 0 ||
              item.stamp.eventSeq < item.stamp.anchorSeq ||
              item.turnIndex < (range.requiredFromTurn ?? 0) ||
              item.turnIndex > (range.requiredThroughTurn ?? 0) ||
              (page.items[i - 1]?.turnIndex ?? 0) > item.turnIndex ||
              (page.items[i - 1]?.turnIndex === item.turnIndex &&
                (page.items[i - 1]?.stamp.anchorSeq ?? 0) >= item.stamp.anchorSeq) ||
              item.stamp.eventSeq > (page.boundarySeq ?? 0) ||
              (item.subagentSessionId ?? null) !== subagentSessionId)) return gap();
      if (!empty && (page.firstTurn == null || page.lastTurn == null ||
          page.firstTurn !== page.items[0]?.turnIndex ||
          page.lastTurn !== page.items.at(-1)?.turnIndex)) return gap();
      const target = main ? pages : children;
      const previous = target.at(-1);
      if (!continuation) {
        if (!empty && (main
          ? !page.lastTurnComplete || page.lastTurn !== range.requiredThroughTurn
          : !page.firstTurnComplete || page.firstTurn !== range.requiredFromTurn)) return gap();
      } else if (previous) {
        // 固定恢复仍用令牌取页。宿主同时声明下一轮时，续页必须从该轮开始。
        if (previous.nextCursorTurn != null &&
            previous.nextCursorTurn !== (main ? page.lastTurn : page.firstTurn)) return gap();
        if (main && (!previous.firstTurnComplete || !page.lastTurnComplete) &&
            previous.firstTurn !== page.lastTurn) return gap();
        if (!main && (!previous.lastTurnComplete || !page.firstTurnComplete) &&
            previous.lastTurn !== page.firstTurn) return gap();
      }
      if (continuation && previous) {
        const left = main ? page : previous;
        const right = main ? previous : page;
        if (left.lastTurnComplete !== right.firstTurnComplete ||
            (left.lastTurn ?? 0) > (right.firstTurn ?? 0) ||
            (left.lastTurn === right.firstTurn &&
             (left.lastTurnComplete || (left.items.at(-1)?.stamp.anchorSeq ?? 0) >=
               (right.items[0]?.stamp.anchorSeq ?? 0)))) return gap();
      }
      target.push(page);
      continuation = page.nextContinuation ?? undefined;
      if (continuation) {
        if (empty || seen.has(continuation) ||
            (page.nextCursorTurn != null && !(main ? page.firstTurnComplete : page.lastTurnComplete))) return gap();
        seen.add(continuation);
        continue;
      }
      if (page.nextCursorTurn != null || (!empty && (main
          ? !page.firstTurnComplete || page.firstTurn !== range.requiredFromTurn
          : !page.lastTurnComplete || page.lastTurn !== range.requiredThroughTurn))) return gap();
      scopeIndex++;
    }
    if (scopeIndex < scopes.length) return { outcome: "paused", resume };
    if (params.cancelled?.() || boundary === undefined) return gap();
    const subagentIndexResult = expanded.length ? await transport.sendCommand(
      createRequestId(), "session_subagents_list", { sessionId, generation: notice.generation, parentSessionId: null },
    ) : null;
    if (subagentIndexResult && (subagentIndexResult.generation !== notice.generation || subagentIndexResult.sessionId !== sessionId)) return gap();
    return { outcome: "recovered", generation: notice.generation, resumeEventSeq: boundary,
      pagesChronological: pages.reverse(), subagentIndexResult, subagentPages: children, hasWriteGap: false };
  };
  return resume();
}
/** 带自动恢复能力的 `CursorStream` 订阅控制配置。 */
export interface StreamWithRecoveryOptions {
  readonly transport: SessionTransportPort;
  readonly sessionId: string;
  readonly initialCursor?:
    | {
        readonly generation: TimelineGenerationToken;
        readonly lastEventSeq: number;
      }
    | null
    | undefined;
  readonly getExpandedSubagentIds?: (() => readonly string[]) | undefined;
  readonly createRequestId: () => string;
  readonly onDelta: (frame: CursorStreamFrame<TimelineDelta>) => void;
  readonly onReset: (newGeneration: TimelineGenerationToken) => void | Promise<void>;
  readonly onRecovered: (result: Extract<RecoverLaggedStreamResult, { readonly outcome: "recovered" }>) => void | Promise<void>;
  readonly onGap?: () => void;
  readonly onRecoveryProgress?: () => Promise<void>;
  readonly maxPages?: number;
  readonly onError?: ((err: Error | ContractSubscriptionError) => void) | undefined;
  readonly onClose?: ((reason: SubscriptionCloseReason) => void) | undefined;
}

/** 可控制生命周期的恢复订阅句柄。 */
export interface ManagedStreamSubscription {
  stop(): void;
  /** 初次订阅帧的发送结果。流已关闭、重置或滞后时失效。 */
  initialSend(): Promise<void> | undefined;
  getCurrentGeneration(): TimelineGenerationToken | null;
  getAppliedSeq(): number;
}

/**
 * 建立受托管的 `CursorStream` 订阅：
 * - 自动过滤重复或回退的 `eventSeq`；
 * - 遇到 `StreamReset` 时通知重置并回调重建首屏；
 * - 遇到 `StreamLagged` 时先幂等退订旧流、执行多页历史补齐并重续最新游标。
 */
export function createStreamWithRecovery(
  options: StreamWithRecoveryOptions,
): ManagedStreamSubscription {
  let stopped = false;
  let currentGeneration: TimelineGenerationToken | null =
    options.initialCursor?.generation ?? null;
  let appliedSeq = options.initialCursor?.lastEventSeq ?? 0;
  let unsubCurrent: (() => void) | null = null;
  let recovering = false;
  let revision = 0;
  let initial: Promise<void> | undefined;
  let initialValid = true;

  const startSubscribe = (
    cursor: { readonly generation: TimelineGenerationToken; readonly lastEventSeq: number } | null,
  ) => {
    if (stopped) {
      return;
    }
    unsubCurrent?.();
    unsubCurrent = options.transport.subscribeStream<TimelineDelta>(options.sessionId, {
      ...(cursor ? { resumeCursor: cursor } : {}),
      onSubscribeSend: sent => { if (!revision) initial = sent; },
      onFrame: (frame) => {
        if (stopped || recovering) {
          return;
        }
        if (currentGeneration !== null && frame.stamp.generation !== currentGeneration) {
          return;
        }
        if (currentGeneration === null) {
          currentGeneration = frame.stamp.generation;
        }
        if (frame.stamp.eventSeq <= appliedSeq) {
          return;
        }
        options.onDelta(frame);
        appliedSeq = frame.stamp.eventSeq;
      },
      onReset: (newGeneration) => {
        if (stopped) {
          return;
        }
        revision++;
        recovering = false;
        currentGeneration = newGeneration;
        appliedSeq = 0;
        void Promise.resolve(options.onReset(newGeneration)).catch((err: unknown) => {
          options.onError?.(err instanceof Error ? err : new Error(String(err)));
        });
      },
      onLagged: (notice) => {
        if (stopped || recovering) {
          return;
        }
        recovering = true;
        // 1. 先幂等退订滞后旧订阅，防止补齐期间新增量交叉污染。
        const oldUnsub = unsubCurrent;
        unsubCurrent = null;
        oldUnsub?.();

        const snapshotAppliedSeq = appliedSeq;
        if (stopped) return;
        const epoch = ++revision;
        const cancelled = () => stopped || epoch !== revision;
        const recover = async () => {
          let result = await recoverLaggedStream({
            transport: options.transport,
            sessionId: options.sessionId,
            notice,
            localAppliedSeq: snapshotAppliedSeq,
            expandedSubagentIds: options.getExpandedSubagentIds?.(),
            createRequestId: options.createRequestId,
            maxPages: options.maxPages,
            cancelled,
          });
          while (result.outcome === "paused" && !cancelled()) {
            await options.onRecoveryProgress?.();
            result = await result.resume();
          }
          return result;
        };
        void recover()
          .catch(async (err: unknown): Promise<RecoverLaggedStreamResult> => {
            if (err instanceof ContractCommandError && err.action === "session_history_page" &&
                err.category === "internal_unavailable" && err.publicMessage === "history_wait_timeout") {
              throw new Error("等待历史提交超时，订阅未恢复，请重新加载");
            }
            if (cancelled() || !(err instanceof ContractCommandError) || err.action !== "session_history_page") throw err;
            // 位置错配只重建一次，沿用最初的已应用序号。重读错误交由界面显式处理。
            if (err.category === "invalid_request" && err.publicMessage === "history_position_invalid") return recover();
            if (err.category !== "internal_unavailable" || err.publicMessage !== "history_restart_required") throw err;
            // 旧组可能因换代、过期或 WAL 压力释放。先摆脱旧代约束，再决定重建或重读。
            const latest = await options.transport.sendCommand(options.createRequestId(), "session_history_page", {
              sessionId: options.sessionId, generation: null, subagentSessionId: null,
              direction: "backward_from_latest", turnsPerPage: 1,
            });
            if (cancelled() || latest.sessionId !== options.sessionId || !latest.generation ||
                latest.subagentSessionId != null) throw err;
            if (latest.generation !== notice.generation) return { outcome: "reset", newGeneration: latest.generation };
            return recover();
          })
          .then(async (result) => {
            if (cancelled() || result.outcome === "paused") return;
            if (result.outcome === "gap") {
              recovering = false;
              options.onGap?.();
              return;
            }
            if (result.outcome === "reset") {
              currentGeneration = result.newGeneration;
              appliedSeq = 0;
              await options.onReset(result.newGeneration);
            } else {
              await options.onRecovered(result);
              if (cancelled()) return;
              currentGeneration = result.generation;
              appliedSeq = result.resumeEventSeq;
            }
            if (cancelled()) return;
            recovering = false;
            startSubscribe({ generation: currentGeneration, lastEventSeq: appliedSeq });
          })
          .catch((err: unknown) => {
            if (cancelled()) return;
            recovering = false;
            options.onError?.(err instanceof Error ? err : new Error(String(err)));
          });
      },
      onError: error => {
        initialValid = false;
        options.onError?.(error);
      },
      onClose: (reason) => {
        initialValid = false;
        if (!recovering && !stopped) {
          options.onClose?.(reason);
        }
      },
    });
  };

  startSubscribe(options.initialCursor ?? null);

  return {
    initialSend: () => initialValid && !stopped && revision === 0 ? initial : undefined,
    stop() {
      if (stopped) {
        return;
      }
      stopped = true;
      unsubCurrent?.();
      unsubCurrent = null;
    },
    getCurrentGeneration() {
      return currentGeneration;
    },
    getAppliedSeq() {
      return appliedSeq;
    },
  };
}
