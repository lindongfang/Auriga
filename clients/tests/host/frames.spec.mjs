// 从 45d15eef 的 clients/tests/host/transcript.spec.ts 迁入 TSREF-010 直连对照。
// transcript_browser_bridge 在测试进程中启动 HeadlessHost，经真实 Owner 通道和
// 协议编解码器收发。仅使用合成驱动，不覆盖独立 auri、Vue 页面或客户端补页。
import { Buffer } from "node:buffer";
import { expect } from "@playwright/test";
import { MAX_CONTROL_FRAME_BYTES } from "@auriga/contract-client";
import { digest, test } from "./bridge.mjs";

const bytes = value => Buffer.byteLength(JSON.stringify(value));
const frames = (host, id) => host.control.filter(frame => frame.subscriptionId === id);
const prompts = (host, id) => frames(host, id).filter(f => f.frame?.delta.kind === "user_prompt");

async function openHost(host) {
  const { workspace, gate } = await host.start;
  host.gate = gate;
  await host.connect();
  return async title => {
    const root = await host.command("session_create", { workspacePath: workspace, harnessId: "codex", title });
    expect(root.sessionId).toMatch(/\S/);
    expect(root.generation).toMatch(/\S/);
    host.session ??= root.sessionId;
    return root;
  };
}

function subscription(subscriptionId, root, lastEventSeq = null) {
  const resumeCursor = lastEventSeq === null ? null : { generation: root.generation, lastEventSeq };
  return {
    type: "subscribe",
    subscriptionId,
    target: { kind: "cursor_stream", streamId: root.sessionId, resumeCursor },
  };
}

async function send(host, { sessionId }, text) {
  const ack = await host.command("session_prompt", { sessionId, text, attachmentBlobIds: [] });
  expect(ack.sessionId).toBe(sessionId);
  expect(ack.runId).toMatch(/\S/);
  await expect.poll(async () => {
    const { sessions } = await host.command("session_list", { includeArchived: false });
    return sessions.find(session => session.sessionId === sessionId)?.isRunning;
  }).toBe(false);
}

async function warmCursor(host, root, id) {
  await host.flush();
  const page = await host.command("session_history_page", {
    sessionId: root.sessionId, generation: root.generation, direction: "backward_from_latest", turnsPerPage: 1,
  });
  expect(page.generation).toBe(root.generation);
  expect(page.hasWriteGap).toBe(false);
  expect(page.persistedWatermarkSeq).toBeGreaterThan(0);
  // 先确认预热轮已实际送达，不能直接把查到的水位当成已收到的游标。
  const latest = () => frames(host, id).at(-1)?.frame?.stamp.eventSeq;
  await expect.poll(latest).toBe(page.persistedWatermarkSeq);
  return latest();
}

