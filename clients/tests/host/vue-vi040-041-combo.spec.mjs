import { expect } from "@playwright/test";
import { digest, test } from "./bridge.mjs";

const action = (where, name) => where.getByRole("button", { name, exact: true });
const timeline = (page, scope) => page.getByLabel(scope === "main" ? "消息时间线" : "子代理对话", { exact: true });

async function openChild(page) {
  const panel = page.locator(".agent-browser");
  if (!await panel.isVisible()) await action(page, "子代理").click();
  if (!await timeline(page, "child").isVisible()) {
    await expect(panel.locator("button.agent")).toHaveCount(1);
    await panel.locator("button.agent").click();
  }
  await expect(timeline(page, "child")).toBeVisible();
}

function messageDetail(page, scope) {
  const list = timeline(page, scope);
  const row = list.locator("article").filter({ has: page.locator(".msg-agent-body .prose") }).first();
  return { row, detail: row.getByLabel("正文详情", { exact: true }) };
}

function remoteHistory(sessionId, generation) {
  return {
    sessionId, generation, firstTurn: 1, lastTurn: 1, firstTurnComplete: true,
    lastTurnComplete: true, nextCursorTurn: null, nextContinuation: null,
    boundarySeq: 1, persistedWatermarkSeq: 1, hasWriteGap: false,
    items: [{ itemKey: "remote-key", kind: "assistant_message", turnIndex: 1, text: "remote-history",
      isComplete: false, mergeMode: "replace", stamp: { generation, anchorSeq: 1, eventSeq: 1 } }],
  };
}

function checkSnapshot(host, pages, subscription) {
  const main = pages.filter(p => !p.subagentSessionId && p.sessionId === host.session);
  expect(main).toHaveLength(1);
  const snapshot = main[0];
  expect(snapshot.generation).toBe(host.generation);
  expect(snapshot.hasWriteGap).toBe(false);
  expect(snapshot.firstTurnComplete && snapshot.lastTurnComplete).toBe(true);
  expect(Number.isSafeInteger(snapshot.boundarySeq)).toBe(true);
  expect(subscription.target).toEqual({
    kind: "cursor_stream", streamId: host.session,
    resumeCursor: { generation: host.generation, lastEventSeq: snapshot.boundarySeq },
  });
  return snapshot.boundarySeq;
}

