import { afterEach, expect, it, vi } from "vitest";
import { MultiNodeSessionManager, PROTOCOL_VERSION, type ClientFrame } from "@auriga/contract-client";
import { desktopBridge } from "../../apps/desktop/vue/backend/desktop";
import { startDirectory } from "../../apps/desktop/vue/app/runtime/directory";

type Packet = { nodeId?: string; connectionGeneration?: number; frame: ClientFrame };
const tauri = vi.hoisted(() => ({
  invoke: vi.fn<(name: string, packet?: Packet) => Promise<unknown>>(),
  handlers: new Map<string, (event: { payload: unknown }) => void>(),
}));
vi.mock("@tauri-apps/api/core", () => ({ isTauri: () => true, invoke: tauri.invoke }));
vi.mock("@tauri-apps/api/event", () => ({
  async listen(name: string, receive: (event: { payload: unknown }) => void) {
    tauri.handlers.set(name, receive);
    return () => { tauri.handlers.delete(name); };
  },
}));

const tick = () => new Promise(resolve => setTimeout(resolve, 0));
const remote = (nodeId: string, connectionGeneration: number) => ({
  nodeId, label: nodeId, connectionGeneration, acceptedFeatures: [], status: "connected", grantedScope: "remote_client",
});
function fire(name: string, payload: unknown) {
  tauri.handlers.get("auriga://" + name)!({ payload });
}
const state = (value: unknown) => fire("remote-node-state", value);
const deliver = (payload: unknown) => fire("remote-server-frame", payload);

afterEach(() => {
  vi.restoreAllMocks();
  tauri.invoke.mockReset();
  tauri.handlers.clear();
});

it("IVS-010/VPRD-003 重挂后旧启动结果不能写平台或注册窗口观察", async () => {
  const platform = vi.fn();
  const bridge = desktopBridge(platform);
  let release!: () => void;
  const pending = new Promise<void>(resolve => { release = resolve; });
  let boot = 0;
  tauri.invoke.mockImplementation(async name => {
    if (name === "desktop_remote_nodes_list") return [];
    if (name !== "desktop_bootstrap_state") throw new Error("意外调用");
    const first = ++boot === 1;
    if (first) await pending;
    return { platform: first ? "tauri-windows" : "tauri-linux", nodeId: "L", connected: false,
      grantedScope: "local_owner", acceptedFeatures: [] };
  });
  const old = startDirectory(bridge);
  await tick();
  expect(boot).toBe(1);
  old.dispose();
  expect(tauri.handlers.size).toBe(0);
  const next = startDirectory(bridge);
  await tick();
  expect(platform).toHaveBeenCalledExactlyOnceWith("tauri-linux");
  release();
  await tick();
  expect(platform).toHaveBeenCalledExactlyOnceWith("tauri-linux");
  expect(tauri.invoke.mock.calls.map(([name]) => name)).toEqual([
    "desktop_bootstrap_state", "desktop_bootstrap_state", "desktop_remote_nodes_list",
  ]);
  expect(tauri.handlers.size).toBe(4);
  next.dispose();
  expect(tauri.handlers.size).toBe(0);
});

async function setup() {
  const packets: Packet[] = [];
  const bridge = desktopBridge(vi.fn());
  tauri.invoke.mockImplementation(async (name, packet) => {
    if (name === "desktop_bootstrap_state") return { protocolVersion: 1, productVersion: "test", connected: true,
      nodeId: "L", grantedScope: "local_owner", acceptedFeatures: [] };
    if (name === "desktop_remote_nodes_list") return [remote("A", 1), remote("B", 7)];
    if (!packet) throw new Error("缺少帧");
    packets.push(packet);
  });
  const app = startDirectory(bridge);
  await tick();
  const node = (id: string) => app.nodes.value.find(item => item.nodeId === id)!;
  const api = () => app.sessions("A", node("A").epoch)!;
  const frame = <T extends ClientFrame["type"]>(type: T, id = "A") => packets
    .filter(p => (p.nodeId ?? "L") === id).map(p => p.frame)
    .findLast((item): item is Extract<ClientFrame, { type: T }> => item.type === type)!;
  return { app, packets, node, api, frame };
}

