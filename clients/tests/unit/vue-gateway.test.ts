import { afterEach, expect, it, vi } from "vitest";
import type { PairedDeviceSummary, PairingRequestDecidedResult, PendingPairingRequestSummary } from "@auriga/contract-client";
import { setup, tick } from "../support/session-bridge";
import { settingsActions } from "../../apps/desktop/vue/actions/system";
import { pairingPreview } from "../../apps/desktop/vue/shared/gateway";

const key = "b".repeat(64);
const addr = "127.0.0.1:48443";
const gateway = { enabled: true, tlsMode: "self_signed_spki_pinned", tlsSpkiFingerprint: key, listenAddr: addr,
  activePairingWindows: 0, activeRemoteConnections: 0 };
const device = { deviceId: "sample", publicKeyFingerprint: key, role: "notifier", revoked: false,
  authGeneration: 1 } satisfies PairedDeviceSummary;
const request = (): PendingPairingRequestSummary => ({ deviceId: device.deviceId, role: device.role,
  publicKeyFingerprint: key, status: "pending", requestId: "req", createdAtMs: Date.now(), expiresAtMs: Date.now() + 30000 });
function issued() {
  const expiresAtMs = Date.now() + 2000;
  const advertiseUrl = "https://" + addr;
  const payload = { v: 1, nodeId: "L", url: advertiseUrl, spkiSha256: key, pairingToken: "private-marker", expiresAtMs };
  return { expiresAtMs, nodeId: "L", advertiseUrl, tlsSpkiFingerprint: key,
    pairingCode: "auriga-pair:v1:" + btoa(JSON.stringify(payload)).replace(/=+$/, "").replaceAll("/", "_").replaceAll("+", "-") };
}
afterEach(() => { vi.useRealTimers(); });

async function fixture() {
  const f = await setup();
  const interrupted = vi.fn();
  const settings = settingsActions(f.directory.system(f.node().nodeId, f.node().epoch), interrupted);
  const actions = settings.gateway;
  const calls = (name: string) => f.commands().filter(c => c.command.action === name);
  function read(requests: object[] = [request()], status: object = gateway) {
    f.reply("host_status", { nodeId: "L", identityFingerprint: key });
    f.reply("remote_status", status);
    f.reply("pairing_requests_list", { requests });
  }
  async function load(status: object = gateway) {
    const pending = settings.select("网关服务");
    read([request(), { ...request(), role: "unknown" }], status);
    await pending;
  }
  function pushDevices(rows: object[], revision = 1) {
    const sub = f.frames.map(p => p.frame).findLast(frame => frame.type === "subscribe" &&
      frame.target.kind === "watch" && frame.target.topic === "paired_devices");
    if (sub?.type !== "subscribe") throw new Error("未订阅新授权");
    f.deliver({ type: "watch_update", subscriptionId: sub.subscriptionId, revision,
      state: { topic: "paired_devices", snapshot: rows } });
    return sub.subscriptionId;
  }
  function done() { settings.dispose(); f.dispose(); }
  return { ...f, settings, actions, state: actions.state, calls, interrupted, read, load, pushDevices, done };
}

const approved = { requestId: "req", status: "approved",
  approvedDevice: { deviceId: device.deviceId, role: device.role, authGeneration: 1 } } satisfies PairingRequestDecidedResult;

async function approval(receipt: object = approved, beforeReceipt?: object[]) {
  const f = await fixture();
  const loading = f.settings.select("网关服务");
  f.read([{ ...request(), role: "client" }]);
  await loading;
  f.actions.decide(f.state.pending[0]!, true);
  const pending = f.actions.confirm("notifier");
  f.actions.confirm("notifier");
  expect(f.calls("pairing_request_decide")).toHaveLength(1);
  expect(f.calls("pairing_request_decide")[0]?.command.payload).toEqual({
    requestId: "req", approve: true, grantedRole: "notifier",
  });
  if (beforeReceipt) f.pushDevices(beforeReceipt);
  f.reply("pairing_request_decide", receipt);
  await tick();
  return { ...f, pending };
}

