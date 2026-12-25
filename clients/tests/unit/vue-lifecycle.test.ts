import { expect, it, vi } from "vitest";
import { windowLifecycle } from "../../apps/desktop/vue/app/runtime/lifecycle";
import { startDirectory } from "../../apps/desktop/vue/app/runtime/directory";
import { settingsActions } from "../../apps/desktop/vue/actions/system";
import type { DirectoryBridge } from "../../apps/desktop/vue/backend/desktop";
import type { ClientFrame } from "@auriga/contract-client";
import { tick } from "../support/session-bridge";

function fixture() {
  const listeners = new Map<string, (data: unknown) => void>();
  const boot = { nodeId: "L", connected: true, protocolVersion: 1, productVersion: "1",
    grantedScope: "local_owner" as const, acceptedFeatures: [] };
  const frames: ClientFrame[] = [];
  let guard: (summary: unknown) => void = () => {};
  let release!: () => void;
  const registration = new Promise<void>(resolve => { release = resolve; });
  const stop = vi.fn();
  const close = vi.fn(async () => {});
  const reconnect = vi.fn<NonNullable<DirectoryBridge["lifecycle"]>["reconnect"]>(async () => boot);
  const bridge: DirectoryBridge = {
    async bootstrap() { return boot; },
    async remotes() { return [{ ...boot, nodeId: "R", label: "R", grantedScope: "remote_notifier",
      connectionGeneration: 1, status: "connected" }]; },
    async on(name, receive) {
      listeners.set(name, receive as (payload: unknown) => void);
      return () => { listeners.delete(name); };
    },
    async send(id, frame) {
      if (id) throw new Error("远程越权");
      frames.push(frame);
      if (frame.type === "command" && frame.command.action === "session_list")
        listeners.get("auriga://server-frame")?.({ type: "command_result", requestId: frame.requestId,
          outcome: { status: "ok", response: { action: "session_list", data: { sessions: [] } } } });
    },
    lifecycle: {
      async onGuard(fn) { guard = fn; await registration; return stop; },
      close, reconnect,
    },
  };
  const directory = startDirectory(bridge);
  const app = windowLifecycle(bridge, directory.reconnect);
  const local = () => directory.nodes.value.find(n => n.local)!;
  function done() { app.dispose(); directory.dispose(); }
  return { directory, boot, app, release, local, done, stop, close, reconnect, frames, listeners,
    guard: () => guard({ activeRuns: 1, pendingApprovals: 2 }), lost: () => listeners.get("auriga://host-disconnected")?.({}) };
}

it.each([true, false])("VWIN-001 监听释放并忽略迟到注册 %s", async early => {
  const f = fixture();
  if (early) f.done();
  f.release();
  await tick();
  f.done();
  f.guard();
  expect(f.app.state.guard).toBe("");
  expect(f.stop).toHaveBeenCalledOnce();
  expect(f.listeners.size).toBe(0);
});

it("VWIN-001 关窗单飞与取消", async () => {
  const f = fixture();
  f.release();
  f.guard();
  f.app.cancel();
  await f.app.close();
  expect(f.close).not.toHaveBeenCalled();
  f.guard();
  const pending = f.app.close();
  f.app.close();
  await pending;
  expect(f.close).toHaveBeenCalledOnce();
  f.done();
});

it.each(["invalid", "conflict", "disconnect", "reject"])("VWIN-002 非法重连 %s", async cause => {
  const f = fixture();
  f.release();
  await tick();
  f.lost();
  f.reconnect.mockImplementationOnce(async () => {
    if (cause === "disconnect") f.lost();
    if (cause === "reject") throw new Error("private-marker");
    return { ...f.boot, nodeId: cause === "conflict" ? "R" : "L",
      grantedScope: cause === "invalid" ? "remote_client" : "local_owner" };
  });
  const first = f.app.connect();
  f.app.connect();
  await first;
  expect(f.reconnect).toHaveBeenCalledOnce();
  expect(f.local().status).toBe("disconnected");
  expect(f.app.state.connectError).not.toContain("private-marker");
  await f.app.connect();
  expect(f.local().status).toBe("ready");
  expect(f.directory.nodes.value.find(n => n.nodeId === "R")?.local).toBe(false);
  f.done();
});

