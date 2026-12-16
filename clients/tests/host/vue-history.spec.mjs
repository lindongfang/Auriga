// TSREF-008。沿用 45d15eef 的受控驱动和真实宿主，按 Vue 的四段正文窗口核对实际渲染。
import { Buffer } from "node:buffer";
import { expect } from "@playwright/test";
import { digest, test } from "./bridge.mjs";

const prompt = "browser-transcript-stream";
const bytes = 2 * 1024 * 1024;
const action = (where, name) => where.getByRole("button", { name, exact: true });
const timeline = (page, scope) => page.getByLabel(scope === "main" ? "消息时间线" : "子代理对话", { exact: true });
const marker = (scope, n) => "-" + scope + "-part-" + n;

function source(scope) {
  const body = Buffer.alloc(bytes, scope === "main" ? 65 : 66);
  body.write("海", 65535);
  body.write("middle-" + scope, 1024 * 1024);
  return body.toString("utf8");
}

async function openChild(page) {
  const panel = page.locator(".agent-browser");
  if (!await panel.isVisible()) await action(page, "子代理").click();
  if (!await timeline(page, "child").isVisible()) {
    const choices = panel.locator("button.agent");
    await expect(choices).toHaveCount(1);
    await choices.click();
  }
  await expect(timeline(page, "child")).toBeVisible();
}

async function stream(page, host, scope) {
  await host.seed(prompt);
  const child = scope === "child";
  const sub = child ? host.sub : null;
  const pages = () => host.pages.filter(p => (p.subagentSessionId ?? null) === sub);
  const find = () => pages()[0]?.items.find(item => item.kind === "assistant_message");
  if (child) await openChild(page);
  await expect.poll(() => find()?.details?.[0]?.rawBytes).toBe(bytes - 1);
  const previous = find();
  host.pages.length = 0;
  await host.reconnect();
  if (child) await openChild(page);
  await expect.poll(() => find()?.details?.[0]?.rawBytes).toBe(bytes);
  const item = find();
  expect(pages().length).toBe(1);
  expect(pages()[0].sessionId).toBe(host.session);
  expect(item.subagentSessionId ?? null).toBe(sub);
  expect(item.itemKey).toBe(previous.itemKey);
  expect(item.stamp.anchorSeq).toBe(previous.stamp.anchorSeq);
  expect(item.stamp.generation).toBe(host.generation);
  expect(item.isComplete).toBe(false);
  expect(item.details[0].field).toBe("message");
  expect(item.details[0].revision).not.toBe(previous.details[0].revision);
  expect(Buffer.byteLength(item.text)).toBeLessThanOrEqual(1024);
  expect(item.text.includes("middle-")).toBe(false);
  expect(host.reads.length).toBe(0);
  const list = timeline(page, scope);
  const row = list.locator("article").filter({ has: page.locator(".msg-agent-body .prose") }).first();
  const detail = row.getByLabel("正文详情", { exact: true });
  const inspector = page.locator(".inspect-json");
  await expect(detail).toContainText("正文预览");
  await expect(detail).toContainText(bytes + " 字节");
  if (!child) {
    await row.press("Shift+F10");
    await action(row, "检查消息数据").press("Enter");
    await expect(inspector).toBeVisible();
  }
  const context = { host, scope, sub, item, list, row, detail, inspector, revision: item.details[0].revision };
  await checkPreview(context);
  expect(host.reads.length).toBe(0);
  return context;
}

async function checkPreview({ row, detail, item, revision, inspector, sub }) {
  await expect(action(detail, "展开正文")).toBeEnabled();
  await expect(detail.getByLabel("正文原文")).toHaveCount(0);
  // Markdown 将预览省略标记两边的换行渲染为 br，按页面实际行分隔逐字比对。
  await expect.poll(async () => await row.locator(".msg-agent-body .prose").innerText() === item.text).toBe(true);
  // 子代理只读视图不提供原始数据菜单，修订从实际出站的首段请求复核。
  if (sub !== null) return;
  await expect.poll(async () => {
    const current = JSON.parse(await inspector.textContent());
    return current.itemKey === item.itemKey && current.anchorSeq === item.stamp.anchorSeq &&
      current.text === item.text && current.isComplete === false && current.subagentSessionId == null &&
      current.details?.[0]?.revision === revision &&
      [current.anchorSeq, current.lastItemEventSeq, 0].join("-") === revision;
  }).toBe(true);
}

