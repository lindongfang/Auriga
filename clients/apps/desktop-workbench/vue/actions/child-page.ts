import type { SessionApi } from "../backend/api";
import type { Timeline } from "../models/timeline";

export async function childPage(api: SessionApi, model: Timeline, scope: string, signal: AbortSignal,
  active: () => boolean = () => true) {
  const { index, history, childEpoch } = model;
  const generation = index.generation;
  const valid = () => active() && !signal.aborted && api.valid() && model.childEpoch === childEpoch && model.index === index && model.history &&
    model.index.generation === generation && ["snapshot", "following"].includes(model.mode);
  if (!history || !generation || !scope.trim() || !valid()) return false;
  const prior = Object.hasOwn(history.subagentTimelines, scope) ? history.subagentTimelines[scope] : undefined;
  const cursor = prior?.nextCursorTurn ?? null;
  if (prior?.hasLoadedHistory && cursor === null && !prior.nextContinuation) return true;
  const ticket = index.begin({ kind: "history", scope });
  signal.addEventListener("abort", ticket.cancel, { once: true });
  try {
    const page = await api.history(history.sessionId, generation, cursor, scope, prior?.nextContinuation);
    if (!valid() || page.sessionId !== history.sessionId || page.subagentSessionId !== scope ||
        page.generation !== generation ||
        (page.nextContinuation && page.nextContinuation === prior?.nextContinuation) || (page.nextCursorTurn != null &&
          (!Number.isSafeInteger(page.nextCursorTurn) || page.nextCursorTurn < 0 ||
            (cursor !== null && page.nextCursorTurn <= cursor))) ||
        !page.items.every(item => item.subagentSessionId === scope && item.stamp.generation === generation) ||
        !index.complete(ticket, page)) return false;
    model.history = index.snapshot();
    return true;
  } catch (error) {
    if (valid() && prior?.nextContinuation && api.expiredHistoryPosition(error) &&
        index.expireContinuation(scope, prior.nextContinuation)) model.history = index.snapshot();
    return false;
  } finally {
    signal.removeEventListener("abort", ticket.cancel);
    ticket.cancel();
  }
}
