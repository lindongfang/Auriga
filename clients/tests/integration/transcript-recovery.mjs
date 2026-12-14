// TSREF-007 与受控双宿主测试通过匿名管道交互。所有分页请求由真实恢复协调器生成。
import { strict as assert } from "node:assert";
import process from "node:process";
import { setTimeout } from "node:timers";
import { createInterface } from "node:readline";
import { MultiNodeSessionStore, recoverLaggedStream } from "@auriga/contract-client";

setTimeout(() => process.exit(1), 30000).unref();
const lines = createInterface({ input: process.stdin })[Symbol.asyncIterator]();
const read = async () => JSON.parse((await lines.next()).value);
const send = value => process.stdout.write(JSON.stringify(value) + "\n");
const { localPage, localNode, remoteNode, root, generation, applied, target } = await read();
const transport = {
  async sendCommand(_requestId, action, payload) {
    send({ action, payload });
    const reply = await read();
    assert.equal(reply.action, action);
    return reply.data;
  },
};
const store = new MultiNodeSessionStore();
const local = store.applyHistoryPage(localNode, localPage.data);
assert(local.mainItems.some(item => item.text === "only-local"));
const index = await transport.sendCommand("index", "session_subagents_list", {
  sessionId: root, generation, parentSessionId: null,
});
const child = index.subagents[0].subagentSessionId;
let sequence = 0;
let result = await recoverLaggedStream({
  transport, sessionId: root, localAppliedSeq: applied, expandedSubagentIds: [child],
  notice: { generation, watermarkEventSeq: target }, maxPages: 1, turnsPerPage: 1,
  createRequestId: () => String(++sequence),
});
while (result.outcome === "paused") result = await result.resume();
assert.equal(result.outcome, "recovered");
assert(result.pagesChronological.length >= 2 && result.subagentPages.length > 0);
for (const page of [...result.pagesChronological, ...result.subagentPages]) {
  store.applyHistoryPage(remoteNode, page, { updateCursorTurn: false });
}
const timeline = store.get(remoteNode, root);
assert(timeline.subagentTimelines[child].items.length > 0);
assert(!timeline.mainItems.some(item => item.text === "only-local"));
const lag = timeline.mainItems.filter(item => item.text.startsWith("lag-frame-"));
assert.equal(lag.length, 560);
lag.forEach((item, index) => assert.equal(item.text, "lag-frame-" + String(index).padStart(3, "0")));
assert.equal(store.get(localNode, local.sessionId), local);
assert.equal(timeline.lastEventSeq, 0);
store.set({ ...timeline, lastEventSeq: result.resumeEventSeq });
send({ boundary: store.get(remoteNode, root).lastEventSeq });