test("VI-040/VI-041 单一连续接入场景：回放、详情、重连、切换撤权与单发", async ({ page, host }) => {
  const remote = {
    nodeId: "R", label: "远端", status: "connected", connected: true,
    connectionGeneration: 1, grantedScope: "remote_client", acceptedFeatures: [],
    protocolVersion: 1, productVersion: "0.1.0",
  };
  host.remoteNodes = [remote];
  host.remoteResponder = async (body, nodeId, connectionGeneration) => {
    if (body.type === "subscribe" || body.type === "unsubscribe") return;
    if (body.type !== "command") return;
    const { action: command, payload } = body.command;
    const sessionId = payload?.sessionId ?? host.session;
    const generation = payload?.generation ?? host.generation;
    let data;
    if (command === "session_list") {
      data = { sessions: [{ sessionId: host.session, title: "远端镜像", workspacePath: "/remote",
        generation, isRunning: false, harnessId: "codex", archived: false, capabilities: {} }] };
    } else if (command === "session_subagents_list") {
      data = { sessionId, generation, subagents: [] };
    } else if (command === "session_history_page") {
      data = remoteHistory(sessionId, generation);
    } else if (command === "harness_config_list") {
      data = { harnesses: [{ harnessId: "codex", enabled: true }] };
    } else {
      data = { sessionId };
    }
    await host.emit("remote-server-frame", {
      nodeId, connectionGeneration,
      frame: { type: "command_result", requestId: body.requestId,
        outcome: { status: "ok", response: { action: command, data } } },
    });
  };

  await host.seed("browser-combo-stream");
  const driverCallsBeforeDetails = host.driver().length;
  host.pages.length = 0;
  host.holdSubscription = () => true;
  await host.reconnect();
  host.holdSubscription = undefined;
  await openChild(page);
  const views = ["main", "child"].map(scope => {
    const sub = scope === "child" ? host.sub : null;
    const history = host.pages.find(p => (p.subagentSessionId ?? null) === sub);
    const item = history?.items.find(row => row.details?.[0]?.rawBytes === 2097152);
    expect(item?.stamp.generation).toBe(host.generation);
    return { scope, sub, item, ...messageDetail(page, scope) };
  });
  const [main, child] = views;
  // 下行 itemId 相同，Codex 适配层将子域键限定在子线程下。
  expect(main.item.itemKey).toBe("t0:combo-body");
  expect(child.item.itemKey).toBe("sub:codex-child-thread-1:" + main.item.itemKey);
  expect(main.item.stamp.anchorSeq).not.toBe(child.item.stamp.anchorSeq);
  const subscription = host.subscribeFrames.at(-1);
  const boundary = checkSnapshot(host, host.pages, subscription);
  // 同一节点的旁路订阅记录原序。延迟 Vue 的真实订阅请求，待 512 条全部进入留存环再发出。
  const probe = "probe-combo";
  host.forward({ ...subscription, subscriptionId: probe });
  await host.command("session_list", { includeArchived: false });
  const reference = () => host.control.filter(f => f.subscriptionId === probe && f.type === "stream_delta");
  const received = () => host.events.filter(f => f.subscriptionId === subscription.subscriptionId &&
    f.type === "stream_delta");
  host.signal("go-1");
  await expect.poll(() => reference().length).toBe(512);
  const original = reference().map(f => f.frame);
  const parts = ["", ""];
  for (const [i, frame] of original.entries()) {
    const { sub } = views[i % 2];
    const text = String(i).padStart(3, "0");
    expect(frame.streamId).toBe(host.session);
    expect(frame.stamp.generation).toBe(host.generation);
    expect(frame.stamp.eventSeq).toBe(boundary + i + 1);
    expect(frame.delta.subagentSessionId ?? null).toBe(sub);
    expect(frame.delta.textDelta).toBe(text);
    parts[i % 2] += text;
  }
  const buffered = [];
  host.holdDelta = frame => {
    if (frame.subscriptionId !== subscription.subscriptionId || received().length < 256) return false;
    buffered.push(frame);
    return true;
  };
  host.forward(subscription);
  await expect.poll(() => received().length).toBe(256);
  for (const [i, view] of views.entries()) {
    await expect(timeline(page, view.scope)).toContainText(parts[i].slice(0, parts[i].length / 2));
    await expect(view.detail).toContainText("正文预览");
    await action(view.detail, "展开正文").click();
    await expect(view.detail).toContainText("已读 65535");
  }

  // Vue 已收一半回放，主子详情同时在途。两条实时增量仍由节点产生并按原序接缝。
  host.hold = read => read.offset === 65535;
  for (const { detail } of views) await action(detail, "继续读取").click();
  await expect.poll(() => host.held.length).toBe(2);
  host.signal("go-2");
  await expect.poll(() => reference().length).toBe(514);
  await expect.poll(() => buffered.length).toBe(258);
  expect(received()).toHaveLength(256);
  for (const { sub, item } of views) {
    const reads = host.reads.filter(r => (r.subagentSessionId ?? null) === sub);
    expect(reads.map(r => [r.offset, r.size, r.next])).toEqual([[0, 65535, 65535], [65535, 65536, 131071]]);
    for (const read of reads) expect(read).toMatchObject({
      sessionId: host.session, generation: host.generation, itemKey: item.itemKey,
      revision: item.details[0].revision, field: "message",
    });
  }
  await host.release(1);
  await host.release(0);
  host.hold = undefined;
  for (const { scope, detail } of views) {
    await expect(detail).toContainText("已读 131071");
    const ch = scope === "main" ? "A" : "B";
    const expected = ch.repeat(65535) + "海" + ch.repeat(65533);
    expect(digest(await detail.getByLabel("正文原文").textContent())).toBe(digest(expected));
  }
  expect(host.driver()).toHaveLength(driverCallsBeforeDetails);

  host.holdDelta = undefined;
  for (const frame of buffered) await host.onFrame(frame);
  const delivered = received().map(f => f.frame);
  expect(delivered).toHaveLength(514);
  expect(delivered.map(f => f.stamp.eventSeq)).toEqual(Array.from({ length: 514 }, (_, i) => boundary + 1 + i));
  expect(delivered.map(f => digest(JSON.stringify(f)))).toEqual(reference().map(f => digest(JSON.stringify(f.frame))));
  for (const [i, { scope }] of views.entries()) {
    const text = parts[i] + "live-" + scope;
    await expect(timeline(page, scope).getByText(text, { exact: true })).toHaveCount(1);
  }
  expect(host.events.filter(f => ["stream_lagged", "subscription_closed"].includes(f.type))).toHaveLength(0);
  // 在同一回合取消下一段，随后放回真实的迟到结果，不能把已取消的子详情重新展开。
  host.hold = read => read.offset === 131071;
  await action(child.detail, "继续读取").click();
  await expect.poll(() => host.held.length).toBe(1);
  await action(child.detail, "取消读取").click();
  await host.release();
  await expect(child.detail).toContainText("已取消读取");
  await expect(main.detail).toContainText("已读 131071");
  // 让另一条真实详情响应跨过修订变化、断线及同号远端切换。
  await action(main.detail, "继续读取").click();
  await expect.poll(() => host.held.length).toBe(1);
  expect(host.reads.at(-1).subagentSessionId ?? null).toBeNull();
  host.hold = undefined;
  expect(host.driver()).toHaveLength(driverCallsBeforeDetails);
  host.forward({ type: "unsubscribe", subscriptionId: probe });
  host.signal("go-3");
  host.signal("go-4");
  await expect.poll(() => received().filter(f => /-(main|child)-part-3$/.test(f.frame.delta.textDelta)).length).toBe(2);
  await expect.poll(async () => (await host.command("session_list", { includeArchived: false })).sessions[0].isRunning)
    .toBe(false);
  await host.serial;
  await page.getByLabel("消息正文", { exact: true }).fill("combo-user-send");
  await action(page, "发送").click();
  await expect.poll(() => host.writes().filter(call => call.action === "session_prompt")).toHaveLength(1);
  await expect.poll(() => host.driver()).toEqual([digest("browser-combo-stream"), digest("combo-user-send")]);
  await expect(timeline(page, "main")).toContainText("combo-user-send");
  await expect(timeline(page, "main")).toContainText("accepted");
  await host.flush();
  await host.serial;

  const previousCount = host.subscribeFrames.length;
  const oldPages = host.pages.length;
  await host.wait("disconnected", "disconnect");
  await host.emit("host-disconnected", { reason: "combo test offline" });
  await action(page, "重新连接宿主").click();
  await expect.poll(() => host.subscribeFrames.length).toBe(previousCount + 1);
  await host.openSession();
  const restored = host.subscribeFrames.slice(previousCount);
  expect(restored).toHaveLength(1);
  expect(restored[0].subscriptionId).not.toBe(subscription.subscriptionId);
  const fresh = checkSnapshot(host, host.pages.slice(oldPages), restored[0]);
  expect(fresh).toBeGreaterThanOrEqual(boundary + 514);
  await expect(timeline(page, "main").getByText("combo-user-send", { exact: true })).toHaveCount(1);
  await expect(timeline(page, "main").getByText("accepted", { exact: true })).toHaveCount(1);
  await openChild(page);
  for (const [i, { scope }] of views.entries()) {
    await expect(timeline(page, scope).getByText(parts[i] + "live-" + scope, { exact: true })).toHaveCount(1);
  }

  // 切换到远端镜像后再回本机，随后撤权远端。旧远端命令与事件不得污染本机会话。
  await action(page, "切换节点").click();
  const popover = page.locator(".node-popover");
  await popover.getByRole("region", { name: "远端", exact: true })
    .getByRole("button", { name: "远端", exact: true }).click();
  await expect.poll(() => host.remoteCalls.some(call => call.body.command?.action === "session_list")).toBe(true);
  const watch = host.remoteCalls.find(call => call.nodeId === remote.nodeId && call.connectionGeneration === 1 &&
    call.body.type === "subscribe" && call.body.target.kind === "watch" && call.body.target.topic === "sessions_summary");
  expect(watch?.body.subscriptionId).toBeTruthy();
  const remoteUpdate = (title, revision) => host.emit("remote-server-frame", {
    nodeId: remote.nodeId, connectionGeneration: 1, frame: {
      type: "watch_update", subscriptionId: watch.body.subscriptionId, revision,
      state: { topic: "sessions_summary", snapshot: [{ sessionId: host.session, title, workspacePath: "/remote",
        generation: host.generation, isRunning: true, harnessId: "codex", archived: false, capabilities: {} }] },
    },
  });
  await remoteUpdate("active-remote-marker", 998);
  await action(page, "active-remote-marker").click();
  const stream = () => host.remoteCalls.find(call => call.nodeId === remote.nodeId &&
    call.connectionGeneration === 1 && call.body.type === "subscribe" &&
    call.body.target.kind === "cursor_stream" && call.body.target.streamId === host.session);
  await expect.poll(() => stream()?.body.subscriptionId).toBeTruthy();
  const remoteDelta = (text, eventSeq) => host.emit("remote-server-frame", {
    nodeId: remote.nodeId, connectionGeneration: 1,
    frame: { type: "stream_delta", subscriptionId: stream().body.subscriptionId, frame: {
      streamId: host.session, mergeMode: "append",
      stamp: { generation: host.generation, eventSeq, anchorSeq: 1 },
      delta: { itemKey: "remote-key", turnIndex: 1, kind: "assistant_message", textDelta: text, isComplete: false },
    } },
  });
  await remoteDelta("current-remote-body", 2);
  await expect(timeline(page, "main")).toContainText("current-remote-body");
  const remoteContent = await timeline(page, "main").innerText();
  await host.release();
  expect(await timeline(page, "main").innerText()).toBe(remoteContent);
  expect(host.held).toHaveLength(0);
  expect(host.delivered).toBe(4);
  await action(page, "切换节点").click();
  await popover.getByRole("region", { name: "本机", exact: true })
    .getByRole("button", { name: "本机", exact: true }).click();
  await host.emit("remote-node-state", { ...remote, status: "disconnected", grantedScope: null,
    disconnectCategory: "auth_rejected", connectionGeneration: 2 });
  await remoteUpdate("stale-remote-marker", 999);
  await remoteDelta("stale-remote-body", 3);
  await host.openSession();
  await expect(timeline(page, "main")).toContainText("combo-user-send");
  await expect(page.locator("body")).not.toContainText("stale-remote-body");
  await expect(page.locator("body")).not.toContainText("current-remote-body");
  await expect.poll(() => host.remoteCalls.filter(call => call.body.command?.action === "session_prompt")).toHaveLength(0);
  await expect(page.locator("body")).not.toContainText("stale-remote-marker");
  expect(host.subscribeFrames).toHaveLength(previousCount + 1);
  expect(host.driver()).toEqual([digest("browser-combo-stream"), digest("combo-user-send")]);
  expect(host.calls.filter(call => call.action === "session_revert")).toHaveLength(0);
  expect(host.calls.filter(call => call.action === "session_prompt")).toHaveLength(1);
});
