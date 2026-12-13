import { expect, test, type Page } from "@playwright/test";

const url = "http://127.0.0.1:4174/vue.html";
const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const dimensions = (page: Page) => page.evaluate(() => {
  const el = document.querySelector(".workbench")!;
  return {
    sizes: [".rail", ".sidebar", ".stage", ".right-rail"].map((s) => el.querySelector(s)?.getBoundingClientRect().width ?? 0),
    overflow: [el, document.documentElement].some((node) =>
      node.scrollWidth > node.clientWidth || node.scrollHeight > node.clientHeight),
  };
});

test("VWSH-001 三主题、平台与五区临界尺寸", async ({ page }) => {
  test.setTimeout(90000);
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.name));
  page.on("console", (e) => { if (e.type() === "error") errors.push(e.type()); });
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto(url);
  await expect(page.getByText("示例数据")).toBeVisible();
  const chat = page.locator(".chat");
  for (const color of ["255, 255, 255", "19, 21, 28", "22, 31, 48"]) {
    await expect(chat).toHaveCSS("background-color", "rgb(" + color + ")");
    await page.getByRole("button", { name: /切换主题/ }).click();
  }
  const initial = await dimensions(page);
  expect(initial.sizes).toEqual([48, 264, 340, 40]);
  for (const platform of ["windows", "macos", "linux"]) {
    await page.goto(url + "?theme=slate&platform=" + platform);
    await expect(chat).toHaveCSS("background-color", "rgb(22, 31, 48)");
    const safe = await page.evaluate(() => {
      const css = getComputedStyle(document.documentElement);
      return ["top","right","bottom","left"].map((edge) => parseFloat(css.getPropertyValue("--safe-" + edge)));
    });
    expect(safe).toEqual(platform === "windows" ? [0,138,0,0] : platform === "macos" ? [28,0,0,72] : [0,0,0,0]);
    await button(page, "切换会话栏").click({ trial: true });
    await button(page, "关闭协作区").click({ trial: true });
    if (platform === "windows") {
      await button(page, "关闭协作区").click();
      const toggle = (await button(page, "切换协作区").boundingBox())!;
      expect(toggle.x + toggle.width).toBeLessThanOrEqual(1440 - 138);
      await button(page, "切换协作区").click();
    }
  }
  for (const width of [1141,1140,1139,810,809,808,769,768,767,641,640,639,390]) {
    await page.setViewportSize({ width, height: 600 });
    await expect.poll(async () => {
      const { sizes, overflow } = await dimensions(page);
      return [sizes[0], Boolean(sizes[1]), Boolean(sizes[2]), sizes[3], overflow];
    }).toEqual([width < 768 ? 42 : 48, width >= 809, width >= 1140,
      width < 640 ? 0 : width < 768 ? 36 : 40, false]);
  }
  expect(errors).toEqual([]);
});

test("VWSH-002 指针、键盘与宽度恢复", async ({ page }) => {
  test.setTimeout(60000);
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto(url);
  for (const [index, min, max] of [[0,240,360],[1,260,574]] as const) {
    const bar = page.getByRole("separator").nth(index);
    const drag = async (dx: number) => {
      const box = (await bar.boundingBox())!;
      await page.mouse.move(box.x + 0.5, 300);
      await page.mouse.down();
      await page.mouse.move(box.x + 0.5 + (index ? -dx : dx), 300);
      await page.mouse.up();
    };
    await drag(-180);
    await expect(bar).toHaveAttribute("aria-valuenow", String(min));
    await drag(480);
    await expect(bar).toHaveAttribute("aria-valuenow", String(max));
    await drag(index ? -164 : -64);
    const before = Number(await bar.getAttribute("aria-valuenow"));
    await bar.press("ArrowRight");
    await expect(bar).toHaveAttribute("aria-valuenow", String(before + (index ? -8 : 8)));
    await bar.press("ArrowLeft");
    const x = (await bar.boundingBox())!.x;
    await page.mouse.move(x, 200);
    await page.mouse.down();
    await bar.dispatchEvent("pointercancel");
    await page.mouse.move(x + 30, 200);
    await page.mouse.up();
    await expect(bar).toHaveAttribute("aria-valuenow", String(before));
  }
  const initial = await dimensions(page);
  for (const width of [1140,809,390,1440]) {
    await page.setViewportSize({ width, height: 800 });
    await expect(page.getByRole("separator")).toHaveCount(width >= 1140 ? 2 : width >= 809 ? 1 : 0);
  }
  await expect.poll(() => dimensions(page)).toEqual(initial);
});

