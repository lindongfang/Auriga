// 观察器自检，不代替 Windows 主窗实测。
import assert from "node:assert/strict";
import test from "node:test";
import { largeBody, limit, marker, readAcrossRelease, sameBytes, startupBoundary, verifyRelease, verifyReply } from "./vue-blob.mjs";

test("大样本跨过分段界线，拼错尾段或短读不能通过", () => {
  const body = largeBody();
  assert.equal(body.length, limit + 8193);
  assert.equal(new TextDecoder().decode(body.subarray(limit - 7, limit - 7 + marker.length)), marker);
  sameBytes(body, body.slice());
  assert.throws(() => sameBytes(body.slice(1), body), /blob-bytes/);
  assert.throws(() => sameBytes(body.subarray(0, 8193), body.subarray(limit)), /blob-bytes/);
});

test("分段响应要求原状态、范围、安全头与正文类型", () => {
  const expected = { status: 206, range: "bytes 4-6/7", type: "text/plain; charset=utf-8" };
  const headers = new Headers({
    "Cache-Control": "no-store", "Cross-Origin-Resource-Policy": "same-site",
    "X-Content-Type-Options": "nosniff", "Content-Range": expected.range, "Content-Type": expected.type,
  });
  const reply = { status: 206, redirected: false, headers };
  verifyReply(reply, expected);
  for (const name of headers.keys()) {
    const broken = new Headers(headers);
    broken.delete(name);
    assert.throws(() => verifyReply({ ...reply, headers: broken }, expected), /blob-headers/);
  }
  for (const extra of [{ status: 200 }, { redirected: true }]) {
    assert.throws(() => verifyReply({ ...reply, ...extra }, expected), /blob-status/);
  }
  for (const extra of [{ range: "bytes 3-5/7" }, { type: "image/svg+xml" }]) {
    assert.throws(() => verifyReply(reply, { ...expected, ...extra }), /blob-headers/);
  }
});

test("仅接受同一请求的成功释放回执", () => {
  const response = { action: "blob_lease_release", data: { accepted: true } };
  const frame = { type: "command_result", requestId: "test", outcome: { status: "ok", response } };
  verifyRelease(frame, "test");
  for (const extra of [{ type: "watch_update" }, { requestId: "wrong" }, { outcome: { status: "error", response } },
    { outcome: { status: "ok", response: { ...response, action: "session_prompt" } } },
    { outcome: { status: "ok", response: { ...response, data: { accepted: false } } } }]) {
    assert.throws(() => verifyRelease({ ...frame, ...extra }, "test"), /blob-release/);
  }
});

test("首块后必须还有字节，释放完成才能继续，顺序错误、短读和清理失败均拒绝", async () => {
  const body = Uint8Array.of(1, 2, 3);
  const stream = (...parts) => new ReadableStream({ start(controller) {
    for (const part of parts) controller.enqueue(Uint8Array.from(part));
    controller.close();
  } });
  let releases = 0;
  await readAcrossRelease(stream([1], [2, 3]), body, async () => { releases++; });
  assert.equal(releases, 1);
  await assert.rejects(readAcrossRelease(stream([1, 2, 3]), body, () => assert.fail()), /blob-overlap/);
  await assert.rejects(readAcrossRelease(stream([1], [2]), body, () => {}), /blob-short/);
  await assert.rejects(readAcrossRelease(stream([1], [3, 2]), body, () => {}), /blob-bytes/);
  await assert.rejects(readAcrossRelease(stream([1], [2, 3]), body, async () => { throw new Error("failed"); }), /failed/);
});

test("启动前后均拒绝内容安全策略违规，不能重复开始或绕过启动检查", () => {
  const clean = startupBoundary();
  assert.throws(() => clean.verify(), /blob-policy/);
  clean.begin();
  clean.verify();
  assert.throws(() => clean.begin(), /blob-startup/);
  for (const early of [true, false]) {
    const blocked = startupBoundary();
    if (!early) blocked.begin();
    blocked.violation({ effectiveDirective: "style-src-attr", blockedURI: "inline" });
    if (early) blocked.begin();
    assert.throws(() => blocked.verify(), /blob-policy/);
  }
});