it("DESK-006 复用桌面宿主已完成的握手，区分本机和远程身份", async () => {
  const connect = vi.spyOn(MultiNodeSessionManager.prototype, "connectNode");
  const f = await setup();
  try {
    expect(connect).toHaveBeenCalledTimes(3);
    for (const nodeId of ["L", "A", "B"]) {
      const local = nodeId === "L";
      const config = connect.mock.calls.find(([row]) => row.nodeId === nodeId)?.[0];
      expect(config?.kind).toBe(local ? "local" : "remote");
      expect(config?.hello).toEqual({
        protocolVersion: PROTOCOL_VERSION, productVersion: local ? "test" : "",
        clientKind: local ? "local_workbench" : "remote_session_client", features: ["sessions_summary"],
      });
      expect(f.frame("subscribe", nodeId)).toBeDefined();
    }
    expect(f.packets.some(({ frame }) => frame.type === "hello")).toBe(false);
  } finally {
    f.app.dispose();
  }
});

it("IVW-004 上行缺节点、连接代次或帧不进入原生桥，保留本机原形", async () => {
  const bridge = desktopBridge(vi.fn());
  const frame = { type: "unsubscribe", subscriptionId: "x" } satisfies ClientFrame;
  tauri.invoke.mockResolvedValue(undefined);
  for (const args of [[undefined, frame, 1], ["", frame, 1], ["A", frame], ["A", frame, 0],
    ["A", frame, -1], ["A", frame, 1.5], ["A", frame, 2 ** 53], ["A", undefined, 1]]) {
    await expect(Reflect.apply(bridge.send, bridge, args)).rejects.toThrow();
  }
  expect(tauri.invoke).not.toHaveBeenCalled();
  await bridge.send(null, frame);
  await bridge.send("A", frame, 1);
  expect(tauri.invoke.mock.calls).toEqual([
    ["desktop_send_frame", { frame }],
    ["desktop_remote_send_frame", { nodeId: "A", connectionGeneration: 1, frame }],
  ]);
});

it("IVW-001/004 写入和退订停在旧通道，换连后不重发、不套用新代次", async () => {
  const f = await setup();
  const old = f.api();
  const subscription = old.follow("s", { onDelta: vi.fn(), onReset: vi.fn(), onRecovered: vi.fn() });
  const stream = f.frame("subscribe");
  let release!: () => void;
  const hold = new Promise<void>(resolve => { release = resolve; });
  const sent: Packet[] = [];
  tauri.invoke.mockImplementation(async (_, packet) => {
    await hold;
    if (packet) sent.push(packet);
  });
  const pending = old.submit("s", { text: "sample", attachmentBlobIds: [] });
  subscription.stop();
  state(remote("A", 2));
  await tick();
  expect(old.valid()).toBe(false);
  expect(await pending).toMatchObject({ result: "unknown" });
  release();
  await tick();
  const writes = sent.filter(p => p.frame.type === "command" && p.frame.command.action === "session_prompt");
  expect(writes).toHaveLength(1);
  expect(writes[0]).toMatchObject({ nodeId: "A", connectionGeneration: 1 });
  expect(sent.filter(p => p.frame.type === "unsubscribe")).toEqual([{
    nodeId: "A", connectionGeneration: 1, frame: { type: "unsubscribe", subscriptionId: stream.subscriptionId },
  }]);
  expect(sent.filter(p => p.connectionGeneration === 2).map(p => p.frame.type)).toEqual(["subscribe", "command"]);
  f.app.dispose();
});

