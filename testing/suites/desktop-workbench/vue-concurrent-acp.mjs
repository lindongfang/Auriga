// IVS-010 专用标准 ACP 下行夹具。只由本轮合成根 bin 内的副本启动。
import { closeSync, lstatSync, openSync, readFileSync, realpathSync, writeSync } from "node:fs";
import { basename, dirname, isAbsolute, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

function check(valid) {
  if (!valid) throw new Error("Invalid synthetic ACP request");
}

function fields(object, ...names) {
  return object && typeof object === "object" && !Array.isArray(object) &&
    Object.keys(object).every(name => names.includes(name));
}

function samePath(value, expected) {
  if (typeof value !== "string" || !isAbsolute(value)) return false;
  const key = path => process.platform === "win32"
    ? path.replace(/^\\\\\?\\(?=[a-z]:\\)/i, "").replaceAll("/", "\\").toLowerCase() : path;
  return key(value) === key(expected);
}

function plain(path, file = false) {
  const stat = lstatSync(path);
  check(samePath(realpathSync.native(path), path) &&
    (file ? stat.isFile() && stat.nlink === 1 : stat.isDirectory()));
}

function fixture() {
  const script = fileURLToPath(import.meta.url);
  const bin = dirname(script), root = dirname(bin);
  check(process.argv.length === 2 && !process.execArgv.length && samePath(process.argv[1], script));
  check(/^vi-[0-9a-f]{16}$/.test(basename(root)) && basename(bin) === "bin" &&
    basename(script) === "vue-concurrent-acp.mjs");
  const workspace = join(root, "workspace");
  const data = join(root, "data");
  const probe = join(data, "runtime", "acp-probe-cwd");
  for (const dir of [root, bin, workspace, data]) plain(dir);
  plain(script, true);
  const config = join(data, "harness-config.json");
  plain(config, true);
  const { version, entries } = JSON.parse(readFileSync(config, "utf8"));
  const driver = entries.ivw;
  check(version === 1 && driver.enabled === true && driver.source === "declarative_acp" &&
    samePath(driver.customProgram, process.execPath) && Array.isArray(driver.customArgs) &&
    driver.customArgs.length === 1 && samePath(driver.customArgs[0], script));
  const probeOnly = samePath(process.cwd(), probe);
  check(probeOnly || samePath(process.cwd(), workspace));
  if (probeOnly) plain(probe);
  const gate = join(root, "complete-stream");
  function released() {
    plain(root);
    const stat = lstatSync(gate, { throwIfNoEntry: false });
    if (!stat) return false;
    plain(gate, true);
    check(stat.size === 0);
    return true;
  }
  return { workspace, probeOnly, released, progress: join(root, "concurrent-progress.jsonl") };
}

// 与真实宿主协商 v1。只允许一次无覆写的普通回合，探测进程只做握手。
export function endpoint({ workspace, probeOnly }, pid) {
  const sessionId = "ivw-native-" + pid;
  let initialized = false, created = false, listed = false, promptId, previous = 0;
  function reply(id, result) { return { jsonrpc: "2.0", id, result }; }
  return {
    receive(frame) {
      check(fields(frame, "jsonrpc", "id", "method", "params") && frame.jsonrpc === "2.0" &&
        Number.isSafeInteger(frame.id) && frame.id > previous && !promptId);
      const { id, method, params } = frame;
      previous = id;
      if (!initialized) {
        check(method === "initialize" && fields(params, "protocolVersion", "info", "capabilities") &&
          params.protocolVersion === 2 && fields(params.info, "name", "version") &&
          params.info.name === "auriga-harness-driver" && typeof params.info.version === "string" && params.info.version);
        if (params.capabilities != null) {
          const ask = params.capabilities.elicitation;
          check(fields(params.capabilities, "elicitation") && fields(ask, "form", "url") &&
            fields(ask.form) && (ask.url == null || fields(ask.url)));
        }
        initialized = true;
        return reply(id, { protocolVersion: 1, agentInfo: { name: "ivw", version: "1" },
          agentCapabilities: { loadSession: false, sessionCapabilities: { list: {} } } });
      }
      check(!probeOnly);
      if (method === "session/list") {
        check(!listed && fields(params, "cwd", "cursor") && samePath(params.cwd, workspace) && params.cursor == null);
        listed = true;
        return reply(id, { sessions: [] });
      }
      if (method === "session/new") {
        check(!created && fields(params, "cwd", "mcpServers") && samePath(params.cwd, workspace) &&
          Array.isArray(params.mcpServers) && !params.mcpServers.length);
        created = true;
        return reply(id, { sessionId });
      }
      check(method === "session/prompt" && created && fields(params, "sessionId", "prompt") &&
        params.sessionId === sessionId && Array.isArray(params.prompt) && params.prompt.length === 1);
      const [block] = params.prompt;
      check(fields(block, "type", "text") && block.type === "text" && block.text === "concurrent check");
      promptId = id;
      return null;
    },
    chunk(n) {
      check(promptId && Number.isInteger(n) && n > 0 && n <= 9999);
      const content = { type: "text", text: String(n).padStart(4, "0") + "|" };
      return { jsonrpc: "2.0", method: "session/update",
        params: { sessionId, update: { sessionUpdate: "agent_message_chunk", content } } };
    },
    finish() {
      check(promptId);
      return reply(promptId, { stopReason: "end_turn" });
    },
  };
}

function serve() {
  const local = fixture();
  const agent = endpoint(local, process.pid);
  let log, timer, chunks = 0, done = false, stopped = false;
  function record(state) {
    const row = JSON.stringify({ pid: process.pid, accepted: 1, chunks, state }) + "\n";
    check(writeSync(log, row) === row.length);
  }
  function stop(reason) {
    if (stopped) return;
    stopped = true;
    clearTimeout(timer);
    clearTimeout(deadline);
    process.stdin.destroy();
    const interrupted = log !== undefined && !done;
    process.exitCode = reason === "eof" && !interrupted ? 0 : 1;
    if (log !== undefined) {
      try {
        if (interrupted || reason === "rejected") record(reason);
      } catch { process.exitCode = 1; }
      finally { closeSync(log); }
    }
  }
  function safely(run) {
    if (stopped) return;
    try { run(); } catch { stop("rejected"); }
  }
  function send(frame, sent = () => {}) {
    process.stdout.write(JSON.stringify(frame) + "\n", error => {
      if (error) stop("eof");
      else safely(sent);
    });
  }
  function tick() {
    if (local.released()) {
      check(chunks > 0);
      send(agent.finish(), () => { record("done"); done = true; });
      return;
    }
    send(agent.chunk(chunks + 1), () => {
      chunks++;
      record("stream");
      timer = setTimeout(() => safely(tick), 450);
    });
  }
  // 限时只约束本夹具自己，拒绝不在本轮内的启动或重复受理。
  const deadline = setTimeout(() => stop(done ? "eof" : "timeout"), 600_000);
  const decoder = new TextDecoder("utf-8", { fatal: true });
  const max = 4 * 1024 * 1024;
  let pending = Buffer.alloc(0);
  process.stdout.on("error", () => stop("eof"));
  process.stdin.on("error", () => stop("eof"));
  process.stdin.on("end", () => stop(pending.length ? "rejected" : "eof"));
  process.stdin.on("data", bytes => safely(() => {
    let start = 0;
    while (start < bytes.length) {
      const newline = bytes.indexOf(10, start);
      const part = bytes.subarray(start, newline < 0 ? bytes.length : newline);
      check(pending.length + part.length <= max);
      pending = Buffer.concat([pending, part]);
      if (newline < 0) break;
      const response = agent.receive(JSON.parse(decoder.decode(pending)));
      pending = Buffer.alloc(0);
      start = newline + 1;
      if (response) send(response);
      else {
        check(!local.released());
        log = openSync(local.progress, "wx", 0o600);
        record("accepted");
        tick();
      }
    }
  }));
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  try { serve(); } catch { process.exitCode = 1; }
}
