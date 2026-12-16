import { expect, it } from "vitest";
import { row, setup } from "../support/session-bridge";
import { fixture } from "../support/turn";

it.each(["receipt_unavailable", "internal_unavailable"])(
  "IVW-003/017 两个附件提交后 %s，既不声称已释放也不尝试换号重发", async category => {
    let uploaded = 0;
    const f = await fixture(async () => "test-" + ++uploaded);
    try {
      f.turn.edit("原稿");
      for (const name of ["a.txt", "b.txt"]) await f.turn.attach(new File(["example"], name));
      const task = f.turn.submit();
      const submitted = f.commands("session_prompt")[0]!;
      expect(submitted.command.payload).toMatchObject({ text: "原稿", attachmentBlobIds: ["test-1", "test-2"] });
      f.deliver({ type: "command_result", requestId: submitted.requestId, outcome: {
        status: "err", category, message: "private-marker",
      } });
      await task;
      expect(f.state.uncertain).toBe(true);
      expect(f.state.text).toBe("原稿");
      expect(f.state.attachments).toHaveLength(0);
      expect(f.state.notice).toContain("核对");
      expect(f.state.notice).toContain("重新选择");
      expect(f.state.notice).not.toMatch(/private-marker|已释放|自动清理/);
      await f.turn.submit();
      expect(f.commands("session_prompt")).toHaveLength(1);
      f.turns.dispose();
      expect(f.commands("blob_lease_release")).toHaveLength(0);
    } finally { f.finish(); }
  });

it("IVW-003/017 丢弃未发送附件释放未确认时不保证到期清除", async () => {
  const f = await fixture();
  try {
    await f.turn.attach(new File(["a"], "a.txt"));
    f.turn.remove("blob");
    f.reply("blob_lease_release", { accepted: false });
    await new Promise(resolve => setTimeout(resolve, 0));
    expect(f.commands("blob_lease_release")).toHaveLength(1);
    expect(f.state.notice).toContain("未确认");
    expect(f.state.notice).not.toMatch(/将到期清理|自动清理/);
  } finally { f.finish(); }
});

it("IVW-003 P-04 配置与审批回执不可用不能当作拒绝或重发", async () => {
  const f = await setup(true);
  const api = f.directory.sessions("R", f.node().epoch)!;
  try {
    const requests = [
      api.configure(row.sessionId, { model: "选项" }),
      api.decide(row.sessionId, "a", { outcome: "cancelled" }),
    ];
    for (const sent of f.commands().slice(-2)) {
      f.deliver({ type: "command_result", requestId: sent.requestId, outcome: {
        status: "err", category: "receipt_unavailable", message: "private-marker",
      } });
    }
    expect(await Promise.all(requests)).toEqual(["unknown", "unknown"]);
    const sent = f.commands();
    expect(sent.map(frame => frame.command.action)).toEqual(["session_list", "session_config_update", "approval_decide"]);
    expect(new Set(sent.map(frame => frame.requestId)).size).toBe(3);
  } finally { f.actions.dispose(); f.directory.dispose(); }
});
