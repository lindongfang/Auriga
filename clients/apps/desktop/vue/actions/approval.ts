import type { SessionApi } from "../backend/api";
import type { Message, Timeline } from "../models/timeline";
import { operations } from "../models/approval";
import { answer, distinct, validForm } from "../shared/questions";
import type { Feed } from "./streams";

type Records = ReturnType<typeof operations>;
type Action = { type: "choose"; optionId: string } | { type: "cancel" | "open" | "complete" }
  | { type: "answer"; choices: string[][]; note: string };

const books = new WeakMap<SessionApi, ReturnType<typeof approvalBook>>();
export function approvalsFor(api: SessionApi) {
  if (!books.has(api)) books.set(api, approvalBook());
  return books.get(api)!;
}

function approvalBook() {
  const records = new Map<string, Records>();
  return {
    retain(ids: Set<string>) {
      for (const id of records.keys()) if (!ids.has(id)) records.delete(id);
    },
    forSession(id: string) {
      if (!records.has(id)) records.set(id, operations());
      return records.get(id)!;
    },
  };
}

export function approvalActions(api: SessionApi, feed: Feed, records: Records, active: () => boolean) {
  const { model } = feed;
  const sessionId = feed.row.sessionId;
  function key(item: Message) {
    return JSON.stringify([model.index.generation, item.kind, item.approvalCard?.approvalId ?? item.elicitationCard?.elicitationId]);
  }

  function progress(item: Message) {
    return records.get(key(item))?.progress;
  }

  function eligible(item: Message, gates: Timeline["index"]["gates"]) {
    if (!active() || !api.valid() || feed.disposed || !model.history || model.history.hasWriteGap ||
        !["snapshot", "following"].includes(model.mode) ||
        model.index.read(item.subagentSessionId, item.itemKey, item.anchorSeq).item !== item ||
        !model.index.generation || item.diagnosticNotice) return false;
    const a = item.approvalCard, e = item.elicitationCard;
    const source = a?.subagentSessionId ?? e?.subagentSessionId;
    const scope = source ?? item.subagentSessionId;
    if (scope && model.history.subagentTimelines[scope]?.hasWriteGap) return false;
    if (source && item.subagentSessionId && source !== item.subagentSessionId) return false;
    if (a && !e && item.kind === "approval_card" && a.approvalId && a.status === "pending") {
      return Array.isArray(a.options) && distinct(a.options.map(o => o.optionId)) &&
        gates.pendingApprovals.some(g => g.itemKey === item.itemKey && g.anchorSeq === item.anchorSeq && g.approvalCard === a);
    }
    if (e && !a && item.kind === "elicitation_card" && e.elicitationId && e.status === "pending" &&
        gates.pendingElicitations.some(g => g.itemKey === item.itemKey && g.anchorSeq === item.anchorSeq && g.elicitationCard === e)) {
      if (e.mode === "url") return api.localOwner && !!e.urlAuth?.displayHost &&
        Array.isArray(e.questions) && e.questions.length === 0 && !e.allowCustomInput;
      return e.mode === "form" && !e.urlAuth && validForm(e);
    }
    return false;
  }

  function dispatch(item: Message, action: Action) {
    const a = item.approvalCard, e = item.elicitationCard;
    if (a) {
      if (action.type === "cancel") return api.decide(sessionId, a.approvalId, { outcome: "cancelled" });
      if (action.type === "choose" && a.options.some(o => o.optionId === action.optionId))
        return api.decide(sessionId, a.approvalId, { outcome: "selected", optionId: action.optionId });
    }
    if (!e) return;
    if (action.type === "cancel") return api.respond(sessionId, e.elicitationId, { kind: "cancelled" }, e.mode === "url");
    if (e.mode === "url") {
      if (action.type === "open") return api.openAuthorization(sessionId, e.elicitationId);
      if (action.type === "complete") return api.respond(sessionId, e.elicitationId, { kind: "url_auth_completed" }, true);
    } else if (action.type === "answer") {
      const decision = answer(e, action.choices, action.note);
      if (decision) return api.respond(sessionId, e.elicitationId, decision, false);
    }
  }

  async function submit(item: Message, action: Action) {
    if (!eligible(item, model.index.gates)) return;
    const status = progress(item);
    if (status && status !== "rejected" && status !== "opened") return;
    if (status === "opened" && action.type === "open") return;
    const id = key(item);
    const token = { progress: "pending" as const };
    records.set(id, token);
    const command = dispatch(item, action);
    if (!command) { records.delete(id); return; }
    const result = await command;
    if (records.get(id) !== token) return;
    records.set(id, { progress: result === "accepted" && action.type === "open" ? "opened" : result });
  }

  function reread() {
    for (const [id, entry] of records) if (entry.progress !== "pending" && entry.progress !== "accepted") records.delete(id);
  }
  return { local: api.localOwner, eligible, submit, progress, reread };
}
export type ApprovalActions = ReturnType<typeof approvalActions>;
