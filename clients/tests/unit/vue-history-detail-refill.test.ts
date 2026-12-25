import { expect, it } from "vitest";
import { history, side, tick } from "../support/session-bridge";
import { fixture } from "../support/turn";

async function cancelledMessage() {
  const f = await fixture();
  const pending = f.feed.load(false);
  const page = history();
  const text = "  " + "a".repeat(65533) + "中\n正文  ";
  const bytes = new TextEncoder().encode(text);
  f.reply("session_history_page", { ...page, items: [{ ...page.items[0], kind: "user_prompt",
    text: text.slice(0, 1024), promptStatus: "cancelled_queued", isComplete: true,
    details: [{ field: "message", revision: "2-2-0", status: "available", rawBytes: bytes.length }] }] });
  f.reply("session_subagents_list", side);
  await pending;
  const item = f.feed.model.index.read(null, "second", 2).item!;
  function part(offset: number) {
    const dataBase64 = btoa(String.fromCharCode(...bytes.slice(offset, offset + 65536)));
    f.reply("history_detail", { status: "complete", dataBase64, ...(offset === 0 && { nextOffset: 65536 }) });
  }
  return { ...f, text, item, part };
}

it("VCTX-004 取消排队的预览不能回填，核对末段后才放回全部正文", async () => {
  const f = await cancelledMessage();
  try {
    const pending = f.turn.refill(f.item);
    await tick();
    expect(f.state.text.length).toBe(0);
    expect(f.commands("history_detail")).toHaveLength(1);
    f.part(0);
    await tick();
    expect(f.state.text.length).toBe(0);
    expect(f.commands("history_detail")).toHaveLength(2);
    f.part(65536);
    await pending;
    await tick();
    expect(f.state.text === f.text).toBe(true);
    expect(f.state.refillCount).toBe(1);
    expect(f.commands("session_prompt")).toHaveLength(0);
    expect(f.commands("session_revert")).toHaveLength(0);
  } finally { f.finish(); }
});

it("VCTX-004 读取期间新输入优先，迟到末段不覆盖新稿", async () => {
  const f = await cancelledMessage();
  try {
    const pending = f.turn.refill(f.item);
    await tick();
    expect(f.state.text.length).toBe(0);
    f.part(0);
    await tick();
    f.turn.edit("新稿");
    f.part(65536);
    await pending;
    await tick();
    expect(f.state.text).toBe("新稿");
    expect(f.state.refillCount).toBe(0);
  } finally { f.finish(); }
});

it.each(["cancelled_status", "revision", "load_batch", "generation", "reference_only", "attachment_only"])(
  "VCTX-004 挂起末段时发生 %s 变化后放行零回填", async kind => {
    const f = await cancelledMessage();
    try {
      const pending = f.turn.refill(f.item);
      await tick();
      f.part(0);
      await tick();
      expect(f.commands("history_detail")).toHaveLength(2);
      if (kind === "cancelled_status") {
        // 原条目取消状态变更为已派发/正常排队，不再符合取消回填资格
        f.feed.model.index.apply({
          streamId: "s",
          mergeMode: "replace",
          stamp: { generation: "g", eventSeq: 5, anchorSeq: 2 },
          delta: { itemKey: "second", kind: "user_prompt", turnIndex: 9, textDelta: "queued-now", isComplete: true, promptStatus: "queued" },
        } as never);
      } else if (kind === "revision") {
        // 原条目修订号更新
        f.feed.model.index.apply({
          streamId: "s",
          mergeMode: "replace",
          stamp: { generation: "g", eventSeq: 6, anchorSeq: 2 },
          delta: {
            itemKey: "second", kind: "user_prompt", turnIndex: 9, textDelta: "updated", isComplete: true, promptStatus: "cancelled_queued",
            details: [{ field: "message", revision: "2-6-0", status: "available", rawBytes: 7 }],
          },
        } as never);
      } else if (kind === "load_batch") {
        // 触发重新加载批次（索引对象换新）
        const reloading = f.feed.load(false);
        f.reply("session_history_page", { ...history(), items: [] });
        f.reply("session_subagents_list", side);
        await reloading;
      } else if (kind === "generation") {
        // 会话摘要换代
        f.update({ generation: "g2" });
      } else if (kind === "reference_only") {
        // 读取期间仅新增工作区引用（正文仍空），严禁覆盖
        f.state.references = ["@src/keep.ts"];
      } else if (kind === "attachment_only") {
        // 读取期间仅新增附件（正文仍空），严禁覆盖
        await f.turn.attach(new File(["x"], "keep.txt"));
      }
      f.part(65536);
      await pending;
      await tick();
      expect(f.state.text).toBe("");
      expect(f.state.refillCount).toBe(0);
      if (kind === "reference_only") expect(f.state.references).toEqual(["@src/keep.ts"]);
      if (kind === "attachment_only") expect(f.state.attachments).toHaveLength(1);
    } finally { f.finish(); }
  },
);
