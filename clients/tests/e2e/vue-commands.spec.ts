import { expect, test, type Page } from "@playwright/test";
import { candidate } from "../support/file-session";

async function setup(page: Page) {
  const fixture = await candidate(page, true);
  const input = page.getByRole("combobox", { name: "搜索命令" });
  const command = async (text: string, key = "Control+k") => {
    await page.keyboard.press(key);
    await expect(input).toBeFocused();
    await input.fill(text);
    await expect(page.getByRole("option")).toHaveCount(1);
    await input.press("Enter");
    await expect(input).toHaveCount(0);
  };
  async function check() {
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    expect((await fixture.probe()).calls.filter(c => /prompt|cancel|stop|archive|session_create|steer/.test(c))).toEqual([]);
    expect(fixture.errors).toEqual([]);
  }
  const mode = (name: string) => page.evaluate(value => (window as typeof window & {
    archiveMode(name: string): void;
  }).archiveMode(value), name);
  return { ...fixture, command, check, input, mode };
}

for (const width of [1280, 390]) test.describe(`IVW-020 ${width}`, () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });

  test("主题新旧名检索、仅通知视图、刷新窗口、独立窗口隔离与旧主题键零触碰", async ({ page, context }) => {
    await page.addInitScript(() => {
      const legacyKeys = ["auriga.theme", "auriga.workbench.theme", "auriga.desktop.theme.v1"];
      const legacyAccess: string[] = [];
      const proto = Storage.prototype;
      const origGet = proto.getItem;
      const origSet = proto.setItem;
      const origRemove = proto.removeItem;
      const origKey = proto.key;
      const origClear = proto.clear;
      // 仅在首次启动时预置旧键（不计入监控）
      for (const k of legacyKeys) {
        if (origGet.call(localStorage, k) === null) origSet.call(localStorage, k, "legacy-obsidian");
      }
      proto.getItem = function (k: string) {
        if (legacyKeys.includes(k)) legacyAccess.push("get:" + k);
        return origGet.call(this, k);
      };
      proto.setItem = function (k: string, v: string) {
        if (legacyKeys.includes(k)) legacyAccess.push("set:" + k);
        return origSet.call(this, k, v);
      };
      proto.removeItem = function (k: string) {
        if (legacyKeys.includes(k)) legacyAccess.push("remove:" + k);
        return origRemove.call(this, k);
      };
      proto.key = function (i: number) {
        legacyAccess.push("key:" + i);
        return origKey.call(this, i);
      };
      proto.clear = function () {
        legacyAccess.push("clear");
        return origClear.call(this);
      };
      (window as unknown as Record<string, unknown>)["__ivw020Legacy"] = {
        access: legacyAccess,
        snapshot: () => Object.fromEntries(legacyKeys.map(k => [k, origGet.call(localStorage, k)])),
      };
    });
    const { input, check, button } = await setup(page);
    // 生产根默认主题为明亮白昼
    await expect(page.locator("html")).toHaveAttribute("data-theme", "daylight");
    const peer = await context.newPage();
    await setup(peer);
    try {
      for (const [id, name, old] of [
        ["obsidian", "深空黑", "黑曜石"],
        ["slate", "深海蓝灰", "岩灰"],
        ["daylight", "明亮白昼", "日光"],
      ] as const) {
        await page.keyboard.press("Control+k");
        await expect(input).toBeFocused();
        for (const query of [name, id, old]) {
          await input.fill(query);
          const option = page.getByRole("option");
          await expect(option).toHaveCount(1);
          await expect(option).toContainText("主题 · " + name);
          await expect(option).not.toContainText(old);
          await expect(option).toHaveAttribute("aria-selected", "true");
        }
        await input.press("Enter");
        await expect(input).toHaveCount(0);
        await expect(page.locator("html")).toHaveAttribute("data-theme", id);
        if (width === 1280) {
          await expect(button("切换主题 · " + id)).toHaveAttribute("data-rail-tip", "切换主题 · " + name);
        }
      }
      // 选深空黑并验证另一独立窗口仍保持默认明亮白昼
      await page.keyboard.press("Control+k");
      await input.fill("黑曜石");
      await input.press("Enter");
      await expect(page.locator("html")).toHaveAttribute("data-theme", "obsidian");
      await expect(peer.locator("html")).toHaveAttribute("data-theme", "daylight");

      // 切换节点并进入仅通知视图：保留临时主题且受限身份不获会话权限
      if (width === 390) await button("返回列表").click();
      await button("切换节点").click();
      const pop = page.locator(".node-popover");
      await pop.getByRole("region", { name: "远端", exact: true }).getByRole("button", { name: "远端", exact: true }).click();
      await expect(page.locator("html")).toHaveAttribute("data-theme", "obsidian");
      await button("设置").click();
      const dialog = page.getByRole("dialog", { name: "设置", exact: true });
      await dialog.getByRole("button", { name: "通知端", exact: true }).click();
      await expect(page.locator("html")).toHaveAttribute("data-theme", "obsidian");
      await expect(dialog.getByRole("button", { name: "通用", exact: true })).toHaveCount(0);
      await page.keyboard.press("Escape");

      // 监控旧主题键全程零读写、零删除、零枚举且原值完好
      const legacyBeforeReload = await page.evaluate(() => {
        const ref = (window as unknown as { __ivw020Legacy: { access: string[]; snapshot(): Record<string, string | null> } }).__ivw020Legacy;
        return { access: [...ref.access], snapshot: ref.snapshot() };
      });
      expect(legacyBeforeReload.access).toEqual([]);
      expect(legacyBeforeReload.snapshot).toEqual({
        "auriga.theme": "legacy-obsidian",
        "auriga.workbench.theme": "legacy-obsidian",
        "auriga.desktop.theme.v1": "legacy-obsidian",
      });

      // 刷新窗口恢复启动默认主题（不覆盖长期偏好）
      await page.reload();
      await expect(page.locator("html")).toHaveAttribute("data-theme", "daylight");
      await check();
    } finally {
      await peer.close();
    }
  });
});

