/**
 * 工作区与审阅弹窗 `ws-*` / `df-*` 大载荷 UTF-8 分片字节加载器（Rank 3 `workbench`）。
 *
 * 严格遵守：
 * - 通过原生 `fetch` + `response.arrayBuffer()` 读取原始字节并透传 `AbortSignal`；
 * - 按 `Content-Range` 分片拉取后拼接完整 `Uint8Array`，再统一执行单次 `TextDecoder("utf-8")` 解码，
 *   防止多字节 UTF-8 字符落在分片边界处被拆碎成替换字符 `\uFFFD`；
 * - Tauri 运行时走 `HostPlatformPort.resolveBlobUrl`，非 Tauri 浏览器测试走同源 `/__mock_blobs/` 桩。
 */

import { WORKSPACE_READ_FILE_MAX_BYTES } from "@auriga/contract-client";
import type { BlobTextLoader } from "./inspector/inspector-model.js";

/** 默认单次分片字节上限（与控制帧及流式网关分片预算对齐：256 KiB）。 */
export const DEFAULT_BLOB_TEXT_CHUNK_BYTES = 256 * 1024;

export interface CreateWorkbenchBlobTextLoaderOptions {
  readonly isTauriRuntime: boolean;
  readonly resolveBlobUrl: (nodeId: string, blobId: string) => string;
  readonly fetchImpl?: typeof fetch | undefined;
  readonly chunkBytes?: number | undefined;
  readonly maxBytes?: number | undefined;
}

function makeAbortError(message = "文件加载请求已取消"): Error {
  const err = new Error(message);
  err.name = "AbortError";
  return err;
}

/** 从 `Content-Range: bytes <start>-<end>/<total>` 中解析总字节数（未知返回 `null`）。 */
export function parseContentRangeTotalBytes(header: string | null): number | null {
  if (!header) {
    return null;
  }
  const match = /^bytes\s+\d+-\d+\/(\d+|\*)$/i.exec(header.trim());
  if (!match || !match[1] || match[1] === "*") {
    return null;
  }
  const parsed = Number.parseInt(match[1], 10);
  return Number.isSafeInteger(parsed) && parsed >= 0 ? parsed : null;
}

/** 构造浏览器非 Tauri 与 Tauri 共用的大文本分片加载器。 */
export function createWorkbenchBlobTextLoader(
  options: CreateWorkbenchBlobTextLoaderOptions,
): BlobTextLoader {
  const fetchFn = options.fetchImpl ?? globalThis.fetch;
  const chunkBytes = Math.max(1024, options.chunkBytes ?? DEFAULT_BLOB_TEXT_CHUNK_BYTES);
  const maxBytes = Math.max(chunkBytes, options.maxBytes ?? WORKSPACE_READ_FILE_MAX_BYTES * 2);

  return async (nodeId, blobId, signal) => {
    if (signal?.aborted) {
      throw makeAbortError();
    }

    const cleanId = encodeURIComponent(blobId);
    const targetUrl = options.isTauriRuntime
      ? options.resolveBlobUrl(nodeId, blobId)
      : `/__mock_blobs/${cleanId}${nodeId ? `?nodeId=${encodeURIComponent(nodeId)}` : ""}`;

    const chunks: Uint8Array[] = [];
    let totalCollected = 0;
    let offset = 0;

    while (true) {
      if (signal?.aborted) {
        throw makeAbortError();
      }
      const endInclusive = Math.min(offset + chunkBytes - 1, maxBytes - 1);
      const requestedLen = endInclusive - offset + 1;
      const init: RequestInit = {
        method: "GET",
        headers: {
          Range: `bytes=${offset}-${endInclusive}`,
        },
      };
      if (signal !== undefined) {
        init.signal = signal;
      }

      const response = await fetchFn(targetUrl, init);
      if (!response.ok && response.status !== 206) {
        throw new Error(
          `读取工作区大文本分片失败 (HTTP ${response.status} ${response.statusText || "Error"})`,
        );
      }

      const totalHeaderBytes = parseContentRangeTotalBytes(response.headers.get("Content-Range"));
      if (totalHeaderBytes !== null && totalHeaderBytes > maxBytes) {
        throw new Error(
          `工作区文件总大小 (${totalHeaderBytes} B) 超出安全读取上限 (${maxBytes} B)`,
        );
      }

      const buf = await response.arrayBuffer();
      if (signal?.aborted) {
        throw makeAbortError();
      }

      const bytes = new Uint8Array(buf);
      if (totalCollected + bytes.byteLength > maxBytes) {
        throw new Error(
          `工作区文件累计体积 (${totalCollected + bytes.byteLength} B) 超出安全读取上限 (${maxBytes} B)`,
        );
      }

      if (bytes.byteLength > 0) {
        chunks.push(bytes);
        totalCollected += bytes.byteLength;
      }

      // 服务端忽略 Range 直接返回 200 全文、返回空块、已读至总长度末尾或短读时停止续拉。
      if (response.status === 200 || bytes.byteLength === 0) {
        break;
      }
      offset += bytes.byteLength;
      if (totalHeaderBytes !== null) {
        if (offset >= totalHeaderBytes) {
          break;
        }
      } else if (bytes.byteLength < requestedLen) {
        break;
      } else if (offset >= maxBytes) {
        // Content-Range 未声明总长度且已读满 maxBytes 时，改发单字节探测以防出现倒挂 Range。
        if (signal?.aborted) {
          throw makeAbortError();
        }
        const probeInit: RequestInit = {
          method: "GET",
          headers: {
            Range: `bytes=${maxBytes}-${maxBytes}`,
          },
        };
        if (signal !== undefined) {
          probeInit.signal = signal;
        }
        const probeRes = await fetchFn(targetUrl, probeInit);
        if (probeRes.status === 416) {
          break;
        }
        if (!probeRes.ok && probeRes.status !== 206) {
          throw new Error(
            `读取工作区大文本分片失败 (HTTP ${probeRes.status} ${probeRes.statusText || "Error"})`,
          );
        }
        const probeBuf = await probeRes.arrayBuffer();
        if (signal?.aborted) {
          throw makeAbortError();
        }
        if (probeBuf.byteLength === 0) {
          break;
        }
        throw new Error(
          `工作区文件累计体积 (${totalCollected + probeBuf.byteLength} B) 超出安全读取上限 (${maxBytes} B)`,
        );
      }
    }

    const merged = new Uint8Array(totalCollected);
    let cursor = 0;
    for (const chunk of chunks) {
      merged.set(chunk, cursor);
      cursor += chunk.byteLength;
    }
    return new TextDecoder("utf-8", { fatal: false }).decode(merged);
  };
}
