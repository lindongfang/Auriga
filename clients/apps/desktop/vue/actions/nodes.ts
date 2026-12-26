import type { NodeApi } from "../backend/api";
import type { DirectoryNode } from "../shared/directory";
import { pairingPreview } from "../shared/gateway";
import { nodeState } from "../models/nodes";

export function nodeActions(api: NodeApi, releaseDrafts?: (id: string) => boolean) {
  const state = nodeState();
  let code = "";
  let disposed = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let wake: (() => void) | undefined;
  function cancel() {
    state.preview = state.removing = null;
    code = "";
  }
  function paste(value: string) {
    if (disposed || state.busy) return;
    cancel();
    state.notice = state.progress = "";
    const raw = value.trim();
    const result = api.preview(raw);
    if (typeof result === "string") state.notice = result;
    else {
      code = raw;
      state.preview = result;
    }
  }
  async function bounded<T>(work: Promise<T>, deadline: number) {
    const timeout = new Promise<never>((_, reject) => {
      wake = () => reject(new Error("已停止等待"));
      timer = setTimeout(wake, Math.max(0, deadline - Date.now()));
    });
    try { return await Promise.race([work, timeout]); }
    finally { clearTimeout(timer); wake = undefined; }
  }
  async function pair(name: string) {
    if (!state.preview || disposed || state.busy) return;
    if (state.preview.expires <= Date.now()) {
      cancel();
      state.notice = "配对码已过期";
      return;
    }
    if (/[\p{Cc}]|auriga-pair:|pt_[0-9a-f]{32}/iu.test(name) || name.length > 100 || !pairingPreview(code, name)) {
      state.notice = "请检查节点备注";
      return;
    }
    const key = state.preview.fingerprint;
    state.busy = true;
    state.notice = "";
    state.progress = "正在提交配对";
    const deadline = Date.now() + 90000;
    try {
      const sent = api.submit(code, name.trim() || null);
      cancel();
      const ticket = await bounded(sent, deadline);
      if (disposed) return;
      if (!ticket) {
        state.progress = "";
        state.notice = "配对回执不匹配，请核对保存的节点";
        return;
      }
      const until = Math.min(ticket.expires, deadline);
      state.progress = "等待远端批准";
      while (!disposed && Date.now() < until) {
        const result = await bounded(api.poll(ticket, key), until);
        if (disposed || Date.now() >= until) break;
        if (result === "pending") {
          await new Promise<void>(resolve => {
            wake = resolve;
            timer = setTimeout(resolve, Math.min(500, until - Date.now()));
          });
          continue;
        }
        if (typeof result === "object" && result.commit()) state.progress = "配对已批准，请查看节点状态";
        else {
          state.progress = "";
          state.notice = result === "expired" ? "配对请求已过期" : result === "rejected" ?
            "远端拒绝了配对请求" : "配对回执不匹配，请核对保存的节点";
        }
        return;
      }
      if (!disposed) {
        state.progress = "";
        state.notice = Date.now() >= ticket.expires ? "配对请求已过期" : "等待超时，配对结果未知";
      }
    } catch {
      if (!disposed) {
        state.progress = "";
        state.notice = "配对结果未知，请核对远端状态与本机记录";
      }
    } finally {
      api.end();
      clearTimeout(timer);
      wake = undefined;
      state.busy = false;
    }
  }
  async function change(node: DirectoryNode, kind: "remove" | "connect" | "disconnect") {
    if (state.busy || disposed || (kind === "remove" && state.removing !== node)) return;
    cancel();
    state.progress = state.notice = "";
    if (!api.matches(node)) { state.notice = "目标已变化，请重新选择"; return; }
    if (kind === "remove" && releaseDrafts && !releaseDrafts(node.nodeId)) {
      state.notice = "该节点有操作正在提交，请完成后再移除";
      return;
    }
    state.busy = true;
    try {
      await api.change(node, kind);
      if (!disposed) state.progress = kind === "remove" ? "已移除桌面记录" : "操作已完成，请查看节点状态";
    } catch { if (!disposed) state.notice = "连接操作未确认，请核对节点状态"; }
    finally { state.busy = false; }
  }
  return { state, paste, cancel, pair, probe: api.probe,
    ask(node: DirectoryNode) { if (!disposed && !state.busy && api.matches(node)) state.removing = node; },
    remove() { if (state.removing) return change(state.removing, "remove"); },
    connect: (node: DirectoryNode) => change(node, "connect"),
    disconnect: (node: DirectoryNode) => change(node, "disconnect"),
    dispose() {
      disposed = true;
      cancel();
      clearTimeout(timer);
      wake?.();
      api.end();
    },
  };
}
export type NodeActions = ReturnType<typeof nodeActions>;
