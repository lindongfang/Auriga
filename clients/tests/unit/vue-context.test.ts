import { expect, it } from "vitest";
import { row, second, history, side } from "../support/session-bridge";
import { createFeed } from "../../apps/desktop/vue/actions/streams";
import { fixture } from "../support/turn";

const warn = { isRunning: true, idleWarning: { idleSecs: 800, triggeredAtMs: 102 } };

it("VCTX-001 只显示宿主安全提示，不推测恢复阶段，迟到回执不改本地同名输入", async () => {
  const f = await fixture();
  const local = f.directory.nodes.value.find(n => n.nodeId === "L")!;
  const api = f.directory.sessions("L", local.epoch)!;
  const other = f.turns.sync({ ...local, status: "ready", sessions: [row] }, api, new Map())!(createFeed("L", row, api))!;
  other.edit("local");
  f.turn.edit("remote");
  f.state.references = ["ref.ts"];
  const ended = "当前工具不支持会话恢复，原会话已结束。请新建会话继续使用，历史记录仍可查看。";
  const temporary = "本次会话恢复失败，请稍后重试原会话。";
  const quota = "Harness 触发配额或速率上限 (429)";
  for (const [category, message, expected] of [
    ["capability_unsupported", ended, ended],
    ["capability_unsupported", "private-marker", "宿主拒绝"],
    ["harness_quota_exhausted", quota, quota],
    ["internal_unavailable", temporary, temporary],
    ["internal_unavailable", "private-marker", "先核对"],
  ] as const) {
    const sent = f.turn.submit();
    f.turn.unbind();
    f.deliver({ type: "command_result", requestId: f.commands("session_prompt").at(-1)!.requestId,
      outcome: { status: "err", category, message } });
    await sent;
    expect(f.state.notice).toContain(expected);
    expect(f.state.notice).not.toContain("private-marker");
    if (message !== ended) expect(f.state.notice).not.toContain("已结束");
    if (category === "internal_unavailable") expect(f.state.notice).toContain("先核对");
    expect(other.state.text).toBe("local");
    expect(other.state.notice).toBe("");
    expect(f.state.text).toBe("remote");
    expect(f.state.references).toEqual(["ref.ts"]);
    f.turn.bind(f.feed);
    f.turn.checked();
  }
  expect(f.commands("session_prompt")).toHaveLength(5);
  expect(f.commands("session_create")).toHaveLength(0);
  f.finish();
});

it("VCTX-002 提示隔离，重复中断、未知回执与撤权保护", async () => {
  const f = await fixture();
  const other = { ...second, ...warn, capabilities: { supportsNativeResume: true } };
  f.push([row, other]);
  f.sync();
  expect(f.state.row.supportsNativeResume).toBeUndefined();
  expect(f.turn.canInterrupt()).toBe(false);
  f.update(warn);
  expect(f.turn.canInterrupt()).toBe(true);
  await f.turn.attach(new File(["x"], "test.txt"));
  f.turn.edit("draft");
  const stop = f.turn.submit(true);
  await f.turn.submit(true);
  f.reply("session_cancel", {});
  await stop;
  expect(f.state.attachments).toHaveLength(1);
  expect(f.state.text).toBe("draft");
  expect(f.state.uncertain).toBe(true);
  f.turn.checked();
  f.switchConnection();
  await f.turn.submit(true);
  expect(f.commands("session_cancel")).toHaveLength(1);
  expect(f.commands("session_prompt")).toHaveLength(0);
  f.finish();
});

it("VCTX-004 回填仅接受当前索引中的主会话原消息", async () => {
  const f = await fixture();
  const loading = f.feed.load(false);
  const page = history();
  f.reply("session_history_page", { ...page, items: [{ ...page.items[0], kind: "user_prompt",
    promptStatus: "cancelled_queued", isComplete: true }] });
  f.reply("session_subagents_list", side);
  await loading;
  const item = f.feed.model.index.read(null, "second").item!;
  expect(f.turn.canRefill(item)).toBe(true);
  for (const status of [{ isRunning: true }, { queuedInputs: 1 }]) {
    f.update(status);
    expect(f.turn.canRefill(item)).toBe(false);
    f.turn.refill(item);
    expect(f.state.text).toBe("");
  }
  f.update({ isRunning: false });
  expect(f.turn.canRefill(item)).toBe(true);
  f.turn.refill({ ...item, subagentSessionId: "other" });
  f.turn.refill({ ...item });
  f.state.pending = true;
  f.turn.refill(item);
  f.state.pending = false;
  f.turn.unbind();
  f.turn.refill(item);
  expect(f.state.text).toBe("");
  f.turn.bind(f.feed);
  f.turn.refill(item);
  expect(f.state.text).toBe("second");
  expect(f.commands("session_revert")).toHaveLength(0);
  f.finish();
});

it("WKBN-052 作用域清理后迟到的成功/失败回执不回填，非输入坞调用成功不误清草稿", async () => {
  for (const outcome of ["ok", "err"] as const) {
    const f = await fixture();
    f.turn.edit("pending-text");
    const sent = f.turn.submit();
    expect(f.commands("session_prompt")).toHaveLength(1);
    // 在途期间清理作用域（移除会话或销毁）
    const saved = f.turn.dispose();
    expect(saved.uncertain).toBe(true);
    expect(saved.text).toBe("pending-text");
    if (outcome === "ok") {
      f.reply("session_prompt", { sessionId: "s", runId: "late-run" });
    } else {
      f.deliver({
        type: "command_result",
        requestId: f.commands("session_prompt")[0]!.requestId,
        outcome: { status: "err", category: "harness_tos_restricted", message: "Harness 触发服务条款或账号限制 (403/ToS)" },
      });
    }
    await sent;
    // 作用域已释放，迟到成功不清空原保留状态，迟到失败不重建状态
    expect(f.state.disposed).toBe(true);
    expect(f.state.text).toBe("pending-text");
    f.finish();
  }
  // 非输入坞调用（直接配置更新 / 取消 / 审查等）成功不影响输入坞草稿正文
  const f2 = await fixture();
  f2.update({ capabilities: { supportsReview: true } });
  f2.turn.edit("keep-my-draft");
  expect(f2.turn.review({ kind: "uncommittedChanges", branch: "", title: "", sha: "", instructions: "" })).toBe("");
  f2.reply("session_review", { sessionId: "s", generation: "g", runId: "rev-1" });
  await Promise.resolve();
  expect(f2.state.text).toBe("keep-my-draft");
  f2.finish();
});
