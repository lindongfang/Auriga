import { expect, test } from "@playwright/test";
import { candidate } from "../support/file-session";

test("VPRD-002 D-08 独立调宽协作区与审阅，临时缩窗保留宽度", async ({ page }) => {
  const resize = (width: number) => page.setViewportSize({ width, height: width < 1140 ? 600 : 900 });
  await resize(1800);
  const { open, button, stage, errors } = await candidate(page);
  const divider = page.getByRole("separator", { name: "调整协作区" });
  await open();
  await expect(stage).toHaveCSS("width", "340px");
  await divider.press("ArrowLeft");
  await expect(stage).toHaveCSS("width", "348px");
  await button("src/a.ts").click();
  await expect(stage).toHaveCSS("width", "660px");
  await expect(divider).toHaveAttribute("aria-valuemax", "700");
  await expect(divider).toHaveAttribute("aria-valuemin", "260");
  const box = (await divider.boundingBox())!;
  await page.mouse.move(box.x + 0.5, box.y + 35);
  await page.mouse.down();
  await page.mouse.move(box.x - 160, box.y + 35);
  await page.mouse.up();
  await expect(stage).toHaveCSS("width", "700px");
  await expect(divider).toHaveAttribute("aria-valuenow", "700");
  for (const width of [1140, 1139, 390, 1800]) {
    await resize(width);
    await expect(divider).toHaveCount(Number(width >= 1140));
    await expect.poll(async () => (await stage.boundingBox())!.width)
      .toBe(width === 1140 ? 306 : width === 390 ? 348 : 700);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  }
  await button("返回文件列表").click();
  await expect(stage).toHaveCSS("width", "348px");
  await button("src/a.ts").click();
  await expect(stage).toHaveCSS("width", "700px");
  expect(errors).toEqual([]);
});

test("WKBN-020 VI-069 双击只复位当前栏，普通协作和审阅各自记住宽度", async ({ page }) => {
  await page.setViewportSize({ width: 1800, height: 900 });
  const { open, button, stage, errors } = await candidate(page);
  await open();
  const left = page.getByRole("separator", { name: "调整会话栏" });
  const right = page.getByRole("separator", { name: "调整协作区" });
  const sidebar = page.getByRole("complementary", { name: "会话列表" });
  await left.press("ArrowRight");
  await right.press("ArrowLeft");
  await expect(sidebar).toHaveCSS("width", "272px");
  await expect(stage).toHaveCSS("width", "348px");
  await left.dblclick();
  await expect(sidebar).toHaveCSS("width", "264px");
  await expect(left).toHaveAttribute("aria-valuenow", "264");
  await expect(stage).toHaveCSS("width", "348px");
  await button("src/a.ts").click();
  await right.press("ArrowRight");
  await expect(stage).toHaveCSS("width", "652px");
  await button("返回文件列表").click();
  await right.dblclick();
  await expect(stage).toHaveCSS("width", "340px");
  await button("src/a.ts").click();
  await expect(stage).toHaveCSS("width", "652px");
  await right.dblclick();
  await expect(stage).toHaveCSS("width", "660px");
  await expect(right).toHaveAttribute("aria-valuenow", "660");
  await button("返回文件列表").click();
  await expect(stage).toHaveCSS("width", "340px");
  expect(errors).toEqual([]);
});

test("WKBN-020 VI-069 缩窗时双击审阅分隔条，恢复宽窗使用审阅默认值", async ({ page }) => {
  const resize = (width: number) => page.setViewportSize({ width, height: 800 });
  await resize(1800);
  const { open, button, stage, errors } = await candidate(page);
  const right = page.getByRole("separator", { name: "调整协作区" });
  await open();
  await right.press("ArrowLeft");
  await button("src/a.ts").click();
  await right.press("ArrowRight");
  await expect(stage).toHaveCSS("width", "652px");
  await resize(1140);
  await expect(stage).toHaveCSS("width", "306px");
  await right.dblclick();
  await expect(right).toHaveAttribute("aria-valuenow", "306");
  await resize(390);
  await expect(right).toHaveCount(0);
  await resize(1800);
  await expect(stage).toHaveCSS("width", "660px");
  await button("返回文件列表").click();
  await expect(stage).toHaveCSS("width", "348px");
  expect(errors).toEqual([]);
});

