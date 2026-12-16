import { expect, test, type Page } from "@playwright/test";
import type {
  PairedDeviceSummary, PairingRequestDecidedResult, PendingPairingRequestSummary, RemotePeerRole,
} from "@auriga/contract-client";

async function candidate(page: Page, admin = false, disconnect = "", revokeBeforeList = false) {
  const errors: string[] = [];
  page.on("pageerror", e => errors.push(e.message));
  page.on("console", e => { if (e.type() === "error" || e.text().includes("private-marker")) errors.push(e.type()); });
  await page.addInitScript(({ admin, disconnect, revokeBeforeList }) => {
    const callbacks = new Map<number, (event: unknown) => void>();
    const events = new Map<string, number>();
    const calls: string[] = [];
    const remote = (nodeId: string, grantedScope: string) => ({ nodeId, label: nodeId, grantedScope,
      connectionGeneration: 1, status: "connected", acceptedFeatures: [] });
    const key = "a".repeat(64);
    let enabled = false;
    const addr = admin ? "[::ffff:127.0.0.1]:48443" : "127.0.0.1:48443";
    const expiresAtMs = Date.now() + 300000;
    const requests = (["notifier", "client", "client", "client"] as const).map((role, i) => ({
      deviceId: "dev" + i, requestId: "req" + i, role, publicKeyFingerprint: key,
      createdAtMs: Date.now(), expiresAtMs, status: "pending",
    } satisfies PendingPairingRequestSummary));
    let deviceWatch = "";
    const devices: PairedDeviceSummary[] = (["notifier", "client"] as const).map((role, i) => ({ deviceId: "trusted" + i,
      role, publicKeyFingerprint: key, revoked: false, authGeneration: 1, boundPushTargetCount: 2,
      pushTargetConfigured: true, pushBindingNotifierId: "pt_" + "f".repeat(32), hpkePublicKey: "private-marker" }));
    const url = "https://" + addr;
    const pairingCode = "auriga-pair:v1:" + btoa(JSON.stringify({ v: 1, nodeId: "L", url, spkiSha256: key,
      pairingToken: "private-marker", expiresAtMs })).replace(/=+$/, "").replaceAll("+", "-").replaceAll("/", "_");
    Object.defineProperty(navigator, "clipboard", { value: { async writeText(text: string) {
      calls.push(text === pairingCode ? "copied" : "incorrect");
    } } });
    const writes: unknown[] = [];
    Object.assign(window, {
      calls, writes, isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(handler: (data: unknown) => void) {
          callbacks.set(callbacks.size + 1, handler);
          return callbacks.size;
        },
        async invoke(cmd: string, args: { event: string; handler: number; nodeId?: string; connectionGeneration?: number;
          frame: { type: string; requestId: string; subscriptionId: string; target: { topic?: string };
            command: { action: string; payload: { requestId: string; approve: boolean; deviceId: string; grantedRole?: RemotePeerRole } } } }) {
          if (cmd === "plugin:event|listen") { events.set(args.event, args.handler); return args.handler; }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { ...remote("L", admin ? "local_admin" : "local_owner"), connected: true };
          if (cmd === "desktop_remote_nodes_list") return [remote("R", "remote_client"), remote("N", "remote_notifier")];
          const f = args.frame;
          if (f.type === "subscribe" && f.target.topic === "paired_devices") deviceWatch = f.subscriptionId;
          if (f.type === "unsubscribe" && f.subscriptionId === deviceWatch) deviceWatch = "";
          if (f.type !== "command") return;
          const { action, payload } = f.command;
          const id = args.nodeId ?? "L";
          calls.push(id + "/" + action);
          if (action === disconnect) {
            callbacks.get(events.get("auriga://host-disconnected")!)!({ payload: "private-marker" });
            return;
          }
          if (["remote_enable", "remote_disable", "remote_pairing_code", "pairing_request_decide", "device_revoke"].includes(action))
            writes.push(payload);
          if (action === "remote_enable" || action === "remote_disable") enabled = action === "remote_enable";
          let decision: PairingRequestDecidedResult | undefined;
          if (action === "pairing_request_decide") {
            const target = requests.find(r => r.requestId === payload.requestId);
            if (!target) throw new Error("待审请求不存在");
            requests.splice(requests.indexOf(target), 1);
            decision = { requestId: target.requestId, status: payload.approve ? "approved" : "rejected" };
            if (payload.approve) {
              if (!payload.grantedRole) throw new Error("未指定角色");
              decision.approvedDevice = { deviceId: target.deviceId, role: payload.grantedRole, authGeneration: 1 };
              devices.push({ ...decision.approvedDevice, revoked: false, publicKeyFingerprint: target.publicKeyFingerprint });
            }
          }
          if (action === "device_list" && revokeBeforeList) {
            const snapshot = devices.map(d => d.deviceId === "dev0" ? { ...d, revoked: true, authGeneration: 2 } : d);
            callbacks.get(events.get("auriga://server-frame")!)!({ payload: { type: "watch_update",
              subscriptionId: deviceWatch, revision: 1, state: { topic: "paired_devices", snapshot } } });
          }
          if (action === "device_revoke") {
            const i = devices.findIndex(d => d.deviceId === payload.deviceId);
            if (i < 0) throw new Error("设备不存在");
            const [removed] = devices.splice(i, 1);
            if (removed?.role === "notifier") for (const d of devices) {
              d.pushTargetConfigured = false;
              d.pushBindingNotifierId = "";
            }
          }
          const data = action === "session_list" ? { sessions: [] }
            : action === "host_status" ? { nodeId: "L", identityFingerprint: key }
            : action === "device_list" ? { devices }
            : action === "device_revoke" ? { deviceId: payload.deviceId, revoked: true }
            : action === "pairing_requests_list" ? { requests }
            : action === "pairing_request_decide" ? decision
            : action === "remote_pairing_code" ? { pairingCode, nodeId: "L", advertiseUrl: url, tlsSpkiFingerprint: key, expiresAtMs }
            : { enabled, listenAddr: addr, tlsMode: "self_signed_spki_pinned", tlsSpkiFingerprint: key,
              activeRemoteConnections: 1, activePairingWindows: 0 };
          const frame = { type: "command_result", requestId: f.requestId, outcome: { status: "ok", response: { action, data } } };
          const event = args.nodeId ? "remote-server-frame" : "server-frame";
          callbacks.get(events.get("auriga://" + event)!)!({ payload: args.nodeId ? { nodeId: id, connectionGeneration: args.connectionGeneration, frame } : frame });
        },
      },
    });
  }, { admin, disconnect, revokeBeforeList });
  await page.goto("http://127.0.0.1:4175");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const calls = () => page.evaluate(() => (window as Window & { calls?: string[] }).calls!);
  const trigger = button("设置");
  await trigger.click();
  const dialog = page.getByRole("dialog", { name: "设置", exact: true });
  await expect(dialog).toBeVisible();
  if (admin) await dialog.getByRole("button", { name: "本机", exact: true }).click();
  const finish = async () => {
    await expect(page.locator("body")).not.toContainText("private-marker");
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth &&
      document.documentElement.scrollHeight <= innerHeight)).toBe(true);
    expect(errors).toEqual([]);
  };
  const writes = () => page.evaluate(() => (window as Window & { writes?: unknown[] }).writes!);
  return { button, dialog, calls, finish, writes };
}

