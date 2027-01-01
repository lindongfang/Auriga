import { randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { lstatSync, readFileSync, realpathSync, statSync, watchFile, unwatchFile } from 'node:fs';
import { open } from 'node:fs/promises';
import { homedir } from 'node:os';
import { basename, extname, isAbsolute, join, relative, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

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

/**
 * @typedef {{cwd: string, trusted: boolean}} Workspace
 * @typedef {{type: string, [key: string]: any}} Event
 * @typedef {(event: Event) => void} Emit
 * @typedef {{id: string, parentId?: string | null, type: string, cwd?: string, message?: any}} Entry
 * @typedef {{signal?: AbortSignal, timeout?: number}} DialogOptions
 * @typedef {{provider: string, id: string}} Model
 * @typedef {{cwd: string, id: string, path: string, name?: string, firstMessage: string}} SessionInfo
 * @typedef {{id: number, command: string, session: string, workspace: Workspace, native?: string, turn: string, text: string, attachments: string[], config: Record<string, string | null>, interaction: string, reply?: string | boolean}} Request
 */

/** 仅从本机官方安装目录装载，工作区 node_modules 不参与解析。 */
export async function loadSdk() {
  const root = process.env.PI_MANAGED_INSTALL_ROOT || join(homedir(), '.pi', 'agent', 'install');
  const version = readFileSync(join(root, 'current-version'), 'utf8').trim();
  if (!/^1\.\d+\.\d+(?:[-+][\w.-]+)?$/.test(version)) throw new Error('不兼容的 Pi SDK 版本');
  const packageRoot = resolve(root, 'releases', version, 'node_modules', '@earendil-works', 'pi-coding-agent');
  const dist = join(packageRoot, 'dist');
  const sdk = await import(pathToFileURL(join(dist, 'index.js')).href);
  const { builtInExtensions } = await import(pathToFileURL(join(dist, 'extensions', 'index.js')).href);
  const required = [sdk.createAgentSessionServices, sdk.createAgentSessionFromServices,
    sdk.ModelRuntime?.create, sdk.SessionManager?.list, sdk.SessionManager?.findById,
    sdk.SettingsManager?.create, sdk.SessionManager?.open, sdk.SessionManager?.create];
  if (version !== sdk.VERSION || !Array.isArray(builtInExtensions) || required.some(f => typeof f !== 'function')) {
    throw new Error('Pi SDK 导出签名不兼容');
  }
  // The embedded host's argv[1] is a byte count, so extensions cannot discover the SDK from it.
  if (!process.env.PI_SUBAGENTS_PI_CODING_AGENT_PACKAGE_ROOT?.trim()) {
    process.env.PI_SUBAGENTS_PI_CODING_AGENT_PACKAGE_ROOT = packageRoot;
  }
  return { ...sdk, builtInExtensions };
}

/** @param {string} path */
function cwdKey(path) {
  return isAbsolute(path) && !path.split(/[\\/]/).includes('..') ? resolve(path).toLowerCase() : null;
}

/** @param {string} agentDir @param {string} cwd */
export function defaultDirectory(agentDir, cwd) {
  return join(agentDir, 'sessions', '--' + resolve(cwd).replace(/^[/\\]/, '').replace(/[/\\:]/g, '-') + '--');
}

/** @param {string} path */
function stamp(path) {
  const stat = statSync(path, { throwIfNoEntry: false });
  return stat ? stat.mtimeMs + ':' + stat.size : '';
}

/** @param {string} path @param {string} cwd @param {string} id @returns {Entry[]} */
export function readEntries(path, cwd, id) {
  if (!lstatSync(path).isFile()) throw new Error('Pi 会话文件无效');
  const rows = readFileSync(path, 'utf8').split('\n').filter(line => line.trim()).map(line => JSON.parse(line));
  const header = rows.shift();
  if (header?.type !== 'session' || header.id !== id || !header.cwd || !cwdKey(cwd) ||
      cwdKey(header.cwd) !== cwdKey(cwd)) throw new Error('Pi 会话工作区不匹配');
  return rows;
}

/** @param {Entry[]} entries @param {string | undefined} previous */
export function hasBranch(entries, previous) {
  let i = previous ? entries.findIndex(row => row.id === previous) + 1 : 0;
  if (previous && !i) return true;
  for (; i < entries.length; i++) {
    if (entries[i].parentId !== (entries[i - 1]?.id ?? null)) return true;
  }
  return false;
}

/** @param {any} message */
function displayText(message) {
  if (typeof message.content === 'string') return message.content;
  if (!Array.isArray(message.content)) return String(message.output ?? message.errorMessage ?? '');
  return message.content.filter(/** @param {any} part */ part => part.type !== 'thinking')
    .map(/** @param {any} part */ part => {
      if (part.type === 'toolCall') return part.name + ' ' + JSON.stringify(part.arguments);
      return part.text ?? '[' + part.type + ']';
    }).join('\n') || message.errorMessage || '';
}

/** @param {Entry[]} entries */
export function projectHistory(entries) {
  const byId = new Map(entries.map(entry => [entry.id, entry]));
  const result = [];
  let row = entries.at(-1);
  while (row) {
    if (row.message && row.message.role !== 'system') result.push({ role: row.message.role, text: displayText(row.message) });
    if (!row.parentId) break;
    byId.delete(row.id);
    row = byId.get(row.parentId);
    if (!row) throw new Error('Pi 会话父链损坏');
  }
  return result.reverse();
}

export class Dialogs {
  /** @type {Map<string, (reply?: string | boolean) => void>} */
  pending = new Map();
  /** @param {Emit} emit @param {AbortSignal} signal @param {number} [timeout] */
  constructor(emit, signal, timeout = 120000) {
    this.emit = emit;
    this.signal = signal;
    this.timeout = timeout;
  }

  /** @param {string} id @param {string | boolean} [reply] */
  answer(id, reply) {
    const pending = this.pending.get(id);
    if (!pending) throw new Error('Pi 交互已结束');
    pending(reply);
  }

  /** @param {string} kind @param {string} title @param {string[]} options @param {object} detail @param {DialogOptions} [opts] */
  ask(kind, title, options, detail, opts) {
    const deny = kind === 'confirm' ? false : undefined;
    const signal = opts?.signal ? AbortSignal.any([this.signal, opts.signal]) : this.signal;
    if (signal.aborted) return Promise.resolve(deny);
    const requestId = randomUUID();
    return new Promise(resolve => {
      const duration = Math.max(0, Math.min(opts?.timeout ?? this.timeout, this.timeout));
      const expires_at = Math.floor((Date.now() + duration) / 1000);
      const dismiss = (/** @type {boolean} */ timed_out) => {
        this.pending.get(requestId)?.();
        this.emit({ type: 'dismiss', request_id: requestId, timed_out });
      };
      const cancel = () => dismiss(false);
      const timer = setTimeout(() => dismiss(true), duration);
      signal.addEventListener('abort', cancel, { once: true });
      this.pending.set(requestId, reply => {
        clearTimeout(timer);
        signal.removeEventListener('abort', cancel);
        this.pending.delete(requestId);
        if (kind === 'confirm') resolve(reply === true);
        else resolve(typeof reply === 'string' && (kind !== 'select' || options.includes(reply)) ? reply : deny);
      });
      this.emit({ type: 'interaction', request_id: requestId, kind, title, options, detail, expires_at });
    });
  }

  /** @param {any} theme */
  ui(theme) {
    const methods = {
      theme,
      confirm: (/** @type {string} */ title, /** @type {string} */ message, /** @type {DialogOptions} */ opts) =>
        this.ask('confirm', title, [], { message }, opts),
      input: (/** @type {string} */ title, /** @type {string} */ placeholder, /** @type {DialogOptions} */ opts) =>
        this.ask('input', title, [], { placeholder }, opts),
      editor: (/** @type {string} */ title, /** @type {string} */ prefill, /** @type {DialogOptions} */ opts) =>
        this.ask('editor', title, [], { prefill }, opts),
      select: (/** @type {string} */ title, /** @type {string[]} */ options, /** @type {DialogOptions} */ opts) =>
        this.ask('select', title, options, {}, opts),
      getEditorText: () => '',
      getToolsExpanded: () => false,
      getAllThemes: () => [],
      getTheme: () => undefined,
      setTheme: () => ({ success: false, error: 'Remote session' }),
      onTerminalInput: () => () => {},
      custom: async () => undefined,
    };
    const updates = ['notify', 'setStatus', 'setWidget', 'setTitle', 'setWorkingMessage',
      'setWorkingVisible', 'setWorkingIndicator', 'setHiddenThinkingLabel', 'setEditorText',
      'pasteToEditor', 'setToolsExpanded', 'setFooter', 'setHeader', 'setEditorComponent',
      'addAutocompleteProvider'];
    return Object.assign(methods, Object.fromEntries(updates.map(name => [
      name, (/** @type {unknown[]} */ ...args) => this.emit({ type: 'extension', name, detail: args }),
    ])));
  }
}

/** @param {any} sdk @param {Workspace} workspace */
function storage(sdk, { cwd, trusted }) {
  const agentDir = sdk.getAgentDir();
  const settingsManager = sdk.SettingsManager.create(cwd, agentDir, { projectTrusted: trusted });
  const fallback = defaultDirectory(agentDir, cwd);
  const sessionDir = trusted
    ? process.env.PI_CODING_AGENT_SESSION_DIR || settingsManager.getSessionDir() || fallback
    : fallback;
  return { cwd, agentDir, settingsManager, sessionDir };
}

/** @param {any} sdk @param {Workspace} workspace @param {string | undefined} native */
function locate(sdk, workspace, native) {
  if (!native) throw new Error('Pi 会话尚未落盘');
  const { cwd } = workspace;
  const sessionDir = workspace.trusted
    ? storage(sdk, workspace).sessionDir
    : defaultDirectory(sdk.getAgentDir(), cwd);
  const path = sdk.SessionManager.findById(cwd, native, sessionDir);
  if (!path) throw new Error('找不到 Pi 原生会话');
  return { path, entries: readEntries(path, cwd, native) };
}

/** @param {any} sdk @param {any} runtime @param {Workspace} workspace */
async function services(sdk, runtime, workspace) {
  const { cwd, agentDir, settingsManager, sessionDir } = storage(sdk, workspace);
  const eventBus = workspace.trusted ? sdk.createEventBus?.() : undefined;
  const services = await sdk.createAgentSessionServices({
    cwd, agentDir, settingsManager, modelRuntime: runtime,
    resourceLoaderOptions: {
      packageCommandOutput: 'capture',
      noExtensions: !workspace.trusted,
      extensionFactories: sdk.builtInExtensions,
      eventBus,
    },
  });
  return { services, sessionDir, eventBus };
}

/** @param {any} session @param {Record<string, string | null>} config @param {boolean} defaultCompaction */
export async function applyPatch(session, config, defaultCompaction) {
  if (config.model) {
    const slash = config.model.indexOf('/');
    const model = session.modelRuntime.getModel(config.model.slice(0, slash), config.model.slice(slash + 1));
    if (slash <= 0 || !model) throw new Error('Pi 模型不可用');
    await session.setModel(model);
  }
  const settings = session.settingsManager;
  if ('thinkingLevel' in config) {
    const level = config.thinkingLevel ?? settings.getDefaultThinkingLevel() ?? 'off';
    if (!session.getAvailableThinkingLevels().includes(level)) throw new Error('Pi 不支持此思考档位');
    session.setThinkingLevel(level);
  }
  for (const key of ['steeringMode', 'followUpMode']) {
    if (!(key in config)) continue;
    const mode = config[key] ?? (key === 'steeringMode' ? settings.getSteeringMode() : settings.getFollowUpMode());
    if (!['all', 'one-at-a-time'].includes(mode)) throw new Error('无效队列模式');
    session.agent[key] = mode;
  }
  if ('autoCompaction' in config) {
    const value = config.autoCompaction;
    if (value !== null && !['true', 'false'].includes(value)) throw new Error('无效压缩模式');
    settings.applyOverrides({ compaction: { enabled: value === null ? defaultCompaction : value === 'true' } });
  }
}

const imageTypes = new Map([['.png', 'image/png'], ['.jpg', 'image/jpeg'], ['.jpeg', 'image/jpeg'],
  ['.gif', 'image/gif'], ['.webp', 'image/webp']]);

/** @param {Request} request */
async function prepareInput({ text, attachments, workspace }) {
  /** @type {{type: 'image', mimeType: string, data: string}[]} */
  const images = [];
  if (!attachments.length) return { text, images };
  const cwd = realpathSync.native(workspace.cwd);
  let size = 0;
  for (const name of attachments) {
    if (isAbsolute(name) || name.includes(':') || name.split(/[\\/]/).includes('..')) throw new Error('无效附件路径');
    const path = realpathSync.native(join(cwd, name));
    const local = relative(cwd, path);
    if (isAbsolute(local) || local.split(/[\\/]/)[0] === '..') throw new Error('附件越界');
    const file = await open(path, 'r');
    try {
      const meta = await file.stat({ bigint: true });
      const current = statSync(path, { bigint: true });
      if (!meta.isFile() || meta.dev !== current.dev || meta.ino !== current.ino || realpathSync.native(path) !== path) {
        throw new Error('附件路径发生变化');
      }
      size += Number(meta.size);
      if (size > 8 * 1024 * 1024) throw new Error('Pi 附件总量超过 8 MiB');
      const content = await file.readFile();
      const mimeType = imageTypes.get(extname(local).toLowerCase());
      if (mimeType) {
        images.push({ type: 'image', mimeType, data: content.toString('base64') });
      } else {
        text += '\n<file name="' + path + '">\n' + new TextDecoder('utf-8', { fatal: true }).decode(content) + '\n</file>\n';
      }
    } finally {
      await file.close();
    }
  }
  return { text, images };
}

class Slot {
  /** @type {any} */
  session;
  /** @type {AbortController | undefined} */
  active;
  /** @type {string | undefined} */
  watched;
  observing = false;
  defaultCompaction = true;
  version = '';
  scope = '';
  bound = false;
  turn = '';
  /** @type {string | undefined} */
  writing;
  /** @type {Set<string>} */
  tasks = new Set();
  tracking = false;
  /** @type {AbortController | undefined} */
  continuation;
  /** @type {string | undefined} */
  wake;
  /** @type {string | undefined} */
  leaf;
  /** @type {Dialogs | undefined} */
  dialogs;

  /** @param {(event: Event, turn: string, task_id?: string) => void} send */
  constructor(send) {
    this.send = send;
  }

  /** @param {Event} event */
  emit(event) {
    // An extension can ask for input in its agent_start hook before SDK subscribers run.
    if (event.type === 'interaction' && this.session?.isStreaming) this.beginWake();
    const task = this.wake ?? (this.tasks.size === 1 ? this.tasks.values().next().value : undefined);
    this.send(event, this.turn, this.active ? undefined : task);
  }

  beginWake() {
    if (this.active || !this.tasks.size || this.wake) return;
    this.wake = randomUUID();
    this.task(this.wake, true);
  }

  announce() {
    if (!this.tracking) return;
    this.send({ type: 'tracking' }, this.turn);
    for (const task_id of this.tasks) {
      this.send({ type: 'task_started', task_id, writer: task_id === this.wake }, this.turn);
    }
  }

  /** @param {string} id @param {boolean} started */
  task(id, started) {
    if (typeof id !== 'string' || !id || id.length > 256 || this.tasks.has(id) === started) return;
    if (started) {
      if (!this.active && !this.tasks.size) return;
      this.tasks.add(id);
    } else {
      this.tasks.delete(id);
      if (!this.tasks.size) {
        this.continuation?.abort();
        this.continuation = undefined;
      }
    }
    this.send({ type: started ? 'task_started' : 'task_ended', task_id: id, writer: id === this.wake }, this.turn);
  }

  /** @param {any} session @param {any} bus */
  track(session, bus) {
    if (!bus || !session.getAllTools?.().some((/** @type {any} */ tool) =>
      tool.name === 'subagent' && basename(tool.sourceInfo?.baseDir ?? '') === 'pi-subagents')) return;
    this.tracking = true;
    bus.on('task:subagent:lifecycle', (/** @type {any} */ data) => {
      if (this.session !== session || data?.mode !== 'foreground') return;
      if (data.status === 'started') this.task(data.id, true);
      if (['completed', 'failed', 'aborted'].includes(data.status)) this.task(data.id, false);
    });
    const owned = (/** @type {any} */ data) => this.session === session && data?.sessionId ===
      (session.sessionFile ?? session.sessionId);
    bus.on('subagent:async-started', (/** @type {any} */ data) => {
      if (owned(data)) this.task(data.id, true);
    });
    bus.on('subagent:async-complete', async (/** @type {any} */ data) => {
      if (!owned(data) || !this.tasks.has(data.id) || (data.runId && data.runId !== data.id)) return;
      // A result can already have restarted the parent before the extension announces completion.
      await session.waitForIdle();
      if (owned(data)) this.task(data.id, false);
    });
  }

  changed = () => {
    if (this.watched && !this.active && !this.wake && stamp(this.watched) !== this.version) {
      this.send({ type: 'external' }, '');
    }
  };

  /** @param {string} path */
  watch(path) {
    if (this.watched === path) return;
    if (this.watched) unwatchFile(this.watched, this.changed);
    this.watched = path;
    watchFile(path, { interval: 500, persistent: false }, this.changed);
  }

  unwatch() {
    if (this.watched) unwatchFile(this.watched, this.changed);
    this.watched = undefined;
  }

  dispose() {
    this.unwatch();
    this.continuation?.abort();
    this.continuation = undefined;
    this.tracking = false;
    this.tasks.clear();
    this.wake = undefined;
    this.leaf = undefined;
    this.dialogs = undefined;
    const session = this.session;
    this.session = undefined;
    session?.dispose();
    this.bound = false;
  }

  /** @param {string} cwd @param {string | undefined} before */
  checkpoint(cwd, before) {
    const session = this.session;
    const version = stamp(session.sessionFile);
    const entries = readEntries(session.sessionFile, cwd, session.sessionId);
    if (hasBranch(entries, before) || entries.at(-1)?.id !== session.sessionManager.getLeafId()) {
      this.version = '';
      this.send({ type: 'diverged', text: '检测到 Pi 会话并发分叉，请核对会话父链。' }, this.turn);
      return;
    }
    this.leaf = entries.at(-1)?.id;
    this.version = version;
  }

  /** @param {Event} event @param {string} cwd */
  stream(event, cwd) {
    const emit = (/** @type {Event} */ value) => this.emit(value);
    if (event.type === 'agent_start') this.beginWake();
    if (!this.bound && stamp(this.session.sessionFile)) {
      this.bound = true;
      emit({ type: 'bound', native: this.session.sessionId });
    }
    if (event.type === 'message_update') {
      const { type, delta } = event.assistantMessageEvent;
      if (type === 'text_delta') emit({ type: 'text', text: delta });
      if (type === 'thinking_delta') emit({ type: 'thinking', text: delta });
    } else if (event.type.startsWith('tool_execution_')) {
      const content = event.partialResult || event.result;
      emit({ type: 'tool', text: content ? displayText(content) : event.toolName + ' ' + JSON.stringify(event.args) });
    } else if (!['message_end', 'message_start', 'agent_start', 'agent_end', 'turn_start', 'turn_end'].includes(event.type)) {
      emit({ type: 'extension', name: event.type, detail: event });
    }
    if (this.wake && event.type === 'agent_settled') {
      try {
        this.checkpoint(cwd, this.leaf);
      } catch (error) {
        this.version = '';
        this.send({ type: 'diverged', text: String(error) }, this.turn);
      }
      this.task(this.wake, false);
      this.wake = undefined;
    }
  }

  /** @param {Request} req @param {any} sdk @param {any} runtime */
  async run(req, sdk, runtime) {
    const { workspace, native, config } = req;
    const continuing = this.wake || (this.tasks.size && this.session?.isStreaming);
    const control = new AbortController();
    this.continuation?.abort();
    this.continuation = undefined;
    this.active = control;
    this.writing = native;
    this.turn = req.turn;
    let before;
    let error;
    try {
      const file = native ? locate(sdk, workspace, native) : undefined;
      const scope = JSON.stringify([workspace.cwd, workspace.trusted]);
      // During a native wake the SDK has already appended the result. Check the leaf at agent_settled.
      if (this.session && (this.scope !== scope || this.session.sessionId !== native || this.session.sessionFile !== file?.path ||
          (!continuing && this.version !== stamp(this.session.sessionFile)))) {
        this.dispose();
      }
      if (this.dialogs) this.dialogs.signal = control.signal;
      this.announce();
      if (continuing && config.action !== 'get_tree') {
        throw new Error('Pi 正在接收子任务结果，请等当前回答结束后再发送。');
      }
      if (config.action) {
        if (!file) throw new Error('先选择已落盘的 Pi 会话');
        if (config.action === 'get_tree') {
          const detail = file.entries.map(({id, parentId, type, message}) =>
            ({ id, parentId, type, role: message?.role }));
          this.send({ type: 'extension', name: 'session_tree', detail }, req.turn);
          return;
        }
        if (config.action !== 'compact') throw new Error('未知 Pi 结构化动作');
      }
      before = file?.entries.at(-1)?.id;
      if (!this.session) {
        const loaded = await services(sdk, runtime, workspace);
        control.signal.throwIfAborted();
        const manager = file
          ? sdk.SessionManager.open(file.path, loaded.sessionDir, workspace.cwd)
          : sdk.SessionManager.create(workspace.cwd, loaded.sessionDir);
        const { session } = await sdk.createAgentSessionFromServices({
          services: loaded.services, sessionManager: manager,
        });
        if (control.signal.aborted) {
          session.dispose();
          control.signal.throwIfAborted();
        }
        this.scope = scope;
        this.session = session;
        this.defaultCompaction = session.settingsManager.getCompactionEnabled();
        this.writing = session.sessionId;
        this.bound = Boolean(native);
        session.subscribe(/** @param {Event} event */ event => {
          if (this.session === session) this.stream(event, workspace.cwd);
        });
        session.agent.subscribe(async () => {
          if (process.stdout.writableNeedDrain) await once(process.stdout, 'drain');
        });
        this.dialogs = new Dialogs(event => {
          if (this.session === session) this.emit(event);
        }, control.signal);
        await session.bindExtensions({ mode: 'rpc', uiContext: this.dialogs.ui(sdk.theme) });
        this.track(session, loaded.eventBus);
        this.announce();
      }
      control.signal.throwIfAborted();
      await applyPatch(this.session, config, this.defaultCompaction);
      control.signal.throwIfAborted();
      const start = this.session.getSessionStats().tokens;
      const previous = this.session.messages.at(-1);
      if (config.action === 'compact') await this.session.compact(req.text || undefined);
      else {
        const input = await prepareInput(req);
        control.signal.throwIfAborted();
        await this.session.prompt(input.text, { source: 'rpc', images: input.images });
      }
      await this.session.waitForIdle();
      const end = this.session.getSessionStats().tokens;
      this.send({ type: 'usage', input: end.input - start.input, output: end.output - start.output }, req.turn);
      const last = this.session.messages.at(-1);
      if (last !== previous && last?.stopReason === 'error') error = last.errorMessage || 'Pi 请求失败';
      if (last !== previous && last?.stopReason === 'aborted') control.abort();
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      const cancelled = control.signal.aborted;
      control.abort();
      try {
        const session = this.session;
        if (!continuing && config.action !== 'get_tree' && session && stamp(session.sessionFile)) {
          if (!this.bound) {
            this.bound = true;
            this.send({ type: 'bound', native: session.sessionId }, req.turn);
          }
          this.checkpoint(workspace.cwd, before);
          if (this.observing) this.watch(session.sessionFile);
        }
      } catch (e) {
        this.version = '';
        error = String(e);
      }
      this.writing = undefined;
      this.active = undefined;
      if (this.tasks.size && this.dialogs) {
        this.continuation = new AbortController();
        this.dialogs.signal = this.continuation.signal;
      }
      this.send({ type: 'finished', cancelled, error }, req.turn);
    }
  }

  async interrupt() {
    if (!this.active) throw new Error('Pi 会话已空闲');
    this.active.abort();
    await this.session?.abort();
  }
}

/** @param {any} sdk @param {(frame: object) => void} output */
export async function createHost(sdk, output) {
  const runtime = await sdk.ModelRuntime.create({ allowModelNetwork: false });
  /** @type {Map<string, Slot>} */
  const slots = new Map();

  /** @param {Request} req */
  return async function dispatch(req) {
    const { command, workspace, session, native } = req;
    if (command === 'hello') return { ...describePiHostHandshake(), version: sdk.VERSION };
    if (command === 'catalog') {
      const { services: loaded } = await services(sdk, runtime, workspace);
      const models = (await runtime.getAvailable()).map(/** @param {Model} model */ model => model.provider + '/' + model.id);
      const skills = loaded.resourceLoader.getSkills().skills.map(/** @param {{name:string}} skill */ skill => skill.name);
      return { models, skills };
    }
    if (command === 'list') {
      const { cwd, sessionDir } = storage(sdk, workspace);
      /** @type {SessionInfo[]} */
      const list = await sdk.SessionManager.list(cwd, sessionDir);
      return list.filter(s => s.cwd && cwdKey(s.cwd) === cwdKey(cwd) && lstatSync(s.path).isFile())
        .map(s => ({ native: s.id, cwd: s.cwd, title: (s.name || s.firstMessage).slice(0, 160) }));
    }
    if (command === 'history') return projectHistory(locate(sdk, workspace, native).entries);
    let slot = slots.get(session);
    if (command === 'start' && (slot?.active || native && [...slots.values()].some(s =>
      s.writing === native || (s !== slot && s.wake && s.session?.sessionId === native)))) {
      throw new Error('Pi 会话已有活跃写入者');
    }
    if (command === 'start' || command === 'observe') {
      if (!slot) {
        slot = new Slot((event, turn, task_id) => output({ session, turn, event, task_id }));
        slots.set(session, slot);
      }
      if (command === 'observe') {
        if (!slot.active) slot.watch(locate(sdk, workspace, native).path);
        slot.observing = true;
        return;
      }
      slot.observing = true;
      void slot.run(req, sdk, runtime);
      return;
    }
    if (command === 'unobserve') {
      if (slot) {
        slot.observing = false;
        slot.unwatch();
        if (!slot.active && !slot.session) slots.delete(session);
      }
      return;
    }
    if (command === 'close') {
      if (slot?.active) await slot.interrupt();
      slot?.dispose();
      slots.delete(session);
      return;
    }
    if (command === 'respond' && slot?.dialogs) return slot.dialogs.answer(req.interaction, req.reply);
    if (!slot?.active) throw new Error('Pi 会话未运行');
    switch (command) {
      case 'steer':
        if (!slot.session?.isStreaming) throw new Error('Pi 会话尚未进入流式回合');
        await slot.session.steer(req.text, undefined, { source: 'rpc' });
        return;
      case 'interrupt':
        return slot.interrupt();
      default:
        throw new Error('未知 Pi 命令');
    }
  };
}

/**
 * 历史可能只有一条超长消息。按 UTF-8 字节切开整个 JSON，预留外层字符串转义空间。
 * @param {number} id @param {unknown} history
 * @param {(frame: object) => boolean} output
 */
export async function sendHistory(id, history, output) {
  const bytes = Buffer.from(JSON.stringify(history));
  for (let offset = 0; offset < bytes.length;) {
    let end = Math.min(offset + DEFAULT_MAX_FRAME_BYTES / 4, bytes.length);
    while (end < bytes.length && (bytes[end] & 0xc0) === 0x80) end--;
    if (!output({ id, offset, chunk: bytes.toString('utf8', offset, end) })) {
      await once(process.stdout, 'drain');
    }
    offset = end;
  }
  output({ id, result: bytes.length });
}

export async function serve() {
  const write = process.stdout.write.bind(process.stdout);
  process.stdout.write = process.stderr.write.bind(process.stderr);
  /** @param {object} message */
  const output = message => {
    const bytes = Buffer.from(JSON.stringify(message) + '\n');
    if (bytes.length > DEFAULT_MAX_FRAME_BYTES + 1) throw new Error('Pi 响应超出单帧上限');
    return write(bytes);
  };
  const dispatch = await createHost(await loadSdk(), output);
  const decoder = new StrictLfFrameDecoder();
  for await (const chunk of process.stdin) {
    for (const item of decoder.pushChunk(chunk)) {
      if (!item.ok) throw item.error;
      const req = JSON.parse(item.frame);
      void dispatch(req).then(async result => {
        if (req.command === 'history') await sendHistory(req.id, result, output);
        else output({ id: req.id, result: result ?? null });
      })
        .catch(error => output({ id: req.id, error: String(error) }));
    }
  }
}
