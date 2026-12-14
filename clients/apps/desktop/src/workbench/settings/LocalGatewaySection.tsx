/**
 * 本机远程网关与 2A 设备账本治理区块（仅 `local_owner` / `local_admin` 可见）。
 *
 * - 网关热开启二次确认（回显监听地址、TLS 模式与分组 SPKI 指纹）；
 * - 单次配对码签发与倒计时刷新（严禁将 `pairingToken` 渲染到 DOM）；
 * - 待审 2A 请求支持确认原角色或单向降级为 `notifier`（`RemoteNotifier`），严禁提级并展示只读警示；
 * - 已授权设备仅展示脱敏推送绑定摘要与按角色分级二次确认撤销（DOM 零暴露原始 HPKE 公钥或 `pt_*`）。
 */

import { For, Show, createEffect, createMemo, createSignal, onCleanup } from "solid-js";
import type {
  PairedDeviceSummary,
  PendingPairingRequestSummary,
  RemoteGatewayStatusResult,
  RemotePairingCodeResult,
  RemotePeerRole,
} from "@auriga/contract-client";
import { Icon } from "../../components/ui/Icon.js";
import { useEscapeHandler } from "../layout/escape-context.js";
import { formatSpkiGrouped } from "../pairing-helpers.js";
import {
  describeSettingsDeviceRevokePrompt,
  formatDesensitizedPushBindingSummary,
  getAllowedGrantRoles,
  validatePairingGrantRole,
} from "./settings-helpers.js";

export interface LocalGatewaySectionProps {
  readonly status: RemoteGatewayStatusResult | null;
  readonly hostIdentityFingerprint: string;
  readonly pendingRequests: readonly PendingPairingRequestSummary[];
  readonly devices: readonly PairedDeviceSummary[];
  readonly busy: boolean;
  readonly errorMessage: string | null;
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

export function LocalGatewaySection(props: LocalGatewaySectionProps) {
  const [listenAddrInput, setListenAddrInput] = createSignal("127.0.0.1:48443");
  const [enableConfirmOpen, setEnableConfirmOpen] = createSignal(false);
  const [issuedPairing, setIssuedPairing] = createSignal<RemotePairingCodeResult | null>(null);
  const [copyFeedback, setCopyFeedback] = createSignal<string | null>(null);
  const [nowMs, setNowMs] = createSignal(Date.now());

  const [approveTarget, setApproveTarget] = createSignal<PendingPairingRequestSummary | null>(null);
  const [selectedGrantRole, setSelectedGrantRole] = createSignal<RemotePeerRole>("client");
  const [approveRoleError, setApproveRoleError] = createSignal<string | null>(null);
  const [revokeTarget, setRevokeTarget] = createSignal<PairedDeviceSummary | null>(null);

  createEffect(() => {
    const timer = setInterval(() => setNowMs(Date.now()), 1000);
    onCleanup(() => clearInterval(timer));
  });

  useEscapeHandler(() => {
    if (revokeTarget()) {
      return {
        id: "settings-gateway-revoke-confirm",
        tier: "modal_substate",
        onEscape: () => setRevokeTarget(null),
      };
    }
    if (approveTarget()) {
      return {
        id: "settings-gateway-approve-confirm",
        tier: "modal_substate",
        onEscape: () => setApproveTarget(null),
      };
    }
    if (enableConfirmOpen()) {
      return {
        id: "settings-gateway-enable-confirm",
        tier: "modal_substate",
        onEscape: () => setEnableConfirmOpen(false),
      };
    }
    return null;
  });

  const remainingSeconds = createMemo(() => {
    const code = issuedPairing();
    if (!code) return 0;
    return Math.max(0, Math.ceil((code.expiresAtMs - nowMs()) / 1000));
  });

  const countdownLabel = createMemo(() => {
    const secs = remainingSeconds();
    const mm = String(Math.floor(secs / 60)).padStart(2, "0");
    const ss = String(secs % 60).padStart(2, "0");
    return `${mm}:${ss}`;
  });

  const openApproveModal = (req: PendingPairingRequestSummary) => {
    setApproveTarget(req);
    setSelectedGrantRole(req.role === "notifier" ? "notifier" : "client");
    setApproveRoleError(null);
  };

  const handleConfirmEnable = async () => {
    const addr = listenAddrInput().trim() || "127.0.0.1:48443";
    await props.onEnableGateway(addr);
    setEnableConfirmOpen(false);
  };

  const handleIssueCode = async () => {
    setCopyFeedback(null);
    const res = await props.onIssuePairingCode();
    if (res) {
      setIssuedPairing(res);
      setNowMs(Date.now());
    }
  };

  const handleCopyPairingCode = async (code: string) => {
    try {
      if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(code);
        setCopyFeedback("已复制短期配对码至剪贴板");
      } else {
        setCopyFeedback("当前环境不支持剪贴板写入");
      }
    } catch {
      setCopyFeedback("剪贴板复制失败");
    }
  };

