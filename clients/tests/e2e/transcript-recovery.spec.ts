import { boot, select, child as expandChild } from "../support/transcript-ui";
import { expect, test, type Page } from "@playwright/test";

async function bounds(page: Page) {
  expect(await page.evaluate(() => [
    document.documentElement,
    ...document.querySelectorAll("article, [role=alert], [role=dialog]"),
  ].filter(el => el.scrollWidth > el.clientWidth)
    .map(el => [el.className, el.scrollWidth, el.clientWidth]))).toEqual([]);
}

for (const width of [1280, 390]) {
  test.describe("recovery " + width, () => {
    test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });
    let errors: string[];
    test.beforeEach(async ({ page }) => {
      errors = [];
      page.on("pageerror", err => errors.push(err.message));
      page.on("console", msg => { if (msg.type() === "error") errors.push(msg.text()); });
      await boot(page);
      await select(page, "sess-beta");
    });
    test.afterEach(() => expect(errors).toEqual([]));

    test("TSREF-004 预算续读、缺口与纯文本分段详情", async ({ page }) => {
      await page.getByTestId("timeline-item-beta-msg-1").click({ button: "right" });
      await page.getByTestId("inspect-raw-beta-msg-1").click();
      const dialog = page.getByTestId("raw-inspector-drawer");
      for (const label of ["来源缺失", "已裁剪", "已精简", "写入缺口"]) {
        await expect(dialog).toContainText(label);
      }
      const detail = page.getByTestId("history-detail").first();
      await detail.getByText("读取详情").click();
      await expect(detail).toContainText("<script>");
      await expect(detail.getByTestId("detail-status")).toHaveAttribute("data-status","available");
      await detail.getByText("加载下一段").click();
      await expect(detail).toContainText("alert(1)</script>");
      await expect(detail.getByTestId("detail-status")).toHaveAttribute("data-status","complete");
      await detail.getByText("上一段").click();
      await expect(detail.getByTestId("detail-window")).toHaveText("<script>");
      await expect(detail.locator("script")).toHaveCount(0);
      await page.getByRole("button", { name: "关闭协作区" }).click();
      await page.evaluate(() => window.__aurigaMockHost!.lagBetaHistory(false));
      for (const seq of [16, 17, 18, 19]) {
        await expect(page.getByTestId("timeline-item-beta-recovered-" + seq)).toHaveCount(1);
      }
      await bounds(page);
    });

    test("TSREF-004 单独切换缺口标记后不提交也不重订", async ({ page }) => {
      await page.evaluate(() => window.__aurigaMockHost!.lagBetaHistory(true));
      await expect(page.getByText(/历史存在缺口，订阅已暂停/).first()).toBeVisible();
      await expect(page.getByTestId("timeline-item-beta-recovered-19")).toHaveCount(0);
      expect(await page.evaluate(() => window.__aurigaMockHost!.betaSubscribed())).toBe(false);
      await bounds(page);
    });

    test("TSREF-004 主子各三页后暂停并从同一边界恢复", async ({page}) => {
      await select(page,"sess-alpha");
      await expandChild(page);
      const child = page.getByTestId("subagent-modal-timeline-sub-sec-1");
      await expect(child).toBeVisible();
      await page.evaluate(()=>window.__aurigaMockHost!.lagAlpha());
      const status = () => page.evaluate(()=>window.__aurigaMockHost!.alphaStatus());
      for (const scope of ["main","child"]) {
        await expect.poll(status).toMatchObject({paused:scope,subscribed:false});
        await expect(page.getByText(/正在继续补齐历史/).first()).toBeAttached();
        await expect(page.getByTestId("timeline-item-recover-206")).toHaveCount(0);
        await expect(child).not.toContainText("recovered-207");
        await page.evaluate(()=>window.__aurigaMockHost!.resumeAlpha());
      }
      await expect.poll(status).toMatchObject({subscribed:true,requests:[
        "main-0","main-1","main-2","main-3","main-4","main-5","child-0","child-1","child-2","child-3",
      ]});
      await expect(child).toContainText("recovered-210");
      await expect(page.getByTestId("timeline-item-recover-206")).toHaveCount(1);
      await bounds(page);
    });

    for (const reopen of [false, true]) test("VQA-01 首读被恢复打断后可重试或重开 " + reopen, async ({page}) => {
      await select(page, "sess-alpha");
      await page.evaluate(() => window.__aurigaMockHost!.holdFirstChild());
      const open = page.getByTestId("subagent-toggle-sub-sec-1");
      if (!await open.isVisible()) await open.locator("..").locator("summary").click();
      await open.click();
      await expect(page.getByText("正在读取子代理历史…")).toBeVisible();
      await page.evaluate(() => window.__aurigaMockHost!.lagAlpha());
      const status = () => page.evaluate(() => window.__aurigaMockHost!.alphaStatus());
      for (const scope of ["main", "child"]) {
        await expect.poll(status).toMatchObject({ paused: scope });
        await page.evaluate(() => window.__aurigaMockHost!.resumeAlpha());
      }
      await expect.poll(status).toMatchObject({ subscribed: true });
      const child = page.getByTestId("subagent-modal-timeline-sub-sec-1");
      await expect(child).toContainText("recovered-210");
      if (reopen) {
        await page.getByRole("button", { name: "关闭协作区" }).click();
        await expandChild(page);
      } else {
        await page.getByTestId("subagent-modal-load-more").click();
      }
      await expect(child).toContainText("初始消息");
      await page.evaluate(() => window.__aurigaMockHost!.releaseFirstChild());
      await expect(child).not.toContainText("已失效的首读");
      await expect(child).toContainText("recovered-210");
    });

    test("TSREF-004 切换至新代后拒收上次迟到的第4页",async ({page})=>{
      await select(page,"sess-alpha");
      await expandChild(page);
      await page.evaluate(()=>window.__aurigaMockHost!.lagAlpha());
      await expect.poll(()=>page.evaluate(()=>window.__aurigaMockHost!.alphaStatus().paused)).toBe("main");
      await page.keyboard.press("Escape");
      await select(page,"sess-beta");
      await page.evaluate(()=>{
        const host=window.__aurigaMockHost!;
        const sessions=host.getSessionsSummary();
        sessions.find(s=>s.sessionId==="sess-alpha")!.generation="gen-reset";
        host.setSessionsSummary(sessions);
      });
      await select(page,"sess-alpha");
      await expect.poll(()=>page.evaluate(()=>window.__aurigaMockHost!.alphaStatus().subscribed)).toBe(true);
      await page.evaluate(()=>window.__aurigaMockHost!.resumeAlpha());
      await expect(page.getByTestId("timeline-item-recover-206")).toHaveCount(0);
      expect(await page.evaluate(()=>window.__aurigaMockHost!.alphaStatus().requests)).toHaveLength(4);
    });

  });
}
