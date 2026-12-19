import type { SessionApi } from "../backend/api";
import type { Message } from "../models";

export type DetailRef = NonNullable<Message["details"]>[number];
export type ReadHistoryDetail = (
  item: Message, reference: DetailRef, offset: number, signal: AbortSignal,
) => ReturnType<SessionApi["historyDetail"]>;

const segmentBytes = 64 * 1024;
const editBytes = 256 * 1024;
const timeoutMs = 30_000;

class DetailFailure extends Error {}
export class DetailInvalidated extends DetailFailure {
  constructor() { super("原消息或读取权限已变化，请重新打开。"); }
}

export function detailError(error: unknown): string {
  return error instanceof DetailFailure ? error.message : "原文传输失败，请重试。";
}

export function messageReference(item: Message): DetailRef | undefined {
  return item.details?.find(ref => ref.field === "message");
}

export function detailName(field: DetailRef["field"]) {
  switch (field) {
    case "message": return "正文";
    case "reasoning": return "公开推理";
    case "tool_input": return "工具输入";
    case "tool_output": return "工具输出";
    case "diff_text": return "差异文本";
    default: return "";
  }
}

function unavailable(status: DetailRef["status"]): string {
  switch (status) {
    case "complete":
    case "available": return "";
    case "source_missing": return "原始来源缺失";
    case "write_gap": return "历史存在写入缺口";
    case "truncated": return "原文已裁剪";
    case "compacted": return "原文已精简";
    case "read_failed": return "原文读取失败";
    default: return "原文状态未知";
  }
}

function validOffset(value: number) {
  return Number.isSafeInteger(value) && value >= 0;
}

export function detailBlock(reference: DetailRef): string {
  const blocked = unavailable(reference.status);
  if (blocked) return blocked;
  if (!detailName(reference.field) || typeof reference.revision !== "string" || !reference.revision.trim()) {
    return "原文引用无效";
  }
  if (reference.rawBytes != null && !validOffset(reference.rawBytes)) return "原文字节数无效";
  if ((reference.discardedBytes ?? 0) !== 0 || reference.discardedFrom != null || reference.discardedThrough != null) {
    return "原文已裁剪";
  }
  return "";
}

// 只有过程条目的正文引用以 rawBytes 描述保留窗口。工具输入输出的损失区间仍按原规则拒绝。
export function isRetainedMessage(item: Message, reference: DetailRef) {
  const { field, status, rawBytes, discardedBytes, discardedFrom, discardedThrough } = reference;
  return (item.kind === "unknown" || item.kind === "tool_call") && item.compactedAtMs == null &&
    field === "message" && status === "truncated" &&
    reference.revision === [item.anchorSeq, item.lastItemEventSeq, 0].join("-") &&
    rawBytes != null && validOffset(rawBytes) && rawBytes > 0 &&
    discardedBytes != null && validOffset(discardedBytes) && discardedBytes > 0 &&
    discardedFrom == null && discardedThrough == null;
}

type Access = "original" | "browse";

function check(item: Message, reference: DetailRef, signal: AbortSignal, access: Access) {
  if (signal.aborted) throw new DetailFailure("已取消读取。");
  const scope = item.subagentSessionId;
  if (!item.details?.includes(reference) || typeof item.itemKey !== "string" || !item.itemKey.trim() ||
      !validOffset(item.anchorSeq) || !validOffset(item.turnIndex) || !validOffset(item.lastItemEventSeq) ||
      (scope != null && (typeof scope !== "string" || !scope.trim())) ||
      item.details.filter(other => other.field === reference.field).length !== 1) {
    throw new DetailInvalidated();
  }
  if (access === "browse" && isRetainedMessage(item, reference)) return;
  const reason = detailBlock(reference);
  if (reason) throw new DetailFailure(reason);
}

// 连接与目标归属由注入端逐段复核。即使底层命令不能中断，取消也要立即结束本次等待。
async function request(item: Message, reference: DetailRef, read: ReadHistoryDetail, offset: number,
  signal: AbortSignal, access: Access) {
  check(item, reference, signal, access);
  const part = new AbortController();
  const cancel = () => part.abort();
  const timer = setTimeout(cancel, timeoutMs);
  signal.addEventListener("abort", cancel, { once: true });
  try {
    const stopped = new Promise<never>((_, reject) => {
      part.signal.onabort = () => reject(new DetailFailure(
        signal.aborted ? "已取消读取。" : "原文读取超时，请重试。",
      ));
    });
    const result = await Promise.race([read(item, reference, offset, part.signal), stopped]);
    check(item, reference, signal, access);
    return result;
  } catch (error) {
    if (error instanceof DetailFailure) throw error;
    if (error && typeof error === "object" && "category" in error) {
      const restart = error.category === "internal_unavailable" &&
        "action" in error && error.action === "history_detail" &&
        "publicMessage" in error && error.publicMessage === "history_restart_required";
      if (error.category === "unauthorized" || restart) throw new DetailInvalidated();
    }
    throw new DetailFailure(detailError(error));
  } finally {
    clearTimeout(timer);
    part.signal.onabort = null;
    signal.removeEventListener("abort", cancel);
  }
}

