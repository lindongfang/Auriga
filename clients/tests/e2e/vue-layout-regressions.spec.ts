import { expect, test, type Page } from "@playwright/test";
import { openAgentSession } from "../support/agent-session";
import { gateItems } from "../support/gate-data";

async function layout(page: Page, holdLocal = false, history: "ready" | "failed" | "pending" = "ready",
  waitUntil: "load" | "domcontentloaded" = "load") {
  const errors: string[] = [];
  page.on("pageerror", error => errors.push(error.name));
  page.on("console", message => { if (message.type() === "error") errors.push(message.type()); });
  await page.addInitScript(({ items, hold, history }) => {
    const handlers = new Map<number, (event: unknown) => void>();
    const events = new Map<string, number>();
    const emit = (name: string, payload: object) => handlers.get(events.get("auriga://" + name)!)!({ payload });
    const writes: object[] = [];
    let release: (() => void) | undefined;
    const remote = { nodeId: "R", label: "R", grantedScope: "remote_client", status: "connected",
      connectionGeneration: 1, acceptedFeatures: [] };
    Object.assign(window, {
      layoutProbe(step: string) {
        if (step === "ready") release!();
        if (step === "offline") emit("host-disconnected", {});
        return writes;
      },
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(fn: (event: unknown) => void) { handlers.set(handlers.size + 1, fn); return handlers.size; },
        async invoke(cmd: string, args: { event: string; handler: number; nodeId?: string; connectionGeneration?: number;
          frame: { type: string; requestId: string; command: { action: string;
            payload: { sessionId: string; elicitationId: string; decision: { kind: string } } } } }) {
          if (cmd === "plugin:event|listen") { events.set(args.event, args.handler); return args.handler; }
          if (cmd === "plugin:event|unlisten" || cmd === "desktop_probe_remote_connections") return;
          if (cmd === "desktop_bootstrap_state") return { platform: "tauri-windows", nodeId: "L", grantedScope: "local_owner",
            acceptedFeatures: [], connected: true, protocolVersion: 1, productVersion: "1" };
          if (cmd === "desktop_remote_nodes_list") return [remote];
          const f = args.frame;
          if (f.type !== "command") return;
          const { action, payload } = f.command;
          const { sessionId, elicitationId } = payload;
          let data: object;
          switch (action) {
            case "session_list":
              data = { sessions: [{ sessionId: "s", generation: "g", title: args.nodeId ? "Remote" : "Test s", isRunning: true }] };
              break;
            case "session_history_page":
              if (history === "pending") return;
              if (history === "failed") {
                emit("server-frame", { type: "command_result", requestId: f.requestId,
                  outcome: { status: "err", category: "internal_unavailable", message: "history_test_error" } });
                return;
              }
              data = { sessionId, generation: "g", items, boundarySeq: 10, persistedWatermarkSeq: 10, hasWriteGap: false,
                firstTurn: 1, lastTurn: 1, firstTurnComplete: true, lastTurnComplete: true, nextCursorTurn: null, nextContinuation: null };
              break;
            case "session_subagents_list": data = { sessionId, generation: "g", subagents: [] }; break;
            case "elicitation_respond":
              writes.push({ node: args.nodeId ?? "L", action, payload });
              data = { sessionId, elicitationId, status: payload.decision.kind === "cancelled" ? "cancelled" : "submitted" };
              break;
            default: throw Error("Unexpected command " + action);
          }
          const reply = () => {
            const frame = { type: "command_result", requestId: f.requestId, outcome: { status: "ok", response: { action, data } } };
            if (args.nodeId) emit("remote-server-frame", { nodeId: args.nodeId, connectionGeneration: args.connectionGeneration, frame });
            else emit("server-frame", frame);
          };
          if (hold && !args.nodeId && action === "session_list") release = reply;
          else reply();
        },
      },
    });
  }, { hold: holdLocal, history, items: gateItems().filter(item => item.itemKey !== "b") });
  await page.goto("/", { waitUntil });
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const probe = (step = "") => page.evaluate(value =>
    (window as Window & { layoutProbe?: (step: string) => object[] }).layoutProbe!(value), step);
  await expect(page.locator("html")).toHaveAttribute("data-platform", "tauri-windows");
  return { button, probe, errors };
}

