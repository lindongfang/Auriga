// 定向适配 45d15eef 的 clients/tests/host/transcript.spec.ts（TSREF-009/010）和 edit-fixture.ts。
// Vue 候选 + 测试进程中的 HeadlessHost + 合成驱动。仅畸形分段组会改动已返回的真实响应。
import { Buffer } from "node:buffer";
import { expect } from "@playwright/test";
import { MAX_CONTROL_FRAME_BYTES } from "@auriga/contract-client";
import { test, digest } from "./bridge.mjs";

const original = "  " + "a".repeat(65532) + "🌕原文中段" + "z".repeat(66666) + "  ";
const button = (scope, name) => scope.getByRole("button", { name, exact: true });
const timeline = page => page.getByLabel("消息时间线", { exact: true });
const writes = host => host.writes().map(call => call.action);
const same = (left, right) => Buffer.from(left).equals(Buffer.from(right));

function verifyReadChain(host, item, text) {
  const ref = item.details.find(detail => detail.field === "message");
  const size = Buffer.byteLength(text);
  expect(ref.rawBytes).toBe(size);
  let offset = 0;
  for (const read of host.reads) {
    expect(read.sessionId).toBe(host.session);
    expect(read.generation).toBe(item.stamp.generation);
    expect(read.subagentSessionId ?? null).toBeNull();
    expect(read.itemKey).toBe(item.itemKey);
    expect(read.field).toBe(ref.field);
    expect(read.revision).toBe(ref.revision);
    expect(read.offset).toBe(offset);
    expect(read.size).toBeGreaterThan(0);
    expect(read.size).toBeLessThanOrEqual(65536);
    offset += read.size;
    expect(read.next).toBe(offset === size ? null : offset);
  }
  expect(offset).toBe(size);
}

async function openEdit(page, host, source = original) {
  await host.seed(source);
  host.pages.length = 0;
  await host.reconnect();
  const root = host.pages.find(p => p.sessionId === host.session && p.subagentSessionId == null);
  expect(root.generation).toBe(host.generation);
  const item = root.items.find(i => i.kind === "user_prompt");
  expect(item.turnIndex).toBe(0);
  const row = timeline(page).getByRole("article").filter({ has: button(page, "重新编辑") });
  await expect(row).toHaveCount(1);
  if (source === original) {
    expect(item.details.find(d => d.field === "message").rawBytes).toBe(Buffer.byteLength(source));
    expect(Buffer.byteLength(item.text)).toBeLessThanOrEqual(1024);
    expect(item.text.includes("原文中段")).toBe(false);
    expect(await row.locator(".msg-bubble .body").textContent() === item.text).toBe(true);
  }
  expect(host.reads.length).toBe(0);
  const dialog = page.getByRole("dialog", { name: "重新编辑消息" });
  const area = dialog.getByLabel("编辑正文", { exact: true });
  const start = () => button(row, "重新编辑").click();
  const change = value => area.evaluate((el, text) => {
    el.value = text;
    el.dispatchEvent(new globalThis.Event("input", { bubbles: true }));
  }, value);
  const next = async () => {
    await button(dialog, "下一步").click();
    await expect(dialog).toContainText("磁盘文件保持不变");
    await expect(dialog).toContainText("只重发新正文");
    expect(writes(host)).toEqual([]);
  };
  const confirm = () => button(dialog, "确认重新发送").click();
  return { row, dialog, area, item, start, change, next, confirm };
}

async function sent(host, source, text) {
  await expect.poll(() => writes(host)).toEqual(["session_revert", "session_prompt"]);
  const [revert, prompt] = host.writes();
  expect(revert.payload).toEqual({ sessionId: host.session, beforeTurnIndex: 0 });
  expect(prompt.requestId).not.toBe(revert.requestId);
  expect(prompt.payload.sessionId).toBe(host.session);
  expect(prompt.payload.attachmentBlobIds).toEqual([]);
  expect(same(prompt.payload.text, text)).toBe(true);
  await expect.poll(() => host.driver()).toEqual([digest(source), "revert", digest(text)]);
  const outcome = call => host.events.find(e => e.requestId === call.requestId)?.outcome?.response?.data;
  const ack = outcome(revert);
  expect(ack.sessionId).toBe(host.session);
  expect(ack.revertedToTurnIndex).toBe(0);
  expect(ack.filesystemUnchanged).toBe(true);
  expect(ack.generation).toMatch(/\S/);
  expect(ack.generation).not.toBe(host.generation);
  await expect.poll(() => outcome(prompt)?.sessionId).toBe(host.session);
  expect(outcome(prompt).runId).toMatch(/\S/);
  return { prompt, generation: ack.generation };
}

