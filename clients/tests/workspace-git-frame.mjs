// 由 workspace_fs_sandbox 的真实 Owner 连接提供长度前缀帧。只替换握手和底层传输。
import process from "node:process";
import { Buffer } from "node:buffer";
import { strict as assert } from "node:assert";
import { FrameSessionTransport } from "../packages/contract-client/dist/index.js";

const chunks = [];
for await (const chunk of process.stdin) chunks.push(chunk);
const bytes = Buffer.concat(chunks);
assert.ok(bytes.length < 262144);
assert.equal(bytes.readUInt32BE(0), bytes.length - 4);
const wire = JSON.parse(bytes.subarray(4).toString("utf8"));
let receive;
let reply = wire;
const transport = new FrameSessionTransport({
  preAuthorizedWelcome: async () => ({ nodeId: "fixture" }),
  onFrame(handler) {
    receive = handler;
    return () => {};
  },
  async send(request) {
    assert.ok(request.requestId === wire.requestId);
    receive(reply);
  },
});
await transport.handshake({});
const request = () => transport.sendCommand(wire.requestId, "workspace_files_list", {
  sessionId: wire.outcome.response.data.sessionId,
  changedOnly: process.argv[2] === "true",
  pathPrefix: null,
});
const current = await request();
assert.equal(current.changesAvailable, process.argv[3] === "true");
assert.equal(current.truncated, process.argv[4] === "true");
assert.equal(current.files.length, wire.outcome.response.data.files.length);
reply = JSON.parse(bytes.subarray(4).toString("utf8"));
delete reply.outcome.response.data.changesAvailable;
assert.equal((await request()).changesAvailable, undefined);
reply.outcome.response.data.changesAvailable = null;
await assert.rejects(request(), { category: "protocol_incompatible" });
transport.dispose();
