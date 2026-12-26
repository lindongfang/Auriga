import { expect, it } from "vitest";
import { row, setup } from "../support/session-bridge";
import { fixture } from "../support/turn";

// 两张独立的 1×1 灰度 PNG，按黑、白顺序暂存。
const images = [
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAADUlEQVR4AQECAP3/AAAAAgABfgUN0gAAAABJRU5ErkJggg==",
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAADUlEQVR4AQECAP3/AP8BAQEAYIcStQAAAABJRU5ErkJggg==",
].map((data, i) => new File([Uint8Array.from(atob(data), c => c.charCodeAt(0))], i ? "a.png" : "z.png", { type: "image/png" }));

// 与节点 formal.rs、driver_model_permission_switch 对照。拒绝回执没有附件认领时点。
it.each([
  ["ok", "成功对照"],
  ["capability_unsupported", "提交提示词失败"],
  ["capability_unsupported", "private-marker"],
  ["unauthorized", "private-marker"],
  ["invalid_request", "private-marker"],
  ["harness_auth_required", "private-marker"],
  ["harness_tos_restricted", "private-marker"],
  ["harness_quota_exhausted", "private-marker"],
  ["internal_unavailable", "private-marker"],
  ["receipt_unavailable", "原操作结果不可用，请核实状态，勿自动重发"],
])("IVW-017 既有会话两图提交 %s / %s", async (category, message) => {
  const ids = ["blob-z", "blob-a"];
  let uploaded = 0;
  const f = await fixture(async (node, _id, bytes, mediaType) => {
    expect(node).toBe("R");
    expect(mediaType).toBe("image/png");
    expect(bytes).toEqual(new Uint8Array(await images[uploaded]!.arrayBuffer()));
    return ids[uploaded++]!;
  });
  try {
    f.update({ capabilities: { supportsImageAttachments: true } });
    f.turn.edit("原稿");
    for (const image of images) await f.turn.attach(image);
    expect(f.state.attachments.map(a => [a.name, a.image])).toEqual([["z.png", true], ["a.png", true]]);
    const task = f.turn.submit();
    const request = f.commands("session_prompt")[0]!;
    expect(request.command.payload).toEqual({ sessionId: row.sessionId, text: "原稿", attachmentBlobIds: ids });
    expect(f.commands("blob_lease_release")).toEqual([]);
    const accepted = category === "ok";
    if (accepted) f.reply("session_prompt", { sessionId: row.sessionId, runId: "accepted" });
    else f.deliver({ type: "command_result", requestId: request.requestId, outcome: { status: "err", category, message } });
    await task;
    expect(f.state.pending).toBe(false);
    expect(f.state.text).toBe(accepted ? "" : "原稿");
    expect(f.feed.following).toBe(accepted);
    expect(f.state.notice).not.toMatch(/private-marker|已释放|自动清理|自动释放|已认领|未认领/);
    if (!accepted) expect(f.state.notice).not.toMatch(/已交付|已发送/);
    expect(f.commands("blob_lease_release")).toEqual([]);
    const rejected = !accepted && !["internal_unavailable", "receipt_unavailable"].includes(category);
    if (accepted) {
      expect(f.state.uncertain).toBe(false);
      expect(f.state.attachments).toEqual([]);
    } else if (rejected) {
      expect(f.state.uncertain).toBe(false);
      expect(f.state.notice).toContain(message === "提交提示词失败" ? "失败" : "拒绝");
      expect(f.state.notice).toContain("核对");
      expect(f.state.notice).toContain("重新选择");
      expect(f.state.attachments.map(a => a.blobId)).toEqual(ids);
      expect(f.state.attachments.map(a => a.lease)).toEqual(["unconfirmed", "unconfirmed"]);
      expect(f.state.attachments.map(a => a.file)).toEqual(images);
      const retry = f.turn.submit();
      expect(f.commands("session_prompt")).toEqual([request]);
      await retry;
    } else {
      expect(f.state.uncertain).toBe(true);
      expect(f.state.notice).toContain("核对");
      expect(f.state.notice).toContain("重新选择");
      expect(f.state.attachments).toEqual([]);
      await f.turn.submit();
      f.turn.checked();
      expect(f.state.attachments).toEqual([]);
    }
    for (const id of ids) f.turn.remove(id);
    expect(f.state.attachments).toEqual([]);
    f.turns.dispose();
    expect(f.commands("blob_lease_release")).toEqual([]);
    expect(f.commands("session_prompt")).toEqual([request]);
    expect(uploaded).toBe(2);
  } finally { f.finish(); }
});