for (const width of [1280, 390]) test.describe(String(width), () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });

  test("VCMD-001 顶栏、输入候选互斥与还焦", async ({ page }) => {
    const { button, input, check, command } = await setup(page);
    const editor = page.getByLabel("消息正文");
    await editor.fill("draft\n@src");
    await expect(page.locator(".choices")).toBeVisible();
    await editor.dispatchEvent("keydown", { key: "k", ctrlKey: true, isComposing: true });
    await expect(input).toHaveCount(0);
    await page.keyboard.press("Control+k");
    await expect(input).toBeFocused();
    await expect(page.locator(".choices")).toHaveCount(0);
    await input.fill("zzzzzz");
    await input.press("Enter");
    await expect(input).toBeFocused();
    await input.fill("主题");
    await input.press("ArrowDown");
    await expect(page.getByRole("option", { selected: true })).toContainText("obsidian");
    await input.press("ArrowUp");
    await expect(page.getByRole("option", { selected: true })).toContainText("daylight");
    await input.press("Escape");
    await expect(editor).toBeFocused();
    await expect(editor).toHaveValue("draft\n@src");
    if (width === 390) await button("返回列表").click();
    await button("命令中心").click();
    await expect(input).toBeFocused();
    await check();
    await input.press("Escape");
    await expect(button("命令中心")).toBeFocused();
    if (width === 390) await button("Atlas").click();
    await command("打开设置：快捷键", "Meta+k");
    await expect(page.getByRole("heading", { name: "快捷键" })).toBeVisible();
    await page.keyboard.press("Control+k");
    await expect(input).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(page.locator(".chat-resume-hint")).toBeVisible();
    await check();
  });

  test("VCMD-002 归档、分支、关闭重开和迟到", async ({ page }) => {
    const { button, command, check, input, mode, probe } = await setup(page);
    await mode("delay");
    await page.keyboard.press("Control+k");
    await expect(input).toBeFocused();
    await expect.poll(async () => (await probe()).calls.filter(c => c === "session_list").length).toBeGreaterThan(1);
    await input.press("Escape");
    await mode("fail");
    await page.keyboard.press("Control+k");
    await expect(page.getByText(/归档读取失败/)).toBeVisible();
    await expect(page.getByText(/文件清单读取失败/)).toBeVisible();
    await probe(true);
    await input.fill("Stored");
    await expect(page.getByRole("option")).toHaveCount(0);
    await input.fill("/sample");
    await expect(page.getByRole("option")).toHaveCount(2);
    await input.press("Escape");
    await mode("");
    await command("Stored");
    await expect(button("恢复会话")).toBeVisible();
    await page.keyboard.press("Control+k");
    await input.fill("Stale");
    await expect(page.getByRole("option")).toHaveCount(0);
    await input.fill("feat/sessions");
    await expect(page.getByRole("option")).toHaveCount(2);
    await input.press("Enter");
    await expect(page.locator(".chat-resume-hint")).toBeVisible();
    await check();
  });

  test("VCMD-001/002/003 受限摘要与跨节点迟到回执", async ({ page }) => {
    const { input, probe, button, mode, check } = await setup(page);
    await mode("files");
    await page.keyboard.press("Control+k");
    await expect.poll(async () => (await probe()).targets).toContain("L/workspace_files_list/a/");
    await input.press("Escape");
    await mode("");
    await button("返回列表").click();
    await button("Other").click();
    await expect(page.locator(".chat-resume-hint")).toBeVisible();
    await page.keyboard.press("Control+k");
    await input.fill("only-b.ts");
    await expect(page.getByRole("option")).toHaveCount(1);
    await probe(true);
    await input.fill("src/a.ts");
    await expect(page.getByRole("option")).toHaveCount(0);
    await input.press("Escape");
    await mode("delay");
    await page.keyboard.press("Control+k");
    await expect(page.getByText(/正在读取归档/)).toBeVisible();
    await input.press("Escape");
    await button("返回列表").click();
    await button("切换节点").click();
    const pop = page.locator(".node-popover");
    const restricted = pop.getByRole("region", { name: "通知端", exact: true });
    await expect(restricted).toContainText("无会话读取权限");
    await expect(restricted.getByRole("button", { name: "通知端", exact: true })).toHaveCount(0);
    const before = (await probe()).targets;
    await page.keyboard.press("Control+k");
    await expect(input).toHaveCount(0);
    expect((await probe()).targets).toEqual(before);
    expect(before.some(s => s.startsWith("N/"))).toBe(false);
    await mode("");
    await pop.getByRole("region", { name: "远端", exact: true }).getByRole("button", { name: "远端", exact: true }).click();
    await page.keyboard.press("Control+k");
    await input.fill("Remote archive");
    await expect(page.getByRole("option")).toHaveCount(1);
    await probe(true);
    for (const word of ["Stored", "智能体驱动", "网关服务"]) {
      await input.fill(word);
      await expect(page.getByRole("option")).toHaveCount(0);
    }
    await input.fill("remote/feat");
    await input.press("Enter");
    await expect.poll(async () => (await probe()).targets).toContain("R/session_history_page/a/");
    await check();
  });

  test("VCMD-003 源码、已删、外观、独立窗口隔离和新建", async ({ page, context }) => {
    const { command, button, input, stage, check } = await setup(page);
    const peer = await context.newPage();
    await setup(peer);
    try {
      await page.keyboard.press("Control+k");
      await expect(page.getByText(/文件清单已截断/)).toBeVisible();
      for (const word of ["binary", ".PNG", "unsafe", "/root", "C:/temp"]) {
        await input.fill(word);
        await expect(page.getByRole("option")).toHaveCount(0);
      }
      await input.fill("long-list/");
      await button("下一页").click();
      await expect(page.getByRole("option", { selected: true })).toContainText("long-list/80.ts");
      await input.press("ArrowUp");
      await expect(page.getByRole("option", { selected: true })).toContainText("long-list/79.ts");
      await input.fill("src/a.ts");
      await input.press("Enter");
      await expect(button("源码")).toHaveAttribute("aria-pressed", "true");
      await button("返回文件列表").click();
      await expect(button("源码")).toHaveCount(0);
      await command("src/a.ts");
      await expect(button("源码")).toHaveAttribute("aria-pressed", "true");
      await command("removed");
      await expect(button("Split")).toHaveAttribute("aria-pressed", "true");
      // 协作区开关与原入口行为一致
      await command("关闭协作区");
      await expect(stage).toHaveCount(0);
      await command("打开协作区");
      await expect(stage).toBeVisible();
      await command("关闭协作区");
      await expect(stage).toHaveCount(0);

      // 命令中心切换主题与密度：同步本窗设置控件，不影响另一独立窗口且不写入长期偏好
      const storageBefore = await page.evaluate(() => ({ ...localStorage }));
      await command("Slate");
      await expect(page.locator("html")).toHaveAttribute("data-theme", "slate");
      await command("极简对话");
      await command("打开设置：外观");
      await expect(button("专注")).toHaveAttribute("aria-pressed", "true");
      await expect(button("深海蓝灰")).toHaveAttribute("aria-pressed", "true");
      await page.keyboard.press("Escape");
      expect(await page.evaluate(() => ({ ...localStorage }))).toEqual(storageBefore);
      await expect(peer.locator("html")).toHaveAttribute("data-theme", "daylight");
      await peer.keyboard.press("Control+,");
      await peer.getByRole("button", { name: "外观", exact: true }).click();
      await expect(peer.getByRole("button", { name: "标准", exact: true })).toHaveAttribute("aria-pressed", "true");

      await command("新建项目会话");
      await expect(page.getByRole("dialog", { name: "新建会话" })).toBeVisible();
      await page.keyboard.press("Escape");
      await check();
    } finally {
      await peer.close();
    }
  });

  test("VCMD-001 本机管理员(local_admin)无会话读取权时命令中心拒绝且不读目录", async ({ page }) => {
    const errors: string[] = [];
    page.on("pageerror", e => errors.push(e.message));
    await page.addInitScript(() => {
      const callbacks = new Map<number, (event: unknown) => void>();
      const events = new Map<string, number>();
      const calls: string[] = [];
      Object.assign(window, {
        isTauri: true,
        adminCmdCalls: calls,
        __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
        __TAURI_INTERNALS__: {
          transformCallback(fn: (e: unknown) => void) { callbacks.set(callbacks.size + 1, fn); return callbacks.size; },
          async invoke(cmd: string, args: { event: string; handler: number; frame?: { type: string; command?: { action: string } } }) {
            if (cmd === "plugin:event|listen") { events.set(args.event, args.handler); return args.handler; }
            if (cmd === "plugin:event|unlisten" || cmd === "desktop_probe_remote_connections") return;
            if (cmd === "plugin:window|is_maximized") return false;
            if (cmd === "desktop_bootstrap_state") {
              return { nodeId: "L", label: "本机", connected: true, protocolVersion: 1, productVersion: "1",
                grantedScope: "local_admin", acceptedFeatures: [] };
            }
            if (cmd === "desktop_remote_nodes_list") return [];
            if (args.frame?.type === "command") calls.push(args.frame.command!.action);
          },
        },
      });
    });
    await page.goto("http://127.0.0.1:4175");
    await expect(page.getByRole("button", { name: "设置", exact: true })).toBeVisible();
    await expect(page.getByRole("button", { name: "命令中心", exact: true })).toHaveCount(0);
    await page.keyboard.press("Control+k");
    await page.keyboard.press("Meta+k");
    await expect(page.getByRole("combobox", { name: "搜索命令" })).toHaveCount(0);
    const adminCalls = await page.evaluate(() => (window as unknown as { adminCmdCalls: string[] }).adminCmdCalls);
    expect(adminCalls.filter(a => /session_list|workspace_files_list/.test(a))).toEqual([]);
    expect(errors).toEqual([]);
  });
});
