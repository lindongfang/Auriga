// 只在两次冷启动有序停止后读取本轮私有根。核对真实受控进程收到的报文，不输出内容或标识。
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { pathToFileURL } from "node:url";
import { inspectState, testFile } from "./vue-upgrade-state.mjs";

const probe = ["initialize", "initialized", "model/list"];
const pathKey = path => resolve(path.startsWith("\\\\?\\") ? path.slice(4) : path).toLowerCase();

function lines(text) {
  assert.ok(text.endsWith("\n"));
  return text.split(/\r?\n/).slice(0, -1);
}

function launchInfo(root, meta) {
  const records = lines(meta);
  assert.equal(records.length, 8);
  return [0, 4].map(i => {
    const id = /^PID=([1-9]\d*)$/.exec(records[i])?.[1];
    const birth = /^CREATED=(\d+) (\d+)$/.exec(records[i + 1]);
    assert.ok(id && birth && birth[1] === id && BigInt(birth[2]) > 0n);
    assert.ok(records[i + 2].startsWith("CWD="));
    assert.equal(pathKey(records[i + 2].slice(4)), pathKey(resolve(root, "data/runtime/codex-empty-cwd")));
    assert.equal(records[i + 3], 'ARGS=["app-server","--stdio"]');
    return { id, birth: birth[2] };
  });
}

function exchange(records, launch, ids) {
  return records.map(line => {
    const split = line.indexOf("\t");
    assert.ok(split > 0 && line.slice(0, split) === launch.id);
    const frame = JSON.parse(line.slice(split + 1));
    if (frame.method !== "initialized") ids.push(Number.isSafeInteger(frame.id) && frame.id > 0 ? frame.id : null);
    return frame;
  });
}

function checkExchange(frames, ids) {
  // 每条连接从 1 分配关联号，initialized 通知不取号。分别定位类型错误、重复、缺号与乱序。
  assert.ok(!ids.includes(null));
  assert.equal(new Set(ids).size, ids.length);
  const expected = ids.map((_, i) => i + 1);
  assert.deepEqual([...ids].sort((a, b) => a - b), expected);
  assert.deepEqual(ids, expected);
  for (const frame of frames) {
    if (frame.method === "initialized") {
      assert.deepEqual(frame, { method: "initialized" });
    } else {
      assert.deepEqual(Object.keys(frame).sort(), ["id", "method", "params"]);
    }
    if (frame.method === "model/list") assert.deepEqual(frame.params, {});
  }
  assert.deepEqual(frames.slice(0, 3).map(f => f.method), probe);
  const { clientInfo, capabilities } = frames[0].params;
  assert.equal(clientInfo.name, "auriga");
  assert.equal(clientInfo.title, "Auriga");
  assert.match(clientInfo.version, /\S/);
  assert.deepEqual(capabilities, { experimentalApi: false });
}