it("NPKG-Q01 工作目录启动结果未确认时保留正文并给出明确提示，不自动重发", async () => {
  const f = await fixture();
  try {
    f.turn.edit("长路径草稿");
    await f.turn.attach(new File(["draft"], "draft.txt", { type: "text/plain" }));
    const task = f.turn.submit();
    const request = f.commands("session_prompt")[0]!;
    f.deliver({ type: "command_result", requestId: request.requestId, outcome: {
      status: "err", category: "internal_unavailable", message: "提交提示词失败",
    } });
    await task;
    expect(f.state.text).toBe("长路径草稿");
    expect(f.state.uncertain).toBe(true);
    expect(f.state.notice).toContain("提交未完成");
    expect(f.state.notice).toContain("Windows");
    expect(f.state.notice).toContain("工作目录");
    expect(f.state.notice).toContain("正文已保留");
    expect(f.state.notice).toContain("不会自动重发");
    expect(f.state.attachments).toEqual([]);
    expect(f.commands("session_prompt")).toEqual([request]);
  } finally { f.finish(); }
});

it.each(["remove", "dispose", "late", "replace"])("VPRM-004 已派发拒绝后仅新选附件有临时租约 %s", async mode => {
  let count = 0;
  const f = await fixture(async () => "file-" + ++count);
  try {
    f.update({ isRunning: true, capabilities: { optionDescriptors: [
      { key: "tag", scope: "turn", label: "标签", choices: [] },
    ] } });
    f.turn.pickOption("turn", { tag: "explicit" });
    f.turn.edit("  draft  ");
    const file = new File(["a"], "same.txt");
    await f.turn.attach(file);
    const first = f.turn.submit();
    if (mode === "late") f.turns.dispose();
    f.reply("session_prompt", {}, true);
    await first;
    if (mode !== "late") {
      expect(f.state.text).toBe("  draft  ");
      expect(f.state.turnOptions).toEqual({ tag: "explicit" });
      await f.turn.attach(file);
      expect(f.state.attachments.map(a => a.lease)).toEqual(["unconfirmed", "temporary"]);
      const retry = f.turn.submit();
      expect(f.commands("session_prompt")).toHaveLength(1);
      await retry;
      if (mode === "remove") f.turns.releaseDrafts("R");
      if (mode === "replace") {
        f.turn.remove("file-1");
        const next = f.turn.submit();
        expect(f.commands("session_prompt")[1]?.command.payload).toEqual({
          sessionId: "s", text: "  draft  ", attachmentBlobIds: ["file-2"], turnOptions: { tag: "explicit" },
        });
        f.reply("session_prompt", { sessionId: "s", runId: "accepted" });
        await next;
        expect(f.state.turnOptions).toEqual({});
      }
    }
    f.turns.dispose();
    expect(f.state.attachments).toEqual([]);
    expect(f.state.turnOptions).toEqual({});
    const releases = f.commands("blob_lease_release").map(c => c.command.payload);
    expect(releases).toEqual(["remove", "dispose"].includes(mode) ? [{ blobId: "file-2" }] : []);
    if (releases.length) f.reply("blob_lease_release", { accepted: true });
  } finally { f.finish(); }
});

it("VPRM-003/004 满队列时仍可移除未派发附件，未受影响的附件可继续提交", async () => {
  let count = 0;
  const f = await fixture(async () => "file-" + ++count);
  try {
    f.turn.edit("queue");
    for (const name of ["first", "second"]) await f.turn.attach(new File(["x"], name));
    f.update({ isRunning: true, queuedInputs: 3 });
    await f.turn.submit();
    expect(f.commands("session_prompt")).toHaveLength(0);
    expect(f.state.attachments.map(a => a.lease)).toEqual(["temporary", "temporary"]);
    f.turn.remove("file-1");
    expect(f.commands("blob_lease_release").map(c => c.command.payload)).toEqual([{ blobId: "file-1" }]);
    f.reply("blob_lease_release", { accepted: true });
    f.update({ isRunning: true, queuedInputs: 2 });
    const submit = f.turn.submit();
    expect(f.commands("session_prompt")[0]?.command.payload).toMatchObject({ attachmentBlobIds: ["file-2"] });
    f.reply("session_prompt", { sessionId: "s", runId: "queued" });
    await submit;
    expect(f.commands("blob_lease_release")).toHaveLength(1);
  } finally { f.finish(); }
});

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