it("VPRD-003/VNOD-003 同号旧代、错节点和缺字段不能推进查询、摘要或流", async () => {
  // 强制每个连接拿到同一前缀，单靠随机请求号或订阅号无法使这个反例通过。
  vi.spyOn(crypto, "randomUUID").mockReturnValue("11111111-1111-4111-8111-111111111111");
  const f = await setup();
  const initial = f.packets.length;
  state(remote("A", 2));
  await tick();
  const { requestId } = f.frame("command");
  const watch = f.frame("subscribe").subscriptionId;
  const onDelta = vi.fn();
  const onClose = vi.fn();
  const subscription = f.api().follow("s", { onDelta, onClose, onReset: vi.fn(), onRecovered: vi.fn() });
  const stream = f.frame("subscribe").subscriptionId;
  const current = { nodeId: "A", connectionGeneration: 2 };
  const rows = (title: string) => [{ sessionId: "s", title, generation: "g" }];
  const list = (title: string) => ({ type: "command_result", requestId,
    outcome: { status: "ok", response: { action: "session_list", data: { sessions: rows(title) } } } });
  const push = (title: string) => ({ type: "watch_update", subscriptionId: watch, revision: 1,
    state: { topic: "sessions_summary", snapshot: rows(title) } });
  const delta = { type: "stream_delta", subscriptionId: stream, frame: { streamId: "s",
    mergeMode: "replace", stamp: { generation: "g", anchorSeq: 1, eventSeq: 1 },
    delta: { itemKey: "m", kind: "assistant_message", turnIndex: 0, textDelta: "sample", isComplete: true } } };
  for (const identity of [{ nodeId: "A", connectionGeneration: 1 }, { nodeId: "B", connectionGeneration: 2 },
    { nodeId: "L", connectionGeneration: 2 }, { nodeId: "A" }, { connectionGeneration: 2 }]) {
    for (const frame of [list("old"), push("old"), delta, { type: "goodbye", reason: "device_revoked" },
      { type: "subscription_closed", subscriptionId: stream, reason: "unsubscribed" },
      { type: "subscription_closed", subscriptionId: watch, reason: "unsubscribed" }]) deliver({ ...identity, frame });
  }
  state({ ...remote("A", 1), status: "disconnected" });
  await tick();
  expect(f.node("A")).toMatchObject({ status: "loading", sessions: [] });
  expect(onDelta).not.toHaveBeenCalled();
  expect(onClose).not.toHaveBeenCalled();
  for (const invalid of [null, current, { ...current, frame: null }]) expect(() => deliver(invalid)).not.toThrow();
  expect(f.frame("command", "L").requestId).toBe(requestId);
  expect(f.frame("command", "B").requestId).toBe(requestId);
  expect(f.frame("subscribe", "B").subscriptionId).toBe(watch);
  fire("server-frame", list("local"));
  deliver({ nodeId: "B", connectionGeneration: 7, frame: list("other") });
  deliver({ ...current, frame: list("current") });
  await tick();
  expect(f.node("A").sessions[0]?.title).toBe("current");
  deliver({ ...current, frame: push("active") });
  deliver({ ...current, frame: delta });
  expect(f.node("A").sessions[0]?.title).toBe("active");
  expect(onDelta).toHaveBeenCalledExactlyOnceWith(delta.frame);
  subscription.stop();
  expect(f.frame("unsubscribe").subscriptionId).toBe(stream);
  for (const [index, packet] of f.packets.entries()) {
    if (!packet.nodeId) expect(Object.keys(packet)).toEqual(["frame"]);
    else expect(packet.connectionGeneration).toBe(packet.nodeId === "B" ? 7 : index < initial ? 1 : 2);
  }
  state({ ...remote("A", 2), status: "disconnected" });
  expect(f.node("A")).toMatchObject({ status: "disconnected", sessions: [] });
  expect(f.node("L").sessions[0]?.title).toBe("local");
  expect(f.node("B").sessions[0]?.title).toBe("other");
  f.app.dispose();
  expect(tauri.handlers.size).toBe(0);
});

