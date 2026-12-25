import { test, expect, type Page } from "@playwright/test";
import { setup } from "../support/settings-session";

async function trackStorage(page: Page) {
  await page.addInitScript(() => {
    const calls: string[] = [];
    let enumerations = 0;
    let deletes = 0;
    Object.defineProperty(window, "preferenceCalls", { value: calls });
    Object.defineProperty(window, "preferenceCounters", { value: { get enumerations() { return enumerations; }, get deletes() { return deletes; } } });
    const { getItem, setItem, removeItem, clear, key } = Storage.prototype;
    const origObjectKeys = Object.keys;
    Storage.prototype.getItem = function (k) { calls.push("read " + k); return getItem.call(this, k); };
    Storage.prototype.setItem = function (k, value) { calls.push("write " + k); setItem.call(this, k, value); };
    Storage.prototype.removeItem = function (k) { deletes++; removeItem.call(this, k); };
    Storage.prototype.clear = function () { deletes++; clear.call(this); };
    Storage.prototype.key = function (index) { enumerations++; return key.call(this, index); };
    Object.keys = function (target: object) {
      if (target === localStorage || target === sessionStorage) {
        enumerations++;
      }
      return origObjectKeys(target);
    };
    const origLenDesc = Object.getOwnPropertyDescriptor(Storage.prototype, "length");
    if (origLenDesc?.get) {
      Object.defineProperty(Storage.prototype, "length", {
        configurable: true,
        get() {
          enumerations++;
          return origLenDesc.get!.call(this);
        },
      });
    }
  });
  return () => page.evaluate(() => (window as Window & { preferenceCalls?: string[] }).preferenceCalls);
}

for (const width of [1280, 390]) test(`VPREF-001 仅恢复 Vue 视图与宽度，零枚举零删除旧入口，保存失败保值 ${width}`, async ({ page }) => {
  await page.setViewportSize({ width, height: width === 390 ? 600 : 800 });
  const calls = await trackStorage(page);
  const readCounters = () => page.evaluate(() => {
    const c = (window as unknown as { preferenceCounters: { enumerations: number; deletes: number } }).preferenceCounters;
    return { enumerations: c.enumerations, deletes: c.deletes };
  });
  const { button, settings, checkErrors } = await setup(page);
  const initial = ["read auriga.vue.readingWidthPx.v1", "read auriga.vue.sidebarViewMode.v1"];
  await expect(button("目录")).toHaveAttribute("aria-pressed", "true");
  expect(await calls()).toEqual(initial);
  expect(await readCounters()).toEqual({ enumerations: 0, deletes: 0 });
  const old = { "auriga.workbench.readingWidthPx": "920", "auriga.workbench.sidebarViewMode": "priority" };
  await page.evaluate(values => Object.assign(localStorage, values), old);
  await page.reload();
  await expect(button("目录")).toHaveAttribute("aria-pressed", "true");
  expect(await calls()).toEqual(initial);
  expect(await readCounters()).toEqual({ enumerations: 0, deletes: 0 });
  await button("会话").click();
  await button("归档").click();
  expect((await readCounters()).deletes).toBe(0);
  await page.reload();
  await expect(button("会话")).toHaveAttribute("aria-pressed", "true");
  expect(await calls()).toEqual(initial);
  expect(await readCounters()).toEqual({ enumerations: 0, deletes: 0 });
  await button("目录").click();
  await settings("本机");
  await button("外观").click();
  await expect(button("780 px")).toHaveAttribute("aria-pressed", "true");
  await button("920 px").click();
  expect((await readCounters()).deletes).toBe(0);
  await page.reload();
  await expect(button("目录")).toHaveAttribute("aria-pressed", "true");
  expect(await calls()).toEqual(initial);
  expect(await readCounters()).toEqual({ enumerations: 0, deletes: 0 });
  await settings("本机");
  await button("外观").click();
  await expect(button("920 px")).toHaveAttribute("aria-pressed", "true");
  await page.evaluate(() => { Storage.prototype.setItem = () => { throw Error("private-marker"); }; });
  await button("720 px").click();
  await expect(button("720 px")).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByRole("dialog")).toContainText("偏好未保存");
  await expect(page.locator("body")).not.toContainText("private-marker");
  expect(await readCounters()).toEqual({ enumerations: 0, deletes: 0 });
  checkErrors();
  expect(await page.evaluate(() => ({ ...localStorage }))).toEqual({
    ...old, "auriga.vue.readingWidthPx.v1": "920", "auriga.vue.sidebarViewMode.v1": "hierarchy",
  });
});

