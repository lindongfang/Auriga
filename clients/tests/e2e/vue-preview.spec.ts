import { expect, test } from "@playwright/test";

const preview = "http://127.0.0.1:4174/vue.html?picker";

function observePreview() {
  const writes: string[] = [];
  const active = new Map<EventListenerOrEventListenerObject, EventTarget>();
  const sources = new Set<EventTarget>();
  const { addEventListener, removeEventListener } = EventTarget.prototype;
  const watched = (target: EventTarget, type: string) =>
    (target === window && (type === "keydown" || type === "resize")) || type === "reset-search";
  EventTarget.prototype.addEventListener = function (type, fn, options) {
    if (type === "reset-search") sources.add(this);
    if (fn && watched(this, type)) active.set(fn, this);
    return addEventListener.call(this, type, fn, options);
  };
  EventTarget.prototype.removeEventListener = function (type, fn, options) {
    if (fn && active.get(fn) === this && watched(this, type)) active.delete(fn);
    return removeEventListener.call(this, type, fn, options);
  };
  localStorage.setItem("preference", "keep");
  for (const key of ["clear", "removeItem", "setItem"] as const) {
    Storage.prototype[key] = () => { writes.push(key); };
  }
  Object.assign(window, {
    resetSearch: () => sources.forEach((source) => source.dispatchEvent(new Event("reset-search"))),
    __TAURI_INTERNALS__: { invoke: async () => { writes.push("invoke"); } },
    snapshot: () => ({
      listeners: active.size,
      writes,
      saved: { ...localStorage },
      session: { ...sessionStorage },
    }),
    probe: () => {
      const target = new EventTarget();
      const handler = () => {};
      target.addEventListener("reset-search", handler);
      if (!active.has(handler)) throw Error("missing listener probe");
      target.removeEventListener("reset-search", handler);
      localStorage.clear();
      sessionStorage.setItem("test", "test");
      Reflect.get(window, "__TAURI_INTERNALS__").invoke();
    },
  });
}

for (const [width, height] of [[1280, 800], [390, 600]] as const) {
  test("Vue 会话搜索与卸载 " + width, async ({ page, browserName }) => {
    await page.setViewportSize({ width, height });
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(error.name));
    page.on("console", (msg) => { if (msg.type() === "error") errors.push(msg.type()); });
    await page.route("**/*", async (route) => {
      const url = new URL(route.request().url());
      if (url.href === preview || (url.origin === new URL(preview).origin &&
          /^\/assets\/[\w.-]+\.(js|css)$/.test(url.pathname))) return route.continue();
      errors.push("network");
      await route.abort();
    });
    await page.routeWebSocket("**/*", (socket) => {
      errors.push("socket");
      void socket.close();
    });
    await page.addInitScript(observePreview);
    const snapshot = () => page.evaluate(() => Reflect.get(window, "snapshot")());
    const empty = { listeners: 0, writes: [], saved: { preference: "keep" }, session: {} };
    await page.goto(preview);
    const input = page.getByRole("textbox");
    const reopen = page.getByRole("button", { name: "搜索会话" });
    for (let round = 0; round < 3; round++) {
      await expect(input).toBeVisible();
      expect(await snapshot()).toEqual({ ...empty, listeners: 2 });
      await expect(page.locator(".picker")).toHaveCSS("background-color", "rgb(255, 255, 255)");
      await page.keyboard.press("Tab");
      await expect(input).toBeFocused();
      await expect(input).toHaveCSS("outline-style", "solid");
      await input.fill("消息");
      await expect(page.getByRole("button", { name: /流式消息/ })).toHaveCount(1);
      expect(await page.evaluate(() => ["html", "body", "main", ".picker"].every((selector) => {
        const el = document.querySelector(selector)!;
        return el.scrollHeight <= el.clientHeight && el.scrollWidth <= el.clientWidth;
      }))).toBe(true);
      // macOS WebKit 默认 Tab 跳过按钮，Option+Tab 遍历所有控件。
      const tab = browserName === "webkit" && process.platform === "darwin" ? "Alt+Tab" : "Tab";
      await page.keyboard.press(tab);
      await expect(page.getByRole("button", { name: "关闭" })).toBeFocused();
      await page.keyboard.press(tab);
      await expect(page.getByRole("button", { name: /流式消息/ })).toBeFocused();
      await page.keyboard.press("Enter");
      await expect(page.getByRole("heading")).toHaveText("检查流式消息渲染");
      await expect(input).toHaveCount(0);
      await expect(reopen).toBeFocused();
      expect(await snapshot()).toEqual(empty);
      await page.keyboard.press("Escape");
      await reopen.press("Enter");
    }
    await input.fill("临时");
    await page.getByRole("button", { name: "关闭" }).click();
    expect(await snapshot()).toEqual(empty);
    expect(errors).toEqual([]);
    await page.reload();
    await expect(input).toHaveValue("");
    expect(await snapshot()).toEqual({ ...empty, listeners: 2 });
    expect(errors).toEqual([]);
  });
}