// 派发真实滚轮并等待目标滚距到达且平滑滚动彻底停稳，避免在 WebKit 动画尾滑时采样或叠加二次滚轮。
async function wheelAndSettle(
  page: Page,
  reader: ReturnType<Page["getByLabel"]>,
  deltaY: number,
  afterWheel?: () => Promise<void>,
) {
  const before = await reader.evaluate(el => ({
    top: el.scrollTop,
    max: Math.max(0, el.scrollHeight - el.clientHeight),
  }));
  const expectedTop = Math.max(0, Math.min(before.max, before.top + deltaY));
  await page.mouse.wheel(0, deltaY);
  if (afterWheel) await afterWheel();
  await expect.poll(() => reader.evaluate((el, target) => Math.abs(el.scrollTop - target), expectedTop)).toBeLessThan(2);
  await waitForScrollToSettle(reader);
}

async function waitForScrollToSettle(reader: ReturnType<Page["getByLabel"]>) {
  await reader.evaluate(el => new Promise<void>(resolve => {
    let lastTop = el.scrollTop;
    let lastChange = performance.now();
    let stableFrames = 0;
    const onScroll = () => {
      lastTop = el.scrollTop;
      lastChange = performance.now();
      stableFrames = 0;
    };
    el.addEventListener("scroll", onScroll, { passive: true });
    const tick = () => {
      if (Math.abs(el.scrollTop - lastTop) > 0.01) {
        lastTop = el.scrollTop;
        lastChange = performance.now();
        stableFrames = 0;
      } else {
        stableFrames++;
      }
      if (stableFrames >= 4 && performance.now() - lastChange >= 120) {
        el.removeEventListener("scroll", onScroll);
        resolve();
        return;
      }
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  }));
}

test("VPRD-002 阅读区单独缩短时保持跟随与手动阅读位置", async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 800 });
  const { button, errors, probe } = await layout(page);
  await button("Test s").click();
  const reader = page.getByLabel("消息时间线");
  await expect(button("完成授权").first()).toBeEnabled();
  const measure = () => reader.evaluate(async el => {
    await new Promise<void>(done => requestAnimationFrame(() => requestAnimationFrame(() => done())));
    return { height: el.clientHeight, top: el.scrollTop, gap: el.scrollHeight - el.clientHeight - el.scrollTop };
  });
  await expect.poll(async () => (await measure()).gap).toBeLessThan(2);
  const initial = await measure();
  expect(initial.top).toBeGreaterThan(180);
  await page.setViewportSize({ width: 1024, height: 700 });
  await expect.poll(async () => (await measure()).height).toBeLessThan(initial.height);
  await expect.poll(async () => Math.abs((await measure()).gap)).toBeLessThan(2);
  await reader.hover();
  await wheelAndSettle(page, reader, -160, () => expect(button("回到最新")).toBeVisible());
  const detached = await measure();
  expect(detached.gap).toBeGreaterThan(100);
  await page.setViewportSize({ width: 1024, height: 650 });
  await expect.poll(async () => (await measure()).height).toBeLessThan(detached.height);
  const resized = await measure();
  expect(Math.abs(resized.top - detached.top)).toBeLessThan(2);
  expect(resized.gap).toBeGreaterThan(detached.gap);
  await expect(button("回到最新")).toBeVisible();
  expect(await probe()).toEqual([]);
  expect(errors).toEqual([]);
});

