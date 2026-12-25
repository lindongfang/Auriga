import { describe, expect, it, vi } from "vitest";
import type { HistoryDetailResult } from "@auriga/contract-client";
import {
  detailBlock, detailError, DetailInvalidated, detailName, detailWindow, messageReference, readMessageText,
  type DetailRef, type ReadHistoryDetail,
} from "../../apps/desktop/vue/actions/history-detail";
import type { Message } from "../../apps/desktop/vue/models";

const size = 65536;
const encoder = new TextEncoder();
const signal = new AbortController().signal;

function message(patch: Partial<DetailRef> = {}): Message {
  return {
    itemKey: "duplicate", anchorSeq: 8, lastItemEventSeq: 10, turnIndex: 2, kind: "user_prompt", isComplete: true,
    text: "preview", details: [{ status: "available", revision: "8-10-0", field: "message", ...patch }],
    subagentSessionId: null, delegation: null, approvalCard: null, promptStatus: null, fileDiff: null,
    turnUsage: null, compactedAtMs: null, createdAtMs: null, payloadRawBytes: null,
    planChecklist: null, elicitationCard: null, diagnosticNotice: null,
  };
}

function fixture(text: string, pageSize = size) {
  const bytes = encoder.encode(text);
  const item = message({ rawBytes: bytes.length });
  const offsets: number[] = [];
  const read: ReadHistoryDetail = async (target, reference, offset, request) => {
    expect(target).toBe(item);
    expect(reference).toBe(item.details![0]);
    expect(request.aborted).toBe(false);
    offsets.push(offset);
    const end = Math.min(offset + pageSize, bytes.length);
    const dataBase64 = btoa(String.fromCharCode(...bytes.slice(offset, end)));
    return { dataBase64, status: offset ? "complete" : "available", ...(end < bytes.length && { nextOffset: end }) };
  };
  return { bytes, item, reference: item.details![0]!, offsets, read };
}

describe("IVW-006 完整原文", () => {
  it.each(["copy", "edit", "refill"] as const)("不带引用的 %s 保留首尾空白与 Markdown", async purpose => {
    const text = "\n  **文本**\t  ";
    const item = { ...message(), text, details: null };
    expect(messageReference(item)).toBeUndefined();
    expect(await readMessageText(item, undefined, purpose)).toBe(text);
  });

  it.each([0, 65535, 65536, 65537, size * 5 + 1])("VMSG-001 按实际 %i 字节而非预览或字符数核对", async bytes => {
    const text = bytes === 0 ? "" : "a".repeat(bytes - 7) + "中🪐";
    const f = fixture(text);
    expect((await readMessageText(f.item, f.read, "copy")) === text).toBe(true);
    expect(f.offsets).toEqual(Array.from({ length: Math.max(1, Math.ceil(bytes / size)) }, (_, i) => i * size));
  });

  it.each([1, 2, 3, 5, 9])("VCTX-004 页长 %i 逐字节拆开中文、BOM 与四字节字符，末段仍严格解码", async pageSize => {
    const text = "\uFEFF  A中🪐 \uFEFF序\n  ";
    const f = fixture(text, pageSize);
    expect(await readMessageText(f.item, f.read, "refill")).toBe(text);
  });

  it("VMSG-002 编辑上限按原始字节计，未知长度可浏览和复制，不填编辑区", async () => {
    const exact = fixture("🪐".repeat(size));
    expect((await readMessageText(exact.item, exact.read, "edit")).length).toBe(size * 2);
    const over = fixture("🪐".repeat(size) + "x");
    await expect(readMessageText(over.item, over.read, "edit")).rejects.toThrow("256 KiB");
    expect(over.offsets).toEqual([]);
    const f = fixture("🌳", 1);
    f.reference.rawBytes = null;
    await expect(readMessageText(f.item, f.read, "edit")).rejects.toThrow("未知");
    expect(f.offsets).toEqual([]);
    expect(await readMessageText(f.item, f.read, "copy")).toBe("🌳");
    const window = detailWindow(f.item, f.reference, f.read);
    while (!window.view().done) await window.move("next", signal);
    expect(window.view().progress).toBe(4);
  });

  it.each(["message", "reasoning", "tool_input", "tool_output", "diff_text"] as const)(
    "%s 多于四段的正文双向有界回看且复用同修订", async field => {
      const f = fixture("中🪐<p> " + "字段".repeat(20), 16);
      f.reference.field = field;
      expect(detailName(field)).toBeTruthy();
      const window = detailWindow(f.item, f.reference, f.read);
      expect(f.offsets).toEqual([]);
      let text = "";
      while (!window.view().done) {
        const result = await window.move("next", signal);
        expect(result.pages.length).toBeLessThanOrEqual(4);
        text += result.pages.at(-1)!.text;
      }
      expect(text).toBe("中🪐<p> " + "字段".repeat(20));
      expect(window.view().earlier).toBe(true);
      while (window.view().earlier) await window.move("previous", signal);
      expect(f.offsets.at(-1)).toBe(0);
      const start = window.view();
      expect(start.later).toBe(true);
      let replay = start.pages.map(page => page.text).join("");
      while (window.view().later) replay += (await window.move("next", signal)).pages.at(-1)!.text;
      expect(replay).toBe(text);
      expect(window.view().progress).toBe(f.bytes.length);
    },
  );

  it("回看超出断点缓存的内容时重新读取，保留进度和跨段字符", async () => {
    const f = fixture("🍀".repeat(73), 1);
    const window = detailWindow(f.item, f.reference, f.read);
    while (!window.view().done) await window.move("next", signal);
    while (window.view().earlier) await window.move("previous", signal);
    expect(window.view().progress).toBe(f.bytes.length);
    expect(window.view().pages.map(page => page.text).join("")).toBe("🍀");
    expect(f.offsets.filter(value => value === 0).length).toBeGreaterThan(1);
  });
});