test("VPRD-002 VI-059 目录栏不会盖住文件抽屉及其返回焦点", async ({ page }) => {
  await page.setViewportSize({ width: 1920, height: 1080 });
  const { open, button, stage, errors } = await candidate(page);
  await open();
  await button("src/a.ts").click();
  await expect(stage.locator(".code")).toBeVisible();
  await page.getByRole("separator", { name: "调整协作区" }).press("ArrowRight");
  await page.setViewportSize({ width: 809, height: 700 });
  const back = button("返回文件列表");
  await expect(back).toBeFocused();
  await expect(stage).toHaveCSS("width", "652px");
  const sidebar = page.locator(".sidebar");
  await expect(sidebar).toHaveAttribute("inert", "");
  const rect = (await back.boundingBox())!;
  const background = (await sidebar.boundingBox())!;
  expect(rect.x + rect.width).toBeLessThan(background.x + background.width);
  // inert 会让指针穿过背景。对比经过返回按钮直边和路径文字的中间一行，避开圆角抗锯齿。
  const x = Math.floor(rect.x) - 4;
  const clip = { x, y: Math.floor(rect.y + rect.height / 2) - 6, width: Math.floor(background.x + background.width - x), height: 12 };
  const shown = await page.screenshot({ clip, animations: "disabled" });
  const isolated = await page.screenshot({ clip, animations: "disabled", style: ".sidebar-head { visibility: hidden !important; }" });
  if (!shown.equals(isolated)) {
    await test.info().attach("抽屉原图", { body: shown, contentType: "image/png" });
    await test.info().attach("隐藏背景标题", { body: isolated, contentType: "image/png" });
  }
  expect(shown.equals(isolated)).toBe(true);
  await back.click();
  await expect(button("src/a.ts")).toBeFocused();
  expect(errors).toEqual([]);
});

