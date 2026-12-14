import type { SessionApi } from "../backend/api";
import type { draft } from "../models/draft";
import type { Message } from "../models";
import { editable } from "../shared/messages";
import type { Feed } from "./streams";

export function revisionActions(state: ReturnType<typeof draft>, api: SessionApi, visible: () => Feed | undefined,
  feeds: Map<string, Feed>, follow: () => void) {
  let selection = 0;
  const id = state.row.sessionId;

  function blocked(target: Feed) {
    const { row } = state;
    const { history, index, mode, reading, readError } = target.model;
    if (!row.supportsRevert || !api.valid() || state.disposed || target.disposed) return "当前会话无法回退";
    if (!history || history.hasWriteGap || reading || readError || !["snapshot", "following"].includes(mode) ||
        !row.generation || row.generation !== index.generation) return "请先重新读取完整历史";
    if (row.isRunning || row.queuedInputs) return "请等待运行和排队消息处理完成";
    if (row.pendingApprovals || index.gates.pendingApprovals.length || index.gates.pendingElicitations.length) {
      return "请先处理待审批或待回答事项";
    }
    return "";
  }

  function reason() {
    const target = visible();
    if (!target || state.locked || state.uploading) return "请等待会话就绪或核对上次操作";
    if (state.revisionText) return "请先处理上次编辑的正文";
    return blocked(target);
  }

  let edit: ReturnType<SessionApi["editMessage"]> | undefined;
  let opened: Message | undefined;
  let unsubscribe: (() => void) | undefined;
  function close() {
    unsubscribe?.();
    unsubscribe = undefined;
    edit?.close();
    edit = undefined;
    opened = undefined;
  }
  function begin(original: Message, generation: string, invalidate?: () => void) {
    close();
    const target = visible();
    const ticket = selection;
    const index = target?.model.index;
    if (!target || !index || !index.generation || index.generation !== generation || reason()) throw Error("当前会话无法编辑");
    opened = original;
    edit = api.editMessage(original, id, index.generation, () =>
      ticket === selection && visible() === target && !state.disposed && !target.disposed &&
      state.row.generation === generation && index === target.model.index &&
      index.read(null, original.itemKey).item === original, () => state.effort || null);
    unsubscribe = index.subscribe(change => {
      if (change.kind !== "reset" && (change.scope !== null || change.key !== original.itemKey)) return;
      if (index.read(null, original.itemKey).item === original) return;
      invalidate?.();
    });
    return edit.read();
  }

  async function send(original: Message, generation: string, input: string) {
    const target = visible();
    const text = input;
    if (!target || !text.trim() || !editable(original) || reason() || state.row.generation !== generation ||
        target.model.index.read(null, original.itemKey).item !== original) return false;
    const ticket = selection;
    const active = () => ticket === selection && !state.disposed && api.valid() && visible() === target && !target.disposed;
    if (!edit || opened !== original) return false;
    const { revertId, requestId, payload } = edit.prepare(text);
    const effort = payload.effort;
    close();
    state.revisionText = text;
    state.reverting = state.pending = true;
    state.notice = "正在回退对话…";
    let confirmed = false;
    let dispatched = false;
    function unknown(message: string) {
      state.notice = message;
      state.uncertain = true;
    }
    try {
      const ack = await api.revert(id, original.turnIndex, generation, revertId);
      if (state.disposed) return true;
      if (ack.result === "rejected") {
        state.notice = "回退被拒绝，未重新发送。";
        return true;
      }
      if (ack.result !== "accepted" || !ack.generation) {
        unknown("回退结果未知，未重新发送，请核对历史。");
        return true;
      }
      if (!active()) {
        unknown("回退已确认，会话已切换，未重新发送。请重新读取历史。");
        return true;
      }
      confirmed = true;
      const next = ack.generation;
      const compatible = (value: string | null) => !value || value === generation || value === next;
      if (!compatible(state.row.generation) || !compatible(target.model.index.generation)) {
        unknown("会话版本再次变化，未重新发送，请核对历史。");
        return true;
      }
      // 新历史接替旧订阅。避免摘要先到时，旧跟随缓存误将正在重读的目标释放。
      if (feeds.get(id) === target) feeds.delete(id);
      state.notice = "回退已确认，正在核对历史…";
      const loading = target.load(false, next);
      const index = target.model.index;
      await Promise.all([loading, api.refresh()]);
      if (state.disposed) return true;
      if (!active() || index !== target.model.index || state.row.generation !== next || blocked(target) ||
          target.model.history?.mainItems.some(item => item.turnIndex >= original.turnIndex)) {
        unknown("回退已确认，历史或会话状态已变化，未重新发送，请核对。");
        return true;
      }
      target.row = state.row;
      feeds.set(id, target);
      target.start();
      if (!await target.confirmFollow(next) || !active() || state.row.generation !== next || blocked(target)) {
        if (!state.disposed) unknown("回退已确认，订阅未建立，未重新发送，请核对。");
        return true;
      }
      if (effort != null && !state.row.options?.efforts.includes(effort)) {
        unknown("回退已确认，当前会话不再支持所选推理强度，未重新发送。请核对草稿和选项。");
        return true;
      }
      state.notice = "回退已确认，正在重新发送…";
      dispatched = true;
      const { result } = await api.submit(id, payload, requestId);
      if (state.disposed) return true;
      if (result === "rejected") state.notice = "回退已完成，重新发送被拒绝。";
      else if (result !== "accepted" || !active() || state.row.generation !== next) {
        unknown("回退已完成，重新发送结果待核对。");
      } else {
        state.revisionText = "";
        state.notice = "对话已回退，宿主已接收新正文。";
        follow();
      }
    } catch {
      if (!state.disposed) unknown("操作未能完整核实，请先核对会话历史。");
    } finally {
      if (confirmed && !dispatched && active() && !state.text && !state.filled) {
        state.text = text;
        state.revisionText = "";
      }
      state.reverting = state.pending = false;
    }
    return true;
  }
  return { reason, begin, send, close, leave() { selection++; close(); } };
}