test("TSREF-009 跨段读取原文、取消二次确认后重新编辑并发送", async ({ page, host }) => {
  const { area, start, next, confirm, change, item, dialog } = await openEdit(page, host);
  host.hold = read => read.offset === 0 || read.next === null;
  await start();
  // 首段避开跨越 64 KiB 的四字节字符，最后一段从 65534 + 65536 开始。
  for (const offset of [0, 131070]) {
    await expect.poll(() => host.held.length).toBe(1);
    expect(host.reads.at(-1).offset).toBe(offset);
    await expect(area).toHaveCount(0);
    expect(writes(host)).toEqual([]);
    await host.release();
  }
  expect(same(await area.inputValue(), original)).toBe(true);
  verifyReadChain(host, item, original);
  const text = original.replace("原文中段", "新正文");
  await change(text);
  await next();
  await button(dialog, "返回编辑").click();
  expect(same(await area.inputValue(), text)).toBe(true);
  await button(dialog, "取消").click();
  await expect(dialog).toHaveCount(0);
  expect(writes(host)).toEqual([]);
  host.hold = undefined;
  host.reads.length = 0;
  await start();
  expect(same(await area.inputValue(), original)).toBe(true);
  verifyReadChain(host, item, original);
  await change(text);
  await next();
  await confirm();
  await sent(host, original, text);
});

test("TSREF-009 真实短消息直接编辑", async ({ page, host }) => {
  const source = "short message";
  const { area, start, next, confirm } = await openEdit(page, host, source);
  await start();
  expect(same(await area.inputValue(), source)).toBe(true);
  expect(host.reads.length).toBe(0);
  await next();
  await confirm();
  await sent(host, source, source);
});

test("TSREF-009 驱动拒绝回退时不得发送", async ({ page, host }) => {
  const { start, next, confirm } = await openEdit(page, host);
  host.signal("reject");
  await start();
  await next();
  await confirm();
  await expect(page.getByRole("status").filter({ hasText: /回退被拒绝|回退结果未知/ })).toBeVisible();
  expect(host.driver()).toEqual([digest(original), "revert"]);
  expect(writes(host)).toEqual(["session_revert"]);
});

test("TSREF-009 正常首段之后注入读取错误或损坏分段", async ({ page, host }) => {
  const { area, row, start } = await openEdit(page, host);
  const faults = ["error", "missing", "repeat", "jump", "partial", "invalid", "truncated"];
  for (const fault of faults) {
    host.hold = read => fault === "truncated" ? read.next === null : read.offset === 65534;
    await start();
    await expect.poll(() => host.held.length).toBe(1);
    await host.release(0, fault === "error" ? "error" : data => {
      if (fault === "missing") data.nextOffset = null;
      if (fault === "repeat") data.nextOffset = 65534;
      if (fault === "jump") data.nextOffset++;
      if (fault === "partial") data.status = "truncated";
      if (fault === "invalid" || fault === "truncated") {
        const bytes = Buffer.from(data.dataBase64, "base64");
        if (fault === "invalid") bytes[0] = 255;
        else bytes[bytes.length - 1] = 240;
        data.dataBase64 = bytes.toString("base64");
      }
    });
    const message = fault === "error" ? "原文传输失败" : fault === "partial" ? "原文已裁剪" :
      ["invalid", "truncated"].includes(fault) ? "原文不是有效的 UTF-8 文本" : "原文分段或字节位置不一致";
    await expect(row.getByRole("status")).toContainText(message);
    await expect(area).toHaveCount(0);
    expect(writes(host)).toEqual([]);
  }
  expect(host.delivered).toBe(faults.length);
  expect(host.driver()).toEqual([digest(original)]);
});

function frameLength(sessionId, requestId, text) {
  return Buffer.byteLength(JSON.stringify({
    type: "command", requestId, command: { action: "session_prompt", payload: { sessionId, text, attachmentBlobIds: [] } },
  }));
}

async function rejected(page, host, text) {
  await expect(page.getByRole("status").filter({ hasText: "完整请求超过 256 KiB" })).toBeVisible();
  await page.getByText("查看上次编辑的正文", { exact: true }).click();
  const retained = page.getByLabel("保留的编辑正文");
  expect(same(await retained.inputValue(), text)).toBe(true);
  expect(writes(host)).toEqual([]);
  expect(host.driver()).toEqual([digest(original)]);
  await button(page, "清除这份副本").click();
  await expect(retained).toHaveCount(0);
}

