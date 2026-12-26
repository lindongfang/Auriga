// VTLM-009。真实宿主生成每轮一问一答的普通历史，页面只经已有桌面桥读取。
import { expect } from "@playwright/test";
import { digest, test } from "./bridge.mjs";

const title = "viewport-history";
const side = "viewport-side";
const turn = i => "viewport-turn-" + String(i).padStart(2, "0");
const button = (page, name) => page.getByRole("button", { name, exact: true });
const reader = page => page.getByLabel("消息时间线", { exact: true });
const users = page => reader(page).locator("article .msg-bubble.user .body");

async function append(host, sessionId, text) {
  const ack = await host.command("session_prompt", { sessionId, text, attachmentBlobIds: [] });
  expect(ack.sessionId).toBe(sessionId);
  expect(ack.runId).toMatch(/\S/);
  await expect.poll(async () => {
    const { sessions } = await host.command("session_list", { includeArchived: false });
    return sessions.find(row => row.sessionId === sessionId)?.isRunning;
  }).toBe(false);
}

async function cold(page, host) {
  // seed 会主动跟随 browser。另建同节点的闲置会话，第一次点击前不预读它的历史。
  await host.seed(side);
  const { workspace } = await host.start;
  const { sessionId, generation } = await host.command("session_create", {
    workspacePath: workspace, harnessId: "codex", title,
  });
  expect(sessionId).not.toBe(host.session);
  const prompts = Array.from({ length: 12 }, (_, i) => turn(i));
  for (const text of prompts) await append(host, sessionId, text);
  await host.flush();
  expect(host.driver()).toEqual([side, ...prompts].map(digest));
  await expect.poll(() => host.summaries.at(-1)?.find(row => row.sessionId === sessionId)?.isRunning).toBe(false);
  await host.serial;
  const pages = () => host.pages.filter(p => p.sessionId === sessionId && p.subagentSessionId == null);
  const follows = () => host.events.filter(e => e.type === "subscribe" && e.target.streamId === sessionId);
  expect(pages().length).toBe(0);
  await button(page, title).click();
  await expect(users(page)).toHaveCount(10);
  expect(pages().length).toBe(1);
  const latest = pages()[0];
  expect(latest.generation).toBe(generation);
  expect(latest.hasWriteGap).toBe(false);
  expect([latest.firstTurn, latest.lastTurn]).toEqual([2, 11]);
  expect(latest.nextCursorTurn).toBe(1);
  expect(latest.items.filter(i => i.kind === "user_prompt").map(i => digest(i.text))).toEqual(prompts.slice(2).map(digest));
  expect(follows()).toHaveLength(0);
  expect(host.writes().length).toBe(0);
  await layout(page);
  return { sessionId, generation, prompts, pages, follows };
}

async function layout(page) {
  await page.evaluate(async () => {
    await globalThis.document.fonts.ready;
    for (let i = 0; i < 3; i++) await new Promise(resolve => globalThis.requestAnimationFrame(resolve));
  });
}

// 测文字本身而非可能跨越视口的整行。只返回轮号和相对几何量，测量不聚焦、定位或改写滚动位置。
async function positions(page) {
  return reader(page).evaluate(box => {
    const doc = box.ownerDocument;
    const bounds = box.getBoundingClientRect();
    const bodies = [...box.querySelectorAll("article .msg-bubble.user .body, article .msg-agent-body .prose")];
    function measure(el) {
      const walker = doc.createTreeWalker(el, globalThis.NodeFilter.SHOW_TEXT);
      let text = walker.nextNode();
      while (text && !text.data.trim()) text = walker.nextNode();
      if (!text) return null;
      const range = doc.createRange();
      range.selectNodeContents(text);
      const rect = range.getBoundingClientRect();
      if (!rect.width || !rect.height) return null;
      const top = rect.top - bounds.top;
      const below = rect.bottom - bounds.bottom;
      const hit = doc.elementFromPoint(rect.left + rect.width / 2, rect.top + rect.height / 2);
      return { top, below, visible: top >= 0 && below <= 0 && el.contains(hit) };
    }
    const rows = [];
    for (const [i, body] of bodies.entries()) {
      const match = /^viewport-turn-(\d+)$/.exec(body.textContent);
      if (!match) continue;
      const reply = bodies[i + 1];
      rows.push({ turn: Number(match[1]), prompt: measure(body),
        reply: reply?.matches(".prose") && reply.textContent === "accepted" ? measure(reply) : null });
    }
    return { rows, scroll: box.scrollTop, overflow: box.scrollHeight - box.clientHeight };
  });
}

