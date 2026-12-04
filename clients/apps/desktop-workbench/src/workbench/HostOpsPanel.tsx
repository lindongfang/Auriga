/**
 * 按连接权限裁剪的宿主运维、工作区/Harness 预设管理、脱敏诊断、一致性备份向导与停机面板。
 *
 * 严格遵守 `styles -> components -> workbench` 单向分层、零 `innerHTML`、零原生 `<select>`，
 * 且遵循 ADR-0016：备份恢复必须在交互式终端执行 `auri backup restore --input <PATH>`，WebView 不提供覆盖恢复按钮。
 */

import { For, Show, createSignal } from "solid-js";
import type {
  HostBackupCreatedResult,
  HostDoctorSummary,
  HostStatusSnapshot,
  SessionTransportPort,
} from "@auriga/contract-client";
import { ConfirmDialog } from "../components/ConfirmDialog.js";
import { SelectField, type SelectFieldOption } from "../components/SelectField.js";
import type { CloseGuardSummary } from "./platform-port.js";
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
  { value: "__custom__", label: "自定义 Harness ID…" },
];

export interface HostOpsPanelProps {
  readonly transport: SessionTransportPort | null;
  readonly hostStatus: HostStatusSnapshot | null;
  readonly presets: readonly WorkspacePreset[];
  readonly nextRequestId: () => string;
  readonly queryCloseGuard?: (() => Promise<CloseGuardSummary>) | undefined;
  readonly onUpdatePresets: (next: readonly WorkspacePreset[]) => void;
  readonly onApplyPreset: (preset: WorkspacePreset) => void;
  readonly onHostStatusUpdated: (snapshot: HostStatusSnapshot) => void;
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
                <div class="tl-meta-muted">
                  {doctorRedactionIssues().length === 0
                    ? "脱敏核验通过：仅含允许字段且零凭据泄漏。"
                    : `脱敏告警：${doctorRedactionIssues().join("；")}`}
                </div>
              </div>
            )}
          </Show>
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
    </section>
  );
}
