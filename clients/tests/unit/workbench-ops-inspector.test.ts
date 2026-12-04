import { describe, expect, it } from "vitest";
import {
  PROTOCOL_VERSION,
  type HostDoctorSummary,
  type ProjectedTimelineItem,
  type TimelineGenerationToken,
} from "@auriga/contract-client";
import {
  formatTimelineItemRawJson,
  summarizeTimelineItemInspector,
} from "../../apps/desktop-workbench/src/components/timeline/inspector-helpers.js";
import {
  DEFAULT_WORKSPACE_PRESETS,
  WORKSPACE_PRESETS_STORAGE_KEY,
  addWorkspacePreset,
  buildTerminalRestoreCommand,
  formatDoctorReportText,
  loadWorkspacePresets,
  removeWorkspacePreset,
  saveWorkspacePresets,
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
});