export function verifyConfig(state, root, meta, wire, requestIds = [[], []]) {
  const launches = launchInfo(root, meta);
  assert.notDeepEqual(launches[0], launches[1]);
  const records = lines(wire);
  // normal 阶段的 model/list 返回不支持。冷读历史、主题、刷新和取消新建不得额外建线程。
  const frames = exchange(records.slice(0, -3), launches[0], requestIds[0]);
  const normal = exchange(records.slice(-3), launches[1], requestIds[1]);
  checkExchange(normal, requestIds[1]);
  checkExchange(frames, requestIds[0]);
  const { sessions, streams, prompts, answers } = state;
  assert.equal(sessions.length, 2);
  assert.equal(streams.length, 2);
  assert.equal(new Set(sessions.map(s => s.workspace_id)).size, 2);
  assert.equal(new Set(sessions.map(s => s.native_session_id)).size, 2);
  const threads = [];
  let index = 3;
  function take(method) {
    const frame = frames[index++];
    assert.equal(frame?.method, method);
    return frame.params;
  }
  function conversation(title, directory, initial, turns) {
    const session = sessions.find(row => row.title === title);
    assert.ok(session && !session.is_worktree && !session.archived);
    assert.equal(pathKey(session.canonical_path), pathKey(resolve(root, directory)));
    assert.match(session.native_session_id, /^codex-thread:codex-raw-root-[1-9]\d*$/);
    const threadId = session.native_session_id.slice("codex-thread:".length);
    threads.push(threadId);
    const { cwd, ...settings } = take("thread/start");
    assert.equal(pathKey(cwd), pathKey(session.canonical_path));
    assert.deepEqual(settings, initial);
    // 正常建连后的独立 model/list 与表单热读分开计数。
    assert.deepEqual(take("model/list"), {});
    const belongs = row => row.root_session_id === session.session_id;
    assert.equal(streams.filter(belongs).length, 1);
    const inputs = prompts.filter(belongs);
    const outputs = answers.filter(belongs);
    assert.equal(inputs.length, turns.length);
    assert.equal(outputs.length, turns.length * 2);
    for (const [turn, [text, patch]] of turns.entries()) {
      const request = take("turn/start");
      assert.deepEqual(request, { threadId, input: [{ type: "text", text }], ...patch });
      const saved = inputs[turn];
      assert.equal(saved.turn_index, turn);
      const prompt = JSON.parse(saved.payload_json);
      assert.equal(prompt.textDelta, text);
      assert.equal(prompt.isComplete, true);
      assert.equal(prompt.promptStatus ?? null, null);
      const pair = outputs.filter(row => row.turn_index === turn).map(row => JSON.parse(row.payload_json));
      assert.equal(pair.length, 2);
      assert.equal(pair[0].textDelta, "ok-pid=" + launches[0].id + "\u2028line2\u2029line3");
      assert.ok(pair[1].itemKey.endsWith(":turn_end") && pair[1].isComplete);
    }
  }

  // 创建时的模型只进 thread/start。显式运行期切换在当前 Codex 句柄生效，包括明确选回默认值。
  conversation("VueCheck", "workspace", { model: "gpt-5.4-mini" }, [
    ["ConfigInitial", {}],
    ["  ConfigEffort  ", { effort: "medium" }],
    ["ConfigPlain", {}],
    ["ConfigModel", { model: "codex-b03-preview" }],
    ["ConfigReset", { model: "gpt-5.4" }],
  ]);
  conversation("VueConfigOther", "config-other", {}, [
    ["ConfigOther", {}],
    ["ConfigReadOnly", { sandboxPolicy: { type: "readOnly" } }],
    ["ConfigPermissionDefault", { sandboxPolicy: { type: "workspaceWrite" } }],
  ]);
  // 节点关停时若共享守护已经停机，不再注销路由。尚可发送的注销只能针对已打开线程且各至多一次。
  const remaining = new Set(threads);
  while (index < frames.length) {
    const params = take("thread/unsubscribe");
    assert.deepEqual(Object.keys(params), ["threadId"]);
    assert.ok(remaining.delete(params.threadId));
  }
  return { launches: launches.length, probes: 2, sessions: sessions.length, turns: prompts.length, requestIds,
    effort: frames.filter(f => f.method === "turn/start" && f.params.effort).length, unsubscribed: threads.length - remaining.size };
}

function main() {
  const [, , root, mode, source] = process.argv;
  const requestIds = [[], []];
  let control, transcript;
  try {
    assert.equal(mode, "config");
    assert.equal(source, "mock");
    control = new DatabaseSync(testFile(root, "data", "control.db"), { readOnly: true });
    transcript = new DatabaseSync(testFile(root, "data", "transcript.db"), { readOnly: true });
    const result = verifyConfig(inspectState(control, transcript), root,
      readFileSync(testFile(root, "config-meta.log"), "utf8"), readFileSync(testFile(root, "mock.jsonl"), "utf8"), requestIds);
    console.log(JSON.stringify(result));
  } catch (error) {
    const position = /vue-config-state\.mjs:\d+:\d+/.exec(error?.stack ?? "")?.[0] ?? "unknown";
    console.log(JSON.stringify({ failed: true, position, requestIds }));
    process.exitCode = 1;
  } finally {
    transcript?.close();
    control?.close();
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main();
