import { expect, test, type Page } from "@playwright/test";
import type { PreviewCounts } from "../../apps/desktop/preview/bridge";

const origin = "http://127.0.0.1:4176";
const devOrigin = "http://127.0.0.1:4177";
type PreviewWindow = typeof window & {
  __AURIGA_PREVIEW__(): PreviewCounts;
  previewSentinel(): { hostReads: number; hostWrites: number; shortcuts: number };
};

async function guard(page: Page, base = origin) {
  const errors: string[] = [];
  page.on("pageerror", () => errors.push("pageerror"));
  page.on("console", message => { if (message.type() === "error") errors.push("console"); });
  page.on("websocket", socket => {
    const url = new URL(socket.url());
    // 仅开发服务器会为热更新连接本机根路径。
    if (base === devOrigin && url.origin === devOrigin.replace("http:", "ws:") && url.pathname === "/") return;
    errors.push("websocket");
  });
  await page.route("**/*", route => {
    const request = route.request();
    if (new URL(request.url()).origin === base && request.method() === "GET") return route.continue();
    errors.push(request.resourceType());
    return route.abort();
  });
  await page.addInitScript(() => {
    let hostReads = 0;
    let hostWrites = 0;
    for (const key of ["__TAURI_INTERNALS__", "__TAURI_EVENT_PLUGIN_INTERNALS__", "__TAURI__", "isTauri"]) {
      Object.defineProperty(window, key, {
        get() {
          hostReads++;
          throw new Error("独立预览访问了真实桌面桥");
        },
        set() {
          hostWrites++;
          throw new Error("独立预览覆盖了真实桌面桥");
        },
      });
    }
    const shortcuts = new Set<EventListenerOrEventListenerObject>();
    const target: EventTarget = window;
    const add = target.addEventListener.bind(target);
    const remove = target.removeEventListener.bind(target);
    target.addEventListener = (name, fn, options) => {
      if (name === "keydown" && fn) shortcuts.add(fn);
      add(name, fn, options);
    };
    target.removeEventListener = (name, fn, options) => {
      if (name === "keydown" && fn) shortcuts.delete(fn);
      remove(name, fn, options);
    };
    Object.assign(window, { previewSentinel: () => ({ hostReads, hostWrites, shortcuts: shortcuts.size }) });
  });
  return errors;
}

function counts(page: Page) {
  return page.evaluate(() => {
    const view = window as PreviewWindow;
    return { ...view.__AURIGA_PREVIEW__(), ...view.previewSentinel() };
  });
}

test("IVS-002 开发预览加载和卸载均不读写原生桥", async ({ page }) => {
  const errors = await guard(page, devOrigin);
  await page.goto(devOrigin + "/?smoke=1");
  const sentinel = () => page.evaluate(() => (window as PreviewWindow).previewSentinel());
  await expect(sentinel()).resolves.toMatchObject({ hostReads: 0, hostWrites: 0 });
  const session = page.getByRole("button", { name: "只读预览 · 项目概览", exact: true });
  await expect(session).toBeVisible({ timeout: 15_000 });
  await session.click();
  await expect(page.locator(".reader")).toContainText("浏览会话记录和文件变更");
  await expect(page.getByRole("group", { name: "窗口控制" })).toHaveCount(0);
  expect(await counts(page)).toMatchObject({ bootstraps: 1, blockedNative: 0, hostReads: 0, hostWrites: 0 });
  await page.evaluate(() => window.dispatchEvent(new PageTransitionEvent("pagehide")));
  await expect.poll(() => counts(page)).toMatchObject({
    listeners: 0, subscriptions: 0, shortcuts: 0, blockedNative: 0, hostReads: 0, hostWrites: 0,
  });
  expect(errors).toEqual([]);
  await expect(page.evaluate(() => Reflect.set(window, "__TAURI_INTERNALS__", undefined)))
    .rejects.toThrow("覆盖了真实桌面桥");
  expect((await sentinel()).hostWrites).toBe(1);
});

for (const width of [1280, 390]) {
  test("IVS-002 独立预览只读浏览、快捷键与重复装卸 " + width, async ({ page }) => {
    await page.setViewportSize({ width, height: width === 390 ? 600 : 800 });
    const errors = await guard(page);
    const button = (name: string) => page.getByRole("button", { name, exact: true });
    const hide = (persisted: boolean) => page.evaluate(value => {
      window.dispatchEvent(new PageTransitionEvent("pagehide", { persisted: value }));
    }, persisted);
    let shortcuts: number | undefined;

    for (const path of ["/", "/?smoke=1", "/vue.html?picker"]) {
      await page.goto(origin + path);
      await expect(page).toHaveTitle("Auriga · 只读预览");
      const session = button("只读预览 · 项目概览");
      await expect(session).toBeVisible();
      await expect(page.getByRole("group", { name: "窗口控制" })).toHaveCount(0);
      const initial = await counts(page);
      expect(initial).toMatchObject({ bootstraps: 1, listeners: 5, subscriptions: 2, reads: 1,
        rejected: 0, blockedNative: 0, hostReads: 0, hostWrites: 0 });
      shortcuts ??= initial.shortcuts;
      expect(shortcuts).toBeGreaterThan(0);
      expect(initial.shortcuts).toBe(shortcuts);
      await session.click();
      await expect(page.locator(".reader")).toContainText("浏览会话记录和文件变更");
      await button("工作区详情").click();
      await button("跟随").click();
      await page.keyboard.press("Escape");
      await expect.poll(async () => (await counts(page)).subscriptions).toBe(3);

      const editor = page.getByLabel("消息正文");
      await editor.fill("只保留为草稿");
      await editor.press("Enter");
      await expect(page.locator(".dock-status")).toContainText("拒绝");
      await expect(editor).toHaveValue("只保留为草稿");

      await page.keyboard.press("Control+k");
      const search = page.getByRole("combobox", { name: "搜索命令" });
      await expect(search).toBeFocused();
      await search.fill("src/overview.ts");
      await expect(page.getByRole("option", { selected: true })).toContainText("src/overview.ts");
      await search.press("Enter");
      await expect(page.locator(".stage .code")).toContainText("浏览会话记录和文件变更");

      const open = await counts(page);
      expect(open).toMatchObject({ bootstraps: 1, rejected: 1, blockedNative: 0, hostReads: 0, hostWrites: 0, subscriptions: 3 });
      await hide(true);
      expect(await counts(page)).toEqual(open);
      await hide(false);
      await hide(false);
      await expect(page.locator("#workbench")).toBeEmpty();
      await page.keyboard.press("Control+k");
      await expect(search).toHaveCount(0);
      await expect.poll(() => counts(page)).toEqual({ ...open, listeners: 0, subscriptions: 0, shortcuts: 0 });
      expect(errors).toEqual([]);
    }

    // 反向核对哨兵在应用启动前已安装，且对读取本身就会计数和拒绝。
    await expect(page.evaluate(() => Reflect.get(window, "__TAURI_INTERNALS__"))).rejects.toThrow("真实桌面桥");
    expect((await counts(page)).hostReads).toBe(1);
  });
}
