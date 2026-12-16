import { expect, test, type Page } from "@playwright/test";
import type { SessionCreatedResult, TimelineGenerationToken } from "@auriga/contract-client";

async function setup(page: Page) {
  const errors: string[] = [];
  page.on("pageerror", () => errors.push("page"));
  page.on("console", e => { if (e.type() === "error" || e.text().includes("private-marker")) errors.push("console"); });
  await page.addInitScript(() => {
    const callbacks = new Map<number, (event: unknown) => void>();
    const listeners = new Map<string, number>();
    const emit = (name: string, payload: unknown) => callbacks.get(listeners.get("auriga://" + name)!)!({ payload });
    const remote = { nodeId: "R", label: "远端", status: "connected", grantedScope: "remote_client",
      connectionGeneration: 1, acceptedFeatures: [] };
    const calls: { action: string; node: string; payload: object }[] = [];
    const added = new Map<string, string[]>();
    const sessions = new Map<string, object[]>();
    let release: (() => void) | undefined;
    let refreshError = false;
    Object.assign(window, {
      folderProbe(action: string) {
        if (action === "release") release?.();
        if (action === "revoke") emit("remote-node-state", { ...remote, connectionGeneration: 2, grantedScope: "remote_notifier" });
        return calls.filter(c => c.action === action).map(c => ({ node: c.node, ...c.payload }));
      },
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(handler: (data: unknown) => void) {
          callbacks.set(callbacks.size + 1, handler);
          return callbacks.size;
        },
        async invoke(cmd: string, args: { event: string; handler: number; nodeId?: string; connectionGeneration?: number;
          frame: { type: string; requestId: string; command: { action: string; payload: {
            path: string | null; name: string; parentPath: string; workspacePath: string; harnessId: string } } } }) {
          if (cmd === "plugin:event|listen") {
            listeners.set(args.event, args.handler);
            return args.handler;
          }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { ...remote, nodeId: "L", grantedScope: "local_owner", connected: true };
          if (cmd === "desktop_remote_nodes_list") return [remote, { ...remote, nodeId: "N", label: "仅通知", grantedScope: "remote_notifier" }];
          const f = args.frame;
          if (f.type !== "command") return;
          const { action, payload } = f.command;
          const node = args.nodeId ?? "L";
          calls.push({ action, node, payload });
          const { path, parentPath, name } = payload;
          const homePath = args.nodeId ? "/home/dev" : "C:\\work";
          const sep = args.nodeId ? "/" : "\\";
          const join = (p: string, n: string) => p + (p.endsWith(sep) ? "" : sep) + n;
          let error = "";
          let data: object = {};
          if (action === "session_list") data = { sessions: sessions.get(node) ?? [] };
          if (action === "session_create") {
            const receipt = { sessionId: "new-" + f.requestId, generation: "new" as TimelineGenerationToken } satisfies SessionCreatedResult;
            sessions.set(node, [...(sessions.get(node) ?? []), { ...receipt, harnessId: payload.harnessId,
              workspacePath: payload.workspacePath, archived: false, isRunning: false, title: null }]);
            data = receipt;
          }
          if (action === "harness_config_list") data = { harnesses: [{ harnessId: "custom", enabled: true }] };
          if (action === "host_create_directory") {
            if (name === "exists") error = "当前目录下已存在同名文件或文件夹";
            else if (name === "denied") error = "宿主机父目录无写入权限，无法创建文件夹";
            else {
              added.set(parentPath, [...(added.get(parentPath) ?? []), name]);
              data = { name, parentPath, path: join(parentPath, name) };
              refreshError = name === "refresh";
            }
          }
          if (action === "host_list_directories") {
            if (path === "bad" || refreshError) error = "private-marker";
            refreshError = false;
            const currentPath = path ?? homePath;
            const entries = ["app", "docs", "with-space ", ...(added.get(currentPath) ?? [])].map(n => ({
              name: n, path: join(currentPath, n), isGitRepo: n === "app",
            }));
            data = { currentPath, homePath, parentPath: currentPath === join(homePath, "app") ? homePath : null,
              roots: args.nodeId ? ["/"] : ["C:\\", "D:\\"], entries, truncated: false };
          }
          const reply = () => {
            const frame = { type: "command_result", requestId: f.requestId, outcome: error
              ? { status: "err", category: "invalid_request", message: error } : { status: "ok", response: { action, data } } };
            if (args.nodeId) emit("remote-server-frame", { nodeId: node, connectionGeneration: args.connectionGeneration, frame });
            else emit("server-frame", frame);
          };
          if (path === "slow" || name === "delay") release = reply;
          else reply();
        },
      },
    });
  });
  await page.goto("http://127.0.0.1:4175");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const probe = (key: string) => page.evaluate(k => (window as Window & { folderProbe?(key: string): object[] }).folderProbe!(k), key);
  const pop = page.locator(".node-popover");
  const openNodes = async () => {
    if (!(await pop.isVisible())) await button("切换节点").click();
    return pop;
  };
  const manage = (name: string) => pop.getByRole("region", { name, exact: true }).getByRole("button", { name, exact: true });
  const path = page.getByLabel("工作目录");
  const title = page.getByLabel("会话标题");
  const browse = button("浏览文件夹");
  const open = async (node: string, initial = "") => {
    await openNodes();
    await manage(node).click();
    await button("新建会话").click();
    await title.fill("draft");
    await path.fill(initial);
    await browse.click();
  };
  const check = async () => {
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth &&
      document.documentElement.scrollHeight <= innerHeight &&
      [...document.querySelectorAll('[role="dialog"]')].every(d => d.scrollWidth <= d.clientWidth))).toBe(true);
    await expect(page.locator("body")).not.toContainText("private-marker");
    expect(errors).toEqual([]);
  };
  const field = page.getByLabel("文件夹名称");
  const start = async () => {
    await button("新建文件夹").click();
    await expect(field).toBeFocused();
  };
  const write = async (name: string) => {
    await field.fill(name);
    await button("创建").click();
  };
  const esc = () => page.keyboard.press("Escape");
  return { button, probe, openNodes, manage, path, title, browse, open, check, field, start, write, esc };
}

