import type { SessionApi } from "../backend/api";
import type { Generation, HistorySeam, Timeline } from "../models/timeline";

type Page = Awaited<ReturnType<SessionApi["history"]>>;

function natural(value: number | null | undefined): value is number {
  return value != null && Number.isSafeInteger(value) && value >= 0;
}

export function readableHistory(model: Timeline) {
  return model.mode === "snapshot" || model.mode === "following" ||
    (model.mode === "gap" && model.history?.hasWriteGap === true);
}

function seam(page: Page, seen: ReadonlySet<string>): HistorySeam {
  const forward = page.subagentSessionId != null;
  const item = (forward ? page.items.at(-1) : page.items[0])!;
  return { token: page.nextContinuation!, boundary: page.boundarySeq!, gap: page.hasWriteGap,
    complete: (forward ? page.lastTurnComplete : page.firstTurnComplete)!,
    turn: item.turnIndex, anchor: item.stamp.anchorSeq, seen };
}

function joins(previous: HistorySeam, page: Page, forward: boolean) {
  const item = forward ? page.items[0] : page.items.at(-1);
  if (!item || previous.boundary !== page.boundarySeq || previous.gap !== page.hasWriteGap) return false;
  if (previous.complete) return forward ? item.turnIndex > previous.turn : item.turnIndex < previous.turn;
  return item.turnIndex === previous.turn &&
    (forward ? item.stamp.anchorSeq > previous.anchor : item.stamp.anchorSeq < previous.anchor);
}

/** 写缺口会暂停自动读取。仅在该段已提交后才替换下一次显式续读的接缝。 */
export function rememberSeam(model: Timeline, page: Page) {
  const scope = page.subagentSessionId ?? null;
  if (!page.nextContinuation) {
    model.historySeams.delete(scope);
    return;
  }
  const seen = new Set(model.historySeams.get(scope)?.seen);
  seen.add(page.nextContinuation);
  model.historySeams.set(scope, seam(page, seen));
}

/** 普通历史在完整轮边界使用轮游标，只有同一快照的续段才校验跨页边界。 */
export async function historyChain(api: SessionApi, id: string, generation: Generation, scope: string | null,
  cursor: number | null, continuation: string | null | undefined, active: () => boolean,
  seams?: ReadonlyMap<string | null, HistorySeam>) {
  const pages: Page[] = [];
  let previous = continuation ? seams?.get(scope) : undefined;
  if (continuation && seams && previous?.token !== continuation) throw new Error("历史续读位置已变化");
  const seen = new Set(previous?.seen);
  const forward = scope !== null;
  for (;;) {
    if (!active()) throw new Error("读取目标已变化");
    if (continuation) seen.add(continuation);
    const page = await api.history(id, generation, continuation ? null : cursor, scope, continuation);
    const gen = page.generation ?? null;
    const start = page.items[0];
    const end = page.items.at(-1);
    const boundary = page.boundarySeq;
    const complete = forward ? page.lastTurnComplete : page.firstTurnComplete;
    const position = page.nextContinuation ?? null;
    const next = page.nextCursorTurn ?? null;
    if (!active() || page.sessionId !== id || (page.subagentSessionId ?? null) !== scope ||
        (gen == null && (start || boundary !== 0 || page.persistedWatermarkSeq !== 0 || scope !== null)) || (gen != null && !gen.trim()) ||
        (generation !== null && gen !== generation) || page.recoveryId != null || page.requiredScopes != null ||
        !natural(boundary) || !natural(page.persistedWatermarkSeq) || page.persistedWatermarkSeq < boundary ||
        typeof page.hasWriteGap !== "boolean" || typeof page.lastTurnComplete !== "boolean" ||
        typeof page.firstTurnComplete !== "boolean" || (position != null && (!position.trim() || seen.has(position))) ||
        (next != null && (!natural(next) || (cursor !== null && (forward ? next <= cursor : next >= cursor)))) ||
        (!complete && !position) ||
        (!start && (next !== null || position !== null || !complete || page.firstTurn != null || page.lastTurn != null)) ||
        (start && (start.turnIndex !== page.firstTurn || end?.turnIndex !== page.lastTurn)) ||
        page.items.some((item, i) => {
          const prior = page.items[i - 1];
          return (item.subagentSessionId ?? null) !== scope || item.stamp.generation !== gen ||
            !natural(item.turnIndex) || !natural(item.stamp.anchorSeq) || !natural(item.stamp.eventSeq) ||
            item.stamp.eventSeq < item.stamp.anchorSeq || item.stamp.eventSeq > boundary ||
            (prior && (prior.turnIndex > item.turnIndex || (prior.turnIndex === item.turnIndex &&
              prior.stamp.anchorSeq >= item.stamp.anchorSeq)));
        })) throw new Error("历史范围不一致");
    const incoming = forward ? page.firstTurnComplete : page.lastTurnComplete;
    if (incoming !== (previous?.complete ?? !continuation)) throw new Error("历史轮不完整");
    if (previous && !joins(previous, page, forward)) throw new Error("历史页未衔接");
    // 一轮的末段可能也带短期快照令牌。跨轮翻页无需依赖该快照仍然存活。
    if (complete && next !== null && start && end && (forward ? next <= end.turnIndex : next >= start.turnIndex)) {
      throw new Error("历史游标未推进");
    }
    if (next !== null && position !== null) {
      pages.push(complete ? { ...page, nextContinuation: null } : { ...page, nextCursorTurn: null });
    } else pages.push(page);
    if (complete || page.hasWriteGap) return pages;
    if (!position || !gen) throw new Error("缺少续读位置");
    previous = seam(page, seen);
    generation = gen;
    continuation = position;
  }
}

export function combinedPage(pages: readonly Page[]): Page {
  return { ...pages.at(-1)!, items: pages.flatMap(page => page.items) };
}
