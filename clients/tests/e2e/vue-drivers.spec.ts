import { expect, test, type Page } from "@playwright/test";

async function candidate(page: Page, admin = false, disconnect = "") {
  const errors: string[] = [];
  page.on("pageerror", e => errors.push(e.message));
  page.on("console", e => { if (e.type() === "error" || e.text().includes("private-marker")) errors.push(e.type()); });
  await page.addInitScript(({ admin, disconnect }) => {
    const callbacks = new Map<number, (event: unknown) => void>();
    const events = new Map<string, number>();
    const calls: string[] = [];
    const remote = (nodeId: string, grantedScope: string) => ({ nodeId, label: nodeId, grantedScope,
      connectionGeneration: 1, status: "connected", acceptedFeatures: [] });
    const capabilities = { driverTrack: "standard_acp", permissionModes: [{ id: "full", label: "完全访问", dangerous: true }] };
    const harnesses = [
      { harnessId: "alpha", enabled: true, source: "builtin_plugin", removable: true, capabilities },
      { harnessId: "beta", enabled: true, source: "declarative_acp", removable: true, capabilities },
      { harnessId: "legacy", enabled: true, capabilities: { driverTrack: "native" } },
    ];
    const writes: unknown[] = [];
    Object.assign(window, {
      calls, writes, isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(handler: (data: unknown) => void) {
          callbacks.set(callbacks.size + 1, handler);
          return callbacks.size;
        },
        async invoke(cmd: string, args: { event: string; handler: number; nodeId?: string; connectionGeneration?: number; frame: { type: string; requestId: string;
          command: { action: string; payload: { harnessId: string; enabled: boolean } } } }) {
          if (cmd === "plugin:event|listen") { events.set(args.event, args.handler); return args.handler; }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { ...remote("L", admin ? "local_admin" : "local_owner"), connected: true };
          if (cmd === "desktop_remote_nodes_list") return [remote("R", "remote_client"), remote("N", "remote_notifier")];
          const f = args.frame;
          if (f.type !== "command") return;
          const { action, payload } = f.command;
          const id = args.nodeId ?? "L";
          calls.push(id + "/" + action);
          if (action === disconnect) {
            callbacks.get(events.get("auriga://host-disconnected")!)!({ payload: "private-marker" });
            return;
          }
          if (/^harness_(config_update|config_remove|reload_env)$/.test(action)) writes.push(payload);
          if (action === "harness_config_update") {
            const i = harnesses.findIndex(h => h.harnessId === payload.harnessId);
            if (i < 0) harnesses.push({ capabilities, ...payload });
            else {
              Object.assign(harnesses[i]!, payload);
              if (payload.harnessId === "beta") {
                harnesses[i]!.capabilities = payload.enabled ? capabilities : { ...capabilities, permissionModes: [] };
              }
            }
          }
          if (action === "harness_config_remove") harnesses.splice(harnesses.findIndex(h => h.harnessId === payload.harnessId), 1);
          const data = action === "session_list" ? { sessions: [] }
            : action === "harness_config_list" ? { harnesses, availableCatalog: [{ harnessId: "gamma",
              displayName: "Gamma", installed: false, integrated: false }] }
            : action === "harness_reload_env" ? { envRevision: 2, pathEntriesCount: 3, reloadedAtMs: 20, reloadedHarnessIds: ["alpha"] }
            : action === "harness_config_remove" ? { harnessId: payload.harnessId, removed: true } : payload;
          const frame = { type: "command_result", requestId: f.requestId, outcome: { status: "ok", response: { action, data } } };
          const event = args.nodeId ? "remote-server-frame" : "server-frame";
          callbacks.get(events.get("auriga://" + event)!)!({ payload: args.nodeId ? { nodeId: id, connectionGeneration: args.connectionGeneration, frame } : frame });
        },
      },
    });
  }, { admin, disconnect });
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

test("ACP-103 已停用驱动不携带过期模式重新启用，清除须显式选择", async ({ page }) => {
  const { button, calls, finish, writes } = await candidate(page);
  await button("智能体驱动").click();
  const edit = button("编辑 beta");
  const enabled = page.getByLabel("启用驱动");
  const save = button("保存驱动");
  await edit.click();
  await page.getByLabel(/完全访问/).check();
  await enabled.uncheck();
  await save.click();
  await edit.click();
  const disabled = { harnessId: "beta", enabled: false, customProgram: null, defaultPermissionMode: "full" };
  expect(await writes()).toEqual([disabled]);
  await expect(page.getByLabel(/完全访问/)).toHaveCount(0);
  const native = page.getByLabel("遵循原生默认");
  await expect(native).not.toBeChecked();
  await enabled.check();
  await save.click();
  await expect(page.getByText("请选择当前驱动支持的权限模式")).toBeVisible();
  expect(await writes()).toEqual([disabled]);

  await native.check();
  await save.click();
  await edit.click();
  const restored = { ...disabled, enabled: true, defaultPermissionMode: null };
  expect(await writes()).toEqual([disabled, restored]);
  await expect(native).toBeChecked();
  await page.getByLabel(/完全访问/).check();
  await save.click();
  await expect(edit).toBeVisible();
  expect(await writes()).toEqual([disabled, restored, { ...disabled, enabled: true }]);
  expect((await calls()).filter(c => c.includes("/harness_"))).toEqual([
    "L/harness_config_list", "L/harness_config_update", "L/harness_config_list",
    "L/harness_config_update", "L/harness_config_list", "L/harness_config_update", "L/harness_config_list",
  ]);
  await finish();
});