test("VPREF-002 目录选择、取消、失败、重连与成功回执", async ({ page }) => {
  const calls = await trackStorage(page);
  const checkAccess = async () => {
    const observed = await calls();
    expect(observed).toContain("read auriga.vue.recent.v1.L");
    expect(observed?.filter(k => !/^(read|write) auriga\.vue\.(readingWidthPx\.v1|sidebarViewMode\.v1|recent\.v1\.L)$/.test(k))).toEqual([]);
  };
  const { button, enter, probe, checkErrors } = await setup(page, true);
  const seed = {
    "auriga.desktop.nodeRecentWorkspaces.v1": JSON.stringify({ L: ["/ignored"], R: ["/old"], Q: ["/other"] }),
    "auriga.vue.recent.v1.R": '["/private"]', "auriga.vue.recent.v1.Q": '["/private2"]',
  };
  await page.evaluate(values => Object.assign(localStorage, values), seed);
  const open = async (expected?: string[]) => {
    await button("新建会话").click();
    await expect(button("first")).toBeVisible();
    if (expected) {
      await page.getByText("最近工作目录", { exact: true }).click();
      await expect(page.locator("details.recent button")).toHaveText(expected);
    } else await expect(page.locator("details.recent")).toHaveCount(0);
  };
  const pathField = page.getByPlaceholder("~/ 或绝对路径");
  const submit = async (path: string) => {
    await pathField.fill(path);
    await button("first").click();
    await button("确认新建会话").click();
    if (path !== "/late") await expect(page.getByRole("dialog")).toHaveCount(0);
  };
  await enter("本机");
  await open();
  await button("取消").click();
  await checkAccess();
  expect(await page.evaluate(() => ({ ...localStorage }))).toEqual(seed);
  await page.evaluate(() => { localStorage.setItem("auriga.vue.recent.v1.L", '["/local"]'); });
  await open(["/local"]);
  await submit("/saved");
  await enter("远端");
  await open();
  await submit("/one");
  const expected = ["/one"];
  for (const n of [2, 3, 4, 5, 6, 7, 2]) {
    await open(expected);
    await submit("/" + n);
    expected.splice(0, expected.length, ...[...new Set(["/" + n, ...expected])].slice(0, 6));
  }
  await enter("远端二");
  await open();
  await submit("/second");
  await enter("远端");
  await open(expected);
  const before = await probe();
  await button("/3").click();
  await expect(pathField).toHaveValue("/3");
  expect(await probe()).toEqual(before);
  await button("取消").click();
  await open(expected);
  await probe("fail");
  await submit("/failed");
  await open(expected);
  const count = async () => (await probe()).calls.filter(c => c.action === "session_create").length;
  const previous = await count();
  await probe("hold");
  await submit("/late");
  await expect.poll(count).toBe(previous + 1);
  await probe("replace");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await probe("finish");
  await enter("远端");
  await open();
  await button("取消").click();
  await enter("远端二");
  await open(["/second"]);
  await checkAccess();
  await page.reload();
  await enter("远端二");
  await open();
  await button("取消").click();
  await enter("本机");
  await open(["/saved", "/local"]);
  await checkAccess();
  expect(await page.evaluate(() => ({ ...localStorage }))).toEqual({
    ...seed, "auriga.vue.recent.v1.L": '["/saved","/local"]',
  });
  checkErrors();
});
