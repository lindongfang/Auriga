// 仅自检观察器的时序和拒绝分支。不能代替真实窗口、节点或断线证据。
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { receiptAudit } from "./vue-receipts.mjs";

function page(right = false) {
  const delivered = [], markers = [];
  let render;
  const audit = receiptAudit(value => markers.push(value), (title, release) => { render = { title, release }; });
  audit.bootstrap({ connected: true, nodeId: "test-node", grantedScope: "local_owner" });
  const deliver = event => delivered.push(event);
  function issue(action, payload, data, requestId = randomUUID()) {
    audit.request({ type: "command", requestId, command: { action, payload } });
    const frame = { type: "command_result", requestId, outcome: { status: "ok", response: { action, data } } };
    audit.receive(frame, deliver);
    return frame;
  }
  const sessionId = right ? "test-right" : "test-left";
  const start = randomUUID();
  issue("session_list", {}, {}, start + "-list");
  issue("harness_config_list", {}, {});
  issue("session_create", { title: right ? "IM14P" : "IM14A", harnessId: "codex", model: "gpt-5.4-mini" },
    { sessionId, generation: "test-gen" });
  issue("session_history_page", { sessionId }, {});
  issue("session_prompt", { sessionId, text: "IM14Turn", attachmentBlobIds: [] }, { sessionId, runId: "test-run" });
  issue("session_config_update", { sessionId, model: "codex-b03-preview" }, { sessionId });
  const rename = (title, id = sessionId) => issue("session_rename", { sessionId: id, title }, { sessionId: id });
  const push = (revision, title, generation = "test-gen") => audit.receive({ type: "watch_update",
    subscriptionId: "test-watch", revision, state: { topic: "sessions_summary", snapshot: [{ sessionId, generation, title }] },
  }, deliver);
  return { audit, delivered, markers, start, issue, rename, push, rendered: () => render };
}

for (const first of ["ack", "watch"]) {
  test("乙确认与摘要先后顺序 " + first + "，等待丙渲染后只交回原帧一次", async () => {
    const p = page();
    if (first === "watch") p.push(2, "IM14B");
    const original = p.rename("IM14B");
    if (first === "ack") p.push(2, "IM14B");
    assert.deepEqual(p.markers, ["held"]);
    assert.equal(p.rendered(), undefined);
    p.push(3, "IM14C1");
    assert.equal(p.delivered.includes(original), false);
    assert.equal(p.rendered().title, "IM14C1");
    await assert.rejects(p.audit.proof(), /receipt-late/);
    p.rendered().release();
    assert.equal(p.delivered.at(-1), original);
    p.push(4, "IM14C1");
    assert.equal(p.delivered.filter(f => f === original).length, 1);
    const proof = await p.audit.proof();
    assert.equal(proof.entries.length, 7);
    assert.doesNotMatch(JSON.stringify(proof), /test-|IM14Turn|[\da-f]{8}-[\da-f]{4}-4/);
  });
}

test("指定改名才模拟未知，停机前必须有独立断线证据", async () => {
  const p = page(true);
  p.rename("IM14C1", "test-left");
  const received = p.rename("IM14U");
  const fault = p.delivered.at(-1);
  assert.equal(received.outcome.status, "ok");
  assert.equal(fault.requestId, received.requestId);
  assert.equal(fault.outcome.category, "receipt_unavailable");
  const withheld = p.rename("IM14D");
  assert.equal(p.delivered.includes(withheld), false);
  assert.deepEqual(p.markers, ["dropped"]);
  await assert.rejects(p.audit.proof(), /receipt-restart/);
  p.audit.disconnect();
  assert.equal((await p.audit.proof()).disconnected, true);
});

test("拦下重复随机部分、过期摘要、错误代际和冗余回执字段", () => {
  const first = page();
  assert.throws(() => first.issue("session_list", {}, {}, first.start), /receipt-uuid/);
  const second = page();
  second.rename("IM14B");
  second.push(5, "IM14B");
  assert.throws(() => second.push(5, "IM14C1"), /receipt-revision/);
  assert.throws(() => second.push(6, "IM14C1", "old"), /receipt-summary/);
  const target = { sessionId: "test-left" };
  assert.throws(() => page().issue("session_rename", { ...target, title: "IM14B" },
    { ...target, title: "test" }), /receipt-ack/);
});