function verifyTarget({ host, sub, item, revision }, read) {
  expect(read.sessionId).toBe(host.session);
  expect(read.generation).toBe(host.generation);
  expect(read.subagentSessionId ?? null).toBe(sub);
  expect(read.itemKey).toBe(item.itemKey);
  expect(read.field).toBe("message");
  expect(read.revision).toBe(revision);
}

async function begin(ctx, label = "展开正文") {
  const { host, detail } = ctx;
  const start = host.reads.length;
  await action(detail, label).click();
  await expect(detail).toContainText("已读 65535");
  expect(host.reads.length).toBe(start + 1);
  const first = host.reads[start];
  verifyTarget(ctx, first);
  expect([first.offset, first.size, first.next]).toEqual([0, 65535, 65535]);
}

async function pending(ctx, count) {
  await begin(ctx);
  const { host, detail } = ctx;
  await action(detail, "继续读取").click();
  await expect.poll(() => host.delayed.length + host.held.length).toBe(count);
  await expect(action(detail, "取消读取")).toBeVisible();
  await expect(detail).toContainText("已读 65535");
  const call = host.calls.filter(c => c.action === "history_detail").at(-1);
  verifyTarget(ctx, call.payload);
  expect(call.payload.offset).toBe(65535);
  return call.requestId;
}

async function append(ctx, n) {
  const { host, scope, item, sub, detail } = ctx;
  host.signal("go-" + n);
  const changed = channel => host.events.filter(event => event.type === "stream_delta" &&
    event.frame.delta.textDelta === marker(channel, n));
  await expect.poll(() => ["main", "child"].map(name => changed(name).length)).toEqual([1, 1]);
  const frame = changed(scope)[0].frame;
  expect(frame.streamId).toBe(host.session);
  expect(frame.stamp.generation).toBe(host.generation);
  expect(frame.stamp.anchorSeq).toBe(item.stamp.anchorSeq);
  expect(frame.delta.itemKey).toBe(item.itemKey);
  expect(frame.delta.subagentSessionId ?? null).toBe(sub);
  expect(frame.delta.isComplete).toBe(false);
  expect(frame.mergeMode).toBe("append");
  const revision = [frame.stamp.anchorSeq, frame.stamp.eventSeq, 0].join("-");
  expect(revision).not.toBe(ctx.revision);
  ctx.revision = revision;
  await host.flush();
  await expect(detail).toContainText("总长度未知");
  await checkPreview(ctx);
}

async function late(ctx, requestId, stale = false) {
  const { host, row } = ctx;
  const snapshot = async () => digest(await row.evaluate(el => el.outerHTML));
  const before = await snapshot();
  const requests = () => host.calls.filter(c => c.action === "history_detail").length;
  const sent = requests();
  const delivered = host.delivered;
  expect(host.held[0]?.requestId).toBe(requestId);
  await host.release(0, stale ? "stale" : undefined);
  expect(host.delivered).toBe(delivered + 1);
  expect(await snapshot()).toBe(before);
  expect(requests()).toBe(sent);
}

async function complete(ctx, expected) {
  const { detail, host, scope, revision } = ctx;
  // 只采集模板实际渲染出的独立段。旧段会被 Vue 回收，最终四段和宿主回复都不能代替全文。
  const capture = await detail.evaluateHandle(el => {
    const seen = new WeakSet();
    const chunks = [];
    let peak = 0;
    const collect = () => {
      const spans = el.querySelectorAll("pre > span");
      peak = Math.max(peak, spans.length);
      for (const span of spans) {
        if (seen.has(span)) continue;
        seen.add(span);
        chunks.push(span.textContent);
      }
    };
    const watch = new globalThis.MutationObserver(collect);
    watch.observe(el, { childList: true, subtree: true });
    collect();
    return () => {
      collect();
      watch.disconnect();
      return { peak, chunks };
    };
  });
  try {
    await action(detail, "完整展开").click();
    const total = Buffer.byteLength(expected);
    await expect(detail.locator(".progress")).toHaveText("读取完成 · " + total + " 字节", { timeout: 30000 });
    await expect(action(detail, "取消读取")).toHaveCount(0);
    await expect(action(detail, "上一段")).toBeEnabled();
    const { peak, chunks } = await capture.evaluate(finish => finish());
    expect(peak).toBe(4);
    const reads = host.reads.filter(read => read.revision === revision);
    expect(reads.length).toBeGreaterThanOrEqual(32);
    expect(chunks.length).toBe(reads.length);
    let offset = 0;
    for (const [i, read] of reads.entries()) {
      verifyTarget(ctx, read);
      expect(read.offset).toBe(offset);
      expect(read.size).toBeGreaterThan(0);
      expect(read.size).toBeLessThanOrEqual(65536);
      expect(Buffer.byteLength(chunks[i])).toBe(read.size);
      offset += read.size;
      expect(read.next).toBe(offset === total ? null : offset);
    }
    expect(offset).toBe(total);
    const actual = chunks.join("");
    expect(Buffer.from(actual).equals(Buffer.from(expected)), "页面逐段拼接的原文必须逐字节相等").toBe(true);
    for (const token of ["海", "middle-" + scope, ...[1, 2, 3].map(n => marker(scope, n))]) {
      expect(actual.split(token).length - 1).toBe(Number(expected.includes(token)));
    }
    expect(actual.includes("middle-" + (scope === "main" ? "child" : "main"))).toBe(false);
  } finally { await capture.dispose(); }
}

