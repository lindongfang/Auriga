import { expect, it } from "vitest";
import type { TimelineGenerationToken } from "@auriga/contract-client";
import { row, second, side, history, tick } from "../support/session-bridge";
import { createFeed } from "../../apps/desktop/vue/actions/streams";
import { fixture } from "../support/turn";

const file = new File(["hello"], "doc.txt");
const ok = { sessionId: "s", runId: "accepted" };

async function nextHistory(f: Awaited<ReturnType<typeof fixture>>) {
  const generation = "new" as TimelineGenerationToken;
  const loading = f.feed.load(false, generation);
  f.reply("session_history_page", { ...history("empty", null), generation, boundarySeq: 11, persistedWatermarkSeq: 11 });
  f.reply("session_subagents_list", { ...side, generation, subagents: [] });
  await loading;
  expect(f.feed.model.displayGeneration).toBe("new");
}

it.each(["send", "queue", "stop"])("VTSG-002 摘要先换代时拒绝 %s", async mode => {
  const f = await fixture();
  const text = mode === "stop" ? "" : "draft";
  f.turn.edit(text);
  f.update({ generation: "new", isRunning: mode !== "send" });
  void f.turn.submit();
  expect(f.commands("session_cancel")).toHaveLength(0);
  expect(f.commands("session_prompt")).toHaveLength(0);
  expect(f.state.text).toBe(text);
  await nextHistory(f);
  const action = mode === "stop" ? "session_cancel" : "session_prompt";
  expect(f.commands(action)).toHaveLength(0);
  const submit = f.turn.submit();
  expect(f.commands(action)).toHaveLength(1);
  f.reply(action, mode === "stop" ? { accepted: true } : ok);
  await submit;
  f.finish();
});

it.each(["new", "leave", "return"])("VTSG-003 文件列表等待中失效 %s", async mode => {
  const f = await fixture();
  f.turn.edit("@a.ts draft");
  const pending = f.turn.submit();
  expect(f.commands("workspace_files_list")).toHaveLength(1);
  if (mode === "new") {
    f.update({ generation: "new" });
    await nextHistory(f);
  } else {
    f.turn.unbind();
    const b = f.open("b");
    await b.ready;
    if (mode === "return") f.turn.bind(f.feed);
  }
  f.reply("workspace_files_list", { sessionId: "s", truncated: false, files: [{ path: "a.ts" }] });
  await tick();
  expect(f.commands("session_prompt")).toHaveLength(0);
  expect(f.commands("session_cancel")).toHaveLength(0);
  await pending;
  expect(f.state.text).toBe("@a.ts draft");
  expect(f.state.pending).toBe(false);
  if (mode === "leave") f.turn.bind(f.feed);
  const submit = f.turn.submit();
  if (f.state.loading) {
    f.reply("workspace_files_list", { sessionId: "s", truncated: false, files: [{ path: "a.ts" }] });
    await tick();
  }
  expect(f.commands("session_prompt")).toHaveLength(1);
  f.reply("session_prompt", ok);
  await submit;
  f.finish();
});

it.each([true, false])("VTSG-R1-01 换代后不复用预读列表，旧响应失败=%s", async failed => {
  const f = await fixture();
  f.turn.edit("@a.ts draft");
  const old = f.turn.files();
  f.update({ generation: "new" });
  await nextHistory(f);
  const pending = f.turn.submit();
  expect(f.commands("workspace_files_list")).toHaveLength(2);
  f.reply("workspace_files_list", { sessionId: "s", truncated: false, files: [{ path: "old/a.ts" }] }, failed, 0);
  await old;
  expect(f.state.notice).toBe("");
  expect(f.state.loading).toBe(true);
  expect(f.state.paths).toBeNull();
  expect(f.commands("session_prompt")).toHaveLength(0);
  f.reply("workspace_files_list", { sessionId: "s", truncated: false, files: [{ path: "new/a.ts" }] });
  await tick();
  expect(f.commands("session_prompt")[0]?.command.payload).toMatchObject({
    // 仅提取匹配的路径，保留引用后原有的空格。
    text: "[引用工作区文件: @new/a.ts]\n\n draft",
  });
  f.reply("session_prompt", ok);
  await pending;
  f.finish();
});