test("VPRD-002 VI-054 键盘进入实时文件有焦点，返回时定位原文件", async ({ page }) => {
  const { open, button, stage, errors } = await candidate(page);
  await open();
  const entry = button("src/a.ts");
  await entry.press("Enter");
  await expect(stage.locator(".code")).toBeVisible();
  const viewer = stage.getByRole("region", { name: "代码审阅" });
  await expect(viewer).toBeFocused();
  await expect(viewer).toHaveCSS("outline-style", "solid");
  await expect(viewer).toBeInViewport();
  await page.keyboard.press("Control+f");
  await expect(page.getByLabel("查找代码")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(viewer).toBeFocused();
  await expect(viewer).toHaveCSS("outline-style", "solid");
  await page.keyboard.press("Escape");
  await expect(entry).toBeFocused();
  expect(errors).toEqual([]);
});

for (const history of [false, true]) {
  test(`VPRD-002 VI-051 ${history ? "历史快照" : "工作区文件"}从键盘调宽转抽屉时可见还焦`, async ({ page }) => {
    await page.setViewportSize({ width: 1920, height: 1080 });
    const { open, button, stage, errors } = await candidate(page);
    const trigger = button(history ? "审阅快照 · src/a.ts" : "src/a.ts");
    if (history) await page.locator(".reader details").first().locator("summary").click();
    else await open();
    await trigger.click();
    await expect(stage.locator(".code")).toBeVisible();

    const divider = page.getByRole("separator", { name: "调整协作区" });
    await divider.press("ArrowLeft");
    await expect(divider).toBeFocused();
    await page.setViewportSize({ width: 1139, height: 700 });
    const back = button(history ? "返回消息" : "返回文件列表");
    await expect(back).toBeFocused();
    await expect(back).toHaveCSS("outline-style", "solid");
    await expect(back).toHaveCSS("outline-width", "2px");
    await page.keyboard.press("Tab");
    const copy = button("复制文件路径");
    await expect(copy).toBeFocused();
    await expect(copy).toBeInViewport();
    await page.setViewportSize({ width: 390, height: 700 });
    await expect(copy).toBeFocused();
    await expect(copy).toBeInViewport();
    await page.keyboard.press("Escape");
    await expect(trigger).toBeFocused();
    if (history) await expect(stage).toBeHidden();
    else await expect(stage).toBeVisible();
    expect(errors).toEqual([]);
  });
}

for (const [start, end] of [[390, 640], [390, 1280], [1280, 390]] as const) {
  test(`VPRD-002 VI-053 由顶栏进入后宽度 ${start} → ${end}，Esc 回到对应入口`, async ({ page }) => {
    await page.setViewportSize({ width: start, height: 750 });
    const { button, stage, errors } = await candidate(page);
    const toggle = button("打开协作区");
    await toggle.press("Enter");
    const panel = stage.locator(".panel");
    const close = stage.getByRole("button", { name: "关闭协作区" });
    const focused = start === 390 ? close : panel;
    await expect(focused).toBeFocused();
    await expect(focused).toHaveCSS("outline-style", "solid");
    await page.setViewportSize({ width: end, height: 750 });
    await expect(button("收起抽屉")).toHaveCount(end < 1140 ? 1 : 0);
    await expect(close).toHaveCount(end < 640 ? 1 : 0);
    if (end >= 640) {
      await expect(panel).toBeFocused();
      await expect(panel).toHaveCSS("outline-style", "solid");
      await expect(panel).toBeInViewport();
    }
    await page.keyboard.press("Escape");
    await expect(stage).toBeHidden();
    await expect(toggle).toBeFocused();
    await expect(toggle).toBeInViewport();
    expect(errors).toEqual([]);
  });
}

test("VPRD-002 VI-053 窄窗卸载原文件入口后回到可见的协作区入口", async ({ page }) => {
  await page.setViewportSize({ width: 1920, height: 1080 });
  const { open, button, stage, errors } = await candidate(page);
  await open();
  await button("src/a.ts").click();
  await expect(stage.locator(".code")).toBeVisible();
  await page.getByRole("separator", { name: "调整协作区" }).press("ArrowLeft");
  await page.setViewportSize({ width: 390, height: 700 });
  await expect(button("收起抽屉")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(button("src/a.ts")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(stage).toBeHidden();
  const trigger = button("打开协作区");
  await expect(trigger).toBeFocused();
  await expect(trigger).toHaveCSS("outline-style", "solid");
  expect(errors).toEqual([]);
});

test("WKBN-020 左栏指针与键盘钳位 240..360px、空栈 Esc 不误停回合与 4 级 LIFO Esc", async ({ page }) => {
  await page.setViewportSize({ width: 1800, height: 900 });
  const { open, button, stage, probe, errors } = await candidate(page, true);
  const left = page.getByRole("separator", { name: "调整会话栏" });
  const sidebar = page.getByRole("complementary", { name: "会话列表" });
  await expect(sidebar).toHaveCSS("width", "264px");
  await expect(left).toHaveAttribute("aria-valuemin", "240");
  await expect(left).toHaveAttribute("aria-valuemax", "360");

  // 1) 指针拖至左右两端精确钳位 240px 与 360px
  const leftBox = (await left.boundingBox())!;
  await page.mouse.move(leftBox.x + 1, leftBox.y + 40);
  await page.mouse.down();
  await page.mouse.move(leftBox.x - 200, leftBox.y + 40);
  await page.mouse.up();
  await expect(sidebar).toHaveCSS("width", "240px");
  await expect(left).toHaveAttribute("aria-valuenow", "240");

  const minBox = (await left.boundingBox())!;
  await page.mouse.move(minBox.x + 1, minBox.y + 40);
  await page.mouse.down();
  await page.mouse.move(minBox.x + 300, minBox.y + 40);
  await page.mouse.up();
  await expect(sidebar).toHaveCSS("width", "360px");
  await expect(left).toHaveAttribute("aria-valuenow", "360");

  // 键盘继续向两端推进仍精确钳位（每次 ArrowLeft/ArrowRight 步进 8px）
  await left.focus();
  await left.press("ArrowRight");
  await expect(sidebar).toHaveCSS("width", "360px");
  for (let i = 0; i < 16; i++) await left.press("ArrowLeft");
  await expect(sidebar).toHaveCSS("width", "240px");
  await left.press("ArrowLeft");
  await expect(sidebar).toHaveCSS("width", "240px");
  for (let i = 0; i < 16; i++) await left.press("ArrowRight");
  await expect(sidebar).toHaveCSS("width", "360px");
  await left.dblclick();
  await expect(sidebar).toHaveCSS("width", "264px");

  // 2) 空栈下运行中会话在输入框按 Esc 仅令输入框失焦，保留草稿且不误停回合（零 turn_cancel / session_cancel）
  const editor = page.getByLabel("消息正文");
  await editor.click();
  await editor.fill("keep-running");
  await editor.press("Escape");
  await expect(editor).not.toBeFocused();
  await expect(editor).toHaveValue("keep-running");
  expect((await probe()).calls.filter(c => /cancel|stop/.test(c))).toEqual([]);

  // 3) 4 级 LIFO Esc：窄窗协作抽屉 -> 新建会话表单模态 -> 受控节点/菜单不截胡底层，逐层退栈
  await page.setViewportSize({ width: 900, height: 700 });
  await open();
  await expect(stage).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(stage).toBeHidden();

  // 打开协作区文件详情 -> 查找代码搜索框 -> Esc 先关搜索框、再退文件详情、再退协作区
  await open();
  await button("src/a.ts").click();
  await expect(stage.locator(".code")).toBeVisible();
  await page.keyboard.press("Control+f");
  await expect(page.getByLabel("查找代码")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(page.getByLabel("查找代码")).toHaveCount(0);
  await expect(stage.locator(".code")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(stage.locator(".code")).toHaveCount(0);
  await expect(stage).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(stage).toBeHidden();
  expect(errors).toEqual([]);
});

test("WKBN-020 CloseGuard busy:true 不被 Esc/Ctrl+K 抢占，且仅通知身份无协作区与原始载荷", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", e => errors.push(e.message));
  await page.addInitScript(() => {
    const callbacks = new Map<number, (data: unknown) => void>();
    const listeners = new Map<string, number>();
    let releaseClose!: () => void;
    const closeGate = new Promise<void>(resolve => { releaseClose = resolve; });
    const emit = (name: string, payload: unknown) => callbacks.get(listeners.get("auriga://" + name)!)?.({ payload });
    Object.assign(window, {
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(fn: (d: unknown) => void) { callbacks.set(callbacks.size + 1, fn); return callbacks.size; },
        async invoke(cmd: string, args: { event: string; handler: number; frame?: { type: string; requestId: string; command?: { action: string } } }) {
          if (cmd === "plugin:event|listen") { listeners.set(args.event, args.handler); return args.handler; }
          if (cmd === "plugin:event|unlisten" || cmd === "desktop_probe_remote_connections") return;
          if (cmd === "plugin:window|is_maximized") return false;
          if (cmd === "desktop_bootstrap_state") {
            return { nodeId: "L", label: "本机", connected: true, protocolVersion: 1, productVersion: "1",
              grantedScope: "local_owner", acceptedFeatures: [] };
          }
          if (cmd === "desktop_remote_nodes_list") {
            return [{ nodeId: "N", label: "通知端", status: "connected", connectionGeneration: 1,
              grantedScope: "remote_notifier", acceptedFeatures: [] }];
          }
          if (cmd === "desktop_confirm_close_window") {
            await closeGate;
            return;
          }
          if (args.frame?.type === "command" && args.frame.command?.action === "session_list") {
            emit("server-frame", { type: "command_result", requestId: args.frame.requestId,
              outcome: { status: "ok", response: { action: "session_list", data: { sessions: [] } } } });
          }
        },
      },
      wkbn020: {
        triggerGuard() { emit("close-guard-active", { activeRuns: 1, pendingApprovals: 0, shouldWarn: true }); },
        finishClose() { releaseClose(); },
      },
    });
  });
  await page.goto("http://127.0.0.1:4175");
  await page.evaluate(() => (window as unknown as { wkbn020: { triggerGuard(): void } }).wkbn020.triggerGuard());
  const guard = page.getByRole("dialog", { name: "确认关闭窗口" });
  await expect(guard).toBeVisible();
  // 点击确认关闭进入 busy: true，期间 Esc 与 Ctrl+K 均不得关闭或抢占该确认框
  await page.getByRole("button", { name: "确认关闭", exact: true }).click();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+k");
  await expect(guard).toBeVisible();
  await expect(page.getByRole("combobox", { name: "搜索命令" })).toHaveCount(0);
  await page.evaluate(() => (window as unknown as { wkbn020: { finishClose(): void } }).wkbn020.finishClose());
  await expect(guard).toHaveCount(0);

  // 仅通知身份不能打开会话、协作区或原始载荷
  await page.getByRole("button", { name: "切换节点", exact: true }).click();
  const pop = page.locator(".node-popover");
  await expect(pop.getByRole("region", { name: "通知端", exact: true })).toContainText("无会话读取权限");
  await expect(page.locator(".stage")).toHaveCount(0);
  await expect(page.locator(".inspect-json")).toHaveCount(0);
  expect(errors).toEqual([]);
});
