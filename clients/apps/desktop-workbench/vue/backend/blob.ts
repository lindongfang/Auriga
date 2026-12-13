import { BLOB_URI_SCHEME } from "@auriga/contract-client";

const chunk = 256 * 1024;

export async function readTextBlob(node: string, id: string, signal: AbortSignal, limit: number) {
  if ([node, id].some(part => !part || part === "." || part === ".." || /[\\/]/.test(part))) {
    throw new Error("旁路标识无效");
  }
  const uri = /windows/i.test(navigator.userAgent)
    ? "http://" + BLOB_URI_SCHEME + ".localhost" : BLOB_URI_SCHEME + "://localhost";
  const url = uri + "/nodes/" + encodeURIComponent(node) + "/" + encodeURIComponent(id);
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
