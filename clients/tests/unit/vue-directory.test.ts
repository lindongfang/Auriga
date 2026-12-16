import { expect, it, vi } from "vitest";
import type { ClientFrame } from "@auriga/contract-client";
import { startDirectory } from "../../apps/desktop/vue/app/runtime/directory";
import type { DirectoryBridge } from "../../apps/desktop/vue/backend/desktop";

const tick = () => new Promise(resolve => setTimeout(resolve, 0));
const remote = (nodeId: string, connectionGeneration = 1, grantedScope: string | null = "remote_client") =>
  ({ nodeId, connectionGeneration, label: nodeId, grantedScope, status: "connected" as const, acceptedFeatures: [] });
const rows = (title: string) => title ? [{ sessionId: "same", title }, { sessionId: "gone", archived: true }] : [];

function fixture(delay = "", scope = "local_owner", fail = "", rejectCleanup = false) {
  const handlers = new Map<string, (data: unknown) => void>();
  const stops: string[] = [];
  const sent: { id: string; frame: ClientFrame; connectionGeneration: number | undefined }[] = [];
  const calls: string[] = [];
  let go!: () => void;
  const gate = new Promise<void>(resolve => { go = resolve; });
  async function step(name: string) {
    calls.push(name);
    if (name === delay) await gate;
    if (name === fail) throw new Error("private-marker");
  }
  const bridge: DirectoryBridge = {
    async on(name, receive) {
      handlers.set(name.slice(9), receive as (data: unknown) => void);
      await step(name.slice(9));
      return () => {
        stops.push(name);
        if (rejectCleanup) {
          if (name.endsWith("server-frame")) throw new Error("private-marker");
          return Promise.reject(new Error("private-marker"));
        }
      };
    },
    async bootstrap() {
      await step("boot");
      return { nodeId: scope === "missing" ? "" : "local", connected: scope !== "offline" && scope !== "missing",
        grantedScope: scope as "local_owner",
        productVersion: "test", protocolVersion: 1, acceptedFeatures: [] };
    },
    async remotes() {
      await step("list");
      return [remote("A"), remote("B"), ...(scope === "missing" ? [] : [remote("local")]),
        { ...remote("C"), status: "connecting" }];
    },
    async send(id, frame, connectionGeneration?: number) {
      sent.push({ id: id ?? "local", frame, connectionGeneration });
      if (frame.type === "subscribe" && !id) await step("watch");
    },
  };
  const app = startDirectory(bridge);
  const fire = (name: string, data?: unknown) => handlers.get(name)?.(data);
  const state = (s: object) => fire("remote-node-state", s);
  const node = (id = "local") => app.nodes.value.find(n => n.nodeId === id);
  const frames = (id: string) => sent.filter(item => item.id === id).map(item => item.frame);
  function reply(id: string, title: string, watch = false, index = 0, target = id, error = false, revision = 2) {
    const request = frames(id).filter(f => f.type === (watch ? "subscribe" : "command"))[index]!;
    const frame = request.type === "subscribe"
      ? { type: "watch_update", subscriptionId: request.subscriptionId, revision,
        state: { topic: "sessions_summary", snapshot: rows(title) } }
      : { type: "command_result", requestId: "requestId" in request && request.requestId,
        outcome: error ? { status: "err", category: "internal_unavailable", message: "private-marker" }
          : { status: "ok", response: { action: "session_list", data: { sessions: rows(title) } } } };
    if (target === "local") fire("server-frame", frame);
    else fire("remote-server-frame", { nodeId: target,
      connectionGeneration: sent.find(entry => entry.frame === request)?.connectionGeneration, frame });
  }
  function dispose() {
    app.dispose();
    app.dispose();
    for (const { frame } of sent) {
      expect(["subscribe", "command", "unsubscribe"]).toContain(frame.type);
      if (frame.type === "command") expect(frame.command).toEqual({ action: "session_list", payload: { includeArchived: false } });
      if (frame.type === "subscribe") expect(frame.target).toEqual({ kind: "watch", topic: "sessions_summary" });
    }
  }
  function checkStops() {
    const expected = events.filter(name => name !== fail).map(name => "auriga://" + name);
    expect([...stops].sort()).toEqual(expected.sort());
  }
  return { ...app, bridge, dispose, fire, state, node, reply, frames, calls, stops, checkStops, sent, go };
}

