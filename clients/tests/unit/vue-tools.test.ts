import { afterEach, expect, it, vi } from "vitest";
import { toolPages } from "../../apps/desktop-workbench/vue/backend/blob";
import { toolDisplay } from "../../apps/desktop-workbench/vue/models/tools";
import { setup, history, side } from "../support/session-bridge";

const id = "12345678-1234-1234";
const uri = "auriga-blob://localhost/" + id;
const size = 65536;
afterEach(() => vi.unstubAllGlobals());

it("VTOOL-001 名称、预览与合同标识", () => {
  const text = "[Read] " + uri + "\nhttp://auriga-blob.localhost/" + id + "\n" +
    "auriga-blob://localhost/../test" + "x".repeat(5000) + "\ntail";
  const view = toolDisplay(text);
  expect(view.name).toBe("Read");
  expect(view.resources).toEqual([id]);
  expect(view.summary.previewText.length).toBeLessThan(1300);
  expect(view.summary.fullText).toBe(text);
  expect(view.summary.isTruncated).toBe(true);
});

function pages(fetcher: typeof fetch) {
  vi.stubGlobal("navigator", { userAgent: "Windows" });
  vi.stubGlobal("fetch", fetcher);
  return toolPages("remote 1", id, new AbortController().signal);
}

function partial(bytes: Uint8Array<ArrayBuffer>, start: number, total: number) {
  return new Response(bytes, { status: 206,
    headers: { "Content-Range": "bytes " + start + "-" + (start + bytes.length - 1) + "/" + total } });
}

it.each([0, 1])("VTOOL-002 跨段 UTF-8 与上限差 %i", async extra => {
  const data = new TextEncoder().encode("a".repeat(size - 1) + "中" + "z".repeat(3 * size - 2 + extra));
  let offset = 0;
  const source = pages(async (url, init) => {
    expect(url).toBe("http://auriga-blob.localhost/nodes/remote%201/" + id);
    expect(new Headers(init?.headers).get("Range")).toBe("bytes=" + offset + "-" + (offset + size - 1));
    expect(init).toMatchObject({ credentials: "omit", cache: "no-store", redirect: "error" });
    const start = offset;
    offset += size;
    return partial(data.slice(start, offset), start, data.length);
  });
  let result = "";
  for await (const part of source) {
    result += part.text;
    expect(part.offset).toBe(offset);
    expect(part.more).toBe(offset < size * 4);
    expect(part.capped).toBe(offset === size * 4 && !!extra);
  }
  expect(offset).toBe(size * 4);
  expect(result === new TextDecoder().decode(data.slice(0, offset))).toBe(true);
});

it.each(["offset", "total", "length", "full", "over", "invalid", "redirect", "short", "huge"])(
  "VTOOL-002 拒绝异常段 %s", async fault => {
    let i = 0;
    const source = pages(async () => {
      if (!i++) return partial(new Uint8Array([97]), 0, 100000);
      if (fault === "full") return new Response("full");
      if (fault === "redirect") return Response.redirect("https://invalid.test");
      if (fault === "length") return new Response("x", { status: 206,
        headers: { "Content-Range": "bytes 1-1/100000", "Content-Length": "2" } });
      if (fault === "short") return new Response("x", { status: 206, headers: { "Content-Range": "bytes 1-2/100000" } });
      return partial(fault === "over" ? new Uint8Array(size + 1) : new Uint8Array([fault === "invalid" ? 255 : 97]),
        fault === "offset" ? 0 : 1, fault === "huge" ? 1e18 : fault === "total" ? 200000 : 100000);
    });
    expect((await source.next()).value).toMatchObject({ text: "a", more: true });
    await expect(source.next()).rejects.toThrow();
  });

it("VTOOL-002 首段完整响应也必须有界", async () => {
  expect((await pages(async () => new Response("好")).next()).value).toMatchObject({ text: "好", more: false });
  await expect(pages(async () => new Response(new Uint8Array(size + 1))).next()).rejects.toThrow();
});

it("VTOOL-002 原消息归属和撤权", async () => {
  const f = await setup(true);
  const pending = f.actions.read(f.node().sessions[0]!);
  const data = history();
  f.reply("session_history_page", { ...data, items: [{ ...data.items[0], text: uri }] });
  f.reply("session_subagents_list", side);
  await pending;
  const item = f.s.timeline!.index.read(null, "second").item!;
  const read = f.actions.review.toolOutput;
  const signal = new AbortController().signal;
  const fetcher = vi.fn(async () => partial(new Uint8Array([97]), 0, 3));
  pages(fetcher);
  expect((await read({ ...item }, id, signal).next()).done).toBe(true);
  expect((await read(item, id + "a", signal).next()).done).toBe(true);
  expect(fetcher).not.toHaveBeenCalled();
  const stream = read(item, id, signal);
  expect((await stream.next()).value).toMatchObject({ text: "a" });
  f.switchConnection();
  expect((await stream.next()).done).toBe(true);
  expect(fetcher).toHaveBeenCalledTimes(1);
  f.dispose();
});