it("IVW-002 精简批准回执只证明裁决，复核授权快照后才能确认，后续撤销清除结果", async () => {
  const f = await approval();
  try {
    expect(f.calls("device_list")).toHaveLength(1);
    expect(f.state.result).toBe("");
    f.reply("device_list", { devices: [device] });
    await tick();
    f.read([]);
    await f.pending;
    expect(f.state.result).toContain("已批准");
    f.pushDevices([{ ...device, revoked: true, authGeneration: 2 }]);
    expect(f.state.result).toBe("");
    expect(f.state.notice).toContain("核对");
  } finally { f.done(); }
});

it.each([
  ["request", { requestId: "other" }], ["status", { status: "rejected" }], ["absent", { approvedDevice: null }],
  ["device", { approvedDevice: { ...approved.approvedDevice, deviceId: "other" } }],
  ["role", { approvedDevice: { ...approved.approvedDevice, role: "client" } }],
  ...[undefined, 0, -1, 2 ** 53, 1.5].map(authGeneration =>
    [String(authGeneration), { approvedDevice: { ...approved.approvedDevice, authGeneration } }] as const),
] as const)("IVW-002 错配或缺失的回执不能触发确认 %s", async (_, change) => {
    const f = await approval({ ...approved, ...change });
    try {
      expect(f.calls("device_list")).toHaveLength(0);
      await f.pending;
      expect(f.state.result).toBe("");
      expect(f.state.notice).toContain("核对");
    } finally { f.done(); }
  });

it.each([
  ["missing", []], ["fingerprint", [{ ...device, publicKeyFingerprint: "a".repeat(64) }]],
  ["no-key", [{ ...device, publicKeyFingerprint: undefined }]], ["role", [{ ...device, role: "client" }]],
  ["generation", [{ ...device, authGeneration: 2 }]], ["revoked", [{ ...device, revoked: true }]],
  ["no-flag", [{ ...device, revoked: undefined }]], ["duplicate", [device, { ...device, revoked: true }]],
  ["newer", [device]], ["failed", [device]], ["leave", [device]],
] as const)("IVW-002 设备快照不匹配、更新或失效不确认授权 %s", async (fault, devices) => {
    const f = await approval();
    try {
      expect(f.calls("device_list")).toHaveLength(1);
      if (fault === "newer") f.pushDevices([]);
      if (fault === "leave") f.settings.select("通用");
      f.reply("device_list", { devices }, fault === "failed");
      await tick();
      if (f.calls("pairing_requests_list").length > 1) f.read([]);
      await f.pending;
      expect(f.state.result).toBe("");
      if (fault !== "leave") expect(f.state.notice).toContain("核对");
      expect(f.calls("pairing_request_decide")).toHaveLength(1);
    } finally { f.done(); }
  });

it.each(["watch", "query"])("IVW-002 回执前推送与复核查询交错，撤销来自 %s", async from => {
  const revoked = { ...device, revoked: true, authGeneration: 2 };
  const f = await approval(approved, [from === "watch" ? revoked : device]);
  try {
    f.reply("device_list", { devices: [from === "query" ? revoked : device] });
    await tick();
    f.read([]);
    await f.pending;
    expect(f.state.result).toBe("");
    expect(f.state.notice).toContain("核对");
    expect(f.calls("pairing_request_decide")).toHaveLength(1);
  } finally { f.done(); }
});

it.each([false, true])("IVW-002 拒绝不得携带批准设备 extra=%s", async extra => {
  const f = await fixture();
  try {
    await f.load();
    f.actions.decide(f.state.pending[0]!, false);
    const pending = f.actions.confirm("notifier");
    expect(f.calls("pairing_request_decide")[0]?.command.payload).toEqual({ requestId: "req", approve: false });
    f.reply("pairing_request_decide", { requestId: "req", status: "rejected",
      ...(extra && { approvedDevice: approved.approvedDevice }) });
    await tick();
    if (!extra) f.read([]);
    await pending;
    expect(f.calls("device_list")).toHaveLength(0);
    expect(f.state.result).toBe(extra ? "" : "已拒绝");
  } finally { f.done(); }
});

it("VGWY-001 远端拒绝读取、订阅与写入", async () => {
  const f = await setup(true);
  const api = f.directory.system(f.node().nodeId, f.node().epoch)!;
  await settingsActions(api).select("网关服务");
  await expect(api.gateway.status()).rejects.toThrow();
  expect(() => api.gateway.watch(vi.fn(), vi.fn())).toThrow();
  await expect(api.gateway.revoke("x")).rejects.toThrow();
  expect(f.commands()).toHaveLength(1);
  f.dispose();
});

