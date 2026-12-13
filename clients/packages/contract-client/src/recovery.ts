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
import type { ContractSubscriptionError } from "./transport.js";

/** `recoverLaggedStream` 输入参数。 */
export interface RecoverLaggedStreamParams {
  readonly transport: SessionTransportPort;
  readonly sessionId: string;
  readonly notice: StreamLaggedNotice;
  readonly localAppliedSeq: number;
  readonly expandedSubagentIds?: readonly string[] | undefined;
  readonly includeSubagentIndex?: boolean | undefined;
  readonly turnsPerPage?: number | undefined;
  readonly maxPages?: number | undefined;
  readonly createRequestId: () => string;
}

/** `recoverLaggedStream` 恢复执行结果。 */
export type RecoverLaggedStreamResult =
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

/**
 * 在收到 `StreamLagged` 并退订旧流后执行确定性补齐：
 * 1. 按 `backward_from_latest` 从最新轮次循环翻页，直到同时满足全局水位已覆盖与
 *    `minPageEventSeq <= localAppliedSeq + 1`（或无更多页 / `hasWriteGap` / 达最大页数上限）；
 * 2. 若恢复期间检测到快照代际已切换，立即转为 `reset` 语义；
 * 3. 若当前存在已展开的子会话面板，刷新 `session_subagents_list` 与各子历史分页，弥补主分页过滤盲区。
 */
export async function recoverLaggedStream(
  params: RecoverLaggedStreamParams,
): Promise<RecoverLaggedStreamResult> {
  const maxPages = params.maxPages ?? DEFAULT_RECOVERY_MAX_PAGES;
  const turnsPerPage = params.turnsPerPage ?? 10;
  const collectedReversed: SessionHistoryPageResult[] = [];

  let cursorTurn: number | null = null;
  let latestPersistedSeq = 0;
  let minCollectedEventSeq: number | null = null;
  let hasWriteGap = false;

  for (let pageIdx = 0; pageIdx < maxPages; pageIdx += 1) {
    const page: SessionHistoryPageResult = await params.transport.sendCommand(
      params.createRequestId(),
      "session_history_page",
      {
        sessionId: params.sessionId,
        generation: params.notice.generation,
        subagentSessionId: null,
        direction: "backward_from_latest",
        cursorTurn,
        turnsPerPage,
      },
    );

    if (page.generation != null && page.generation !== params.notice.generation) {
      return {
        outcome: "reset",
        newGeneration: page.generation,
      };
    }

    if (pageIdx === 0) {
      latestPersistedSeq = page.persistedWatermarkSeq;
    } else {
      latestPersistedSeq = Math.max(latestPersistedSeq, page.persistedWatermarkSeq);
    }

    if (page.hasWriteGap) {
      hasWriteGap = true;
    }

    for (const item of page.items) {
      if (minCollectedEventSeq === null || item.stamp.eventSeq < minCollectedEventSeq) {
        minCollectedEventSeq = item.stamp.eventSeq;
      }
    }

    collectedReversed.push(page);

    const nextCursor = page.nextCursorTurn ?? null;
    const globalSatisfied = latestPersistedSeq >= params.notice.watermarkEventSeq;
    const localOverlapReached =
      minCollectedEventSeq !== null && minCollectedEventSeq <= params.localAppliedSeq + 1;

    if (hasWriteGap || nextCursor === null || (globalSatisfied && localOverlapReached)) {
      break;
    }
    cursorTurn = nextCursor;
  }

  const pagesChronological = [...collectedReversed].reverse();

  let subagentIndexResult: SessionSubagentsListResult | null = null;
  const subagentPages: SessionHistoryPageResult[] = [];
  const expandedIds = params.expandedSubagentIds ?? [];
  if (expandedIds.length > 0 || params.includeSubagentIndex) {
    subagentIndexResult = await params.transport.sendCommand(
      params.createRequestId(),
      "session_subagents_list",
      {
        sessionId: params.sessionId,
        generation: params.notice.generation,
        parentSessionId: null,
      },
    );
    const refreshedPages = await Promise.all(
      expandedIds.map((subId) =>
        params.transport.sendCommand(
          params.createRequestId(),
          "session_history_page",
          {
            sessionId: params.sessionId,
            generation: params.notice.generation,
            subagentSessionId: subId,
            direction: "forward_from_first",
            cursorTurn: 0,
            turnsPerPage,
          },
        ),
      ),
    );
    for (const subPage of refreshedPages) {
      subagentPages.push(subPage);
    }
  }

  return {
    outcome: "recovered",
    generation: params.notice.generation,
    resumeEventSeq: Math.max(params.localAppliedSeq, latestPersistedSeq),
    pagesChronological,
    subagentIndexResult,
    subagentPages,
    hasWriteGap,
  };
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
  readonly includeSubagentIndex?: boolean;
  readonly onLagged?: (notice: StreamLaggedNotice, appliedSeq: number) => void;
  readonly createRequestId: () => string;
  readonly onDelta: (frame: CursorStreamFrame<TimelineDelta>) => void;
  readonly onReset: (newGeneration: TimelineGenerationToken) => void | Promise<void>;
  readonly onRecovered: (result: Extract<RecoverLaggedStreamResult, { readonly outcome: "recovered" }>) => void;
  readonly onError?: ((err: Error | ContractSubscriptionError) => void) | undefined;
  readonly onClose?: ((reason: SubscriptionCloseReason) => void) | undefined;
}

/** 可控制生命周期的恢复订阅句柄。 */
export interface ManagedStreamSubscription {
  stop(): void;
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

  const startSubscribe = (
    cursor: { readonly generation: TimelineGenerationToken; readonly lastEventSeq: number } | null,
  ) => {
    if (stopped) {
      return;
    }
    unsubCurrent?.();
    unsubCurrent = options.transport.subscribeStream<TimelineDelta>(options.sessionId, {
      ...(cursor ? { resumeCursor: cursor } : {}),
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
        appliedSeq = frame.stamp.eventSeq;
        options.onDelta(frame);
      },
      onReset: (newGeneration) => {
        if (stopped) {
          return;
        }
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
        options.onLagged?.(notice, snapshotAppliedSeq);
        if (stopped) return;
        void recoverLaggedStream({
          transport: options.transport,
          sessionId: options.sessionId,
          notice,
          localAppliedSeq: snapshotAppliedSeq,
          expandedSubagentIds: options.getExpandedSubagentIds?.(),
          includeSubagentIndex: options.includeSubagentIndex,
          createRequestId: options.createRequestId,
        })
          .then((result) => {
            recovering = false;
            if (stopped) {
              return;
            }
            if (result.outcome === "reset") {
              currentGeneration = result.newGeneration;
              appliedSeq = 0;
              void Promise.resolve(options.onReset(result.newGeneration)).catch((err: unknown) => {
                if (!stopped) {
                  options.onError?.(err instanceof Error ? err : new Error(String(err)));
                }
              });
              startSubscribe({
                generation: result.newGeneration,
                lastEventSeq: 0,
              });
              return;
            }
            currentGeneration = result.generation;
            appliedSeq = result.resumeEventSeq;
            options.onRecovered(result);
            startSubscribe({
              generation: result.generation,
              lastEventSeq: result.resumeEventSeq,
            });
          })
          .catch((err: unknown) => {
            recovering = false;
            if (!stopped) {
              options.onError?.(err instanceof Error ? err : new Error(String(err)));
            }
          });
      },
      onError: options.onError,
      onClose: (reason) => {
        if (!recovering && !stopped) {
          options.onClose?.(reason);
        }
      },
    });
  };

  startSubscribe(options.initialCursor ?? null);

  return {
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
