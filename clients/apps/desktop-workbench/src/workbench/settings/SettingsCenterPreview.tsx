/**
 * F-07 独立设置中心与 `⌘K` 命令中心双内核 E2E 验收预览入口（挂载于 `/?settings-preview=1`）。
 *
 * 严格遵循 Wave 2 防冲突边界：
 * - 不修改 `DesktopWorkbenchApp.tsx`、`mock-transport.ts` 与 `workbench-store.ts`；
 * - 全程使用 `createMockWorkbenchTransport` + `WorkbenchShell` + `EscapeStackProvider`；
 * - 在 `remote_notifier` 态下遵守壳层原生顶栏隐藏与 `⌘K` 屏蔽，仅通过 `restrictedView` 插槽受控入口打开受限视图对照。
 */

import { For, Show, createEffect, createMemo, createSignal, onCleanup } from "solid-js";
import type {
  AccessScope,
  HarnessCapabilities,
  HarnessRuntimeConfigItem,
  HostBackupCreatedResult,
  HostDoctorSummary,
  PairedDeviceSummary,
  PendingPairingRequestSummary,
  RemoteGatewayStatusResult,
  RemotePairingCodeResult,
  RemotePeerRole,
  StorageCompactColdResult,
  StorageStatsResult,
  TimelineGenerationToken,
} from "@auriga/contract-client";
import { Icon } from "../../components/ui/Icon.js";
import type { CanonicalThemeScheme, DesktopPlatformTag } from "../../styles/theme.js";
import { createDesktopHello } from "../shell.js";
import {
  WorkbenchShell,
  type EscapeStackController,
  createEscapeStack,
} from "../layout/index.js";
import {
  createMockWorkbenchTransport,
  parseMockScopeFromSearch,
  type MockHostTestHandle,
} from "../mock-transport.js";
import { formatSpkiGrouped } from "../pairing-helpers.js";
import type { DesktopStartupMode } from "../platform-port.js";
import { CommandCenterModal } from "../modals/CommandCenterModal.js";
import type {
  CommandCenterSessionEntry,
  CommandCenterWorkspaceFile,
  WorkspaceOpenViewMode,
} from "../modals/command-center-model.js";
import { CircuitBreakerBanner } from "./CircuitBreakerBanner.js";
import type { SettingsEnvironmentNode } from "./EnvironmentsTab.js";
import { SettingsModal } from "./SettingsModal.js";
import {
  resolveSettingsCapabilities,
  type ChatDisplayDensity,
  type DefaultPermissionPreset,
  type SettingsTabId,
} from "./settings-helpers.js";

const PREVIEW_CAPS: HarnessCapabilities = {
  driverTrack: "native",
  supportsEffort: true,
  supportedEfforts: ["medium", "high"],
  supportsSteer: true,
  supportsFork: true,
  supportsRevert: false,
  supportsReview: true,
  supportsStructuredDiff: true,
  supportsUsageTelemetry: true,
  models: ["gpt-5.4"],
  defaultModel: "gpt-5.4",
  permissionModes: [],
  defaultPermissionMode: "supervised",
};

const PREVIEW_SESSIONS: readonly CommandCenterSessionEntry[] = [
  {
    nodeId: "auriga-preview",
    nodeLabel: "本机宿主",
    summary: {
      sessionId: "sess-alpha",
      harnessId: "codex",
      workspacePath: "D:/Project/Auriga",
      title: "排查 ControlPlane 并发队列",
      generation: "gen-alpha-1" as TimelineGenerationToken,
      archived: false,
      isRunning: true,
      pendingApprovals: 0,
      queuedInputs: 0,
      capabilities: PREVIEW_CAPS,
      isWorktree: false,
      worktreeCleaned: false,
    },
  },
  {
    nodeId: "auriga-preview",
    nodeLabel: "本机宿主",
    summary: {
      sessionId: "sess-archived-1",
      harnessId: "agy",
      workspacePath: "D:/Project/Auriga",
      title: "历史归档：旧版协议迁移记录",
      generation: "gen-archived-1" as TimelineGenerationToken,
      archived: true,
      isRunning: false,
      pendingApprovals: 0,
      queuedInputs: 0,
      capabilities: PREVIEW_CAPS,
      isWorktree: false,
      worktreeCleaned: false,
    },
  },
];

const PREVIEW_WORKSPACE_FILES: readonly CommandCenterWorkspaceFile[] = [
  {
    path: "src/workbench/settings/SettingsModal.tsx",
    changeKind: "modified",
    additions: 48,
    deletions: 6,
    isBinary: false,
  },
  {
    path: "src/legacy/DeprecatedPanel.tsx",
    changeKind: "deleted",
    additions: 0,
    deletions: 120,
    isBinary: false,
  },
  {
    path: "assets/preview-sprite.bin",
    changeKind: "added",
    additions: 0,
    deletions: 0,
    isBinary: true,
  },
  {
    path: "assets/brand-logo.png",
    changeKind: "modified",
    additions: 0,
    deletions: 0,
  },
];