test("VPRD-002 阅读区先增高再缩短时，迟到的滚动事件不能取消跟随", async ({ page, browserName }, testInfo) => {
  await page.setViewportSize({ width: 1024, height: 800 });
  const { button, errors, probe } = await layout(page);
  await button("Test s").click();
  const reader = page.getByLabel("消息时间线");
  await expect(button("完成授权").first()).toBeEnabled();
  const measure = () => reader.evaluate(async el => {
    await new Promise<void>(done => requestAnimationFrame(() => requestAnimationFrame(() => done())));
    const start = el.getBoundingClientRect().top;
    const first = [...el.querySelectorAll("article[aria-posinset]")].find(row => row.getBoundingClientRect().bottom > start);
    return { height: el.clientHeight, top: el.scrollTop, gap: el.scrollHeight - el.clientHeight - el.scrollTop,
      anchor: first?.getAttribute("aria-posinset"), offset: first ? first.getBoundingClientRect().top - start : undefined };
  });
  await expect.poll(async () => Math.abs((await measure()).gap)).toBeLessThan(2);
  const initial = await measure();
  // 原生滚动与下一任务的先后不固定。每次都核对跟随，只有错过目标时序才继续改变高度。
  type Movement = { height: number; top: number; gap: number };
  const samples = browserName === "chromium" ? 4 : 1;
  let late = false;
  for (let sample = 1; sample <= samples && !late; sample++) {
    await reader.evaluate((el, height) => { el.style.maxHeight = (height - 100) + "px"; }, initial.height);
    await expect.poll(async () => Math.abs((await measure()).gap)).toBeLessThan(2);
    expect((await measure()).height).toBe(initial.height - 100);

    // 只改变视口，不派发滚动事件。增高时浏览器会收回越界滚距，下一任务再缩短。
    const expanded = await reader.evaluate((el, height) => new Promise<{ top: number; events: Movement[] }>(resolve => {
      let top: number | undefined;
      const events: Movement[] = [];
      const record = (event: Event) => {
        if (event.isTrusted && event.target === el) events.push({
          height: el.clientHeight, top: el.scrollTop, gap: el.scrollHeight - el.clientHeight - el.scrollTop,
        });
      };
      const changes = new ResizeObserver(() => {
        if (top !== undefined) {
          if (el.clientHeight !== height - 75) return;
          changes.disconnect();
          el.removeEventListener("scroll", record, true);
          resolve({ top, events });
          return;
        }
        if (el.clientHeight !== height) return;
        top = el.scrollTop;
        el.addEventListener("scroll", record, { capture: true, passive: true });
        const tasks = new MessageChannel();
        tasks.port1.onmessage = () => {
          tasks.port1.close();
          tasks.port2.close();
          el.style.maxHeight = (height - 75) + "px";
        };
        tasks.port2.postMessage(null);
      });
      changes.observe(el);
      el.style.removeProperty("max-height");
    }), initial.height);
    expect(Math.abs(expanded.top - initial.top)).toBeLessThan(2);
    late = expanded.events.some(event =>
      event.height === initial.height - 75 && event.top === expanded.top && event.gap > 28);
    await testInfo.attach("native-scroll-" + sample, {
      body: JSON.stringify({ ...expanded, late }), contentType: "application/json",
    });
    await expect.poll(async () => Math.abs((await measure()).gap)).toBeLessThan(2);
    expect((await measure()).height).toBe(initial.height - 75);
    await expect(button("回到最新")).toBeHidden();
  }
  // WebKit 可以在不同阶段分发事件，只核对实际跟随行为，不声称复现。
  if (browserName === "chromium") expect(late, "须观察到缩短后、重新跟随前的原生滚动").toBe(true);

  await reader.hover();
  await wheelAndSettle(page, reader, -170, () => expect(button("回到最新")).toBeVisible());
  const manual = await measure();
  expect(manual.gap).toBeGreaterThan(100);
  expect(manual.anchor).toBeTruthy();
  expect(manual.offset).toBeDefined();
  await reader.evaluate(el => { el.style.maxHeight = (el.clientHeight - 50) + "px"; });
  const shorter = await measure();
  expect(shorter.height).toBe(manual.height - 50);
  expect(Math.abs(shorter.top - manual.top)).toBeLessThan(2);
  expect(shorter.anchor).toBe(manual.anchor);
  expect(Math.abs(shorter.offset! - manual.offset!)).toBeLessThan(2);
  expect(shorter.gap).toBeGreaterThan(manual.gap);
  await reader.evaluate(el => el.style.removeProperty("max-height"));
  const restored = await measure();
  await testInfo.attach("manual-anchor", { body: JSON.stringify({ manual, shorter, restored }), contentType: "application/json" });
  expect(restored.height).toBe(initial.height);
  expect(restored.anchor).toBe(manual.anchor);
  expect(Math.abs(restored.offset! - manual.offset!)).toBeLessThan(2);
  expect(Math.abs(restored.top - manual.top)).toBeLessThan(2);
  await expect(button("回到最新")).toBeVisible();
  await button("回到最新").click();
  await expect.poll(async () => Math.abs((await measure()).gap)).toBeLessThan(2);
  expect(await probe()).toEqual([]);
  expect(errors).toEqual([]);
});

