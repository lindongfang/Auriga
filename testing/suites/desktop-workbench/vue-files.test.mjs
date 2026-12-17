// 观察器反例，单独运行 node --experimental-sqlite --test testing/suites/desktop-workbench/vue-files.test.mjs。
import assert from "node:assert/strict";
import test from "node:test";
import { chunk, fileAudit, historyText, patch, path, source, verifyRange } from "./vue-files.mjs";
import { verifyFileWire } from "./vue-files-state.mjs";

const sessionId = "fixture-session";
const generation = "fixture-generation";
const nodeId = "fixture-node";
const diffBlobId = "df-" + "1".repeat(32);
const selected = "live-2<img src=x>\nthree\nfour\nlive-5";
const history = {
  action: "session_history_page",
  data: { sessionId, generation, hasWriteGap: false, items: [
    { stamp: { generation, anchorSeq: 2 }, turnIndex: 0,
      fileDiff: { itemId: "patch-big-1", files: [{
        path, kind: "update", byteLen: patch.length, truncated: true, preview: patch.slice(0, 1024), diffBlobId,
      }] } },
  ] },
};

function request(id, action, payload = {}) {
  return { type: "command", requestId: id, command: { action, payload: { sessionId, ...payload } } };
}

function reply(id, response) {
  return { type: "command_result", requestId: id, outcome: { status: "ok", response } };
}

function sample() {
  const audit = fileAudit();
  audit.bootstrap({ connected: true, nodeId, grantedScope: "local_owner" });
  audit.request(request("new", "session_create"));
  audit.event(reply("new", { action: "session_create", data: { sessionId, generation } }));
  audit.request(request("prompt", "session_prompt", { text: "FileCheck" }));
  audit.event(reply("prompt", { action: "session_prompt", data: { sessionId } }));
  audit.event(reply("history", history));
  return audit;
}

function part(body, start) {
  const bytes = Buffer.from(body);
  const end = Math.min(start + chunk, bytes.length) - 1;
  const options = {
    redirect: "error", cache: "no-store", credentials: "omit", signal: new AbortController().signal,
    headers: { Range: "bytes=" + start + "-" + (start ? end : chunk - 1) },
  };
  const headers = {
    "Content-Type": "text/plain; charset=utf-8", "Content-Range": "bytes " + start + "-" + end + "/" + bytes.length,
    "Cache-Control": "no-store", "Cross-Origin-Resource-Policy": "same-site", "X-Content-Type-Options": "nosniff",
  };
  return { options, response: new Response(bytes.subarray(start, end + 1), { status: 206, headers }) };
}

function deliver(audit, id, body, start = 0, node = nodeId) {
  const { options, response } = part(body, start);
  audit.fetch("http://auriga-blob.localhost/nodes/" + node + "/" + id, options, Promise.resolve(response));
  return response;
}

function readPair(audit, tag) {
  audit.request(request("list-" + tag, "workspace_files_list"));
  audit.event(reply("list-" + tag, { action: "workspace_files_list", data: {
    sessionId, truncated: false, changesAvailable: true, files: [{ path, changeKind: "modified" }],
  } }));
  audit.request(request("read-" + tag, "workspace_read_file", { path, includeBase: true }));
  const ids = ["ws-" + tag.repeat(32), "ws-" + (Number(tag) + 1).toString().repeat(32)];
  audit.event(reply("read-" + tag, { action: "workspace_read_file", data: {
    sessionId, path, isBinary: false, exceedsSizeLimit: false,
    contentBlobId: ids[0], baseContentBlobId: ids[1],
    byteLen: Buffer.byteLength(source("live")), baseByteLen: Buffer.byteLength(source("baseline")),
  } }));
  return ids;
}

test("真实响应留给页面，独立核对历史、两次实时双侧分段与两次选区复制", async () => {
  const audit = sample();
  const response = deliver(audit, diffBlobId, patch);
  audit.copy(historyText);
  await audit.confirm(0, 1);
  assert.equal(response.bodyUsed, false);
  assert.ok(await response.text() === patch);
  for (const [index, tag] of ["1", "3"].entries()) {
    const ids = readPair(audit, tag);
    for (const position of [0, chunk]) {
      for (const [i, side] of ["live", "baseline"].entries()) {
        const body = source(side);
        const bytes = Buffer.from(body);
        assert.ok(bytes.length > chunk && bytes.length <= 2 * chunk);
        assert.ok(bytes.subarray(chunk - 1, chunk + 2).equals(Buffer.from("界")));
        deliver(audit, ids[i], body, position);
      }
    }
    if (!index) audit.copy(selected);
    await audit.confirm(index + 1, 2);
  }
  assert.throws(() => audit.copy(selected), /files-clipboard/);
});

test("预览冒充全文、跨节点、截断、替换、重复和两侧调换均不能通过", async () => {
  for (const reason of ["preview", "node", "cut", "replace", "repeat", "swap"]) {
    const audit = sample();
    deliver(audit, diffBlobId, patch, 0, reason === "node" ? "other" : nodeId);
    if (reason === "preview") {
      assert.throws(() => audit.copy(historyText.slice(0, 1023)), /files-clipboard/);
      continue;
    }
    audit.copy(historyText);
    if (reason === "node") {
      await assert.rejects(audit.confirm(0, 1));
      assert.equal(audit.fault, "files-route");
      continue;
    }
    await audit.confirm(0, 1);
    const [live, base] = readPair(audit, "1");
    for (const position of [0, chunk]) {
      if (!position || reason !== "cut") {
        const current = source(reason === "swap" ? "baseline" : "live");
        deliver(audit, live, reason === "replace" ? current.replace("live-tail", "test-tail") : current, position);
      }
      deliver(audit, base, source(reason === "swap" ? "live" : "baseline"), position);
    }
    if (reason === "repeat") deliver(audit, live, source("live"), chunk);
    audit.copy(selected);
    await assert.rejects(audit.confirm(1, 2));
  }
});

test("错误区间、不安全响应头、历史阶段读工作区及额外发言均可检出", () => {
  for (const header of ["Content-Range", "X-Content-Type-Options", "Cross-Origin-Resource-Policy",
    "Cache-Control", "Content-Type"]) {
    const { options, response } = part(patch, 0);
    response.headers.set(header, "invalid");
    assert.throws(() => verifyRange(options, response, Buffer.from(patch), 0), /files-headers/);
  }
  const { options, response } = part(patch, 0);
  options.headers.Range = "bytes=1-262143";
  assert.throws(() => verifyRange(options, response, Buffer.from(patch), 0), /files-request/);
  assert.throws(() => sample().request(request("early", "workspace_files_list")), /files-list/);
  assert.throws(() => sample().request(request("extra", "session_prompt", { text: "FileCheck" })), /files-prompt/);
  const threadId = "fixture";
  const cwd = "private";
  const start = { method: "thread/start", params: { cwd } };
  const turn = { method: "turn/start", params: { threadId, input: [{ type: "text", text: "FileCheck" }] } };
  assert.equal(verifyFileWire([start, turn], cwd, threadId), 1);
  assert.throws(() => verifyFileWire([start, turn, turn], cwd, threadId));
  assert.throws(() => verifyFileWire([start, { ...turn, params: { ...turn.params, model: "implicit" } }], cwd, threadId));
});