async function latestVisible(page, n) {
  await expect.poll(async () => (await positions(page)).rows.at(-1)?.reply?.below).toBeLessThanOrEqual(0);
  await layout(page);
  const view = await positions(page);
  expect(view.overflow).toBeGreaterThan(0);
  expect(view.rows.at(-1)).toMatchObject({ turn: n, prompt: { visible: true }, reply: { visible: true } });
}

async function wheel(page, delta) {
  const box = await reader(page).boundingBox();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.wheel(0, delta);
}

async function expectAnchor(page, anchor) {
  await layout(page);
  const row = (await positions(page)).rows.find(row => row.turn === anchor.turn);
  expect(row?.prompt?.visible).toBe(true);
  expect(Math.abs(row.prompt.top - anchor.prompt.top)).toBeLessThanOrEqual(1);
}

async function switchBack(page, anchor) {
  await button(page, "browser").click();
  await expect(users(page)).toHaveCount(1);
  await expect.poll(async () => await users(page).textContent() === side).toBe(true);
  await button(page, title).click();
  await expect.poll(async () => (await positions(page)).rows.some(row => row.turn === anchor.turn)).toBe(true);
  await expectAnchor(page, anchor);
}

test("VTLM-009 空闲会话冷开最新十轮，末轮问答正文在阅读区内", async ({ page, host }) => {
  await cold(page, host);
  await latestVisible(page, 11);
});

test("VTLM-009 主动回看、前插旧页及切回普通快照保持同一轮正文位置", async ({ page, host }) => {
  const { pages, generation, follows } = await cold(page, host);
  const earlier = button(page, "加载更早消息");
  await wheel(page, -5000);
  await expect(earlier).toBeInViewport({ ratio: 1 });
  await layout(page);
  const before = await positions(page);
  expect(before.scroll).toBe(0);
  const anchor = before.rows[0];
  expect(anchor).toMatchObject({ turn: 2, prompt: { visible: true } });
  await earlier.click();
  await expect(users(page)).toHaveCount(12);
  expect(pages().length).toBe(2);
  expect(pages()[1].generation).toBe(generation);
  expect([pages()[1].firstTurn, pages()[1].lastTurn, pages()[1].nextCursorTurn ?? null]).toEqual([0, 1, null]);
  await expectAnchor(page, anchor);
  await wheel(page, 320);
  await expect.poll(async () => (await positions(page)).rows.find(row => row.prompt?.visible)?.turn).toBeGreaterThan(2);
  await layout(page);
  const middle = (await positions(page)).rows.find(row => row.prompt?.visible);
  expect(middle.turn).toBeLessThan(10);
  await switchBack(page, middle);
  expect(follows()).toHaveLength(0);
  expect(host.writes().length).toBe(0);
});

test("VTLM-009 跟随中回看、切回、回到最新后继续跟底", async ({ page, host }) => {
  const { sessionId, prompts, follows } = await cold(page, host);
  await button(page, "工作区详情").click();
  await button(page, "跟随").click();
  await page.keyboard.press("Escape");
  await expect.poll(() => follows().length).toBe(1);
  await wheel(page, -5000);
  await expect(button(page, "加载更早消息")).toBeInViewport({ ratio: 1 });
  await wheel(page, 320);
  await expect.poll(async () => (await positions(page)).scroll).toBeGreaterThan(0);
  await layout(page);
  const anchor = (await positions(page)).rows.find(row => row.prompt?.visible);
  expect(anchor.turn).toBeGreaterThan(2);
  expect(anchor.turn).toBeLessThan(10);
  await append(host, sessionId, turn(12));
  await expect(users(page)).toHaveCount(11);
  await expectAnchor(page, anchor);
  await switchBack(page, anchor);
  await button(page, "回到最新").click();
  await latestVisible(page, 12);
  await page.getByLabel("消息正文", { exact: true }).fill(turn(13));
  await button(page, "发送").click();
  await expect(users(page)).toHaveCount(12);
  await latestVisible(page, 13);
  expect(follows()).toHaveLength(1);
  expect(host.writes().map(c => [c.action, c.payload.sessionId])).toEqual([["session_prompt", sessionId]]);
  expect(host.driver()).toEqual([side, ...prompts, turn(12), turn(13)].map(digest));
});