for (const width of [390, 1024]) test("VPRD-002 VI-006 浮条避让网页授权按钮 " + width, async ({ page }) => {
  await page.setViewportSize({ width, height: width === 390 ? 600 : 700 });
  const { button, errors, probe } = await layout(page);
  await button("Test s").click();
  const reader = page.getByLabel("消息时间线");
  const latest = button("回到最新");
  const action = button(width === 390 ? "完成授权" : "取消授权").first();
  await expect(action).toBeEnabled();
  await expect.poll(() => reader.evaluate(el => el.scrollHeight - el.clientHeight - el.scrollTop)).toBeLessThan(2);
  await reader.hover();
  await wheelAndSettle(page, reader, -650, () => expect(latest).toBeVisible());
  // 用滚轮对齐实际阅读区，避免定位器自动滚动掩盖浮条遮挡。
  const offset = () => action.evaluate(el => {
    const box = el.getBoundingClientRect();
    return box.top + box.height / 2 - el.closest(".reader")!.getBoundingClientRect().bottom + 24;
  });
  await wheelAndSettle(page, reader, Math.round(await offset()));
  await expect.poll(async () => Math.abs(await offset())).toBeLessThan(2);
  const point = await action.evaluate(el => {
    const a = el.getBoundingClientRect();
    const b = document.querySelector(".latest")!.getBoundingClientRect();
    const x = a.left + a.width / 2;
    const y = a.top + a.height / 2;
    return { x, y, hit: el.contains(document.elementFromPoint(x, y)),
      separate: a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top };
  });
  expect(point.separate).toBe(true);
  expect(point.hit).toBe(true);
  await page.mouse.click(point.x, point.y);
  await expect.poll(() => probe()).toEqual([{ node: "L", action: "elicitation_respond", payload: {
    sessionId: "s", elicitationId: "web", decision: { kind: width === 390 ? "url_auth_completed" : "cancelled" },
  } }]);
  expect(await reader.evaluate(el => el.scrollHeight - el.clientHeight - el.scrollTop)).toBeGreaterThan(28);
  await expect(latest).toBeVisible();
  await latest.click();
  await expect.poll(() => reader.evaluate(el => el.scrollHeight - el.clientHeight - el.scrollTop)).toBeLessThan(2);
  expect(errors).toEqual([]);
});