describe("HSEG-007 裁剪后的过程正文只供浏览", () => {
  function retained(patch: Partial<DetailRef> = {}): Message {
    return { ...message({ status: "truncated", rawBytes: 2, discardedBytes: 40, ...patch }), kind: "unknown" };
  }

  it.each(["unknown", "tool_call"] as const)("%s 只允许展开保留正文", async kind => {
    const item = { ...retained(), kind };
    const read = vi.fn<ReadHistoryDetail>(async () => ({ dataBase64: "YWI=", status: "complete" }));
    for (const purpose of ["copy", "edit", "refill"] as const) {
      await expect(readMessageText(item, read, purpose)).rejects.toThrow("裁剪");
    }
    expect(read).not.toHaveBeenCalled();
    const view = await detailWindow(item, messageReference(item)!, read).move("next", signal);
    expect(view).toMatchObject({ progress: 2, done: true, pages: [{ text: "ab" }] });
    expect(read).toHaveBeenCalledTimes(1);
  });

  it("其他字段、过期修订和不明确的保留范围拒绝读取", async () => {
    const read = vi.fn();
    const patches: Partial<DetailRef>[] = [
      { rawBytes: null }, { rawBytes: 0 }, { rawBytes: 1.5 }, { discardedBytes: 0 }, { discardedBytes: null },
      { discardedBytes: -1 }, { discardedBytes: Number.MAX_SAFE_INTEGER + 1 }, { discardedFrom: 0 },
      { discardedThrough: 1 }, { revision: "8-9-0" }, { revision: "9-10-0" }, { revision: " " },
      { status: "available" }, { field: "tool_input" }, { field: "tool_output" }, { field: "reasoning" },
    ];
    const items: Message[] = [...patches.map(retained), { ...retained(), kind: "assistant_message" },
      { ...retained(), kind: "user_prompt" }, { ...retained(), compactedAtMs: 9 }];
    for (const item of items) {
      await expect(detailWindow(item, item.details![0]!, read).move("next", signal)).rejects.toThrow();
    }
    expect(read).not.toHaveBeenCalled();
  });

  it.each(["available", "write_gap", "truncated", "compacted", "read_failed", "source_missing", "unknown"] as const)(
    "保留正文拒绝 %s 响应，不提交内容或推进偏移", async status => {
      const item = retained();
      const read: ReadHistoryDetail = async () => ({ dataBase64: "YWI=", status });
      const window = detailWindow(item, messageReference(item)!, read);
      await expect(window.move("next", signal)).rejects.toThrow();
      expect(window.view()).toMatchObject({ progress: 0, done: false, pages: [] });
    },
  );
});

