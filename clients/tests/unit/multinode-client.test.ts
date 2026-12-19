import { describe, expect, it } from "vitest";
import {
  ContractCommandError,
  MultiNodeSessionManager,
  PROTOCOL_VERSION,
  applyStreamDelta,
  createEmptySessionTimeline,
  makeSessionKey,
  type AccessScope,
  type ClientFrame,
  type HelloFrame,
  type RawFrameChannel,
  type ServerFrame,
  type TimelineDelta,
  type TimelineGenerationToken,
  type WelcomeFrame,
} from "@auriga/contract-client";
import { capabilities } from "../support/contract-capabilities";

const GEN_LOCAL = "gen-local-1" as TimelineGenerationToken;
const GEN_A = "gen-remote-a-1" as TimelineGenerationToken;
const GEN_B = "gen-remote-b-1" as TimelineGenerationToken;

function makeHello(clientKind: HelloFrame["clientKind"] = "remote_session_client"): HelloFrame {
  return {
    protocolVersion: PROTOCOL_VERSION,
    productVersion: "0.1.0-test",
    clientKind,
    features: ["cursor_stream"],
  };
}

function makeWelcome(nodeId: string, grantedScope: AccessScope): WelcomeFrame {
  return {
    nodeId,
    protocolVersion: PROTOCOL_VERSION,
    productVersion: "0.1.0-host",
    grantedScope,
    acceptedFeatures: ["cursor_stream"],
  };
}

function createScriptedChannel() {
  const sentFrames: ClientFrame[] = [];
  const frameListeners = new Set<(frame: ServerFrame) => void>();
  const disconnectListeners = new Set<(reason: string) => void>();

  const channel: RawFrameChannel = {
    async send(frame) {
      sentFrames.push(frame);
    },
    onFrame(handler) {
      frameListeners.add(handler);
      return () => {
        frameListeners.delete(handler);
      };
    },
    onDisconnect(handler) {
      disconnectListeners.add(handler);
      return () => {
        disconnectListeners.delete(handler);
      };
    },
  };

  return {
    channel,
    sentFrames,
    emitFrame(frame: ServerFrame) {
      for (const listener of frameListeners) {
        listener(frame);
      }
    },
    emitDisconnect(reason: string) {
      for (const listener of disconnectListeners) {
        listener(reason);
      }
    },
  };
}