it("VNOD-003 旧状态即使带登记时间也不能清除新代次，终止后按宿主分类且不复活", async () => {
  const f = await setup();
  const current = remote("A", 2);
  state(current);
  await tick();
  const active = f.api();
  state({ ...remote("A", 1), addedAtMs: 12, status: "disconnected" });
  expect(active.valid()).toBe(true);
  deliver({ nodeId: "A", connectionGeneration: 2, frame: { type: "goodbye", reason: "device_revoked" } });
  expect(active.valid()).toBe(false);
  expect(f.node("A").status).toBe("disconnected");
  state({ ...current, status: "disconnected", grantedScope: null, disconnectCategory: "auth_rejected" });
  state(current);
  expect(f.node("A").remote?.reason).toContain("授权被撤销");
  expect(f.node("A").sessions).toEqual([]);
  f.app.dispose();
});

it("VNOD-003 代次缺失或异常的远端状态不能装配连接、清除或替换当前授权", async () => {
  const f = await setup();
  const prior = f.node("A");
  for (const value of [undefined, null, "1", 0, -1, 2.5, 2 ** 53]) {
    state({ ...remote("A", 1), connectionGeneration: value, status: "disconnected" });
    state({ ...remote("X", 1), connectionGeneration: value });
  }
  await tick();
  expect(f.node("A")).toBe(prior);
  expect(f.node("X")).toBeUndefined();
  expect(f.packets.some(p => p.nodeId === "X")).toBe(false);
  f.app.dispose();
});