it("VWIN-002 重连会话订阅被拒绝时清除旧代，重试不影响远程", async () => {
  const f = fixture();
  f.release();
  await tick();
  f.lost();
  await f.app.connect();
  const old = f.local();
  const sub = f.frames.filter(x => x.type === "subscribe" && x.target.kind === "watch" && x.target.topic === "sessions_summary").at(-1);
  if (sub?.type !== "subscribe") throw new Error("未恢复订阅");
  const emit = f.listeners.get("auriga://server-frame")!;
  emit({ type: "subscription_rejected", subscriptionId: sub.subscriptionId, category: "unauthorized", message: "private-marker" });
  expect(f.local().status).toBe("failed");
  expect(f.directory.sessions("L", old.epoch)).toBeUndefined();
  f.listeners.get("auriga://remote-node-state")?.({ nodeId: "R", label: "R", status: "disconnected",
    connectionGeneration: 2, grantedScope: null, acceptedFeatures: [] });
  await f.app.connect();
  emit({ type: "watch_update", subscriptionId: sub.subscriptionId, revision: 3,
    state: { topic: "sessions_summary", snapshot: [{ sessionId: "late" }] } });
  expect(f.reconnect).toHaveBeenCalledTimes(2);
  expect(f.local().status).toBe("ready");
  expect(f.local().sessions).toHaveLength(0);
  expect(f.directory.nodes.value.find(n => !n.local)?.status).toBe("disconnected");
  f.done();
});

it("VWIN-002 切换为管理员，仅恢复状态，旧会话与状态推送失效", async () => {
  const f = fixture();
  f.release();
  await tick();
  const old = f.frames.filter(frame => frame.type === "subscribe");
  f.lost();
  f.frames.length = 0;
  f.reconnect.mockResolvedValueOnce({ ...f.boot, nodeId: "new", grantedScope: "local_admin" });
  await f.app.connect();
  expect(f.frames).toHaveLength(1);
  expect(f.frames[0]).toMatchObject({ type: "subscribe", target: { topic: "host_status" } });
  for (const sub of old) f.listeners.get("auriga://server-frame")?.({ type: "watch_update",
    subscriptionId: sub.subscriptionId, revision: 1, state: { topic: "host_status",
      snapshot: { nodeId: "new", activeSessions: 5, trustTamperedCount: 3 } } });
  expect(f.local().host).toBeUndefined();
  expect(f.local().nodeId).toBe("new");
  expect(f.local().status).toBe("restricted");
  expect(f.directory.nodes.value.some(n => n.nodeId === "L")).toBe(false);
  f.done();
});

it.each(["leave", "disconnect", "reconnect_new_epoch", "revoked_scope", "submit"])("VWIN-003 复核目标、连接换代、权限撤权与停机单飞 %s", async cause => {
  const f = fixture();
  f.release();
  await tick();
  const actions = settingsActions(f.directory.system("L", f.local().epoch));
  actions.select("节点连接");
  actions.state.confirmation = true;
  if (cause === "leave") actions.select("通用");
  if (cause === "disconnect") f.lost();
  if (cause === "reconnect_new_epoch") {
    // 确认前发生断线并重建新代连接（epoch 换代），旧系统句柄必须拒发停机命令
    f.lost();
    await f.app.connect();
  }
  if (cause === "revoked_scope") {
    // 确认前本机权限被撤销/降为无停机权角色，旧确认零派发
    f.lost();
    f.reconnect.mockResolvedValueOnce({ ...f.boot, grantedScope: "remote_notifier" as never });
    await f.app.connect();
  }
  const pending = actions.shutdown();
  actions.shutdown();
  const requests = f.frames.filter(frame => frame.type === "command" && frame.command.action === "host_shutdown");
  expect(requests).toHaveLength(cause === "submit" ? 1 : 0);
  const request = requests[0];
  if (request?.type === "command") {
    f.listeners.get("auriga://server-frame")?.({ type: "command_result", requestId: request.requestId,
      outcome: { status: "ok", response: { action: "host_shutdown", data: { accepted: true } } } });
    await pending;
    expect(f.local().status).toBe("ready");
    expect(actions.stopping()).toBe(true);
  }
  expect(f.close).not.toHaveBeenCalled();
  f.done();
});
