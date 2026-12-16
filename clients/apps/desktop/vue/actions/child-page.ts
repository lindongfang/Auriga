import { combinedPage, historyChain, readableHistory, rememberSeam } from "./history-chain";
import type { SessionApi } from "../backend/api";
import type { Timeline } from "../models/timeline";

export async function childPage(api: SessionApi, model: Timeline, scope: string, signal: AbortSignal,
  active: () => boolean = () => true) {
  const { index, history, childEpoch } = model;
  const generation = index.generation;
  const valid = () => active() && !signal.aborted && api.valid() && model.childEpoch === childEpoch &&
    model.index === index && !!model.history && index.generation === generation && readableHistory(model);
  if (!history || !generation || !scope.trim() || !valid()) return false;
  const prior = Object.hasOwn(history.subagentTimelines, scope) ? history.subagentTimelines[scope] : undefined;
  const cursor = prior?.nextCursorTurn ?? null;
  const continuation = prior?.nextContinuation;
  if (prior?.hasLoadedHistory && cursor === null && !continuation) return true;
  const ticket = index.begin({ kind: "history", scope });
  signal.addEventListener("abort", ticket.cancel, { once: true });
  try {
    const pages = await historyChain(api, history.sessionId, generation, scope, cursor, continuation, valid, model.historySeams);
    if (!valid() || !index.complete(ticket, combinedPage(pages), true, true)) return false;
    rememberSeam(model, pages.at(-1)!);
    model.history = index.snapshot();
    return true;
  } catch {
    return false;
  } finally {
    signal.removeEventListener("abort", ticket.cancel);
    ticket.cancel();
  }
}
