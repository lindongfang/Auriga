import { expect, test, type Page } from "@playwright/test";
import { install, original, verifyReads, verifyBody, type Scope } from "../transcript-fixture.js";

const drawer = (page: Page) => page.getByTestId("raw-inspector-drawer");
const detail = (page: Page) => drawer(page).getByTestId("history-detail");
const projection = async (page: Page) => JSON.parse(await page.getByTestId("raw-inspector-json").innerText());
const stats = (page: Page) => page.evaluate(() => window.longReply.stats());
async function open(page: Page, scope: Scope) {
  await page.goto("/?multinode=1");
  await expect(page.getByTestId("composer-input")).toBeVisible();
  await page.getByTestId("sidebar-session-select-sess-alpha").click();
  const subscriptions = () => page.evaluate(() => window.__aurigaMockHost!.getFrameTrace()
    .filter(t => t === "subscribe:cursor_stream:sess-alpha").length);
  await expect.poll(subscriptions).toBeGreaterThan(0);
  if (scope === "child") {
    await page.getByTestId("subagent-toggle-sub-sec-1").click();
    await expect(page.getByTestId("subagent-modal-load-more")).toBeVisible();
  }
  const before = await subscriptions();
  await page.evaluate(install);
  await page.evaluate(() => {
    const host = window.__aurigaMockHost!;
    host.setNextReconnectOutcome({ok:true});
    host.triggerHostDisconnect("offline");
  });
  await page.getByTestId("composer-reconnect-btn").dispatchEvent("click");
  await expect.poll(subscriptions).toBe(before + 1);
  expect(await page.evaluate(() => window.__aurigaMockHost!.getReconnectHostCalls())).toBe(1);
  if (scope === "child") {
    if (!await page.getByTestId("subagent-modal-timeline-sub-sec-1").isVisible()) {
      await page.getByTestId("subagent-toggle-sub-sec-1").click();
    }
    if (await page.getByTestId("subagent-modal-load-more").isVisible()) {
      await page.getByTestId("subagent-modal-load-more").click();
    }
  }
  await expect(page.getByTestId("timeline-item-long-" + scope)).toContainText("正文预览");
  await page.getByTestId("timeline-item-long-" + scope).click({button:"right"});
  await page.getByTestId("inspect-raw-long-" + scope).click();
  const item = await projection(page);
  expect(item.text).toBe(original(scope).slice(0,4096));
  expect(item.isComplete).toBe(false);
  expect((await stats(page)).calls).toEqual([]);
  await expect(detail(page)).toContainText("可续读");
  await expect(detail(page)).toHaveAttribute("data-revision", scope === "child" ? "202-202-0" : "201-201-0");
  await expect(detail(page)).toHaveAttribute("data-next-offset", "0");
}

async function beginHeld(page: Page, expected: number) {
  await page.evaluate(() => window.longReply.hold());
  await detail(page).getByText(/^(读取详情|加载下一段)$/).click();
  await expect.poll(async () => (await stats(page)).pending).toBe(expected);
  await expect(detail(page)).toHaveAttribute("aria-busy","true");
}
async function release(page: Page, failed: boolean, stale: boolean) {
  const snapshot = () => drawer(page).evaluate(d => d.outerHTML);
  const before = await snapshot();
  const count = (await stats(page)).delivered.length;
  await page.evaluate(async failed => {
    window.longReply.release(failed);
    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  },failed);
  const log = (await stats(page)).delivered;
  expect(log.length).toBe(count+1);
  expect(log.at(-1)).toBe(failed ? "error" : "success");
  if (stale) expect((await snapshot()) === before).toBe(true);
}

