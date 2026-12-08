/**
 * 设置 → 环境节点标签页：
 * - `remote_only` 模式一键开启本机宿主（`desktop_enable_local_host`）；
 * - 本机守护二次确认停机（`host_shutdown`）与重连（`desktop_reconnect_host`）；
 * - 远程节点专属二次确认移除（`desktop_remove_remote_node`，仅断本地并释放暂存附件租约，零改远端）；
 * - 失败关闭配对抽屉 + 仅 `local_owner`/`local_admin` 可见的本机远程网关与 2A 设备账本。
 */

import { For, Show, createMemo, createSignal } from "solid-js";
import type {
  AccessScope,
  PairedDeviceSummary,
  PendingPairingRequestSummary,
  RemoteGatewayStatusResult,
  RemotePairingCodeResult,
  RemotePeerRole,
} from "@auriga/contract-client";
import { Icon } from "../../components/ui/Icon.js";
import { useEscapeHandler } from "../layout/escape-context.js";
import type { DesktopStartupMode } from "../platform-port.js";
import { LocalGatewaySection } from "./LocalGatewaySection.js";
import { PairingDrawer } from "./PairingDrawer.js";
import { resolveSettingsCapabilities } from "./settings-helpers.js";

export interface SettingsEnvironmentNode {
  readonly nodeId: string;
  readonly label: string;
  readonly kind: "local" | "remote";
  readonly grantedScope?: AccessScope | undefined;
  readonly url: string;
  readonly spkiGroupedFingerprint: string;
  readonly connected: boolean;
  readonly serverVersion?: string | undefined;
  readonly pendingAttachmentCount?: number | undefined;
  readonly errorMessage?: string | null | undefined;
}

export interface EnvironmentsTabProps {
  readonly grantedScope: AccessScope;
  readonly startupMode: DesktopStartupMode;
  readonly nodes: readonly SettingsEnvironmentNode[];
  readonly busy: boolean;
  readonly pairingBusy: boolean;
  readonly pairingError: string | null;
  readonly hostIdentityFingerprint: string;
  readonly gatewayStatus: RemoteGatewayStatusResult | null;
  readonly gatewayBusy: boolean;
  readonly gatewayError: string | null;
  readonly pendingPairingRequests: readonly PendingPairingRequestSummary[];
  readonly pairedDevices: readonly PairedDeviceSummary[];
  readonly onEnableLocalHost: () => Promise<void>;
  readonly onReconnectLocalHost: () => Promise<void>;
  readonly onShutdownLocalHost: () => Promise<void>;
  readonly onRemoveRemoteNode: (nodeId: string) => Promise<void>;
  readonly onReconnectRemoteNode?: ((nodeId: string) => Promise<void>) | undefined;
  readonly onSubmitPairing: (rawCode: string, label: string | null) => Promise<void>;
  readonly onEnableGateway: (listenAddr: string) => Promise<void>;
  readonly onDisableGateway: () => Promise<void>;
  readonly onIssuePairingCode: () => Promise<RemotePairingCodeResult | null>;
  readonly onDecidePairingRequest: (
    requestId: string,
    approve: boolean,
    grantedRole: RemotePeerRole,
  ) => Promise<void>;
  readonly onRevokeDevice: (deviceId: string) => Promise<void>;
}

