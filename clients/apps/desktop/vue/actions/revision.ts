import { DetailInvalidated, messageReference, readMessageText } from "./history-detail";
import { detailAccess } from "./detail-access";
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
        !row.generation || row.generation !== target.model.displayGeneration) return "请先重新读取完整历史";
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

  let loaded: Message | undefined;
  async function open(item: Message, signal: AbortSignal) {
    const target = visible();
    const ticket = ++selection;
    const generation = state.row.generation;
    const active = () => ticket === selection && !signal.aborted && target === visible() &&
      state.row.generation === generation && !reason() && editable(item);
    const access = detailAccess(api, visible, active);
    loaded = undefined;
    if (!access.current(item)) throw new DetailInvalidated();
    const text = await readMessageText(item, access.read, "edit", signal);
    if (!access.current(item)) throw new DetailInvalidated();
    loaded = item;
    return text;
  }

  async function send(original: Message, generation: string, input: string) {
    const target = visible();
    const text = input;
    if (!target || !text.trim() || !editable(original) || reason() || state.row.generation !== generation ||
        (messageReference(original) && original !== loaded) ||
        target.model.index.read(null, original.itemKey, original.anchorSeq).item !== original) return false;
    const ticket = selection;
    const active = () => ticket === selection && !state.disposed && api.valid() && visible() === target && !target.disposed;
    const effort = state.effort && state.row.options?.efforts.includes(state.effort) ? state.effort : "";
    const prepared = api.prepareRevision(id, text, effort);
    state.revisionText = text;
    if (!prepared) {
      state.notice = "完整请求超过 256 KiB，未回退，也未发送。已保留编辑正文。";
      return false;
    }
    let confirmed: string | undefined;
    let dispatched = false;
    state.reverting = state.pending = true;
    state.notice = "正在回退对话…";
    function unsent(message: string) {
      if (state.disposed) return;
      if (confirmed && !dispatched && active() && state.row.generation === confirmed &&
          !state.text && !state.filled && !state.uploading) {
        state.text = text;
        state.revisionText = "";
        state.refillCount++;
      }
      state.notice = message;
      state.uncertain = true;
    }
    function unknown(message: string) {
      state.notice = message;
      state.uncertain = true;
    }
    try {
      const ack = await api.revert(id, original.turnIndex, generation);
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
      const next = ack.generation;
      confirmed = next;
      const compatible = (value: string | null) => !value || value === generation || value === next;
      if (!compatible(state.row.generation) || !compatible(target.model.index.generation)) {
        unknown("会话版本再次变化，未重新发送，请核对历史。");
        return true;
      }
      // 新历史接替旧订阅。避免摘要先到时，旧跟随缓存误将正在重读的目标释放。
      if (feeds.get(id) === target) feeds.delete(id);
      state.refreshingRevision = true;
      state.notice = "回退已确认，正在核对历史…";
      const requireEmpty = original.turnIndex === 0;
      const loading = target.load(false, next, { requireEmpty });
      const index = target.model.index;
      await Promise.all([loading, api.refresh()]);
      if (state.disposed) return true;
      const matches = () => active() && target.model.index === index && state.row.generation === next &&
        index.generation === next && !blocked(target) &&
        !target.model.history?.mainItems.some(item => item.turnIndex >= original.turnIndex);
      if (!matches()) {
        unsent("回退已确认，历史或会话状态已变化，未重新发送，请核对。");
        return true;
      }
      target.row = state.row;
      state.notice = "正在确认新会话订阅…";
      const version = index.version;
      follow();
      const sent = target.initialSend();
      const subscribed = () => matches() && target.following && target.initialSend() === sent &&
        target.model.mode === "following" && index.version === version && feeds.get(id) === target;
      if (!sent) {
        unsent("回退已完成，订阅未建立，未重新发送。");
        return true;
      }
      await sent;
      if (!subscribed()) {
        unsent("回退已完成，订阅已变化，未重新发送。");
        return true;
      }
      // 协议没有订阅成功回执。宿主在同一连接按顺序处理订阅和下一次查询。
      const side = await api.children(id, next);
      if (!subscribed() || side.sessionId !== id || side.generation !== next || !Array.isArray(side.subagents) ||
          (requireEmpty && side.subagents.length !== 0)) {
        unsent("回退已完成，未能确认新订阅或子会话版本，未重新发送。");
        return true;
      }
      state.refreshingRevision = false;
      state.notice = "回退已确认，正在重新发送…";
      dispatched = true;
      const { result } = await prepared(state.row.options?.efforts);
      if (state.disposed) return true;
      if (result === "rejected") state.notice = "回退已完成，重新发送被拒绝。";
      else if (result !== "accepted" || !active() || state.row.generation !== next) {
        unknown("回退已完成，重新发送结果待核对。");
      } else {
        state.revisionText = "";
        state.notice = "";
      }
    } catch {
      if (confirmed && !dispatched) unsent("回退已完成，刷新或订阅失败，未重新发送。");
      else if (!state.disposed) unknown("操作未能完整核实，请先核对会话历史。");
    } finally {
      state.refreshingRevision = state.reverting = state.pending = false;
    }
    return true;
  }
  return { reason, open, send, leave() { selection++; loaded = undefined; } };
}
