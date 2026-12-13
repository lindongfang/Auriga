import { MAX_CONTROL_FRAME_BYTES, type SessionPromptParams } from "@auriga/contract-client";
import type {
  ProjectedTimelineItem, SessionTransportPort, TimelineGenerationToken,
} from "@auriga/contract-client";

export interface EditTarget {
  readonly nodeId: string;
  readonly sessionId: string;
  readonly generation: TimelineGenerationToken;
  readonly transport: SessionTransportPort;
  readonly load: number;
  readonly items: readonly ProjectedTimelineItem[];
}

export interface EditOptions {
  target(): EditTarget | null;
  requestId(): string;
  effort(): string | null;
  refresh(generation: TimelineGenerationToken): Promise<boolean>;
  unsent(text: string, reason: "refresh" | "send"): void;
  expired(): void;
}

const expired = "原消息或连接已变化，编辑已失效，请重新打开原消息。";
const incomplete = "原文不完整，无法重新编辑，未回退对话。";
const overBudget = "超出可编辑或发送的字节上限，未回退对话。";

/** 捕获不可变身份。原位变更的投影对象不能作为确认凭据。 */
export function bindMessageEdit(item: ProjectedTimelineItem, options: EditOptions) {
  const initial = options.target();
  if (!initial || item.kind !== "user_prompt" || item.subagentSessionId != null || !item.isComplete) {
    throw new Error(expired);
  }
  const { sessionId, generation, nodeId, transport, load } = initial;
  const { itemKey, anchorSeq, lastItemEventSeq, turnIndex, text } = item;
  const field = item.details?.find(d => d.field === "message");
  const ref = field && { ...field };
  let closed = false;
  let ready = false;

  const current = () => {
    if (closed) return false;
    const target = options.target();
    if (!target || target.load !== load || target.transport !== transport ||
        target.nodeId !== nodeId || target.sessionId !== sessionId || target.generation !== generation) return false;
    const matches = target.items.filter(it => it.itemKey === itemKey && it.turnIndex === turnIndex);
    const live = matches[0];
    const now = live?.details?.find(d => d.field === "message");
    return matches.length === 1 && live?.anchorSeq === anchorSeq &&
      live.lastItemEventSeq === lastItemEventSeq && live.kind === "user_prompt" && live.isComplete &&
      live.subagentSessionId == null && live.promptStatus !== "cancelled_queued" && live.text === text &&
      now?.revision === ref?.revision && now?.status === ref?.status && now?.rawBytes === ref?.rawBytes;
  };
  const requireCurrent = () => { if (!current()) throw new Error(expired); };

  async function read() {
    requireCurrent();
    ready = false;
    if (!ref) {
      if (new TextEncoder().encode(text).length > MAX_CONTROL_FRAME_BYTES) throw new Error(overBudget);
      ready = true;
      return text;
    }
    const size = ref.rawBytes;
    if (ref.status !== "available" || !ref.revision || size == null || !Number.isSafeInteger(size) || size <= 0) {
      throw new Error(incomplete);
    }
    if (size > MAX_CONTROL_FRAME_BYTES) throw new Error(overBudget);
    const bytes = new Uint8Array(size);
    let offset = 0;
    while (offset < size) {
      requireCurrent();
      const result = await transport.sendCommand(options.requestId(), "history_detail", {
        sessionId, generation, subagentSessionId: null, itemKey, field: "message", revision: ref.revision, offset,
      }).catch(() => { throw new Error("原文读取失败，请重试。未回退对话。"); });
      requireCurrent();
      if (result.status !== "complete" || result.dataBase64.length > 4 * Math.ceil(65536 / 3)) {
        throw new Error(incomplete);
      }
      let part: Uint8Array;
      try {
        part = Uint8Array.from(atob(result.dataBase64), c => c.charCodeAt(0));
      } catch {
        throw new Error(incomplete);
      }
      const end = offset + part.length;
      if (!part.length || part.length > 65536 || end > size ||
          (result.nextOffset ?? null) !== (end === size ? null : end)) throw new Error(incomplete);
      bytes.set(part, offset);
      offset = end;
    }
    try {
      const full = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
      ready = true;
      return full;
    } catch {
      throw new Error(incomplete);
    }
  }

  async function confirm(nextText: string) {
    if (!ready || !nextText.trim()) throw new Error(incomplete);
    requireCurrent();
    const revertId = options.requestId();
    const requestId = options.requestId();
    const effort = options.effort();
    const payload: SessionPromptParams = {
      sessionId, text: nextText, attachmentBlobIds: [], ...(effort == null ? {} : { effort }),
    };
    const frame = { type: "command", requestId, command: { action: "session_prompt", payload } };
    if (nextText.length > MAX_CONTROL_FRAME_BYTES ||
        new TextEncoder().encode(JSON.stringify(frame)).length > MAX_CONTROL_FRAME_BYTES) {
      throw new Error(overBudget);
    }
    requireCurrent();
    ready = false;
    const result = await transport.sendCommand(revertId, "session_revert", {
      sessionId, beforeTurnIndex: turnIndex,
    });
    try {
      if (result.sessionId !== sessionId || result.revertedToTurnIndex !== turnIndex ||
          !await options.refresh(result.generation)) throw new Error("回退后会话刷新失败，未自动重发。");
    } catch (err) {
      options.unsent(nextText, "refresh");
      throw err;
    }
    try {
      await transport.sendCommand(requestId, "session_prompt", payload);
    } catch (err) {
      options.unsent(nextText, "send");
      throw err;
    }
  }

  function close(notify: boolean) {
    if (closed) return;
    closed = true;
    if (notify) options.expired();
  }
  return { read, current, confirm, close };
}