it("WKBN-048 驱动名称按节点、连接代次与请求先后隔离，排除 availableCatalog 且不清空会话", async () => {
  const f = await setup();
  const replyList = (nodeId: string, requestId: string, harnesses: object[], availableCatalog?: object[], gen = 1) => {
    const frame = {
      type: "command_result",
      requestId,
      outcome: {
        status: "ok",
        response: { action: "harness_config_list", data: { harnesses, ...(availableCatalog ? { availableCatalog } : {}) } },
      },
    };
    if (nodeId === "L") fire("server-frame", frame);
    else deliver({ nodeId, connectionGeneration: gen, frame });
  };
  const replySessions = (nodeId: string, title: string, gen = 1) => {
    const req = f.packets.findLast(p => (p.nodeId ?? "L") === nodeId && p.frame.type === "command" && p.frame.command.action === "session_list")!.frame;
    if (req.type !== "command") throw new Error("no session_list");
    const frame = {
      type: "command_result",
      requestId: req.requestId,
      outcome: { status: "ok", response: { action: "session_list", data: { sessions: [{ sessionId: "s1", title, harnessId: "codex", generation: "g" }] } } },
    };
    if (nodeId === "L") fire("server-frame", frame);
    else deliver({ nodeId, connectionGeneration: gen, frame });
  };
  replySessions("L", "本机会话");
  replySessions("A", "远端会话 A");
  await tick();
  // 启动与列表阶段零额外 harness_config_list 查询，初始无 driverNames
  expect(f.packets.filter(p => p.frame.type === "command" && p.frame.command.action === "harness_config_list")).toEqual([]);
  expect(f.node("L").driverNames).toBeUndefined();
  expect(f.node("A").driverNames).toBeUndefined();

  // 1) 本机按需查询仅更新本机，不消费 availableCatalog，绝不污染远端同名 ID，且保留已有会话
  const localApi = f.app.sessions("L", f.node("L").epoch)!;
  const localSys = f.app.system("L", f.node("L").epoch)!;
  const localReq1 = localApi.drivers();
  const localCmd1 = f.frame("command", "L");
  replyList("L", localCmd1.requestId, [
    { harnessId: "codex", enabled: true, displayName: "本机 Codex", capabilities: {} },
    { harnessId: "off-drv", enabled: false, displayName: "已停用驱动", capabilities: {} },
    { harnessId: "blank", enabled: true, displayName: "   ", capabilities: {} },
  ], [
    { harnessId: "agy", displayName: "未装 Antigravity", integrated: false, installed: false },
  ]);
  const enabledLocal = await localReq1;
  // 保持启用筛选不变
  expect(enabledLocal.map(d => [d.id, d.name])).toEqual([["codex", "本机 Codex"], ["blank", "blank"]]);
  expect(f.node("L").driverNames).toEqual({ codex: "本机 Codex", "off-drv": "已停用驱动" });
  expect(Object.hasOwn(f.node("L").driverNames!, "agy")).toBe(false);
  expect(Object.hasOwn(f.node("L").driverNames!, "blank")).toBe(false);
  expect(f.node("L").sessions.map(s => s.title)).toEqual(["本机会话"]);
  // 远端 A 仍未查询，不得沿用本机设置
  expect(f.node("A").driverNames).toBeUndefined();

  // 2) 同节点同代次跨入口（sessionApi.drivers 与 systemApi.drivers.list）异步乱序：新回包先到后旧回包丢弃
  const slowRead = localApi.drivers();
  const slowCmd = f.frame("command", "L");
  const fastRead = localSys.drivers.list();
  const fastCmd = f.frame("command", "L");
  replyList("L", fastCmd.requestId, [
    { harnessId: "codex", enabled: true, displayName: "本机新名", capabilities: { driverTrack: "native" } },
  ]);
  await fastRead;
  expect(f.node("L").driverNames).toEqual({ codex: "本机新名" });
  replyList("L", slowCmd.requestId, [
    { harnessId: "codex", enabled: true, displayName: "过期旧名", capabilities: {} },
    { harnessId: "ghost", enabled: true, displayName: "已卸载幽灵", capabilities: {} },
  ]);
  await slowRead;
  expect(f.node("L").driverNames).toEqual({ codex: "本机新名" });

  // 3) 重复 harnessId 的损坏响应被拒收，不覆盖可信名称
  const corrupt = localApi.drivers();
  const corruptCmd = f.frame("command", "L");
  replyList("L", corruptCmd.requestId, [
    { harnessId: "codex", enabled: true, displayName: "重复 1", capabilities: {} },
    { harnessId: "codex", enabled: true, displayName: "重复 2", capabilities: {} },
  ]);
  await corrupt;
  expect(f.node("L").driverNames).toEqual({ codex: "本机新名" });

  // 4) 远端 A 独立解析同 ID 名称；sessions_summary 推送替换整节点后仍保留 driverNames
  const remoteApi1 = f.api();
  const remoteReq = remoteApi1.drivers();
  const remoteCmd = f.frame("command", "A");
  replyList("A", remoteCmd.requestId, [
    { harnessId: "codex", enabled: true, displayName: "远端 Codex", capabilities: {} },
  ], undefined, 1);
  await remoteReq;
  expect(f.node("A").driverNames).toEqual({ codex: "远端 Codex" });
  expect(f.node("L").driverNames).toEqual({ codex: "本机新名" });
  const watchA = f.packets.find(p => p.nodeId === "A" && p.frame.type === "subscribe")!.frame;
  if (watchA.type !== "subscribe") throw new Error("no watch");
  deliver({
    nodeId: "A",
    connectionGeneration: 1,
    frame: {
      type: "watch_update",
      subscriptionId: watchA.subscriptionId,
      revision: 1,
      state: { topic: "sessions_summary", snapshot: [{ sessionId: "s2", title: "刷新后会话", harnessId: "codex", generation: "g2" }] },
    },
  });
  expect(f.node("A").sessions.map(s => s.title)).toEqual(["刷新后会话"]);
  expect(f.node("A").driverNames).toEqual({ codex: "远端 Codex" });

  // 5) 远端换代（connectionGeneration 1 -> 2）立即清空旧名称；旧代迟到回包不得污染新代次
  const stalePending = remoteApi1.drivers().catch(() => undefined);
  const staleCmd = f.frame("command", "A");
  state(remote("A", 2));
  await tick();
  expect(f.node("A").driverNames).toBeUndefined();
  replyList("A", staleCmd.requestId, [
    { harnessId: "codex", enabled: true, displayName: "旧代幽灵名", capabilities: {} },
  ], undefined, 1);
  await stalePending;
  expect(f.node("A").driverNames).toBeUndefined();

  f.app.dispose();
});
