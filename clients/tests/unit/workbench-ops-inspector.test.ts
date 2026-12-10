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
import * as opsHelpers from "../../apps/desktop-workbench/src/workbench/ops-helpers.js";
import {
  NODE_RECENT_WORKSPACES_STORAGE_KEY,
  buildTerminalRestoreCommand,
  formatDoctorReportText,
  loadNodeRecentWorkspaces,
  recordNodeRecentWorkspace,
  saveNodeRecentWorkspaces,
  validateBackupOutputPath,
  validateDoctorRedaction,
  type StoragePort,
} from "../../apps/desktop-workbench/src/workbench/ops-helpers.js";
import {
  buildDirectoryBreadcrumbs,
  filterDirectoryEntries,
  normalizeCreateDirectoryErrorMessage,
  normalizeDirectoryErrorMessage,
  validateNewDirectoryName,
} from "../../apps/desktop-workbench/src/workbench/modals/directory-browser-model.js";
import { createMockWorkbenchTransport } from "../../apps/desktop-workbench/src/workbench/mock-transport.js";
import { createDesktopBridgePort } from "../../apps/desktop-workbench/src/workbench/platform-port.js";
import { createTauriRemoteNodeChannel } from "../../apps/desktop-workbench/src/workbench/tauri-transport.js";
import { ContractCommandError, FrameSessionTransport } from "@auriga/contract-client";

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
      createdAtMs: null,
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

    // 补齐全部结构化扩展字段序列化与计数
    const richItem: ProjectedTimelineItem = {
      ...item,
      itemKey: "item-rich",
      kind: "file_diff",
      promptStatus: "committed",
      fileDiff: {
        title: "修改文件",
        summary: "1 file changed",
        files: [{ path: "src/app.ts", changeKind: "modified", diffText: "@@ -1 +1 @@\n-a\n+b" }],
      },
      turnUsage: {
        inputTokens: 120,
        outputTokens: 45,
        totalTokens: 165,
        cachedInputTokens: 32,
        reasoningOutputTokens: 10,
      },
      planChecklist: {
        title: "任务列表",
        items: [{ id: "1", text: "完成修复", status: "completed" }],
      },
      elicitationCard: {
        elicitationId: "el-1",
        prompt: "请选择环境",
        status: "pending",
        mode: "single_select",
        options: [{ id: "dev", label: "开发", description: null }],
        selectedIds: [],
        freeText: null,
        submittedAtMs: null,
      },
      compactedAtMs: 1_765_000_000_000,
      createdAtMs: 1_765_000_000_100,
      payloadRawBytes: 512,
    };
    const richParsed = JSON.parse(formatTimelineItemRawJson(richItem)) as Record<string, unknown>;
    expect(richParsed.promptStatus).toBe("committed");
    expect((richParsed.fileDiff as Record<string, unknown>).title).toBe("修改文件");
    expect((richParsed.turnUsage as Record<string, unknown>).totalTokens).toBe(165);
    expect((richParsed.planChecklist as Record<string, unknown>).title).toBe("任务列表");
    expect((richParsed.elicitationCard as Record<string, unknown>).elicitationId).toBe("el-1");
    expect(richParsed.compactedAtMs).toBe(1_765_000_000_000);
    expect(richParsed.createdAtMs).toBe(1_765_000_000_100);
    expect(richParsed.payloadRawBytes).toBe(512);
    expect(summarizeTimelineItemInspector(richItem).fieldCount).toBe(15);
  });

  it("Issue #402: ops-helpers 已彻底清理冗余工作区预设导出", () => {
    expect("DEFAULT_WORKSPACE_PRESETS" in opsHelpers).toBe(false);
    expect("WORKSPACE_PRESETS_STORAGE_KEY" in opsHelpers).toBe(false);
    expect("loadWorkspacePresets" in opsHelpers).toBe(false);
    expect("saveWorkspacePresets" in opsHelpers).toBe(false);
    expect("addWorkspacePreset" in opsHelpers).toBe(false);
    expect("removeWorkspacePreset" in opsHelpers).toBe(false);
  });

  it("Issue #362: 按 nodeId 严格隔离近期工作区记录、置顶去重、截断及异常存储降级", () => {
    expect(loadNodeRecentWorkspaces(null)).toEqual({});

    let map = recordNodeRecentWorkspace({}, "local-1", "D:\\Workspace\\Auriga", 3);
    map = recordNodeRecentWorkspace(map, "remote-gpu-1", "/srv/gpu-train", 3);
    map = recordNodeRecentWorkspace(map, "remote-gpu-1", "/srv/eval", 3);
    map = recordNodeRecentWorkspace(map, "remote-gpu-1", "/srv/gpu-train/", 3);
    map = recordNodeRecentWorkspace(map, "remote-gpu-1", "/srv/data", 3);
    map = recordNodeRecentWorkspace(map, "remote-gpu-1", "/srv/fourth", 3);

    expect(map["local-1"]).toEqual(["D:\\Workspace\\Auriga"]);
    // 去重时保留最新置顶顺序并受 maxPerNode=3 上限截断，不污染其他 nodeId
    expect(map["remote-gpu-1"]).toEqual(["/srv/fourth", "/srv/data", "/srv/gpu-train/"]);

    // 空节点或空路径忽略
    expect(recordNodeRecentWorkspace(map, "  ", "/tmp/x")).toEqual(map);
    expect(recordNodeRecentWorkspace(map, "local-1", "   ")).toEqual(map);

    const backing = new Map<string, string>();
    const memStorage: StoragePort = {
      getItem: (k) => backing.get(k) ?? null,
      setItem: (k, v) => {
        backing.set(k, v);
      },
    };
    expect(saveNodeRecentWorkspaces(memStorage, map)).toBe(true);
    expect(backing.has(NODE_RECENT_WORKSPACES_STORAGE_KEY)).toBe(true);
    expect(loadNodeRecentWorkspaces(memStorage)).toEqual(map);

    const brokenStorage: StoragePort = {
      getItem: () => '["invalid"]',
      setItem: () => {
        throw new Error("denied");
      },
    };
    expect(loadNodeRecentWorkspaces(brokenStorage)).toEqual({});
    expect(saveNodeRecentWorkspaces(brokenStorage, map)).toBe(false);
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
      effectiveLogLevel: "info",
      logLevelElevated: false,
    };
    expect(validateDoctorRedaction(cleanDoc)).toEqual([]);
    expect(formatDoctorReportText(cleanDoc)).toContain("PATH Entries: 9");
    expect(formatDoctorReportText(cleanDoc)).toContain("Log Level: info");

    const elevatedDoc: HostDoctorSummary = {
      ...cleanDoc,
      effectiveLogLevel: "debug",
      logLevelElevated: true,
    };
    expect(validateDoctorRedaction(elevatedDoc)).toEqual([]);
    expect(formatDoctorReportText(elevatedDoc)).toContain("Log Level: debug (elevated)");

    const rawLogLeakDoc = {
      ...cleanDoc,
      effectiveLogLevel: "auriga_host=debug,sk-secret",
    } as unknown as HostDoctorSummary;
    expect(validateDoctorRedaction(rawLogLeakDoc).length).toBeGreaterThan(0);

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
        },
      ],
    };
    expect(validateDoctorRedaction(docWithHarnesses)).toEqual([]);
    const formattedReport = formatDoctorReportText(docWithHarnesses);
    expect(formattedReport).toContain("Harness[agy]: enabled=true found=true");
    expect(formattedReport).toContain("path=C:/Program Files/Antigravity/agy.exe");
    expect(formattedReport).toContain("version=agy 2.4");
    expect(formattedReport).not.toContain("concurrency=");
    expect(formattedReport).not.toContain("circuit=");
    expect(formattedReport).not.toContain("advisory=");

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

    // WKBN-016 / Issue #350: harness_config_list 对 local_owner 返回完整路径，对 remote_client 脱敏路径，对 remote_notifier 拒绝；harness_config_update 仅限本机管理
    const ownerMock = createMockWorkbenchTransport("local_owner");
    await ownerMock.transport.handshake(makeHello());
    const listed = await ownerMock.transport.sendCommand("lo1", "harness_config_list", {});
    expect(listed.harnesses.map((h) => h.harnessId)).toEqual(["codex", "pi", "agy"]);
    expect(listed.harnesses.find((h) => h.harnessId === "codex")?.detectedProgram).toBe(
      "D:/Tools/codex.exe",
    );
    const updatedAgy = await ownerMock.transport.sendCommand("lo2", "harness_config_update", {
      harnessId: "agy",
      enabled: true,
      customProgram: "D:/Custom/agy.exe",
      defaultPermissionMode: "auto-edit",
    });
    expect(updatedAgy.customProgram).toBe("D:/Custom/agy.exe");
    expect(updatedAgy.defaultPermissionMode).toBe("auto-edit");
    await expect(
      ownerMock.transport.sendCommand("lo3", "harness_config_update", {
        harnessId: "agy",
        enabled: true,
        customProgram: "D:/Custom/agy.cmd",
      }),
    ).rejects.toMatchObject({ category: "invalid_request" });
    await expect(
      ownerMock.transport.sendCommand("lo4", "harness_config_update", {
        harnessId: "codex",
        enabled: true,
        customProgram: null,
        defaultPermissionMode: "nonexistent-mode",
      }),
    ).rejects.toMatchObject({ category: "invalid_request" });
    await expect(
      ownerMock.transport.sendCommand("lo5", "harness_config_update", {
        harnessId: "pi",
        enabled: true,
        customProgram: null,
        defaultPermissionMode: "read-only",
      }),
    ).rejects.toMatchObject({ category: "invalid_request" });

    const ownerListedAfter = await ownerMock.transport.sendCommand(
      "lo6",
      "harness_config_list",
      {},
    );
    expect(
      ownerListedAfter.harnesses.find((h) => h.harnessId === "agy")?.defaultPermissionMode,
    ).toBe("auto-edit");

    const remoteListed = await remoteMock.transport.sendCommand("rc-hc", "harness_config_list", {});
    expect(remoteListed.harnesses.map((h) => h.harnessId)).toEqual(["codex", "pi", "agy"]);
    for (const item of remoteListed.harnesses) {
      expect(item.customProgram).toBeNull();
      expect(item.detectedProgram).toBeNull();
      expect(typeof item.enabled).toBe("boolean");
      expect(item.capabilities.models.length).toBeGreaterThan(0);
      expect(item.defaultPermissionMode).toBeNull();
    }

    await expect(
      notifierMock.transport.sendCommand("rn-hc", "harness_config_list", {}),
    ).rejects.toMatchObject({ category: "unauthorized" });
    await expect(
      remoteMock.transport.sendCommand("rc-hu", "harness_config_update", {
        harnessId: "agy",
        enabled: false,
        customProgram: null,
      }),
    ).rejects.toMatchObject({ category: "unauthorized" });
    await expect(
      notifierMock.transport.sendCommand("rn-hr", "harness_config_update", {
        harnessId: "agy",
        enabled: false,
        customProgram: null,
      }),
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

  it("mock-transport 支持历史分页夹具", async () => {
    const ownerMock = createMockWorkbenchTransport("local_owner");
    await ownerMock.transport.handshake(makeHello());
    const unsub = ownerMock.transport.subscribeStream("sess-beta", {
      onFrame: () => {},
    });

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
    const unsub = ownerMock.transport.subscribeStream<TimelineDelta>("sess-beta", {
      onFrame(frame) {
        liveFrames.push({
          itemKey: frame.delta.itemKey,
          textDelta: frame.delta.textDelta,
          promptStatus: frame.delta.promptStatus ?? null,
        });
      },
    });

    await ownerMock.transport.sendCommand("lead-1", "session_prompt", {
      sessionId: "sess-beta",
      text: "active-lead-prompt",
      attachmentBlobIds: [],
    });
    liveFrames.length = 0;
    await ownerMock.transport.sendCommand("q-1", "session_prompt", {
      sessionId: "sess-beta",
      text: "queued-first-prompt",
      attachmentBlobIds: [],
    });
    await ownerMock.transport.sendCommand("q-2", "session_prompt", {
      sessionId: "sess-beta",
      text: "queued-second-prompt",
      attachmentBlobIds: [],
    });
    // sess-beta 处于运行中，排队阶段严禁提前发射 user_prompt 增量。
    expect(liveFrames).toHaveLength(0);

    await ownerMock.transport.sendCommand("cancel-q", "session_cancel", {
      sessionId: "sess-beta",
    });
    expect(liveFrames).toHaveLength(2);
    expect(liveFrames[0]?.textDelta).toBe("queued-first-prompt");
    expect(liveFrames[0]?.promptStatus).toBe("cancelled_queued");
    expect(liveFrames[1]?.textDelta).toBe("queued-second-prompt");
    expect(liveFrames[1]?.promptStatus).toBe("cancelled_queued");

    const page = await ownerMock.transport.sendCommand("hist-after-cancel", "session_history_page", {
      sessionId: "sess-beta",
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

  it("MOCK-396: 存在待决提问或审批门禁且后台未运行时拒绝 session_prompt", async () => {
    const ownerMock = createMockWorkbenchTransport("local_owner");
    await ownerMock.transport.handshake(makeHello());

    const liveFrames: Array<{ readonly itemKey: string; readonly kind: string }> = [];
    const unsub = ownerMock.transport.subscribeStream<TimelineDelta>("sess-alpha", {
      onFrame(frame) {
        liveFrames.push({
          itemKey: frame.delta.itemKey,
          kind: frame.delta.kind,
        });
      },
    });

    await expect(
      ownerMock.transport.sendCommand("gate-prompt", "session_prompt", {
        sessionId: "sess-alpha",
        text: "bypass pending gate",
        attachmentBlobIds: [],
      }),
    ).rejects.toMatchObject({ category: "invalid_request" });

    const listAfter = await ownerMock.transport.sendCommand("list-after-gate", "session_list", {
      includeArchived: false,
    });
    const alphaAfter = listAfter.sessions.find((s) => s.sessionId === "sess-alpha");
    expect(alphaAfter?.isRunning).toBe(false);
    expect(alphaAfter?.queuedInputs).toBe(0);
    expect(liveFrames).toHaveLength(0);
    unsub();
  });

  it("directory-browser-model 正确解析 Windows/UNC/POSIX 面包屑、过滤列表与脱敏错误", () => {
    expect(buildDirectoryBreadcrumbs("")).toEqual([]);
    expect(buildDirectoryBreadcrumbs("C:\\Users\\jack\\Projects")).toEqual([
      { label: "C:", path: "C:\\" },
      { label: "Users", path: "C:\\Users" },
      { label: "jack", path: "C:\\Users\\jack" },
      { label: "Projects", path: "C:\\Users\\jack\\Projects" },
    ]);
    expect(buildDirectoryBreadcrumbs("D:/Workspace/Auriga")).toEqual([
      { label: "D:", path: "D:/" },
      { label: "Workspace", path: "D:/Workspace" },
      { label: "Auriga", path: "D:/Workspace/Auriga" },
    ]);
    expect(buildDirectoryBreadcrumbs("\\\\server\\share\\repos")).toEqual([
      { label: "\\\\server\\share", path: "\\\\server\\share" },
      { label: "repos", path: "\\\\server\\share\\repos" },
    ]);
    expect(buildDirectoryBreadcrumbs("/home/alice/work")).toEqual([
      { label: "/", path: "/" },
      { label: "home", path: "/home" },
      { label: "alice", path: "/home/alice" },
      { label: "work", path: "/home/alice/work" },
    ]);

    const filtered = filterDirectoryEntries(
      [
        { name: "Auriga", path: "/a", isGitRepo: true },
        { name: "Docs", path: "/d", isGitRepo: false },
      ],
      "aur",
    );
    expect(filtered).toEqual([{ name: "Auriga", path: "/a", isGitRepo: true }]);

    expect(
      normalizeDirectoryErrorMessage(
        new ContractCommandError("unauthorized", "req-1", "host_list_directories", "denied"),
      ),
    ).toContain("无权浏览");
    expect(
      normalizeDirectoryErrorMessage(
        new ContractCommandError("invalid_request", "req-2", "host_list_directories", "missing"),
      ),
    ).toContain("不存在");
  });

  it("mock-transport 放行 local_owner/remote_client 目录浏览并拒绝 remote_notifier", async () => {
    const ownerMock = createMockWorkbenchTransport("local_owner");
    await ownerMock.transport.handshake(makeHello());

    const homeRes = await ownerMock.transport.sendCommand("dir-1", "host_list_directories", {
      path: null,
    });
    expect(homeRes.currentPath).toBe("C:/Users/mock");
    expect(homeRes.roots).toEqual(["C:/", "D:/"]);

    const tildeRes = await ownerMock.transport.sendCommand("dir-2", "host_list_directories", {
      path: "~/projects",
    });
    expect(tildeRes.currentPath).toBe("C:/Users/mock/projects");
    expect(tildeRes.entries.find((e) => e.name === "Auriga")?.isGitRepo).toBe(true);

    const notifierMock = createMockWorkbenchTransport("remote_notifier");
    await notifierMock.transport.handshake({
      ...makeHello(),
      clientKind: "remote_notifier_relay",
    });
    await expect(
      notifierMock.transport.sendCommand("dir-denied", "host_list_directories", { path: null }),
    ).rejects.toMatchObject({ category: "unauthorized" });
  });

  it("validateNewDirectoryName、normalizeCreateDirectoryErrorMessage 与 mock-transport 创建目录权限及冲突闭环", async () => {
    expect(validateNewDirectoryName("new-app")).toBeNull();
    expect(validateNewDirectoryName("中文_项目.v2")).toBeNull();
    expect(validateNewDirectoryName(".auriga")).toBeNull();

    for (const invalid of [
      "",
      "   ",
      ".",
      "..",
      "nested/child",
      "nested\\child",
      "bad\0name",
      "bad\nname",
      "bad:ads",
      "bad<name",
      "bad>name",
      'bad"quote',
      "bad|pipe",
      "bad?q",
      "bad*star",
      "trailing.",
      "trailing ",
      "CON",
      "nul.txt",
      "COM1",
      "lpt9.log",
      "x".repeat(256),
    ]) {
      expect(validateNewDirectoryName(invalid)).not.toBeNull();
    }

    expect(
      normalizeCreateDirectoryErrorMessage(
        new ContractCommandError("unauthorized", "c-1", "host_create_directory", "denied"),
      ),
    ).toContain("无权在该节点创建");
    expect(
      normalizeCreateDirectoryErrorMessage(
        new ContractCommandError(
          "capability_unsupported",
          "c-2",
          "host_create_directory",
          "unsupported",
        ),
      ),
    ).toContain("暂不支持受控创建目录");
    expect(
      normalizeCreateDirectoryErrorMessage(
        new ContractCommandError(
          "invalid_request",
          "c-3",
          "host_create_directory",
          "当前目录下已存在同名文件或文件夹",
        ),
      ),
    ).toBe("当前目录下已存在同名文件或文件夹");

    const ownerMock = createMockWorkbenchTransport("local_owner");
    await ownerMock.transport.handshake(makeHello());

    // 本机创建新目录后立即出现在列表且可用于 session_create
    const createdLocal = await ownerMock.transport.sendCommand(
      "cdir-local-1",
      "host_create_directory",
      {
        parentPath: "~/projects",
        name: "BrandNewApp",
      },
    );
    expect(createdLocal).toEqual({
      path: "C:/Users/mock/projects/BrandNewApp",
      name: "BrandNewApp",
      parentPath: "C:/Users/mock/projects",
    });

    const afterCreate = await ownerMock.transport.sendCommand(
      "ldir-local-1",
      "host_list_directories",
      { path: "C:/Users/mock/projects" },
    );
    expect(afterCreate.entries.some((e) => e.name === "BrandNewApp")).toBe(true);

    const createdSess = await ownerMock.transport.sendCommand("sess-new-dir", "session_create", {
      workspacePath: createdLocal.path,
      harnessId: "codex",
      title: "Created Dir Session",
      useWorktree: false,
      baseBranch: null,
      newBranch: null,
    });
    expect(createdSess.sessionId).toBeTruthy();

    // 同名冲突（本机大小写不敏感）
    await expect(
      ownerMock.transport.sendCommand("cdir-dup", "host_create_directory", {
        parentPath: "C:/Users/mock/projects",
        name: "brandnewapp",
      }),
    ).rejects.toMatchObject({
      category: "invalid_request",
      publicMessage: "当前目录下已存在同名文件或文件夹",
    });

    // 本机只读目录拒写
    await expect(
      ownerMock.transport.sendCommand("cdir-ro-local", "host_create_directory", {
        parentPath: "D:/ReadOnly",
        name: "should-fail",
      }),
    ).rejects.toMatchObject({
      category: "invalid_request",
      publicMessage: "宿主机父目录无写入权限，无法创建文件夹",
    });

    // 实例隔离：第二个 mock 实例不共享第一个实例刚创建的目录
    const freshOwnerMock = createMockWorkbenchTransport("local_owner");
    await freshOwnerMock.transport.handshake(makeHello());
    const freshList = await freshOwnerMock.transport.sendCommand(
      "ldir-fresh",
      "host_list_directories",
      { path: "C:/Users/mock/projects" },
    );
    expect(freshList.entries.some((e) => e.name === "BrandNewApp")).toBe(false);

    // 远程客户端权限角色验证（单节点路径树）
    const remoteClientMock = createMockWorkbenchTransport("remote_client");
    await remoteClientMock.transport.handshake({
      ...makeHello(),
      clientKind: "remote_session_client",
    });
    const createdByRemoteRole = await remoteClientMock.transport.sendCommand(
      "cdir-remote-role-1",
      "host_create_directory",
      {
        parentPath: "C:/Users/mock/projects",
        name: "RemoteRoleDir",
      },
    );
    expect(createdByRemoteRole.path).toBe("C:/Users/mock/projects/RemoteRoleDir");

    // 多节点远程宿主机（isRemote=true，/home/remote-dev/projects 与 /srv/readonly）
    const multiMock = createMockWorkbenchTransport("local_owner", { multinode: true });
    const bridge = createDesktopBridgePort(
      () => "tauri-windows",
      multiMock.host.createBridgeTestControl(),
    );
    const boot = await bridge.bootstrap();
    const gpuNode = boot.remoteNodes.find((n) => n.nodeId === "remote-gpu-1");
    expect(gpuNode).toBeTruthy();
    const gpuTransport = new FrameSessionTransport(
      createTauriRemoteNodeChannel(bridge, "remote-gpu-1", {
        protocolVersion: PROTOCOL_VERSION,
        productVersion: "0.1.0",
        nodeId: "remote-gpu-1",
        grantedScope: "remote_client",
        acceptedFeatures: ["cursor_stream", "sessions_summary"],
        latestControlSeq: 0,
      }),
      "remote-gpu-1",
    );
    await gpuTransport.handshake({
      ...makeHello(),
      clientKind: "remote_session_client",
    });
    const createdRemote = await gpuTransport.sendCommand(
      "cdir-remote-1",
      "host_create_directory",
      {
        parentPath: "/home/remote-dev/projects",
        name: "RemoteNewRepo",
      },
    );
    expect(createdRemote.path).toBe("/home/remote-dev/projects/RemoteNewRepo");

    await expect(
      gpuTransport.sendCommand("cdir-remote-ro", "host_create_directory", {
        parentPath: "/srv/readonly",
        name: "nope",
      }),
    ).rejects.toMatchObject({
      category: "invalid_request",
      publicMessage: "宿主机父目录无写入权限，无法创建文件夹",
    });
    gpuTransport.dispose();

    const notifierMock = createMockWorkbenchTransport("remote_notifier");
    await notifierMock.transport.handshake({
      ...makeHello(),
      clientKind: "remote_notifier_relay",
    });
    await expect(
      notifierMock.transport.sendCommand("cdir-denied", "host_create_directory", {
        parentPath: "/home/remote-dev/projects",
        name: "forbid",
      }),
    ).rejects.toMatchObject({ category: "unauthorized" });
  });
});
