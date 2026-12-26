import { expect, test } from "@playwright/test";
import { install } from "./bench-bridge";

function stats(values: number[]) {
  const sorted = [...values].sort((a, b) => a - b);
  const percentile = (p: number) => Number(sorted[Math.ceil(p * sorted.length) - 1]!.toFixed(2));
  return { samples: values.length, p50: percentile(.5), p95: percentile(.95) };
}

test("Vue workbench workload", async ({ page, browser }) => {
  const errors: string[] = [];
  page.on("pageerror", e => errors.push(e.name));
  page.on("console", e => { if (e.type() === "error") errors.push(e.type()); });
  await page.addInitScript(install);
  await page.goto("/");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const counts = () => page.evaluate(() => [window.bench.active(), window.bench.histories,
    window.bench.follows, window.bench.historyPages]);
  async function visit(i: number, warm: boolean) {
    return button("Bench" + i).evaluate(async (el, marker) => {
      const frame = () => new Promise(resolve => requestAnimationFrame(resolve));
      await frame();
      const start = performance.now();
      (el as HTMLElement).click();
      while (!Array.from(document.querySelectorAll(".reader article")).at(-1)?.textContent?.includes(marker)) {
        if (performance.now() - start > 5000) throw Error("Missing " + marker);
        await frame();
      }
      await frame();
      return performance.now() - start;
    }, "s" + i + (warm ? "-step-100" : "-row-9999"));
  }
  const cold = [], warm = [];
  for (let i = 0; i < 20; i++) cold.push(await visit(i, false));
  expect(await counts()).toEqual([20, 20, 20, 200]);
  const run = await page.getByLabel("消息正文", { exact: true }).evaluate(async el => {
    const input = el as HTMLTextAreaElement;
    input.focus();
    const reader = document.querySelector(".reader")!;
    const intervals: number[] = [], inputs: number[] = [];
    let batches = 0;
    const observer = new MutationObserver(() => batches++);
    observer.observe(reader, { childList: true, characterData: true, subtree: true });
    let last = performance.now();
    function sample() {
      const now = performance.now();
      intervals.push(now - last);
      last = now;
      raf = requestAnimationFrame(sample);
    }
    let raf = requestAnimationFrame(sample);
    const start = performance.now();
    for (let n = 1; n <= 100; n++) {
      // 已到期的批次直接补发，避免定时器最小间隔累积成额外延迟。
      const remaining = start + n * 10 - performance.now();
      if (remaining > 0) await new Promise(resolve => setTimeout(resolve, remaining));
      window.bench.tick(n);
      if (n % 5 === 0) {
        const before = performance.now();
        input.value = "draft-" + n;
        input.dispatchEvent(new Event("input", { bubbles: true }));
        requestAnimationFrame(() => inputs.push(performance.now() - before));
      }
    }
    const elapsed = performance.now() - start;
    await new Promise(resolve => requestAnimationFrame(resolve));
    await new Promise(resolve => requestAnimationFrame(resolve));
    cancelAnimationFrame(raf);
    observer.disconnect();
    return { intervals, inputs, batches, elapsed, focused: document.activeElement === input };
  });
  expect(run.focused).toBe(true);
  expect(run.inputs).toHaveLength(20);
  await expect(page.locator(".reader")).toContainText("s19-step-100");
  for (let i = 0; i < 20; i++) {
    warm.push(await visit(i, true));
    const steps = await page.locator(".reader article").last().textContent();
    expect(steps?.match(/s\d+-step-\d+/g)).toEqual(Array.from({ length: 100 }, (_, n) => "s" + i + "-step-" + (n + 1)));
  }
  expect(await counts()).toEqual([20, 20, 20, 200]);
  for (let i = 0; i < 20; i++) {
    await button("Bench" + i).click();
    await button("工作区详情").click();
    await button("停止跟随").click();
    await page.keyboard.press("Escape");
  }
  expect(await counts()).toEqual([0, 20, 20, 200]);
  expect(errors).toEqual([]);
  console.log(JSON.stringify({ version: browser.version(), cold: stats(cold), warm: stats(warm),
    input: stats(run.inputs), frame: stats(run.intervals), batches: run.batches, elapsed: run.elapsed }));
});