it("VNOD-003 主动移除前仅释放目标节点的暂存附件", async () => {
  const f = await fixture();
  await f.turn.attach(file);
  expect(f.turn.state.attachments).toHaveLength(1);
  f.turns.releaseDrafts("other");
  expect(f.commands("blob_lease_release")).toHaveLength(0);
  expect(f.turns.releaseDrafts("R")).toBe(true);
  expect(f.commands("blob_lease_release")).toHaveLength(1);
  f.reply("blob_lease_release", { accepted: true });
  expect(f.turn.state.attachments).toHaveLength(0);
  f.finish();
});

it("VPRM-001 未运行的追问禁止发送", async () => {
  const f = await fixture();
  const reload = f.feed.load(false);
  const page = history();
  f.reply("session_history_page", { ...page, items: [{ ...page.items[0], kind: "elicitation_card",
    elicitationCard: { elicitationId: "q", questions: [], status: "pending" } }] });
  f.reply("session_subagents_list", side);
  await reload;
  f.turn.edit("waiting");
  expect(f.feed.model.index.gates.pendingElicitations).toHaveLength(1);
  await f.turn.submit();
  expect(f.commands("session_prompt")).toHaveLength(0);
  expect(f.state.text).toBe("waiting");
  f.finish();
});

it("VPRM-004 跨节点同键隔离，离开后仅为原会话恢复跟随", async () => {
  const f = await fixture();
  const local = f.directory.nodes.value.find(n => n.nodeId === "L")!;
  const api = f.directory.sessions("L", local.epoch)!;
  const other = f.turns.sync({ ...local, status: "ready", sessions: [row] }, api, new Map())!(createFeed("L", row, api))!;
  other.edit("local");
  f.turn.edit("remote");
  const sent = f.turn.submit();
  f.feed.dispose();
  f.reply("session_prompt", ok);
  await sent;
  expect(other.state.text).toBe("local");
  expect(f.state.text).toBe("");
  f.reply("session_history_page", history());
  f.reply("session_subagents_list", side);
  await tick();
  expect(f.frames.filter(x => x.frame.type === "subscribe" && x.frame.target.kind === "cursor_stream")
    .map(x => x.id)).toEqual(["R"]);
  f.finish();
});

it.each(["idle", "running", "full", "approval", "stop", "archived", "offline", "restricted"])("VPRM-001 %s", async mode => {
  const f = await fixture();
  f.update({ isRunning: !["idle", "approval"].includes(mode), queuedInputs: mode === "full" ? 3 : 2,
    pendingApprovals: mode === "approval" ? 1 : 0, archived: mode === "archived" });
  if (mode === "offline" || mode === "restricted")
    f.turns.sync({ ...f.node(), status: mode === "offline" ? "disconnected" : "restricted" });
  if (mode !== "stop") f.turn.edit("test");
  const task = f.turn.submit();
  const send = mode === "idle" || mode === "running";
  expect(f.commands("session_prompt")).toHaveLength(send ? 1 : 0);
  expect(f.commands("session_cancel")).toHaveLength(mode === "stop" ? 1 : 0);
  if (send || mode === "stop") {
    const action = send ? "session_prompt" : "session_cancel";
    expect(f.commands(action)[0]?.command.payload).toEqual(send ?
      { sessionId: "s", text: "test", attachmentBlobIds: [] } : { sessionId: "s" });
    f.reply(action, send ? ok : { accepted: true });
  }
  await task;
  if (mode === "full" || mode === "approval") expect(f.state.text).toBe("test");
  if (mode === "stop") expect(f.state.row.queuedInputs).toBe(2);
  f.finish();
});

it("VPRM-002 隔离列表，精确路径与歧义", async () => {
  const f = await fixture();
  const fetch = f.turn.files();
  const b = f.open("b");
  f.reply("workspace_files_list", { sessionId: "s", truncated: false, files: [{ path: "a/index.ts" }, { path: "b/index.ts" },
    { path: "deleted", changeKind: "deleted" }, { path: "other", isBinary: true }, { path: "a.jpg" }] });
  await fetch;
  await b.ready;
  expect(b.turn.state.paths).toBeNull();
  expect(f.state.paths).toEqual(["a/index.ts", "b/index.ts"]);
  f.turn.mention("a/index.ts", "");
  for (const text of ["", "see @b/index.ts:L1-L5 @index.ts"]) {
    f.turn.edit(text);
    const task = f.turn.submit();
    expect(f.commands("session_prompt").at(-1)?.command.payload).toMatchObject({ text: text ?
      "[引用工作区文件: @b/index.ts:L1-L5]\n\nsee  @index.ts" : "[引用工作区文件: @a/index.ts]" });
    f.reply("session_prompt", ok);
    await task;
  }
  f.finish();
});