const invalid = () => new DetailFailure("原文分段或字节位置不一致，请重试。");

function bytesOf(data: string) {
  if (typeof data !== "string" || data.length > Math.ceil(segmentBytes / 3) * 4) throw invalid();
  // atob 容许缺失填充与空白，编码往返还可排除末位非零填充。
  try {
    const decoded = atob(data);
    if (decoded.length > segmentBytes || btoa(decoded) !== data) throw invalid();
    return Uint8Array.from(decoded, c => c.charCodeAt(0));
  } catch { throw invalid(); }
}

interface Position { readonly offset: number; readonly carry: Uint8Array }
const start: Position = { offset: 0, carry: new Uint8Array() };

async function segment(item: Message, reference: DetailRef, read: ReadHistoryDetail, position: Position,
  signal: AbortSignal, access: Access) {
  const { offset, carry } = position;
  const total = reference.rawBytes;
  const result = await request(item, reference, read, offset, signal, access);
  if (!result) throw invalid();
  const reason = unavailable(result.status);
  if (reason) throw new DetailFailure(reason);
  if (reference.status === "truncated" && result.status !== "complete") throw invalid();
  const bytes = bytesOf(result.dataBase64);
  const end = offset + bytes.length;
  const more = result.nextOffset != null;
  if (!validOffset(end) || (more && result.nextOffset !== end) ||
      (!bytes.length && (more || offset !== 0)) ||
      (total != null && (more ? end >= total : end !== total))) throw invalid();

  // 每次独立解码，失败不会改变上一段的断点。保留末尾至多 3 个未组成字符的字节。
  const joined = new Uint8Array(carry.length + bytes.length);
  joined.set(carry);
  joined.set(bytes, carry.length);
  try {
    const text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(joined, { stream: more });
    const tail = more ? joined.slice(new TextEncoder().encode(text).length) : start.carry;
    return { text, position, next: { offset: end, carry: tail }, more };
  } catch { throw new DetailFailure("原文不是有效的 UTF-8 文本。"); }
}

export async function readMessageText(item: Message, read: ReadHistoryDetail | undefined,
  purpose: "copy" | "edit" | "refill", signal: AbortSignal = new AbortController().signal): Promise<string> {
  if (signal.aborted) throw new DetailFailure("已取消读取。");
  const reference = messageReference(item);
  if (reference) check(item, reference, signal, "original");
  if (purpose === "edit") {
    const bytes = reference ? reference.rawBytes : new TextEncoder().encode(item.text).length;
    if (bytes == null) throw new DetailFailure("原文长度未知，无法编辑。");
    if (bytes > editBytes) throw new DetailFailure("原文超过 256 KiB，无法编辑。");
  }
  if (!reference) return item.text;
  if (!read) throw new DetailInvalidated();
  let position = start;
  const parts: string[] = [];
  for (;;) {
    const part = await segment(item, reference, read, position, signal, "original");
    check(item, reference, signal, "original");
    parts.push(part.text);
    if (!part.more) return parts.join("");
    position = part.next;
  }
}

type Segment = Awaited<ReturnType<typeof segment>>;
export type DetailDirection = "previous" | "next";

// 每个展开字段独立持有四段正文。只记录有限的续读位置，更久的断点按原修订从头重建。
export function detailWindow(item: Message, reference: DetailRef, read: ReadHistoryDetail) {
  const positions = new Map<number, Position>();
  let pages: readonly Segment[] = [];
  let progress = 0;
  let done = false;

  function remember(part: Segment) {
    positions.set(part.next.offset, part.position);
    if (positions.size > 256) positions.delete(positions.keys().next().value!);
  }

  async function previous(first: Position, signal: AbortSignal) {
    let cursor = positions.get(first.offset) ?? start;
    for (;;) {
      const part = await segment(item, reference, read, cursor, signal, "browse");
      if (!part.more || part.next.offset > first.offset) throw invalid();
      if (part.next.offset === first.offset) {
        const tail = part.next.carry;
        if (tail.length !== first.carry.length || tail.some((byte, i) => byte !== first.carry[i])) throw invalid();
        return part;
      }
      remember(part);
      cursor = part.next;
    }
  }

  function view() {
    return {
      pages, progress, done,
      earlier: (pages[0]?.position.offset ?? 0) > 0,
      later: (pages.at(-1)?.next.offset ?? 0) < progress,
    };
  }

  async function move(direction: DetailDirection, signal: AbortSignal) {
    const back = direction === "previous";
    const first = pages[0]?.position;
    const last = pages.at(-1);
    let part: Segment;
    if (back) {
      if (!first?.offset) return view();
      part = await previous(first, signal);
    } else {
      if (last && !last.more) return view();
      part = await segment(item, reference, read, last?.next ?? start, signal, "browse");
    }
    check(item, reference, signal, "browse");
    if (!back && last && last.next.offset < progress &&
        (part.next.offset > progress || part.more !== (!done || part.next.offset < progress))) throw invalid();
    remember(part);
    pages = back ? [part, ...pages.slice(0, 3)] : [...pages.slice(-3), part];
    progress = Math.max(progress, part.next.offset);
    done ||= !part.more;
    return view();
  }
  return { move, view };
}
