import { expect, it } from "vitest";
import { fixture } from "../support/turn";
import { history, isStream, row, second, side, tick } from "../support/session-bridge";

async function followedDraft() {
  const f = await fixture();
  const api = f.directory.sessions("R", f.node().epoch)!;
  f.streams.sync(f.node(), api)!.set("s", f.feed);
  f.feed.start();
  await tick();
  f.turn.edit("draft");
  expect(f.turn.cite("src/main.ts", 2, 3, "")).toBe(true);
  await f.turn.attach(new File(["sample"], "sample.txt"));
  expect(f.state.attachments).toHaveLength(1);
  const subscriptions = () => f.frames.filter(v => v.id === "R" && isStream(v.frame)).length;
  expect(subscriptions()).toBe(1);
  const state = (data: object) => {
    f.fire("remote-node-state", { ...f.snapshot, ...data });
    f.sync();
  };
  const offline = (disconnectCategory: string | null) => state({ status: "disconnected", grantedScope: null, disconnectCategory });
  const goodbye = (reason: string, connectionGeneration = 1) => {
    f.fire("remote-server-frame", { nodeId: "R", connectionGeneration, frame: { type: "goodbye", reason } });
    f.sync();
  };
  async function reconnect(connectionGeneration = 2) {
    state({ connectionGeneration });
    await tick();
    expect(f.commands("session_history_page")).toHaveLength(1);
    f.reply("session_list", { sessions: [row, second] });
    await tick();
    f.sync();
    await tick();
    expect(f.node().status).toBe("ready");
  }
  return { ...f, api, subscriptions, stateEvent: state, offline, goodbye, reconnect };
}

it.each([
  ["device_revoked"], ["repairing_invalidated"], ["unauthorized"], ["auth_rejected"],
  ["device_revoked", "auth_rejected"], ["auth_rejected", "device_revoked"],
  ["network_unreachable", "auth_rejected"], ["network_unreachable", "device_revoked"],
].map(events => ({ events, label: events.join(" → ") })))(
  "IVW-001/VTLM-003/VPRM-004 失权不恢复旧草稿、引用、在途提交和跟随 $label", async ({ events }) => {
    const f = await followedDraft();
    const pending = f.turn.submit();
    expect(f.commands("session_prompt")).toHaveLength(1);
    for (const event of events) {
      if (event === "auth_rejected" || event === "network_unreachable") f.offline(event);
      else f.goodbye(event);
    }
    f.offline("network_unreachable");
    f.stateEvent(f.snapshot);
    expect(f.api.valid()).toBe(false);
    expect(f.feed.disposed).toBe(true);
    expect(f.state.disposed).toBe(true);
    expect(f.node()).toMatchObject({ status: "disconnected", sessions: [] });
    expect(f.node().remote?.reason).toContain("授权被撤销");
    await pending;
    await f.reconnect();
    await f.turn.submit();
    expect(f.commands("session_history_page")).toHaveLength(1);
    expect(f.subscriptions()).toBe(1);
    const fresh = f.open();
    await fresh.ready;
    expect(fresh.turn.state).toMatchObject({ text: "", references: [], attachments: [], uncertain: false, notice: "" });
    fresh.turn.edit("new");
    f.goodbye("device_revoked");
    f.offline("auth_rejected");
    f.reply("session_prompt", { sessionId: "s", runId: "old" });
    await tick();
    expect(f.node().status).toBe("ready");
    expect(fresh.turn.state).toMatchObject({ text: "new", disposed: false });
    expect(f.commands("session_prompt")).toHaveLength(1);
    expect(f.commands("blob_lease_release")).toHaveLength(0);
    f.finish();
  });

it("VTLM-003/VPRM-004 重连途中先收到同代撤权告别，迟到的在线快照不能复活旧稿", async () => {
  const f = await followedDraft();
  f.offline("network_unreachable");
  f.stateEvent({ status: "connecting", grantedScope: null, connectionGeneration: 2 });
  f.goodbye("repairing_invalidated", 2);
  f.stateEvent({ connectionGeneration: 2 });
  expect(f.node().status).toBe("disconnected");
  expect(f.node().remote?.reason).toContain("授权被撤销");
  await f.reconnect(3);
  expect(f.commands("session_history_page")).toHaveLength(1);
  expect(f.subscriptions()).toBe(1);
  const fresh = f.open();
  await fresh.ready;
  expect(fresh.turn.state).toMatchObject({ text: "", references: [], attachments: [] });
  f.finish();
});

it.each(["network_unreachable", "heartbeat_timeout"])(
  "VTLM-008/VPRM-004 短暂掉线在重获授权和摘要后保留文字、引用与跟随 %s", async reason => {
    const f = await followedDraft();
    if (reason === "heartbeat_timeout") f.goodbye(reason);
    f.offline("network_unreachable");
    expect(f.node().remote?.reason).toContain("网络不可达");
    await f.reconnect();
    expect(f.commands("session_history_page")).toHaveLength(2);
    f.reply("session_history_page", history());
    f.reply("session_subagents_list", side);
    await tick();
    expect(f.subscriptions()).toBe(2);
    const fresh = f.open();
    await fresh.ready;
    expect(fresh.turn.state).toMatchObject({ text: "draft", references: ["src/main.ts:L2-L3"], attachments: [] });
    expect(f.commands("session_prompt")).toHaveLength(0);
    f.finish();
  });
