import { afterEach, expect, it, vi } from "vitest";
import { startDirectory } from "../../apps/desktop/vue/app/runtime/directory";
import { nodeActions } from "../../apps/desktop/vue/actions/nodes";
import type { DirectoryBridge, RemoteState } from "../../apps/desktop/vue/backend/desktop";

const key = "a".repeat(64);
function code(patch = {}) {
  return "auriga-pair:v1:" + btoa(JSON.stringify({ nodeId: "R", v: 1, url: "https://host:443",
    spkiSha256: key, expiresAtMs: Date.now() + 30000, pairingToken: "private-marker", ...patch }))
    .replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "");
}
function saved(generation = 1, addedAtMs = 200): RemoteState {
  return { nodeId: "R", status: "connected", connectionGeneration: generation, addedAtMs,
    grantedScope: "remote_notifier", acceptedFeatures: [], spkiSha256: key, label: "test" };
}
async function fixture(initial: RemoteState[] = []) {
  const handlers = new Map<string, (data: unknown) => void>();
  const ticket = { pairingSessionId: "S", requestId: "Q", nodeId: "R", status: "pending", expiresAtMs: Date.now() + 120000 };
  const submit = vi.fn<(code: string, name: string | null) => Promise<typeof ticket>>(async () => ticket);
  const poll = vi.fn<(id: string) => Promise<typeof ticket & { node?: RemoteState }>>(async () => ticket);
  const probe = vi.fn(async () => {});
  const connect = vi.fn(async () => saved(9));
  const remove = vi.fn(async () => {});
  const bridge: DirectoryBridge = {
    async on(name, receive) { handlers.set(name, receive as (d: unknown) => void); return () => { handlers.delete(name); }; },
    async bootstrap() { return { nodeId: "L", protocolVersion: 1, productVersion: "1", grantedScope: "local_admin",
      acceptedFeatures: [], connected: true }; },
    async send() {}, async remotes() { return initial; },
    connections: { submit, poll, remove, probe, async disconnect() {}, connect },
  };
  const directory = startDirectory(bridge);
  await new Promise(resolve => setTimeout(resolve, 0));
  const actions = nodeActions(directory.nodeApi);
  function done() { actions.dispose(); directory.dispose(); }
  const remote = () => directory.nodes.value.find(n => n.nodeId === "R");
  const event = (data: RemoteState) => handlers.get("auriga://remote-node-state")?.(data);
  return { directory, connect, actions, state: actions.state, event, remote, done, ticket, submit, poll, probe, remove };
}
afterEach(() => { vi.useRealTimers(); });

it.each([{ v: 2 }, { nodeId: "L" }, { nodeId: "" }, { pairingToken: "" }, { spkiSha256: "a" },
  { url: "http://host:1" }, { url: "https://host" }, { url: "https://user@host:123" }, { url: "https://host:1?q" },
  { url: "wss://host:0" }, { expiresAtMs: 1 }, { nodeId: "private-marker" }, { pairingToken: " private-marker ", nodeId: "private-marker" },
  { pairingToken: "ab", nodeId: "ab" }])("VNOD-001 无效码 %#", async patch => {
  const f = await fixture();
  f.actions.paste(code(patch));
  expect(f.state.preview).toBeNull();
  expect(f.state.notice).toBeTruthy();
  await f.actions.pair("");
  expect(f.submit).not.toHaveBeenCalled();
  f.done();
});

it("VNOD-001 不提交包含令牌的备注", async () => {
  const f = await fixture();
  f.actions.paste(code());
  await f.actions.pair("note-private-marker");
  expect(f.submit).not.toHaveBeenCalled();
  expect(JSON.stringify(f.state)).not.toContain("private-marker");
  f.done();
});

it("VNOD-001 过期再提交", async () => {
  const f = await fixture();
  vi.useFakeTimers();
  f.actions.paste(code());
  expect(JSON.stringify(f.state)).not.toContain("private-marker");
  await vi.advanceTimersByTimeAsync(31000);
  await f.actions.pair("");
  expect(f.state.notice).toContain("过期");
  expect(f.submit).not.toHaveBeenCalled();
  f.done();
});

it.each(["requestId", "nodeId", "pairingSessionId", "fingerprint", "expired", "rejected", "lost"])(
  "VNOD-002 回执 %s", async cause => {
    const f = await fixture();
    if (cause === "lost") f.submit.mockRejectedValueOnce(new Error("private-marker"));
    const status = cause === "expired" || cause === "rejected" ? cause : "approved";
    f.poll.mockResolvedValueOnce({ ...f.ticket, status, [cause]: "wrong",
      node: cause === "fingerprint" ? { ...saved(), spkiSha256: "b".repeat(64) } : saved() });
    f.actions.paste(code());
    await f.actions.pair("");
    expect(f.remote()).toBeUndefined();
    expect(f.state.notice).toContain(cause === "lost" ? "未知" :
      cause === "expired" ? "过期" : cause === "rejected" ? "拒绝" : "不匹配");
    expect(JSON.stringify(f.state)).not.toContain("private-marker");
    expect(f.submit).toHaveBeenCalledTimes(1);
    f.done();
  });