for (const index of [0, 1]) test("VGWY-003 撤销断连不重发 " + index, async ({ page }) => {
  const { button, dialog, calls, finish } = await candidate(page, false, "device_revoke");
  await button("信任设备").click();
  await button("撤销授权").nth(index).click();
  await button("确认撤销").click();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByText(/远程接入管理操作结果未知/)).toBeVisible();
  expect((await calls()).filter(c => c === "L/device_revoke")).toHaveLength(1);
  await finish();
});

for (const width of [1280, 390]) test.describe(String(width), () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });
  test("VGWY-001 开关、配对码和权限", async ({ page }) => {
    const { button, dialog, calls, writes, finish } = await candidate(page, width === 390);
    await button("网关服务").click();
    const addr = width === 390 ? "[::ffff:127.0.0.1]:48443" : "127.0.0.1:48443";
    await page.getByLabel("监听地址").fill(addr);
    await button("开启网关").click();
    const modal = page.getByRole("dialog", { name: "核对远程接入" });
    await expect(modal).toContainText("aaaa aaaa");
    await expect(modal).toContainText(addr);
    await page.keyboard.press("Escape");
    await expect(button("开启网关")).toBeFocused();
    expect(await writes()).toEqual([]);
    await button("开启网关").click();
    await button("确认开启").click();
    await button("生成配对码").click();
    await expect(dialog).toContainText("剩余");
    expect(await calls()).not.toContain("copied");
    await button("复制配对码").click();
    expect(await calls()).toContain("copied");
    await button("关闭网关").click();
    await button("确认关闭").click();
    await expect(button("开启网关")).toBeVisible();
    await expect(button("复制配对码")).toHaveCount(0);
    expect(await writes()).toEqual([{ listenAddr: addr, tlsKeyPemPath: null, tlsCertPemPath: null },
      { advertiseUrl: null, ttlSeconds: 300 }, {}]);
    for (const node of ["R", "N"]) {
      await button(node).click();
      await expect(button("网关服务")).toHaveCount(0);
      await expect(button("信任设备")).toHaveCount(0);
    }
    expect((await calls()).filter(c => /^[RN]\/(remote_|device_|pairing_|host_)/.test(c))).toEqual([]);
    await finish();
  });
  test("VGWY-002 角色限制和拒绝载荷", async ({ page }) => {
    const { button, calls, writes, finish } = await candidate(page);
    await button("网关服务").click();
    const request = (id: string) => page.getByRole("article").filter({ hasText: id });
    const approve = (id: string) => request(id).getByRole("button", { name: "审批" }).click();
    await approve("dev0");
    await expect(page.getByText(/不可提级/)).toBeVisible();
    await expect(page.getByRole("radio", { name: "客户端" })).toHaveCount(0);
    await button("确认批准").click();
    await approve("dev1");
    await page.getByRole("radio", { name: "仅通知" }).check();
    await button("确认批准").click();
    await request("dev2").getByRole("button", { name: "拒绝" }).click();
    await button("确认拒绝").click();
    await expect(request("dev2")).toHaveCount(0);
    await approve("dev3");
    await expect(page.getByRole("radio", { name: "客户端" })).toBeChecked();
    await button("确认批准").click();
    await expect(request("dev3")).toHaveCount(0);
    await expect(page.getByText("已批准", { exact: true })).toBeVisible();
    expect((await calls()).filter(name => name === "L/device_list")).toHaveLength(3);
    expect(await writes()).toEqual([{ requestId: "req0", approve: true, grantedRole: "notifier" },
      { requestId: "req1", approve: true, grantedRole: "notifier" }, { requestId: "req2", approve: false },
      { requestId: "req3", approve: true, grantedRole: "client" }]);
    await finish();
  });
  test("IVW-002 较新的撤销推送优先于批准后的设备查询", async ({ page }) => {
    const { button, calls, writes, finish } = await candidate(page, false, "", true);
    await button("网关服务").click();
    await page.getByRole("article").filter({ hasText: "dev0" }).getByRole("button", { name: "审批" }).click();
    await button("确认批准").click();
    await expect(page.getByRole("alert").filter({ hasText: "设备授权未确认" })).toBeVisible();
    await expect(page.getByText("已批准", { exact: true })).toHaveCount(0);
    expect((await calls()).filter(name => name === "L/device_list")).toHaveLength(1);
    expect(await writes()).toEqual([{ requestId: "req0", approve: true, grantedRole: "notifier" }]);
    await finish();
  });
  test("VGWY-003 绑定脱敏和撤销", async ({ page }) => {
    const { button, dialog, writes, finish } = await candidate(page, true);
    await button("信任设备").click();
    await expect(dialog).toContainText("受管推送目标 2");
    await expect(dialog).toContainText("推送已绑定");
    expect(await dialog.evaluate(el => /pt_[0-9a-f]{32}|private-marker/i.test(el.outerHTML))).toBe(false);
    await button("撤销授权").last().click();
    await expect(page.getByText(/清除推送公钥/)).toBeVisible();
    await button("取消").click();
    await button("撤销授权").first().click();
    await expect(page.getByText(/关联客户端/)).toBeVisible();
    await button("确认撤销").click();
    await expect(dialog).not.toContainText("trusted0");
    await expect(dialog).toContainText("trusted1");
    await expect(dialog).toContainText("推送未绑定");
    await expect(dialog).not.toContainText("推送已绑定");
    await button("撤销授权").click();
    await button("确认撤销").click();
    await expect(dialog).not.toContainText("trusted1");
    expect(await writes()).toEqual([{ deviceId: "trusted0" }, { deviceId: "trusted1" }]);
    await finish();
  });
});
