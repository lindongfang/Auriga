// 本地合成 ACP v1 对端。只处理两个固定请求，不读用户配置、不连接外部服务。
import { createHash, randomUUID } from "node:crypto";
import { appendFileSync, readFileSync } from "node:fs";
import { createInterface } from "node:readline";
import { once } from "node:events";
import process from "node:process";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { Buffer } from "node:buffer";

const receipt = process.argv[2];
const sessionId = randomUUID();
function record(event, data = {}) {
  appendFileSync(receipt, JSON.stringify({ pid: process.pid, event, ...data }) + "\n");
}
async function send(frame) {
  const line = JSON.stringify({ jsonrpc: "2.0", ...frame }) + "\n";
  if (Buffer.byteLength(line) > 4 * 1024 * 1024) throw Error("ACP fixture line too large");
  if (!process.stdout.write(line)) await once(process.stdout, "drain");
}

function buildCorpus() {
  const source = new URL("../fixtures/d18/fulltext-positive-v1.json", import.meta.url);
  const { specimens } = JSON.parse(readFileSync(source, "utf8"));
  return specimens.map(spec => {
    const unit = spec.label + "|字|🚀\r\n";
    const tail = spec.label + ":EOF\t  ";
    const text = unit.repeat(spec.unitRepeats) + String.fromCharCode(spec.fillAscii).repeat(spec.fillBytes) + tail;
    const sha256 = createHash("sha256").update(text).digest("hex");
    const bytes = Buffer.byteLength(text);
    if (bytes !== spec.nBytes || sha256 !== spec.sha256) throw Error("invalid D18 input");
    record("input", { kind: spec.kind, field: spec.field, bytes, sha256 });
    return text;
  });
}

const exactArgs = process.argv.length === 3 && !process.execArgv.length &&
  resolve(process.argv[1]) === fileURLToPath(import.meta.url);
record("start", { exactArgs });
if (!exactArgs) throw Error("unexpected launch options");
let used = false;
for await (const line of createInterface({ input: process.stdin })) {
  const { id, method, params } = JSON.parse(line);
  if (id == null) continue;
  const respond = result => send({ id, result });
  const update = data => send({ method: "session/update", params: { sessionId, update: data } });
  if (method === "initialize") {
    record("initialize");
    await respond({ protocolVersion: 1, agentCapabilities: { loadSession: false } });
  } else if (method === "session/new") {
    const cwdMatches = resolve(params.cwd) === join(dirname(receipt), "workspace");
    const noOverrides = Object.keys(params).every(k => k === "cwd" || k === "mcpServers") &&
      (params.mcpServers === undefined || (Array.isArray(params.mcpServers) && !params.mcpServers.length));
    record("new", { cwdMatches, noOverrides });
    if (!cwdMatches || !noOverrides) throw Error("unexpected session parameters");
    await respond({ sessionId });
  } else if (method === "session/prompt") {
    const plainPrompt = Object.keys(params).sort().join(",") === "prompt,sessionId" && params.prompt.length === 1 &&
      params.prompt[0].type === "text" && Object.keys(params.prompt[0]).sort().join(",") === "text,type";
    record("prompt", { plainPrompt });
    if (!plainPrompt) throw Error("unexpected prompt parameters");
    const prompt = params.prompt[0]?.text;
    if (used || params.sessionId !== sessionId || !["D18-main", "D18-other"].includes(prompt)) {
      throw Error("unexpected D18 request");
    }
    used = true;
    if (prompt === "D18-main") {
      const [text, rawInput, rawOutput, unknown] = buildCorpus();
      await update({
        sessionUpdate: "tool_call", toolCallId: "d18-tool", status: "completed", title: "D18 tool",
        content: [{ type: "content", content: { type: "text", text } }], rawInput, rawOutput, isComplete: true,
      });
      await update({
        sessionUpdate: "future_message", itemKey: "d18-unknown",
        content: { type: "text", text: unknown }, isComplete: true,
      });
    } else {
      await update({
        sessionUpdate: "agent_message_chunk", content: { type: "text", text: "d18-isolated" }, isComplete: true,
      });
    }
    await respond({ stopReason: "end_turn" });
    record("completed");
  } else {
    await send({ id, error: { code: -32601, message: "unsupported" } });
  }
}