const events = ["server-frame", "host-disconnected", "remote-server-frame", "remote-node-state"];

it.each(["local_owner", "local_admin", "offline", "failed", "missing"])(
  "IVW-001 摘要与授权逆序到达，本机 %s 后按真实目录顺序选取", async mode => {
    const f = fixture("list", mode === "failed" ? "local_owner" : mode);
    await tick();
    f.state(remote("B", 2));
    f.state(remote("A", 2));
    await tick();
    f.reply("B", "B", true);
    expect(f.selected.value).toBeNull();
    f.go();
    await tick();
    expect(f.nodes.value.filter(n => !n.local).map(n => n.nodeId).slice(0, 2)).toEqual(["A", "B"]);
    expect(f.selected.value).toBeNull();
    f.reply("A", "A", true);
    if (mode === "local_owner" || mode === "failed") {
      expect(f.selected.value).toBeNull();
      f.reply("local", "owner", false, 0, "local", mode === "failed");
      await tick();
    } else expect(f.frames("local")).toEqual([]);
    expect(f.selected.value?.nodeId).toBe(mode === "local_owner" ? "local" : "A");
    if (mode === "local_admin") expect(f.node()?.settings).toBe("local");
    expect(f.node("A")?.sessions[0]?.title).toBe("A");
    f.dispose();
  });

it("IVW-001 同步中手选 B 后，本机和 A 的迟到响应、断线与撤权均不抢占", async () => {
  const f = fixture("list");
  await tick();
  f.state(remote("B", 2));
  await tick();
  f.reply("B", "B", true);
  const original = f.node("B")!;
  expect(f.select(original)).toBe(original);
  f.go();
  await tick();
  f.reply("A", "A");
  f.reply("local", "L");
  await tick();
  expect(f.selected.value).toBe(original);
  f.state({ ...remote("B", 2), status: "disconnected" });
  expect(f.selected.value).toMatchObject({ nodeId: "B", status: "disconnected", sessions: [] });
  expect(f.select(original)).toBeUndefined();
  f.state(remote("B", 3, "remote_notifier"));
  f.reply("B", "stale");
  expect(f.selected.value).toMatchObject({ nodeId: "B", status: "restricted", settings: "basic", sessions: [] });
  f.state(remote("B", 4));
  await tick();
  f.reply("B", "fresh", true, 1);
  expect(f.selected.value?.sessions[0]?.title).toBe("fresh");
  expect(f.select(original)).toBeUndefined();
  f.state({ ...remote("B", 5), addedAtMs: 10 });
  await tick();
  f.reply("B", "other registration", true, 2);
  expect(f.selected.value).toMatchObject({ nodeId: "B", status: "disconnected", sessions: [] });
  expect(f.select(f.node("B")!)?.sessions[0]?.title).toBe("other registration");
  f.dispose();
});

it("IVW-001 自动已选 B 的断线不触发再次选择或已恢复的本机抢占", async () => {
  const f = fixture();
  await tick();
  f.state(remote("A", 2, "remote_notifier"));
  f.reply("B", "B", true);
  f.fire("host-disconnected");
  expect(f.selected.value?.nodeId).toBe("B");
  f.state({ ...remote("B", 1), status: "disconnected" });
  f.state(remote("A", 3));
  await tick();
  f.reply("A", "A", true, 1);
  expect(f.selected.value).toMatchObject({ nodeId: "B", status: "disconnected", sessions: [] });
  expect(f.select(f.node("A")!)?.nodeId).toBe("A");
  f.dispose();
});

