import { expect, test, type Page } from "@playwright/test";

const url = "http://127.0.0.1:4175/";

test("VCON-007 无桥禁止回退到预览", async ({ page }) => {
  for (const view of ["", "smoke", "picker", "sidebar", "conversation", "composer", "inspector", "settings", "shell"]) {
    const path = view === "smoke" ? "/?smoke=1" : view === "picker" ? "/vue.html?picker" : view ? "/?" + view + "-preview=1" : "/";
    const response = await page.goto(new URL(path, url).href);
    if (view === "picker" && response?.status() === 404) continue;
    await expect(page.getByRole("alert")).toHaveText("桌面宿主不可用");
    await expect(page.locator("section")).toHaveCount(0);
    expect(await page.evaluate(() => "__TAURI_INTERNALS__" in window)).toBe(false);
  }
});

async function directory(page: Page, mode: "owner" | "manual" | "admin" | "offline" = "owner") {
  const errors: string[] = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("console", msg => { if (msg.text().includes("private-marker")) errors.push(msg.text()); });
  await page.addInitScript(mode => {
    const callbacks = new Map<number, (event: unknown) => void>();
    const listeners = new Map<string, number>();
    const watches = new Map<string, { subscriptionId: string; connectionGeneration: number | undefined }>();
    const outgoing: string[] = [];
    const emit = (name: string, payload: unknown) =>
      callbacks.get(listeners.get("auriga://" + name)!)!({ payload });
    const remote = (nodeId: string, grantedScope = "remote_client") => ({
      nodeId, label: nodeId, grantedScope, status: "connected", connectionGeneration: 2, acceptedFeatures: [],
    });
    const pending: (() => void)[] = [];
    Object.assign(window, {
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(handler: (data: unknown) => void) {
          callbacks.set(callbacks.size + 1, handler);
          return callbacks.size;
        },
        async invoke(cmd: string, args: { event: string; handler: number; nodeId?: string; connectionGeneration?: number;
          frame: { type: string; subscriptionId: string; requestId: string; command: { action: string } } }) {
          if (cmd === "plugin:event|listen") {
            listeners.set(args.event, args.handler);
            return args.handler;
          }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { ...remote("L", mode === "admin" ? "local_admin" : "local_owner"),
            connected: mode !== "offline" };
          if (cmd === "desktop_remote_nodes_list") return mode === "offline" ?
            [{ ...remote("A"), status: "disconnected", grantedScope: null }, remote("B", "remote_notifier")] :
            [remote("A"), remote("B", mode === "owner" ? "remote_notifier" : "remote_client")];
          if (cmd === "desktop_probe_remote_connections") return;
          if (!["desktop_send_frame", "desktop_remote_send_frame"].includes(cmd)) {
            outgoing.push(cmd);
            throw new Error("unexpected command");
          }
          const id = args.nodeId ?? "L";
          const f = args.frame;
          outgoing.push(id + ":" + (f.command?.action ?? f.type));
          if (f.type === "subscribe")
            watches.set(id, { subscriptionId: f.subscriptionId, connectionGeneration: args.connectionGeneration });
          if (f.type !== "command") return;
          pending.push(() => {
            const frame = { type: "command_result", requestId: f.requestId,
              outcome: id === "L" ? { status: "ok", response: { action: "session_list", data: { sessions: [] } } }
                : { status: "err", category: "internal_unavailable", message: "private-marker" } };
            if (id === "L") emit("server-frame", frame);
            else emit("remote-server-frame", { nodeId: id, connectionGeneration: args.connectionGeneration, frame });
          });
        },
      },
      directoryProbe(stage: string) {
        if (stage.startsWith("ready:")) {
          const id = stage.slice(6);
          const { subscriptionId, connectionGeneration } = watches.get(id)!;
          const frame = { type: "watch_update", subscriptionId, revision: 1,
            state: { topic: "sessions_summary", snapshot: [{ sessionId: "same", title: id + "会话" }] } };
          if (id === "L") emit("server-frame", frame);
          else emit("remote-server-frame", { nodeId: id, connectionGeneration, frame });
        }
        if (stage === "lost") emit("remote-node-state", { ...remote("B"), status: "disconnected", grantedScope: null });
        if (stage === "list") pending.forEach(resolve => resolve());
        if (stage === "push") for (const [id, { subscriptionId, connectionGeneration }] of watches) {
          const frame = { type: "watch_update", subscriptionId, revision: 1,
            state: { topic: "sessions_summary", snapshot: [{ sessionId: "same", title: id + "<img src=x>" }] } };
          if (id === "L") emit("server-frame", frame);
          else {
            const stale = { ...frame, revision: 9, state: { topic: "sessions_summary",
              snapshot: [{ sessionId: "same", title: "private-marker" }] } };
            emit("remote-server-frame", { nodeId: id, connectionGeneration: 1, frame: stale });
            emit("remote-server-frame", { nodeId: id, frame: stale });
            emit("remote-server-frame", { nodeId: id, connectionGeneration, frame });
          }
        }
        if (stage === "disconnect") emit("remote-node-state", { ...remote("A"), status: "disconnected" });
        return outgoing;
      },
    });
  }, mode);
  const probe = (stage: string) => page.evaluate(s =>
    (window as Window & { directoryProbe?: (stage: string) => string[] }).directoryProbe!(s), stage);
  await page.setViewportSize({ width: 390, height: 600 });
  await page.goto(url);
  const switcher = page.getByRole("button", { name: "切换节点", exact: true });
  const pop = page.locator(".node-popover");
  const openNodes = async () => {
    if (!(await pop.isVisible())) await switcher.click();
  };
  return { probe, switcher, pop, openNodes, errors };
}

