import { expect, test, type Page } from "@playwright/test";

test.describe("IVS-010/VPRD-003 窗口启动回调", () => {
  test.use({ userAgent: "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Safari/537.36" });
  for (const mode of ["normal", "persisted", "unmounted"]) test(mode, async ({ page }) => {
    const errors: string[] = [];
    page.on("pageerror", () => errors.push("page"));
    await page.addInitScript(() => {
      let release!: () => void;
      const boot = new Promise<void>(resolve => { release = resolve; });
      const listeners = new Map<number, string>();
      let ready = false;
      let next = 0;
      let opened = 0;
      let closed = 0;
      let resizes = 0;
      let checks = 0;
      Object.assign(window, {
        isTauri: true,
        __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
        __TAURI_INTERNALS__: {
          metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
          transformCallback() { return ++next; },
          unregisterCallback() {},
          async invoke(command: string, args: { event: string; eventId: number }) {
            if (command === "plugin:event|listen") {
              listeners.set(++next, args.event);
              opened++;
              if (args.event === "tauri://resize") resizes++;
              return next;
            }
            if (command === "plugin:event|unlisten") {
              listeners.delete(args.eventId);
              closed++;
              return;
            }
            if (command === "plugin:window|is_maximized") { checks++; return false; }
            if (command === "desktop_remote_nodes_list") return [];
            if (command === "desktop_bootstrap_state") {
              ready = true;
              await boot;
              return { nodeId: "L", platform: "tauri-windows", connected: false,
                grantedScope: "local_owner", acceptedFeatures: [] };
            }
          },
        },
        releaseBoot: release,
        bootCounts: () => ({ ready, opened, closed, resizes, checks, active: listeners.size,
          mounted: !!document.querySelector("#workbench")?.children.length, platform: document.documentElement.dataset.platform }),
      });
    });
    const counts = () => page.evaluate(() => (window as typeof window & { bootCounts(): object }).bootCounts());
    const hide = (persisted: boolean) => page.evaluate(value => {
      window.dispatchEvent(new PageTransitionEvent("pagehide", { persisted: value }));
    }, persisted);
    await page.goto("/");
    const initial = { ready: true, opened: 5, closed: 0, resizes: 0, checks: 0, active: 5,
      mounted: true, platform: "tauri-linux" };
    await expect.poll(counts).toEqual(initial);
    if (mode !== "normal") await hide(mode === "persisted");
    const disposed = { ...initial, closed: 5, active: 0, mounted: false };
    await expect.poll(counts).toEqual(mode === "unmounted" ? disposed : initial);
    await page.evaluate(async () => {
      (window as typeof window & { releaseBoot(): void }).releaseBoot();
      await new Promise<void>(done => requestAnimationFrame(() => requestAnimationFrame(() => done())));
    });
    if (mode === "unmounted") {
      expect(await counts()).toEqual(disposed);
    } else {
      const running = { ...initial, opened: 6, active: 6, checks: 1, resizes: 1, platform: "tauri-windows" };
      await expect.poll(counts).toEqual(running);
      await hide(false);
      await expect.poll(counts).toEqual({ ...running, active: 0, closed: 6, mounted: false });
    }
    expect(errors).toEqual([]);
  });
});

async function fixture(page: Page, admin = false) {
  const errors: string[] = [];
  page.on("console", e => { if (e.type() === "error" || e.text().includes("private-marker")) errors.push(e.type()); });
  page.on("pageerror", () => errors.push("page"));
  await page.addInitScript(admin => {
    const listeners = new Map<string, number>();
    const callbacks = new Map<number, (data: unknown) => void>();
    const calls: string[] = [];
    const emit = (name: string, payload: unknown) => callbacks.get(listeners.get("auriga://" + name)!)!({ payload });
    const node = (nodeId: string, grantedScope: string) => ({ nodeId, label: nodeId, grantedScope, protocolVersion: 1,
      acceptedFeatures: [], connectionGeneration: 1, connected: true, productVersion: "1", status: "connected" });
    const local = node("L", admin ? "local_admin" : "local_owner");
    let host = "";
    Object.assign(window, {
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      lifecycle(stage: string) {
        if (stage === "guard") emit("close-guard-active", { activeRuns: 2, pendingApprovals: 1, shouldWarn: true });
        if (stage === "bad") emit("close-guard-active", { activeRuns: "private-marker" });
        if (stage === "lost") emit("host-disconnected", "private-marker");
        if (stage === "status") emit("server-frame", { type: "watch_update", subscriptionId: host, revision: 1,
          state: { topic: "host_status", snapshot: { nodeId: "L", activeSessions: 7, trustTamperedCount: 2, keyProtection: "degraded_key_file" } } });
        return calls;
      },
      __TAURI_INTERNALS__: {
        transformCallback(fn: (data: unknown) => void) { callbacks.set(callbacks.size + 1, fn); return callbacks.size; },
        async invoke(cmd: string, args: { event: string; handler: number; nodeId?: string; connectionGeneration?: number; frame: { type: string;
          requestId: string; command: { action: string }; subscriptionId: string; target: { topic: string } } }) {
          if (cmd === "plugin:event|listen") { listeners.set(args.event, args.handler); return args.handler; }
          if (cmd === "plugin:event|unlisten" || cmd === "desktop_probe_remote_connections") return;
          if (cmd === "desktop_bootstrap_state") return local;
          if (cmd === "desktop_remote_nodes_list") return [node("R", "remote_client"), node("N", "remote_notifier")];
          if (cmd === "desktop_confirm_close_window" || cmd === "desktop_reconnect_host") {
            calls.push(cmd);
            if (calls.filter(c => c === cmd).length === 1) throw new Error("private-marker");
            return local;
          }
          const f = args.frame;
          const id = args.nodeId ?? "L";
          if (f.type === "subscribe") {
            calls.push(id + "/" + f.target.topic);
            if (f.target.topic === "host_status") host = f.subscriptionId;
          }
          if (f.type !== "command") return;
          const action = f.command.action;
          calls.push(id + "/" + action);
          const data = action === "host_shutdown" ? { accepted: calls.filter(c => c === "L/host_shutdown").length === 2 } :
            { sessions: [{ sessionId: id, title: id + "会话" }] };
          const frame = { type: "command_result", requestId: f.requestId, outcome: { status: "ok", response: { action, data } } };
          if (args.nodeId) emit("remote-server-frame", { nodeId: id, connectionGeneration: args.connectionGeneration, frame });
          else emit("server-frame", frame);
        },
      },
    });
  }, admin);
  await page.goto("http://127.0.0.1:4175");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const probe = (stage = "") => page.evaluate(s => (window as Window & { lifecycle?(s: string): string[] }).lifecycle!(s), stage);
  const open = button("设置");
  await expect(open).toBeVisible();
  const check = async () => {
    await expect(page.locator("body")).not.toContainText("private-marker");
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    expect(errors).toEqual([]);
  };
  return { open, button, probe, check };
}