it("IVW-001 启动结束时全部不可用，保留管理且不把后续探活当作初选", async () => {
  const f = fixture("", "local_admin");
  await tick();
  f.state(remote("A", 2, "remote_notifier"));
  f.state({ ...remote("B", 1), status: "disconnected" });
  f.state({ ...remote("C", 1), status: "disconnected" });
  expect(f.selected.value).toBeNull();
  expect(f.node()?.settings).toBe("local");
  expect(f.node("A")?.settings).toBe("basic");
  f.state(remote("B", 3));
  await tick();
  f.reply("B", "new", true, 1);
  expect(f.selected.value).toBeNull();
  expect(f.select(f.node("B")!)?.status).toBe("ready");
  f.dispose();
});

it.each(events)("VCON-002 注册屏障 %s", async name => {
  const f = fixture(name);
  await tick();
  expect(f.calls).toHaveLength(4);
  f.go();
  await tick();
  expect(f.frames("local").map(x => x.type)).toEqual(["subscribe", "command"]);
  f.reply("local", "first", true);
  f.fire("host-disconnected", "private-marker");
  f.reply("local", "late");
  await tick();
  expect(f.node()).toMatchObject({ status: "disconnected", sessions: [] });
  f.dispose();
});

it("VCON-002 断开先于启动，拒绝异常和离线", async () => {
  const f = fixture("boot");
  await tick();
  f.fire("host-disconnected");
  f.go();
  const offline = fixture("", "offline");
  const broken = fixture("", "local_owner", "boot");
  await tick();
  for (const x of [f, offline, broken]) {
    expect(x.frames("local")).toEqual([]);
    expect(x.error.value ?? x.node()?.status).toBe(x === broken ? "host" : "disconnected");
    x.dispose();
  }
});

it.each(["local_owner", "local_admin", "remote_client", "remote_notifier", "unknown", null])(
  "VCON-003 权限 %s", async scope => {
    const f = fixture("", scope ?? "unknown");
    await tick();
    f.state(remote("D", 1, scope));
    await tick();
    expect(f.frames("local")).toHaveLength(scope === "local_owner" ? 2 : 0);
    expect(f.node("D")?.status).toBe(scope === "remote_client" ? "loading" : "restricted");
    expect(f.frames("D")).toHaveLength(scope === "remote_client" ? 2 : 0);
    f.dispose();
  });

it("VCON-003/004 同键隔离，推送优先，列表失败后允许恢复", async () => {
  const f = fixture();
  await tick();
  for (const id of ["local", "A", "B"]) f.reply(id, id);
  await tick();
  const before = f.nodes.value;
  f.reply("A", "updated", true);
  expect(before.slice(0, 3).map(n => n.sessions.map(x => x.title))).toEqual([["local"], ["A"], ["B"]]);
  expect(f.node("A")?.sessions[0]?.title).toBe("updated");
  expect(f.node("B")).toBe(before[2]);
  f.dispose();
  for (const failure of [true, false]) {
    const x = fixture();
    await tick();
    x.reply("local", "", true);
    x.reply("local", "old", false, 0, "local", failure);
    x.reply("A", "new", true);
    x.reply("A", "old", false, 0, "A", failure);
    x.reply("B", "", false, 0, "B", failure);
    await tick();
    expect(x.node()).toMatchObject({ status: "ready", sessions: [] });
    expect(x.node("A")?.sessions[0]?.title).toBe("new");
    expect(x.node("B")?.status).toBe(failure ? "failed" : "ready");
    x.dispose();
  }
});

it("VCON-004 订阅失败不被空列表覆盖", async () => {
  const f = fixture("", "local_owner", "watch");
  await tick();
  f.reply("local", "");
  await tick();
  expect(f.node()?.status).toBe("failed");
  f.dispose();
  const rejected = fixture();
  await tick();
  const watch = rejected.frames("local")[0];
  if (watch?.type !== "subscribe") throw new Error("未订阅");
  rejected.fire("server-frame", { type: "subscription_rejected", subscriptionId: watch.subscriptionId,
    category: "unauthorized", message: "private-marker" });
  rejected.reply("local", "");
  rejected.reply("B", "live", true);
  await tick();
  expect(rejected.node()?.status).toBe("failed");
  expect(rejected.node("B")?.sessions[0]?.title).toBe("live");
  rejected.dispose();
});

