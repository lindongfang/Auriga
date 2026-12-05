import { describe, expect, it } from "vitest";
import { createWorkbenchStore } from "../../apps/desktop-workbench/src/workbench/workbench-store.js";
import {
  describeDeviceRevokeConfirm,
  describePairingApproveConfirm,
  formatDevicePushBindingBadge,
  formatDisconnectCategoryLabel,
  formatPairingRoleLabel,
  formatSpkiGrouped,
  parsePairingCodeClientSide,
  summarizePairedDevicesRoles,
  validatePairingIssueParams,
} from "../../apps/desktop-workbench/src/workbench/pairing-helpers.js";
import {
  buildPlatformBlobUrl,
  createDesktopBridgePort,
} from "../../apps/desktop-workbench/src/workbench/platform-port.js";

function makePairCode(payload: Record<string, unknown>): string {
  const json = JSON.stringify(payload);
  const b64 = Buffer.from(json, "utf8")
    .toString("base64")
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/g, "");
  return `auriga-pair:v1:${b64}`;
}

describe("WP4 desktop-workbench multi-node store, pairing validation & blob URL", () => {
  it("支持 https:// 与 wss:// 配对码解析且预览不包含 pairingToken 原文", () => {
    const spki = "0123456789abcdef".repeat(4);
    const httpsCode = makePairCode({
      v: 1,
      url: "https://10.0.0.8:8443",
      nodeId: "node_alpha",
      spkiSha256: spki,
      pairingToken: "secret_token_should_stay_out_of_dom",
      expiresAtMs: 1_800_000_000_000,
    });
    const parsedHttps = parsePairingCodeClientSide(httpsCode);
    expect(parsedHttps.ok).toBe(true);
    if (parsedHttps.ok) {
      expect(parsedHttps.preview.nodeId).toBe("node_alpha");
      expect(parsedHttps.preview.url).toBe("https://10.0.0.8:8443");
      expect(parsedHttps.preview.spkiGroupedFingerprint).toBe(formatSpkiGrouped(spki));
      expect(JSON.stringify(parsedHttps.preview)).not.toContain("secret_token");
    }

    const wssCode = makePairCode({
      v: 1,
      url: "wss://[::1]:9443",
      nodeId: "node_beta",
      spkiSha256: spki.toUpperCase(),
      pairingToken: "tok_wss_ok",
      expiresAtMs: 1_800_000_000_000,
    });
    const parsedWss = parsePairingCodeClientSide(wssCode);
    expect(parsedWss.ok).toBe(true);
  });

  it("严格拦截空串、错误前缀、http/ws 明文与非 64-hex SPKI", () => {
    const validSpki = "a".repeat(64);
    expect(parsePairingCodeClientSide("").ok).toBe(false);
    expect(parsePairingCodeClientSide("http://127.0.0.1:8080").ok).toBe(false);
    expect(parsePairingCodeClientSide("auriga-pair:v1:!!!invalid!!!").ok).toBe(false);
    expect(
      parsePairingCodeClientSide(
        makePairCode({
          url: "http://127.0.0.1:8080",
          nodeId: "n1",
          spkiSha256: validSpki,
          pairingToken: "t1",
        }),
      ).ok,
    ).toBe(false);
    expect(
      parsePairingCodeClientSide(
        makePairCode({
          url: "ws://127.0.0.1:8080",
          nodeId: "n1",
          spkiSha256: validSpki,
          pairingToken: "t1",
        }),
      ).ok,
    ).toBe(false);
    expect(
      parsePairingCodeClientSide(
        makePairCode({
          url: "https://127.0.0.1:8443",
          nodeId: "n1",
          spkiSha256: "short_spki",
          pairingToken: "t1",
        }),
      ).ok,
    ).toBe(false);
  });

  it("validatePairingIssueParams 精确约束 TTL 30..=600 与安全协议前缀", () => {
    expect(validatePairingIssueParams("", "300").ok).toBe(true);
    expect(validatePairingIssueParams("https://example.com:8443", "30").ok).toBe(true);
    expect(validatePairingIssueParams("wss://example.com:8443", "600").ok).toBe(true);
    expect(validatePairingIssueParams("http://example.com:8443", "300").ok).toBe(false);
    expect(validatePairingIssueParams("", "29").ok).toBe(false);
    expect(validatePairingIssueParams("", "601").ok).toBe(false);
    expect(validatePairingIssueParams("", "not-int").ok).toBe(false);
  });

  it("Store 在本机与多远程节点切换时隔离会话并正确投射根状态", () => {
    const store = createWorkbenchStore();
    store.setStartupMeta({ startupMode: "local_host" });
    store.setConnected("local-1", "local_owner");
    store.setSessions(
      [
        {
          sessionId: "sess-local",
          harnessId: "codex",
          workspacePath: "D:/Local",
          title: "Local Session",
          isRunning: false,
          queuedInputs: 0,
          pendingApprovals: 0,
          archived: false,
          generation: "g-loc" as never,
        },
      ],
      "local-1",
    );

    store.upsertRemoteNodeSnapshot({
      nodeId: "remote-a",
      label: "Node A",
      url: "https://10.0.0.5:8443",
      spkiSha256: "b".repeat(64),
      spkiGroupedFingerprint: formatSpkiGrouped("b".repeat(64)),
      status: "connected",
      disconnectCategory: null,
      errorMessage: null,
      grantedScope: "remote_client",
      acceptedFeatures: ["cursor_stream"],
      addedAtMs: 1_700_000_000_000,
      autoReconnectAttempts: 0,
      connectionGeneration: 1,
      pingSentCount: 0,
    });
    store.setSessions(
      [
        {
          sessionId: "sess-remote-a",
          harnessId: "pi",
          workspacePath: "/srv/a",
          title: "Remote A Session",
          isRunning: true,
          queuedInputs: 1,
          pendingApprovals: 0,
          archived: false,
          generation: "g-rem" as never,
        },
      ],
      "remote-a",
    );

    expect(store.state.activeNodeId).toBe("local-1");
    expect(store.state.sessions[0]?.sessionId).toBe("sess-local");

    store.switchActiveNode("remote-a");
    expect(store.state.activeNodeId).toBe("remote-a");
    expect(store.state.grantedScope).toBe("remote_client");
    expect(store.state.sessions[0]?.sessionId).toBe("sess-remote-a");

    // 远程节点初始 disconnectCategory 省略（undefined）时，store 必须归一化为 null 而非误触发断连横幅
    store.upsertRemoteNodeSnapshot({
      nodeId: "remote-init-omit",
      label: "Omitted Disconnect",
      url: "https://10.0.0.6:8443",
      spkiSha256: "c".repeat(64),
      spkiGroupedFingerprint: formatSpkiGrouped("c".repeat(64)),
      status: "disconnected",
      grantedScope: "remote_client",
      acceptedFeatures: [],
      addedAtMs: 1_700_000_000_000,
      autoReconnectAttempts: 0,
      connectionGeneration: 1,
      pingSentCount: 0,
    });
    expect(store.state.nodesById["remote-init-omit"]?.disconnectCategory).toBeNull();

    // 远程节点断线不破坏本机状态
    store.upsertRemoteNodeSnapshot({
      nodeId: "remote-a",
      label: "Node A",
      url: "https://10.0.0.5:8443",
      spkiSha256: "b".repeat(64),
      spkiGroupedFingerprint: formatSpkiGrouped("b".repeat(64)),
      status: "disconnected",
      disconnectCategory: "tls_spki_mismatch",
      errorMessage: "SPKI mismatch",
      grantedScope: "remote_client",
      acceptedFeatures: [],
      addedAtMs: 1_700_000_000_000,
      autoReconnectAttempts: 0,
      connectionGeneration: 1,
      pingSentCount: 0,
    });
    expect(store.state.nodesById["local-1"]?.connected).toBe(true);
    expect(formatDisconnectCategoryLabel("tls_spki_mismatch")).toContain("tls_spki_mismatch");
  });

  it("buildPlatformBlobUrl 与非 Tauri loadBlobRange 遵守多节点前缀及单段兼容格式", async () => {
    expect(buildPlatformBlobUrl("tauri-windows", "b-1", "node-9")).toBe(
      "http://auriga-blob.localhost/nodes/node-9/b-1",
    );
    expect(buildPlatformBlobUrl("tauri-macos", "b-1")).toBe(
      "auriga-blob://localhost/b-1",
    );

    const capturedUrls: string[] = [];
    const origFetch = globalThis.fetch;
    globalThis.fetch = (async (input: RequestInfo | URL) => {
      capturedUrls.push(String(input));
      return new Response("chunk-ok", {
        status: 206,
        headers: { "Content-Range": "bytes 0-7/8" },
      });
    }) as typeof fetch;

    try {
      const bridge = createDesktopBridgePort(() => "tauri-windows");
      await bridge.loadBlobRange("remote-x", "blob-42", 0, 7);
      expect(capturedUrls[0]).toBe("/__mock_blobs/blob-42?nodeId=remote-x");
    } finally {
      globalThis.fetch = origFetch;
    }
  });

  it("RemoteNotifier 治理辅助函数精准区分角色、脱敏推送摘要与分级撤销提示", () => {
    const counts = summarizePairedDevicesRoles([
      {
        deviceId: "dev-c1",
        role: "client",
        revoked: false,
        authGeneration: 1,
        publicKeyFingerprint: "aaaa".repeat(16),
        pushTargetConfigured: true,
        pushBindingNotifierId: "dev-n1",
      },
      {
        deviceId: "dev-n1",
        role: "notifier",
        revoked: false,
        authGeneration: 1,
        publicKeyFingerprint: "bbbb".repeat(16),
        boundPushTargetCount: 2,
      },
      {
        deviceId: "dev-n2",
        role: "notifier",
        revoked: true,
        authGeneration: 2,
        publicKeyFingerprint: "cccc".repeat(16),
        boundPushTargetCount: 0,
      },
    ]);
    expect(counts).toEqual({
      totalCount: 3,
      clientCount: 1,
      notifierCount: 2,
      activeNotifierCount: 1,
    });

    expect(formatPairingRoleLabel("notifier")).toContain("notifier");
    expect(formatPairingRoleLabel("client")).toContain("client");
    expect(formatPairingRoleLabel("other_role")).toContain("unknown");

    const notifierConfirm = describePairingApproveConfirm({
      requestId: "req-n1",
      deviceId: "dev-n1",
      role: "notifier",
      publicKeyFingerprint: "0123456789abcdef".repeat(4),
      status: "pending",
      createdAtMs: 1_700_000_000_000,
      expiresAtMs: 1_700_000_300_000,
    });
    expect(notifierConfirm.roleWarning).toContain("RemoteNotifier");
    expect(notifierConfirm.description).toContain("AttentionDigest");
    expect(notifierConfirm.description).toContain("0123 4567 89ab cdef");

    const clientConfirm = describePairingApproveConfirm({
      requestId: "req-c1",
      deviceId: "dev-c1",
      role: "client",
      publicKeyFingerprint: "fedcba9876543210".repeat(4),
      status: "pending",
      createdAtMs: 1_700_000_000_000,
      expiresAtMs: 1_700_000_300_000,
    });
    expect(clientConfirm.roleWarning).toBeNull();
    expect(clientConfirm.description).toContain("RemoteClient");

    const notifierBadge = formatDevicePushBindingBadge({
      deviceId: "dev-n1",
      role: "notifier",
      revoked: false,
      authGeneration: 1,
      boundPushTargetCount: 3,
    });
    expect(notifierBadge).toEqual({ label: "托管推送目标：3 台", configured: true });

    const clientBoundBadge = formatDevicePushBindingBadge({
      deviceId: "dev-c1",
      role: "client",
      revoked: false,
      authGeneration: 1,
      pushTargetConfigured: true,
      pushBindingNotifierId: "dev-n1",
    });
    expect(clientBoundBadge).toEqual({ label: "推送已绑定中继：dev-n1", configured: true });

    const clientUnboundBadge = formatDevicePushBindingBadge({
      deviceId: "dev-c2",
      role: "client",
      revoked: false,
      authGeneration: 1,
      pushTargetConfigured: false,
    });
    expect(clientUnboundBadge).toEqual({ label: "推送绑定：未配置", configured: false });

    const revokeNotifier = describeDeviceRevokeConfirm({
      deviceId: "dev-n1",
      role: "notifier",
      revoked: false,
      authGeneration: 1,
      boundPushTargetCount: 3,
    });
    expect(revokeNotifier.description).toContain("级联擦除");
    expect(revokeNotifier.description).toContain("3 条");

    const revokeClient = describeDeviceRevokeConfirm({
      deviceId: "dev-c1",
      role: "client",
      revoked: false,
      authGeneration: 1,
      pushTargetConfigured: true,
      pushBindingNotifierId: "dev-n1",
    });
    expect(revokeClient.description).toContain("HPKE 公钥");
    expect(revokeClient.description).toContain("dev-n1");
  });
});
