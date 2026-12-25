import type { DirectoryBridge, ReleaseListener } from "../../backend/desktop";
import { windowState } from "../../models/window";

function message(value: unknown) {
  if (value && typeof value === "object" && "activeRuns" in value && "pendingApprovals" in value) {
    const { activeRuns, pendingApprovals } = value;
    if (typeof activeRuns === "number" && typeof pendingApprovals === "number" &&
        [activeRuns, pendingApprovals].every(n => Number.isSafeInteger(n) && n >= 0))
      return "当前有 " + activeRuns + " 项运行中的任务，" + pendingApprovals + " 项待审批。";
  }
  return "无法核实活跃任务与待审事项，请确认后再关闭。";
}

export function windowLifecycle(bridge: DirectoryBridge, reconnect: () => Promise<boolean>) {
  const state = windowState();
  let disposed = false;
  let stop: ReleaseListener | undefined;
  async function release(listener: ReleaseListener) {
    try { await listener(); } catch { /* 窗口销毁时监听可能已由宿主释放。 */ }
  }
  async function register() {
    if (!bridge.lifecycle) return;
    try {
      const listener = await bridge.lifecycle.onGuard(summary => {
        if (!disposed && !state.closing) {
          state.guard = message(summary);
          state.closeError = "";
        }
      });
      if (disposed) await release(listener);
      else stop = listener;
    } catch { if (!disposed) state.listenerFailed = true; }
  }
  void register();
  return {
    state,
    cancel() { if (!state.closing) state.guard = ""; },
    async close() {
      if (disposed || !state.guard || state.closing || !bridge.lifecycle) return;
      state.closing = true;
      state.closeError = "";
      try {
        await bridge.lifecycle.close();
        if (!disposed) state.guard = "";
      } catch { if (!disposed) state.closeError = "关闭窗口失败，请重试"; }
      finally { state.closing = false; }
    },
    async connect() {
      if (disposed || state.connecting) return;
      state.connectError = "";
      state.connecting = true;
      try {
        if (!await reconnect() && !disposed) state.connectError = "本机重连失败，请检查宿主状态后重试";
      } finally { state.connecting = false; }
    },
    dispose() {
      if (disposed) return;
      disposed = true;
      if (stop) void release(stop);
    },
  };
}