for (const queued of [false, true]) {
  it.each(["plain", "selected", "typed", "lines"])(
    "IVW-012/013 文件引用之外的用户输入逐字节不变，%s，排队=" + queued, async mode => {
      const f = await fixture();
      try {
        if (queued) f.update({ isRunning: true, queuedInputs: 0 });
        const text = "\n    x = '中文 α'\r\n\t下一行  \n\n";
        if (mode === "selected" || mode === "typed") {
          const fetch = f.turn.files();
          f.reply("workspace_files_list", { sessionId: "s", truncated: false, files: [{ path: "a/index.ts" }] });
          await fetch;
          if (mode === "selected") f.turn.mention("a/index.ts", text);
          else f.turn.edit("@a/index.ts" + text);
        } else if (mode === "lines") {
          expect(f.turn.cite("a/index.ts", 2, 5, text)).toBe(true);
        } else f.turn.edit(text);
        expect(f.state.text).toBe((mode === "typed" ? "@a/index.ts" : "") + text);
        const send = f.turn.submit();
        const prompts = f.commands("session_prompt");
        expect(prompts).toHaveLength(1);
        const header = mode === "plain" ? "" :
          "[引用工作区文件: @a/index.ts" + (mode === "lines" ? ":L2-L5" : "") + "]\n\n";
        expect(prompts[0]!.command.payload).toEqual({ sessionId: "s", text: header + text, attachmentBlobIds: [] });
        f.reply("session_prompt", ok);
        await send;
        expect(f.commands("session_prompt")).toHaveLength(1);
      } finally { f.finish(); }
    });
}

it.each(["remove", "delete", "dispose", "accepted", "switch", "reconnect"])("VPRM-003 %s", async mode => {
  let resolve!: (s: string) => void;
  let count = 0;
  let notify!: () => void;
  const staged = new Promise<void>(r => { notify = r; });
  const f = await fixture(async (node, _, bytes) => {
    count++;
    notify();
    expect(node).toBe("R");
    expect(bytes.length).toBe(16777216);
    return new Promise<string>(r => { resolve = r; });
  });
  await f.turn.attach(new File([new Uint8Array(16777217)], "big.txt"));
  expect(f.state.notice).toContain("16 MiB");
  expect(count).toBe(0);
  const task = f.turn.attach(new File([new Uint8Array(16777216)], "ok.txt"));
  await staged;
  expect(count).toBe(1);
  const other = mode === "switch" ? f.open("b") : null;
  if (mode === "reconnect") { f.switchConnection(); f.sync(); }
  resolve("blob");
  await task;
  if (other) { await other.ready; expect(other.turn.state.attachments).toEqual([]); }
  if (mode === "remove") { f.turn.remove("blob"); f.turn.remove("blob"); }
  if (mode === "delete") { f.push([]); f.sync(); }
  if (mode === "accepted") {
    const send = f.turn.submit();
    f.reply("session_prompt", ok);
    await send;
  }
  f.turns.dispose();
  expect(f.commands("blob_lease_release")).toHaveLength(["accepted", "reconnect"].includes(mode) ? 0 : 1);
  f.finish();
});

it.each([true, false, undefined])("VPRM-001 停止结果 %s", async accepted => {
  const f = await fixture();
  f.update({ isRunning: true });
  const task = f.turn.submit();
  f.reply("session_cancel", { accepted });
  await task;
  if (accepted === true) expect(f.state.notice).toBe("");
  else expect(f.state.notice).not.toBe("");
  expect(f.state.uncertain).toBe(accepted === undefined);
  f.finish();
});