describe("IVW-007 非法片段、失效与重试", () => {
  it.each([
    ["source_missing", "来源缺失"], ["write_gap", "写入缺口"], ["truncated", "裁剪"],
    ["compacted", "精简"], ["read_failed", "读取失败"], ["unknown", "状态未知"],
  ] as const)("引用或分段状态 %s 均阻止复制预览", async (status, label) => {
    const read = vi.fn(async () => ({ status, dataBase64: "YQ==" }));
    await expect(readMessageText(message({ status }), read, "copy")).rejects.toThrow(label);
    expect(read).not.toHaveBeenCalled();
    await expect(readMessageText(message({ rawBytes: 1 }), read, "copy")).rejects.toThrow(label);
    expect(read).toHaveBeenCalledTimes(1);
  });

  it.each([
    { rawBytes: -1 }, { rawBytes: 1.5 }, { rawBytes: Number.MAX_SAFE_INTEGER + 1 }, { rawBytes: NaN },
    { discardedBytes: 1 }, { discardedThrough: 0 }, { revision: "  " },
  ])("原始字节元数据或修订无效时拒绝请求 %#", async patch => {
    const read = vi.fn();
    const item = message(patch);
    expect(detailBlock(messageReference(item)!)).toBeTruthy();
    await expect(readMessageText(item, read, "copy")).rejects.toThrow();
    expect(read).not.toHaveBeenCalled();
  });

  it("拒绝伪造、重复和跨锚点引用", async () => {
    const a = message();
    const b = { ...message({ revision: "9-10-0" }), anchorSeq: 9 };
    const read = vi.fn();
    await expect(detailWindow(a, messageReference(b)!, read).move("next", signal)).rejects.toBeInstanceOf(DetailInvalidated);
    await expect(detailWindow(a, { ...messageReference(a)! }, read).move("next", signal)).rejects.toThrow();
    await expect(readMessageText({ ...a, details: [...a.details!, ...b.details!] }, read, "copy")).rejects.toThrow();
    await expect(readMessageText({ ...a, details: [...a.details!, ...a.details!] }, read, "copy")).rejects.toThrow();
    expect(read).not.toHaveBeenCalled();
  });

  it("无权与普通传输失败分开处理，不向展示层传入服务端文案", async () => {
    const denied = async () => { throw { category: "unauthorized", message: "private-marker" }; };
    await expect(readMessageText(message(), denied, "copy")).rejects.toBeInstanceOf(DetailInvalidated);
    await expect(readMessageText(message(), denied, "copy")).rejects.not.toThrow("private-marker");
  });

  const bad: [string, Partial<HistoryDetailResult>, number | null][] = [
    ["无效字符", { dataBase64: "%%" }, null], ["非规范填充", { dataBase64: "YR==" }, 1],
    ["空白", { dataBase64: "Y Q==" }, 1], ["缺少填充", { dataBase64: "YQ" }, 1],
    ["段过长", { dataBase64: btoa("\0".repeat(size + 1)) }, size + 1],
    ["末段不完整", { dataBase64: "8J8=" }, 2], ["正文损坏", { dataBase64: "/w==" }, 1],
    ["不推进", { nextOffset: 0 }, 1], ["偏移跳跃", { nextOffset: 2 }, 3],
    ["空续段", { dataBase64: "", nextOffset: 0 }, null], ["提前完成", {}, 2],
    ["多余下一位置", { nextOffset: 1 }, 1], ["超过总长", {}, 0],
  ];
  it.each(bad)("%s 不提交正文或推进位置", async (_, patch, total) => {
    const item = message({ rawBytes: total });
    const read: ReadHistoryDetail = async () => ({ dataBase64: "YQ==", status: "complete", ...patch });
    const window = detailWindow(item, messageReference(item)!, read);
    await expect(window.move("next", signal)).rejects.toThrow();
    expect(window.view()).toMatchObject({ progress: 0, done: false, pages: [] });
    await expect(readMessageText(item, read, "copy")).rejects.toThrow();
  });

  it("错段和非完整 UTF-8 不推进，重试保留上一段不完整字符", async () => {
    const f = fixture("前中", 4);
    let attempt = 0;
    const read: ReadHistoryDetail = async (...args) => {
      const part = await f.read(...args);
      if (args[2] === 4 && ++attempt === 1) return { ...part, dataBase64: "YWI=" };
      return part;
    };
    const window = detailWindow(f.item, f.reference, read);
    const first = await window.move("next", signal);
    await expect(window.move("next", signal)).rejects.toThrow("UTF-8");
    expect(window.view()).toEqual(first);
    const last = await window.move("next", signal);
    expect(last.pages.map(page => page.text).join("")).toBe("前中");
    expect(f.offsets).toEqual([0, 4, 4]);
  });

  it("取消无需等待迟到回执，不保留原始异常或继续发段", async () => {
    const f = fixture("abcdef", 1);
    const controller = new AbortController();
    let resolve!: (result: HistoryDetailResult) => void;
    const read = vi.fn<ReadHistoryDetail>(() => new Promise(done => { resolve = done; }));
    const window = detailWindow(f.item, f.reference, read);
    const pending = window.move("next", controller.signal);
    controller.abort(new Error("private-marker"));
    await expect(pending).rejects.toThrow("已取消");
    expect(read.mock.calls[0]![3].aborted).toBe(true);
    resolve({ dataBase64: "YQ==", status: "complete", nextOffset: 1 });
    expect(window.view().progress).toBe(0);
    expect(read).toHaveBeenCalledTimes(1);
    const denied = async () => { throw new Error("private-marker"); };
    await expect(readMessageText(f.item, denied, "edit")).rejects.toThrow("传输失败");
    expect(detailError(new Error("private-marker"))).not.toContain("private-marker");
  });

  it("无响应时超时并中止本段等待，未残留计时器", async () => {
    vi.useFakeTimers();
    try {
      const read = vi.fn<ReadHistoryDetail>(() => new Promise(() => {}));
      const pending = expect(readMessageText(message(), read, "copy")).rejects.toThrow("超时");
      await vi.advanceTimersByTimeAsync(30_000);
      await pending;
      expect(read.mock.calls[0]![3].aborted).toBe(true);
      expect(vi.getTimerCount()).toBe(0);
    } finally { vi.useRealTimers(); }
  });
});