test("IVS-002 旧参数无法替换候选桥或更改节点权限", async ({ page }) => {
  const { probe, errors } = await directory(page);
  const expected = ["A:session_list", "A:subscribe", "L:session_list", "L:subscribe", "L:subscribe"];
  const queries = ["", "?smoke=1", "?picker", "vue.html?picker", "?scope=remote_notifier&multinode=1&bootMode=pending_mode_choice",
    ...["sidebar", "conversation", "composer", "inspector", "settings", "shell"].map(name => "?" + name + "-preview=1")];
  for (const query of queries) {
    const response = query ? await page.goto(url + query) : undefined;
    if (query === "vue.html?picker" && response?.status() === 404) {
      expect(await probe("calls")).toEqual([]);
      expect(await page.evaluate(() => "__aurigaMockHost" in window)).toBe(false);
      continue;
    }
    await expect(page).toHaveURL(url + query);
    await expect.poll(async () => (await probe("calls")).sort()).toEqual(expected);
    await probe("ready:L");
    await expect(page.locator(".sidebar-list")).toContainText("L会话");
    await expect(page.getByRole("dialog")).toHaveCount(0);
    expect(await page.evaluate(() => "__aurigaMockHost" in window)).toBe(false);
    expect((await probe("calls")).sort()).toEqual(expected);
  }
  expect(errors).toEqual([]);
});

test("VCON-007 候选摘要按节点加载、隔离和断开", async ({ page }) => {
  const { probe, pop, openNodes, errors } = await directory(page);
  await openNodes();
  const local = pop.getByRole("region", { name: "本机", exact: true });
  const a = pop.getByRole("region", { name: "A", exact: true });
  const b = pop.getByRole("region", { name: "B", exact: true });
  await expect(local).toContainText("正在加载会话");
  await expect(a).toContainText("正在加载会话");
  await expect(b).toContainText("无会话读取权限");
  await expect(b.locator("button")).toHaveCount(1);
  await expect(b.getByRole("button", { name: "设置", exact: true })).toBeVisible();

  await probe("list");
  await expect(page.locator(".sidebar-list")).toContainText("暂无会话");
  await openNodes();
  await expect(a).toContainText("会话同步失败");

  await probe("push");
  await expect(page.locator(".sidebar-list")).toContainText("L<img src=x>");
  await expect(page.locator("img, select")).toHaveCount(0);
  await openNodes();
  await a.getByRole("button", { name: "A", exact: true }).click();
  await expect(page.locator(".sidebar-list")).toContainText("A<img src=x>");
  await expect(page.locator("img, select")).toHaveCount(0);

  expect((await probe("disconnect")).sort()).toEqual(["A:session_list", "A:subscribe", "L:session_list", "L:subscribe", "L:subscribe"]);
  await expect(page.getByRole("region", { name: "A", exact: true })).toContainText("已断开");
  await expect(page.locator("aside .row")).toHaveCount(0);
  await page.getByRole("button", { name: "切换至 本机", exact: true }).click();
  await expect(page.locator("aside .row")).toHaveCount(1);
  await expect(page.locator(".sidebar-list")).toContainText("L<img src=x>");
  await expect(page.locator("body")).not.toContainText("private-marker");
  expect(await page.evaluate(() => document.body.scrollWidth <= innerWidth)).toBe(true);
  expect(errors).toEqual([]);
});

test("IVW-001 本机仅管理员时按目录选中 A，保留本机运维设置", async ({ page }) => {
  const { probe, switcher, errors } = await directory(page, "admin");
  await expect(switcher).toContainText("本机");
  await probe("ready:B");
  await expect(switcher).toContainText("本机");
  await probe("ready:A");
  await expect(switcher).toContainText("A");
  await expect(page.locator(".sidebar-list")).toContainText("A会话");
  await page.getByRole("button", { name: "设置", exact: true }).click();
  await page.getByRole("button", { name: "本机", exact: true }).click();
  await expect(page.getByRole("button", { name: "网关服务", exact: true })).toBeVisible();
  expect(await probe("calls")).not.toContain("L:session_list");
  expect(errors).toEqual([]);
});

test("IVW-001 本机待定时手选 B，放行其他摘要后断线不跳台", async ({ page }) => {
  const { probe, switcher, openNodes, pop, errors } = await directory(page, "manual");
  await expect(switcher).toContainText("本机");
  await probe("ready:B");
  await openNodes();
  await pop.getByRole("button", { name: "B", exact: true }).click();
  await probe("ready:A");
  await probe("ready:L");
  await probe("list");
  await expect(page.locator(".sidebar-list")).toContainText("B会话");
  await probe("lost");
  await expect(switcher).toContainText("B");
  await expect(page.getByRole("region", { name: "B", exact: true })).toContainText("已断开");
  await expect(page.getByRole("button", { name: "切换至 本机" })).toBeVisible();
  await expect(page.locator("body")).not.toContainText("B会话");
  expect(errors).toEqual([]);
});

test("IVW-001 全部无会话权限时保留离线提示和桌面连接管理", async ({ page }) => {
  const { probe, errors } = await directory(page, "offline");
  await expect(page.getByRole("button", { name: "重新连接宿主" })).toBeVisible();
  await page.getByRole("button", { name: "管理桌面连接" }).click();
  const panel = page.getByRole("dialog", { name: "管理桌面连接" });
  await expect(panel.getByRole("button", { name: "重新连接", exact: true })).toBeVisible();
  await expect(panel.getByRole("button", { name: "网关服务" })).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(panel).toHaveCount(0);
  expect(await probe("calls")).toEqual([]);
  expect(errors).toEqual([]);
});