it.each(["ok", "reject", "unknown", "mismatch", "reconnect", "delete", "restricted"])("VPRM-004 %s", async mode => {
  const f = await fixture();
  f.turn.edit("first");
  await f.turn.attach(file);
  const task = f.turn.submit();
  f.turn.edit("ignored");
  f.turn.remove("blob");
  await f.turn.submit();
  expect(f.commands("session_prompt")).toHaveLength(1);
  expect(f.state.attachments).toHaveLength(1);
  const b = f.open("b");
  await b.ready;
  b.turn.edit("other");
  const old = f.commands("session_prompt")[0]!;
  if (mode === "reconnect") {
    f.switchConnection();
    f.sync();
    await tick();
    f.reply("session_list", { sessions: [row, second] });
    await tick();
    const fresh = f.open();
    await fresh.ready;
    expect(fresh.turn.state.text).toBe("first");
    expect(fresh.turn.state.attachments).toHaveLength(0);
    expect(fresh.turn.state.uncertain).toBe(true);
    fresh.turn.checked();
    fresh.turn.edit("fresh");
  }
  if (mode === "delete") { f.push([second]); f.sync(); }
  if (mode === "restricted") f.turns.sync({ ...f.node(), status: "restricted" });
  if (mode === "unknown") f.deliver({ type: "command_result", requestId: old.requestId,
    outcome: { status: "err", category: "internal_unavailable", message: "private-marker" } });
  else if (mode === "mismatch") f.deliver({ type: "command_result", requestId: old.requestId,
    outcome: { status: "ok", response: { action: "session_cancel", data: { accepted: true } } } });
  else f.reply("session_prompt", ok, mode === "reject");
  await task;
  expect(b.turn.state.text).toBe("other");
  if (mode === "reconnect") expect(f.open().turn.state.text).toBe("fresh");
  if (mode === "ok") { expect(f.state.text).toBe(""); expect(f.state.notice).toBe(""); expect(f.feed.following).toBe(true); }
  if (mode === "reject" || mode === "unknown" || mode === "mismatch") {
    expect(f.state.notice).not.toContain("private-marker");
    expect(f.state.text).toBe("first");
    expect(f.state.attachments).toHaveLength(mode === "reject" ? 1 : 0);
    if (mode !== "reject") {
      expect(f.state.notice).toContain("核对");
      await f.turn.submit();
      expect(f.commands("session_prompt")).toHaveLength(1);
      f.turns.dispose();
      expect(f.commands("blob_lease_release")).toHaveLength(0);
    }
  }
  if (mode === "delete" || mode === "restricted") expect(f.state.disposed).toBe(true);
  f.finish();
});

// 保留同一客户端与逻辑会话，只有连接代次改变。模拟新组合法重用同一附件标识。
it.each(["uploaded", "failed", "release"])("IVW-018 旧 %s 不改变新草稿或代为发送", async outcome => {
  const identifier = "attachment-reused-on-reconnect";
  let arrive!: (id: string) => void;
  let started!: () => void;
  const queued = new Promise<void>(resolve => { started = resolve; });
  const late = new Promise<string>(resolve => { arrive = resolve; });
  let attempts = 0;
  const f = await fixture(async () => {
    attempts++;
    if (attempts === 1 && outcome !== "release") {
      started();
      await late;
      if (outcome === "failed") throw new Error("old body");
    }
    return identifier;
  });
  f.turn.edit("old");
  const first = f.turn.attach(file);
  if (outcome === "release") {
    await first;
    f.turn.remove(identifier);
    expect(f.commands("blob_lease_release")).toHaveLength(1);
  } else {
    await queued;
  }
  f.switchConnection();
  f.sync();
  await tick();
  f.reply("session_list", { sessions: [row, second] });
  await tick();
  const { turn, ready } = f.open();
  await ready;
  expect(turn.state.attachments).toHaveLength(0);
  expect(attempts).toBe(1);
  turn.edit("new");
  await turn.attach(new File(["new content"], "new.txt"));
  const notice = turn.state.notice;
  if (outcome === "release") f.reply("blob_lease_release", {}, true);
  else arrive(identifier);
  await first;
  await tick();
  expect(attempts).toBe(2);
  expect(turn.state.text).toBe("new");
  expect(turn.state.notice).toBe(notice);
  expect(turn.state.attachments.map(a => [a.blobId, a.name])).toEqual([[identifier, "new.txt"]]);
  expect(f.commands("blob_lease_release")).toHaveLength(outcome === "release" ? 1 : 0);
  expect(f.commands("session_prompt")).toHaveLength(0);
  const submission = turn.submit();
  const prompts = f.commands("session_prompt");
  expect(prompts).toHaveLength(1);
  expect(prompts[0]?.command.payload).toMatchObject({ text: "new", attachmentBlobIds: [identifier] });
  f.reply("session_prompt", ok);
  await submission;
  expect(turn.state.attachments).toHaveLength(0);
  expect(attempts).toBe(2);
  f.finish();
});