export function EnvironmentsTab(props: EnvironmentsTabProps) {
  const [searchQuery, setSearchQuery] = createSignal("");
  const [pairingOpen, setPairingOpen] = createSignal(false);
  const [confirmShutdownOpen, setConfirmShutdownOpen] = createSignal(false);
  const [confirmRemoveNodeId, setConfirmRemoveNodeId] = createSignal<string | null>(null);

  const caps = createMemo(() => resolveSettingsCapabilities(props.grantedScope));
  const hasLocalNode = createMemo(() => props.nodes.some((n) => n.kind === "local"));
  const filteredNodes = createMemo(() => {
    const q = searchQuery().trim().toLowerCase();
    if (!q) return props.nodes;
    return props.nodes.filter(
      (n) =>
        n.label.toLowerCase().includes(q) ||
        n.nodeId.toLowerCase().includes(q) ||
        n.url.toLowerCase().includes(q),
    );
  });

  useEscapeHandler(() => {
    if (confirmRemoveNodeId()) {
      return {
        id: "settings-env-remove-confirm",
        tier: "modal_substate",
        onEscape: () => setConfirmRemoveNodeId(null),
      };
    }
    if (confirmShutdownOpen()) {
      return {
        id: "settings-env-shutdown-confirm",
        tier: "modal_substate",
        onEscape: () => setConfirmShutdownOpen(false),
      };
    }
    return null;
  });

  const handleConfirmShutdown = async () => {
    await props.onShutdownLocalHost();
    setConfirmShutdownOpen(false);
  };

  const handleConfirmRemove = async (nodeId: string) => {
    await props.onRemoveRemoteNode(nodeId);
    setConfirmRemoveNodeId(null);
  };

  const handlePairingSubmit = async (code: string, label: string | null) => {
    await props.onSubmitPairing(code, label);
    setPairingOpen(false);
  };

  return (
    <div style={{ display: "flex", "flex-direction": "column", gap: "14px" }} data-testid="settings-tab-environments">
      <div class="aw-settings-section-head">
        <div>
          <h3 class="aw-settings-h3">环境节点</h3>
          <p class="aw-settings-desc">管理本机宿主守护与远端 TLS 固定指纹节点连接。</p>
        </div>

        <div class="aw-settings-actions">
          <Show when={props.startupMode === "remote_only" && !hasLocalNode()}>
            <button
              type="button"
              class="aw-settings-btn aw-settings-btn-primary"
              data-testid="env-enable-local-host-btn"
              disabled={props.busy}
              onClick={() => void props.onEnableLocalHost()}
            >
              <Icon name="power" size={13} />
              <span>开启本机宿主</span>
            </button>
          </Show>
          <Show when={caps().canAccessSessions}>
            <button
              type="button"
              class="aw-settings-btn"
              data-testid="env-open-pairing-btn"
              onClick={() => setPairingOpen((v) => !v)}
            >
              <Icon name="plus" size={13} />
              <span>配对接入远程节点</span>
            </button>
          </Show>
        </div>
      </div>

      <PairingDrawer
        open={pairingOpen()}
        busy={props.pairingBusy}
        errorMessage={props.pairingError}
        onClose={() => setPairingOpen(false)}
        onSubmitPairing={handlePairingSubmit}
      />

      <input
        type="text"
        class="aw-settings-input"
        placeholder="按节点名称、ID 或端点筛选..."
        data-testid="env-search-input"
        value={searchQuery()}
        onInput={(e) => setSearchQuery(e.currentTarget.value)}
      />

      <div style={{ display: "flex", "flex-direction": "column", gap: "10px" }}>
        <Show
          when={filteredNodes().length > 0}
          fallback={
            <div class="aw-settings-card aw-settings-desc" data-testid="env-empty-state">
              暂无匹配的环境节点。可点击上方「开启本机宿主」或「配对接入远程节点」。
            </div>
          }
        >
          <For each={filteredNodes()}>
            {(node) => (
              <div class="aw-settings-card" data-testid={`env-node-card-${node.nodeId}`}>
                <div class="aw-settings-row">
                  <div style={{ display: "flex", "align-items": "center", gap: "8px", "min-width": "0" }}>
                    <Icon name={node.kind === "local" ? "laptop" : "server"} size={15} />
                    <div>
                      <div style={{ display: "flex", "align-items": "center", gap: "6px", "flex-wrap": "wrap" }}>
                        <strong class="aw-settings-card-title">{node.label}</strong>
                        <span class="aw-settings-badge" data-tone={node.connected ? "ok" : "warn"}>
                          {node.connected ? "已连接" : "已断开"}
                        </span>
                        <span class="aw-settings-badge">
                          {node.kind === "local" ? "本机宿主" : "远程节点"}
                        </span>
                      </div>
                      <div class="aw-settings-desc aw-mono-code">
                        {node.nodeId} · {node.url} · SPKI {node.spkiGroupedFingerprint}
                      </div>
                    </div>
                  </div>

                  <div class="aw-settings-actions">
                    <Show when={node.kind === "local" && caps().canManageLocalHost}>
                      <Show
                        when={node.connected}
                        fallback={
                          <button
                            type="button"
                            class="aw-settings-btn aw-settings-btn-primary"
                            data-testid="env-reconnect-local-btn"
                            disabled={props.busy}
                            onClick={() => void props.onReconnectLocalHost()}
                          >
                            <Icon name="refresh-cw" size={13} />
                            <span>重新连接宿主</span>
                          </button>
                        }
                      >
                        <button
                          type="button"
                          class="aw-settings-btn aw-settings-btn-warn"
                          data-testid="env-shutdown-local-btn"
                          disabled={props.busy}
                          onClick={() => setConfirmShutdownOpen(true)}
                        >
                          <Icon name="power" size={13} />
                          <span>停止后台守护</span>
                        </button>
                      </Show>
                    </Show>

                    <Show when={node.kind === "remote"}>
                      <Show when={!node.connected && props.onReconnectRemoteNode}>
                        <button
                          type="button"
                          class="aw-settings-btn"
                          data-testid={`env-reconnect-remote-${node.nodeId}`}
                          disabled={props.busy}
                          onClick={() => void props.onReconnectRemoteNode?.(node.nodeId)}
                        >
                          重试连接
                        </button>
                      </Show>
                      <button
                        type="button"
                        class="aw-settings-btn aw-settings-btn-danger"
                        data-testid={`env-remove-remote-btn-${node.nodeId}`}
                        disabled={props.busy}
                        onClick={() => setConfirmRemoveNodeId(node.nodeId)}
                      >
                        <Icon name="plug-zap" size={13} />
                        <span>移除远程节点</span>
                      </button>
                    </Show>
                  </div>
                </div>

                <Show when={node.errorMessage}>
                  {(err) => (
                    <div class="aw-settings-alert" data-tone="danger">
                      {err()}
                    </div>
                  )}
                </Show>

                {/* 本机守护停机二次确认 */}
                <Show when={node.kind === "local" && confirmShutdownOpen()}>
                  <div
                    class="aw-settings-alert"
                    data-tone="warn"
                    data-testid="env-shutdown-confirm-dialog"
                  >
                    <strong class="aw-settings-card-title">确认停止本机后台守护进程吗？</strong>
                    <span>
                      停机后本机活跃进程池将优雅关闭，可在终端执行离线恢复命令或随时点击「重新连接宿主」恢复。
                    </span>
                    <div class="aw-settings-actions" style={{ "justify-content": "flex-end" }}>
                      <button
                        type="button"
                        class="aw-settings-btn"
                        data-testid="env-shutdown-cancel"
                        onClick={() => setConfirmShutdownOpen(false)}
                      >
                        取消
                      </button>
                      <button
                        type="button"
                        class="aw-settings-btn aw-settings-btn-warn"
                        data-testid="env-shutdown-confirm"
                        disabled={props.busy}
                        onClick={() => void handleConfirmShutdown()}
                      >
                        确认停止本机守护
                      </button>
                    </div>
                  </div>
                </Show>

                {/* 远程节点移除二次确认 */}
                <Show when={node.kind === "remote" && confirmRemoveNodeId() === node.nodeId}>
                  <div
                    class="aw-settings-alert"
                    data-tone="danger"
                    data-testid={`env-remove-confirm-dialog-${node.nodeId}`}
                  >
                    <strong class="aw-settings-card-title">确认移除远程节点「{node.label}」？</strong>
                    <span>
                      此操作仅断开本地连接、擦除本地配对记录并释放{" "}
                      {node.pendingAttachmentCount ?? 0} 个未发送暂存附件租约，绝不会修改或删除远端真实会话。
                    </span>
                    <div class="aw-settings-actions" style={{ "justify-content": "flex-end" }}>
                      <button
                        type="button"
                        class="aw-settings-btn"
                        data-testid={`env-remove-cancel-${node.nodeId}`}
                        onClick={() => setConfirmRemoveNodeId(null)}
                      >
                        取消
                      </button>
                      <button
                        type="button"
                        class="aw-settings-btn aw-settings-btn-danger"
                        data-testid={`env-remove-confirm-${node.nodeId}`}
                        disabled={props.busy}
                        onClick={() => void handleConfirmRemove(node.nodeId)}
                      >
                        断开并释放本地暂存租约
                      </button>
                    </div>
                  </div>
                </Show>
              </div>
            )}
          </For>
        </Show>
      </div>

      {/* 仅 local_owner / local_admin 可见的本机远程网关与 2A 设备账本 */}
      <Show when={caps().canViewLocalGateway && hasLocalNode()}>
        <LocalGatewaySection
          status={props.gatewayStatus}
          hostIdentityFingerprint={props.hostIdentityFingerprint}
          pendingRequests={props.pendingPairingRequests}
          devices={props.pairedDevices}
          busy={props.gatewayBusy}
          errorMessage={props.gatewayError}
          onEnableGateway={props.onEnableGateway}
          onDisableGateway={props.onDisableGateway}
          onIssuePairingCode={props.onIssuePairingCode}
          onDecidePairingRequest={props.onDecidePairingRequest}
          onRevokeDevice={props.onRevokeDevice}
        />
      </Show>
    </div>
  );
}
