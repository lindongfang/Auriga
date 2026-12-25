import { expect, test, type Page } from "@playwright/test";

export const sample = {
  visible: "sample-display-171",
  link: "https://example.invalid/display-172",
  draft: "sample-draft-173",
  refused: "sample-refused-174",
};
export const markdown = sample.visible + " [资料](" + sample.link + ")";

type Call = { nodeId?: string; action: string; payload: unknown };

export async function observeDisplay(page: Page, baseURL: string | undefined) {
  if (!baseURL) throw Error("缺少本地测试入口");
  const origin = new URL(baseURL).origin;
  const marked = (value: string) => Object.values(sample).some(s => value.includes(s));
  let consoleHits = 0, errors = 0, outsideRequests = 0, markedRequests = 0, popups = 0;
  page.on("console", msg => { if (marked(msg.text())) consoleHits++; });
  page.on("pageerror", () => { errors++; });
  page.on("popup", popup => { popups++; void popup.close(); });
  await page.context().route("**/*", route => {
    const req = route.request();
    const local = new URL(req.url()).origin === origin && req.method() === "GET";
    const hit = marked(req.url()) || marked(req.postData() ?? "") || marked(JSON.stringify(req.headers()));
    if (hit) markedRequests++;
    if (!local) outsideRequests++;
    return local && !hit ? route.continue() : route.fulfill({ status: 204 });
  });

  return async (node: string, session: string) => {
    const counts = await page.evaluate(({ tag, node, session }) => {
      const marked = (value: string) => Object.values(tag).some(s => value.includes(s));
      const w = window as typeof window & { displayCalls?: () => readonly Call[] };
      if (!w.displayCalls) throw Error("缺少测试端命令记录");
      const calls = w.displayCalls();
      let selectedCommands = 0, otherHits = 0;
      for (const c of calls) {
        const p = c.payload as { sessionId?: string; text?: string } | null;
        if (c.nodeId === node && c.action === "session_prompt" && p?.sessionId === session && p.text === tag.draft) {
          selectedCommands++;
          if (marked(JSON.stringify({ ...p, text: "" }))) otherHits++;
        } else if (marked(JSON.stringify(c))) otherHits++;
      }
      const notices = document.querySelectorAll('[role="alert"], [role="status"], .dock-status, .copy-toast');
      return {
        selected: Number(document.body.innerText.includes(tag.visible)),
        links: Array.from(document.links).filter(a => a.href === tag.link).length,
        deniedDom: Number(document.documentElement.outerHTML.includes(tag.refused)),
        notices: Array.from(notices).filter(el => marked(el.textContent ?? "")).length,
        storage: [localStorage, sessionStorage].filter(s => marked(JSON.stringify(s))).length,
        prompts: calls.filter(c => c.action === "session_prompt").length,
        selectedCommands, otherHits,
      };
    }, { tag: sample, node, session });
    // 先离开合成页面，避免失败时产生包含样本的页面上下文。附件只保留分类计数。
    await page.goto("about:blank");
    const report = { ...counts, consoleHits, errors, outsideRequests, markedRequests, popups };
    const body = JSON.stringify(report);
    expect(marked(body)).toBe(false);
    await test.info().attach("display-counts", { body, contentType: "application/json" });
    expect(report).toEqual({
      selected: 1, links: 1, deniedDom: 0, notices: 0, storage: 0, prompts: 1,
      selectedCommands: 1, otherHits: 0, consoleHits: 0, errors: 0, outsideRequests: 0, markedRequests: 0, popups: 0,
    });
  };
}
