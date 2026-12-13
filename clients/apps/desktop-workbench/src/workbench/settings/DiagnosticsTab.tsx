/**
 * 设置 → 维护与诊断三卡片：
 * 1) `host_doctor` 系统健康自检（仅本机管理员，含脱敏白名单校验）；
 * 2) 多节点切换 `storage_stats` 与二次确认 `storage_compact_cold`（`remote_client` 可访问但隐匿物理路径）；
 * 3) `host_backup_create` `.auribak` 备份卡（强制物理绝对路径校验，拦截 `~` 与相对路径，仅展示只读终端恢复命令）。
 */

import { For, Show, createEffect, createMemo, createSignal } from "solid-js";
import type {
  AccessScope,
  HostBackupCreatedResult,
  HostDoctorSummary,
  StorageCompactColdResult,
  StorageStatsResult,
} from "@auriga/contract-client";
import { Icon } from "../../components/ui/Icon.js";
import { useEscapeHandler } from "../layout/escape-context.js";
import { buildTerminalRestoreCommand, formatDoctorReportText } from "../ops-helpers.js";
import { formatBytes } from "../storage-helpers.js";
import {
  checkDoctorReportRedaction,
  resolveSettingsCapabilities,
  validatePhysicalAbsoluteBackupPath,
} from "./settings-helpers.js";

export interface DiagnosticsNodeTarget {
  readonly nodeId: string;
  readonly label: string;
  readonly kind: "local" | "remote";
  readonly grantedScope?: AccessScope | undefined;
  readonly connected: boolean;
}

export interface DiagnosticsTabProps {
  readonly grantedScope: AccessScope;
  readonly nodes: readonly DiagnosticsNodeTarget[];
  readonly activeStorageNodeId: string;
  readonly onSelectStorageNode: (nodeId: string) => void;
  readonly doctorReport: HostDoctorSummary | null;
  readonly doctorBusy: boolean;
  readonly onRunDoctor: () => Promise<void>;
  readonly storageStats: StorageStatsResult | null;
  readonly storageBusy: boolean;
  readonly compactResult: StorageCompactColdResult | null;
  readonly onRefreshStorage: (nodeId: string) => Promise<void>;
  readonly onCompactStorage: (nodeId: string) => Promise<void>;
  readonly backupBusy: boolean;
  readonly backupResult: HostBackupCreatedResult | null;
  readonly backupError: string | null;
  readonly onCreateBackup: (physicalAbsPath: string) => Promise<void>;
}

