/**
 * `auriga-plugin-pi` 私有共享 Pi SDK 宿主进程骨架（纯 Node.js 内置模块，零第三方依赖）。
 *
 * 边界纪律：
 * - 物理收口于 `crates/plugins/auriga-plugin-pi/host/`，严禁被任何前端 workspace 导入；
 * - 阶段 1 垂直切片接入本机官方 `@earendil-works/pi-coding-agent` SDK 时，必须复用与原生 CLI 同源的
 *   `createAgentSessionServices` 装配管线以保证 `systemPrompt + tools` 前缀字节一致；
 * - 所有 stdio JSONL 通信严格按 LF (`0x0A`) 字节切帧，绝不误切 `U+2028`/`U+2029`；
 * - 与 Rust `auriga_plugin_spi::framing::LfFrameDecoder` 保持逐项一致的防走私、CRLF 上限、逐帧保留与致命 UTF-8 校验语义；
 * - 严禁实现或调用跨工作区切换会话接口，严禁伪造工具审批拦截保安。
 */

/** 与 `auriga-plugin-spi::PLUGIN_SPI_VERSION` 强制同步的宿主握手版本号。 */
export const PLUGIN_SPI_VERSION = '1.0';

/** 默认单帧最大有效载荷字节数（4 MiB），防止异常长行引发宿主内存溢出。 */
export const DEFAULT_MAX_FRAME_BYTES = 4 * 1024 * 1024;

/** @typedef {{ readonly ok: true, readonly frame: string } | { readonly ok: false, readonly error: Error }} FrameDecodeResult */

/**
 * 严格按 `0x0A` (`\n`) 字节切分的增量 JSONL 帧解码器。
 * 相比 `readline`，可完整保留 JSON 字符串内的 `U+2028` 与 `U+2029` 字符而不误截断，
 * 同时通过丢弃超长残余、先剥 `\r` 再检上限、逐帧结果输出与致命 UTF-8 解码与 Rust SPI 保持完全一致。
 */
export class StrictLfFrameDecoder {
  /** @type {number} */
  #maxFrameBytes;
  /** @type {Buffer} */
  #buffer;
  /** @type {boolean} */
  #discardingOversized;
  /** @type {TextDecoder} */
  #utf8Decoder;

  /**
   * @param {number} [maxFrameBytes]
   */
  constructor(maxFrameBytes = DEFAULT_MAX_FRAME_BYTES) {
    if (!Number.isSafeInteger(maxFrameBytes) || maxFrameBytes < 0) {
      throw new RangeError(
        `maxFrameBytes must be a non-negative safe integer, received ${String(maxFrameBytes)}`
      );
    }
    this.#maxFrameBytes = maxFrameBytes;
    this.#buffer = Buffer.alloc(0);
    this.#discardingOversized = false;
    // ignoreBOM: true 与 Rust String::from_utf8 对齐，不静默剥离 0xEF 0xBB 0xBF
    this.#utf8Decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });
  }

  /**
   * 追加原始字节块至解码缓冲。
   * @param {Buffer | Uint8Array} chunk
   */
  push(chunk) {
    this.#buffer = Buffer.concat([this.#buffer, Buffer.from(chunk)]);
  }

  /**
   * 逐帧消费下一条完整帧或当前帧错误；无完整帧且未超限时返回 `null`。
   * @returns {FrameDecodeResult | null}
   */
  nextFrame() {
    while (true) {
      if (this.#discardingOversized) {
        const newlineIndex = this.#buffer.indexOf(0x0a);
        if (newlineIndex !== -1) {
          this.#buffer = this.#buffer.subarray(newlineIndex + 1);
          this.#discardingOversized = false;
          continue;
        }
        this.#buffer = Buffer.alloc(0);
        return null;
      }

      const newlineIndex = this.#buffer.indexOf(0x0a);
      if (newlineIndex !== -1) {
        const payloadEnd =
          newlineIndex > 0 && this.#buffer[newlineIndex - 1] === 0x0d
            ? newlineIndex - 1
            : newlineIndex;
        const payloadBytes = this.#buffer.subarray(0, payloadEnd);
        this.#buffer = this.#buffer.subarray(newlineIndex + 1);

        if (payloadBytes.length > this.#maxFrameBytes) {
          return {
            ok: false,
            error: new Error(
              `frame length ${payloadBytes.length} exceeds max ${this.#maxFrameBytes}`
            ),
          };
        }

        try {
          const frame = this.#utf8Decoder.decode(payloadBytes);
          return { ok: true, frame };
        } catch (err) {
          return {
            ok: false,
            error: err instanceof Error ? err : new Error(String(err)),
          };
        }
      }

      // 尚无 LF：若恰好超出 1 字节且末字节为 '\r'，允许等待紧随的 '\n' 构成合法最大长度 CRLF 帧
      const waitingForLfAfterCr =
        this.#buffer.length > 0 &&
        this.#buffer.length - 1 === this.#maxFrameBytes &&
        this.#buffer[this.#buffer.length - 1] === 0x0d;
      if (this.#buffer.length > this.#maxFrameBytes && !waitingForLfAfterCr) {
        const pending = this.#buffer.length;
        this.#buffer = Buffer.alloc(0);
        this.#discardingOversized = true;
        return {
          ok: false,
          error: new Error(
            `unterminated frame length ${pending} exceeds max ${this.#maxFrameBytes}`
          ),
        };
      }

      return null;
    }
  }

  /**
   * 写入字节块并返回本批全部逐帧解码结果（保留同块前置合法帧，超长尾段绝不走私）。
   * @param {Buffer | Uint8Array} chunk
   * @returns {FrameDecodeResult[]}
   */
  pushChunk(chunk) {
    this.push(chunk);
    /** @type {FrameDecodeResult[]} */
    const results = [];
    let item = this.nextFrame();
    while (item !== null) {
      results.push(item);
      item = this.nextFrame();
    }
    return results;
  }
}

/**
 * 返回宿主握手摘要，用于启动自检与版本一致性断言。
 * @returns {{ readonly spiVersion: string, readonly runtime: 'node-pi-sdk-host' }}
 */
export function describePiHostHandshake() {
  return {
    spiVersion: PLUGIN_SPI_VERSION,
    runtime: 'node-pi-sdk-host',
  };
}