test("VWSH-005/006 工作台销毁释放监听且无外发或持久化", async ({ page }) => {
  const url = preview.split("?")[0]!;
  const blocked: string[] = [];
  await page.addInitScript(observePreview);
  await page.route("**/*", async (route) => {
    const request = new URL(route.request().url());
    if (request.href === url || (request.origin === new URL(url).origin &&
        /^\/assets\/[\w.-]+\.(js|css|svg)$/.test(request.pathname))) return route.continue();
    blocked.push("network");
    await route.abort();
  });
  await page.routeWebSocket("**/*", (socket) => {
    blocked.push("socket");
    void socket.close();
  });
  const snapshot = () => page.evaluate(() => Reflect.get(window, "snapshot")());
  const clean = { writes: [], saved: { preference: "keep" }, session: {} };
  await page.goto(url);
  await page.getByRole("button", { name: /切换主题/ }).click();
  await page.locator("#rail-search").click();
  await page.getByRole("button", { name: /多节点断线/ }).click();
  const draft = page.getByRole("textbox", { name: "消息草稿" });
  await draft.fill("仅此窗口");
  await draft.press("Enter");
  await expect(page.getByText("仅此窗口")).toHaveCount(1);
  expect(await snapshot()).toMatchObject(clean);
  await page.reload();
  await expect(draft).toHaveValue("");
  await expect(page.getByText("仅此窗口")).toHaveCount(0);
  await page.locator("#rail-search").click();
  await expect(page.getByRole("dialog")).toBeVisible();
  await page.evaluate(() => window.dispatchEvent(new PageTransitionEvent("pagehide")));
  await page.keyboard.press("Escape");
  await expect(page.locator(".workbench")).toHaveCount(0);
  expect(await snapshot()).toEqual({ ...clean, listeners: 0 });
  expect(blocked).toEqual([]);
});

test("搜索组件响应订阅，卸载后忽略迟到事件", async ({ page }) => {
  await page.addInitScript(observePreview);
  await page.goto(preview);
  const input = page.getByRole("textbox");
  await input.fill("无此会话");
  await expect(page.getByRole("status")).toBeVisible();
  await page.evaluate(() => Reflect.get(window, "resetSearch")());
  await expect(input).toHaveValue("");
  await input.press("Escape");
  await page.evaluate(() => Reflect.get(window, "resetSearch")());
  await expect(input).toHaveCount(0);
  await expect(page.getByRole("button", { name: "搜索会话" })).toBeFocused();
});

test("独立探针确认网络、宿主和存储写入拦截", async ({ page }) => {
  const attempts: string[] = [];
  await page.route("**/probe", async (route) => {
    attempts.push("http");
    await route.abort();
  });
  await page.routeWebSocket("**/probe", (socket) => {
    attempts.push("socket");
    void socket.close();
  });
  await page.addInitScript(observePreview);
  await page.goto(preview);
  await page.evaluate(() => Reflect.get(window, "probe")());
  await page.evaluate(async () => {
    await fetch("/probe").catch(() => undefined);
    new WebSocket("ws://" + location.host + "/probe");
  });
  await expect.poll(() => attempts).toEqual(["http", "socket"]);
  expect(await page.evaluate(() => Reflect.get(window, "snapshot")().writes))
    .toEqual(["clear", "setItem", "invoke"]);
});
