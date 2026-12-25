import type { MultiNodeSessionManager, PairedDeviceSummary, RemoteGatewayStatusResult } from "@auriga/contract-client";
import { address, fingerprint, pairingPreview } from "../../shared/gateway";
import type { Device, Request, Role, Gateway } from "../../shared/gateway";

function ensure(value: unknown): asserts value {
  if (!value) throw new Error("网关信息不完整");
}
function role(value: string): value is Role { return value === "client" || value === "notifier"; }
function count(value: number) { return Number.isSafeInteger(value) && value >= 0; }
function unique<T>(rows: T[], key: (row: T) => string) {
  ensure(new Set(rows.map(key)).size === rows.length);
  return rows;
}
function devices(rows: PairedDeviceSummary[]) {
  return unique(rows, d => d.deviceId).flatMap((d): Device[] => {
    if (d.revoked !== false || !role(d.role)) return [];
    ensure(typeof d.deviceId === "string" && d.deviceId.trim() && count(d.authGeneration) && d.authGeneration > 0);
    return [{ device: d.deviceId, role: d.role, generation: d.authGeneration,
      fingerprint: fingerprint(d.publicKeyFingerprint) ? d.publicKeyFingerprint : "",
      bound: typeof d.pushTargetConfigured === "boolean" ? d.pushTargetConfigured : null,
      count: d.boundPushTargetCount != null && count(d.boundPushTargetCount) ? d.boundPushTargetCount : null }];
  });
}
function status(r: RemoteGatewayStatusResult, identity?: string | null): Gateway {
  ensure(typeof r.enabled === "boolean" && count(r.activePairingWindows) && count(r.activeRemoteConnections));
  const key = r.enabled ? r.tlsSpkiFingerprint : identity;
  const mode = r.enabled ? r.tlsMode : "self_signed_spki_pinned";
  return { enabled: r.enabled, address: r.enabled ? r.listenAddr && address(r.listenAddr) ? r.listenAddr : "" : "127.0.0.1:48443",
    mode: mode === "self_signed_spki_pinned" ? "自签名 · 固定公钥" : mode === "custom_certificate" ? "自定义证书" : "",
    fingerprint: fingerprint(key) ? key : "", connections: r.activeRemoteConnections, windows: r.activePairingWindows };
}

export function gatewayApi(manager: MultiNodeSessionManager, node: string, request: () => string,
  write: <T>(submit: () => Promise<T>) => Promise<T>) {
  return {
    async status() {
      const [host, remote] = await Promise.all([manager.sendCommand(node, request(), "host_status", {}),
        manager.sendCommand(node, request(), "remote_status", {})]);
      ensure(host.nodeId === node);
      return status(remote, host.identityFingerprint);
    },
    toggle: (target: Gateway) => write(async () => {
      ensure(address(target.address) && fingerprint(target.fingerprint) && target.mode);
      const result = target.enabled ? await manager.sendCommand(node, request(), "remote_disable", {}) :
        await manager.sendCommand(node, request(), "remote_enable", {
          listenAddr: target.address, tlsCertPemPath: null, tlsKeyPemPath: null });
      ensure(result.enabled === !target.enabled);
      if (result.enabled) ensure(result.tlsSpkiFingerprint === target.fingerprint && result.tlsMode === "self_signed_spki_pinned");
    }),
    issue: (target: Gateway) => write(async () => {
      ensure(target.enabled && fingerprint(target.fingerprint) && address(target.address));
      const r = await manager.sendCommand(node, request(), "remote_pairing_code", { advertiseUrl: null, ttlSeconds: 300 });
      const preview = pairingPreview(r.pairingCode);
      ensure(preview && preview.node === node && r.nodeId === node && preview.fingerprint === target.fingerprint &&
        r.tlsSpkiFingerprint === target.fingerprint && preview.expires === r.expiresAtMs &&
        preview.url === r.advertiseUrl && r.advertiseUrl === "https://" + target.address);
      return { code: r.pairingCode, expires: preview.expires };
    }),
    async pending() {
      const r = await manager.sendCommand(node, request(), "pairing_requests_list", {});
      return unique(r.requests.flatMap((p): Request[] => {
        if (p.status !== "pending" || !role(p.role) || !fingerprint(p.publicKeyFingerprint) ||
            !count(p.expiresAtMs) || p.expiresAtMs <= Date.now()) return [];
        ensure(typeof p.deviceId === "string" && p.deviceId.trim() && typeof p.requestId === "string" && p.requestId.trim());
        return [{ id: p.requestId, role: p.role, device: p.deviceId, fingerprint: p.publicKeyFingerprint, expires: p.expiresAtMs }];
      }), r => r.id);
    },
    decide: (p: Request, approve: boolean, grant: Role) => write(async () => {
      ensure(p.id.trim() && p.device.trim() && fingerprint(p.fingerprint) && count(p.expires) && p.expires > Date.now() &&
        role(p.role) && role(grant) && (p.role === "client" || grant === p.role));
      const r = await manager.sendCommand(node, request(), "pairing_request_decide",
        { requestId: p.id, approve, ...(approve ? { grantedRole: grant } : {}) });
      ensure(r.requestId === p.id && r.status === (approve ? "approved" : "rejected"));
      const d = r.approvedDevice;
      if (!approve) {
        ensure(d == null);
        return;
      }
      ensure(d && d.deviceId === p.device && d.role === grant && count(d.authGeneration) && d.authGeneration > 0);
      return { device: d.deviceId, role: grant, generation: d.authGeneration, fingerprint: p.fingerprint };
    }),
    async devices() {
      return devices((await manager.sendCommand(node, request(), "device_list", {})).devices);
    },
    watch(update: (rows: Device[]) => void, failed: () => void) {
      request();
      return manager.subscribeWatch(node, "paired_devices", ({ state }) => {
        try { update(devices(state)); } catch { failed(); }
      }, { onClose: failed, onError: failed });
    },
    revoke: (deviceId: string) => write(async () => {
      const r = await manager.sendCommand(node, request(), "device_revoke", { deviceId });
      ensure(r.deviceId === deviceId && r.revoked === true);
    }),
  };
}