  const handleConfirmApprove = async () => {
    const target = approveTarget();
    if (!target) return;
    const check = validatePairingGrantRole(target.role, selectedGrantRole());
    if (!check.ok) {
      setApproveRoleError(check.message);
      return;
    }
    await props.onDecidePairingRequest(target.requestId, true, check.grantedRole);
    setApproveTarget(null);
  };

  const handleRejectRequest = async (req: PendingPairingRequestSummary) => {
    await props.onDecidePairingRequest(req.requestId, false, req.role);
    if (approveTarget()?.requestId === req.requestId) {
      setApproveTarget(null);
    }
  };

  const handleConfirmRevoke = async () => {
    const dev = revokeTarget();
    if (!dev) return;
    await props.onRevokeDevice(dev.deviceId);
    setRevokeTarget(null);
  };

  const gatewayEnabled = () => props.status?.enabled === true;
  const previewSpki = () =>
    formatSpkiGrouped(props.status?.tlsSpkiFingerprint || props.hostIdentityFingerprint);

  return (
    <div class="aw-settings-card" data-testid="local-gateway-section">
      <div class="aw-settings-row">
        <div style={{ display: "flex", "align-items": "center", gap: "8px" }}>
          <Icon name="radio" size={15} />
          <strong class="aw-settings-card-title">本机远程网关与 2A 设备账本</strong>
          <span class="aw-settings-badge" data-tone={gatewayEnabled() ? "ok" : undefined}>
            {gatewayEnabled() ? `监听中 (${props.status?.listenAddr ?? ""})` : "已关闭"}
          </span>
        </div>

        <div class="aw-settings-actions">
          <Show
            when={gatewayEnabled()}
            fallback={
              <button
                type="button"
                class="aw-settings-btn aw-settings-btn-primary"
                data-testid="gateway-prepare-enable-btn"
                disabled={props.busy}
                onClick={() => setEnableConfirmOpen(true)}
              >
                开启本机远程网关
              </button>
            }
          >
            <button
              type="button"
              class="aw-settings-btn aw-settings-btn-warn"
              data-testid="gateway-disable-btn"
              disabled={props.busy}
              onClick={() => void props.onDisableGateway()}
            >
              关闭远程网关
            </button>
          </Show>
        </div>
      </div>

      <Show when={props.errorMessage}>
        {(msg) => (
          <div class="aw-settings-alert" data-tone="danger">
            {msg()}
          </div>
        )}
      </Show>

      {/* 网关热开启确认面板 */}
      <Show when={enableConfirmOpen()}>
        <div class="aw-settings-alert" data-tone="info" data-testid="gateway-enable-confirm">
          <strong class="aw-settings-card-title">确认热开启本机远程 TLS/WSS 网关</strong>
          <label style={{ display: "flex", "flex-direction": "column", gap: "4px" }}>
            <span>监听地址</span>
            <input
              type="text"
              class="aw-settings-input aw-settings-input-mono"
              data-testid="gateway-listen-addr-input"
              value={listenAddrInput()}
              onInput={(e) => setListenAddrInput(e.currentTarget.value)}
            />
          </label>
          <div>
            TLS 证书模式：<span class="aw-mono-code">SelfSignedSpkiPinned</span>
          </div>
          <div>
            绑定 SPKI 指纹：<span class="aw-mono-code">{previewSpki()}</span>
          </div>
          <div class="aw-settings-actions" style={{ "justify-content": "flex-end" }}>
            <button
              type="button"
              class="aw-settings-btn"
              data-testid="gateway-enable-cancel"
              onClick={() => setEnableConfirmOpen(false)}
            >
              取消
            </button>
            <button
              type="button"
              class="aw-settings-btn aw-settings-btn-primary"
              data-testid="gateway-enable-confirm-btn"
              disabled={props.busy}
              onClick={() => void handleConfirmEnable()}
            >
              确认开启监听
            </button>
          </div>
        </div>
      </Show>

      {/* 单次配对码签发与倒计时刷新 */}
      <Show when={gatewayEnabled()}>
        <div class="aw-settings-card-sub" data-testid="gateway-pairing-issue-box">
          <div class="aw-settings-row">
            <div>
              <strong class="aw-settings-card-title">单次短期配对码签发</strong>
              <div class="aw-settings-desc">仅面向受信任客户端粘贴配对，原始认证令牌严禁暴露</div>
            </div>
            <button
              type="button"
              class="aw-settings-btn"
              data-testid="gateway-issue-pairing-btn"
              disabled={props.busy}
              onClick={() => void handleIssueCode()}
            >
              <Icon name="refresh-cw" size={13} />
              <span>{issuedPairing() ? "刷新配对码" : "签发配对码"}</span>
            </button>
          </div>

          <Show when={issuedPairing()}>
            {(issued) => (
              <div class="aw-settings-card-sub" data-testid="gateway-pairing-issued-meta">
                <div class="aw-settings-row">
                  <span>
                    剩余有效期：
                    <strong class="aw-mono-code" data-testid="gateway-pairing-countdown">
                      {remainingSeconds() > 0 ? countdownLabel() : "已过期，请刷新"}
                    </strong>
                  </span>
                  <button
                    type="button"
                    class="aw-settings-btn"
                    data-testid="gateway-copy-pairing-btn"
                    onClick={() => void handleCopyPairingCode(issued().pairingCode)}
                  >
                    <Icon name="copy" size={13} />
                    <span>复制配对码</span>
                  </button>
                </div>
                <div class="aw-settings-desc">
                  通告地址：<span class="aw-mono-code">{issued().advertiseUrl}</span> · 绑定指纹：
                  <span class="aw-mono-code">{formatSpkiGrouped(issued().tlsSpkiFingerprint)}</span>
                </div>
                <Show when={copyFeedback()}>
                  {(msg) => <div class="aw-settings-desc">{msg()}</div>}
                </Show>
              </div>
            )}
          </Show>
        </div>
      </Show>

      {/* 待审 2A 配对请求 */}
      <div class="aw-settings-card-sub" data-testid="gateway-pending-requests">
        <strong class="aw-settings-card-title">待审 2A 配对请求（{props.pendingRequests.length}）</strong>
        <Show
          when={props.pendingRequests.length > 0}
          fallback={<div class="aw-settings-desc">暂无待审核配对请求</div>}
        >
          <For each={props.pendingRequests}>
            {(req) => (
              <div
                class="aw-settings-row"
                data-testid={`pending-pairing-row-${req.requestId}`}
              >
                <div style={{ "min-width": "0", flex: "1 1 200px" }}>
                  <div style={{ display: "flex", "align-items": "center", gap: "6px" }}>
                    <span class="aw-mono-code">{req.deviceId}</span>
                    <span class="aw-settings-badge" data-tone={req.role === "notifier" ? "warn" : "info"}>
                      申请角色：{req.role}
                    </span>
                  </div>
                  <div class="aw-settings-desc aw-mono-code">
                    指纹：{formatSpkiGrouped(req.publicKeyFingerprint)}
                  </div>
                </div>
                <div class="aw-settings-actions">
                  <button
                    type="button"
                    class="aw-settings-btn"
                    data-testid={`pending-reject-${req.requestId}`}
                    disabled={props.busy}
                    onClick={() => void handleRejectRequest(req)}
                  >
                    拒绝
                  </button>
                  <button
                    type="button"
                    class="aw-settings-btn aw-settings-btn-primary"
                    data-testid={`pending-approve-open-${req.requestId}`}
                    disabled={props.busy}
                    onClick={() => openApproveModal(req)}
                  >
                    审核授权
                  </button>
                </div>
              </div>
            )}
          </For>
        </Show>

        {/* 2A 审批与最小权限单向降级弹窗 */}
        <Show when={approveTarget()}>
          {(target) => {
            const allowedRoles = () => getAllowedGrantRoles(target().role);
            return (
              <div
                class="aw-settings-alert"
                data-tone={target().role === "notifier" ? "warn" : "info"}
                data-testid="pairing-approve-dialog"
              >
                <strong class="aw-settings-card-title">2A 设备准入审批：{target().deviceId}</strong>
                <div class="aw-settings-desc aw-mono-code">
                  核对设备公钥指纹：{formatSpkiGrouped(target().publicKeyFingerprint)}
                </div>

                <Show when={target().role === "notifier"}>
                  <div
                    class="aw-settings-alert"
                    data-tone="warn"
                    data-testid="notifier-only-warning"
                  >
                    只读受限警示：该请求申请角色为仅通知审批端（RemoteNotifier），安全策略严禁越权提级为会话客户端（client），仅接收脱敏提醒与审批裁决。
                  </div>
                </Show>

                <div class="aw-settings-grid-2">
                  <For each={allowedRoles()}>
                    {(roleOption) => (
                      <button
                        type="button"
                        class="aw-settings-choice-card"
                        data-active={selectedGrantRole() === roleOption ? "true" : "false"}
                        data-testid={`grant-role-option-${roleOption}`}
                        onClick={() => {
                          setSelectedGrantRole(roleOption);
                          setApproveRoleError(null);
                        }}
                      >
                        <strong>
                          {roleOption === "client"
                            ? "确认原角色（client）"
                            : target().role === "client"
                              ? "按最小权限降级为 RemoteNotifier（notifier）"
                              : "批准为 RemoteNotifier（notifier）"}
                        </strong>
                        <span class="aw-settings-desc">
                          {roleOption === "client"
                            ? "授予完整远程会话读写与连接能力"
                            : "仅接收脱敏 AttentionDigest 与审批交互，零会话正文访问"}
                        </span>
                      </button>
                    )}
                  </For>
                </div>

                <Show when={approveRoleError()}>
                  {(err) => (
                    <div class="aw-settings-alert" data-tone="danger">
                      {err()}
                    </div>
                  )}
                </Show>

                <div class="aw-settings-actions" style={{ "justify-content": "flex-end" }}>
                  <button
                    type="button"
                    class="aw-settings-btn"
                    data-testid="pairing-approve-cancel"
                    onClick={() => setApproveTarget(null)}
                  >
                    取消
                  </button>
                  <button
                    type="button"
                    class="aw-settings-btn aw-settings-btn-primary"
                    data-testid="pairing-approve-confirm"
                    disabled={props.busy}
                    onClick={() => void handleConfirmApprove()}
                  >
                    确认写入信任账本
                  </button>
                </div>
              </div>
            );
          }}
        </Show>
      </div>

      {/* 已授权设备账本 */}
      <div class="aw-settings-card-sub" data-testid="gateway-devices-ledger">
        <strong class="aw-settings-card-title">已授权远程设备（{props.devices.length}）</strong>
        <Show
          when={props.devices.length > 0}
          fallback={<div class="aw-settings-desc">暂无已配对远程设备</div>}
        >
          <For each={props.devices}>
            {(dev) => (
              <div
                class="aw-settings-row"
                data-testid={`paired-device-row-${dev.deviceId}`}
              >
                <div style={{ "min-width": "0", flex: "1 1 200px" }}>
                  <div style={{ display: "flex", "align-items": "center", gap: "6px" }}>
                    <span class="aw-mono-code">{dev.deviceId}</span>
                    <span class="aw-settings-badge" data-tone={dev.revoked ? "danger" : "ok"}>
                      {dev.role === "notifier" ? "RemoteNotifier" : dev.role}
                      {dev.revoked ? " · 已撤销" : ""}
                    </span>
                  </div>
                  <div class="aw-settings-desc aw-mono-code">
                    指纹：{formatSpkiGrouped(dev.publicKeyFingerprint ?? "")}
                  </div>
                  <div class="aw-settings-desc" data-testid={`device-push-summary-${dev.deviceId}`}>
                    {formatDesensitizedPushBindingSummary(dev)}
                  </div>
                </div>
                <Show when={!dev.revoked}>
                  <button
                    type="button"
                    class="aw-settings-btn aw-settings-btn-danger"
                    data-testid={`device-revoke-btn-${dev.deviceId}`}
                    disabled={props.busy}
                    onClick={() => setRevokeTarget(dev)}
                  >
                    撤销授权
                  </button>
                </Show>
              </div>
            )}
          </For>
        </Show>

        {/* 按角色分级二次确认撤销弹窗 */}
        <Show when={revokeTarget()}>
          {(dev) => {
            const promptInfo = () => describeSettingsDeviceRevokePrompt(dev());
            return (
              <div
                class="aw-settings-alert"
                data-tone="danger"
                data-testid="device-revoke-confirm-dialog"
              >
                <strong class="aw-settings-card-title">{promptInfo().title}</strong>
                <div>{promptInfo().description}</div>
                <div class="aw-settings-actions" style={{ "justify-content": "flex-end" }}>
                  <button
                    type="button"
                    class="aw-settings-btn"
                    data-testid="device-revoke-cancel"
                    onClick={() => setRevokeTarget(null)}
                  >
                    取消
                  </button>
                  <button
                    type="button"
                    class="aw-settings-btn aw-settings-btn-danger"
                    data-testid="device-revoke-confirm"
                    disabled={props.busy}
                    onClick={() => void handleConfirmRevoke()}
                  >
                    确认撤销设备
                  </button>
                </div>
              </div>
            );
          }}
        </Show>
      </div>
    </div>
  );
}