test("TSREF-009 多字节字符与 JSON 转义按整帧预检", async ({ page, host }) => {
  const { area, start, next, confirm, change } = await openEdit(page, host);
  for (const text of ["中".repeat(90000), "🌕".repeat(66000), '"'.repeat(132000), "\\".repeat(132000)]) {
    await start();
    await expect(area).toBeVisible();
    expect(text.length).toBeLessThan(MAX_CONTROL_FRAME_BYTES);
    expect(frameLength(host.session, host.calls.at(-1).requestId, text)).toBeGreaterThan(MAX_CONTROL_FRAME_BYTES);
    await change(text);
    await next();
    await confirm();
    await rejected(page, host, text);
  }
});

const recoveryCalls = host => host.calls.filter(c => c.action === "session_history_page" && c.payload.targetSeq != null);
const freshInput = "fresh-turn-after-reset";
const markers = page => timeline(page).getByRole("article").filter({ hasText: "marker-during" });
const during = host => host.control.filter(frame =>
  frame.subscriptionId === "probe-during" && frame.frame?.delta?.textDelta === "marker-during");

async function running(host) {
  const result = await host.command("session_list", { includeArchived: false });
  return result.sessions.find(row => row.sessionId === host.session)?.isRunning;
}

async function waitForLag(host, generation, limit) {
  await expect.poll(() => host.attempts.length, { intervals: [20, 40, 50] }).toBeGreaterThanOrEqual(2);
  expect(host.attempts[1] - host.attempts[0]).toBeGreaterThanOrEqual(15);
  expect(host.waiting).toBeGreaterThan(0);
  const lag = host.events.find(e => e.type === "stream_lagged");
  expect(lag?.notice.generation).toBe(generation);
  const target = lag.notice.watermarkEventSeq;
  expect(target).toBe(1);
  const key = digest(lag.subscriptionId);
  const candidates = host.candidates.filter(c => "turn " + c.key === key && c.seq === target);
  // 当前候选使用 UUID，独立按订阅摘要和事件号取 Rust 最终封装、降级前长度。
  expect(candidates.map(c => c.bytes)).toEqual([limit + 200]);
  const related = host.events.filter(e => e.subscriptionId === lag.subscriptionId);
  expect(related.map(e => e.type)).toEqual(["subscribe", "stream_lagged", "subscription_closed"]);
  expect(related[2].reason).toBe("lagged");
  const requests = recoveryCalls(host);
  expect(requests.map(c => c.payload.targetSeq)).toEqual([target]);
  expect(requests[0].payload.sessionId).toBe(host.session);
  expect(requests[0].payload.generation).toBe(generation);
  expect(requests[0].payload.recoveryAfterSeq).toBe(0);
  expect(await running(host)).toBe(true);
  expect(host.subscriptions).toBe(3);
  expect(host.appliedAtSubscribe).toEqual([false, false, false]);
  return { target, requestId: requests[0].requestId, candidateBytes: candidates[0].bytes };
}

async function observeDuringWait(host, generation, target) {
  host.forward({
    type: "subscribe", subscriptionId: "probe-during",
    target: { kind: "cursor_stream", streamId: host.session, resumeCursor: { generation, lastEventSeq: target } },
  });
  const ack = await host.command("session_rename", { sessionId: host.session, title: "watch-side" });
  expect(ack.sessionId).toBe(host.session);
  await expect.poll(() => host.summaries.at(-1)?.some(row =>
    row.sessionId === host.session && row.title === "watch-side")).toBe(true);
  expect(host.subscriptions).toBe(3);
  host.signal("during");
  await expect.poll(() => during(host).length).toBe(1);
  expect(during(host)[0].frame.stamp.generation).toBe(generation);
  expect(host.subscriptions).toBe(3);
}

function recoveryPage(host, result, generation, target) {
  expect(result.sessionId).toBe(host.session);
  expect(result.generation).toBe(generation);
  expect(result.hasWriteGap).toBe(false);
  expect(result.boundarySeq).toBeGreaterThanOrEqual(target);
  expect(result.persistedWatermarkSeq).toBeGreaterThanOrEqual(result.boundarySeq);
  const seen = result.items.filter(item => item.text === "marker-during");
  expect(seen.length).toBe(1);
  expect(seen[0].stamp.eventSeq).toBe(during(host)[0].frame.stamp.eventSeq);
  expect(seen[0].stamp.eventSeq).toBeLessThanOrEqual(result.boundarySeq);
}