for (const width of [390, 1280]) test.describe(String(width), () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });
  test("VWIN-001 关窗只确认一次、失败可重试", async ({ page }) => {
    const { open, button, probe, check } = await fixture(page);
    await open.click();
    await probe("guard");
    await probe("guard");
    const guard = page.getByRole("dialog", { name: "确认关闭窗口" });
    await expect(guard).toHaveCount(1);
    await expect(guard).toContainText("2 项运行中的任务，1 项待审批");
    await page.keyboard.press("Escape");
    await expect(guard).toHaveCount(0);
    await expect(button("关闭设置")).toBeVisible();
    await probe("bad");
    await expect(guard).toContainText("无法核实");
    await button("取消").click();
    expect(await probe()).not.toContain("desktop_confirm_close_window");
    await probe("guard");
    await button("确认关闭").click();
    await expect(guard).toContainText("关闭窗口失败");
    await button("确认关闭").click();
    await expect(guard).toHaveCount(0);
    expect((await probe()).filter(c => c.includes("close") || c.includes("shutdown")))
      .toEqual(["desktop_confirm_close_window", "desktop_confirm_close_window"]);
    await check();
  });
  test("VWIN-002 本机重连与状态恢复", async ({ page }) => {
    const { open, button, probe, check } = await fixture(page);
    await expect(page.locator(".sidebar")).toContainText("L会话");
    await probe("lost");
    await expect(page.locator(".sidebar")).not.toContainText("L会话");
    await button("切换至 R").click();
    await expect(page.getByText("R会话")).toBeVisible();
    expect(await probe()).not.toContain("desktop_reconnect_host");
    await button("重新连接宿主").click();
    await expect(page.getByText(/本机重连失败/)).toBeVisible();
    await button("重新连接宿主").click();
    await button("切换节点").click();
    await page.locator(".node-popover").getByRole("region", { name: "本机", exact: true }).getByRole("button", { name: "本机", exact: true }).click();
    await expect(page.locator(".sidebar")).toContainText("L会话");
    const calls = await probe("status");
    expect(calls.filter(c => c.startsWith("L/"))).toEqual(
      [...Array(2).fill(["L/host_status", "L/sessions_summary", "L/session_list"])].flat());
    await open.click();
    await button("节点连接").click();
    await expect(page.getByText(/活跃会话 7/)).toBeVisible();
    await check();
  });
  test("VWIN-003 显式停机与真实断开分离", async ({ page }) => {
    const { open, button, probe, check } = await fixture(page, width === 390);
    const local = page.getByRole("region", { name: "本机", exact: true });
    await open.click();
    if (width === 390) await button("本机").click();
    await button("节点连接").click();
    await button("停止本机宿主").click();
    await button("取消").click();
    await button("R").click();
    await button("节点连接").click();
    await expect(button("停止本机宿主")).toHaveCount(0);
    await button("N").click();
    await expect(button("节点连接")).toHaveCount(0);
    await button("本机").click();
    await button("节点连接").click();
    expect(await probe()).not.toContain("L/host_shutdown");
    await button("停止本机宿主").click();
    await button("确认停机").click();
    await expect(page.getByText("宿主未受理停机请求")).toBeVisible();
    await button("停止本机宿主").click();
    await button("确认停机").click();
    await expect(button("等待宿主断开")).toBeDisabled();
    await expect(button("重新连接宿主")).toHaveCount(0);
    const calls = await probe("lost");
    expect(calls.filter(c => c.includes("shutdown"))).toEqual(["L/host_shutdown", "L/host_shutdown"]);
    if (width === 390) {
      expect(calls).not.toContain("L/session_list");
      await expect(button("切换节点")).toContainText("R");
      await button("切换节点").click();
    }
    await expect(local).toContainText("已断开");
    await expect(button("重新连接宿主")).toBeVisible();
    await check();
  });
});