for (const write of [true, false]) test("VDRV-003 驱动断连只提示在途写入 " + write, async ({ page }) => {
  const { button, dialog, calls, finish } = await candidate(page, false, write ? "harness_reload_env" : "harness_config_list");
  await button("智能体驱动").click();
  if (write) await button("重载环境并平滑重启").click();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByText(/本机驱动操作结果未知/)).toHaveCount(write ? 1 : 0);
  expect((await calls()).filter(c => c.endsWith("harness_reload_env"))).toHaveLength(write ? 1 : 0);
  await finish();
});

test("VDRV-003 移除确认前切换节点使旧确认失效、切回重提归属本机", async ({ page }) => {
  const { button, dialog, calls, finish, writes } = await candidate(page);
  await button("智能体驱动").click();
  await button("移除 beta").click();
  await expect(button("确认移除")).toBeVisible();
  // 取消确认不派发写请求，切换至远端节点 R 后不显示本机驱动管理与确认入口
  await page.keyboard.press("Escape");
  await expect(button("确认移除")).toHaveCount(0);
  await button("R").click();
  await expect(button("确认移除")).toHaveCount(0);
  await expect(button("智能体驱动")).toHaveCount(0);
  expect((await calls()).filter(c => c.endsWith("harness_config_remove"))).toEqual([]);
  expect(await writes()).toEqual([]);
  // 切回本机 L 重新打开确认并提交：归属 L 发送且仅发送一次
  await button("本机").click();
  await button("智能体驱动").click();
  await button("移除 beta").click();
  await button("确认移除").click();
  await expect(dialog).toContainText("已移除驱动");
  expect((await calls()).filter(c => c.endsWith("harness_config_remove"))).toEqual(["L/harness_config_remove"]);
  expect(await writes()).toEqual([{ harnessId: "beta" }]);
  await finish();
});

for (const width of [1280, 390]) for (const theme of ["daylight", "obsidian", "slate"]) {
  test("VDRV-001 至 VDRV-003 本机驱动 " + width + theme, async ({ page }) => {
    await page.setViewportSize({ width, height: width === 390 ? 600 : 800 });
    const { button, calls, dialog, finish, writes } = await candidate(page, theme === "slate");
    await page.locator("html").evaluate((el, name) => { el.dataset.theme = name; }, theme);
    expect(await calls()).not.toContain("L/harness_config_list");
    await button("智能体驱动").click();
    await expect(button("编辑 alpha")).toBeVisible();
    await expect(dialog).toContainText("按驱动官方说明");
    await expect(button("移除 alpha")).toHaveCount(0);
    await expect(button("移除 legacy")).toHaveCount(0);
    expect((await calls()).filter(c => /harness|probe|warm/.test(c))).toEqual(["L/harness_config_list"]);
    await button("添加 gamma").click();
    await expect(button("编辑 gamma")).toBeVisible();
    await button("添加自定义驱动").click();
    await page.getByLabel("驱动标识").fill("extra");
    await page.getByLabel("显示名称").fill("扩展");
    await page.getByLabel("程序路径").fill("bad.CmD");
    await button("保存驱动").click();
    await expect(page.getByRole("alert")).toContainText("批处理");
    await page.getByLabel("程序路径").fill("/bin/extra");
    await page.getByLabel(/启动参数/).fill('["one two","3"]');
    await button("保存驱动").click();
    await expect(button("编辑 extra")).toBeVisible();
    await button("编辑 alpha").click();
    await expect(page.getByText(/高危/)).toBeVisible();
    await page.getByLabel(/完全访问/).check();
    await page.getByLabel("启用驱动").uncheck();
    await button("保存驱动").click();
    await expect(dialog).toContainText("已停用");
    await button("移除 beta").click();
    await page.keyboard.press("Escape");
    await expect(button("移除 beta")).toBeFocused();
    await button("移除 beta").click();
    await button("确认移除").click();
    await expect(dialog).toContainText("已移除驱动");
    await button("重载环境并平滑重启").click();
    await expect(dialog).toContainText("已重载环境");
    await expect(button("编辑 alpha")).toBeVisible();
    expect(await writes()).toEqual([
      { harnessId: "gamma", enabled: true },
      { harnessId: "extra", enabled: true, source: "declarative_acp", displayName: "扩展",
        customProgram: "/bin/extra", customArgs: ["one two", "3"], defaultPermissionMode: null },
      { harnessId: "alpha", enabled: false, customProgram: null, defaultPermissionMode: "full" },
      { harnessId: "beta" }, {},
    ]);
    expect(await dialog.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true);
    for (const node of ["R", "N"]) {
      await button(node).click();
      await expect(button("智能体驱动")).toHaveCount(0);
    }
    expect((await calls()).filter(c => /^[RN]\/harness/.test(c))).toEqual([]);
    await finish();
  });
}