test("VWSH-003 互斥抽屉、组合输入和逐层还焦", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 600 });
  await page.goto(url);
  const left = button(page, "切换会话栏");
  await button(page, "切换协作区").click();
  await expect(page.locator(".stage")).toBeVisible();
  await left.click();
  await expect(page.locator(".stage")).toHaveCount(0);
  const search = page.locator("#session-search");
  await search.click();
  const input = page.getByRole("textbox", { name: "搜索会话" });
  await input.fill("Auriga");
  await input.dispatchEvent("keydown", { key: "Escape", isComposing: true });
  await expect(input).toHaveValue("Auriga");
  await input.press("Escape");
  await expect(input).toHaveValue("");
  await input.press("Escape");
  await expect(search).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(left).toBeFocused();
  await expect(search).toHaveCount(0);
  await page.setViewportSize({ width: 1300, height: 800 });
  await search.click();
  await page.setViewportSize({ width: 390, height: 600 });
  await expect(search).toHaveCount(0);
  await input.press("Escape");
  await expect(left).toBeFocused();
});

test("VWSH-003 还焦实际触发者，遮罩下控件不参与 Tab", async ({ page }) => {
  await page.setViewportSize({ width: 980, height: 750 });
  await page.goto(url);
  for (const trigger of [button(page, "文件"), page.locator("#activity-tasks")]) {
    await trigger.click();
    await expect(page.locator("#stage-close")).toBeFocused();
    await expect(page.locator(".sidebar")).toHaveAttribute("inert", "");
    await expect(page.locator(".divider")).toHaveAttribute("inert", "");
    for (let i = 0; i < 10; i++) {
      await page.keyboard.press("Tab");
      expect(await page.evaluate(() => Boolean(document.activeElement?.closest(".sidebar,.divider,.chat")))).toBe(false);
    }
    await page.keyboard.press("Escape");
    await expect(trigger).toBeFocused();
  }
  for (const trigger of [page.locator("#message-draft"), page.locator(".session-row").first()]) {
    await trigger.press("Control+k");
    await page.getByRole("textbox", { name: "搜索会话" }).press("Escape");
    await expect(trigger).toBeFocused();
  }
});

test("VWSH-004 跨节点草稿、切页和本地发送", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto(url);
  const draft = page.getByRole("textbox", { name: "消息草稿" });
  const pick = (title: string) => page.locator(".session-row").filter({ hasText: title }).click();
  const text = "<em>本地草稿</em>";
  await draft.fill("第一条");
  await pick("多节点");
  await draft.fill(text);
  await pick("ERC");
  await draft.fill("另一节点");
  for (const [name, content] of [["任务","工作台迁移"],["子代理","协作成员"],["文件","Cargo.toml"]] as const) {
    await button(page, name).click();
    await expect(page.locator(".stage")).toContainText(content);
  }
  await page.getByRole("button", { name: /切换主题/ }).click();
  await expect(draft).toHaveValue("另一节点");
  await pick("多节点");
  await expect(draft).toHaveValue(text);
  await draft.press("Enter");
  await expect(draft).toHaveValue("");
  await expect(page.getByText(text, { exact: true })).toHaveCount(1);
  await pick("五栏");
  await expect(draft).toHaveValue("第一条");
  await expect(page.getByText(text, { exact: true })).toHaveCount(0);
});