async function checkOpening(page: Page, { button }: Awaited<ReturnType<typeof layout>>) {
  const open = button("Test s");
  // 在可信点击时就启动两次采样，避免等待定位器或轮询到底掩盖首开偏移。
  const observation = await open.evaluateHandle(button => {
    const changes: { event: string; height: number; scrollHeight: number; top: number }[] = [];
    const record = (event: Event) => {
      const view = event.target;
      if (event.isTrusted && view instanceof HTMLElement && view.matches(".reader")) {
        changes.push({ event: event.type, height: view.clientHeight, scrollHeight: view.scrollHeight, top: view.scrollTop });
      }
    };
    document.addEventListener("scroll", record, true);
    document.addEventListener("transitionend", record, true);
    const opened = new Promise<{ start: number; time: number }>(resolve => {
      button.addEventListener("click", event => {
        if (event.isTrusted) resolve({ start: performance.now(), time: Date.now() });
      }, { once: true, capture: true });
    });
    const sample = async (delay: number, from?: number) => {
      const { start, time } = await opened;
      const remaining = () => (from ?? start) + delay - performance.now();
      while (remaining() > 0) await new Promise(done => setTimeout(done, Math.ceil(remaining())));
      const reader = document.querySelector<HTMLElement>(".reader");
      if (!reader) throw Error("首次打开未显示消息时间线 " + delay);
      const { clientHeight: height, scrollHeight, scrollTop: top } = reader;
      return {
        elapsed: performance.now() - start, clockElapsed: Date.now() - time,
        height, scrollHeight, top, gap: scrollHeight - height - top,
        cards: reader.querySelectorAll(".decision").length, latest: !!document.querySelector(".latest"),
      };
    };
    const stop = () => {
      document.removeEventListener("scroll", record, true);
      document.removeEventListener("transitionend", record, true);
      return changes;
    };
    return { first: sample(300), later: sample(5000), sample, stop };
  });
  await open.click();
  await expect(button("完成授权").first()).toBeEnabled();
  const { initial, afterFiveSeconds, stable } = await observation.evaluate(async ({ first, later, sample }) => {
    const initial = await first;
    const afterFiveSeconds = await later;
    await document.fonts.ready;
    await new Promise<void>(done => requestAnimationFrame(() => requestAnimationFrame(() => done())));
    return { initial, afterFiveSeconds, stable: await sample(0) };
  });
  const screenshot = await page.screenshot();
  const { afterCapture, dpr, reduced, changes } = await observation.evaluate(async ({ sample, stop }) => ({
    afterCapture: await sample(300, performance.now()), dpr: devicePixelRatio,
    reduced: matchMedia("(prefers-reduced-motion: reduce)").matches, changes: stop(),
  }));
  await observation.dispose();
  await test.info().attach("R1-VIS-01 首次打开", {
    body: JSON.stringify({ initial, afterFiveSeconds, stable, afterCapture, dpr, reduced, changes }),
    contentType: "application/json",
  });
  await test.info().attach("R1-VIS-01 滚轮前", { body: screenshot, contentType: "image/png" });
  expect(dpr).toBe(1);
  expect(reduced).toBe(true);
  expect(initial.elapsed).toBeGreaterThanOrEqual(300);
  expect(afterFiveSeconds.elapsed).toBeGreaterThanOrEqual(5000);
  expect(afterCapture.elapsed).toBeGreaterThanOrEqual(stable.elapsed + 300);
  expect(stable.clockElapsed).toBeGreaterThan(initial.clockElapsed);
  expect(stable).toMatchObject({ height: afterFiveSeconds.height,
    scrollHeight: afterFiveSeconds.scrollHeight, top: afterFiveSeconds.top });
  for (const sample of [initial, afterFiveSeconds, stable, afterCapture]) {
    expect(sample).toMatchObject({ cards: 8, latest: false });
    expect(sample.height).toBeGreaterThan(0);
    expect(sample.top).toBeGreaterThan(180);
    // 保留首开失败，同时核实原来仍能通过的滚轮与实际授权点击。
    expect.soft(Math.abs(sample.gap), "初开 " + sample.elapsed + " ms 底距").toBeLessThan(2);
  }
}

