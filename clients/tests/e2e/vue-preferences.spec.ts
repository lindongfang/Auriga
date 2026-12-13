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
  const { button, enter, probe } = await setup(page);
  const legacy = JSON.stringify({ L: ["/local"], R: ["/one", " ", "/one", "/2", "/3", "/4", "/5", "/6", "/7"] });
  await page.evaluate(raw => localStorage.setItem("auriga.desktop.nodeRecentWorkspaces.v1", raw), legacy);
  const open = async () => {
    await button("新建会话").click();
    await page.getByText("最近工作目录", { exact: true }).click();
    await expect(button("first")).toBeVisible();
  };
  const list = page.locator("details.recent button");
  const submit = async (path: string) => {
    await open();
    await page.getByPlaceholder("~/ 或绝对路径").fill(path);
    await button("first").click();
    await button("确认新建会话").click();
  };
  await enter("本机");
  await open();
  await expect(list).toHaveText(["/local"]);
  await button("取消").click();
  await button("返回摘要").click();
  await enter("远端");
  await open();
  await expect(list).toHaveText(["/one", "/2", "/3", "/4", "/5", "/6"]);
  const before = await probe();
  await button("/one").click();
  await expect(page.getByPlaceholder("~/ 或绝对路径")).toHaveValue("/one");
  expect(await probe()).toEqual(before);
  await button("取消").click();
  await probe("fail");
  await submit("/failed");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await probe("hold");
  await submit("/late");
  await expect.poll(async () => (await probe()).calls.filter(c => c.action === "session_create").length).toBe(2);
  await probe("replace");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await probe("finish");
  expect(await page.evaluate(() => ({ ...localStorage }))).toEqual({ "auriga.desktop.nodeRecentWorkspaces.v1": legacy });
  await page.reload();
  await enter("远端");
  await submit("/new");
  await submit("/2");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await page.reload();
  await enter("远端");
  await open();
  const expected = ["/2", "/new", "/one", "/3", "/4", "/5"];
  await expect(list).toHaveText(expected);
  expect(await page.evaluate(() => ({ ...localStorage }))).toEqual({
    "auriga.desktop.nodeRecentWorkspaces.v1": legacy, "auriga.vue.recent.v1.R": JSON.stringify(expected),
  });
});
