import { test, expect, type Page } from "@playwright/test";
import { setup } from "../support/settings-session";

async function trackStorage(page: Page) {
  await page.addInitScript(() => {
    const calls: string[] = [];
    Object.defineProperty(window, "preferenceCalls", { value: calls });
    const { getItem, setItem, removeItem, clear } = Storage.prototype;
    Storage.prototype.getItem = function (key) { calls.push("read " + key); return getItem.call(this, key); };
    Storage.prototype.setItem = function (key, value) { calls.push("write " + key); setItem.call(this, key, value); };
    Storage.prototype.removeItem = function (key) { calls.push("remove " + key); removeItem.call(this, key); };
    Storage.prototype.clear = function () { calls.push("clear"); clear.call(this); };
  });
  return () => page.evaluate(() => (window as Window & { preferenceCalls?: string[] }).preferenceCalls);
}

test("VPREF-001 仅恢复 Vue 视图与宽度，忽略旧入口，保存失败保留当前选择", async ({ page }) => {
  const calls = await trackStorage(page);
  const { button, settings, checkErrors } = await setup(page);
  const initial = ["read auriga.vue.readingWidthPx.v1", "read auriga.vue.sidebarViewMode.v1"];
  await expect(button("目录")).toHaveAttribute("aria-pressed", "true");
  expect(await calls()).toEqual(initial);
  const old = { "auriga.workbench.readingWidthPx": "920", "auriga.workbench.sidebarViewMode": "priority" };
  await page.evaluate(values => Object.assign(localStorage, values), old);
  await page.reload();
  await expect(button("目录")).toHaveAttribute("aria-pressed", "true");
  expect(await calls()).toEqual(initial);
  await button("会话").click();
  await button("归档").click();
  await page.reload();
  await expect(button("会话")).toHaveAttribute("aria-pressed", "true");
  expect(await calls()).toEqual(initial);
  await button("目录").click();
  await settings("本机");
  await button("外观").click();
  await expect(button("780 px")).toHaveAttribute("aria-pressed", "true");
  await button("920 px").click();
  await page.reload();
  await expect(button("目录")).toHaveAttribute("aria-pressed", "true");
  expect(await calls()).toEqual(initial);
  await settings("本机");
  await button("外观").click();
  await expect(button("920 px")).toHaveAttribute("aria-pressed", "true");
  await page.evaluate(() => { Storage.prototype.setItem = () => { throw Error("private-marker"); }; });
  await button("720 px").click();
  await expect(button("720 px")).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByRole("dialog")).toContainText("偏好未保存");
  await expect(page.locator("body")).not.toContainText("private-marker");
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
