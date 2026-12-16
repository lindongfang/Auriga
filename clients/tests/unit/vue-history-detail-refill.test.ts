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
