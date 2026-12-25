import { afterEach, expect, it, vi } from "vitest";
import { toolPages } from "../../apps/desktop/vue/backend/blob";
import { toolDisplay } from "../../apps/desktop/vue/models/tools";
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

it("VTOOL-001 有效尾连字符完整保留，额外路径不能生成读取入口", () => {
  const resource = id + "-";
  const view = toolDisplay("[Read] " + uri + "/more\n" + uri + "-\nhttp://auriga-blob.localhost/" + resource);
  expect(view.resources).toEqual([resource]);
});

function pages(fetcher: typeof fetch) {
  vi.stubGlobal("navigator", { userAgent: "Windows" });
  vi.stubGlobal("fetch", fetcher);
  return toolPages("remote 1", id, new AbortController().signal);
}

function partial(bytes: Uint8Array<ArrayBuffer>, start: number, total: number) {
  return new Response(bytes, { status: 206,
    headers: { "Content-Type": "text/plain", "Content-Range": "bytes " + start + "-" + (start + bytes.length - 1) + "/" + total } });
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

it("VTOOL-002 合法短段后仅请求上限内剩余字节", async () => {
  let offset = 0;
  const source = pages(async (_url, init) => {
    const end = Math.min(offset + size, 4 * size) - 1;
    expect(new Headers(init?.headers).get("Range")).toBe("bytes=" + offset + "-" + end);
    const length = offset ? end + 1 - offset : size - 1;
    const start = offset;
    offset += length;
    return partial(new Uint8Array(length), start, 300000);
  });
  const lengths = [];
  for await (const part of source) {
    lengths.push(part.text.length);
    expect(part.capped).toBe(offset === 4 * size);
    expect(part.more).toBe(offset < 4 * size);
  }
  expect(lengths).toEqual([size - 1, size, size, size, 1]);
});

it.each(["offset", "total", "length", "full", "over", "binary", "invalid", "redirect", "short", "huge"])(
  "VTOOL-002 拒绝异常段 %s", async fault => {
    let i = 0;
    const source = pages(async () => {
      if (!i++) return partial(new Uint8Array([97]), 0, 100000);
      if (fault === "binary") return new Response("GIF89a", { status: 206,
        headers: { "Content-Type": "image/gif", "Content-Range": "bytes 1-6/100000" } });
      if (fault === "full") return new Response("full");
      if (fault === "redirect") return Response.redirect("https://invalid.test");
      if (fault === "length") return new Response("x", { status: 206,
        headers: { "Content-Type": "text/plain", "Content-Range": "bytes 1-1/100000", "Content-Length": "2" } });
      if (fault === "short") return new Response("x", { status: 206, headers: { "Content-Type": "text/plain", "Content-Range": "bytes 1-2/100000" } });
      return partial(fault === "over" ? new Uint8Array(size + 1) : new Uint8Array([fault === "invalid" ? 255 : 97]),
        fault === "offset" ? 0 : 1, fault === "huge" ? 1e18 : fault === "total" ? 200000 : 100000);
    });
    expect((await source.next()).value).toMatchObject({ text: "a", more: true });
    await expect(source.next()).rejects.toThrow();
  });

it("VTOOL-002 首段完整响应也必须有界", async () => {
  expect((await pages(async () => new Response("好")).next()).value).toMatchObject({ text: "好", more: false });
  await expect(pages(async () => new Response(new Uint8Array(size + 1), { headers: { "Content-Type": "text/plain" } })).next()).rejects.toThrow();
});

it.each(["connection", "timeline"])("VTOOL-002 迟到回执 %s", async mode => {
  const f = await setup(true);
  const data = history();
  const page = { ...data, items: [{ ...data.items[0], text: uri }] };
  const read = f.actions.read(f.node().sessions[0]!);
  f.reply("session_history_page", page);
  f.reply("session_subagents_list", side);
  await read;
  const item = f.s.timeline!.index.read(null, "second").item!;
  let start!: () => void;
  let release!: (value: Response) => void;
  const ready = new Promise<void>(resolve => { start = resolve; });
  const response = new Promise<Response>(resolve => { release = resolve; });
  const fetcher = vi.fn(async () => { start(); return response; });
  pages(fetcher);
  const reader = f.actions.review.toolOutput(item, id, new AbortController().signal);
  const result = reader.next();
  await ready;
  if (mode === "connection") f.switchConnection();
  else {
    const pending = f.actions.reload();
    f.reply("session_history_page", page);
    f.reply("session_subagents_list", side);
    await pending;
    expect(f.s.timeline!.index.read(null, "second").item).not.toBe(item);
  }
  release(partial(new Uint8Array([97]), 0, 3));
  expect(await result).toEqual({ done: true, value: undefined });
  expect((await reader.next()).done).toBe(true);
  expect(fetcher).toHaveBeenCalledTimes(1);
  f.dispose();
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
