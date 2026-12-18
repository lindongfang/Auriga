import { describe, expect, it } from "vitest";
import {
  ContractCommandError,
  ContractSubscriptionError,
  FEATURE_ATTENTION_DIGEST_HPKE_V1,
  FEATURE_READ_ONLY_EXTENSIONS_V1,
  FEATURE_PUSH_TARGET_BINDING_V1,
  FrameSessionTransport,
  PROTOCOL_VERSION,
  type ClientFrame,
  type HarnessCapabilities,
  type HelloFrame,
  type RawFrameChannel,
  type ServerFrame,
  type SessionSummary,
  type TimelineDelta,
  type TimelineGenerationToken,
  type WelcomeFrame,
} from "@auriga/contract-client";

const TEST_GEN = "gen-1" as TimelineGenerationToken;
const capabilities: HarnessCapabilities = {
  driverTrack: "unknown",
  supportsEffort: false,
  supportedEfforts: [],
  supportsSteer: false,
  supportsFork: false,
  supportsRevert: false,
  supportsReview: false,
  supportsStructuredDiff: false,
  supportsUsageTelemetry: false,
  models: [],
  permissionModes: [],
  supportsInteractiveApproval: false,
  supportsElicitation: false,
  supportsNativeResume: false,
  supportsExternalSessions: false,
  supportsExternalPreview: false,
  supportsImageAttachments: false,
  optionDescriptors: [],
};

function createHello(): HelloFrame {
  return {
    protocolVersion: PROTOCOL_VERSION,
    productVersion: "0.1.0-test",
    clientKind: "local_workbench",
    features: [],
  };
}

function createWelcome(nodeId = "node-local-1"): WelcomeFrame {
  return {
    nodeId,
    protocolVersion: PROTOCOL_VERSION,
    productVersion: "0.1.0-host",
    grantedScope: "local_owner",
    acceptedFeatures: ["cursor_stream"],
  };
}