for (const size of [262143, 262144, 262145]) {
  test("IVW-011 真实帧大小边界，实时与旧游标回放 " + size, async ({ host }) => {
    expect(MAX_CONTROL_FRAME_BYTES).toBe(256 * 1024);
    const create = await openHost(host);
    const root = await create("target");
    const side = await create("other");
    expect(side.sessionId).not.toBe(root.sessionId);
    const live = 'probe-live"';
    const replay = 'probe-copy"';
    const other = "probe-side";
    host.forward(subscription(live, root, 0));
    host.forward(subscription(other, side, 0));
    await send(host, root, "warm");
    await send(host, side, "side-before");
    await expect.poll(() => prompts(host, other).length).toBe(1);
    const cursor = await warmCursor(host, root, live);
    const before = frames(host, live).length;
    expect(prompts(host, live).length).toBe(1);
    const template = prompts(host, live)[0];
    // 两个订阅标识转义后等长。先按预热帧估算填充，再独立核对 Rust 降级前的实测值。
    const prefix = '中🌕"\\'.repeat(16000);
    const padding = size - bytes(template) + bytes(template.frame.delta.textDelta) - bytes(prefix);
    expect(padding).toBeGreaterThan(0);
    const text = prefix + "x".repeat(padding);
    await send(host, root, text);
    host.forward(subscription(replay, root, cursor));

    for (const id of [live, replay]) {
      const received = () => frames(host, id).slice(id === live ? before : 0);
      const fits = size <= MAX_CONTROL_FRAME_BYTES;
      await expect.poll(() => received().length).toBeGreaterThan(fits ? 0 : 1);
      const key = digest(id);
      expect(host.candidates.filter(c => "turn " + c.key === key && c.seq === cursor + 1)
        .map(c => c.bytes)).toEqual([size]);
      const current = received();
      if (fits) {
        expect(current[0].type).toBe("stream_delta");
        expect(bytes(current[0])).toBe(size);
        const { streamId, stamp, delta } = current[0].frame;
        expect(streamId).toBe(root.sessionId);
        expect(stamp.generation).toBe(root.generation);
        expect(stamp.eventSeq).toBe(cursor + 1);
        expect(delta.kind).toBe("user_prompt");
        expect(delta.textDelta === text).toBe(true);
      } else {
        expect(current.map(f => f.type)).toEqual(["stream_lagged", "subscription_closed"]);
        expect(current[0].notice).toEqual({ generation: root.generation, watermarkEventSeq: cursor + 1 });
        expect(current[1].reason).toBe("lagged");
      }
    }

    await send(host, side, "side-after");
    await expect.poll(() => prompts(host, other).map(f => digest(f.frame.delta.textDelta)))
      .toEqual(["side-before", "side-after"].map(digest));
    expect(frames(host, other).every(f => f.type === "stream_delta" && f.frame.streamId === side.sessionId)).toBe(true);
    expect(host.driver()).toEqual(["warm", "side-before", text, "side-after"].map(digest));
  });
}

test("IVW-011 转义订阅标识按最大滞后通知准入", async ({ host }) => {
  const create = await openHost(host);
  const root = await create("budget");
  const notice = subscriptionId => ({
    type: "stream_lagged", subscriptionId,
    notice: { generation: root.generation, watermarkEventSeq: Number.MAX_SAFE_INTEGER },
  });
  const prefix = "probe-" + '"\\'.repeat(60000);
  const fits = prefix + "q".repeat(MAX_CONTROL_FRAME_BYTES - bytes(notice(prefix)));
  const tooLong = fits + "q";
  expect(bytes(notice(fits))).toBe(MAX_CONTROL_FRAME_BYTES);
  expect(bytes(notice(tooLong))).toBe(MAX_CONTROL_FRAME_BYTES + 1);
  expect(bytes(subscription(tooLong, root))).toBeLessThanOrEqual(MAX_CONTROL_FRAME_BYTES);
  const other = "probe-other";
  for (const id of [other, tooLong, fits]) host.forward(subscription(id, root));
  await send(host, root, "budget-control");
  const types = id => frames(host, id).map(f => f.type);
  await expect.poll(() => prompts(host, other).length).toBe(1);
  await expect.poll(() => types(tooLong)).toEqual(["subscription_rejected"]);
  expect(frames(host, tooLong)[0].category).toBe("invalid_request");
  await expect.poll(() => types(fits)).toEqual(["stream_lagged", "subscription_closed"]);
  expect(frames(host, fits)[0].notice.generation).toBe(root.generation);
  expect(frames(host, fits)[1].reason).toBe("lagged");

  const watch = subscriptionId => ({
    type: "subscribe", subscriptionId, target: { kind: "watch", topic: "host_status" },
  });
  const max = prefix + "x".repeat(MAX_CONTROL_FRAME_BYTES - bytes(watch(prefix)));
  expect(bytes(watch(max))).toBe(MAX_CONTROL_FRAME_BYTES);
  host.forward(watch(max));
  await expect.poll(() => types(max)).toEqual(["subscription_closed"]);
  expect(frames(host, max)[0].reason).toBe("stream_ended");
  await send(host, root, "still-live");
  const expected = ["budget-control", "still-live"].map(digest);
  await expect.poll(() => prompts(host, other).map(f => digest(f.frame.delta.textDelta))).toEqual(expected);
  expect(frames(host, other).every(f => f.type === "stream_delta")).toBe(true);
  expect(host.control.every(frame => bytes(frame) <= MAX_CONTROL_FRAME_BYTES)).toBe(true);
  expect(host.driver()).toEqual(expected);
});