describe("WKBN-010: MultiNodeSessionManager 纯协议多节点隔离与断连分类", () => {
  it("三节点同时挂载、复用同名会话 sess-shared 且乱序响应与游标严格按 (nodeId, sessionId) 隔离", async () => {
    const manager = new MultiNodeSessionManager();

    const chLocal = createScriptedChannel();
    const chRemoteA = createScriptedChannel();
    const chRemoteB = createScriptedChannel();

    const connectLocal = manager.connectNode({
      nodeId: "local",
      label: "本机宿主",
      kind: "local",
      hello: makeHello("local_workbench"),
      channelFactory: () => chLocal.channel,
    });
    const connectA = manager.connectNode({
      nodeId: "remote-a",
      label: "Remote A",
      kind: "remote",
      hello: makeHello("remote_session_client"),
      channelFactory: () => chRemoteA.channel,
    });
    const connectB = manager.connectNode({
      nodeId: "remote-b",
      label: "Remote B",
      kind: "remote",
      hello: makeHello("remote_session_client"),
      channelFactory: () => chRemoteB.channel,
    });

    await Promise.resolve();
    chLocal.emitFrame({ type: "welcome", welcome: makeWelcome("local", "local_owner") });
    chRemoteA.emitFrame({ type: "welcome", welcome: makeWelcome("remote-a", "remote_client") });
    chRemoteB.emitFrame({ type: "welcome", welcome: makeWelcome("remote-b", "remote_client") });

    await Promise.all([connectLocal, connectA, connectB]);

    expect(manager.listNodes().map((n) => `${n.nodeId}:${n.status}:${n.grantedScope}`)).toEqual([
      "local:ready:local_owner",
      "remote-a:ready:remote_client",
      "remote-b:ready:remote_client",
    ]);

    // 三节点对同名会话 "sess-shared" 分别订阅 CursorStream 并投影到复合键 (nodeId, sessionId)
    const timelines = new Map<string, ReturnType<typeof createEmptySessionTimeline>>();
    for (const [nodeId, gen] of [
      ["local", GEN_LOCAL],
      ["remote-a", GEN_A],
      ["remote-b", GEN_B],
    ] as const) {
      timelines.set(
        makeSessionKey(nodeId, "sess-shared"),
        createEmptySessionTimeline(nodeId, "sess-shared", gen),
      );
      manager.subscribeStream<TimelineDelta>(nodeId, "sess-shared", {
        onFrame: (frame) => {
          const key = makeSessionKey(nodeId, "sess-shared");
          const cur = timelines.get(key);
          if (cur) {
            timelines.set(key, applyStreamDelta(cur, frame));
          }
        },
      });
    }

    const subIdFor = (sent: readonly ClientFrame[]) => {
      const sub = sent.find((f) => f.type === "subscribe");
      if (!sub || sub.type !== "subscribe") {
        throw new Error("missing subscribe");
      }
      return sub.subscriptionId;
    };

    // 交错发指令且乱序返回
    const cmdB = manager.sendCommand("remote-b", "cmd-1", "session_list", { includeArchived: false });
    const cmdLocal = manager.sendCommand("local", "cmd-1", "session_list", {
      includeArchived: false,
    });
    const cmdA = manager.sendCommand("remote-a", "cmd-1", "session_list", {
      includeArchived: false,
    });

    chRemoteA.emitFrame({
      type: "command_result",
      requestId: "cmd-1",
      outcome: {
        status: "ok",
        response: {
          action: "session_list",
          data: {
            sessions: [
              {
                sessionId: "sess-shared",
                workspacePath: "/a",
                harnessId: "codex",
                title: "Node A Shared",
                generation: GEN_A,
                isRunning: false,
                pendingApprovals: 0,
                queuedInputs: 0,
                archived: false,
                capabilities,
                isWorktree: false,
                worktreeCleaned: false,
              },
            ],
          },
        },
      },
    });
    chRemoteB.emitFrame({
      type: "command_result",
      requestId: "cmd-1",
      outcome: {
        status: "ok",
        response: {
          action: "session_list",
          data: {
            sessions: [
              {
                sessionId: "sess-shared",
                workspacePath: "/b",
                harnessId: "pi",
                title: "Node B Shared",
                generation: GEN_B,
                isRunning: false,
                pendingApprovals: 0,
                queuedInputs: 0,
                archived: false,
                capabilities,
                isWorktree: false,
                worktreeCleaned: false,
              },
            ],
          },
        },
      },
    });
    chLocal.emitFrame({
      type: "command_result",
      requestId: "cmd-1",
      outcome: {
        status: "ok",
        response: {
          action: "session_list",
          data: {
            sessions: [
              {
                sessionId: "sess-shared",
                workspacePath: "/local",
                harnessId: "codex",
                title: "Local Shared",
                generation: GEN_LOCAL,
                isRunning: false,
                pendingApprovals: 0,
                queuedInputs: 0,
                archived: false,
                capabilities,
                isWorktree: false,
                worktreeCleaned: false,
              },
            ],
          },
        },
      },
    });

    const [resLocal, resA, resB] = await Promise.all([cmdLocal, cmdA, cmdB]);
    expect(resLocal.sessions[0]?.title).toBe("Local Shared");
    expect(resA.sessions[0]?.title).toBe("Node A Shared");
    expect(resB.sessions[0]?.title).toBe("Node B Shared");

    // 同名会话推送各自 Delta，严格互不串线
    chLocal.emitFrame({
      type: "stream_delta",
      subscriptionId: subIdFor(chLocal.sentFrames),
      frame: {
        streamId: "sess-shared",
        stamp: { generation: GEN_LOCAL, eventSeq: 1, anchorSeq: 1 },
        mergeMode: "append",
        coalesced: false,
        delta: {
          turnIndex: 0,
          itemKey: "m-1",
          kind: "assistant_message",
          isComplete: false,
          textDelta: "LOCAL_ONLY",
        },
      },
    });
    chRemoteA.emitFrame({
      type: "stream_delta",
      subscriptionId: subIdFor(chRemoteA.sentFrames),
      frame: {
        streamId: "sess-shared",
        stamp: { generation: GEN_A, eventSeq: 1, anchorSeq: 1 },
        mergeMode: "append",
        coalesced: false,
        delta: {
          turnIndex: 0,
          itemKey: "m-1",
          kind: "assistant_message",
          isComplete: true,
          textDelta: "REMOTE_A_ONLY",
        },
      },
    });

    expect(timelines.get(makeSessionKey("local", "sess-shared"))?.mainItems[0]?.text).toBe(
      "LOCAL_ONLY",
    );
    expect(timelines.get(makeSessionKey("remote-a", "sess-shared"))?.mainItems[0]?.text).toBe(
      "REMOTE_A_ONLY",
    );
    expect(timelines.get(makeSessionKey("remote-b", "sess-shared"))?.mainItems).toHaveLength(0);

    manager.disposeAll();
  });

  it("单节点掉线重连与错误分类相互绝缘，且 local 高频 StreamDelta 全程零中断", async () => {
    const manager = new MultiNodeSessionManager();
    const stateHistory: string[] = [];
    manager.onNodeStateChange((snap) => {
      stateHistory.push(`${snap.nodeId}:${snap.status}:${snap.disconnectCategory ?? "none"}`);
    });

    const chLocal = createScriptedChannel();
    let chRemoteA = createScriptedChannel();
    let chRemoteB = createScriptedChannel();

    const pLocal = manager.connectNode({
      nodeId: "local",
      label: "Local",
      kind: "local",
      hello: makeHello("local_workbench"),
      channelFactory: () => chLocal.channel,
    });
    const pA = manager.connectNode({
      nodeId: "remote-a",
      label: "Remote A",
      kind: "remote",
      hello: makeHello("remote_session_client"),
      channelFactory: () => chRemoteA.channel,
    });
    const pB = manager.connectNode({
      nodeId: "remote-b",
      label: "Remote B",
      kind: "remote",
      hello: makeHello("remote_session_client"),
      channelFactory: () => chRemoteB.channel,
    });

    await Promise.resolve();
    chLocal.emitFrame({ type: "welcome", welcome: makeWelcome("local", "local_owner") });
    chRemoteA.emitFrame({ type: "welcome", welcome: makeWelcome("remote-a", "remote_client") });
    chRemoteB.emitFrame({ type: "welcome", welcome: makeWelcome("remote-b", "remote_client") });
    await Promise.all([pLocal, pA, pB]);

    // 持续向 local 订阅并收帧
    const localChunks: string[] = [];
    manager.subscribeStream<TimelineDelta>("local", "sess-shared", {
      onFrame: (f) => {
        if (f.delta.textDelta) {
          localChunks.push(f.delta.textDelta);
        }
      },
    });
    const localSub = chLocal.sentFrames.find((f) => f.type === "subscribe");
    if (!localSub || localSub.type !== "subscribe") {
      throw new Error("missing local subscribe");
    }

    // 对 remote-a 注入 2 个在途请求后触发 network_unreachable 断连
    const inflightA1 = manager.sendCommand("remote-a", "a-1", "host_status", {});
    const inflightA2 = manager.sendCommand("remote-a", "a-2", "session_list", {
      includeArchived: false,
    });
    chRemoteA.emitDisconnect("network_unreachable: tcp reset");

    await expect(inflightA1).rejects.toThrow(ContractCommandError);
    await expect(inflightA2).rejects.toThrow(ContractCommandError);
    expect(manager.getNode("remote-a")?.disconnectCategory).toBe("network_unreachable");
    expect(manager.getNode("local")?.status).toBe("ready");
    expect(manager.getNode("remote-b")?.status).toBe("ready");

    // 期间 local 高频推送增量
    for (let i = 1; i <= 10; i += 1) {
      chLocal.emitFrame({
        type: "stream_delta",
        subscriptionId: localSub.subscriptionId,
        frame: {
          streamId: "sess-shared",
          stamp: { generation: GEN_LOCAL, eventSeq: i, anchorSeq: 1 },
          mergeMode: "append",
          coalesced: false,
          delta: {
            turnIndex: 0,
            itemKey: "burst",
            kind: "assistant_message",
            isComplete: i === 10,
            textDelta: `c${i}`,
          },
        },
      });
    }
    expect(localChunks).toHaveLength(10);

    // remote-a 恢复重连
    chRemoteA = createScriptedChannel();
    const recA = manager.reconnectNode("remote-a");
    await Promise.resolve();
    chRemoteA.emitFrame({ type: "welcome", welcome: makeWelcome("remote-a", "remote_client") });
    await recA;
    expect(manager.getNode("remote-a")?.status).toBe("ready");

    // remote-b 分别注入 tls_spki_mismatch 与 auth_rejected (device_revoked)
    manager.disconnectNode("remote-b", "tls_spki_mismatch", "tls_spki_mismatch: fingerprint changed");
    expect(manager.getNode("remote-b")?.disconnectCategory).toBe("tls_spki_mismatch");
    expect(manager.getNode("remote-a")?.status).toBe("ready");
    expect(manager.getNode("local")?.status).toBe("ready");

    chRemoteB = createScriptedChannel();
    const recB = manager.reconnectNode("remote-b");
    await Promise.resolve();
    chRemoteB.emitFrame({ type: "welcome", welcome: makeWelcome("remote-b", "remote_client") });
    await recB;

    chRemoteB.emitFrame({ type: "goodbye", reason: "device_revoked" });
    expect(manager.getNode("remote-b")?.status).toBe("disconnected");
    expect(manager.getNode("remote-b")?.disconnectCategory).toBe("auth_rejected");

    // local 全程保持 ready，最后再推送一帧证明零掉帧零中断
    chLocal.emitFrame({
      type: "stream_delta",
      subscriptionId: localSub.subscriptionId,
      frame: {
        streamId: "sess-shared",
        stamp: { generation: GEN_LOCAL, eventSeq: 11, anchorSeq: 1 },
        mergeMode: "append",
        coalesced: false,
        delta: {
          turnIndex: 0,
          itemKey: "burst",
          kind: "assistant_message",
          isComplete: true,
          textDelta: "c11",
        },
      },
    });
    expect(localChunks).toHaveLength(11);
    expect(manager.getNode("local")?.status).toBe("ready");
    expect(stateHistory.some((s) => s.startsWith("remote-b:disconnected:tls_spki_mismatch"))).toBe(
      true,
    );
    expect(stateHistory.some((s) => s.startsWith("remote-b:disconnected:auth_rejected"))).toBe(
      true,
    );

    manager.disposeAll();
  });
});
