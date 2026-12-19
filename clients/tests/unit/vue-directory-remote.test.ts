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
