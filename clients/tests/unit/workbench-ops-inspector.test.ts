import { describe, expect, it } from "vitest";
import {
  PROTOCOL_VERSION,
  type HostDoctorSummary,
  type ProjectedTimelineItem,
  type TimelineDelta,
  type TimelineGenerationToken,
} from "@auriga/contract-client";
import {
  formatTimelineItemRawJson,
  summarizeTimelineItemInspector,
} from "../../apps/desktop-workbench/src/components/timeline/inspector-helpers.js";
import {
  DEFAULT_PREWARM_COOLDOWN_MS,
  DEFAULT_WORKSPACE_PRESETS,
  WORKSPACE_PRESETS_STORAGE_KEY,
  addWorkspacePreset,
  buildPrewarmScopeKey,
  buildTerminalRestoreCommand,
  formatDoctorReportText,
  loadWorkspacePresets,
  removeWorkspacePreset,
  saveWorkspacePresets,
  shouldTriggerSessionPrewarm,
  validateBackupOutputPath,
  validateDoctorRedaction,
  type StoragePort,
} from "../../apps/desktop-workbench/src/workbench/ops-helpers.js";
import { createMockWorkbenchTransport } from "../../apps/desktop-workbench/src/workbench/mock-transport.js";
import { createDesktopBridgePort } from "../../apps/desktop-workbench/src/workbench/platform-port.js";

function makeHello() {
  return {
    protocolVersion: PROTOCOL_VERSION,
    productVersion: "0.1.0",
    clientKind: "local_workbench" as const,
    features: ["cursor_stream", "sessions_summary"],
  };
}