export function DiagnosticsTab(props: DiagnosticsTabProps) {
  const [compactConfirmOpen, setCompactConfirmOpen] = createSignal(false);
  const [backupPathInput, setBackupPathInput] = createSignal(
    "C:\\Auriga\\backups\\auriga-node.auribak",
  );
  const [backupPathError, setBackupPathError] = createSignal<string | null>(null);
  const [copiedRestoreCmd, setCopiedRestoreCmd] = createSignal(false);

  const caps = createMemo(() => resolveSettingsCapabilities(props.grantedScope));
  const connectedNodes = createMemo(() => props.nodes.filter((n) => n.connected));
  const currentStorageNode = createMemo(
    () =>
      connectedNodes().find((n) => n.nodeId === props.activeStorageNodeId) ??
      connectedNodes()[0] ??
      null,
  );
  const doctorRedactionIssues = createMemo(() =>
    props.doctorReport ? checkDoctorReportRedaction(props.doctorReport) : [],
  );

  createEffect(() => {
    if (!caps().canAccessStorage) return;
    const node = currentStorageNode();
    if (node && node.nodeId !== props.activeStorageNodeId) {
      props.onSelectStorageNode(node.nodeId);
    }
  });

  useEscapeHandler(() =>
    compactConfirmOpen()
      ? {
          id: "settings-diag-compact-confirm",
          tier: "modal_substate",
          onEscape: () => setCompactConfirmOpen(false),
        }
      : null,
  );

  const handleSubmitBackup = async () => {
    const check = validatePhysicalAbsoluteBackupPath(backupPathInput());
    if (!check.ok) {
      setBackupPathError(check.message);
      return;
    }
    setBackupPathError(null);
    await props.onCreateBackup(check.cleanPath);
  };

  const restoreCmd = createMemo(() => {
    const target =
      props.backupResult?.outputPath || backupPathInput().trim() || "/var/backups/auriga.auribak";
    return buildTerminalRestoreCommand(target);
  });

  const handleCopyRestore = async () => {
    try {
      if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(restoreCmd());
        setCopiedRestoreCmd(true);
      }
    } catch {
      setCopiedRestoreCmd(false);
    }
  };

  const handleConfirmCompact = async () => {
    const node = currentStorageNode();
    if (!node) return;
    await props.onCompactStorage(node.nodeId);
    setCompactConfirmOpen(false);
  };

  const showStoragePath = createMemo(() => {
    const node = currentStorageNode();
    if (!node || node.kind !== "local") {
      return false;
    }
    if (node.grantedScope !== undefined) {
      return resolveSettingsCapabilities(node.grantedScope).canViewStorageHostPath;
    }
    return caps().canViewStorageHostPath;
  });

  const visibleNativeDirs = createMemo(() => {
    const dirs = props.storageStats?.nativeHarnessDirs ?? [];
    if (showStoragePath()) {
      return dirs;
    }
    return dirs.map((entry) => ({ ...entry, displayPath: null }));
  });

  return (
    <div style={{ display: "flex", "flex-direction": "column", gap: "14px" }} data-testid="settings-tab-diagnostics">
      <div>
        <h3 class="aw-settings-h3">维护与诊断</h3>
        <p class="aw-settings-desc">本机环境脱敏自检、多节点冷态存储瘦身与宿主机物理路径备份。</p>
      </div>

      {/* 卡片 1：host_doctor 系统健康自检（仅本机管理员） */}
      <Show when={caps().canRunHostDoctor}>
        <div class="aw-settings-card" data-testid="diag-doctor-card">
          <div class="aw-settings-row">
            <div style={{ display: "flex", "align-items": "center", gap: "6px" }}>
              <Icon name="stethoscope" size={15} />
              <strong class="aw-settings-card-title">系统健康自检（host_doctor）</strong>
            </div>
            <button
              type="button"
              class="aw-settings-btn"
              data-testid="diag-run-doctor-btn"
              disabled={props.doctorBusy}
              onClick={() => void props.onRunDoctor()}
            >
              {props.doctorBusy ? "自检中..." : "运行健康自检"}
            </button>
          </div>

          <Show when={doctorRedactionIssues().length > 0}>
            <div class="aw-settings-alert" data-tone="danger">
              脱敏校验失败：{doctorRedactionIssues().join("；")}
            </div>
          </Show>

          <Show when={props.doctorReport}>
            {(report) => (
              <pre class="aw-settings-code-box" data-testid="diag-doctor-report">
                {formatDoctorReportText(report())}
              </pre>
            )}
          </Show>
        </div>
      </Show>

      {/* 卡片 2：多节点 storage_stats 与冷态瘦身 */}
      <Show when={caps().canAccessStorage}>
        <div class="aw-settings-card" data-testid="diag-storage-card">
          <div class="aw-settings-row">
            <div style={{ display: "flex", "align-items": "center", gap: "6px" }}>
              <Icon name="database" size={15} />
              <strong class="aw-settings-card-title">存储占用账单与冷态瘦身</strong>
            </div>
            <div class="aw-settings-actions">
              <button
                type="button"
                class="aw-settings-btn"
                data-testid="diag-storage-refresh-btn"
                disabled={props.storageBusy || !currentStorageNode()}
                onClick={() => {
                  const n = currentStorageNode();
                  if (n) void props.onRefreshStorage(n.nodeId);
                }}
              >
                刷新账单
              </button>
              <button
                type="button"
                class="aw-settings-btn aw-settings-btn-warn"
                data-testid="diag-storage-compact-open-btn"
                disabled={props.storageBusy || !currentStorageNode()}
                onClick={() => setCompactConfirmOpen(true)}
              >
                冷态压缩瘦身
              </button>
            </div>
          </div>

          {/* 多节点自定义按钮切换器（零原生 <select>） */}
          <div class="aw-settings-actions" data-testid="diag-storage-node-switcher">
            <For each={connectedNodes()}>
              {(node) => (
                <button
                  type="button"
                  class="aw-settings-btn"
                  data-active={currentStorageNode()?.nodeId === node.nodeId ? "true" : "false"}
                  data-testid={`diag-storage-node-${node.nodeId}`}
                  onClick={() => {
                    props.onSelectStorageNode(node.nodeId);
                    void props.onRefreshStorage(node.nodeId);
                  }}
                >
                  {node.label}
                </button>
              )}
            </For>
          </div>

          <Show when={props.storageStats}>
            {(st) => (
              <div class="aw-settings-grid-3" data-testid="diag-storage-metrics">
                <div class="aw-settings-card-sub">
                  <span class="aw-settings-desc">control.db</span>
                  <strong class="aw-mono-code aw-settings-metric-value">{formatBytes(st().controlDbBytes)}</strong>
                </div>
                <div class="aw-settings-card-sub">
                  <span class="aw-settings-desc">transcript.db</span>
                  <strong class="aw-mono-code aw-settings-metric-value">{formatBytes(st().transcriptDbBytes)}</strong>
                </div>
                <div class="aw-settings-card-sub">
                  <span class="aw-settings-desc">blobs/ 总占用</span>
                  <strong class="aw-mono-code aw-settings-metric-value">{formatBytes(st().blobsTotalBytes)}</strong>
                </div>
              </div>
            )}
          </Show>

          <Show
            when={showStoragePath()}
            fallback={
              <div class="aw-settings-desc" data-testid="diag-storage-path-hidden">
                {caps().canViewStorageHostPath
                  ? "当前所选远程节点不暴露宿主机物理目录"
                  : "远程访问范围已脱敏隐匿宿主机物理路径"}
              </div>
            }
          >
            <div class="aw-settings-card-sub" data-testid="diag-storage-host-path">
              <strong class="aw-settings-card-title">宿主机参考目录（仅本机管理可见）</strong>
              <For each={visibleNativeDirs()}>
                {(dir) => (
                  <div class="aw-settings-code-box" data-testid={`diag-native-dir-${dir.harnessId}`}>
                    {dir.harnessId}: {dir.displayPath ?? "已隐匿"}（{formatBytes(dir.byteLen)} · {dir.fileCount} 文件）
                  </div>
                )}
              </For>
            </div>
          </Show>

          <Show when={props.compactResult}>
            {(res) => (
              <div class="aw-settings-alert" data-tone="ok" data-testid="diag-compact-result">
                本轮瘦身完成：折叠 {res().compactedItems} 条过程条目，释放{" "}
                {formatBytes(res().freedBlobBytes)} 物理存储。
              </div>
            )}
          </Show>

          <Show when={compactConfirmOpen()}>
            <div class="aw-settings-alert" data-tone="warn" data-testid="diag-compact-confirm-dialog">
              <strong class="aw-settings-card-title">确认执行 L1 冷态无损瘦身？</strong>
              <span>将对已归档与完结子代理过程条目执行可逆折叠并清理孤儿 Blob 引用。</span>
              <div class="aw-settings-actions" style={{ "justify-content": "flex-end" }}>
                <button
                  type="button"
                  class="aw-settings-btn"
                  data-testid="diag-compact-cancel"
                  onClick={() => setCompactConfirmOpen(false)}
                >
                  取消
                </button>
                <button
                  type="button"
                  class="aw-settings-btn aw-settings-btn-warn"
                  data-testid="diag-compact-confirm"
                  disabled={props.storageBusy}
                  onClick={() => void handleConfirmCompact()}
                >
                  确认执行瘦身
                </button>
              </div>
            </div>
          </Show>
        </div>
      </Show>

      {/* 卡片 3：host_backup_create（仅本机管理员，强制物理绝对路径校验） */}
      <Show when={caps().canCreateBackup}>
        <div class="aw-settings-card" data-testid="diag-backup-card">
          <div style={{ display: "flex", "align-items": "center", gap: "6px" }}>
            <Icon name="hard-drive-download" size={15} />
            <strong class="aw-settings-card-title">一致性快照备份（.auribak）</strong>
          </div>
          <p class="aw-settings-desc">
            后台守护不经过 Shell 展开波浪号 `~` 与相对路径，请填写宿主机物理绝对路径；恢复须在停机状态下由终端人工确认执行。
          </p>

          <div class="aw-settings-row">
            <input
              type="text"
              class="aw-settings-input aw-settings-input-mono"
              style={{ flex: "1 1 220px" }}
              data-testid="diag-backup-path-input"
              value={backupPathInput()}
              onInput={(e) => {
                setBackupPathInput(e.currentTarget.value);
                setBackupPathError(null);
              }}
            />
            <button
              type="button"
              class="aw-settings-btn aw-settings-btn-primary"
              data-testid="diag-backup-create-btn"
              disabled={props.backupBusy}
              onClick={() => void handleSubmitBackup()}
            >
              {props.backupBusy ? "备份写入中..." : "生成 .auribak 备份"}
            </button>
          </div>

          <Show when={backupPathError() ?? props.backupError}>
            {(err) => (
              <div
                class="aw-settings-alert"
                data-tone="danger"
                data-testid="diag-backup-error"
              >
                {err()}
              </div>
            )}
          </Show>

          <Show when={props.backupResult}>
            {(res) => (
              <div class="aw-settings-alert" data-tone="ok" data-testid="diag-backup-result">
                <div>
                  <strong>已生成一致性备份：</strong>
                  <span class="aw-mono-code">{res().outputPath}</span>（{formatBytes(res().byteLen)}）
                </div>
                <div class="aw-settings-desc aw-mono-code">
                  SHA-256: {res().controlDbSha256}
                </div>
              </div>
            )}
          </Show>

          <div class="aw-settings-card-sub" data-testid="diag-backup-restore-cmd-box">
            <div class="aw-settings-row">
              <span class="aw-settings-desc">终端离线恢复命令（只读展示，禁止在界面直接覆盖恢复）</span>
              <button
                type="button"
                class="aw-settings-btn"
                data-testid="diag-copy-restore-btn"
                onClick={() => void handleCopyRestore()}
              >
                <Icon name="copy" size={12} />
                <span>{copiedRestoreCmd() ? "已复制命令" : "复制恢复命令"}</span>
              </button>
            </div>
            <code class="aw-settings-code-box" data-testid="diag-backup-restore-cmd">
              {restoreCmd()}
            </code>
          </div>
        </div>
      </Show>
    </div>
  );
}
