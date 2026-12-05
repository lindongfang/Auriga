/**
 * 按连接权限裁剪的宿主运维、工作区/Harness 预设管理、脱敏诊断、一致性备份向导与停机面板。
 *
 * 严格遵守 `styles -> components -> workbench` 单向分层、零 `innerHTML`、零原生 `<select>`，
 * 且遵循 ADR-0016：备份恢复必须在交互式终端执行 `auri backup restore --input <PATH>`，WebView 不提供覆盖恢复按钮。
 */

import { For, Show, createEffect, createSignal, onCleanup } from "solid-js";
import type {
  AccessScope,
  HarnessRuntimeConfigItem,
  HostBackupCreatedResult,
  HostDoctorSummary,
  HostStatusSnapshot,
  PairedDeviceSummary,
  PendingPairingRequestSummary,
  RemoteGatewayStatusResult,
  RemotePairingCodeResult,
  SessionTransportPort,
  StorageStatsResult,
} from "@auriga/contract-client";
import { ConfirmDialog } from "../components/ConfirmDialog.js";
import { SelectField, type SelectFieldOption } from "../components/SelectField.js";
import { NodeStoragePanel } from "./NodeStoragePanel.js";
import type { CloseGuardSummary, TlsCertInspectResult } from "./platform-port.js";
import {
  describeDeviceRevokeConfirm,
  describePairingApproveConfirm,
  formatDevicePushBindingBadge,
  formatPairingRoleLabel,
  formatSpkiGrouped,
  summarizePairedDevicesRoles,
  validatePairingIssueParams,
} from "./pairing-helpers.js";
import {
  addWorkspacePreset,
  buildTerminalRestoreCommand,
  formatDoctorReportText,
  removeWorkspacePreset,
  validateBackupOutputPath,
  validateDoctorRedaction,
  type WorkspacePreset,
} from "./ops-helpers.js";

const PRESET_HARNESS_OPTIONS: readonly SelectFieldOption[] = [
  { value: "codex", label: "codex" },
  { value: "pi", label: "pi" },
  { value: "agy", label: "Antigravity (agy)" },
  { value: "__custom__", label: "自定义 Harness ID…" },
];

const AGY_CONCURRENCY_OPTIONS: readonly SelectFieldOption[] = [
  { value: "1", label: "1 进程（最低风控风险）" },
  { value: "2", label: "2 进程（默认推荐）" },
  { value: "3", label: "3 进程（强钳制上限）" },
];

const TLS_MODE_OPTIONS: readonly SelectFieldOption[] = [
  { value: "self_signed_spki_pinned", label: "节点密钥自签 SPKI 固定（推荐）" },
  { value: "custom_certificate", label: "自定义 PEM 证书链 + 私钥" },
];

interface PendingRemoteEnableConfirm {
  readonly listenAddr: string;
  readonly tlsModeLabel: string;
  readonly spkiGrouped: string;
  readonly tlsCertPemPath: string | null;
  readonly tlsKeyPemPath: string | null;
}

export interface HostOpsPanelProps {
  readonly nodeId: string;
  readonly grantedScope: AccessScope;
  readonly transport: SessionTransportPort | null;
  readonly hostStatus: HostStatusSnapshot | null;
  readonly presets: readonly WorkspacePreset[];
  readonly harnessConfigs?: readonly HarnessRuntimeConfigItem[] | undefined;
  readonly resettingHarnessId?: string | null | undefined;
  readonly nextRequestId: () => string;
  readonly queryCloseGuard?: (() => Promise<CloseGuardSummary>) | undefined;
  readonly inspectTlsCert?:
    | ((certPemPath: string, keyPemPath: string) => Promise<TlsCertInspectResult>)
    | undefined;
  readonly onUpdatePresets: (next: readonly WorkspacePreset[]) => void;
  readonly onApplyPreset: (preset: WorkspacePreset) => void;
  readonly onHostStatusUpdated: (snapshot: HostStatusSnapshot) => void;
  readonly onRefreshHarnessConfigs?: (() => Promise<void>) | undefined;
  readonly onHarnessConfigUpdated?: ((item: HarnessRuntimeConfigItem) => void) | undefined;
  readonly onResetHarnessCircuit?: ((harnessId: string) => Promise<void>) | undefined;
  readonly onStorageStatsLoaded?: ((nodeId: string, stats: StorageStatsResult) => void) | undefined;
  readonly onReportBanner: (msg: string | null) => void;
}