const openingThemes = ["daylight", "obsidian", "slate"] as const;
for (const viewport of [{ width: 1440, height: 900 }, { width: 1024, height: 700 }]) {
  test.describe("VPRD-002 R1-VIS-01 多卡会话首次打开 " + viewport.width + "×" + viewport.height, () => {
    // 减少动效时，待办区为浮条预留的边距和内距可能在下一帧才生效。
    test.use({ viewport, deviceScaleFactor: 1, reducedMotion: "reduce", colorScheme: "light",
      locale: "zh-CN", timezoneId: "Asia/Shanghai", serviceWorkers: "block" });
    for (const clock of ["wall", "moving"]) for (const theme of openingThemes) {
      test(theme + " " + clock, async ({ page }) => {
        // moving 只指定起算时间，保持时钟推进，不快进布局或滚动。
        if (clock === "moving") await page.clock.install({ time: new Date("2026-12-16T11:00:00Z") });
        const ui = await layout(page, false, "ready", "domcontentloaded");
        for (const current of openingThemes) {
          if (current === theme) break;
          await ui.button("切换主题 · " + current).click();
        }
        await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
        if (clock === "wall") await page.evaluate(async () => {
          await document.fonts.ready;
          await new Promise<void>(done => requestAnimationFrame(() => requestAnimationFrame(() => done())));
        });
        await checkOpening(page, ui);
        await verifyFirstWheel(page, ui, "鼠标");
      });
    }
  });
}

for (const input of ["鼠标", "键盘"] as const) test("VPRD-002 VI-021 窄窗首次上滚中断跟随，" + input + "完成授权", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 600 });
  const ui = await layout(page);
  await ui.button("Test s").click();
  await expect(ui.button("完成授权").first()).toBeEnabled();
  await expect.poll(() => page.getByLabel("消息时间线").evaluate(el =>
    Math.abs(el.scrollHeight - el.clientHeight - el.scrollTop))).toBeLessThan(2);
  await verifyFirstWheel(page, ui, input);
});

async function verifyFirstWheel(page: Page, { button, errors, probe }: Awaited<ReturnType<typeof layout>>, input: "鼠标" | "键盘") {
  const reader = page.getByLabel("消息时间线");
  const latest = button("回到最新");
  const action = button("完成授权").first();
  const measure = () => action.evaluate(el => {
    const reader = el.closest<HTMLElement>(".reader")!;
    const bounds = reader.getBoundingClientRect();
    const target = el.getBoundingClientRect();
    const bar = document.querySelector(".latest")?.getBoundingClientRect();
    const left = Math.max(0, bounds.left + reader.clientLeft);
    const top = Math.max(0, bounds.top + reader.clientTop);
    const right = Math.min(innerWidth, bounds.left + reader.clientLeft + reader.clientWidth);
    const bottom = Math.min(innerHeight, bounds.top + reader.clientTop + reader.clientHeight);
    const x = target.left + target.width / 2, y = target.top + target.height / 2;
    const overlap = bar ? Math.max(0, Math.min(right, target.right, bar.right) - Math.max(left, target.left, bar.left))
      * Math.max(0, Math.min(bottom, target.bottom, bar.bottom) - Math.max(top, target.top, bar.top)) : 0;
    return {
      x, y, bottom, delta: Math.round(y - bottom + 24), scroll: reader.scrollTop,
      remaining: reader.scrollHeight - reader.clientHeight - reader.scrollTop,
      gap: bar ? bar.top - bottom : null, overlap, hit: el.contains(document.elementFromPoint(x, y)),
      separate: !bar || target.right <= bar.left || bar.right <= target.left || target.bottom <= bar.top || bar.bottom <= target.top,
      fullyVisible: target.top >= top && target.bottom <= bottom && target.left >= left && target.right <= right,
    };
  });

  await expect(action).toBeEnabled();
  await expect(latest).toHaveCount(0);
  await reader.focus();
  await reader.hover();
  const initial = await measure();
  expect(initial.delta).toBeLessThan(0);
  // 按首滚前底边计算一次滚距。停止跟随时目标不能移出阅读区或落到浮条后面。
  await page.mouse.wheel(0, initial.delta);
  await expect(latest).toBeVisible();
  await expect.poll(async () => Math.abs((await measure()).scroll - initial.scroll - initial.delta)).toBeLessThan(2);
  await expect(reader).toBeFocused();
  const checkPosition = async () => {
    const sample = await measure();
    expect(sample.bottom).toBe(initial.bottom);
    expect(sample).toMatchObject({ fullyVisible: true, hit: true, separate: true });
    expect(Math.abs(sample.delta)).toBeLessThan(2);
    expect(sample.gap).toBeGreaterThanOrEqual(0);
    // 按钮中心仍可见时，下半部即使被裁剪，指针也不能误触回到底部。
    const halfButton = await action.evaluate(el => el.getBoundingClientRect().height / 2);
    expect(halfButton).toBeGreaterThan(0);
    expect(sample.gap).toBeGreaterThanOrEqual(halfButton);
    expect(sample.overlap).toBe(0);
    expect(sample.remaining).toBeGreaterThan(28);
    return sample;
  };
  // 首次到达就检查遮挡。WebKit 仍可能滚动最后一像素，停稳后再取鼠标点击前的严格比较基准。
  const reached = await checkPosition();
  let paused = reached;
  if (input === "鼠标") {
    await waitForScrollToSettle(reader);
    paused = await checkPosition();
  }
  expect(await probe()).toEqual([]);

  if (input === "键盘") {
    // 本组依次为一项审批、两个表单和首个网页授权。定位后用 Tab 进入卡片。
    for (let i = 0; i < 4; i++) await button("定位待办").press("Enter");
    await expect(reader.locator(".decision").filter({ has: button("完成授权") }).first()).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(button("打开系统浏览器").first()).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(action).toBeFocused();
    await expect.poll(async () => (await measure()).fullyVisible).toBe(true);
  } else {
    expect((await measure()).scroll).toBe(paused.scroll);
    await expect.poll(async () => Math.abs((await measure()).delta)).toBeLessThan(2);
  }
  const aligned = await measure();
  await test.info().attach("VI-021 阅读区与按钮", {
    body: JSON.stringify({ initial, reached, paused, aligned }), contentType: "application/json",
  });
  expect(aligned).toMatchObject({ fullyVisible: true, hit: true, overlap: 0 });
  expect(aligned.gap).toBeGreaterThanOrEqual(0);
  expect(await probe()).toEqual([]);
  if (input === "键盘") {
    await expect(action).toBeFocused();
    await page.keyboard.press("Enter");
  } else {
    await page.mouse.click(aligned.x, aligned.y);
  }
  await expect(action).toBeDisabled();
  await expect(page.getByText("已受理，等待更新或重新读取会话。", { exact: true })).toBeVisible();
  await expect(latest).toBeVisible();
  expect((await measure()).remaining).toBeGreaterThan(28);
  expect(await probe()).toEqual([{ node: "L", action: "elicitation_respond",
    payload: { sessionId: "s", elicitationId: "web", decision: { kind: "url_auth_completed" } } }]);
  expect(errors).toEqual([]);
}