for (const width of [1280, 390]) test.describe(String(width), () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });
  const local = width === 1280;
  const node = local ? "本机" : "远端";
  const home = local ? "C:\\work" : "/home/dev";
  const sep = local ? "\\" : "/";
  const list = "host_list_directories";
  const create = "host_create_directory";

  test("VFLD-001 目录导航与选择", async ({ page }) => {
    const { button, probe, open, check, path, title, browse } = await setup(page);
    await open(node, "bad");
    await expect(page.getByRole("alert")).toContainText("无法读取");
    await button("主目录").click();
    if (local) {
      await button("D:\\").click();
      await expect(page.getByRole("navigation", { name: "目录路径" })).toHaveText("D:\\");
      await button("主目录").click();
    }
    const query = page.getByLabel("过滤目录");
    await query.fill("APP");
    await expect(page.getByText("Git", { exact: true })).toBeVisible();
    await expect(button("docs")).toHaveCount(0);
    await query.fill("none");
    await expect(page.getByText("没有匹配的目录")).toBeVisible();
    await query.clear();
    await button("with-space").click();
    await button("选中").click();
    await expect(page.getByRole("alert")).toContainText("无法准确");
    await button("app Git").dblclick();
    await button("上级").click();
    await button("app Git").dblclick();
    await button(local ? "work" : "dev").click();
    await check();
    await button("app Git").click();
    await button("选中").click();
    await expect(path).toHaveValue(home + sep + "app");
    await expect(title).toHaveValue("draft");
    const target = local ? "\\\\server\\share\\work" : "/home/dev/app";
    await path.fill(target);
    await browse.click();
    await expect(page.getByRole("navigation", { name: "目录路径" })).toContainText(local ? "\\\\server\\share" : "/");
    await button("选中").click();
    await expect(path).toHaveValue(target);
    expect(await probe(list)).toContainEqual({ node: local ? "L" : "R", path: target });
    expect(await probe(create)).toEqual([]);
    expect(await probe("session_create")).toEqual([]);
    await check();
  });

  test("VFLD-002 单层创建、失败和回填", async ({ page }) => {
    const { open, button, start, write, check, field, path, probe, browse } = await setup(page);
    await open(node);
    await start();
    await field.fill("../escape");
    await expect(button("创建")).toBeDisabled();
    expect(await probe(create)).toEqual([]);
    await write("exists");
    await expect(page.getByRole("alert")).toContainText("同名");
    await write("denied");
    await expect(page.getByRole("alert")).toContainText("无写入权限");
    await write("refresh");
    await expect(page.getByRole("alert")).toContainText("刷新失败");
    expect(await probe(create)).toHaveLength(3);
    await button("刷新目录").click();
    await start();
    await write("delay");
    await expect(button("创建")).toBeDisabled();
    await field.press("Enter");
    expect(await probe(create)).toHaveLength(4);
    await probe("release");
    await expect(button("delay")).toBeVisible();
    await check();
    await button("直接选中").click();
    await expect(path).toHaveValue(home + sep + "delay");
    await path.fill(home);
    await browse.click();
    await start();
    await write("next");
    await button("进入目录").click();
    await button("选中").click();
    await expect(path).toHaveValue(home + sep + "next");
    expect(await probe(create)).toEqual(["exists", "denied", "refresh", "delay", "next"].map(name =>
      ({ node: local ? "L" : "R", parentPath: home, name })));
    await button("custom").click();
    await button("确认新建会话").click();
    await expect.poll(() => probe("session_create")).toMatchObject([{ workspacePath: home + sep + "next" }]);
    await check();
  });

  test("VFLD-003 分层退出、重开、迟到与失权", async ({ page }) => {
    const { open, openNodes, button, start, esc, check, path, title, browse, probe, manage } = await setup(page);
    await openNodes();
    await expect(manage("仅通知")).toHaveCount(0);
    await open("本机");
    await start();
    const name = page.getByLabel("文件夹名称");
    await name.fill("草稿");
    for (const flags of [{ isComposing: true }, { keyCode: 229 }]) {
      await name.dispatchEvent("keydown", { key: "Escape", bubbles: true, cancelable: true, ...flags });
      await expect(name).toHaveValue("草稿");
      await expect(name).toBeFocused();
    }
    await esc();
    await expect(button("新建文件夹")).toBeFocused();
    await esc();
    await expect(browse).toBeFocused();
    await expect(title).toHaveValue("draft");
    await esc();
    await expect(button("新建会话")).toBeFocused();
    expect(await probe(create)).toEqual([]);
    await button("新建会话").click();
    await path.fill("slow");
    await browse.click();
    await expect.poll(() => probe(list)).toHaveLength(2);
    await esc();
    await path.fill("D:\\");
    await browse.click();
    await expect(button("新建文件夹")).toBeEnabled();
    await probe("release");
    await expect(page.getByRole("navigation", { name: "目录路径" })).toHaveText("D:\\");
    await start();
    await page.getByLabel("文件夹名称").fill("delay");
    await button("创建").click();
    await expect.poll(() => probe(create)).toHaveLength(1);
    await esc();
    await expect(button("新建文件夹")).toBeFocused();
    await esc();
    await esc();
    await open("远端");
    await expect(button("新建文件夹")).toBeEnabled();
    await probe("release");
    await expect(page.getByRole("navigation", { name: "目录路径" })).toContainText("dev");
    expect(await probe(list)).toHaveLength(4);
    await probe("revoke");
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await openNodes();
    await expect(manage("远端")).toHaveCount(0);
    await button("切换节点").click();
    expect(await probe(create)).toHaveLength(1);
    await check();
  });
});