describe("D18 positive synthetic long history", () => {
  it("pages four long fields byte for byte across two item revisions", async () => {
    const byteLength = 700_022;
    const pageCount = Math.ceil(byteLength / size);
    const offsets = Array.from({ length: pageCount }, (_, i) => i * size);

    function body(label: string, fill: string) {
      const head = "\uFEFF" + label + "\r\n";
      // Force a normal page break inside a four-byte code point.
      const first = head + fill.repeat(size - 1 - encoder.encode(head).length) + "\u{1F680}";
      const chunk = label + "|\u5B57|\u{1F9EA}|" + fill + "\n";
      const tail = "\r\n" + label + ":EOF\t  ";
      const room = byteLength - encoder.encode(first + tail).length;
      const chunkBytes = encoder.encode(chunk).length;
      return encoder.encode(first + chunk.repeat(Math.floor(room / chunkBytes)) + fill.repeat(room % chunkBytes) + tail);
    }

    const tool = { ...message(), itemKey: "d18-tool", kind: "tool_call" } satisfies Message;
    const unknown = {
      ...message(), itemKey: "d18-unknown", anchorSeq: 12, lastItemEventSeq: 15, kind: "unknown",
    } satisfies Message;
    const fixture = (item: Message, field: DetailRef["field"], revision: string, label: string, fill: string) => {
      const bytes = body(label, fill);
      expect(bytes.length).toBe(byteLength);
      const reference: DetailRef = { field, revision, rawBytes: byteLength, status: "available" };
      return { item, reference, bytes, label, delivered: [] as number[], decoded: [] as string[] };
    };
    const fields = [
      fixture(tool, "message", "8-10-0", "tool-message", "M"),
      fixture(tool, "tool_input", "8-10-0", "tool-input", "I"),
      fixture(tool, "tool_output", "8-10-0", "tool-output", "O"),
      fixture(unknown, "message", "12-15-0", "unknown-message", "U"),
    ];
    tool.details = fields.filter(f => f.item === tool).map(f => f.reference);
    unknown.details = fields.filter(f => f.item === unknown).map(f => f.reference);

    // Test-local fake: no real client, service, process, or filesystem.
    const read: ReadHistoryDetail = async (item, ref, offset, request) => {
      const match = fields.find(f => f.item.itemKey === item.itemKey && f.reference.field === ref.field)!;
      expect(item).toBe(match.item);
      expect(ref).toBe(match.reference);
      expect(ref.revision).toBe(item === tool ? "8-10-0" : "12-15-0");
      expect(request.aborted).toBe(false);
      expect(offset).toBe(offsets[match.delivered.length]);
      match.delivered.push(offset);
      const end = Math.min(offset + size, match.bytes.length);
      return {
        dataBase64: btoa(String.fromCharCode(...match.bytes.subarray(offset, end))),
        status: "complete",
        ...(end < match.bytes.length && { nextOffset: end }),
      };
    };

    // Interleave all four windows so a shared cursor or field mix cannot pass.
    // Browse only: this intentionally does not call copy/edit/refill on special messages.
    const windows = fields.map(f => ({ ...f, window: detailWindow(f.item, f.reference, read) }));
    for (const [index, offset] of offsets.entries()) {
      for (const f of windows) {
        const view = await f.window.move("next", signal);
        const page = view.pages.at(-1)!;
        expect(view.pages.length).toBeLessThanOrEqual(4);
        expect(view.progress).toBe(Math.min(offset + size, byteLength));
        expect(view.done).toBe(index === pageCount - 1);
        expect(page.position.offset).toBe(offset);
        expect(page.more).toBe(index !== pageCount - 1);
        f.decoded.push(page.text);
      }
    }

    for (const f of windows) {
      const result = encoder.encode(f.decoded.join(""));
      expect(result.length).toBe(byteLength);
      expect(result.every((value, i) => value === f.bytes[i]), f.label).toBe(true);
      await f.window.move("next", signal);
      expect(f.delivered).toEqual(offsets); // No further request at EOF.
    }
  });
});