it.each(["invalid", "cancel", "leave"])("VGWY-001 无效或过期确认 %s", async cause => {
  const f = await fixture();
  await f.load(cause === "invalid" ? { ...gateway, tlsSpkiFingerprint: "" } : gateway);
  f.actions.toggle(addr);
  if (cause === "leave") f.settings.select("通用");
  if (cause === "cancel") f.actions.cancel();
  await f.actions.confirm("client");
  expect(f.calls("remote_disable")).toHaveLength(0);
  f.done();
});

it.each(["expired", "late", "leave"])("VGWY-001 配对码生命周期 %s", async cause => {
  const f = await fixture();
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "Date"] });
  await f.load();
  const pending = f.actions.issue();
  const code = issued();
  expect(JSON.stringify(pairingPreview(code.pairingCode))).not.toContain("private-marker");
  if (cause === "late") f.settings.select("通用");
  f.reply("remote_pairing_code", code);
  await tick();
  if (cause !== "late") f.read();
  await pending;
  if (cause === "expired") {
    expect(f.state.seconds).toBe(2);
    await vi.advanceTimersByTimeAsync(2000);
  } else f.settings.select("通用");
  const write = vi.fn();
  await f.actions.copy(write);
  expect(write).not.toHaveBeenCalled();
  expect(f.state.seconds).toBe(0);
  expect(JSON.stringify(f.state)).not.toContain("auriga-pair:");
  f.done();
});

it.each(["device", "role", "fingerprint", "expired"])("VGWY-002 刷新期间单飞，目标变化 %s 不裁决", async cause => {
  const f = await fixture();
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "Date"] });
  await f.load();
  expect(f.state.pending).toHaveLength(1);
  const item = f.state.pending[0]!;
  f.actions.decide(item, true);
  await f.actions.confirm("client");
  expect(f.calls("pairing_request_decide")).toHaveLength(0);
  await vi.advanceTimersByTimeAsync(cause === "expired" ? 31000 : 12000);
  expect(f.calls("pairing_requests_list")).toHaveLength(2);
  f.read([{ ...request(), expiresAtMs: item.expires, deviceId: cause === "device" ? "other" : item.device,
    role: cause === "role" ? "client" : item.role, publicKeyFingerprint: cause === "fingerprint" ? "c".repeat(64) : key }]);
  await tick();
  expect(f.state.confirm).toBeNull();
  await f.actions.confirm("notifier");
  expect(f.calls("pairing_request_decide")).toHaveLength(0);
  f.done();
  expect(vi.getTimerCount()).toBe(0);
});

it.each([true, false])("VGWY-002 在途重复、错配和断连 %s", async disconnected => {
  const f = await fixture();
  await f.load();
  f.actions.decide(f.state.pending[0]!, false);
  const pending = f.actions.confirm("notifier");
  f.actions.confirm("notifier");
  expect(f.calls("pairing_request_decide")).toHaveLength(1);
  if (disconnected) {
    f.fire("host-disconnected", {});
    f.settings.dispose();
    expect(f.interrupted).toHaveBeenCalledOnce();
  } else f.reply("pairing_request_decide", { requestId: "wrong", status: "rejected" });
  await pending;
  if (!disconnected) expect(f.state.notice).toContain("未知");
  f.done();
});

it("VGWY-003 推送优先，代次变化使撤销确认失效，离页退订", async () => {
  const f = await fixture();
  const loading = f.settings.select("信任设备");
  function push(revision: number) {
    return f.pushDevices([{ ...device, authGeneration: revision, boundPushTargetCount: 3,
      pushBindingNotifierId: "private-marker" }], revision);
  }
  const subscriptionId = push(2);
  f.reply("device_list", { devices: [] });
  await loading;
  expect(f.state.devices[0]?.count).toBe(3);
  expect(JSON.stringify(f.state)).not.toContain("private-marker");
  f.actions.revoke(f.state.devices[0]!);
  push(3);
  expect(f.state.confirm).toBeNull();
  f.actions.confirm("notifier");
  expect(f.calls("device_revoke")).toHaveLength(0);
  f.settings.select("通用");
  push(4);
  expect(f.state.devices).toEqual([]);
  expect(f.frames.some(({ frame }) => frame.type === "unsubscribe" && frame.subscriptionId === subscriptionId)).toBe(true);
  f.done();
});
