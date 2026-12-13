import { test, expect } from "@playwright/test";
import { setup } from "../support/settings-session";

test("VPREF-001 旧视图与宽度恢复，保存失败保留当前选择", async ({ page }) => {
  const { button, enter, settings, checkErrors } = await setup(page);
  await page.evaluate(() => {
    localStorage.setItem("auriga.workbench.readingWidthPx", "920");
    localStorage.setItem("auriga.workbench.sidebarViewMode", "priority");
  });
  await page.reload();
  await enter("本机");
  await expect(button("状态优先级")).toHaveAttribute("aria-pressed", "true");
  await button("层级树").click();
  await button("已归档").click();
  await page.reload();
  await enter("本机");
  await expect(button("层级树")).toHaveAttribute("aria-pressed", "true");
  await button("返回摘要").click();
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
    "auriga.workbench.readingWidthPx": "920", "auriga.workbench.sidebarViewMode": "priority",
    "auriga.vue.sidebarViewMode.v1": "hierarchy",
  });
});

test("VPREF-002 目录选择、取消、失败、重连与成功回执", async ({ page }) => {
  const { button, enter, probe, checkErrors } = await setup(page, true);
  const seed = {
    "auriga.desktop.nodeRecentWorkspaces.v1": JSON.stringify({ L: ["/local"], R: ["/old"], Q: ["/other"] }),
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
  await open(["/local"]);
  await button("取消").click();
  expect(await page.evaluate(() => ({ ...localStorage }))).toEqual(seed);
  await open(["/local"]);
  await submit("/saved");
  await button("返回摘要").click();
  await enter("远端");
  await open();
  await submit("/one");
  const expected = ["/one"];
  for (const n of [2, 3, 4, 5, 6, 7, 2]) {
    await open(expected);
    await submit("/" + n);
    expected.splice(0, expected.length, ...[...new Set(["/" + n, ...expected])].slice(0, 6));
  }
  await button("返回摘要").click();
  await enter("远端二");
  await open();
  await submit("/second");
  await button("返回摘要").click();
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
  await button("返回摘要").click();
  await enter("远端二");
  await open(["/second"]);
  await page.reload();
  await enter("远端二");
  await open();
  await button("取消").click();
  await button("返回摘要").click();
  await enter("本机");
  await open(["/saved", "/local"]);
  expect(await page.evaluate(() => ({ ...localStorage }))).toEqual({
    ...seed, "auriga.vue.recent.v1.L": '["/saved","/local"]',
  });
  checkErrors();
});
