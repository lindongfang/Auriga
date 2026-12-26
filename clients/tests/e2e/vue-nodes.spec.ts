import { expect, test, type Page } from "@playwright/test";

async function setup(page: Page) {
  const errors: string[] = [];
  page.on("pageerror", () => errors.push("pageerror"));
  page.on("console", e => { if (e.type() === "error" || e.text().includes("private-marker")) errors.push("console"); });
  await page.addInitScript(() => {
    const handlers = new Map<number, (data: unknown) => void>();
    const events = new Map<string, number>();
    const calls: string[] = [];
    const emit = (event: string, payload: unknown) => handlers.get(events.get("auriga://" + event)!)!({ payload });
    const node = (nodeId: string, grantedScope = "remote_client", connectionGeneration = 1) => ({
      nodeId, label: nodeId, grantedScope, connectionGeneration, acceptedFeatures: [], status: "connected",
      spkiSha256: "a".repeat(64), addedAtMs: 100,
    });
    const target = node("P");
    const ticket = { nodeId: "P", pairingSessionId: "one", requestId: "two", expiresAtMs: Date.now() + 100000 };
    let approved = false;
    function paste(valid: boolean) {
      const code = "auriga-pair:v1:" + btoa(JSON.stringify({ v: 1, url: "https://example.test:443",
        nodeId: valid ? "P" : "L", spkiSha256: target.spkiSha256, expiresAtMs: ticket.expiresAtMs,
        pairingToken: "private-marker" })).replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "");
      const input = document.querySelector('input[aria-label="粘贴配对码"]')!;
      const event = new Event("paste", { bubbles: true, cancelable: true });
      Object.defineProperty(event, "clipboardData", { value: { getData: () => code } });
      input.dispatchEvent(event);
    }
    Object.assign(window, {
      isTauri: true,
      nodeTest(stage: string) {
        if (stage === "approve") approved = true;
        if (stage === "paste" || stage === "self") paste(stage === "paste");
        if (stage === "late") emit("remote-node-state", node("R"));
        if (stage === "network" || stage === "revoked") {
          emit("remote-node-state", { ...node("R"), status: "disconnected",
            disconnectCategory: stage === "revoked" ? "auth_rejected" : "network_unreachable" });
        }
        if (stage === "replaced") emit("remote-node-state", { ...node("R", "remote_client", 2), addedAtMs: 101 });
        if (stage === "probe") for (const event of ["online", "focus", "online"]) window.dispatchEvent(new Event(event));
        return calls;
      },
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(handler: (event: unknown) => void) { handlers.set(handlers.size + 1, handler); return handlers.size; },
        async invoke(cmd: string, args: { event: string; handler: number; nodeId: string; connectionGeneration?: number; rawCode: string; label: string;
          pairingSessionId: string; frame: { requestId: string; type: string; command: { action: string } } }) {
          if (cmd === "plugin:event|listen") { events.set(args.event, args.handler); return args.handler; }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { ...node("L", "local_owner"), connected: true };
          if (cmd === "desktop_remote_nodes_list") return [node("R"), node("N", "remote_notifier")];
          if (cmd === "desktop_probe_remote_connections") { calls.push("probe"); return; }
          if (cmd === "desktop_submit_pairing") {
            calls.push(args.rawCode.startsWith("auriga-pair:v1:") && args.label === "测试" ? "submitted" : "invalid");
            return { ...ticket, status: "pending" };
          }
          if (cmd === "desktop_poll_pairing") {
            calls.push("poll/" + args.pairingSessionId);
            emit("remote-node-state", target);
            return { ...ticket, status: approved ? "approved" : "pending", node: approved ? target : null };
          }
          const id = args.nodeId;
          if (cmd === "desktop_disconnect_remote_node") {
            calls.push("disconnect/" + id);
            emit("remote-node-state", { ...node(id), status: "disconnected", disconnectCategory: "user_disconnected" });
            return;
          }
          if (cmd === "desktop_connect_remote_node") { calls.push("connect/" + id); return node(id, "remote_client", 3); }
          if (cmd === "desktop_remove_remote_node") { calls.push("remove/" + id); return; }
          const f = args.frame;
          if (f.type !== "command") return;
          calls.push((id ?? "L") + "/" + f.command.action);
          const frame = { type: "command_result", requestId: f.requestId,
            outcome: { status: "ok", response: { action: "session_list", data: { sessions: [] } } } };
          if (id) emit("remote-server-frame", { nodeId: id, connectionGeneration: args.connectionGeneration, frame });
          else emit("server-frame", frame);
        },
      },
    });
  });
  await page.goto("http://127.0.0.1:4175");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const open = async () => {
    await button("设置").click();
    await button("节点连接").click();
  };
  const probe = (stage = "") => page.evaluate(s => (window as Window & { nodeTest?(s: string): string[] }).nodeTest!(s), stage);
  const check = async () => {
    expect(await page.evaluate(() => !/private-marker|auriga-pair:/.test(document.body.outerHTML +
      Array.from(document.querySelectorAll("input")).map(i => i.value).join("") +
      JSON.stringify(localStorage) + JSON.stringify(sessionStorage)) && document.body.scrollWidth <= innerWidth)).toBe(true);
    expect(errors).toEqual([]);
  };
  await open();
  return { button, open, probe, check };
}