function verifyEnd(host) {
  expect(host.delivered).toBe(3);
  expect(host.held.length + host.delayed.length).toBe(0);
  expect(host.writes().length).toBe(0);
  expect(host.driver()).toEqual([digest(prompt)]);
}

for (const scope of ["main", "child"]) {
  for (const stale of [false, true]) {
    test("TSREF-008 " + scope + (stale ? " 迟到的宿主拒绝" : " 迟到的真实成功"), async ({ host, page }) => {
      const ctx = await stream(page, host, scope);
      host.hold = request => request.offset === 65535;
      if (stale) host.defer = host.hold;
      const old = [];
      let expected = source(scope);
      for (const n of [1, 2, 3]) {
        if (n < 3) old.push(await pending(ctx, n));
        else await begin(ctx);
        await append(ctx, n);
        expected += marker(scope, n);
        if (stale && n < 3) {
          // 仅延迟上行，追加落库后由真实宿主裁决旧修订。
          const delayed = host.delayed.shift();
          expect(delayed.requestId).toBe(old[n - 1]);
          host.forward(delayed);
          await expect.poll(() => host.held.length).toBe(n);
          expect(host.held[n - 1].outcome.status).toBe("err");
        }
      }
      host.defer = undefined;
      const current = await pending(ctx, 3);
      await late(ctx, old[0], stale);
      host.hold = undefined;
      expect(host.held[1].requestId).toBe(current);
      await host.release(1);
      await expect(ctx.detail).toContainText("已读 131071");
      await complete(ctx, expected);
      await late(ctx, old[1], stale);
      verifyEnd(host);
    });
  }

  test("TSREF-008 " + scope + " 原修订取消、重试、短消息追加和整条替换", async ({ host, page }) => {
    const ctx = await stream(page, host, scope);
    const { detail, row, list } = ctx;
    const holdFirst = async label => {
      await action(detail, label).click();
      await expect.poll(() => host.held.length).toBe(1);
      verifyTarget(ctx, host.reads.at(-1));
      expect(host.reads.at(-1).offset).toBe(0);
      return host.held[0].requestId;
    };
    host.hold = () => true;
    const cancelled = await holdFirst("展开正文");
    await action(detail, "取消读取").click();
    await expect(detail).toContainText("已取消读取");
    await late(ctx, cancelled);
    await holdFirst("重试");
    await host.release(0, "error");
    await expect(detail).toContainText("原文传输失败");
    expect(host.reads.map(read => read.offset)).toEqual([0, 0]);
    host.hold = undefined;
    host.reads.length = 0;
    await begin(ctx, "重试");
    await complete(ctx, source(scope));
    host.signal("replace");
    await append(ctx, 1);
    await expect(list.locator("article").filter({ hasText: "short-" + scope + "-tail" })).toHaveCount(1);
    host.hold = () => true;
    const replaced = await holdFirst("展开正文");
    host.signal("go-2");
    await expect(detail).toHaveCount(0);
    await expect(row.locator(".msg-agent-body .prose")).toHaveText("replacement-" + scope);
    await late(ctx, replaced);
    verifyEnd(host);
  });
}