export function HostOpsPanel(props: HostOpsPanelProps) {
  const [presetLabel, setPresetLabel] = createSignal("");
  const [presetPath, setPresetPath] = createSignal("");
  const [presetHarnessSelect, setPresetHarnessSelect] = createSignal("codex");
  const [presetCustomHarness, setPresetCustomHarness] = createSignal("");
  const [presetError, setPresetError] = createSignal<string | null>(null);

  const [refreshingStatus, setRefreshingStatus] = createSignal(false);
  const [runningDoctor, setRunningDoctor] = createSignal(false);
  const [doctorReport, setDoctorReport] = createSignal<HostDoctorSummary | null>(null);
  const [doctorRedactionIssues, setDoctorRedactionIssues] = createSignal<readonly string[]>([]);

  const [backupPath, setBackupPath] = createSignal("D:/Backups/auriga-node.auribak");
  const [backupValidationErr, setBackupValidationErr] = createSignal<string | null>(null);
  const [creatingBackup, setCreatingBackup] = createSignal(false);
  const [backupResult, setBackupResult] = createSignal<HostBackupCreatedResult | null>(null);

  const [shutdownOpen, setShutdownOpen] = createSignal(false);
  const [shutdownBusy, setShutdownBusy] = createSignal(false);
  const [shutdownWarnText, setShutdownWarnText] = createSignal(
    "确定停止后台 Auriga 宿主进程（auri daemon）？停止后所有活跃会话与客户端连接将断开。",
  );

  // 远程网关运维状态（仅本机所有者 / 本机管理员挂载）
  const [remoteStatus, setRemoteStatus] = createSignal<RemoteGatewayStatusResult | null>(null);
  const [listenAddrInput, setListenAddrInput] = createSignal("");
  const [tlsModeSelect, setTlsModeSelect] = createSignal("self_signed_spki_pinned");
  const [certPemPath, setCertPemPath] = createSignal("");
  const [keyPemPath, setKeyPemPath] = createSignal("");
  const [remoteOpError, setRemoteOpError] = createSignal<string | null>(null);
  const [inspectingRemote, setInspectingRemote] = createSignal(false);
  const [pendingEnableConfirm, setPendingEnableConfirm] =
    createSignal<PendingRemoteEnableConfirm | null>(null);
  const [enablingRemote, setEnablingRemote] = createSignal(false);
  const [disablingRemote, setDisablingRemote] = createSignal(false);

  const [advertiseUrlInput, setAdvertiseUrlInput] = createSignal("");
  const [ttlInput, setTtlInput] = createSignal("300");
  const [issuingPairingCode, setIssuingPairingCode] = createSignal(false);
  const [pairingCodeResult, setPairingCodeResult] = createSignal<RemotePairingCodeResult | null>(
    null,
  );
  const [pairingCopyMsg, setPairingCopyMsg] = createSignal<string | null>(null);
  const [nowMs, setNowMs] = createSignal(Date.now());

  const [pendingRequests, setPendingRequests] = createSignal<readonly PendingPairingRequestSummary[]>(
    [],
  );
  const [approveTarget, setApproveTarget] = createSignal<PendingPairingRequestSummary | null>(null);
  const [decidingRequest, setDecidingRequest] = createSignal(false);

  const [devices, setDevices] = createSignal<readonly PairedDeviceSummary[]>([]);
  const [tamperedCount, setTamperedCount] = createSignal(0);
  const [revokeTarget, setRevokeTarget] = createSignal<PairedDeviceSummary | null>(null);
  const [revokingDevice, setRevokingDevice] = createSignal(false);

  // 本地 Harness 配置与风控护栏（当外部未注入共享数组时回落至面板局部快照）
  const [localHarnessList, setLocalHarnessList] = createSignal<readonly HarnessRuntimeConfigItem[]>(
    [],
  );
  const [agyEnabledDraft, setAgyEnabledDraft] = createSignal(true);
  const [agyCustomPathDraft, setAgyCustomPathDraft] = createSignal("");
  const [agyConcurrencyDraft, setAgyConcurrencyDraft] = createSignal("2");
  const [savingAgyConfig, setSavingAgyConfig] = createSignal(false);
  const [harnessOpError, setHarnessOpError] = createSignal<string | null>(null);
  const [harnessSaveNote, setHarnessSaveNote] = createSignal<string | null>(null);
  const [localResettingHarnessId, setLocalResettingHarnessId] = createSignal<string | null>(null);

  const effectiveHarnessConfigs = () => props.harnessConfigs ?? localHarnessList();
  const activeResettingHarnessId = () =>
    props.resettingHarnessId !== undefined ? props.resettingHarnessId : localResettingHarnessId();
  const openCircuitHarnesses = () =>
    effectiveHarnessConfigs().filter((item) => item.circuitState === "open");
  const agyConfigItem = () => effectiveHarnessConfigs().find((item) => item.harnessId === "agy");
  const showByokAdvisory = () =>
    remoteStatus()?.enabled === true ||
    props.hostStatus?.remoteGatewayEnabled === true ||
    agyConfigItem()?.deploymentAdvisory === "remote_headless_byok_recommended";

  createEffect(() => {
    const agy = agyConfigItem();
    if (agy && !savingAgyConfig()) {
      setAgyEnabledDraft(agy.enabled);
      setAgyCustomPathDraft(agy.customProgram ?? "");
      const clamped = Math.min(3, Math.max(1, agy.maxConcurrentProcesses));
      setAgyConcurrencyDraft(String(clamped));
    }
  });

  const refreshHarnessConfigs = async () => {
    if (props.onRefreshHarnessConfigs) {
      await props.onRefreshHarnessConfigs();
      return;
    }
    const t = props.transport;
    if (!t) return;
    try {
      const res = await t.sendCommand(props.nextRequestId(), "harness_config_list", {});
      setLocalHarnessList(res.harnesses);
    } catch (err) {
      setHarnessOpError(err instanceof Error ? err.message : String(err));
    }
  };

  const refreshRemoteOpsState = async (activeTransport: SessionTransportPort) => {
    try {
      const [gw, pending, devs] = await Promise.all([
        activeTransport.sendCommand(props.nextRequestId(), "remote_status", {}),
        activeTransport.sendCommand(props.nextRequestId(), "pairing_requests_list", {}),
        activeTransport.sendCommand(props.nextRequestId(), "device_list", {}),
      ]);
      setRemoteStatus(gw);
      setPendingRequests(pending.requests);
      setDevices(devs.devices);
      setTamperedCount(devs.tamperedRecordCount);
    } catch (err) {
      setRemoteOpError(err instanceof Error ? err.message : String(err));
    }
  };

  createEffect(() => {
    const activeTransport = props.transport;
    if (!activeTransport) return;

    void refreshRemoteOpsState(activeTransport);
    void refreshHarnessConfigs();
    const unsubDevices = activeTransport.subscribeWatch("paired_devices", (frame) => {
      setDevices(frame.state);
    });
    const pollTimer = setInterval(() => {
      void activeTransport
        .sendCommand(props.nextRequestId(), "pairing_requests_list", {})
        .then((res) => setPendingRequests(res.requests))
        .catch(() => {});
    }, 2500);
    const countdownTimer = setInterval(() => {
      setNowMs(Date.now());
    }, 1000);

    onCleanup(() => {
      unsubDevices();
      clearInterval(pollTimer);
      clearInterval(countdownTimer);
    });
  });

  const handlePrepareEnableRemote = async () => {
    const t = props.transport;
    if (!t || inspectingRemote() || enablingRemote()) return;
    setRemoteOpError(null);
    const listenAddr = listenAddrInput().trim() || "127.0.0.1:0";
    if (tlsModeSelect() === "custom_certificate") {
      const cert = certPemPath().trim();
      const key = keyPemPath().trim();
      if (!cert || !key) {
        setRemoteOpError("选择自定义证书模式时，必须成对填写证书链 PEM 与私钥 PEM 路径");
        return;
      }
      if (!props.inspectTlsCert) {
        setRemoteOpError("当前运行时未提供 TLS 证书本地预检桥接");
        return;
      }
      setInspectingRemote(true);
      try {
        const inspected = await props.inspectTlsCert(cert, key);
        setPendingEnableConfirm({
          listenAddr,
          tlsModeLabel: inspected.mode || "custom_certificate",
          spkiGrouped: inspected.spkiGroupedFingerprint,
          tlsCertPemPath: cert,
          tlsKeyPemPath: key,
        });
      } catch (err) {
        setRemoteOpError(err instanceof Error ? err.message : String(err));
      } finally {
        setInspectingRemote(false);
      }
      return;
    }

    const identityFp = props.hostStatus?.identityFingerprint ?? "";
    setPendingEnableConfirm({
      listenAddr,
      tlsModeLabel: "SelfSignedSpkiPinned",
      spkiGrouped: formatSpkiGrouped(identityFp),
      tlsCertPemPath: null,
      tlsKeyPemPath: null,
    });
  };

  const handleConfirmEnableRemote = async () => {
    const t = props.transport;
    const plan = pendingEnableConfirm();
    if (!t || !plan || enablingRemote()) return;
    setEnablingRemote(true);
    setRemoteOpError(null);
    try {
      const status = await t.sendCommand(props.nextRequestId(), "remote_enable", {
        listenAddr: plan.listenAddr,
        tlsCertPemPath: plan.tlsCertPemPath,
        tlsKeyPemPath: plan.tlsKeyPemPath,
      });
      setRemoteStatus(status);
      setPendingEnableConfirm(null);
      const snap = await t.sendCommand(props.nextRequestId(), "host_status", {});
      props.onHostStatusUpdated(snap);
      await refreshHarnessConfigs();
    } catch (err) {
      setRemoteOpError(err instanceof Error ? err.message : String(err));
    } finally {
      setEnablingRemote(false);
    }
  };

  const handleDisableRemote = async () => {
    const t = props.transport;
    if (!t || disablingRemote()) return;
    setDisablingRemote(true);
    setRemoteOpError(null);
    try {
      const status = await t.sendCommand(props.nextRequestId(), "remote_disable", {});
      setRemoteStatus(status);
      setPairingCodeResult(null);
      const snap = await t.sendCommand(props.nextRequestId(), "host_status", {});
      props.onHostStatusUpdated(snap);
      await refreshHarnessConfigs();
    } catch (err) {
      setRemoteOpError(err instanceof Error ? err.message : String(err));
    } finally {
      setDisablingRemote(false);
    }
  };

  const handleSaveAgyConfig = async () => {
    const t = props.transport;
    if (!t || savingAgyConfig()) return;
    setSavingAgyConfig(true);
    setHarnessOpError(null);
    setHarnessSaveNote(null);
    const parsedLimit = Number.parseInt(agyConcurrencyDraft(), 10);
    const maxConcurrentProcesses = Number.isFinite(parsedLimit)
      ? Math.min(3, Math.max(1, parsedLimit))
      : 2;
    const customTrimmed = agyCustomPathDraft().trim();
    try {
      const updated = await t.sendCommand(props.nextRequestId(), "harness_config_update", {
        harnessId: "agy",
        enabled: agyEnabledDraft(),
        customProgram: customTrimmed.length > 0 ? customTrimmed : null,
        maxConcurrentProcesses,
      });
      if (props.onHarnessConfigUpdated) {
        props.onHarnessConfigUpdated(updated);
      } else {
        setLocalHarnessList((prev) =>
          prev.some((h) => h.harnessId === updated.harnessId)
            ? prev.map((h) => (h.harnessId === updated.harnessId ? updated : h))
            : [...prev, updated],
        );
      }
      await refreshHarnessConfigs();
      setHarnessSaveNote("已保存 Antigravity (agy) 本地运行配置与并发上限。");
    } catch (err) {
      setHarnessOpError(err instanceof Error ? err.message : String(err));
    } finally {
      setSavingAgyConfig(false);
    }
  };

  const handleResetCircuit = async (harnessId: string) => {
    if (props.onResetHarnessCircuit) {
      await props.onResetHarnessCircuit(harnessId);
      return;
    }
    const t = props.transport;
    if (!t || activeResettingHarnessId()) return;
    setLocalResettingHarnessId(harnessId);
    setHarnessOpError(null);
    try {
      const resetItem = await t.sendCommand(props.nextRequestId(), "harness_circuit_reset", {
        harnessId,
      });
      if (props.onHarnessConfigUpdated) {
        props.onHarnessConfigUpdated(resetItem);
      } else {
        setLocalHarnessList((prev) =>
          prev.map((h) => (h.harnessId === resetItem.harnessId ? resetItem : h)),
        );
      }
    } catch (err) {
      setHarnessOpError(err instanceof Error ? err.message : String(err));
    } finally {
      setLocalResettingHarnessId(null);
    }
  };

  const handleIssuePairingCode = async () => {
    const t = props.transport;
    if (!t || issuingPairingCode()) return;
    setRemoteOpError(null);
    setPairingCopyMsg(null);
    const check = validatePairingIssueParams(advertiseUrlInput(), ttlInput());
    if (!check.ok) {
      setRemoteOpError(check.message);
      return;
    }
    setIssuingPairingCode(true);
    try {
      const issued = await t.sendCommand(props.nextRequestId(), "remote_pairing_code", {
        advertiseUrl: check.advertiseUrl,
        ttlSeconds: check.ttlSeconds,
      });
      setPairingCodeResult(issued);
      setNowMs(Date.now());
      await refreshRemoteOpsState(t);
    } catch (err) {
      setRemoteOpError(err instanceof Error ? err.message : String(err));
    } finally {
      setIssuingPairingCode(false);
    }
  };

  const handleCopyPairingCode = async (code: string) => {
    try {
      if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(code);
        setPairingCopyMsg("已安全复制配对码（请注意短期有效，切勿粘贴至公共日志）");
      } else {
        setPairingCopyMsg("当前环境不支持系统剪贴板写入");
      }
    } catch {
      setPairingCopyMsg("写入系统剪贴板失败");
    }
  };

  const handleDecidePairingRequest = async (requestId: string, approve: boolean) => {
    const t = props.transport;
    if (!t || decidingRequest()) return;
    setDecidingRequest(true);
    setRemoteOpError(null);
    try {
      await t.sendCommand(props.nextRequestId(), "pairing_request_decide", {
        requestId,
        approve,
      });
      setApproveTarget(null);
      await refreshRemoteOpsState(t);
    } catch (err) {
      setRemoteOpError(err instanceof Error ? err.message : String(err));
    } finally {
      setDecidingRequest(false);
    }
  };

  const handleConfirmRevokeDevice = async () => {
    const t = props.transport;
    const target = revokeTarget();
    if (!t || !target || revokingDevice()) return;
    setRevokingDevice(true);
    setRemoteOpError(null);
    try {
      await t.sendCommand(props.nextRequestId(), "device_revoke", {
        deviceId: target.deviceId,
      });
      setRevokeTarget(null);
      await refreshRemoteOpsState(t);
    } catch (err) {
      setRemoteOpError(err instanceof Error ? err.message : String(err));
    } finally {
      setRevokingDevice(false);
    }
  };

  const remainingPairingSeconds = () => {
    const res = pairingCodeResult();
    if (!res) return 0;
    return Math.max(0, Math.ceil((res.expiresAtMs - nowMs()) / 1000));
  };

  const handleRefreshStatus = async () => {
    const t = props.transport;
    if (!t || refreshingStatus()) return;
    setRefreshingStatus(true);
    try {
      const snap = await t.sendCommand(props.nextRequestId(), "host_status", {});
      props.onHostStatusUpdated(snap);
    } catch (err) {
      props.onReportBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setRefreshingStatus(false);
    }
  };

  const handleAddPreset = () => {
    const harnessId =
      presetHarnessSelect() === "__custom__"
        ? presetCustomHarness().trim()
        : presetHarnessSelect().trim();
    const res = addWorkspacePreset(props.presets, {
      label: presetLabel(),
      workspacePath: presetPath(),
      harnessId,
    });
    if (!res.ok) {
      setPresetError(res.message);
      return;
    }
    setPresetError(null);
    props.onUpdatePresets(res.presets);
    setPresetLabel("");
    setPresetPath("");
  };

  const handleRunDoctor = async () => {
    const t = props.transport;
    if (!t || runningDoctor()) return;
    setRunningDoctor(true);
    props.onReportBanner(null);
    try {
      const summary = await t.sendCommand(props.nextRequestId(), "host_doctor", {});
      setDoctorReport(summary);
      setDoctorRedactionIssues(validateDoctorRedaction(summary));
    } catch (err) {
      props.onReportBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setRunningDoctor(false);
    }
  };

  const handleCreateBackup = async () => {
    const t = props.transport;
    if (!t || creatingBackup()) return;
    const validation = validateBackupOutputPath(backupPath());
    if (!validation.ok) {
      setBackupValidationErr(validation.message);
      return;
    }
    setBackupValidationErr(null);
    setCreatingBackup(true);
    props.onReportBanner(null);
    try {
      const created = await t.sendCommand(props.nextRequestId(), "host_backup_create", {
        outputPath: validation.cleanPath,
      });
      setBackupResult(created);
    } catch (err) {
      props.onReportBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setCreatingBackup(false);
    }
  };

  const handleOpenShutdownConfirm = async () => {
    let baseDesc =
      "确定停止后台 Auriga 宿主进程（auri daemon）？停止后所有活跃会话与客户端连接将断开。";
    if (props.queryCloseGuard) {
      try {
        const guard = await props.queryCloseGuard();
        if (guard.shouldWarn) {
          baseDesc = `检测到当前存在 ${guard.activeRuns} 个活跃运行任务与 ${guard.pendingApprovals} 项待决审批。若继续停机，活跃任务将被强制终止！`;
        }
      } catch {
        // 查询失败时保持默认安全告警提示，不阻塞停机确认弹窗。
      }
    }
    setShutdownWarnText(baseDesc);
    setShutdownOpen(true);
  };

  const handleConfirmShutdown = async () => {
    const t = props.transport;
    if (!t || shutdownBusy()) return;
    setShutdownBusy(true);
    try {
      await t.sendCommand(props.nextRequestId(), "host_shutdown", {});
      setShutdownOpen(false);
      props.onReportBanner("已向宿主发送停机指令，后台守护即将优雅退出。");
    } catch (err) {
      props.onReportBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setShutdownBusy(false);
    }
  };

  return (
    <section class="ops-panel scroll-region" data-testid="host-ops-panel">
      <div class="ops-grid">
        <article class="ops-card" data-testid="host-ops-status-card">
          <div class="ops-card-header">
            <strong>实时宿主状态 (HostStatus)</strong>
            <button
              type="button"
              class="desktop-button tl-btn-compact"
              data-testid="host-status-refresh-btn"
              disabled={refreshingStatus()}
              onClick={() => void handleRefreshStatus()}
            >
              {refreshingStatus() ? "刷新中…" : "刷新状态"}
            </button>
          </div>

          <Show
            when={props.hostStatus}
            fallback={<div class="tl-meta-muted">尚未收到实时宿主状态快照。</div>}
          >
            {(status) => (
              <dl class="ops-kv-list selectable-content">
                <div class="ops-kv-row">
                  <dt>节点 ID (nodeId)</dt>
                  <dd>{status().nodeId}</dd>
                </div>
                <div class="ops-kv-row">
                  <dt>产品版本</dt>
                  <dd>{status().productVersion}</dd>
                </div>
                <div class="ops-kv-row">
                  <dt>协议版本</dt>
                  <dd>v{status().protocolVersion}</dd>
                </div>
                <div class="ops-kv-row">
                  <dt>活跃会话数</dt>
                  <dd>{status().activeSessions}</dd>
                </div>
                <div class="ops-kv-row">
                  <dt>远程网关</dt>
                  <dd>{status().remoteGatewayEnabled ? "已开启" : "已关闭"}</dd>
                </div>
              </dl>
            )}
          </Show>
        </article>

        <article class="ops-card" data-testid="host-ops-doctor-card">
          <div class="ops-card-header">
            <strong>环境脱敏诊断 (host_doctor)</strong>
            <button
              type="button"
              class="desktop-button desktop-button-primary tl-btn-compact"
              data-testid="host-doctor-btn"
              disabled={runningDoctor()}
              onClick={() => void handleRunDoctor()}
            >
              {runningDoctor() ? "诊断中…" : "运行环境诊断"}
            </button>
          </div>

          <Show when={doctorReport()}>
            {(report) => (
              <div class="ops-doctor-box" data-testid="host-doctor-result">
                <pre class="tl-code-block selectable-content">
                  <code>{formatDoctorReportText(report())}</code>
                </pre>
                <Show when={(report().harnesses ?? []).length > 0}>
                  <div class="ops-preset-list" data-testid="host-doctor-harnesses-list">
                    <For each={report().harnesses ?? []}>
                      {(h) => (
                        <div class="ops-harness-item" data-testid={`doctor-harness-${h.harnessId}`}>
                          <strong>
                            {h.harnessId} · {h.binaryFound ? "可执行已就绪" : "未探测到二进制"}
                          </strong>
                          <span class="tl-meta-muted ext-path-text">
                            并发：{h.activeProcesses}/{h.maxConcurrentProcesses} · 熔断：
                            {h.circuitState} ({h.circuitReason}) · 合规：{h.deploymentAdvisory}
                          </span>
                          <Show when={h.binaryPath}>
                            {(p) => <span class="tl-meta-muted ext-path-text">路径：{p()}</span>}
                          </Show>
                          <span class="tl-meta-muted ext-path-text">{h.guardrailNotice}</span>
                        </div>
                      )}
                    </For>
                  </div>
                </Show>
                <div class="tl-meta-muted">
                  {doctorRedactionIssues().length === 0
                    ? "脱敏核验通过：仅含允许字段且零凭据泄漏。"
                    : `脱敏告警：${doctorRedactionIssues().join("；")}`}
                </div>
              </div>
            )}
          </Show>
        </article>

        <article class="ops-card" data-testid="host-ops-harness-card">
          <div class="ops-card-header">
            <strong>本地节点 Harness 与风控护栏</strong>
            <button
              type="button"
              class="desktop-button tl-btn-compact"
              data-testid="harness-config-refresh-btn"
              onClick={() => void refreshHarnessConfigs()}
            >
              刷新列表
            </button>
          </div>

          <Show when={harnessOpError()}>
            {(err) => (
              <div class="tl-error-note ext-path-text" data-testid="harness-ops-error">
                {err()}
              </div>
            )}
          </Show>

          <Show when={openCircuitHarnesses().length > 0}>
            <div class="ops-banner-warning" data-testid="ops-harness-circuit-banner">
              <For each={openCircuitHarnesses()}>
                {(item) => (
                  <div class="ops-preset-item">
                    <div class="ops-preset-meta">
                      <strong>
                        {item.harnessId} 风控熔断开启 ({item.circuitReason})
                      </strong>
                      <span class="ext-path-text">
                        {item.circuitDetail ?? "已触发风控或鉴权保护，请核查后手动重置熔断。"}
                      </span>
                    </div>
                    <button
                      type="button"
                      class="desktop-button desktop-button-primary tl-btn-compact"
                      data-testid={`ops-reset-circuit-${item.harnessId}`}
                      disabled={activeResettingHarnessId() === item.harnessId}
                      onClick={() => void handleResetCircuit(item.harnessId)}
                    >
                      {activeResettingHarnessId() === item.harnessId
                        ? "重置中…"
                        : "手动重置熔断"}
                    </button>
                  </div>
                )}
              </For>
            </div>
          </Show>

          <Show when={showByokAdvisory()}>
            <div class="ops-banner-advisory" data-testid="harness-agy-byok-advisory">
              <strong>远程 / 无头环境 BYOK 合规建议</strong>
              <span class="tl-meta-muted ext-path-text">
                检测到远程网关已开启或处于无头远程部署环境。建议优先使用商业 API Key
                按量接入或在本机单租户下低并发运行（agy 上限 1..=3），禁止共享凭证或无头轮询池。
              </span>
            </div>
          </Show>

          <div class="ops-preset-list" data-testid="harness-runtime-list">
            <For each={effectiveHarnessConfigs()}>
              {(item) => (
                <div class="ops-harness-item" data-testid={`harness-runtime-item-${item.harnessId}`}>
                  <div class="ops-card-header">
                    <strong>
                      {item.harnessId} · {item.enabled ? "已启用" : "已禁用"}
                    </strong>
                    <span class="tl-meta-muted">
                      并发 {item.activeProcesses}/{item.maxConcurrentProcesses}（上限{" "}
                      {item.maxConcurrentProcessesLimit}）· {item.circuitState}
                    </span>
                  </div>
                  <Show when={item.customProgram ?? item.detectedProgram}>
                    {(bin) => <span class="tl-meta-muted ext-path-text">程序：{bin()}</span>}
                  </Show>
                </div>
              )}
            </For>
          </div>

          <div class="ops-subsection" data-testid="harness-agy-config-form">
            <strong>Antigravity (agy) 本地防风控配置</strong>
            <label class="ops-checkbox-label">
              <input
                type="checkbox"
                data-testid="harness-agy-enabled-checkbox"
                checked={agyEnabledDraft()}
                onChange={(e) => setAgyEnabledDraft(e.currentTarget.checked)}
              />
              <span>启用本地 Antigravity (agy) ACP 运行时</span>
            </label>
            <input
              type="text"
              class="desktop-input"
              data-testid="harness-agy-custom-path-input"
              placeholder="可选：自定义原生可执行路径（留空则自动探测 PATH；Windows 须为 .exe）"
              value={agyCustomPathDraft()}
              onInput={(e) => setAgyCustomPathDraft(e.currentTarget.value)}
            />
            <div class="ops-inline-row">
              <SelectField
                testId="harness-agy-concurrency-select"
                ariaLabel="agy 并发进程上限"
                options={AGY_CONCURRENCY_OPTIONS}
                value={agyConcurrencyDraft()}
                onChange={setAgyConcurrencyDraft}
              />
              <button
                type="button"
                class="desktop-button desktop-button-primary tl-btn-compact"
                data-testid="harness-agy-save-btn"
                disabled={savingAgyConfig()}
                onClick={() => void handleSaveAgyConfig()}
              >
                {savingAgyConfig() ? "保存中…" : "保存 agy 配置"}
              </button>
            </div>
            <Show when={harnessSaveNote()}>
              {(note) => (
                <div class="tl-meta-muted" data-testid="harness-agy-save-note">
                  {note()}
                </div>
              )}
            </Show>
          </div>
        </article>

        <article class="ops-card" data-testid="host-ops-presets-card">
          <div class="ops-card-header">
            <strong>常用工作区与 Harness 预设</strong>
            <span class="tl-meta-muted">{props.presets.length} 项</span>
          </div>

          <div class="ops-form-stack">
            <input
              type="text"
              class="desktop-input"
              data-testid="preset-label-input"
              placeholder="预设显示标签（可选）"
              value={presetLabel()}
              onInput={(e) => setPresetLabel(e.currentTarget.value)}
            />
            <input
              type="text"
              class="desktop-input"
              data-testid="preset-path-input"
              placeholder="工作区物理路径"
              value={presetPath()}
              onInput={(e) => setPresetPath(e.currentTarget.value)}
            />
            <div class="ops-inline-row">
              <SelectField
                testId="preset-harness-select"
                ariaLabel="预设 Harness"
                options={PRESET_HARNESS_OPTIONS}
                value={presetHarnessSelect()}
                onChange={setPresetHarnessSelect}
              />
              <Show when={presetHarnessSelect() === "__custom__"}>
                <input
                  type="text"
                  class="desktop-input"
                  data-testid="preset-custom-harness-input"
                  placeholder="自定义 Harness ID"
                  value={presetCustomHarness()}
                  onInput={(e) => setPresetCustomHarness(e.currentTarget.value)}
                />
              </Show>
              <button
                type="button"
                class="desktop-button desktop-button-primary tl-btn-compact"
                data-testid="preset-add-btn"
                onClick={handleAddPreset}
              >
                添加预设
              </button>
            </div>
            <Show when={presetError()}>
              {(err) => <div class="tl-error-note">{err()}</div>}
            </Show>
          </div>

          <div class="ops-preset-list">
            <For each={props.presets}>
              {(preset) => (
                <div class="ops-preset-item" data-testid={`preset-item-${preset.id}`}>
                  <div class="ops-preset-meta">
                    <strong>{preset.label}</strong>
                    <span class="tl-meta-muted ext-path-text">
                      {preset.workspacePath} · {preset.harnessId}
                    </span>
                  </div>
                  <div class="ops-inline-row">
                    <button
                      type="button"
                      class="desktop-button tl-btn-compact"
                      data-testid={`preset-apply-${preset.id}`}
                      onClick={() => props.onApplyPreset(preset)}
                    >
                      应用
                    </button>
                    <button
                      type="button"
                      class="desktop-button desktop-button-danger tl-btn-compact"
                      data-testid={`preset-remove-${preset.id}`}
                      onClick={() =>
                        props.onUpdatePresets(removeWorkspacePreset(props.presets, preset.id))
                      }
                    >
                      删除
                    </button>
                  </div>
                </div>
              )}
            </For>
          </div>
        </article>

        <article class="ops-card" data-testid="host-ops-backup-card">
          <div class="ops-card-header">
            <strong>一致性备份向导 (host_backup_create)</strong>
          </div>

          <div class="ops-form-stack">
            <input
              type="text"
              class="desktop-input"
              data-testid="host-backup-path-input"
              placeholder="输入备份封包输出路径（如 D:/Backups/auriga.auribak）"
              value={backupPath()}
              onInput={(e) => setBackupPath(e.currentTarget.value)}
            />
            <Show when={backupValidationErr()}>
              {(err) => (
                <div class="tl-error-note" data-testid="host-backup-error">
                  {err()}
                </div>
              )}
            </Show>
            <button
              type="button"
              class="desktop-button desktop-button-primary"
              data-testid="host-backup-create-btn"
              disabled={creatingBackup()}
              onClick={() => void handleCreateBackup()}
            >
              {creatingBackup() ? "创建一致备份中…" : "创建一致性备份封包"}
            </button>
          </div>

          <Show when={backupResult()}>
            {(res) => (
              <div class="ops-backup-result selectable-content" data-testid="host-backup-result">
                <dl class="ops-kv-list">
                  <div class="ops-kv-row">
                    <dt>输出路径</dt>
                    <dd class="ext-path-text">{res().outputPath}</dd>
                  </div>
                  <div class="ops-kv-row">
                    <dt>节点标识</dt>
                    <dd>{res().nodeId}</dd>
                  </div>
                  <div class="ops-kv-row">
                    <dt>身份指纹</dt>
                    <dd class="ext-path-text">{res().identityFingerprint}</dd>
                  </div>
                  <div class="ops-kv-row">
                    <dt>Control Schema</dt>
                    <dd>v{res().controlSchemaVersion}</dd>
                  </div>
                  <div class="ops-kv-row">
                    <dt>control.db SHA-256</dt>
                    <dd class="ext-path-text">{res().controlDbSha256}</dd>
                  </div>
                  <div class="ops-kv-row">
                    <dt>封包大小</dt>
                    <dd>{res().byteLen} B</dd>
                  </div>
                </dl>
                <div class="ops-restore-callout" data-testid="host-backup-restore-hint">
                  <div>恢复须在交互式终端运行以下命令并完成真人确认（桌面界面不开放直接覆盖恢复）：</div>
                  <pre class="tl-code-block">
                    <code>{buildTerminalRestoreCommand(res().outputPath)}</code>
                  </pre>
                </div>
              </div>
            )}
          </Show>
        </article>

        <article class="ops-card" data-testid="host-ops-remote-card">
          <div class="ops-card-header">
            <strong>远程网关与设备接入管理</strong>
            <button
              type="button"
              class="desktop-button tl-btn-compact"
              data-testid="remote-ops-refresh-btn"
              onClick={() => props.transport && void refreshRemoteOpsState(props.transport)}
            >
              刷新远程状态
            </button>
          </div>

          <Show when={remoteOpError()}>
            {(err) => (
              <div class="tl-error-note" data-testid="remote-ops-error">
                {err()}
              </div>
            )}
          </Show>

          <dl class="ops-kv-list selectable-content" data-testid="remote-gateway-status-box">
            <div class="ops-kv-row">
              <dt>网关状态</dt>
              <dd data-testid="remote-gateway-enabled-badge">
                {remoteStatus()?.enabled ? "已开启 (Direct TLS 1.3)" : "已关闭（仅本机可用）"}
              </dd>
            </div>
            <Show when={remoteStatus()?.listenAddr}>
              {(addr) => (
                <div class="ops-kv-row">
                  <dt>监听地址</dt>
                  <dd class="ext-path-text" data-testid="remote-gateway-listen-addr">
                    {addr()}
                  </dd>
                </div>
              )}
            </Show>
            <Show when={remoteStatus()?.tlsMode}>
              {(mode) => (
                <div class="ops-kv-row">
                  <dt>TLS 模式</dt>
                  <dd data-testid="remote-gateway-tls-mode">{mode()}</dd>
                </div>
              )}
            </Show>
            <Show when={remoteStatus()?.tlsSpkiFingerprint}>
              {(fp) => (
                <div class="ops-kv-row">
                  <dt>叶证书 SPKI 指纹</dt>
                  <dd class="ext-path-text" data-testid="remote-gateway-spki">
                    {formatSpkiGrouped(fp())}
                  </dd>
                </div>
              )}
            </Show>
            <div class="ops-kv-row">
              <dt>活跃远程连接 / 配对窗口</dt>
              <dd>
                {remoteStatus()?.activeRemoteConnections ?? 0} 连接 ·{" "}
                {remoteStatus()?.activePairingWindows ?? 0} 配对窗口
              </dd>
            </div>
          </dl>

          <Show
            when={remoteStatus()?.enabled}
            fallback={
              <div class="ops-form-stack" data-testid="remote-enable-form">
                <input
                  type="text"
                  class="desktop-input"
                  data-testid="remote-listen-addr-input"
                  placeholder="监听地址（留空默认 127.0.0.1:0）"
                  value={listenAddrInput()}
                  onInput={(e) => setListenAddrInput(e.currentTarget.value)}
                />
                <SelectField
                  testId="remote-tls-mode-select"
                  ariaLabel="选择远程网关 TLS 模式"
                  options={TLS_MODE_OPTIONS}
                  value={tlsModeSelect()}
                  onChange={setTlsModeSelect}
                />
                <Show when={tlsModeSelect() === "custom_certificate"}>
                  <input
                    type="text"
                    class="desktop-input"
                    data-testid="remote-cert-pem-input"
                    placeholder="PEM 证书链路径（如 D:/Certs/server.crt）"
                    value={certPemPath()}
                    onInput={(e) => setCertPemPath(e.currentTarget.value)}
                  />
                  <input
                    type="text"
                    class="desktop-input"
                    data-testid="remote-key-pem-input"
                    placeholder="PEM 私钥路径（如 D:/Certs/server.key）"
                    value={keyPemPath()}
                    onInput={(e) => setKeyPemPath(e.currentTarget.value)}
                  />
                </Show>
                <button
                  type="button"
                  class="desktop-button desktop-button-primary"
                  data-testid="remote-enable-btn"
                  disabled={inspectingRemote() || enablingRemote()}
                  onClick={() => void handlePrepareEnableRemote()}
                >
                  {inspectingRemote() ? "正在校验证书…" : "开启远程网关"}
                </button>
              </div>
            }
          >
            <div class="ops-form-stack">
              <button
                type="button"
                class="desktop-button desktop-button-danger"
                data-testid="remote-disable-btn"
                disabled={disablingRemote()}
                onClick={() => void handleDisableRemote()}
              >
                {disablingRemote() ? "正在关闭…" : "关闭远程网关"}
              </button>

              <div class="ops-subsection" data-testid="remote-pairing-issue-section">
                <div class="tl-meta-muted">
                  纯直连点对点模式（无中心中继服务器），请确保通告地址与宿主端口对远端设备网络可达。
                </div>
                <input
                  type="text"
                  class="desktop-input"
                  data-testid="remote-advertise-url-input"
                  placeholder="可选通告地址（例如 https://192.168.1.10:8443）"
                  value={advertiseUrlInput()}
                  onInput={(e) => setAdvertiseUrlInput(e.currentTarget.value)}
                />
                <div class="ops-inline-row">
                  <input
                    type="text"
                    class="desktop-input"
                    data-testid="remote-pairing-ttl-input"
                    placeholder="有效期秒数 (30-600)"
                    value={ttlInput()}
                    onInput={(e) => setTtlInput(e.currentTarget.value)}
                  />
                  <button
                    type="button"
                    class="desktop-button desktop-button-primary tl-btn-compact"
                    data-testid="remote-issue-pairing-code-btn"
                    disabled={issuingPairingCode()}
                    onClick={() => void handleIssuePairingCode()}
                  >
                    {issuingPairingCode() ? "签发中…" : "生成短期配对码"}
                  </button>
                </div>

                <Show when={pairingCodeResult()}>
                  {(issued) => (
                    <div class="ops-backup-result" data-testid="remote-issued-pairing-card">
                      <dl class="ops-kv-list selectable-content">
                        <div class="ops-kv-row">
                          <dt>节点标识</dt>
                          <dd class="ext-path-text">{issued().nodeId}</dd>
                        </div>
                        <div class="ops-kv-row">
                          <dt>通告地址</dt>
                          <dd class="ext-path-text">{issued().advertiseUrl}</dd>
                        </div>
                        <div class="ops-kv-row">
                          <dt>绑定 SPKI 指纹</dt>
                          <dd class="ext-path-text">
                            {formatSpkiGrouped(issued().tlsSpkiFingerprint)}
                          </dd>
                        </div>
                        <div class="ops-kv-row">
                          <dt>剩余有效期</dt>
                          <dd data-testid="remote-pairing-countdown">
                            {remainingPairingSeconds()} 秒
                          </dd>
                        </div>
                      </dl>
                      <div class="ops-inline-row">
                        <button
                          type="button"
                          class="desktop-button tl-btn-compact"
                          data-testid="remote-copy-pairing-code-btn"
                          onClick={() => void handleCopyPairingCode(issued().pairingCode)}
                        >
                          复制配对码
                        </button>
                        <Show when={pairingCopyMsg()}>
                          {(msg) => (
                            <span class="tl-meta-muted" data-testid="remote-copy-feedback">
                              {msg()}
                            </span>
                          )}
                        </Show>
                      </div>
                    </div>
                  )}
                </Show>
              </div>
            </div>
          </Show>

          <div class="ops-subsection" data-testid="remote-pending-requests-section">
            <div class="ops-card-header">
              <strong>待审 2A 配对请求队列</strong>
              <span class="tl-meta-muted">{pendingRequests().length} 项</span>
            </div>
            <Show
              when={pendingRequests().length > 0}
              fallback={<div class="tl-meta-muted">当前无待审批在线配对请求。</div>}
            >
              <div class="ops-preset-list">
                <For each={pendingRequests()}>
                  {(req) => (
                    <div class="ops-preset-item" data-testid={`pending-pairing-${req.requestId}`}>
                      <div class="ops-preset-meta selectable-content">
                        <div class="ops-inline-row">
                          <strong>
                            {req.requestId} · {req.role}
                          </strong>
                          <span
                            class={req.role === "notifier" ? "wb-pill wb-pill-warn" : "wb-pill"}
                            data-testid={`pending-role-badge-${req.requestId}`}
                          >
                            {formatPairingRoleLabel(req.role)}
                          </span>
                        </div>
                        <Show when={req.role === "notifier"}>
                          <span
                            class="tl-meta-muted"
                            data-testid={`pending-role-warning-${req.requestId}`}
                          >
                            受限只读作用域警示：批准后仅授予 RemoteNotifier 加密摘要（AttentionDigest）订阅权限，无会话读写、输入或审批控制权。
                          </span>
                        </Show>
                        <span class="tl-meta-muted ext-path-text">
                          设备：{req.deviceId}
                        </span>
                        <span class="tl-meta-muted ext-path-text">
                          公钥指纹：{formatSpkiGrouped(req.publicKeyFingerprint)}
                        </span>
                        <span class="tl-meta-muted">
                          提交：{req.createdAtMs} · 过期：{req.expiresAtMs}
                        </span>
                      </div>
                      <div class="ops-inline-row">
                        <button
                          type="button"
                          class="desktop-button desktop-button-primary tl-btn-compact"
                          data-testid={`pairing-approve-btn-${req.requestId}`}
                          disabled={decidingRequest()}
                          onClick={() => setApproveTarget(req)}
                        >
                          批准
                        </button>
                        <button
                          type="button"
                          class="desktop-button desktop-button-danger tl-btn-compact"
                          data-testid={`pairing-reject-btn-${req.requestId}`}
                          disabled={decidingRequest()}
                          onClick={() => void handleDecidePairingRequest(req.requestId, false)}
                        >
                          拒绝
                        </button>
                      </div>
                    </div>
                  )}
                </For>
              </div>
            </Show>
          </div>

          <div class="ops-subsection" data-testid="remote-paired-devices-section">
            <div class="ops-card-header">
              <strong>已配对信任设备清单</strong>
              <span class="tl-meta-muted" data-testid="remote-devices-summary">
                {devices().length} 台 · 篡改检测 {tamperedCount()}
              </span>
              <span class="tl-meta-muted" data-testid="remote-devices-role-counts">
                {(() => {
                  const counts = summarizePairedDevicesRoles(devices());
                  return `客户端 ${counts.clientCount} · 通知中继 ${counts.notifierCount}（有效 ${counts.activeNotifierCount}）`;
                })()}
              </span>
            </div>
            <Show when={tamperedCount() > 0}>
              <div class="tl-error-note" data-testid="remote-tamper-warning">
                检测到 {tamperedCount()} 条签名失效记录已被拒载保留！
              </div>
            </Show>
            <Show
              when={devices().length > 0}
              fallback={<div class="tl-meta-muted">暂无已配对信任设备。</div>}
            >
              <div class="ops-preset-list">
                <For each={devices()}>
                  {(dev) => {
                    const bindingBadge = formatDevicePushBindingBadge(dev);
                    return (
                      <div class="ops-preset-item" data-testid={`paired-device-${dev.deviceId}`}>
                        <div class="ops-preset-meta selectable-content">
                          <div class="ops-inline-row">
                            <strong>
                              {dev.deviceId} · {dev.role} · gen {dev.authGeneration}
                            </strong>
                            <span
                              class={dev.role === "notifier" ? "wb-pill wb-pill-warn" : "wb-pill"}
                              data-testid={`device-role-badge-${dev.deviceId}`}
                            >
                              {formatPairingRoleLabel(dev.role)}
                            </span>
                          </div>
                          <span class="tl-meta-muted ext-path-text">
                            指纹：
                            {dev.publicKeyFingerprint
                              ? formatSpkiGrouped(dev.publicKeyFingerprint)
                              : "未记录"}
                          </span>
                          <div class="ops-inline-row">
                            <span
                              class="wb-pill"
                              data-testid={`device-status-pill-${dev.deviceId}`}
                            >
                              {dev.revoked ? "已撤销 (revoked)" : "已授权 (active)"}
                            </span>
                            <span
                              class={bindingBadge.configured ? "wb-pill wb-pill-run" : "wb-pill"}
                              data-testid={`device-push-binding-badge-${dev.deviceId}`}
                            >
                              {bindingBadge.label}
                            </span>
                          </div>
                        </div>
                        <Show when={!dev.revoked}>
                          <button
                            type="button"
                            class="desktop-button desktop-button-danger tl-btn-compact"
                            data-testid={`device-revoke-btn-${dev.deviceId}`}
                            onClick={() => setRevokeTarget(dev)}
                          >
                            撤销设备
                          </button>
                        </Show>
                      </div>
                    );
                  }}
                </For>
              </div>
            </Show>
          </div>
        </article>

        <Show when={props.grantedScope === "local_owner" || props.grantedScope === "local_admin"}>
          <div class="ops-card-wide" data-testid="host-ops-storage-card">
            <NodeStoragePanel
              nodeId={props.hostStatus?.nodeId || props.nodeId}
              nodeKind="local"
              grantedScope={props.grantedScope}
              transport={props.transport}
              nextRequestId={props.nextRequestId}
              onStatsLoaded={props.onStorageStatsLoaded}
              onReportBanner={props.onReportBanner}
            />
          </div>
        </Show>

        <article class="ops-card ops-card-danger" data-testid="host-ops-shutdown-card">
          <div class="ops-card-header">
            <strong>宿主生命周期控制 (host_shutdown)</strong>
          </div>
          <p class="tl-meta-muted">
            关闭桌面窗口默认保持后台守护进程存活；仅在需要彻底停机维护或更换实例时执行停机。
          </p>
          <button
            type="button"
            class="desktop-button desktop-button-danger"
            data-testid="host-shutdown-btn"
            onClick={() => void handleOpenShutdownConfirm()}
          >
            停止后台宿主
          </button>
        </article>
      </div>

      <ConfirmDialog
        open={shutdownOpen()}
        testId="host-shutdown-confirm-dialog"
        title="确认停止后台宿主"
        description={shutdownWarnText()}
        confirmLabel={shutdownBusy() ? "停机中…" : "确认停止宿主"}
        cancelLabel="取消"
        danger={true}
        busy={shutdownBusy()}
        onCancel={() => setShutdownOpen(false)}
        onConfirm={() => void handleConfirmShutdown()}
      />

      <ConfirmDialog
        open={pendingEnableConfirm() !== null}
        testId="remote-enable-confirm-dialog"
        title="确认开启 Direct TLS 1.3 远程网关"
        description={`监听地址：${pendingEnableConfirm()?.listenAddr ?? ""}；TLS 模式：${pendingEnableConfirm()?.tlsModeLabel ?? ""}；叶证书 SPKI 指纹：${pendingEnableConfirm()?.spkiGrouped ?? ""}。确认开启后，外部持短期配对码或已配对客户端将可接入当前宿主。`}
        confirmLabel={enablingRemote() ? "开启中…" : "确认开启远程网关"}
        cancelLabel="取消"
        danger={false}
        busy={enablingRemote()}
        onCancel={() => setPendingEnableConfirm(null)}
        onConfirm={() => void handleConfirmEnableRemote()}
      />

      <ConfirmDialog
        open={approveTarget() !== null}
        testId="pairing-approve-confirm-dialog"
        title={
          approveTarget()
            ? describePairingApproveConfirm(approveTarget()!).title
            : "确认批准 2A 设备配对"
        }
        description={
          approveTarget() ? describePairingApproveConfirm(approveTarget()!).description : ""
        }
        confirmLabel={decidingRequest() ? "写入账本中…" : "确认批准配对"}
        cancelLabel="取消"
        danger={false}
        busy={decidingRequest()}
        onCancel={() => setApproveTarget(null)}
        onConfirm={() => {
          const req = approveTarget();
          if (req) void handleDecidePairingRequest(req.requestId, true);
        }}
      />

      <ConfirmDialog
        open={revokeTarget() !== null}
        testId="device-revoke-confirm-dialog"
        title={
          revokeTarget() ? describeDeviceRevokeConfirm(revokeTarget()!).title : "确认撤销已配对设备"
        }
        description={revokeTarget() ? describeDeviceRevokeConfirm(revokeTarget()!).description : ""}
        confirmLabel={revokingDevice() ? "撤销中…" : "确认撤销设备"}
        cancelLabel="取消"
        danger={true}
        busy={revokingDevice()}
        onCancel={() => setRevokeTarget(null)}
        onConfirm={() => void handleConfirmRevokeDevice()}
      />
    </section>
  );
}
