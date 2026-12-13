import { BLOB_URI_SCHEME } from "@auriga/contract-client";

const chunk = 256 * 1024;

function resource(node: string, id: string) {
  if ([node, id].some(part => !part || part === "." || part === ".." || /[\\/]/.test(part))) {
    throw new Error("旁路标识无效");
  }
  const uri = /windows/i.test(navigator.userAgent)
    ? "http://" + BLOB_URI_SCHEME + ".localhost" : BLOB_URI_SCHEME + "://localhost";
  return uri + "/nodes/" + encodeURIComponent(node) + "/" + encodeURIComponent(id);
}

export async function readTextBlob(node: string, id: string, signal: AbortSignal, limit: number) {
  const url = resource(node, id);
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let size: number | undefined;
  let offset = 0;
  let text = "";
  do {
    signal.throwIfAborted();
    const end = Math.min(offset + chunk, size ?? limit) - 1;
    const response = await fetch(url, { headers: { Range: "bytes=" + offset + "-" + end }, signal,
      redirect: "error", credentials: "omit", cache: "no-store" });
    if (response.redirected || (response.status !== 206 && (offset || response.status !== 200)) ||
        Number(response.headers.get("Content-Length")) > limit) throw new Error("旁路响应无效");
    const bytes = new Uint8Array(await response.arrayBuffer());
    signal.throwIfAborted();
    if (offset + bytes.length > limit) throw new Error("正文超限");
    if (response.status === 200) return decoder.decode(bytes);
    const range = /^bytes (\d+)-(\d+)\/(\d+)$/.exec(response.headers.get("Content-Range") ?? "");
    if (!range || !bytes.length || +range[1]! !== offset || +range[2]! !== offset + bytes.length - 1 ||
        +range[2]! > end || +range[3]! > limit || +range[2]! >= +range[3]! ||
        (size !== undefined && size !== +range[3]!)) throw new Error("分段响应无效");
    size = Number(range[3]);
    offset += bytes.length;
    text += decoder.decode(bytes, { stream: offset < size });
  } while (offset < size);
  return text;
}

const page = 64 * 1024;
const ceiling = 4 * page;

async function boundedBytes(response: Response, max: number) {
  const declared = response.headers.get("Content-Length");
  const invalid = new Error("工具输出长度无效");
  if (declared !== null && (!/^\d+$/.test(declared) || Number(declared) > max)) {
    await response.body?.cancel();
    throw invalid;
  }
  const reader = response.body?.getReader();
  const result = new Uint8Array(max);
  let size = 0;
  if (reader) {
    try {
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        if (size + value.length > max) {
          await reader.cancel();
          throw invalid;
        }
        result.set(value, size);
        size += value.length;
      }
    } finally { reader.releaseLock(); }
  }
  if (declared !== null && Number(declared) !== size) throw invalid;
  return result.subarray(0, size);
}

export async function* toolPages(node: string, id: string, signal: AbortSignal) {
  if (!/^[a-z0-9-]{16,64}$/.test(id)) throw new Error("工具资源无效");
  const url = resource(node, id);
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let total: number | undefined;
  let offset = 0;
  while (offset < ceiling) {
    signal.throwIfAborted();
    const end = Math.min(offset + page, ceiling, total ?? ceiling) - 1;
    const response = await fetch(url, { headers: { Range: "bytes=" + offset + "-" + end },
      signal, redirect: "error", credentials: "omit", cache: "no-store" });
    signal.throwIfAborted();
    const range = /^bytes (\d+)-(\d+)\/(\d+)$/.exec(response.headers.get("Content-Range") ?? "");
    const mime = response.headers.get("Content-Type")?.split(";")[0]?.trim().toLowerCase();
    const full = response.status === 200 && offset === 0 && !response.headers.has("Content-Range");
    if (mime !== "text/plain" || response.redirected || (!full && (response.status !== 206 || !range ||
        Number(range[1]) !== offset || Number(range[2]) < offset || Number(range[2]) > end ||
        !Number.isSafeInteger(Number(range[3])) || Number(range[3]) <= Number(range[2]) ||
        (total !== undefined && Number(range[3]) !== total)))) {
      await response.body?.cancel();
      throw new Error("工具分段无效");
    }
    const bytes = await boundedBytes(response, end - offset + 1);
    signal.throwIfAborted();
    offset += bytes.length;
    if (!full && offset !== Number(range?.[2]) + 1) throw new Error("工具分段长度不符");
    total = full ? offset : Number(range?.[3]);
    const more = offset < total;
    const text = decoder.decode(bytes, { stream: more });
    yield { text, offset, total, more: more && offset < ceiling, capped: more && offset === ceiling };
    if (!more) return;
  }
}