async function deliverStale(page, host, mode, generation, { target, requestId }) {
  host.holdRecovery = true;
  host.child.stdin.write("release\n");
  await expect.poll(() => Boolean(host.oldPage)).toBe(true);
  expect(host.oldPage.requestId).toBe(requestId);
  recoveryPage(host, host.oldPage.outcome.response.data, generation, target);
  expect(host.subscriptions).toBe(3);
  if (mode === "disconnect") {
    await host.wait("disconnected", "disconnect");
    await host.emit("host-disconnected", { reason: "test offline" });
    await expect(button(page, "重新连接宿主")).toBeVisible();
  } else {
    // 夹具独立回退并在新代输入不同正文。页面不应再次派发任何写命令。
    host.signal("after");
    await expect.poll(() => running(host)).toBe(false);
    const change = await host.command("session_revert", { sessionId: host.session, beforeTurnIndex: 0 });
    expect(change.sessionId).toBe(host.session);
    expect(change.generation).not.toBe(generation);
    await expect.poll(() => host.summaries.at(-1)?.find(row => row.sessionId === host.session)?.generation)
      .toBe(change.generation);
    await expect.poll(() => host.subscriptions).toBe(4);
    await expect(timeline(page).getByText("暂无历史消息", { exact: true })).toBeVisible();
    await expect(page.getByText("选择会话查看历史快照", { exact: true })).toHaveCount(0);
    expect(host.pages.filter(p => p.generation === change.generation)).toEqual([
      expect.objectContaining({ sessionId: host.session, boundarySeq: 0, persistedWatermarkSeq: 0,
        firstTurnComplete: true, lastTurnComplete: true, hasWriteGap: false, items: [] }),
    ]);
    const reads = host.calls.filter(c => c.payload?.generation === change.generation);
    expect(reads.map(c => c.action).sort()).toEqual(["session_history_page", "session_subagents_list"]);
    const sub = host.events.filter(e => e.type === "subscribe").at(-1);
    expect(sub.target.streamId).toBe(host.session);
    expect(sub.target.resumeCursor).toEqual({ generation: change.generation, lastEventSeq: 0 });
    expect(host.appliedAtSubscribe).toEqual([false, false, false, false]);
    const ack = await host.command("session_prompt", { sessionId: host.session, text: freshInput, attachmentBlobIds: [] });
    expect(ack.sessionId).toBe(host.session);
    await expect.poll(() => running(host)).toBe(false);
    await expect(timeline(page).getByText(freshInput, { exact: true })).toHaveCount(1);
    await expect(timeline(page).getByText("accepted", { exact: true })).toHaveCount(1);
    const received = host.events.filter(e => e.type === "stream_delta" && e.subscriptionId === sub.subscriptionId);
    expect(received.every(e => e.frame.stamp.generation === change.generation)).toBe(true);
    for (const expected of [freshInput, "accepted"]) {
      expect(received.filter(e => e.frame.delta.textDelta === expected)).toHaveLength(1);
    }
  }
  await expect(markers(page)).toHaveCount(0);
  await host.emit("server-frame", host.oldPage);
  await page.evaluate(() => new Promise(done =>
    globalThis.requestAnimationFrame(() => globalThis.requestAnimationFrame(done))));
  await expect(markers(page)).toHaveCount(0);
  if (mode === "generation") {
    await expect(timeline(page).getByText(freshInput, { exact: true })).toHaveCount(1);
    await expect(timeline(page).getByText("accepted", { exact: true })).toHaveCount(1);
  } else await expect(button(page, "重新连接宿主")).toBeVisible();
  expect(host.subscriptions).toBe(mode === "generation" ? 4 : 3);
}