it("VCON-005 事件胜过旧枚举，换代与错节点隔离", async () => {
  const f = fixture("list");
  await tick();
  f.state(remote("A", 2));
  f.state(remote("B"));
  f.state(remote("C"));
  await tick();
  f.reply("B", "before", true);
  f.reply("C", "preserved", true);
  expect(f.node("B")?.sessions[0]?.title).toBe("before");
  f.state({ ...remote("B"), status: "disconnected" });
  f.go();
  await tick();
  f.state(remote("A", 2));
  expect(f.node("B")).toMatchObject({ status: "disconnected", sessions: [] });
  expect(f.frames("B")).toHaveLength(2);
  expect(f.node("C")?.sessions[0]?.title).toBe("preserved");
  expect(f.frames("C")).toHaveLength(2);
  expect(f.node()?.local).toBe(true);
  f.reply("A", "first", true);
  f.state({ ...remote("A", 2), status: "disconnected" });
  expect(f.node("A")?.sessions).toEqual([]);
  f.state(remote("A", 3));
  await tick();
  expect(f.frames("A")).toHaveLength(4);
  f.state({ ...remote("A", 2), status: "disconnected" });
  f.reply("A", "old", true);
  f.reply("A", "old");
  f.reply("A", "wrong", true, 1, "C");
  await tick();
  expect(f.node("A")?.status).toBe("loading");
  expect(f.node("C")?.sessions[0]?.title).toBe("preserved");
  f.reply("A", "new", true, 1);
  expect(f.node("A")?.sessions[0]?.title).toBe("new");
  f.state(remote("A", 4, "remote_notifier"));
  expect(f.node("A")).toMatchObject({ status: "restricted", sessions: [] });
  f.reply("C", "ok", true, 0, "C", false, 3);
  expect(f.node("C")?.sessions[0]?.title).toBe("ok");
  f.dispose();
});

it.each([...events, "boot", "list", "watch", ""])("VCON-006 释放 %s", async delay => {
  const f = fixture(delay);
  await tick();
  f.dispose();
  const nodes = f.nodes.value;
  const count = f.sent.length;
  f.go();
  f.state(remote("X"));
  f.fire("host-disconnected");
  await tick();
  f.checkStops();
  expect(f.nodes.value).toBe(nodes);
  expect(f.sent).toHaveLength(count);
  for (const id of ["local", "A", "B"]) {
    const frames = f.frames(id);
    expect(frames.filter(x => x.type === "unsubscribe")).toHaveLength(frames.filter(x => x.type === "subscribe").length);
  }
});

it("VCON-006 注册失败清理迟到句柄", async () => {
  const f = fixture("remote-node-state", "local_owner", "host-disconnected");
  await tick();
  f.go();
  await vi.waitFor(() => expect(f.stops.length).toBeGreaterThanOrEqual(3));
  f.checkStops();
  expect(f.error.value).toBe("host");
  expect(f.sent).toEqual([]);
});

it.each([false, true])("VCON-006 同步和异步解绑失败不影响其他句柄，迟到=%s", async late => {
  const f = fixture(late ? "remote-node-state" : "", "local_owner", late ? "host-disconnected" : "", true);
  await tick();
  f.dispose();
  f.go();
  await tick();
  f.checkStops();
});

it("VCON-006 同桥重挂后只有新订阅生效", async () => {
  const f = fixture();
  await tick();
  f.dispose();
  f.checkStops();
  f.stops.length = 0;
  const next = startDirectory(f.bridge);
  await tick();
  f.reply("local", "old", true);
  expect(next.nodes.value[0]?.status).toBe("loading");
  f.reply("local", "new", true, 1);
  expect(next.nodes.value[0]?.sessions[0]?.title).toBe("new");
  expect(f.node()?.sessions).toEqual([]);
  next.dispose();
  f.checkStops();
  expect(f.frames("local").map(x => x.type)).toEqual(["subscribe", "command", "unsubscribe",
    "subscribe", "command", "unsubscribe"]);
});

it("VCON-006 重复解绑必须被外部断言识别", async () => {
  const f = fixture();
  await tick();
  f.dispose();
  f.checkStops();
  f.stops.push("auriga://server-frame");
  expect(() => f.checkStops()).toThrow();
});