function createPreviewRemoteNode(): SettingsEnvironmentNode {
  return {
    nodeId: "gpu-prod-01",
    label: "远端 GPU 节点 (gpu-prod-01)",
    kind: "remote",
    url: "https://10.8.0.12:48443",
    spkiGroupedFingerprint: formatSpkiGrouped("a1b2c3d4e5f60718".repeat(4)),
    connected: true,
    serverVersion: "0.1.0",
    pendingAttachmentCount: 2,
    errorMessage: null,
  };
}

function createPreviewLocalNode(connected: boolean): SettingsEnvironmentNode {
  return {
    nodeId: "auriga-preview",
    label: "本机宿主 (auriga-preview)",
    kind: "local",
    url: "local://attached-owner-pipe",
    spkiGroupedFingerprint: formatSpkiGrouped("1234567890abcdef".repeat(4)),
    connected,
    serverVersion: "0.1.0",
    pendingAttachmentCount: 0,
    errorMessage: connected ? null : "后台守护进程已停止",
  };
}

export function SettingsCenterPreview() {
  const initialSearch =
    typeof window !== "undefined" ? window.location.search : "";
  const urlParams = new URLSearchParams(initialSearch);
  const initialScope = parseMockScopeFromSearch(initialSearch);
  const initialMode: DesktopStartupMode =
    urlParams.get("mode") === "remote_only" ? "remote_only" : "local_host";
  const initialPlatform =
    (urlParams.get("platform") as DesktopPlatformTag | null) ?? "tauri-macos";

  const [grantedScope, setGrantedScope] = createSignal<AccessScope>(initialScope);
  const [startupMode, setStartupMode] = createSignal<DesktopStartupMode>(initialMode);
  const [platform] = createSignal<DesktopPlatformTag>(initialPlatform);
  const [theme, setTheme] = createSignal<CanonicalThemeScheme>("obsidian");
  const [density, setDensity] = createSignal<ChatDisplayDensity>("standard");
  const [defaultPermission, setDefaultPermission] =
    createSignal<DefaultPermissionPreset>("supervised");
  const [defaultWorktree, setDefaultWorktree] = createSignal(true);

  const [settingsOpen, setSettingsOpen] = createSignal(false);
  const [settingsTab, setSettingsTab] = createSignal<SettingsTabId>("environments");
  const [focusHarnessId, setFocusHarnessId] = createSignal<string | null>(null);
  const [commandOpen, setCommandOpen] = createSignal(false);

  // 工作台状态回显（用于 E2E 验证命令中心跳转、运行回合不被 Esc 中断、动作日志等）
  const [activeSessionId, setActiveSessionId] = createSignal("sess-alpha");
  const [sidebarFilter, setSidebarFilter] = createSignal<"all" | "archived">("all");
  const [activeRunningTurn] = createSignal(true);
  const [openedFileLog, setOpenedFileLog] = createSignal<{
    readonly path: string;
    readonly mode: WorkspaceOpenViewMode;
  } | null>(null);
  const [actionLog, setActionLog] = createSignal<readonly string[]>([]);

  const [nodes, setNodes] = createSignal<readonly SettingsEnvironmentNode[]>(
    initialMode === "remote_only"
      ? [createPreviewRemoteNode()]
      : [createPreviewLocalNode(true), createPreviewRemoteNode()],
  );
  const [envBusy, setEnvBusy] = createSignal(false);
  const [pairingBusy, setPairingBusy] = createSignal(false);
  const [pairingError, setPairingError] = createSignal<string | null>(null);

  const [gatewayStatus, setGatewayStatus] =
    createSignal<RemoteGatewayStatusResult | null>(null);
  const [gatewayBusy, setGatewayBusy] = createSignal(false);
  const [gatewayError, setGatewayError] = createSignal<string | null>(null);
  const [pendingPairingRequests, setPendingPairingRequests] = createSignal<
    readonly PendingPairingRequestSummary[]
  >([]);
  const [pairedDevices, setPairedDevices] = createSignal<readonly PairedDeviceSummary[]>([]);
  const [secretSentinels, setSecretSentinels] = createSignal<{
    readonly hpke: string;
    readonly pt: string;
  } | null>(null);

  const [harnesses, setHarnesses] = createSignal<readonly HarnessRuntimeConfigItem[]>([]);
  const [globalMax, setGlobalMax] = createSignal(8);
  const [activeRoots, setActiveRoots] = createSignal(1);
  const [harnessBusy, setHarnessBusy] = createSignal(false);
  const [resettingHarnessId, setResettingHarnessId] = createSignal<string | null>(null);

  const [activeStorageNodeId, setActiveStorageNodeId] = createSignal("auriga-preview");
  const [doctorReport, setDoctorReport] = createSignal<HostDoctorSummary | null>(null);
  const [doctorBusy, setDoctorBusy] = createSignal(false);
  const [storageStats, setStorageStats] = createSignal<StorageStatsResult | null>(null);
  const [storageBusy, setStorageBusy] = createSignal(false);
  const [compactResult, setCompactResult] =
    createSignal<StorageCompactColdResult | null>(null);
  const [backupBusy, setBackupBusy] = createSignal(false);
  const [backupResult, setBackupResult] =
    createSignal<HostBackupCreatedResult | null>(null);
  const [backupError, setBackupError] = createSignal<string | null>(null);

  let reqSeq = 1;
  const nextReqId = () => `f07-preview-${reqSeq++}`;

  const escapeStack: EscapeStackController = createEscapeStack();

  let activeMockHost: MockHostTestHandle | null = null;
  let activeTransport: ReturnType<MockHostTestHandle["createTransport"]> | null = null;

  const appendAction = (entry: string) => {
    setActionLog((prev) => [...prev, entry]);
  };

  const refreshAdminSnapshots = async (
    scope: AccessScope,
    transport: NonNullable<typeof activeTransport>,
  ) => {
    const caps = resolveSettingsCapabilities(scope);
    if (caps.canViewLocalGateway) {
      const [gw, pending, devs, harnessList] = await Promise.all([
        transport.sendCommand(nextReqId(), "remote_status", {}),
        transport.sendCommand(nextReqId(), "pairing_requests_list", {}),
        transport.sendCommand(nextReqId(), "device_list", {}),
        transport.sendCommand(nextReqId(), "harness_config_list", {}),
      ]);
      setGatewayStatus(gw);
      setPendingPairingRequests(pending.requests);
      setPairedDevices(devs.devices);
      setHarnesses(harnessList.harnesses);
      setGlobalMax(harnessList.globalMaxConcurrentProcesses);
      setActiveRoots(harnessList.activeRootProcesses);
    } else {
      setGatewayStatus(null);
      setPendingPairingRequests([]);
      setPairedDevices([]);
      setHarnesses([]);
    }

    if (caps.canAccessStorage) {
      const stats = await transport.sendCommand(nextReqId(), "storage_stats", {});
      setStorageStats(stats);
    } else {
      setStorageStats(null);
    }
  };

  const bootScopeTransport = async (scope: AccessScope) => {
    if (activeTransport) {
      activeTransport.dispose();
      activeTransport = null;
    }
    const created = createMockWorkbenchTransport(scope, {
      startupMode: startupMode(),
      multinode: true,
    });
    activeMockHost = created.host;
    if (typeof window !== "undefined") {
      window.__aurigaMockHost = created.host;
    }
    const fixture = created.host.injectPushGovernanceFixture();
    setSecretSentinels({
      hpke: fixture.secretHpkePubkey,
      pt: fixture.secretPushTargetId,
    });

    const t = created.host.createTransport();
    activeTransport = t;
    await t.handshake(createDesktopHello("0.1.0"));
    await refreshAdminSnapshots(scope, t);
  };

  createEffect(() => {
    const scope = grantedScope();
    void bootScopeTransport(scope);
  });

  onCleanup(() => {
    if (activeTransport) {
      activeTransport.dispose();
    }
  });

  // ⌘, / Ctrl+, 快捷打开设置中心
  createEffect(() => {
    if (typeof window === "undefined") return;
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key === ",") {
        e.preventDefault();
        setSettingsOpen((v) => !v);
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    onCleanup(() => window.removeEventListener("keydown", onKeyDown, true));
  });

  const handleScopeSwitch = (nextScope: AccessScope) => {
    setGrantedScope(nextScope);
    setDoctorReport(null);
    setBackupResult(null);
    setBackupError(null);
    setCompactResult(null);
    const caps = resolveSettingsCapabilities(nextScope);
    if (!caps.visibleTabs.includes(settingsTab())) {
      setSettingsTab(caps.visibleTabs[0] ?? "appearance");
    }
    if (nextScope === "remote_client") {
      setNodes([createPreviewRemoteNode()]);
      setActiveStorageNodeId("gpu-prod-01");
    } else if (startupMode() === "remote_only") {
      setNodes([createPreviewRemoteNode()]);
      setActiveStorageNodeId("gpu-prod-01");
    } else {
      setNodes([createPreviewLocalNode(true), createPreviewRemoteNode()]);
      setActiveStorageNodeId("auriga-preview");
    }
  };

  const handleModeSwitch = (nextMode: DesktopStartupMode) => {
    setStartupMode(nextMode);
    if (nextMode === "remote_only") {
      setNodes([createPreviewRemoteNode()]);
      setActiveStorageNodeId("gpu-prod-01");
    } else {
      setNodes([createPreviewLocalNode(true), createPreviewRemoteNode()]);
      setActiveStorageNodeId("auriga-preview");
    }
  };

  const handleEnableLocalHost = async () => {
    setEnvBusy(true);
    try {
      const bridge = activeMockHost?.createBridgeTestControl();
      if (bridge?.onEnableLocalHost) {
        await bridge.onEnableLocalHost();
      }
      appendAction("desktop_enable_local_host");
      setStartupMode("local_host");
      setNodes((prev) =>
        prev.some((n) => n.kind === "local")
          ? prev.map((n) => (n.kind === "local" ? createPreviewLocalNode(true) : n))
          : [createPreviewLocalNode(true), ...prev],
      );
    } finally {
      setEnvBusy(false);
    }
  };

  const handleShutdownLocalHost = async () => {
    if (!activeTransport) return;
    setEnvBusy(true);
    try {
      await activeTransport.sendCommand(nextReqId(), "host_shutdown", {});
      appendAction("host_shutdown");
      setNodes((prev) =>
        prev.map((n) => (n.kind === "local" ? createPreviewLocalNode(false) : n)),
      );
    } finally {
      setEnvBusy(false);
    }
  };

  const handleReconnectLocalHost = async () => {
    setEnvBusy(true);
    try {
      const bridge = activeMockHost?.createBridgeTestControl();
      if (bridge?.onReconnectHost) {
        await bridge.onReconnectHost();
      }
      appendAction("desktop_reconnect_host");
      setNodes((prev) =>
        prev.map((n) => (n.kind === "local" ? createPreviewLocalNode(true) : n)),
      );
    } finally {
      setEnvBusy(false);
    }
  };

  const handleRemoveRemoteNode = async (nodeId: string) => {
    setEnvBusy(true);
    try {
      const bridge = activeMockHost?.createBridgeTestControl();
      if (bridge?.onRemoveRemoteNode) {
        await bridge.onRemoveRemoteNode(nodeId);
      }
      appendAction(`desktop_remove_remote_node:${nodeId}`);
      setNodes((prev) => prev.filter((n) => n.nodeId !== nodeId));
    } finally {
      setEnvBusy(false);
    }
  };

  const handleSubmitPairing = async (rawCode: string, label: string | null) => {
    setPairingBusy(true);
    setPairingError(null);
    try {
      const bridge = activeMockHost?.createBridgeTestControl();
      if (bridge?.onSubmitPairing) {
        const res = await bridge.onSubmitPairing(rawCode, label);
        appendAction(`pairing_submit:${res.nodeId}`);
        setNodes((prev) => [
          ...prev.filter((n) => n.nodeId !== res.nodeId),
          {
            nodeId: res.nodeId,
            label: label || `远端节点 (${res.nodeId})`,
            kind: "remote",
            url: "https://127.0.0.1:48443",
            spkiGroupedFingerprint: formatSpkiGrouped("1234567890abcdef".repeat(4)),
            connected: true,
            pendingAttachmentCount: 0,
          },
        ]);
      } else {
        appendAction(`pairing_submit:${label ?? "remote"}`);
      }
    } catch (err) {
      setPairingError(err instanceof Error ? err.message : String(err));
      throw err;
    } finally {
      setPairingBusy(false);
    }
  };

  const handleEnableGateway = async (listenAddr: string) => {
    if (!activeTransport) return;
    setGatewayBusy(true);
    setGatewayError(null);
    try {
      const status = await activeTransport.sendCommand(nextReqId(), "remote_enable", {
        listenAddr,
        tlsCertPemPath: null,
        tlsKeyPemPath: null,
      });
      setGatewayStatus(status);
      appendAction(`remote_enable:${status.listenAddr ?? listenAddr}`);
      const listRes = await activeTransport.sendCommand(nextReqId(), "harness_config_list", {});
      setHarnesses(listRes.harnesses);
    } catch (err) {
      setGatewayError(err instanceof Error ? err.message : String(err));
    } finally {
      setGatewayBusy(false);
    }
  };

  const handleDisableGateway = async () => {
    if (!activeTransport) return;
    setGatewayBusy(true);
    setGatewayError(null);
    try {
      const status = await activeTransport.sendCommand(nextReqId(), "remote_disable", {});
      setGatewayStatus(status);
      appendAction("remote_disable");
      const listRes = await activeTransport.sendCommand(nextReqId(), "harness_config_list", {});
      setHarnesses(listRes.harnesses);
    } catch (err) {
      setGatewayError(err instanceof Error ? err.message : String(err));
    } finally {
      setGatewayBusy(false);
    }
  };

  const handleIssuePairingCode = async (): Promise<RemotePairingCodeResult | null> => {
    if (!activeTransport) return null;
    setGatewayBusy(true);
    setGatewayError(null);
    try {
      const issued = await activeTransport.sendCommand(nextReqId(), "remote_pairing_code", {
        advertiseUrl: null,
        ttlSeconds: 300,
      });
      appendAction(`remote_pairing_code:${issued.nodeId}`);
      return issued;
    } catch (err) {
      setGatewayError(err instanceof Error ? err.message : String(err));
      return null;
    } finally {
      setGatewayBusy(false);
    }
  };

  const handleDecidePairingRequest = async (
    requestId: string,
    approve: boolean,
    grantedRole: RemotePeerRole,
  ) => {
    if (!activeTransport) return;
    setGatewayBusy(true);
    setGatewayError(null);
    try {
      await activeTransport.sendCommand(nextReqId(), "pairing_request_decide", {
        requestId,
        approve,
        grantedRole,
      });
      appendAction(`pairing_request_decide:${requestId}:${approve ? grantedRole : "reject"}`);
      const [pending, devs] = await Promise.all([
        activeTransport.sendCommand(nextReqId(), "pairing_requests_list", {}),
        activeTransport.sendCommand(nextReqId(), "device_list", {}),
      ]);
      setPendingPairingRequests(pending.requests);
      setPairedDevices(devs.devices);
    } catch (err) {
      setGatewayError(err instanceof Error ? err.message : String(err));
    } finally {
      setGatewayBusy(false);
    }
  };

  const handleRevokeDevice = async (deviceId: string) => {
    if (!activeTransport) return;
    setGatewayBusy(true);
    setGatewayError(null);
    try {
      await activeTransport.sendCommand(nextReqId(), "device_revoke", { deviceId });
      appendAction(`device_revoke:${deviceId}`);
      const devs = await activeTransport.sendCommand(nextReqId(), "device_list", {});
      setPairedDevices(devs.devices);
    } catch (err) {
      setGatewayError(err instanceof Error ? err.message : String(err));
    } finally {
      setGatewayBusy(false);
    }
  };

  const handleSaveGlobalConcurrency = async (nextLimit: number) => {
    if (!activeTransport) return;
    setHarnessBusy(true);
    try {
      const res = await activeTransport.sendCommand(nextReqId(), "host_concurrency_update", {
        globalMaxConcurrentProcesses: nextLimit,
      });
      setGlobalMax(res.globalMaxConcurrentProcesses);
      setActiveRoots(res.activeRootProcesses);
      appendAction(`host_concurrency_update:${res.globalMaxConcurrentProcesses}`);
    } finally {
      setHarnessBusy(false);
    }
  };

  const handleUpdateHarnessConfig = async (input: {
    readonly harnessId: string;
    readonly enabled: boolean;
    readonly customProgram: string | null;
  }) => {
    if (!activeTransport) return;
    setHarnessBusy(true);
    try {
      const updated = await activeTransport.sendCommand(nextReqId(), "harness_config_update", {
        harnessId: input.harnessId,
        enabled: input.enabled,
        customProgram: input.customProgram,
        maxConcurrentProcesses: null,
      });
      setHarnesses((prev) =>
        prev.map((h) => (h.harnessId === updated.harnessId ? updated : h)),
      );
      appendAction(`harness_config_update:${updated.harnessId}:${updated.enabled}`);
    } finally {
      setHarnessBusy(false);
    }
  };

  const handleResetCircuit = async (harnessId: string) => {
    if (!activeTransport) return;
    setResettingHarnessId(harnessId);
    try {
      const resetItem = await activeTransport.sendCommand(nextReqId(), "harness_circuit_reset", {
        harnessId,
      });
      setHarnesses((prev) =>
        prev.map((h) => (h.harnessId === resetItem.harnessId ? resetItem : h)),
      );
      appendAction(`harness_circuit_reset:${harnessId}`);
    } finally {
      setResettingHarnessId(null);
    }
  };

  const handleInjectCircuitOpen = async (harnessId: string, enabled: boolean) => {
    if (!activeTransport || !activeMockHost) return;
    await handleUpdateHarnessConfig({ harnessId, enabled, customProgram: null });
    activeMockHost.setHarnessCircuitOpen(
      harnessId,
      "quota_exhausted",
      `${harnessId} 触发上游配额限制（脱敏提示）`,
    );
    const listRes = await activeTransport.sendCommand(nextReqId(), "harness_config_list", {});
    setHarnesses(listRes.harnesses);
    appendAction(`inject_circuit_open:${harnessId}:enabled=${enabled}`);
  };

  const handleRunDoctor = async () => {
    if (!activeTransport) return;
    setDoctorBusy(true);
    try {
      const report = await activeTransport.sendCommand(nextReqId(), "host_doctor", {});
      setDoctorReport(report);
      appendAction("host_doctor");
    } finally {
      setDoctorBusy(false);
    }
  };

  const handleRefreshStorage = async (targetNodeId: string) => {
    if (!activeTransport) return;
    setStorageBusy(true);
    try {
      const stats = await activeTransport.sendCommand(nextReqId(), "storage_stats", {});
      const isRemoteNode = nodes().find((n) => n.nodeId === targetNodeId)?.kind === "remote";
      setStorageStats(
        isRemoteNode || grantedScope() === "remote_client"
          ? {
              ...stats,
              nativeHarnessDirs: stats.nativeHarnessDirs.map((d) => ({
                ...d,
                displayPath: null,
              })),
            }
          : stats,
      );
      appendAction(`storage_stats:${targetNodeId}`);
    } finally {
      setStorageBusy(false);
    }
  };

  const handleCompactStorage = async (targetNodeId: string) => {
    if (!activeTransport) return;
    setStorageBusy(true);
    try {
      const res = await activeTransport.sendCommand(nextReqId(), "storage_compact_cold", {
        archivedMinAgeDays: 0,
        subagentMinAgeDays: 0,
      });
      setCompactResult(res);
      appendAction(`storage_compact_cold:${targetNodeId}`);
      await handleRefreshStorage(targetNodeId);
    } finally {
      setStorageBusy(false);
    }
  };

  const handleCreateBackup = async (physicalAbsPath: string) => {
    if (!activeTransport) return;
    setBackupBusy(true);
    setBackupError(null);
    try {
      const res = await activeTransport.sendCommand(nextReqId(), "host_backup_create", {
        outputPath: physicalAbsPath,
      });
      setBackupResult(res);
      appendAction(`host_backup_create:${res.outputPath}`);
    } catch (err) {
      setBackupError(err instanceof Error ? err.message : String(err));
    } finally {
      setBackupBusy(false);
    }
  };

  const caps = createMemo(() => resolveSettingsCapabilities(grantedScope()));
  const nodeLabelsMap = createMemo<Record<string, string>>(() => {
    const out: Record<string, string> = {};
    for (const n of nodes()) {
      out[n.nodeId] = n.label;
    }
    return out;
  });

  const renderPreviewControls = () => (
    <div class="aw-settings-card" data-testid="settings-preview-controls">
      <div class="aw-settings-row">
        <strong>F-07 设置中心与命令中心预览控制台</strong>
        <span
          class="aw-settings-badge"
          data-tone={activeRunningTurn() ? "ok" : undefined}
          data-testid="preview-running-turn-badge"
        >
          {activeRunningTurn() ? "活跃运行回合：进行中" : "空闲"}
        </span>
      </div>

      <div class="aw-settings-actions">
        <button
          type="button"
          class="aw-settings-btn aw-settings-btn-primary"
          data-testid="preview-open-settings-btn"
          onClick={() => setSettingsOpen(true)}
        >
          <Icon name="settings" size={13} />
          <span>打开设置中心</span>
        </button>
        <Show when={grantedScope() !== "remote_notifier"}>
          <button
            type="button"
            class="aw-settings-btn"
            data-testid="preview-open-command-btn"
            onClick={() => setCommandOpen(true)}
          >
            <Icon name="search" size={13} />
            <span>打开命令中心 (⌘K)</span>
          </button>
        </Show>
        <button
          type="button"
          class="aw-settings-btn"
          data-testid="preview-inject-circuit-codex-btn"
          onClick={() => void handleInjectCircuitOpen("codex", true)}
        >
          触发 Codex 启用态熔断
        </button>
        <button
          type="button"
          class="aw-settings-btn"
          data-testid="preview-inject-circuit-disabled-pi-btn"
          onClick={() => void handleInjectCircuitOpen("pi", false)}
        >
          触发 Pi 停用态熔断（对照不显示横幅）
        </button>
      </div>

      <div class="aw-settings-actions">
        <For each={["local_owner", "local_admin", "remote_client", "remote_notifier"] as AccessScope[]}>
          {(scope) => (
            <button
              type="button"
              class="aw-settings-btn"
              data-active={grantedScope() === scope ? "true" : "false"}
              data-testid={`preview-scope-${scope}`}
              onClick={() => handleScopeSwitch(scope)}
            >
              {scope}
            </button>
          )}
        </For>
        <button
          type="button"
          class="aw-settings-btn"
          data-active={startupMode() === "local_host" ? "true" : "false"}
          data-testid="preview-mode-local_host"
          onClick={() => handleModeSwitch("local_host")}
        >
          local_host
        </button>
        <button
          type="button"
          class="aw-settings-btn"
          data-active={startupMode() === "remote_only" ? "true" : "false"}
          data-testid="preview-mode-remote_only"
          onClick={() => handleModeSwitch("remote_only")}
        >
          remote_only
        </button>
      </div>

      <div class="aw-settings-card-sub" data-testid="preview-telemetry">
        <div>
          当前主题：<span class="aw-mono-code" data-testid="preview-theme-value">{theme()}</span> · 密度：
          <span class="aw-mono-code" data-testid="preview-density-value">{density()}</span> · 默认权限：
          <span class="aw-mono-code" data-testid="preview-permission-value">{defaultPermission()}</span>
        </div>
        <div>
          当前会话：<span class="aw-mono-code" data-testid="preview-active-session">{activeSessionId()}</span> · 侧栏筛选：
          <span class="aw-mono-code" data-testid="preview-sidebar-filter">{sidebarFilter()}</span>
        </div>
        <Show when={openedFileLog()}>
          {(log) => (
            <div data-testid="preview-opened-file">
              已打开源码：<span class="aw-mono-code">{log().path}</span>（mode:{" "}
              <span class="aw-mono-code" data-testid="preview-opened-file-mode">{log().mode}</span>）
            </div>
          )}
        </Show>
        <div class="aw-settings-desc aw-mono-code" data-testid="preview-action-log">
          动作记录：{actionLog().join(" -> ") || "无"}
        </div>
        <Show when={secretSentinels()}>
          {(s) => (
            <div class="aw-settings-desc" data-testid="preview-sentinel-status">
              测试哨兵已注入内存桩（HPKE 长度 {s().hpke.length}，PushTarget 长度 {s().pt.length}）
            </div>
          )}
        </Show>
      </div>
    </div>
  );

  return (
    <WorkbenchShell
      platform={platform()}
      theme={theme()}
      grantedScope={grantedScope()}
      escapeStack={escapeStack}
      onOpenCommandPalette={() => {
        if (grantedScope() !== "remote_notifier") {
          setCommandOpen(true);
        }
      }}
      topBanner={
        <CircuitBreakerBanner
          harnesses={harnesses()}
          canManage={caps().canManageHarnesses}
          resettingHarnessId={resettingHarnessId()}
          onOpenHarnessSettings={(hid) => {
            setFocusHarnessId(hid);
            setSettingsTab("harnesses");
            setSettingsOpen(true);
          }}
          onResetCircuit={(hid) => void handleResetCircuit(hid)}
        />
      }
      sidebar={
        <div style={{ padding: "12px", display: "flex", "flex-direction": "column", gap: "8px" }}>
          <strong>预览侧栏（{sidebarFilter()}）</strong>
          <For each={PREVIEW_SESSIONS}>
            {(entry) => (
              <div
                class="aw-settings-card-sub"
                data-testid={`preview-session-row-${entry.summary.sessionId}`}
                data-active={activeSessionId() === entry.summary.sessionId ? "true" : "false"}
              >
                <span>{entry.summary.title}</span>
                <span class="aw-settings-desc aw-mono-code">
                  {entry.summary.archived ? "archived" : "active"}
                </span>
              </div>
            )}
          </For>
        </div>
      }
      main={
        <div style={{ padding: "16px", display: "flex", "flex-direction": "column", gap: "12px" }}>
          {renderPreviewControls()}
        </div>
      }
      restrictedView={
        <div class="aw-restricted-view" data-testid="restricted-notifier-preview">
          <div class="aw-restricted-card">
            <div class="aw-restricted-header">
              <Icon name="shield-check" size={16} />
              <span>RemoteNotifier 受限审批终端视图</span>
            </div>
            <p class="aw-restricted-desc">
              当前处于受限通知审批作用域（remote_notifier），壳层已隐藏顶栏命令入口并屏蔽全局 ⌘K。下方受控预览按钮仅用于对照验证受限设置中心与受限命令列表边界。
            </p>
            <div class="aw-settings-actions">
              <button
                type="button"
                class="aw-settings-btn aw-settings-btn-primary"
                data-testid="restricted-open-settings-btn"
                onClick={() => setSettingsOpen(true)}
              >
                打开受限设置中心
              </button>
              <button
                type="button"
                class="aw-settings-btn"
                data-testid="restricted-open-command-btn"
                onClick={() => setCommandOpen(true)}
              >
                打开受限命令列表对照
              </button>
              <button
                type="button"
                class="aw-settings-btn"
                data-testid="restricted-reset-owner-btn"
                onClick={() => handleScopeSwitch("local_owner")}
              >
                切回 local_owner
              </button>
            </div>
          </div>
        </div>
      }
      modals={
        <>
          <SettingsModal
            open={settingsOpen()}
            activeTab={settingsTab()}
            onChangeTab={(tab) => setSettingsTab(tab)}
            onClose={() => setSettingsOpen(false)}
            grantedScope={grantedScope()}
            platform={platform()}
            startupMode={startupMode()}
            nodes={nodes()}
            envBusy={envBusy()}
            pairingBusy={pairingBusy()}
            pairingError={pairingError()}
            hostIdentityFingerprint={"1234567890abcdef".repeat(4)}
            gatewayStatus={gatewayStatus()}
            gatewayBusy={gatewayBusy()}
            gatewayError={gatewayError()}
            pendingPairingRequests={pendingPairingRequests()}
            pairedDevices={pairedDevices()}
            harnesses={harnesses()}
            globalMaxConcurrentProcesses={globalMax()}
            activeRootProcesses={activeRoots()}
            harnessBusy={harnessBusy()}
            resettingHarnessId={resettingHarnessId()}
            focusHarnessId={focusHarnessId()}
            defaultPermission={defaultPermission()}
            defaultWorktree={defaultWorktree()}
            theme={theme()}
            density={density()}
            activeStorageNodeId={activeStorageNodeId()}
            doctorReport={doctorReport()}
            doctorBusy={doctorBusy()}
            storageStats={storageStats()}
            storageBusy={storageBusy()}
            compactResult={compactResult()}
            backupBusy={backupBusy()}
            backupResult={backupResult()}
            backupError={backupError()}
            onEnableLocalHost={handleEnableLocalHost}
            onReconnectLocalHost={handleReconnectLocalHost}
            onShutdownLocalHost={handleShutdownLocalHost}
            onRemoveRemoteNode={handleRemoveRemoteNode}
            onSubmitPairing={handleSubmitPairing}
            onEnableGateway={handleEnableGateway}
            onDisableGateway={handleDisableGateway}
            onIssuePairingCode={handleIssuePairingCode}
            onDecidePairingRequest={handleDecidePairingRequest}
            onRevokeDevice={handleRevokeDevice}
            onSaveGlobalConcurrency={handleSaveGlobalConcurrency}
            onUpdateHarnessConfig={handleUpdateHarnessConfig}
            onResetCircuit={handleResetCircuit}
            onChangeDefaultPermission={(preset) => setDefaultPermission(preset)}
            onToggleDefaultWorktree={(next) => setDefaultWorktree(next)}
            onChangeTheme={(next) => setTheme(next)}
            onChangeDensity={(next) => setDensity(next)}
            onSelectStorageNode={(nid) => setActiveStorageNodeId(nid)}
            onRunDoctor={handleRunDoctor}
            onRefreshStorage={handleRefreshStorage}
            onCompactStorage={handleCompactStorage}
            onCreateBackup={handleCreateBackup}
          />
          <CommandCenterModal
            open={commandOpen()}
            grantedScope={grantedScope()}
            sessions={PREVIEW_SESSIONS}
            workspaceFiles={PREVIEW_WORKSPACE_FILES}
            nodeLabelsById={nodeLabelsMap()}
            onClose={() => setCommandOpen(false)}
            onJumpSession={(action) => {
              if (action.autoSwitchToArchived) {
                setSidebarFilter("archived");
              } else if (sidebarFilter() === "archived") {
                setSidebarFilter("all");
              }
              setActiveSessionId(action.sessionId);
              appendAction(`jump_session:${action.sessionId}`);
            }}
            onOpenWorkspaceFile={(path, openMode) => {
              setOpenedFileLog({ path, mode: openMode });
              appendAction(`open_file:${path}:${openMode}`);
            }}
            onSetTheme={(nextTheme) => {
              setTheme(nextTheme);
              appendAction(`set_theme:${nextTheme}`);
            }}
            onSetDensity={(nextDensity) => {
              setDensity(nextDensity);
              appendAction(`set_density:${nextDensity}`);
            }}
            onOpenSettings={(tab) => {
              setSettingsTab(tab);
              setSettingsOpen(true);
              appendAction(`open_settings:${tab}`);
            }}
          />
        </>
      }
    />
  );
}
