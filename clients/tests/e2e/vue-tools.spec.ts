import { expect, test, type Page } from "@playwright/test";
import { candidate } from "../support/file-session";
import { openAgentSession } from "../support/agent-session";

const id = "abcde12345-678901";
const path = "auriga-blob://localhost/" + id;
const tools = [
  "[Build] " + path + " " + path + "\n<img src=x onerror=alert(1)>\n" + "a".repeat(4000) + "\nlast-line",
  "[Run] waiting", "[Test] failed", "[Read_file] first", "[Read_file] second",
];

async function setup(page: Page) {
  await page.addInitScript(() => {
    const calls: string[] = [];
    const native = window.fetch;
    let fail = false, delay = false, release: (() => void) | undefined;
    Object.assign(window, {
      toolProbe(mode: string) {
        fail = mode === "fail";
        delay = mode === "delay";
        if (mode === "release") release?.();
        return calls;
      },
    });
    window.fetch = async (url, options) => {
      if (!String(url).includes("auriga-blob")) return native(url, options);
      const range = new Headers(options?.headers).get("Range");
      calls.push(String(url).split("/nodes/")[1] + " " + range);
      if (fail) throw Error("private-marker");
      if (delay) await new Promise<void>(resolve => { release = resolve; });
      const start = range === "bytes=0-65535" ? 0 : 2;
      const data = new TextEncoder().encode("中文");
      const end = start ? data.length : 2;
      return new Response(data.slice(start, end), { status: 206,
        headers: { "Content-Type": "text/plain", "Content-Range": "bytes " + start + "-" + (end - 1) + "/6" } });
    };
  });
  const f = await openAgentSession(page, "daylight", false, tools);
  const calls = (mode = "") => page.evaluate(value =>
    (window as typeof window & { toolProbe(s: string): string[] }).toolProbe(value), mode);
  const child = async () => {
    await f.probe("delegate");
    if (page.viewportSize()!.width < 640) await f.button("打开协作区").click();
    await f.button("子代理").click();
    await f.button("Research · running").click();
    return f.stage.locator("details").filter({ has: page.locator("summary", { hasText: "Build" }) });
  };
  async function check() {
    await expect(page.locator("body")).not.toContainText("private-marker");
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth &&
      document.documentElement.scrollHeight <= innerHeight)).toBe(true);
    expect(f.errors).toEqual([]);
  }
  const card = page.locator("details").filter({ has: page.locator("summary", { hasText: "Build" }) }).first();
  return { ...f, calls, child, card, check };
}

for (const width of [1280, 390]) test.describe(String(width), () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });

  test("VTOOL-001 从完整工具链接读取，不截断尾部连字符", async ({ page }) => {
    const resource = id + "-";
    const { button, errors } = await candidate(page, true, ["[Build] " + path + "/extra\n" + path + "-"]);
    const requests: string[] = [];
    await page.exposeFunction("recordToolRange", (url: string) => { requests.push(url); });
    await page.evaluate(() => {
      window.fetch = async input => {
        const send = Reflect.get(window, "recordToolRange") as (url: string) => Promise<void>;
        await send(String(input));
        return new Response("range-complete", { headers: { "Content-Type": "text/plain" } });
      };
    });
    await page.locator("summary").filter({ hasText: "Build" }).click();
    await expect(button("加载输出 2")).toHaveCount(0);
    expect(requests).toEqual([]);
    await button("加载输出 1").click();
    await expect(page.getByLabel("分段输出")).toHaveText("range-complete");
    expect(requests).toHaveLength(1);
    expect(requests[0]?.endsWith("/nodes/L/" + resource)).toBe(true);
    expect(errors).toEqual([]);
  });

  test("VTOOL-002 跨节点同名会话不复用输出", async ({ page }) => {
    const { button, errors } = await candidate(page, true, [tools[0]!]);
    await page.evaluate(() => {
      const targets: string[] = [];
      let release: (() => void) | undefined;
      window.fetch = async url => {
        const target = String(url).split("/nodes/")[1]!;
        targets.push(target);
        if (target.startsWith("L/")) {
          await new Promise<void>(resolve => { release = resolve; });
          return new Response("old-output");
        }
        return new Response("new-output");
      };
      Object.assign(window, { completeOld() { release?.(); return targets; } });
    });
    const summary = page.locator("summary").filter({ hasText: "Build" });
    await summary.click();
    await button("加载输出 1").click();
    await expect(page.getByText("正在读取…", { exact: true })).toBeVisible();
    await button("返回列表").click();
    await button("切换节点").click();
    await page.locator(".node-popover").getByRole("region", { name: "远端", exact: true }).getByRole("button", { name: "远端", exact: true }).click();
    await button("Atlas").click();
    await summary.click();
    await button("加载输出 1").click();
    await expect(page.getByLabel("分段输出")).toHaveText("new-output");
    expect(await page.evaluate(() => (window as typeof window & { completeOld(): string[] }).completeOld()))
      .toEqual(["L/" + id, "R/" + id]);
    await expect(page.getByLabel("分段输出")).toHaveText("new-output");
    await expect(page.locator("body")).not.toContainText("old-output");
    expect(errors).toEqual([]);
  });

  test("VTOOL-001 折叠、纯文本与原文", async ({ page }) => {
    const { card, child, calls, check, stage } = await setup(page);
    await page.getByText("只读探索 · 2").click();
    await expect(page.locator("summary").filter({ hasText: "Read" })).toHaveCount(2);
    await expect(page.locator("summary").filter({ hasText: "Run" })).toContainText("进行中");
    await expect(page.locator("summary").filter({ hasText: "Test" })).toContainText("可能失败");
    await card.locator("summary").click();
    await expect(card).not.toContainText("last-line");
    await expect(card.getByText("加载输出 1")).toHaveCount(1);
    await card.getByText(/展开原文/).click();
    expect(await card.locator("pre").textContent()).toBe(tools[0]);
    await expect(card.locator("img")).toHaveCount(0);
    await card.getByText(/收起原文/).click();
    await expect(card).not.toContainText("last-line");
    const nested = await child();
    await stage.getByText("只读探索 · 2").click();
    await nested.locator("summary").click();
    await nested.getByText(/展开原文/).click();
    await expect(nested).toContainText("last-line");
    for (const mode of ["详尽", "精简", "专注", "标准"]) await stage.getByRole("button", { name: mode }).click();
    expect(await calls()).toEqual([]);
    await check();
  });

  test("VTOOL-002 手动分段、重试与迟到隔离", async ({ page }) => {
    const { card, child, calls, check, button } = await setup(page);
    await card.locator("summary").click();
    await calls("fail");
    await card.getByText("加载输出 1").click();
    await expect(card).toContainText("读取失败");
    await calls();
    await card.getByText("重新加载 1").click();
    await expect(card).toContainText("已读取 2 / 6");
    await card.getByText("继续读取").click();
    await expect(card.getByLabel("分段输出")).toHaveText("中文");
    await expect(card.getByText("继续读取")).toHaveCount(0);
    const first = "L/" + id + " bytes=0-65535";
    expect(await calls()).toEqual([first, first, "L/" + id + " bytes=2-5"]);
    const nested = await child();
    await nested.locator("summary").click();
    await calls("delay");
    await nested.getByText("加载输出 1").click();
    await expect(nested).toContainText("正在读取");
    await button("关闭协作区").click();
    expect((await calls("release")).at(-1)).toBe(first);
    await expect(card.getByLabel("分段输出")).toHaveText("中文");
    await expect(page.getByText("继续读取")).toHaveCount(0);
    await check();
  });
});