for (const width of [1280, 390]) test.describe(String(width), () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });
  test("VNOD-001、002 核对与串行配对", async ({ page }) => {
    const { button, open, probe, check } = await setup(page);
    await button("N").click();
    await expect(button("节点连接")).toHaveCount(0);
    await button("R").click();
    await button("节点连接").click();
    await probe("self");
    await expect(page.getByText("不能连接本机节点")).toBeVisible();
    await probe("paste");
    await expect(page.getByText("https://example.test:443")).toBeVisible();
    await expect(page.getByRole("dialog", { name: "核对配对目标" })).toContainText("aaaa aaaa");
    await check();
    await button("取消").click();
    await probe("paste");
    await page.getByLabel("节点备注").fill("测试");
    await button("确认配对").click();
    await expect(page.getByText("等待远端批准")).toBeVisible();
    await button("关闭设置").click();
    await button("切换节点").click();
    await expect(page.locator(".node-popover").getByRole("region", { name: "P" })).toHaveCount(0);
    await button("切换节点").click();
    await open();
    await expect(page.getByText("等待远端批准")).toBeVisible();
    await probe("approve");
    await expect(page.getByText(/配对已批准/)).toBeVisible();
    await button("关闭设置").click();
    await button("切换节点").click();
    await expect(page.locator(".node-popover").getByRole("region", { name: "P" })
      .getByRole("status", { name: "在线" })).toBeVisible();
    await button("切换节点").click();
    expect((await probe()).filter(c => ["submitted", "invalid", "P/session_list"].includes(c))).toEqual(["submitted", "P/session_list"]);
    await check();
  });
  test("VNOD-003 VI-070 网络断连、认证失效和过时的移除确认分别处理", async ({ page }) => {
    const { button, probe, check } = await setup(page);
    const row = page.getByRole("article").filter({ hasText: "R · R" });
    await probe("network");
    await expect(row).toContainText("网络不可达");
    await probe("revoked");
    await expect(row).toContainText("认证失败或授权被撤销");
    await row.getByText("移除节点").click();
    await expect(button("确认移除")).toBeVisible();
    await probe("replaced");
    await button("确认移除").click();
    await expect(page.getByText("目标已变化，请重新选择")).toBeVisible();
    await expect(row).toContainText("在线");
    expect((await probe()).filter(c => /^(disconnect|connect|remove)\//.test(c))).toEqual([]);
    await check();
  });

  test("VNOD-003 VI-070 手动断开、重连、移除与窗口探活", async ({ page }) => {
    const { button, probe, check } = await setup(page);
    const row = page.getByRole("article").filter({ hasText: "R · R" });
    await row.getByText("断开连接").click();
    await expect(row).toContainText("手动断开");
    await expect(row).not.toContainText("认证失败或授权被撤销");
    await row.getByText("重新连接").click();
    await expect(row).toContainText("在线");
    await row.getByText("移除节点").click();
    await expect(page.getByText(/不会撤销对端信任/)).toBeVisible();
    await button("取消").click();
    expect((await probe()).filter(c => c.startsWith("remove/"))).toEqual([]);
    await row.getByText("移除节点").click();
    await button("确认移除").click();
    await expect(row).toHaveCount(0);
    await probe("late");
    await expect(row).toHaveCount(0);
    expect((await probe("probe")).filter(c => /^(disconnect|connect|remove)\//.test(c))).toEqual(["disconnect/R", "connect/R", "remove/R"]);
    expect((await probe("probe")).filter(c => c === "probe")).toHaveLength(1);
    await check();
  });
});
