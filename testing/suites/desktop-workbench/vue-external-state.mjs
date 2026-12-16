import assert from "node:assert/strict";
import { readWire, runStateCheck } from "./vue-upgrade-state.mjs";

function check(state, mode) {
  assert.ok(["ExternalPreview", "ExternalRegister", "ExternalSend"].includes(mode));
  const adopt = mode !== "ExternalPreview";
  const send = mode === "ExternalSend";
  const { sessions, events, prompts, answers, control } = state;
  const frames = readWire(process.argv[2]);
  const calls = method => frames.filter(row => row.method === method);
  const starts = calls("thread/start");
  const turns = calls("turn/start");
  const resume = calls("thread/resume");
  const pages = calls("thread/list");
  const previews = calls("thread/read");
  const key = "ext-thr-2";
  const native = "codex-thread:" + key;
  assert.equal(starts.length, 1);
  assert.equal(pages.length, 2);
  assert.equal(previews.length, 1);
  assert.deepEqual(pages.map(row => row.params.cursor ?? null), [null, "page-2"]);
  assert.equal(previews[0].params.threadId, key);
  assert.equal(previews[0].params.includeTurns, true);
  assert.equal(resume.length, Number(adopt));
  assert.equal(turns.length, 1 + Number(send));
  const expected = [starts[0], turns[0], pages[0], pages[1], previews[0], ...resume, ...turns.slice(1)];
  assert.ok(expected.every((frame, index) => !index || frames.indexOf(frame) > frames.indexOf(expected[index - 1])));
  assert.equal(calls("turn/interrupt").length + calls("turn/steer").length + calls("thread/fork").length, 0);
  for (const { params } of [...starts, ...resume, ...turns]) {
    for (const name of ["model", "effort", "config", "developerInstructions", "baseInstructions"]) {
      assert.equal(params[name] ?? null, null);
    }
  }
  const controlId = turns[0].params.threadId;
  assert.match(controlId, /^codex-raw-root-[1-9]\d*$/);
  assert.ok(starts[0].params.cwd);
  for (const row of [...pages, ...resume]) assert.equal(row.params.cwd, starts[0].params.cwd);
  assert.equal(sessions.length, 1 + Number(adopt));
  const original = sessions.find(s => s.native_session_id === "codex-thread:" + controlId);
  assert.equal(original.title, "VueCheck");
  const extra = sessions.find(s => s.native_session_id === native);
  if (adopt) {
    assert.equal(resume[0].params.threadId, key);
    assert.equal(extra.workspace_id, original.workspace_id);
    assert.notEqual(extra.session_id, original.session_id);
  }
  assert.equal(control.prepare("SELECT count(*) AS n FROM approval_audit").get().n, 0);
  assert.equal(prompts.length, turns.length);
  for (const [index, turn] of turns.entries()) {
    const text = index ? "SendThisOnly" : "ManagedControl";
    const target = index ? extra : original;
    assert.equal(turn.params.threadId, index ? key : controlId);
    assert.deepEqual(turn.params.input.map(item => [item.type, item.text]), [["text", text]]);
    const [prompt] = prompts.filter(row => row.root_session_id === target.session_id);
    assert.equal(JSON.parse(prompt.payload_json).textDelta, text);
    assert.equal(prompt.truncated_bytes, 0);
    const actual = answers.filter(row => row.root_session_id === target.session_id)
      .map(row => JSON.parse(row.payload_json).textDelta);
    assert.equal(actual.length, 2);
    assert.match(actual[0], /^ok-pid=\d+/);
    assert.equal(actual[1], "");
  }
  assert.equal(answers.length, turns.length * 2);
  for (const row of events) assert.doesNotMatch(row.payload_json, /历史问题|历史回答/);
  return { sessions: sessions.length, pages: pages.length, previews: previews.length, resumed: resume.length, turns: turns.length };
}

runStateCheck(check);