test("VPRD-002 VI-007 分隔条调宽后缩窗，Esc 关闭任务抽屉并还焦", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { button, stage, errors } = await openAgentSession(page, "daylight", false, [], {
    root: [{ kind: "plan_checklist", planChecklist: { items: [{ id: "one", text: "复查键盘焦点", status: "pending" }] } }],
    agents: [], children: {},
  }, "tauri-windows");
  const input = page.getByLabel("消息正文", { exact: true });
  await input.fill("保留草稿");
  const tasks = button("任务");
  await tasks.click();
  await expect(stage).toContainText("复查键盘焦点");
  const divider = page.getByRole("separator", { name: "调整协作区" });
  await divider.focus();
  await page.keyboard.press("ArrowLeft");
  await expect(divider).toHaveAttribute("aria-valuenow", "348");
  await expect(divider).toBeFocused();
  await page.setViewportSize({ width: 1024, height: 700 });
  await expect(button("收起抽屉")).toBeVisible();
  await expect.poll(() => stage.evaluate(el => el.contains(document.activeElement) &&
    !!document.activeElement?.getClientRects().length)).toBe(true);
  await page.keyboard.press("Escape");
  await expect(stage).toBeHidden();
  await expect(button("收起抽屉")).toBeHidden();
  await expect(tasks).toBeFocused();
  await expect(input).toHaveValue("保留草稿");
  expect(errors).toEqual([]);
});