test("Vue file index and diff", async ({ page, browser }) => {
  const errors: string[] = [];
  page.on("pageerror", e => errors.push(e.name));
  page.on("console", e => { if (e.type() === "error") errors.push(e.type()); });
  await page.addInitScript(install);
  await page.goto("/");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  await button("Bench0").click();
  await expect(page.locator(".chat-resume-hint")).toBeVisible();
  const result = await button("文件").evaluate(async el => {
    const tasks: number[] = [];
    const observer = PerformanceObserver.supportedEntryTypes.includes("longtask")
      ? new PerformanceObserver(list => tasks.push(...list.getEntries().map(entry => entry.duration))) : null;
    observer?.observe({ entryTypes: ["longtask"] });
    const frame = () => new Promise(resolve => requestAnimationFrame(resolve));
    async function measure(action: () => void, ready: () => boolean) {
      await frame();
      const start = performance.now();
      action();
      while (!ready()) {
        if (performance.now() - start > 10000) throw Error("File view timeout");
        await frame();
      }
      await frame();
      return performance.now() - start;
    }
    const list = () => document.querySelectorAll<HTMLButtonElement>(".files .ft-file-row");
    const expand = await measure(() => (el as HTMLElement).click(), () => list().length === 120);
    const filter = document.querySelector<HTMLInputElement>('input[aria-label="筛选文件"]')!;
    const search = [];
    for (let i = 49980; i < 50000; i++) {
      const name = "file-" + i + ".ts";
      search.push(await measure(() => {
        filter.value = name;
        filter.dispatchEvent(new Event("input", { bubbles: true }));
      }, () => list().length === 1 && list()[0]!.getAttribute("aria-label") === "src/" + name));
    }
    const open = await measure(() => list()[0]!.click(), () => !!document.querySelector(".code .line"));
    const split = Array.from(document.querySelectorAll("button")).find(b => b.getAttribute("aria-label") === "Split")!;
    const compare = await measure(() => split.click(), () => !!document.querySelector(".code.split .line"));
    await frame();
    if (observer) {
      tasks.push(...observer.takeRecords().map(entry => entry.duration));
      observer.disconnect();
    }
    return { expand, search, open, compare, longTasks: observer ? tasks : null };
  });
  await expect(page.locator(".code.split")).toContainText("changed-line-100");
  expect(errors).toEqual([]);
  console.log(JSON.stringify({ version: browser.version(), ...result, search: stats(result.search) }));
});

test("Vue history prepend and scroll", async ({ page, browser }) => {
  await page.addInitScript(install);
  await page.goto("/");
  await page.evaluate(() => { window.bench.paged = true; });
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  await button("Bench0").click();
  const rows = page.locator(".reader article");
  await expect(rows).toHaveCount(10);
  const sample = await page.locator(".reader").evaluate(async el => {
    const frame = () => new Promise<number>(resolve => requestAnimationFrame(resolve));
    el.scrollTop = 0;
    await frame();
    await frame();
    const row = () => Array.from(el.querySelectorAll("article")).find(r => r.textContent?.includes("row-10"))!;
    const offset = () => row().getBoundingClientRect().top - el.getBoundingClientRect().top;
    const before = offset();
    const start = performance.now();
    el.querySelector("button")!.click();
    while (el.querySelectorAll("article").length !== 20) {
      if (performance.now() - start > 5000) throw Error("Earlier history not rendered");
      await frame();
    }
    await frame();
    await frame();
    const drift = offset() - before;
    const elapsed = performance.now() - start;
    const distance = el.scrollHeight - el.clientHeight;
    const intervals = [];
    let last = await frame();
    for (let i = 1; i <= 120; i++) {
      el.scrollTop = distance * Math.abs(1 - i / 60);
      const now = await frame();
      intervals.push(now - last);
      last = now;
    }
    return { drift, elapsed, intervals, distance, requests: window.bench.histories, historyPages: window.bench.historyPages };
  });
  await expect(rows.first()).toContainText("row-0");
  expect(sample.requests).toBe(2);
  expect(sample.historyPages).toBe(2);
  expect(sample.distance).toBeGreaterThan(0);
  console.log(JSON.stringify({ version: browser.version(), ...sample, intervals: stats(sample.intervals) }));
  expect(Math.abs(sample.drift)).toBeLessThanOrEqual(1);
});
