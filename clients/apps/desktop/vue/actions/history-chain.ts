import type { SessionApi } from "../backend/api";
import type { Generation } from "../models/timeline";

type Page = Awaited<ReturnType<SessionApi["history"]>>;

function natural(value: number | null | undefined): value is number {
  return value != null && Number.isSafeInteger(value) && value >= 0;
}

/** 普通历史以一轮为最小提交单位。续读位置优先，前后页的锚点必须严格衔接。 */
export async function historyChain(api: SessionApi, id: string, generation: Generation, scope: string | null,
  cursor: number | null, continuation: string | null | undefined, active: () => boolean) {
  const pages: Page[] = [];
  const seen = new Set<string>();
  const forward = scope !== null;
  for (;;) {
    if (!active()) throw new Error("读取目标已变化");
    if (continuation) seen.add(continuation);
    const page = await api.history(id, generation, cursor, scope, continuation);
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
    const previous = pages.at(-1);
    if ((forward ? page.firstTurnComplete : page.lastTurnComplete) !== !previous) throw new Error("历史轮不完整");
    if (previous) {
      const left = (forward ? previous : page).items.at(-1);
      const right = (forward ? page : previous).items[0];
      if (previous.boundarySeq !== boundary || previous.hasWriteGap !== page.hasWriteGap ||
          !left || !right || left.turnIndex !== right.turnIndex || left.stamp.anchorSeq >= right.stamp.anchorSeq) {
        throw new Error("历史页未衔接");
      }
    }
    pages.push(page);
    if (complete || page.hasWriteGap) return pages;
    if (!position || !gen) throw new Error("缺少续读位置");
    generation = gen;
    continuation = position;
  }
}

export function combinedPage(pages: readonly Page[]): Page {
  return { ...pages.at(-1)!, items: pages.flatMap(page => page.items) };
}
