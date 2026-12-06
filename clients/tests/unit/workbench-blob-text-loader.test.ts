import { describe, expect, it } from "vitest";
import {
  createWorkbenchBlobTextLoader,
  parseContentRangeTotalBytes,
} from "../../apps/desktop-workbench/src/workbench/blob-text-loader.js";

describe("createWorkbenchBlobTextLoader", () => {
  it("parses Content-Range total bytes cleanly", () => {
    expect(parseContentRangeTotalBytes("bytes 0-1023/4096")).toBe(4096);
    expect(parseContentRangeTotalBytes("bytes 0-10/*")).toBeNull();
    expect(parseContentRangeTotalBytes("invalid")).toBeNull();
    expect(parseContentRangeTotalBytes(null)).toBeNull();
  });

  it("assembles multi-chunk 206 responses before UTF-8 decoding without splitting multi-byte chars", async () => {
    const sample = `${"中文多字节边界测试🚀".repeat(120)}尾声-Auriga`;
    const encoded = new TextEncoder().encode(sample);
    // 故意选一个落在多字节 UTF-8 字符中间的 chunk 长度（1031 字节）
    const chunkSize = 1031;
    const requestedRanges: string[] = [];
    const requestedUrls: string[] = [];

    const loader = createWorkbenchBlobTextLoader({
      isTauriRuntime: false,
      resolveBlobUrl: (nodeId, blobId) => `auriga-blob://${nodeId}/${blobId}`,
      chunkBytes: chunkSize,
      fetchImpl: async (input, init) => {
        requestedUrls.push(String(input));
        const headers = new Headers(init?.headers);
        const range = headers.get("Range") ?? "";
        requestedRanges.push(range);
        const match = /^bytes=(\d+)-(\d+)$/.exec(range);
        const start = match ? Number.parseInt(match[1] ?? "0", 10) : 0;
        const requestedEnd = match ? Number.parseInt(match[2] ?? "0", 10) : encoded.byteLength - 1;
        const endInclusive = Math.min(requestedEnd, encoded.byteLength - 1);
        const slice = encoded.slice(start, endInclusive + 1);
        return new Response(slice, {
          status: 206,
          headers: {
            "Content-Range": `bytes ${start}-${endInclusive}/${encoded.byteLength}`,
          },
        });
      },
    });

    const decoded = await loader("node-a", "blob/with space");
    expect(decoded).toBe(sample);
    expect(decoded).not.toContain("\uFFFD");
    expect(requestedRanges.length).toBeGreaterThan(2);
    expect(requestedUrls[0]).toBe("/__mock_blobs/blob%2Fwith%20space?nodeId=node-a");
  });

  it("uses resolveBlobUrl in Tauri runtime and supports 200 full responses", async () => {
    const requestedUrls: string[] = [];
    const loader = createWorkbenchBlobTextLoader({
      isTauriRuntime: true,
      resolveBlobUrl: (nodeId, blobId) => `https://asset.localhost/blob/${nodeId}/${blobId}`,
      fetchImpl: async (input) => {
        requestedUrls.push(String(input));
        return new Response("export const ok = true;\n", { status: 200 });
      },
    });

    const text = await loader("localhost", "blob-ws-1");
    expect(text).toBe("export const ok = true;\n");
    expect(requestedUrls).toEqual(["https://asset.localhost/blob/localhost/blob-ws-1"]);
  });

  it("propagates AbortSignal and rejects when aborted", async () => {
    const controller = new AbortController();
    let seenSignal: AbortSignal | undefined;

    const loader = createWorkbenchBlobTextLoader({
      isTauriRuntime: false,
      resolveBlobUrl: () => "",
      fetchImpl: async (_input, init) => {
        seenSignal = init?.signal ?? undefined;
        controller.abort();
        throw Object.assign(new Error("aborted"), { name: "AbortError" });
      },
    });

    await expect(loader("localhost", "blob-abort", controller.signal)).rejects.toThrow();
    expect(seenSignal).toBe(controller.signal);

    const preAborted = new AbortController();
    preAborted.abort();
    await expect(loader("localhost", "blob-abort", preAborted.signal)).rejects.toMatchObject({
      name: "AbortError",
    });
  });

  it("rejects payloads larger than maxBytes declared in Content-Range", async () => {
    const loader = createWorkbenchBlobTextLoader({
      isTauriRuntime: false,
      resolveBlobUrl: () => "",
      chunkBytes: 1024,
      maxBytes: 2048,
      fetchImpl: async () =>
        new Response(new Uint8Array(1024), {
          status: 206,
          headers: {
            "Content-Range": "bytes 0-1023/4096",
          },
        }),
    });

    await expect(loader("localhost", "blob-huge")).rejects.toThrow(/安全读取上限/);
  });

  it("handles unknown Content-Range total at exact maxBytes without inverted Range header", async () => {
    const requestedRanges: string[] = [];
    const payload = new Uint8Array(2048);
    payload.fill(65); // 'A'

    const loader = createWorkbenchBlobTextLoader({
      isTauriRuntime: false,
      resolveBlobUrl: () => "",
      chunkBytes: 1024,
      maxBytes: 2048,
      fetchImpl: async (_input, init) => {
        const range = new Headers(init?.headers).get("Range") ?? "";
        requestedRanges.push(range);
        const match = /^bytes=(\d+)-(\d+)$/.exec(range);
        const start = Number.parseInt(match?.[1] ?? "0", 10);
        const end = Number.parseInt(match?.[2] ?? "0", 10);
        expect(end).toBeGreaterThanOrEqual(start);
        if (start >= payload.byteLength) {
          return new Response(null, { status: 416 });
        }
        const endInclusive = Math.min(end, payload.byteLength - 1);
        return new Response(payload.slice(start, endInclusive + 1), {
          status: 206,
          headers: { "Content-Range": `bytes ${start}-${endInclusive}/*` },
        });
      },
    });

    const text = await loader("localhost", "blob-exact-max");
    expect(text).toBe("A".repeat(2048));
    expect(requestedRanges).toEqual(["bytes=0-1023", "bytes=1024-2047", "bytes=2048-2048"]);
  });

  it("rejects unknown Content-Range total when probe byte exists beyond maxBytes", async () => {
    const payload = new Uint8Array(2049);
    payload.fill(66);

    const loader = createWorkbenchBlobTextLoader({
      isTauriRuntime: false,
      resolveBlobUrl: () => "",
      chunkBytes: 1024,
      maxBytes: 2048,
      fetchImpl: async (_input, init) => {
        const range = new Headers(init?.headers).get("Range") ?? "";
        const match = /^bytes=(\d+)-(\d+)$/.exec(range);
        const start = Number.parseInt(match?.[1] ?? "0", 10);
        const end = Number.parseInt(match?.[2] ?? "0", 10);
        const endInclusive = Math.min(end, payload.byteLength - 1);
        return new Response(payload.slice(start, endInclusive + 1), {
          status: 206,
          headers: { "Content-Range": `bytes ${start}-${endInclusive}/*` },
        });
      },
    });

    await expect(loader("localhost", "blob-over-max-by-one")).rejects.toThrow(/安全读取上限/);
  });
});