test("VPRD-002 VI-008 待机和断线时节点菜单在侧栏内可见可点", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { button, probe, errors } = await layout(page, true);
  const switcher = button("切换节点");
  const menu = page.locator(".node-popover");
  const remote = menu.getByRole("button", { name: "R", exact: true });
  async function checkMenu() {
    if (!await menu.isVisible()) await switcher.click();
    await expect(remote).toBeVisible();
    const bounds = await menu.evaluate(el => {
      const shell = el.closest(".workbench")!;
      const side = el.closest(".sidebar")!.getBoundingClientRect();
      const contained = [el, ...el.querySelectorAll("button, .node-pick")].every(target => {
        const b = target.getBoundingClientRect();
        return b.width > 0 && b.height > 0 && b.left >= Math.max(0, side.left) && b.right <= Math.min(innerWidth, side.right) &&
          b.top >= Math.max(0, side.top) && b.bottom <= Math.min(innerHeight, side.bottom) &&
          target.contains(document.elementFromPoint(b.left + b.width / 2, b.top + b.height / 2));
      });
      return { contained, overflowX: shell.scrollWidth - shell.clientWidth, overflowY: shell.scrollHeight - shell.clientHeight };
    });
    expect(bounds).toEqual({ contained: true, overflowX: 0, overflowY: 0 });
  }
  await expect(page.locator(".standby-state")).toContainText("正在加载会话");
  await checkMenu();
  await page.setViewportSize({ width: 390, height: 600 });
  await checkMenu();
  await probe("ready");
  await expect(button("Test s")).toBeVisible();
  await checkMenu();
  await probe("offline");
  await expect(page.locator(".standby-state")).toContainText("已断开");
  await checkMenu();
  await page.setViewportSize({ width: 1440, height: 900 });
  await checkMenu();
  await remote.click();
  await expect(button("Remote")).toBeVisible();
  expect(errors).toEqual([]);
});

test("VPRD-002 VI-009 Windows 断线重连按钮避开窗口控件", async ({ page }) => {
  const { button, probe, errors } = await layout(page);
  await expect(button("Test s")).toBeVisible();
  await probe("offline");
  const reconnect = button("重新连接宿主");
  const controls = page.getByRole("group", { name: "窗口控制" });
  for (const [width, height] of [[1440, 900], [1024, 700], [640, 650], [390, 600]] as const) {
    await page.setViewportSize({ width, height });
    await expect(reconnect).toBeEnabled();
    await expect(controls).toBeVisible();
    const dock = (await controls.boundingBox())!;
    const box = (await reconnect.boundingBox())!;
    expect(box.x + box.width <= dock.x || box.y >= dock.y + dock.height).toBe(true);
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    const hits = await reconnect.evaluate(el => {
      const rect = el.getBoundingClientRect();
      return [0.1, 0.25, 0.5, 0.75, 0.9].map(fraction =>
        el.contains(document.elementFromPoint(rect.left + fraction * rect.width, rect.top + rect.height / 2)));
    });
    expect(hits).toEqual([true, true, true, true, true]);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth &&
      document.documentElement.scrollHeight <= innerHeight)).toBe(true);
  }
  expect(errors).toEqual([]);
});

for (const result of ["pending", "failed"] as const) {
  test("VPRD-002 VI-013 窄窗历史未就绪时 Esc 能关闭协作区并还焦 " + result, async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 600 });
    const { button, probe, errors } = await layout(page, false, result);
    await button("Test s").click();
    const trigger = button("打开协作区");
    if (result === "failed") await expect(page.getByText(/历史读取失败/).first()).toBeVisible();
    await trigger.click();
    const waiting = page.locator(".stage-standby-panel");
    await expect(waiting).toBeVisible();
    await expect(waiting).toContainText(result === "failed" ? "重新读取" : "加载完成");
    await page.keyboard.press("Escape");
    await expect(waiting).toBeHidden();
    await expect(trigger).toBeFocused();
    expect(await probe()).toEqual([]);
    expect(errors).toEqual([]);
  });
}
