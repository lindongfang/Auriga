import { expect, it } from "vitest";
import { row, setup } from "../support/session-bridge";
import { fixture } from "../support/turn";

// 两张独立的 1×1 灰度 PNG，按黑、白顺序暂存。
const images = [
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAADUlEQVR4AQECAP3/AAAAAgABfgUN0gAAAABJRU5ErkJggg==",
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAADUlEQVR4AQECAP3/AP8BAQEAYIcStQAAAABJRU5ErkJggg==",
].map((data, i) => new File([Uint8Array.from(atob(data), c => c.charCodeAt(0))], i ? "a.png" : "z.png", { type: "image/png" }));

// 与节点 formal.rs 对照。登记失败会返回通用 internal_unavailable，客户端没有认领时点。
it.each([
  ["ok", "成功对照"],
  ["capability_unsupported", "提交提示词失败"],
  ["internal_unavailable", "提交提示词失败"],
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
    const rejected = category === "capability_unsupported";
    if (accepted) {
      expect(f.state.uncertain).toBe(false);
      expect(f.state.attachments).toEqual([]);
    } else if (rejected) {
      expect(f.state.uncertain).toBe(false);
      expect(f.state.notice).toContain("失败");
      expect(f.state.attachments.map(a => a.blobId)).toEqual(ids);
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
    f.turns.dispose();
    const releases = f.commands("blob_lease_release");
    expect(releases.map(command => command.command.payload)).toEqual(rejected ? ids.map(blobId => ({ blobId })) : []);
    releases.forEach((_, i) => f.reply("blob_lease_release", { accepted: true }, false, i));
    expect(f.commands("session_prompt")).toEqual([request]);
    expect(uploaded).toBe(2);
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