async function complete(page: Page, scope: Scope, revision: string, expected: string, retries = 0) {
  await detail(page).getByText("完整展开").click();
  await expect(detail(page)).toHaveAttribute("data-next-offset","end",{timeout:20000});
  await expect(detail(page)).toHaveAttribute("aria-busy","false");
  const actual = await detail(page).getByTestId("detail-window").evaluate(async el => {
    const parts: string[] = [];
    for (let i = 0; i < 40; i++) {
      const visible = [...el.querySelectorAll<HTMLElement>("[data-segment]")];
      if (visible.length > 2 || visible.length === 0) throw Error("窗口段数异常");
      for (const segment of visible) {
        if (Number(segment.dataset.segment) === parts.length) parts.push(segment.textContent ?? "");
      }
      const count = Number(el.parentElement!.textContent!.match(/已读 (\d+) 段/)?.[1]);
      if (parts.length === count) break;
      el.scrollTop = el.scrollHeight;
      const last = visible.at(-1);
      for (let n = 0; n < 120 && last === el.lastElementChild; n++) {
        await new Promise(resolve => requestAnimationFrame(resolve));
      }
      if (last === el.lastElementChild) throw Error("滚动无进展 " + parts.length);
    }
    return parts.join("");
  });
  verifyBody(actual,expected,scope);
  await expect(detail(page).getByTestId("detail-status")).toHaveAttribute("data-status","complete");
  const log = await stats(page);
  expect(log.calls.slice(0,retries).every(c => c.offset === 0 && c.revision === revision)).toBe(true);
  const reads = log.calls.slice(retries).filter(c => c.revision === revision);
  const firstPass = reads.slice(0, reads.findIndex(c => c.next === null) + 1);
  verifyReads({...log,calls:firstPass},scope,revision,expected);
  expect(reads.length).toBeGreaterThan(firstPass.length);
  for (const read of reads.slice(firstPass.length)) expect(read).toEqual(firstPass[read.offset / 65536]);
  const nodeIds = await page.evaluate(() => window.__aurigaMockHost!.getCommandCalls()
    .filter(call => call.action === "history_detail").map(call => call.nodeId));
  expect(nodeIds.length).toBe(log.calls.length);
  expect(new Set(nodeIds)).toEqual(new Set(["auriga-preview"]));
}
for (const scope of ["main","child"] as const) {
  const other = scope === "main" ? "child" : "main";
  for (const fail of [false,true]) {
    test("TSREF-008 " + scope + " 旧修订迟到" + (fail ? "失败" : "成功"), async ({page}) => {
      test.setTimeout(90000);
      await open(page,scope);
      const initial = await projection(page);
      const preview = original(scope).slice(0,4096);
      let expected = original(scope);
      let revision = "";
      for (const n of [1,2,3]) {
        if (n < 3) {
          await detail(page).getByText("读取详情").click();
          await expect(detail(page)).toHaveAttribute("data-next-offset","65536");
          await beginHeld(page,n);
        }
        await page.evaluate(({other,n}) => window.longReply.emit(other,n),{other,n});
        revision = await page.evaluate(({scope,n}) => window.longReply.emit(scope,n),{scope,n});
        expected += "-" + scope + "-part-" + n;
        await expect(detail(page)).toHaveAttribute("data-revision",revision);
        await expect(detail(page)).toHaveAttribute("data-next-offset","0");
        await expect(detail(page).getByText("读取详情")).toBeEnabled();
        await expect(detail(page).locator("pre")).toHaveCount(0);
        expect(await projection(page)).toMatchObject({
          itemKey:initial.itemKey, anchorSeq:initial.anchorSeq, lastItemEventSeq:204+2*n,
          text:preview, isComplete:false, subagentSessionId:initial.subagentSessionId,
        });
      }
      await detail(page).getByText("读取详情").click();
      await expect(detail(page)).toHaveAttribute("data-next-offset","65536");
      await beginHeld(page,3);
      await release(page,fail,true);
      await expect(detail(page)).toHaveAttribute("aria-busy","true");
      // 第二个旧请求仍在途；仅放行最新修订的下一段。
      await page.evaluate(() => window.longReply.resumeLatest());
      await expect(detail(page)).toHaveAttribute("data-next-offset","131072");
      await complete(page,scope,revision,expected);
      await release(page,fail,true);
      expect((await stats(page)).pending).toBe(0);
    });
  }
  test("TSREF-008 "+scope+" 未追加的原修订", async ({page}) => {
    test.setTimeout(90000);
    await open(page,scope);
    await complete(page,scope,scope === "main" ? "201-201-0" : "202-202-0",original(scope));
  });

  test("TSREF-008 "+scope+" 原修订、失败重试、短消息、完整替换", async ({page}) => {
    test.setTimeout(90000);
    await open(page,scope);
    await page.evaluate(() => window.longReply.hold());
    await detail(page).getByText("完整展开").click();
    await expect.poll(async () => (await stats(page)).pending).toBe(1);
    await detail(page).getByText("取消展开").click();
    await release(page,false,true);
    await beginHeld(page,1);
    await release(page,true,false);
    await expect(detail(page)).toContainText("读取失败");
    await detail(page).getByText("重试").click();
    await expect(detail(page)).toHaveAttribute("data-next-offset","65536");
    const revision = scope === "main" ? "201-201-0" : "202-202-0";
    await complete(page,scope,revision,original(scope),2);
    const windowEl = detail(page).getByTestId("detail-window");
    const backward = async () => {
      const first = await windowEl.locator("span").first().getAttribute("data-segment");
      await windowEl.evaluate(el => {el.scrollTop = 0;});
      await expect(windowEl.locator("span").first()).toHaveAttribute("data-segment",String(Number(first)-1));
    };
    for (let i=0;i<14;i++) await backward();
    await page.evaluate(() => window.longReply.hold());
    await windowEl.evaluate(el => {el.scrollTop = 0;});
    await expect.poll(async () => (await stats(page)).pending).toBe(1);
    await release(page,true,false);
    await expect(detail(page)).toContainText("读取失败");
    await detail(page).getByText("重试").click();
    await expect(windowEl.locator("span").first()).toHaveAttribute("data-segment","15");
    await expect(detail(page)).toHaveAttribute("data-next-offset","end");
    const savedWindow = await windowEl.textContent();
    await page.evaluate(scope => window.longReply.emit(scope,1,"short"),scope);
    await expect(page.getByTestId("timeline-item-short-"+scope)).toContainText("short-"+scope+"-part-1");
    expect(await windowEl.textContent() === savedWindow).toBe(true);
    await expect(detail(page)).toHaveAttribute("data-next-offset","end");
    await page.evaluate(scope => window.longReply.emit(scope,2),scope);
    await expect(detail(page)).toHaveAttribute("data-next-offset","0");
    await beginHeld(page,1);
    await page.evaluate(scope => window.longReply.emit(scope,3,"replace"),scope);
    await expect(detail(page)).toHaveCount(0);
    expect((await projection(page)).text).toBe("replacement");
    await release(page,false,true);
  });
}