async function verifyRecovered(page, host, generation, { target, requestId }, text) {
  host.child.stdin.write("release\n");
  await expect.poll(() => host.subscriptions).toBe(4);
  const sub = host.events.filter(e => e.type === "subscribe").at(-1);
  const recovery = host.pages.find(p => p.recoveryId);
  recoveryPage(host, recovery, generation, target);
  const received = host.events.findIndex(e => e.requestId === requestId && e.outcome?.response?.data?.recoveryId);
  expect(received).toBeGreaterThanOrEqual(0);
  expect(received).toBeLessThan(host.events.indexOf(sub));
  expect(host.appliedAtSubscribe).toEqual([false, false, false, true]);
  expect(sub.target.streamId).toBe(host.session);
  expect(sub.target.resumeCursor).toEqual({ generation, lastEventSeq: recovery.boundarySeq });
  await expect(timeline(page).getByText("marker-during", { exact: true })).toBeVisible();
  host.signal("after");
  await expect(timeline(page).getByText("marker-duringmarker-after", { exact: true })).toHaveCount(1);
  await expect(markers(page)).toHaveCount(1);
  const item = recovery.items.find(i => i.kind === "user_prompt");
  host.reads.length = 0;
  await button(timeline(page), "重新编辑").click();
  expect(same(await page.getByLabel("编辑正文", { exact: true }).inputValue(), text)).toBe(true);
  verifyReadChain(host, item, text);
  const deltas = host.events.filter(e => e.type === "stream_delta" && e.subscriptionId === sub.subscriptionId);
  expect(deltas.map(e => e.frame.delta.textDelta).filter(Boolean).map(digest)).toEqual([digest("marker-after")]);
  expect(host.events.some(e => e.frame?.delta?.textDelta === "marker-during")).toBe(false);
  expect(host.subscriptions).toBe(4);
}

for (const [diff, mode] of [
  [-6, "recover"], [-1, "recover"], [0, "recover"], [1, "reject"],
  [0, "timeout"], [0, "gap"], [0, "disconnect"], [0, "generation"],
]) {
  const limit = MAX_CONTROL_FRAME_BYTES + diff;
  test("TSREF-009 TSREF-010 真实帧大小边界 " + limit + " " + mode, async ({ page, host }) => {
    const { area, start, next, confirm, change } = await openEdit(page, host);
    await start();
    await expect(area).toBeVisible();
    const id = host.calls.at(-1).requestId;
    const prefix = '中🌕"\\'.repeat(20000);
    const text = prefix + "x".repeat(limit - frameLength(host.session, id, prefix));
    expect(frameLength(host.session, id, text)).toBe(limit);
    const ordered = ["recover", "disconnect", "generation"].includes(mode);
    host.pause = true;
    host.signal("staged");
    if (ordered) host.signal("ordered");
    await change(text);
    await next();
    await confirm();
    if (mode === "reject") {
      await rejected(page, host, text);
      return;
    }
    const { prompt, generation } = await sent(host, original, text);
    const frame = { type: "command", requestId: prompt.requestId,
      command: { action: prompt.action, payload: prompt.payload } };
    expect(Buffer.byteLength(JSON.stringify(frame))).toBe(limit);
    const lag = await waitForLag(host, generation, limit);
    if (ordered) await observeDuringWait(host, generation, lag.target);
    else host.signal("during");

    if (mode === "recover") {
      await verifyRecovered(page, host, generation, lag, text);
    } else if (mode === "disconnect" || mode === "generation") {
      await deliverStale(page, host, mode, generation, lag);
    } else if (mode === "timeout") {
      await expect(page.getByRole("alert").filter({ hasText: "等待历史提交超时" })).toBeVisible({ timeout: 7000 });
      expect(host.attempts.length).toBeLessThanOrEqual(15);
      host.child.stdin.write("release\n");
    } else {
      host.child.stdin.write("gap\n");
      await expect(page.getByRole("alert").filter({ hasText: /时间线同步中断|历史存在写入缺口/ }))
        .toBeVisible({ timeout: 7000 });
      await button(page, "工作区详情").click();
      await expect(page.getByRole("dialog", { name: "工作区详情" })).toContainText("同步有缺口");
    }

    if (mode !== "recover" && mode !== "generation") {
      host.signal("after");
      if (mode !== "disconnect") await expect.poll(() => running(host)).toBe(false);
      expect(host.subscriptions).toBe(3);
      await expect(markers(page)).toHaveCount(0);
    }
    expect(recoveryCalls(host).length).toBe(1);
    expect(host.welcomes).toBe(3);
    expect(writes(host)).toEqual(["session_revert", "session_prompt"]);
    expect(host.driver()).toEqual([digest(original), "revert", digest(text),
      ...(mode === "generation" ? ["revert", digest(freshInput)] : [])]);
    globalThis.console.log(JSON.stringify({ mode, limit, candidateBytes: lag.candidateBytes, target: lag.target,
      pending: host.waiting, attemptsMs: host.historyAttempts ?? host.attempts, subscriptions: host.subscriptions,
      appliedBeforeSubscribe: host.appliedAtSubscribe.at(-1), detailReads: host.reads.length }));
  });
}
