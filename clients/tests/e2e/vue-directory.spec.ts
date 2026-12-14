import { expect, test } from "@playwright/test";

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

test("VCON-007 候选摘要按节点加载、隔离和断开", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("console", msg => { if (msg.text().includes("private-marker")) errors.push(msg.text()); });
  await page.addInitScript(() => {
    const callbacks = new Map<number, (event: unknown) => void>();
    const listeners = new Map<string, number>();
    const watches = new Map<string, string>();
    const outgoing: string[] = [];
    const emit = (name: string, payload: unknown) =>
      callbacks.get(listeners.get("auriga://" + name)!)!({ payload });
    const remote = (nodeId: string, grantedScope = "remote_client") => ({
      nodeId, label: nodeId, grantedScope, status: "connected", connectionGeneration: 1, acceptedFeatures: [],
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
        async invoke(cmd: string, args: { event: string; handler: number; nodeId?: string;
          frame: { type: string; subscriptionId: string; requestId: string; command: { action: string } } }) {
          if (cmd === "plugin:event|listen") {
            listeners.set(args.event, args.handler);
            return args.handler;
          }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { ...remote("L", "local_owner"), connected: true };
          if (cmd === "desktop_remote_nodes_list") return [remote("A"), remote("B", "remote_notifier")];
          if (!["desktop_send_frame", "desktop_remote_send_frame"].includes(cmd)) {
            outgoing.push(cmd);
            throw new Error("unexpected command");
          }
          const id = args.nodeId ?? "L";
          const f = args.frame;
          outgoing.push(id + ":" + (f.command?.action ?? f.type));
          if (f.type === "subscribe") watches.set(id, f.subscriptionId);
          if (f.type !== "command") return;
          pending.push(() => {
            const frame = { type: "command_result", requestId: f.requestId,
              outcome: id === "L" ? { status: "ok", response: { action: "session_list", data: { sessions: [] } } }
                : { status: "error", message: "private-marker" } };
            if (id === "L") emit("server-frame", frame);
            else emit("remote-server-frame", { nodeId: id, frame });
          });
        },
      },
      directoryProbe(stage: string) {
        if (stage === "list") pending.forEach(resolve => resolve());
        if (stage === "push") for (const [id, subscriptionId] of watches) {
          const frame = { type: "watch_update", subscriptionId, revision: 1,
            state: { topic: "sessions_summary", snapshot: [{ sessionId: "same", title: id + "<img src=x>" }] } };
          if (id === "L") emit("server-frame", frame);
          else emit("remote-server-frame", { nodeId: id, frame });
        }
        if (stage === "disconnect") emit("remote-node-state", { ...remote("A"), status: "disconnected" });
        return outgoing;
      },
    });
  });
  const probe = (stage: string) => page.evaluate(s =>
    (window as Window & { directoryProbe?: (stage: string) => string[] }).directoryProbe!(s), stage);
  await page.setViewportSize({ width: 390, height: 600 });
  await page.goto(url);
  const local = page.getByRole("region", { name: "本机" });
  const a = page.getByRole("region", { name: "A" });
  await expect(local).toContainText("正在加载会话");
  await expect(a).toContainText("正在加载会话");
  await expect(page.getByRole("region", { name: "B" })).toContainText("无会话读取权限");
  await probe("list");
  await expect(local).toContainText("暂无会话");
  await expect(a).toContainText("会话同步失败");
  await probe("push");
  await expect(a).toContainText("A<img src=x>");
  await expect(local).toContainText("L<img src=x>");
  await expect(page.locator("img, input, textarea, select")).toHaveCount(0);
  await expect(page.locator("button")).toHaveText(["设置", "管理会话", "设置", "管理会话", "设置"]);
  await expect(page.getByRole("region", { name: "B" }).locator("button")).toHaveText(["设置"]);
  expect((await probe("disconnect")).sort()).toEqual(["A:session_list", "A:subscribe", "L:session_list", "L:subscribe", "L:subscribe"]);
  await expect(a).toContainText("已断开");
  await expect(a.locator("li")).toHaveCount(0);
  await expect(local.locator("li")).toHaveCount(1);
  await expect(page.locator("body")).not.toContainText("private-marker");
  expect(await page.evaluate(() => document.body.scrollWidth <= innerWidth)).toBe(true);
  expect(errors).toEqual([]);
});