describe("WKBN-007~009 纯 TS 运维/检查器辅助与 Mock 权限裁剪矩阵", () => {
  it("inspector-helpers 稳定输出只读 JSON 并统计字段", () => {
    const item: ProjectedTimelineItem = {
      itemKey: "item-xss",
      anchorSeq: 12,
      lastItemEventSeq: 18,
      turnIndex: 2,
      kind: "assistant_message",
      isComplete: true,
      text: '<script>window.__aurigaXss=1</script>',
      subagentSessionId: null,
      delegation: null,
      approvalCard: null,
      promptStatus: null,
      fileDiff: null,
      turnUsage: null,
      compactedAtMs: null,
      payloadRawBytes: null,
      planChecklist: null,
      elicitationCard: null,
    };
    const jsonText = formatTimelineItemRawJson(item);
    const parsed = JSON.parse(jsonText) as Record<string, unknown>;
    expect(parsed.itemKey).toBe("item-xss");
    expect(parsed.anchorSeq).toBe(12);
    expect(parsed.text).toBe('<script>window.__aurigaXss=1</script>');

    const summary = summarizeTimelineItemInspector(item);
    expect(summary.key).toBe("item-xss");
    expect(summary.fieldCount).toBe(7);
  });

  it("ops-helpers 支持工作区预设持久化、去重与无 storage 优雅降级", () => {
    expect(loadWorkspacePresets(null)).toEqual(DEFAULT_WORKSPACE_PRESETS);

    const backing = new Map<string, string>();
    const memStorage: StoragePort = {
      getItem: (k) => backing.get(k) ?? null,
      setItem: (k, v) => {
        backing.set(k, v);
      },
    };
    const added = addWorkspacePreset(DEFAULT_WORKSPACE_PRESETS, {
      label: "Custom Repo",
      workspacePath: "D:/Workspace/Custom",
      harnessId: "codex",
    });
    expect(added.ok).toBe(true);
    if (added.ok) {
      expect(saveWorkspacePresets(memStorage, added.presets)).toBe(true);
      expect(backing.has(WORKSPACE_PRESETS_STORAGE_KEY)).toBe(true);
      expect(loadWorkspacePresets(memStorage)).toEqual(added.presets);

      const dup = addWorkspacePreset(added.presets, {
        workspacePath: "D:\\Workspace\\Custom\\",
        harnessId: "CODEX",
      });
      expect(dup.ok).toBe(false);

      const removed = removeWorkspacePreset(added.presets, added.added.id);
      expect(removed).toEqual(DEFAULT_WORKSPACE_PRESETS);
    }

    const throwingStorage: StoragePort = {
      getItem: () => "{bad-json",
      setItem: () => {
        throw new Error("quota exceeded");
      },
    };
    expect(loadWorkspacePresets(throwingStorage)).toEqual(DEFAULT_WORKSPACE_PRESETS);
    expect(saveWorkspacePresets(throwingStorage, DEFAULT_WORKSPACE_PRESETS)).toBe(false);
  });

  it("ops-helpers 严格核验脱敏诊断、备份路径与终端恢复指引", () => {
    const cleanDoc: HostDoctorSummary = {
      os: "windows",
      arch: "x86_64",
      dataDirOk: true,
      pathEntriesCount: 9,
      keyringAvailable: true,
      keyProtection: "os_protected_user_store",
      keyDegraded: false,
      trustTamperedCount: 0,
    };
    expect(validateDoctorRedaction(cleanDoc)).toEqual([]);
    expect(formatDoctorReportText(cleanDoc)).toContain("PATH Entries: 9");

    const dirtyDoc = {
      ...cleanDoc,
      apiKey: "sk-secret1234567890",
    } as unknown as HostDoctorSummary;
    expect(validateDoctorRedaction(dirtyDoc).length).toBeGreaterThan(0);

    expect(validateBackupOutputPath("   ").ok).toBe(false);
    expect(validateBackupOutputPath("D:/backups/").ok).toBe(false);
    expect(validateBackupOutputPath("D:/backups/node.auribak")).toEqual({
      ok: true,
      cleanPath: "D:/backups/node.auribak",
    });
    expect(buildTerminalRestoreCommand('D:/backups/my "node".auribak')).toBe(
      'auri backup restore --input "D:/backups/my \\"node\\".auribak"',
    );

    const docWithHarnesses: HostDoctorSummary = {
      ...cleanDoc,
      harnesses: [
        {
          harnessId: "agy",
          enabled: true,
          binaryFound: true,
          binaryPath: "C:/Program Files/Antigravity/agy.exe",
          acpProbeOk: true,
          versionSummary: "agy 2.4",
          maxConcurrentProcesses: 2,
          activeProcesses: 0,
          circuitState: "closed",
          circuitReason: "none",
          circuitOpenedAtMs: null,
          deploymentAdvisory: "local_single_tenant",
          guardrailNotice: "本机单租户 BYO-CLI 正常模式",
        },
      ],
    };
    expect(validateDoctorRedaction(docWithHarnesses)).toEqual([]);
    expect(formatDoctorReportText(docWithHarnesses)).toContain("Harness[agy]");

    const dirtyNestedDoc = {
      ...cleanDoc,
      harnesses: [
        {
          ...(docWithHarnesses.harnesses ?? [])[0],
          binaryPath: "Bearer secret_jwt_token_should_not_pass",
          extraLeakField: "leak",
        },
      ],
    } as unknown as HostDoctorSummary;
    expect(validateDoctorRedaction(dirtyNestedDoc).length).toBe(2);
  });

  it("MockWorkbenchTransport 严格按 app/mod.rs 对齐四类 grantedScope 权限矩阵", async () => {
    const adminMock = createMockWorkbenchTransport("local_admin");
    await adminMock.transport.handshake(makeHello());
    await expect(adminMock.transport.sendCommand("r1", "host_status", {})).resolves.toMatchObject({
      nodeId: "auriga-preview",
    });
    await expect(
      adminMock.transport.sendCommand("r2", "session_list", { includeArchived: false }),
    ).rejects.toMatchObject({ category: "unauthorized" });
    await expect(
      adminMock.transport.sendCommand("r3", "external_sessions_list", {
        workspacePath: "D:/Workspace/Auriga",
        harnessId: "codex",
        cursor: null,
      }),
    ).rejects.toMatchObject({ category: "unauthorized" });

    const remoteMock = createMockWorkbenchTransport("remote_client");
    await remoteMock.transport.handshake(makeHello());
    await expect(remoteMock.transport.sendCommand("rc1", "host_status", {})).rejects.toMatchObject({
      category: "unauthorized",
    });
    await expect(remoteMock.transport.sendCommand("rc2", "host_doctor", {})).rejects.toMatchObject({
      category: "unauthorized",
    });
    await expect(
      remoteMock.transport.sendCommand("rc3", "external_sessions_list", {
        workspacePath: "D:/Workspace/Auriga",
        harnessId: "codex",
        cursor: null,
      }),
    ).resolves.toMatchObject({ nextCursor: "ext-page-2" });

    const notifierMock = createMockWorkbenchTransport("remote_notifier");
    await notifierMock.transport.handshake(makeHello());
    await expect(notifierMock.transport.sendCommand("rn1", "host_status", {})).rejects.toMatchObject({
      category: "unauthorized",
    });
    await expect(
      notifierMock.transport.sendCommand("rn2", "session_list", { includeArchived: false }),
    ).rejects.toMatchObject({ category: "unauthorized" });

    // WKBN-016: 本地 Harness 配置与熔断重置仅限 local_owner/local_admin
    const ownerMock = createMockWorkbenchTransport("local_owner");
    await ownerMock.transport.handshake(makeHello());
    const listed = await ownerMock.transport.sendCommand("lo1", "harness_config_list", {});
    expect(listed.harnesses.map((h) => h.harnessId)).toEqual(["codex", "pi", "agy"]);
    const clampedAgy = await ownerMock.transport.sendCommand("lo2", "harness_config_update", {
      harnessId: "agy",
      enabled: true,
      customProgram: "D:/Custom/agy.exe",
      maxConcurrentProcesses: 99,
    });
    expect(clampedAgy.maxConcurrentProcesses).toBe(3);
    await expect(
      ownerMock.transport.sendCommand("lo3", "harness_config_update", {
        harnessId: "agy",
        enabled: true,
        customProgram: "D:/Custom/agy.cmd",
        maxConcurrentProcesses: 2,
      }),
    ).rejects.toMatchObject({ category: "invalid_request" });
    await expect(
      adminMock.transport.sendCommand("ad-rst", "harness_circuit_reset", { harnessId: "agy" }),
    ).resolves.toMatchObject({ harnessId: "agy", circuitState: "closed" });
    await expect(
      remoteMock.transport.sendCommand("rc-hc", "harness_config_list", {}),
    ).rejects.toMatchObject({ category: "unauthorized" });
    await expect(
      notifierMock.transport.sendCommand("rn-hr", "harness_circuit_reset", { harnessId: "agy" }),
    ).rejects.toMatchObject({ category: "unauthorized" });
  });

  it("MockHostTestHandle.createBridgeTestControl 与 createTransport 复用共享状态并支持重连失败重试", async () => {
    const mock = createMockWorkbenchTransport("local_owner");
    const bridge = createDesktopBridgePort(() => "tauri-windows", mock.host.createBridgeTestControl());

    const guardCalls: number[] = [];
    const disconnectReasons: string[] = [];
    const unsubGuard = await bridge.onCloseGuardActive((s) => {
      guardCalls.push(s.activeRuns);
    });
    const unsubDisc = await bridge.onHostDisconnected((reason) => {
      disconnectReasons.push(reason);
    });

    mock.host.triggerCloseGuardWarning({ activeRuns: 2, pendingApprovals: 1, shouldWarn: true });
    expect(guardCalls).toEqual([2]);

    await bridge.confirmCloseWindow();
    expect(mock.host.getConfirmCloseWindowCalls()).toBe(1);

    mock.host.triggerHostDisconnect("daemon stopped");
    expect(disconnectReasons).toEqual(["daemon stopped"]);

    mock.host.setNextReconnectOutcome({ ok: false, message: "host.lock 被占用" });
    await expect(bridge.reconnectHost()).rejects.toThrow("host.lock");
    expect(mock.host.getReconnectHostCalls()).toBe(1);

    mock.host.setNextReconnectOutcome({ ok: true });
    const boot = await bridge.reconnectHost();
    expect(boot.connected).toBe(true);
    expect(mock.host.getReconnectHostCalls()).toBe(2);

    const rebuiltTransport = mock.host.createTransport();
    const welcome = await rebuiltTransport.handshake({
      ...makeHello(),
      productVersion: "0.1.0",
    });
    expect(welcome.nodeId).toBe("auriga-preview");
    const status = await rebuiltTransport.sendCommand("post-rec-1", "host_status", {});
    expect(status.nodeId).toBe("auriga-preview");
    expect(
      mock.host.getCommandCalls().some((c) => c.requestId === "post-rec-1"),
    ).toBe(true);
    expect("generation" in ({ generation: "g" as TimelineGenerationToken })).toBe(true);

    unsubGuard();
    unsubDisc();
  });

  it("WKBN-015 纯逻辑预热防抖、权限/运行态/程序聚焦门禁与冷却清理", () => {
    expect(buildPrewarmScopeKey("", "s1")).toBeNull();
    expect(buildPrewarmScopeKey("node-1", "   ")).toBeNull();
    const keyLocal = buildPrewarmScopeKey("node-local", "sess-beta");
    const keyRemote = buildPrewarmScopeKey("node-remote", "sess-beta");
    expect(keyLocal).not.toBeNull();
    expect(keyLocal).not.toBe(keyRemote);

    const inFlightKeys = new Set<string>();
    const warmedAtByKey = new Map<string, number>();
    const base = {
      nodeId: "node-local",
      sessionId: "sess-beta",
      connected: true,
      canWrite: true,
      isRunning: false,
      isUserInitiatedFocus: true,
      suppressFocusPrewarm: false,
      prevDraftText: "",
      nextDraftText: "",
      inFlightKeys,
      warmedAtByKey,
      nowMs: 10_000,
    };

    // 1. post_create 放行，无权/断连/运行中全拦截。
    expect(shouldTriggerSessionPrewarm({ ...base, trigger: "post_create" })).toBe(true);
    expect(shouldTriggerSessionPrewarm({ ...base, trigger: "post_create", canWrite: false })).toBe(
      false,
    );
    expect(shouldTriggerSessionPrewarm({ ...base, trigger: "post_create", connected: false })).toBe(
      false,
    );
    expect(shouldTriggerSessionPrewarm({ ...base, trigger: "post_create", isRunning: true })).toBe(
      false,
    );

    // 2. composer_focus 仅在用户主动手势且未抑制时放行。
    expect(shouldTriggerSessionPrewarm({ ...base, trigger: "composer_focus" })).toBe(true);
    expect(
      shouldTriggerSessionPrewarm({
        ...base,
        trigger: "composer_focus",
        isUserInitiatedFocus: false,
      }),
    ).toBe(false);
    expect(
      shouldTriggerSessionPrewarm({
        ...base,
        trigger: "composer_focus",
        suppressFocusPrewarm: true,
      }),
    ).toBe(false);

    // 3. composer_first_input 严格校验 trim() 空白边界。
    expect(
      shouldTriggerSessionPrewarm({
        ...base,
        trigger: "composer_first_input",
        prevDraftText: "   ",
        nextDraftText: "    ",
      }),
    ).toBe(false);
    expect(
      shouldTriggerSessionPrewarm({
        ...base,
        trigger: "composer_first_input",
        prevDraftText: "   ",
        nextDraftText: " a",
      }),
    ).toBe(true);
    expect(
      shouldTriggerSessionPrewarm({
        ...base,
        trigger: "composer_first_input",
        prevDraftText: "a",
        nextDraftText: "ab",
      }),
    ).toBe(false);

    // 4. 在途去重、冷却防重及清理后可重新触发。
    if (!keyLocal) throw new Error("unreachable");
    inFlightKeys.add(keyLocal);
    expect(shouldTriggerSessionPrewarm({ ...base, trigger: "composer_focus" })).toBe(false);
    inFlightKeys.delete(keyLocal);

    warmedAtByKey.set(keyLocal, 10_000);
    expect(
      shouldTriggerSessionPrewarm({
        ...base,
        trigger: "composer_focus",
        nowMs: 10_000 + DEFAULT_PREWARM_COOLDOWN_MS - 1,
      }),
    ).toBe(false);
    expect(
      shouldTriggerSessionPrewarm({
        ...base,
        trigger: "composer_focus",
        nowMs: 10_000 + DEFAULT_PREWARM_COOLDOWN_MS,
      }),
    ).toBe(true);

    // 失败/断连/删除清理后立即解除冷却限制。
    warmedAtByKey.delete(keyLocal);
    expect(
      shouldTriggerSessionPrewarm({
        ...base,
        trigger: "composer_focus",
        nowMs: 10_005,
      }),
    ).toBe(true);
  });

  it("WKBN-015 mock-transport 支持 session_prewarm 鉴权、帧序追踪、alreadyWarm 与延迟/失败注入", async () => {
    const adminMock = createMockWorkbenchTransport("local_admin");
    await adminMock.transport.handshake(makeHello());
    await expect(
      adminMock.transport.sendCommand("adm-pw", "session_prewarm", { sessionId: "sess-beta" }),
    ).rejects.toMatchObject({ category: "unauthorized" });

    const ownerMock = createMockWorkbenchTransport("local_owner");
    await ownerMock.transport.handshake(makeHello());
    const unsub = ownerMock.transport.subscribeStream("sess-beta", {
      onFrame: () => {},
    });
    const coldRes = await ownerMock.transport.sendCommand("ow-pw-1", "session_prewarm", {
      sessionId: "sess-beta",
    });
    expect(coldRes.alreadyWarm).toBe(false);
    expect(ownerMock.host.getSpawnedProcessCount()).toBe(1);
    expect(ownerMock.host.getFrameTrace()).toEqual([
      "subscribe:cursor_stream:sess-beta",
      "command:session_prewarm",
    ]);

    ownerMock.host.setPrewarmOptions({ alreadyWarm: true, delayMs: 25 });
    const warmRes = await ownerMock.transport.sendCommand("ow-pw-2", "session_prewarm", {
      sessionId: "sess-beta",
    });
    expect(warmRes.alreadyWarm).toBe(true);
    expect(ownerMock.host.getSpawnedProcessCount()).toBe(1);

    ownerMock.host.setPrewarmOptions({ delayMs: 0, failNext: true });
    await expect(
      ownerMock.transport.sendCommand("ow-pw-3", "session_prewarm", { sessionId: "sess-beta" }),
    ).rejects.toMatchObject({ category: "internal_unavailable" });

    // 验证 sess-beta 具备多页冷历史夹具（Turn 1 最新页 + Turn 0 更早页）。
    const page1 = await ownerMock.transport.sendCommand("hist-beta-1", "session_history_page", {
      sessionId: "sess-beta",
      generation: null,
      subagentSessionId: null,
      direction: "backward_from_latest",
      cursorTurn: null,
      turnsPerPage: 10,
    });
    expect(page1.nextCursorTurn).toBe(0);
    const page0 = await ownerMock.transport.sendCommand("hist-beta-0", "session_history_page", {
      sessionId: "sess-beta",
      generation: page1.generation,
      subagentSessionId: null,
      direction: "backward_from_latest",
      cursorTurn: 0,
      turnsPerPage: 10,
    });
    expect(page0.items[0]?.itemKey).toBe("beta-older-0");
    unsub();
  });

  it("MOCK-282: 运行中排队提示词暂缓上墙并在 session_cancel 后 FIFO 留痕 cancelled_queued 与写入历史", async () => {
    const ownerMock = createMockWorkbenchTransport("local_owner");
    await ownerMock.transport.handshake(makeHello());

    const liveFrames: Array<{ readonly itemKey: string; readonly textDelta: string | null; readonly promptStatus: string | null }> = [];
    const unsub = ownerMock.transport.subscribeStream<TimelineDelta>("sess-alpha", {
      onFrame(frame) {
        liveFrames.push({
          itemKey: frame.delta.itemKey,
          textDelta: frame.delta.textDelta,
          promptStatus: frame.delta.promptStatus ?? null,
        });
      },
    });

    await ownerMock.transport.sendCommand("lead-1", "session_prompt", {
      sessionId: "sess-alpha",
      text: "active-lead-prompt",
      attachmentBlobIds: [],
    });
    liveFrames.length = 0;
    await ownerMock.transport.sendCommand("q-1", "session_prompt", {
      sessionId: "sess-alpha",
      text: "queued-first-prompt",
      attachmentBlobIds: [],
    });
    await ownerMock.transport.sendCommand("q-2", "session_prompt", {
      sessionId: "sess-alpha",
      text: "queued-second-prompt",
      attachmentBlobIds: [],
    });
    // sess-alpha 处于运行中，排队阶段严禁提前发射 user_prompt 增量。
    expect(liveFrames).toHaveLength(0);

    await ownerMock.transport.sendCommand("cancel-q", "session_cancel", {
      sessionId: "sess-alpha",
    });
    expect(liveFrames).toHaveLength(2);
    expect(liveFrames[0]?.textDelta).toBe("queued-first-prompt");
    expect(liveFrames[0]?.promptStatus).toBe("cancelled_queued");
    expect(liveFrames[1]?.textDelta).toBe("queued-second-prompt");
    expect(liveFrames[1]?.promptStatus).toBe("cancelled_queued");

    const page = await ownerMock.transport.sendCommand("hist-after-cancel", "session_history_page", {
      sessionId: "sess-alpha",
      generation: null,
      subagentSessionId: null,
      direction: "backward_from_latest",
      cursorTurn: null,
      turnsPerPage: 10,
    });
    const cancelledItems = page.items.filter((it) => it.promptStatus === "cancelled_queued");
    expect(cancelledItems.map((it) => it.text)).toEqual([
      "queued-first-prompt",
      "queued-second-prompt",
    ]);
    unsub();
  });
});
