import { expect, test } from "@playwright/test";
import { install } from "./bench-bridge";

declare const process: { pid: number };

test("Vue long-running history and collection", async ({ page, browser, browserName }) => {
  const blocks = 30;
  test.setTimeout(120_000 + blocks * 30_000);
  const errors = new Set<string>();
  page.on("pageerror", e => errors.add(e.name));
  page.on("console", e => { if (e.type() === "error") errors.add(e.type()); });
  await page.addInitScript(install, true);
  await page.goto("/");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const rows = page.locator(".reader article");
  const pending = page.getByText("待审批 2 · 待回答 0", { exact: false });
  await button("Bench0").click();
  await expect(rows).toHaveCount(80);
  const bridge = await page.evaluate(() => window.bench.bridge());
  await page.evaluate(() => window.bench.child());
  await expect(pending).toBeVisible();
  await page.getByLabel("消息正文", { exact: true }).fill("unsent");
  const cdp = browserName === "chromium" ? await page.context().newCDPSession(page) : null;
  const heap = async () => cdp ? Math.round((await cdp.send("Runtime.getHeapUsage")).usedSize / 1024) : null;
  const started = Date.now();
  let cycles = 0;
  let maxDrift = 0;
  for (let block = 0; block <= blocks; block++) {
    const start = Date.now();
    do {
      const n = ++cycles + 1;
      const drift = await page.evaluate(async seq => {
        const reader = document.querySelector<HTMLElement>(".reader")!;
        const frame = () => new Promise(resolve => requestAnimationFrame(resolve));
        const click = (name: string) => {
          const button = Array.from(document.querySelectorAll("button")).find(b => b.textContent === name);
          if (!button) throw Error("Missing " + name);
          button.click();
        };
        const remember = () => {
          const rows = reader.querySelectorAll("article");
          if (rows.length !== 80) throw Error("Unexpected window size");
          window.bench.retired.push(new WeakRef(rows[20]!));
        };
        remember();
        click("上一组消息");
        await frame();
        await frame();
        if (!reader.textContent?.includes("s0-row-9840")) throw Error("Previous group missing");
        remember();
        reader.scrollTop = 630;
        await frame();
        await frame();
        const top = reader.getBoundingClientRect().top;
        const anchor = Array.from(reader.querySelectorAll("article")).find(r => r.getBoundingClientRect().bottom > top)!;
        const y = anchor.getBoundingClientRect().top;
        window.bench.tick(seq);
        await frame();
        await frame();
        if (!reader.contains(anchor)) throw Error("Lost anchor");
        const delta = Math.abs(anchor.getBoundingClientRect().top - y);
        click("回到最新");
        await frame();
        await frame();
        return delta;
      }, n);
      maxDrift = Math.max(maxDrift, drift);
      expect(drift).toBeLessThan(2);
      await expect(rows.last()).toContainText("s0-step-" + n);
      await expect(pending).toBeVisible();
      await button("工作区详情").click();
      await button("停止跟随").click();
      await button("跟随").click();
      await page.keyboard.press("Escape");
      expect(await page.evaluate(() => window.bench.cursor)).toBe(10000 + n);
      await button("Bench1").click();
      await expect(rows.last()).toContainText("s1-row-9999");
      await page.evaluate(() => window.bench.retired.push(new WeakRef(document.querySelector(".reader")!)));
      await button("工作区详情").click();
      await button("停止跟随").click();
      await page.keyboard.press("Escape");
      await button("Bench0").click();
      await expect(rows.last()).toContainText("s0-step-" + n);
      await expect(pending).toBeVisible();
      await expect(page.getByLabel("消息正文", { exact: true })).toHaveValue("unsent");
    } while (Date.now() - start < 10_000);
    const beforeKiB = await heap();
    await page.requestGC();
    await page.requestGC();
    // requestGC 不保证当次释放。保留同一批弱引用，跨任务、跨帧检查延迟释放。
    const firstLive = await page.evaluate(() => window.bench.retired.filter(r => r.deref()).length);
    let retries = 0;
    if (firstLive) {
      for (let attempt = 1; attempt <= 3; attempt++) {
        await page.evaluate(() => new Promise<void>(resolve => {
          setTimeout(() => requestAnimationFrame(() => requestAnimationFrame(() => resolve())), 250);
        }));
        await page.requestGC();
        retries = attempt;
        if (await page.evaluate(() => window.bench.retired.every(r => !r.deref()))) break;
      }
    }
    const sample = await page.evaluate(() => {
      const b = window.bench;
      const refs = b.retired.splice(0);
      return { sampled: refs.length, live: refs.filter(r => r.deref()).length,
        bridge: b.bridge(), active: b.active(), histories: b.histories, historyPages: b.historyPages, follows: b.follows };
    });
    const counters = await cdp?.send("Memory.getDOMCounters");
    console.log(JSON.stringify({ browserName, workerPid: process.pid, version: browser.version(), block, cycles,
      ms: Date.now() - started, beforeKiB, afterKiB: await heap(), ...counters, maxDrift, firstLive, retries, ...sample }));
    // 给外部进程采样留出静置窗口，避免下一轮读历史立即分配内存。
    if (browserName === "webkit") await new Promise(resolve => setTimeout(resolve, 500));
    expect(sample.bridge).toEqual(bridge);
    expect(sample.active).toBe(1);
    expect(sample.histories).toBe(cycles + 1);
    expect(sample.historyPages).toBe(10 * (cycles + 1));
    expect(sample.follows).toBe(cycles * 2 + 1);
    expect(sample.live).toBe(0);
    expect([...errors]).toEqual([]);
  }
  await button("工作区详情").click();
  await button("停止跟随").click();
  await page.keyboard.press("Escape");
  expect(await page.evaluate(() => window.bench.active())).toBe(0);
});

test("Vue history retains followed approvals and releases retired ones", async ({ page, browserName }) => {
  await page.addInitScript(install, true);
  await page.goto("/");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const collect = async () => {
    await page.requestGC();
    await page.requestGC();
    return page.evaluate(() => {
      const b = window.bench;
      return [b.active(), ...["s0", "s1"].map(id => !!b.cards.get(id)?.deref())];
    });
  };
  await button("Bench0").click();
  await expect(page.locator(".chat-resume-hint")).toBeVisible();
  for (let i = 1; i <= 20; i++) {
    await button("Bench1").click();
    await expect(page.locator(".reader article").last()).toContainText("s1-row-9999");
    // 两份投影都应持有各自的卡片，防止只测到桥接入参被提前回收。
    expect(await collect()).toEqual([2, true, true]);
    await button("工作区详情").click();
    await button("停止跟随").click();
    await page.keyboard.press("Escape");
    await button("Bench0").click();
    await expect(page.locator(".reader article").last()).toContainText("s0-row-9999");
    expect(await collect()).toEqual([1, true, false]);
    expect(await page.evaluate(() => window.bench.histories)).toBe(i + 1);
    expect(await page.evaluate(() => window.bench.historyPages)).toBe(10 * (i + 1));
  }
  await button("工作区详情").click();
  await button("停止跟随").click();
  await page.keyboard.press("Escape");
  await button("返回列表").click();
  await expect(page.locator(".reader")).toHaveCount(0);
  expect(await collect()).toEqual([0, false, false]);
  console.log(JSON.stringify({ browserName, releasedHistories: 21 }));
});
