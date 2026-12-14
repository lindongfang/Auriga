import { expect, it } from "vitest";
import { setup, history, side } from "../support/session-bridge";
import { childPage } from "../../apps/desktop-workbench/vue/actions/child-page";
import { createFeed } from "../../apps/desktop-workbench/vue/actions/streams";
import { buildTimelineDisplayEntries } from "../../apps/desktop-workbench/code/density";

async function fixture() {
  const f = await setup(true);
  const api = f.directory.sessions("R", f.node().epoch)!;
  const feed = createFeed("R", f.node().sessions.find(s => s.sessionId === "s")!, api);
  const loading = feed.load(false);
  f.reply("session_history_page", history());
  f.reply("session_subagents_list", side);
  await loading;
  const model = feed.model;
  const ac = new AbortController();
  const read = () => childPage(api, model, "x", ac.signal);
  const item = { ...history().items[0]!, subagentSessionId: "x", itemKey: "key", text: "old", approvalCard: null };
  const page = { ...history(), subagentSessionId: "x", items: [item], nextCursorTurn: 5 };
  return { ...f, ac, read, model, page, item, finish() { feed.dispose(); f.dispose(); } };
}

it.each(["root", "scope", "generation", "stamp", "item", "cancel", "reset", "revoke", "failure"])(
  "VAGT-001 拒绝 %s 后不污染子历史", async issue => {
    const f = await fixture();
    const pending = f.read();
    if (issue === "cancel") f.ac.abort();
    if (issue === "reset") f.model.index.reset("other");
    if (issue === "revoke") f.fire("remote-node-state", { ...f.snapshot, grantedScope: "remote_notifier" });
    if (issue === "stamp") f.item.stamp.generation = "other";
    if (issue === "item") f.item.subagentSessionId = "other";
    if (issue === "root") f.page.sessionId = "other";
    if (issue === "scope") f.page.subagentSessionId = "other";
    if (issue === "generation") f.page.generation = "other";
    f.reply("session_history_page", f.page, issue === "failure");
    expect(await pending).toBe(false);
    expect(f.model.index.range("x", 0, 10).total).toBe(0);
    f.finish();
  });

it.each(["back", "switch", "dispose"])("VAGT-001 后台继续跟随时 %s 同步废弃子页", async action => {
  const f = await setup(true);
  const reading = f.actions.read(f.node().sessions.find(s => s.sessionId === "s")!);
  f.reply("session_history_page", history());
  f.reply("session_subagents_list", side);
  await reading;
  f.actions.toggle();
  const index = f.s.timeline!.index;
  const pending = f.actions.review.child("x", new AbortController().signal);
  if (action === "back") f.actions.back();
  if (action === "dispose") f.actions.dispose();
  if (action === "switch") {
    const other = f.actions.read(f.node().sessions.find(s => s.sessionId === "b")!);
    f.reply("session_history_page", { ...history(), sessionId: "b", items: [] });
    f.reply("session_subagents_list", { ...side, sessionId: "b", subagents: [] });
    await other;
  }
  f.reply("session_history_page", { ...history(), subagentSessionId: "x", items: [] },
    false, action === "switch" ? -2 : -1);
  expect(await pending).toBe(false);
  expect(index.snapshot().subagentTimelines.x).toBeUndefined();
  f.dispose();
});

it("VAGT-001 新事件优先、子游标单独递减且保留缺口", async () => {
  const f = await fixture();
  const pending = f.read();
  expect(f.commands().at(-1)?.command.payload).toMatchObject({ sessionId: "s", subagentSessionId: "x",
    generation: "g", cursorTurn: null, direction: "backward_from_latest" });
  f.model.index.apply({ streamId: "s", stamp: { generation: "g", eventSeq: 13, anchorSeq: 2 }, mergeMode: "replace",
    delta: { itemKey: "key", subagentSessionId: "x", kind: "assistant_message", turnIndex: 1,
      textDelta: "new", isComplete: true } });
  f.reply("session_history_page", { ...f.page, hasWriteGap: true });
  expect(await pending).toBe(true);
  const index = f.model.index;
  expect(index.range("x", 0, 10).items.map(i => i.text)).toEqual(["new"]);
  const next = f.read();
  expect(f.commands().at(-1)?.command.payload).toMatchObject({ cursorTurn: 5 });
  f.reply("session_history_page", { ...f.page, nextCursorTurn: null, items: [] });
  expect(await next).toBe(true);
  expect(f.model.history?.mainNextCursorTurn).toBe(8);
  expect(f.model.history?.subagentTimelines.x).toMatchObject({ nextCursorTurn: null, hasWriteGap: true });
  f.finish();
});

it("VAGT-002 专注保留运行与错误，精简合并普通工具", async () => {
  const f = await fixture();
  const pending = f.read();
  f.reply("session_history_page", { ...f.page, items: ["a", "b", "running", "failed"].map((text, i) => ({
    ...f.item, itemKey: text, text, stamp: { ...f.item.stamp, anchorSeq: i + 1 }, isComplete: i !== 2,
  })) });
  expect(await pending).toBe(true);
  const items = f.model.index.range("x", 0, 10).items;
  expect(buildTimelineDisplayEntries(items, "zen").map(e => e.kind === "item" && e.item.text)).toEqual(["running", "failed"]);
  expect(buildTimelineDisplayEntries(items, "compact")[0]).toMatchObject({ kind: "compact_work_fold", items: [expect.anything(), expect.anything()] });
  f.finish();
});