test("WKBN048-VER-02 驱动设置页对已集成驱动与可用目录纯空白或缺失名称均回退完整 harnessId，且不改保存载荷", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", e => errors.push(e.message));
  page.on("console", e => { if (e.type() === "error") errors.push(e.text()); });
  await page.addInitScript(() => {
    const callbacks = new Map<number, (event: unknown) => void>();
    const events = new Map<string, number>();
    const calls: string[] = [];
    const writes: unknown[] = [];
    const capabilities = { driverTrack: "standard_acp", permissionModes: [] };
    const harnesses = [
      { harnessId: "Valid-Drv:v1", displayName: "  有效驱动名  ", enabled: true, source: "builtin_plugin", capabilities },
      { harnessId: "Ws-Blank:Prod", displayName: "   ", enabled: true, source: "declarative_acp", removable: true, capabilities },
      { harnessId: "empty-drv", displayName: "", enabled: true, source: "declarative_acp", removable: true, capabilities },
      { harnessId: "NoName:Beta", enabled: true, capabilities: { driverTrack: "native" } },
    ];
    const availableCatalog = [
      { harnessId: "Cat-Valid", displayName: "  目录有效名  ", installed: true, integrated: false },
      { harnessId: "Cat-Blank:v2", displayName: "   ", installed: false, integrated: false },
      { harnessId: "Cat-Empty", displayName: "", installed: false, integrated: false },
    ];
    Object.assign(window, {
      __drvBlankCalls: calls,
      __drvBlankWrites: writes,
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(handler: (data: unknown) => void) {
          callbacks.set(callbacks.size + 1, handler);
          return callbacks.size;
        },
        async invoke(cmd: string, args: { event: string; handler: number; frame?: { type: string; requestId: string;
          command?: { action: string; payload: { harnessId: string; enabled: boolean } } } }) {
          if (cmd === "plugin:event|listen") { events.set(args.event, args.handler); return args.handler; }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") {
            return { nodeId: "L", label: "本机", grantedScope: "local_owner", connected: true, acceptedFeatures: [] };
          }
          if (cmd === "desktop_remote_nodes_list") return [];
          const f = args.frame;
          if (!f || f.type !== "command" || !f.command) return;
          const { action, payload } = f.command;
          calls.push(action);
          if (action === "harness_config_update") {
            writes.push(payload);
            const target = harnesses.find(h => h.harnessId === payload.harnessId);
            if (target) Object.assign(target, payload);
          }
          const data = action === "session_list" ? { sessions: [] }
            : action === "harness_config_list" ? { harnesses, availableCatalog }
            : payload;
          callbacks.get(events.get("auriga://server-frame")!)!({
            payload: { type: "command_result", requestId: f.requestId, outcome: { status: "ok", response: { action, data } } },
          });
        },
      },
    });
  });

  await page.goto("http://127.0.0.1:4175");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  await button("设置").click();
  await button("智能体驱动").click();

  const dialog = page.getByRole("dialog", { name: "设置", exact: true });
  const cards = dialog.locator(".ui-card");
  await expect(cards).toHaveCount(2);

  // 1) 已集成驱动卡片主标题精确断言（有效名 trim、纯空白/空串/缺失均原样回退完整 harnessId）
  const integratedTitles = cards.nth(0).locator(".drv-row .drv-title strong");
  await expect(integratedTitles).toHaveText([
    "有效驱动名",
    "Ws-Blank:Prod",
    "empty-drv",
    "NoName:Beta",
  ]);

  // 2) 可用目录卡片主标题精确断言（有效名 trim、纯空白/空串均原样回退完整 harnessId）
  const catalogTitles = cards.nth(1).locator(".drv-row .drv-title strong");
  await expect(catalogTitles).toHaveText([
    "目录有效名",
    "Cat-Blank:v2",
    "Cat-Empty",
  ]);

  // 3) 仅触发一次按需列表查询，零预热；切换空名驱动的启用状态保存时不篡改 displayName 语义
  const callsBefore = await page.evaluate(() => (window as Window & { __drvBlankCalls?: string[] }).__drvBlankCalls ?? []);
  expect(callsBefore.filter(c => /harness|probe|warm/.test(c))).toEqual(["harness_config_list"]);

  await button("编辑 empty-drv").click();
  await page.getByLabel("启用驱动").uncheck();
  await button("保存驱动").click();
  await expect(integratedTitles).toHaveText([
    "有效驱动名",
    "Ws-Blank:Prod",
    "empty-drv",
    "NoName:Beta",
  ]);
  const writes = await page.evaluate(() => (window as Window & { __drvBlankWrites?: unknown[] }).__drvBlankWrites ?? []);
  expect(writes).toEqual([
    { harnessId: "empty-drv", enabled: false, customProgram: null, defaultPermissionMode: null },
  ]);
  expect(errors).toEqual([]);
});