function createMockChannel(options?: {
  readonly preAuthorizedWelcome?: (() => Promise<WelcomeFrame | null>) | undefined;
}) {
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
    ...(options?.preAuthorizedWelcome
      ? { preAuthorizedWelcome: options.preAuthorizedWelcome }
      : {}),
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

describe("WKBN-001: FrameSessionTransport 纯协议状态机与并发控制", () => {
  it("合流并发 handshake() 仅发一次 Hello，并支持 preAuthorizedWelcome 零 Hello 复用", async () => {
    const mock = createMockChannel();
    const transport = new FrameSessionTransport(mock.channel);

    // 未握手前禁止发命令。
    await expect(transport.sendCommand("pre-1", "host_status", {})).rejects.toThrow(
      ContractCommandError,
    );

    const p1 = transport.handshake(createHello());
    const p2 = transport.handshake(createHello());
    expect(mock.sentFrames.filter((f) => f.type === "hello")).toHaveLength(1);

    mock.emitFrame({ type: "welcome", welcome: createWelcome("node-alpha") });
    const [w1, w2] = await Promise.all([p1, p2]);
    expect(w1.nodeId).toBe("node-alpha");
    expect(w2.nodeId).toBe("node-alpha");
    expect(transport.nodeId).toBe("node-alpha");
    expect(transport.connectionState).toBe("ready");

    // 预握手通道：零发送 Hello 直接进入 ready。
    const preMock = createMockChannel({
      preAuthorizedWelcome: async () => createWelcome("node-pre"),
    });
    const preTransport = new FrameSessionTransport(preMock.channel);
    const welcome = await preTransport.handshake(createHello());
    expect(welcome.nodeId).toBe("node-pre");
    expect(preMock.sentFrames).toHaveLength(0);
    expect(preTransport.connectionState).toBe("ready");

    // 预握手返回 null 时拒绝假就绪。
    const deadMock = createMockChannel({
      preAuthorizedWelcome: async () => null,
    });
    const deadTransport = new FrameSessionTransport(deadMock.channel);
    await expect(deadTransport.handshake(createHello())).rejects.toThrow();
    expect(deadTransport.connectionState).toBe("disconnected");
  });

  it("非 Welcome/Goodbye 首帧导致握手失败并进入 disconnected", async () => {
    const mock = createMockChannel();
    const transport = new FrameSessionTransport(mock.channel);
    const hs = transport.handshake(createHello());
    mock.emitFrame({
      type: "subscription_closed",
      subscriptionId: "unexpected",
      reason: "stream_ended",
    });
    await expect(hs).rejects.toThrow();
    expect(transport.connectionState).toBe("disconnected");
  });

  it("按 requestId 精确匹配并发乱序 CommandResult、拦截同键在途冲突、校验 action 与公开错误分类", async () => {
    const mock = createMockChannel({
      preAuthorizedWelcome: async () => createWelcome(),
    });
    const transport = new FrameSessionTransport(mock.channel);
    await transport.handshake(createHello());

    const req1 = transport.sendCommand("r-1", "host_status", {});
    const req2 = transport.sendCommand("r-2", "session_list", { includeArchived: false });
    const req3 = transport.sendCommand("r-3", "session_cancel", { sessionId: "s-1" });

    // 同 requestId 仍在途时禁止并发重复提交。
    await expect(transport.sendCommand("r-1", "host_status", {})).rejects.toMatchObject({
      category: "invalid_request",
    });

    // 逆序回传：r-3 错配 action、r-2 业务错误、r-1 正常兑现。
    mock.emitFrame({
      type: "command_result",
      requestId: "r-3",
      outcome: {
        status: "ok",
        response: {
          action: "host_status",
          data: {
            nodeId: "node-local-1",
            protocolVersion: PROTOCOL_VERSION,
            productVersion: "0.1.0",
            activeSessions: 0,
            remoteGatewayEnabled: false,
            keyProtection: "os_protected_user_store",
            trustTamperedCount: 0,
            effectiveLogLevel: "info",
            logLevelElevated: false,
          },
        },
      },
    });
    mock.emitFrame({
      type: "command_result",
      requestId: "r-2",
      outcome: {
        status: "err",
        category: "unauthorized",
        message: "scope denied",
      },
    });
    mock.emitFrame({
      type: "command_result",
      requestId: "r-1",
      outcome: {
        status: "ok",
        response: {
          action: "host_status",
          data: {
            nodeId: "node-local-1",
            protocolVersion: PROTOCOL_VERSION,
            productVersion: "0.1.0",
            activeSessions: 2,
            remoteGatewayEnabled: false,
            keyProtection: "os_protected_user_store",
            trustTamperedCount: 0,
            effectiveLogLevel: "info",
            logLevelElevated: false,
          },
        },
      },
    });

    await expect(req3).rejects.toMatchObject({
      category: "protocol_incompatible",
    });
    await expect(req2).rejects.toMatchObject({
      category: "unauthorized",
      publicMessage: "scope denied",
    });
    await expect(req1).resolves.toMatchObject({
      activeSessions: 2,
    });
  });

  it("PROT-061 迟到的改名和配置回执不覆盖新摘要，不可用结果不触发重发", async () => {
    const mock = createMockChannel({ preAuthorizedWelcome: async () => createWelcome() });
    const transport = new FrameSessionTransport(mock.channel);
    await transport.handshake(createHello());
    const stop = transport.subscribeWatch("sessions_summary", () => {});
    const sub = mock.sentFrames.find((frame) => frame.type === "subscribe");
    if (!sub || sub.type !== "subscribe") throw new Error("missing subscription");
    const sessionId = "s-1";
    const rename = transport.sendCommand("rename", "session_rename", { sessionId, title: "乙" });
    const config = transport.sendCommand("config", "session_config_update", {
      sessionId, model: "old", permissionMode: null,
    });
    const idleWarning = { idleSecs: 61, triggeredAtMs: 123 };
    mock.emitFrame({
      type: "watch_update", subscriptionId: sub.subscriptionId, revision: 8,
      state: { topic: "sessions_summary", snapshot: [{
        sessionId, workspacePath: "/repo", harnessId: "codex", title: "丙", model: "current",
        generation: TEST_GEN, isRunning: true, pendingApprovals: 0, queuedInputs: 0, archived: false,
        idleWarning, isWorktree: false, worktreeCleaned: false, capabilities,
      }] },
    });
    for (const [requestId, action] of [["config", "session_config_update"], ["rename", "session_rename"]] as const) {
      mock.emitFrame({ type: "command_result", requestId,
        outcome: { status: "ok", response: { action, data: { sessionId } } } });
    }
    expect(await Promise.all([rename, config])).toEqual([{ sessionId }, { sessionId }]);
    const uncertain = transport.sendCommand("retry", "session_rename", { sessionId, title: "乙" });
    mock.emitFrame({ type: "command_result", requestId: "retry",
      outcome: { status: "err", category: "receipt_unavailable", message: "请核实操作结果" } });
    await expect(uncertain).rejects.toMatchObject({ category: "receipt_unavailable" });
    expect(transport.getCachedWatchState("sessions_summary")).toMatchObject({
      revision: 8, state: [{ sessionId, title: "丙", model: "current", idleWarning }],
    });
    expect(mock.sentFrames.filter((frame) => frame.type === "command")).toHaveLength(3);
    stop();
  });

  it("Watch 过滤旧 revision、处理拒绝/关闭、并确保重复退订幂等仅发送一次 Unsubscribe", async () => {
    const mock = createMockChannel({
      preAuthorizedWelcome: async () => createWelcome(),
    });
    const transport = new FrameSessionTransport(mock.channel);
    await transport.handshake(createHello());

    const revisions: number[] = [];
    const errors: ContractSubscriptionError[] = [];
    const closedReasons: string[] = [];

    const stopWatch = transport.subscribeWatch(
      "sessions_summary",
      (frame) => {
        revisions.push(frame.revision);
      },
      {
        onError: (err) => errors.push(err),
        onClose: (reason) => closedReasons.push(reason),
      },
    );

    const subFrame = mock.sentFrames.find((f) => f.type === "subscribe");
    expect(subFrame?.type).toBe("subscribe");
    if (!subFrame || subFrame.type !== "subscribe") {
      throw new Error("missing subscribe");
    }
    const subId = subFrame.subscriptionId;

    const sampleSummary: SessionSummary = {
      sessionId: "s-1",
      workspacePath: "/repo",
      harnessId: "codex",
      title: "test",
      generation: TEST_GEN,
      isRunning: false,
      pendingApprovals: 0,
      queuedInputs: 0,
      archived: false,
      isWorktree: false,
      worktreeCleaned: false,
      capabilities,
    };

    mock.emitFrame({
      type: "watch_update",
      subscriptionId: subId,
      revision: 5,
      state: { topic: "sessions_summary", snapshot: [sampleSummary] },
    });
    // 旧 revision 4 与重复 5 均被静默过滤。
    mock.emitFrame({
      type: "watch_update",
      subscriptionId: subId,
      revision: 4,
      state: { topic: "sessions_summary", snapshot: [] },
    });
    mock.emitFrame({
      type: "watch_update",
      subscriptionId: subId,
      revision: 5,
      state: { topic: "sessions_summary", snapshot: [] },
    });
    mock.emitFrame({
      type: "watch_update",
      subscriptionId: subId,
      revision: 6,
      state: { topic: "sessions_summary", snapshot: [sampleSummary] },
    });

    expect(revisions).toEqual([5, 6]);
    expect(transport.getCachedWatchState("sessions_summary")?.revision).toBe(6);

    // 连续 3 次调用退订，仅发送一次 Unsubscribe。
    stopWatch();
    stopWatch();
    stopWatch();
    expect(mock.sentFrames.filter((f) => f.type === "unsubscribe")).toHaveLength(1);

    // 订阅拒绝与关闭回调校验。
    transport.subscribeWatch("host_status", () => {}, {
      onError: (err) => errors.push(err),
    });
    const secondSub = mock.sentFrames.filter((f) => f.type === "subscribe")[1];
    if (secondSub?.type === "subscribe") {
      mock.emitFrame({
        type: "subscription_rejected",
        subscriptionId: secondSub.subscriptionId,
        category: "unauthorized",
        message: "rejected",
      });
    }
    expect(errors).toHaveLength(1);
    expect(errors[0]?.category).toBe("unauthorized");

    transport.subscribeStream<TimelineDelta>("s-1", {
      onFrame: () => {},
      onClose: (reason) => closedReasons.push(reason),
    });
    const thirdSub = mock.sentFrames.filter((f) => f.type === "subscribe")[2];
    if (thirdSub?.type === "subscribe") {
      mock.emitFrame({
        type: "subscription_closed",
        subscriptionId: thirdSub.subscriptionId,
        reason: "session_deleted",
      });
    }
    expect(closedReasons).toEqual(["session_deleted"]);
  });

  it("TSREF-010 关联短关闭仅结束对应等待，重复关闭不会再次交付", async () => {
    const mock = createMockChannel({preAuthorizedWelcome: async () => createWelcome()});
    const transport = new FrameSessionTransport(mock.channel);
    await transport.handshake(createHello());
    const ended: string[] = [];
    const stale = () => ended.push("unexpected");
    transport.subscribeWatch("sessions_summary", stale, {onClose: r => ended.push(r)});
    transport.subscribeStream("s-1", {onFrame: stale, onClose: r => ended.push(r)});
    for (const frame of mock.sentFrames.filter(f => f.type === "subscribe")) {
      for (let i = 0; i < 2; i++) {
        mock.emitFrame({type:"subscription_closed", subscriptionId:frame.subscriptionId, reason:"stream_ended"});
      }
      mock.emitFrame({type:"watch_update", subscriptionId:frame.subscriptionId, revision:1,
        state:{topic:"sessions_summary",snapshot:[]}});
    }
    expect(ended).toEqual(["stream_ended","stream_ended"]);
    expect(transport.connectionState).toBe("ready");
  });

  it("Goodbye 与底层 onDisconnect 均不可逆置为 disconnected 并拒绝全部在途指令", async () => {
    const mock1 = createMockChannel({
      preAuthorizedWelcome: async () => createWelcome(),
    });
    const t1 = new FrameSessionTransport(mock1.channel);
    await t1.handshake(createHello());
    const c1 = t1.sendCommand("c-1", "host_status", {});
    const c2 = t1.sendCommand("c-2", "session_list", { includeArchived: false });
    const closed: string[] = [];
    const discNotices: string[] = [];
    t1.onDisconnected((r) => discNotices.push(r));
    const stop1 = t1.subscribeWatch("host_status", () => {}, {
      onClose: (r) => closed.push(r),
    });
    t1.subscribeStream<TimelineDelta>("s-1", {
      onFrame: () => {},
      onClose: (r) => closed.push(r),
    });

    mock1.emitFrame({ type: "goodbye", reason: "host_shutdown" });
    await expect(c1).rejects.toThrow(ContractCommandError);
    await expect(c2).rejects.toThrow(ContractCommandError);
    expect(t1.connectionState).toBe("disconnected");
    expect(closed).toEqual(["stream_ended", "stream_ended"]);
    expect(discNotices).toHaveLength(1);
    // 断连后调用退订安全空转不发帧。
    const sentBefore = mock1.sentFrames.length;
    stop1();
    expect(mock1.sentFrames.length).toBe(sentBefore);

    // 底层通道被动断连测试。
    const mock2 = createMockChannel({
      preAuthorizedWelcome: async () => createWelcome(),
    });
    const t2 = new FrameSessionTransport(mock2.channel);
    await t2.handshake(createHello());
    const c3 = t2.sendCommand("c-3", "host_status", {});
    mock2.emitDisconnect("socket eof");
    await expect(c3).rejects.toThrow(ContractCommandError);
    expect(t2.connectionState).toBe("disconnected");
    expect(t2.disconnectReason).toBe("socket eof");
  });

  it("PROT-015: 支持 device_list / device_approve / device_revoke 与 paired_devices Watch 强类型传输", async () => {
    const mock = createMockChannel({
      preAuthorizedWelcome: async () => createWelcome(),
    });
    const transport = new FrameSessionTransport(mock.channel);
    await transport.handshake(createHello());

    const listReq = transport.sendCommand("d-1", "device_list", {});
    mock.emitFrame({
      type: "command_result",
      requestId: "d-1",
      outcome: {
        status: "ok",
        response: {
          action: "device_list",
          data: {
            devices: [
              {
                deviceId: "dev-1",
                role: "client",
                revoked: false,
                authGeneration: 1,
                publicKeyFingerprint: "aa".repeat(32),
              },
            ],
            tamperedRecordCount: 0,
          },
        },
      },
    });
    await expect(listReq).resolves.toMatchObject({
      tamperedRecordCount: 0,
      devices: [{ deviceId: "dev-1", role: "client" }],
    });

    const approveReq = transport.sendCommand("d-2", "device_approve", {
      deviceId: "dev-2",
      role: "notifier",
      publicKeyB64: "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEAAAA",
    });
    mock.emitFrame({
      type: "command_result",
      requestId: "d-2",
      outcome: {
        status: "ok",
        response: {
          action: "device_approve",
          data: {
            deviceId: "dev-2",
            role: "notifier",
            authGeneration: 1,
          },
        },
      },
    });
    await expect(approveReq).resolves.toEqual({
      deviceId: "dev-2",
      role: "notifier",
      authGeneration: 1,
    });

    const revokeReq = transport.sendCommand("d-3", "device_revoke", {
      deviceId: "dev-2",
    });
    mock.emitFrame({
      type: "command_result",
      requestId: "d-3",
      outcome: {
        status: "ok",
        response: {
          action: "device_revoke",
          data: {
            deviceId: "dev-2",
            revoked: true,
            authGeneration: 2,
          },
        },
      },
    });
    await expect(revokeReq).resolves.toMatchObject({
      deviceId: "dev-2",
      revoked: true,
      authGeneration: 2,
    });

    const watchPayloads: Array<readonly string[]> = [];
    const stopDevicesWatch = transport.subscribeWatch("paired_devices", (frame) => {
      watchPayloads.push(frame.state.map((d) => `${d.deviceId}:${d.authGeneration}`));
    });
    const subFrame = mock.sentFrames.find(
      (f) => f.type === "subscribe" && f.target.kind === "watch" && f.target.topic === "paired_devices",
    );
    expect(subFrame?.type).toBe("subscribe");
    if (subFrame?.type === "subscribe") {
      mock.emitFrame({
        type: "watch_update",
        subscriptionId: subFrame.subscriptionId,
        revision: 1,
        state: {
          topic: "paired_devices",
          snapshot: [
            {
              deviceId: "dev-1",
              role: "client",
              revoked: false,
              authGeneration: 1,
            },
          ],
        },
      });
    }
    expect(watchPayloads).toEqual([["dev-1:1"]]);
    stopDevicesWatch();
  });

  it("PROT-023: 支持 push_target_register / push_target_unregister 与 attention_digest Watch 传输", async () => {
    const mock = createMockChannel({
      preAuthorizedWelcome: async () => ({
        ...createWelcome(),
        acceptedFeatures: [FEATURE_ATTENTION_DIGEST_HPKE_V1, FEATURE_PUSH_TARGET_BINDING_V1],
      }),
    });
    const transport = new FrameSessionTransport(mock.channel);
    const welcome = await transport.handshake(createHello());
    expect(welcome.acceptedFeatures).toEqual([
      FEATURE_ATTENTION_DIGEST_HPKE_V1,
      FEATURE_PUSH_TARGET_BINDING_V1,
    ]);

    const regReq = transport.sendCommand("pt-reg-1", "push_target_register", {
      notifierDeviceId: "notifier-1",
      hpkePublicKeyB64: "BAAAA",
    });
    mock.emitFrame({
      type: "command_result",
      requestId: "pt-reg-1",
      outcome: {
        status: "ok",
        response: {
          action: "push_target_register",
          data: {
            pushTargetId: "pt_00112233445566778899aabbccddeeff",
            notifierDeviceId: "notifier-1",
            updatedAtMs: 1_796_400_500_000,
          },
        },
      },
    });
    await expect(regReq).resolves.toMatchObject({
      pushTargetId: "pt_00112233445566778899aabbccddeeff",
      notifierDeviceId: "notifier-1",
    });

    const unregReq = transport.sendCommand("pt-unreg-1", "push_target_unregister", {});
    mock.emitFrame({
      type: "command_result",
      requestId: "pt-unreg-1",
      outcome: {
        status: "ok",
        response: {
          action: "push_target_unregister",
          data: {
            removed: true,
            pushTargetId: "pt_00112233445566778899aabbccddeeff",
          },
        },
      },
    });
    await expect(unregReq).resolves.toEqual({
      removed: true,
      pushTargetId: "pt_00112233445566778899aabbccddeeff",
    });

    const receivedRevisions: number[] = [];
    const stopDigestWatch = transport.subscribeWatch("attention_digest", (frame) => {
      receivedRevisions.push(frame.state[0]?.revision ?? -1);
    });
    const subFrame = mock.sentFrames.find(
      (f) => f.type === "subscribe" && f.target.kind === "watch" && f.target.topic === "attention_digest",
    );
    expect(subFrame?.type).toBe("subscribe");
    if (subFrame?.type === "subscribe") {
      mock.emitFrame({
        type: "watch_update",
        subscriptionId: subFrame.subscriptionId,
        revision: 1,
        state: {
          topic: "attention_digest",
          snapshot: [
            {
              pushTargetId: "pt_00112233445566778899aabbccddeeff",
              notificationId: "n-1",
              revision: 7,
              urgency: "alert",
              ciphertext: "AAAA",
            },
          ],
        },
      });
    }
    expect(receivedRevisions).toEqual([7]);
    stopDigestWatch();
  });

  it("支持 Harness 配置查询/更新与扩展 HostDoctorSummary 编解码 (PROT-021)", async () => {
    const mock = createMockChannel({
      preAuthorizedWelcome: async () => createWelcome(),
    });
    const transport = new FrameSessionTransport(mock.channel);
    await transport.handshake(createHello());

    const listPromise = transport.sendCommand("h-list", "harness_config_list", {});
    mock.emitFrame({
      type: "command_result",
      requestId: "h-list",
      outcome: {
        status: "ok",
        response: {
          action: "harness_config_list",
          data: {
            harnesses: [
              {
                harnessId: "agy",
                enabled: true,
                customProgram: null,
                detectedProgram: "/usr/local/bin/agy",
                capabilities,
              },
            ],
          },
        },
      },
    });
    const listRes = await listPromise;
    expect(listRes.harnesses[0]?.harnessId).toBe("agy");

    const updPromise = transport.sendCommand("h-upd", "harness_config_update", {
      harnessId: "agy",
      enabled: true,
      customProgram: "/opt/google/agy",
      defaultPermissionMode: "ask",
    });
    mock.emitFrame({
      type: "command_result",
      requestId: "h-upd",
      outcome: {
        status: "ok",
        response: {
          action: "harness_config_update",
          data: {
            harnessId: "agy",
            enabled: true,
            customProgram: "/opt/google/agy",
            detectedProgram: null,
            defaultPermissionMode: "ask",
            capabilities,
          },
        },
      },
    });
    const updRes = await updPromise;
    expect(updRes.customProgram).toBe("/opt/google/agy");
    expect(updRes.defaultPermissionMode).toBe("ask");

    const riskErrPromise = transport.sendCommand("h-risk", "session_create", {
      workspacePath: "/repo",
      harnessId: "agy",
      title: null,
    });
    mock.emitFrame({
      type: "command_result",
      requestId: "h-risk",
      outcome: {
        status: "err",
        category: "harness_tos_restricted",
        message: "检测到条款或账号限制 (403/ToS)",
      },
    });
    await expect(riskErrPromise).rejects.toMatchObject({
      category: "harness_tos_restricted",
    });
  });
});

describe("PROT-059: 原始扩展状态", () => {
  async function connect() {
    const mock = createMockChannel();
    const transport = new FrameSessionTransport(mock.channel);
    const features = [FEATURE_READ_ONLY_EXTENSIONS_V1];
    const ready = transport.handshake({ ...createHello(), features });
    mock.emitFrame({ type: "welcome", welcome: { ...createWelcome(), acceptedFeatures: features } });
    await ready;
    const query = (id: string) => transport.sendCommand(id, "read_only_extension", {
      nodeId: "node-local-1", extensionId: "counter", operation: "status",
    });
    return { mock, transport, query };
  }

  function rawFrame(requestId: string, subscriptions: unknown, grants: unknown) {
    const data = {
      extensionId: "counter", version: "1", enabled: true, pending: 3,
      received: 5, failures: 1, enqueueErrors: 2, subscriptions, grants,
    };
    return JSON.parse(JSON.stringify({
      type: "command_result", requestId,
      outcome: { status: "ok", response: { action: "read_only_extension", data } },
    })) as ServerFrame;
  }

  it("保留已知项、位置和计数，未来事件不污染原始帧", async () => {
    const { mock, transport, query } = await connect();
    const pending = query("mixed");
    const events = ["turn_completed", "future", "turn_failed", "future", "constructor",
      "__proto__", "unknown", "approval_pending"];
    const frame = rawFrame("mixed", events, [...events].reverse());
    const before = structuredClone(frame);
    mock.emitFrame(frame);
    const status = await pending;
    const normalized = ["turn_completed", "unknown", "turn_failed", "unknown", "unknown",
      "unknown", "unknown", "approval_pending"];
    expect(status).toEqual({
      extensionId: "counter", version: "1", enabled: true, pending: 3,
      received: 5, failures: 1, enqueueErrors: 2,
      subscriptions: normalized, grants: [...normalized].reverse(),
    });
    status.subscriptions.length = 0;
    status.grants.length = 0;
    expect(frame).toEqual(before);
    transport.dispose();
  });

  it("畸形响应只拒绝对应请求，并发与后续请求正常完成", async () => {
    const { mock, transport, query } = await connect();
    const parallel = query("parallel");
    for (const [subs, grants] of [[null, []], [[], "bad"], [[42], []]]) {
      const bad = query("bad");
      mock.emitFrame(rawFrame("bad", subs, grants));
      await expect(bad).rejects.toMatchObject({ category: "protocol_incompatible" });
    }
    const mismatch = transport.sendCommand("other", "host_status", {});
    mock.emitFrame(rawFrame("other", [], []));
    await expect(mismatch).rejects.toMatchObject({ category: "protocol_incompatible" });
    const denied = query("denied");
    mock.emitFrame({ type: "command_result", requestId: "denied",
      outcome: { status: "err", category: "unauthorized", message: "denied" } });
    await expect(denied).rejects.toMatchObject({ category: "unauthorized" });
    mock.emitFrame(rawFrame("parallel", [], []));
    await expect(parallel).resolves.toMatchObject({ subscriptions: [], grants: [] });
    const next = query("next");
    mock.emitFrame(rawFrame("next", ["turn_failed"], []));
    await expect(next).resolves.toMatchObject({ subscriptions: ["turn_failed"] });
    const late = query("late");
    transport.dispose();
    mock.emitFrame(rawFrame("late", [], []));
    await expect(late).rejects.toMatchObject({ category: "internal_unavailable" });
  });
});

it("IMB-028 文件清单可用性只接受布尔值或缺省", async () => {
  const mock = createMockChannel();
  const transport = new FrameSessionTransport(mock.channel);
  const ready = transport.handshake(createHello());
  mock.emitFrame({ type: "welcome", welcome: createWelcome() });
  await ready;
  const request = (requestId: string, fields: Record<string, unknown>) => {
    const pending = transport.sendCommand(requestId, "workspace_files_list", {
      sessionId: "session-1", changedOnly: false,
    });
    mock.emitFrame({
      type: "command_result", requestId,
      outcome: { status: "ok", response: {
        action: "workspace_files_list",
        data: { sessionId: "session-1", files: [], truncated: false, ...fields },
      } },
    } as unknown as ServerFrame);
    return pending;
  };
  for (const value of [null, "false", 1]) {
    await expect(request(String(value), { changesAvailable: value })).rejects.toMatchObject({
      category: "protocol_incompatible",
    });
  }
  expect((await request("legacy", {})).changesAvailable).toBeUndefined();
  for (const value of [true, false]) {
    expect((await request("valid-" + value, { changesAvailable: value })).changesAvailable).toBe(value);
  }
  transport.dispose();
});

it("IVS-010 页面前缀隔离旧流和迟到退订并保留首帧发送结果", async () => {
  const mock = createMockChannel({ preAuthorizedWelcome: async () => createWelcome() });
  const events: string[] = [];
  const subscribe = async (prefix: string) => {
    const client = new FrameSessionTransport({ ...mock.channel, subscriptionPrefix: prefix });
    await client.handshake(createHello());
    let initial: Promise<void> | undefined;
    const stop = client.subscribeStream<TimelineDelta>("s-1", {
      onFrame: () => events.push(prefix),
      onClose: () => events.push(prefix + "closed"),
      onSubscribeSend: sent => { initial = sent; },
    });
    expect(initial).toBeDefined();
    await initial;
    return { client, stop };
  };
  const old = await subscribe("page1-");
  const current = await subscribe("page2-");
  const frames = mock.sentFrames.filter(f => f.type === "subscribe");
  expect(frames.map(f => f.subscriptionId)).toEqual(["page1-stream-1", "page2-stream-1"]);
  old.stop();
  await Promise.resolve();
  expect(mock.sentFrames.at(-1)).toMatchObject({ type: "unsubscribe", subscriptionId: "page1-stream-1" });
  mock.emitFrame({ type: "subscription_closed", subscriptionId: "page1-stream-1", reason: "stream_ended" });
  expect(events).toEqual([]);
  mock.emitFrame({ type: "subscription_closed", subscriptionId: "page2-stream-1", reason: "stream_ended" });
  expect(events).toEqual(["page2-closed"]);
  current.stop();
  old.client.dispose();
  current.client.dispose();
});

it("IVS-010 旧页状态、增量和退订回执不影响同连接新页的回调或缓存", async () => {
  const mock = createMockChannel({ preAuthorizedWelcome: async () => createWelcome() });
  const events: string[] = [];
  const open = async (page: string) => {
    const client = new FrameSessionTransport({ ...mock.channel, subscriptionPrefix: page + "-" });
    await client.handshake(createHello());
    const close = () => events.push(page + "-closed");
    const stopWatch = client.subscribeWatch("sessions_summary",
      frame => events.push(page + "-watch-" + frame.revision), { onClose: close });
    const stopStream = client.subscribeStream<TimelineDelta>("s-1", {
      onFrame: frame => events.push(page + "-stream-" + frame.stamp.eventSeq), onClose: close,
    });
    const ids = mock.sentFrames.filter(f => f.type === "subscribe").slice(-2).map(f => f.subscriptionId);
    expect(ids).toEqual([page + "-watch-1", page + "-stream-2"]);
    return { client, stopWatch, stopStream };
  };
  const old = await open("old");
  old.stopWatch();
  old.stopStream();
  old.client.dispose();
  const next = await open("next");
  const send = (page: string, revision: number) => {
    mock.emitFrame({ type: "watch_update", subscriptionId: page + "-watch-1", revision,
      state: { topic: "sessions_summary", snapshot: [] } });
    mock.emitFrame({ type: "stream_delta", subscriptionId: page + "-stream-2", frame: {
      streamId: "s-1", stamp: { generation: TEST_GEN, eventSeq: 1, anchorSeq: 1 },
      mergeMode: "append", coalesced: false,
      delta: { itemKey: "item", kind: "assistant_message", turnIndex: 1, isComplete: false,
        textDelta: "x", subagentSessionId: null },
    } });
  };
  send("old", 99);
  for (const id of ["old-watch-1", "old-stream-2"]) {
    mock.emitFrame({ type: "subscription_closed", subscriptionId: id, reason: "unsubscribed" });
  }
  expect(events).toEqual([]);
  expect(next.client.getCachedWatchState("sessions_summary")).toBe(null);
  send("next", 1);
  expect(events).toEqual(["next-watch-1", "next-stream-1"]);
  expect(next.client.getCachedWatchState("sessions_summary")?.revision).toBe(1);
  next.stopWatch();
  next.stopStream();
  next.client.dispose();
});