it.each([0, -1, 1.5, 2 ** 53])("VNOD-002 批准快照代次 %s 无效时不得报告成功", async generation => {
  const f = await fixture();
  f.poll.mockResolvedValueOnce({ ...f.ticket, status: "approved", node: saved(generation) });
  f.actions.paste(code());
  await f.actions.pair("");
  expect(f.remote()).toBeUndefined();
  expect(f.state.progress).toBe("");
  expect(f.state.notice).toContain("不匹配");
  expect(f.submit).toHaveBeenCalledOnce();
  f.done();
});

it.each(["timeout", "dispose"])("VNOD-002 挂起轮询和迟到批准 %s", async cause => {
  const f = await fixture();
  vi.useFakeTimers();
  let resolve!: (data: typeof f.ticket & { node: RemoteState }) => void;
  f.poll.mockImplementationOnce(() => new Promise(r => { resolve = r; }));
  f.actions.paste(code());
  const result = f.actions.pair("");
  await f.actions.pair("");
  await vi.advanceTimersByTimeAsync(1200);
  expect(f.submit).toHaveBeenCalledTimes(1);
  expect(f.submit.mock.calls[0]?.[1]).toBeNull();
  expect(f.poll).toHaveBeenCalledTimes(1);
  f.event(saved());
  expect(f.remote()).toBeUndefined();
  if (cause === "dispose") f.done();
  else await vi.advanceTimersByTimeAsync(90000);
  await result;
  resolve({ ...f.ticket, status: "approved", node: saved() });
  await vi.advanceTimersByTimeAsync(500);
  f.event(saved());
  expect(f.remote()).toBeUndefined();
  expect(vi.getTimerCount()).toBe(0);
  f.done();
});

it("VNOD-003 旧确认失效、移除、重新配对后忽略原记录的高代次事件", async () => {
  const f = await fixture([saved(7, 100)]);
  f.actions.ask(f.remote()!);
  f.event({ ...saved(8, 100), status: "disconnected", disconnectCategory: "network_unreachable" });
  expect(f.remote()?.remote?.reason).toContain("网络不可达");
  await f.actions.remove();
  expect(f.remove).not.toHaveBeenCalled();
  f.actions.ask(f.remote()!);
  await f.actions.remove();
  f.event(saved(9, 100));
  expect(f.remote()).toBeUndefined();
  f.actions.paste(code());
  f.poll.mockResolvedValueOnce({ ...f.ticket, status: "approved", node: saved() });
  await f.actions.pair("label");
  f.event(saved(10, 100));
  expect(f.remote()?.remote?.generation).toBe(1);
  expect(f.remote()?.status).toBe("restricted");
  f.done();
});

it.each([true, false])("VNOD-003 在线节点重配期间先回收旧授权，失败后可显式重连 %s", async fails => {
  const online = { ...saved(7, 100), grantedScope: "remote_client" };
  const f = await fixture([online]);
  const old = f.remote()!;
  expect(f.directory.sessions("R", old.epoch)).toBeDefined();
  f.actions.paste(code());
  let isolated = false;
  f.poll.mockImplementationOnce(async () => {
    f.event({ ...saved(8), status: "connecting" });
    f.event(online);
    isolated = !f.directory.sessions("R", old.epoch) && !f.remote()?.settings;
    if (fails) throw new Error("private-marker");
    return { ...f.ticket, status: "approved", node: saved(8) };
  });
  await f.actions.pair("");
  expect(isolated).toBe(true);
  if (fails) {
    f.event({ ...saved(8), grantedScope: "remote_client" });
    expect(f.remote()?.status).toBe("disconnected");
    await f.actions.connect(f.remote()!);
  }
  expect(f.remote()?.status).toBe("restricted");
  expect(f.remote()?.remote?.generation).toBe(fails ? 9 : 8);
  f.done();
});

it.each([9, 10])("VNOD-003 隔离重连不能越过已断开的第 %s 代", async generation => {
  const f = await fixture([saved(7, 100)]);
  f.poll.mockImplementationOnce(async () => {
    f.event({ ...saved(8), status: "connecting" });
    throw new Error("private-marker");
  });
  f.actions.paste(code());
  await f.actions.pair("");
  f.connect.mockImplementationOnce(async () => {
    f.event(saved(9));
    f.event({ ...saved(generation), status: "disconnected" });
    f.event(saved(9));
    return saved(9);
  });
  await f.actions.connect(f.remote()!);
  expect(f.connect).toHaveBeenCalledOnce();
  expect(f.remote()?.status).toBe("disconnected");
  expect(f.remote()?.settings).toBeUndefined();
  f.done();
});

it("VNOD-003 探活节流和释放", async () => {
  const f = await fixture([saved()]);
  vi.useFakeTimers();
  f.actions.probe();
  f.actions.probe();
  await vi.advanceTimersByTimeAsync(1001);
  f.actions.probe();
  f.done();
  await vi.advanceTimersByTimeAsync(1001);
  f.actions.probe();
  expect(f.probe).toHaveBeenCalledTimes(2);
});
