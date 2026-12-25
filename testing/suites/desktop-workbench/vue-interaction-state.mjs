import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { uploads as pastedFiles, previewOnly } from "./vue-paste.mjs";
import { digest, localProof, readWire, runStateCheck, testFile, verifyLocalWire, verifyTurns } from "./vue-upgrade-state.mjs";

const choices = ["reject_always", "cancel", "allow_once"];
const expectations = {
  Refresh: [1, ["allow_once"]],
  Loop: [2, ["allow_once", "cancel"]],
  Approval: [3, choices],
  RestartApproval: [3, choices],
  pending: [1, []],
  restartPending: [2, choices.slice(0, 2)],
  Attachments: [3, []],
  Paste: [3, []],
  Review: [1, []],
  Lifecycle: [2, ["cancel", "cancel"]],
};

export function verifyInteraction(state, mode, source) {
  assert.ok(Object.hasOwn(expectations, mode));
  assert.ok(["mock", "isolated"].includes(source));
  const { sessions, events, prompts, answers, control, node } = state;
  assert.equal(sessions.length, 1);
  const [session] = sessions;
  assert.equal(session.title, "VueCheck");
  const raw = session.native_session_id.slice("codex-thread:".length);
  if (source === "isolated") assert.match(raw, /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i);
  else assert.match(raw, /^codex-raw-root-[1-9]\d*$/);
  const [count, expected] = expectations[mode];
  assert.equal(prompts.length, count + Number(source === "isolated" && mode === "Approval"));
  if (mode === "Review") {
    assert.ok(JSON.parse(prompts[0].payload_json).itemKey.startsWith("review_"));
    assert.ok(answers.some(row => row.payload_json.includes("SUMCHECK")));
  }
  const cards = events.filter(row => row.item_kind === "approval_card")
    .map(row => JSON.parse(row.approval_card_json));
  const audits = control.prepare(
    "SELECT session_id, approval_id, decision, selected_option_id FROM approval_audit"
  ).all();
  assert.equal(new Set(cards.map(card => card.approvalId)).size, cards.length);
  // Loop 的第二次为会话中断，宿主自动关闭卡片。只有实际发起的审批裁决有来源。
  assert.equal(audits.length, cards.length - Number(mode === "Loop"));
  const decisions = cards.map((card, i) => {
    const selected = card.selectedOptionId ?? null;
    const cancelled = card.status === "cancelled";
    assert.ok(card.approvalId && (cancelled ? selected === null : card.status === "approved" && selected));
    if (mode === "Loop" && i === 1) {
      assert.ok(cancelled && !audits.some(row => row.approval_id === card.approvalId));
      return "cancel";
    }
    assert.ok(audits.some(row => row.session_id === session.session_id && row.approval_id === card.approvalId &&
      row.decision === (cancelled ? "cancelled" : "selected") && row.selected_option_id === selected));
    return cancelled ? "cancel" : card.options.find(option => option.optionId === selected)?.kind;
  });
  assert.deepEqual(decisions, expected);
  return { node, session: digest(session), thread: digest(raw), prompts: prompts.length, decisions };
}

export function verifyAttachments(state, uploads, wire) {
  const [session] = state.sessions;
  const saved = state.transcript.prepare(
    "SELECT b.sha256_hex, b.byte_len, r.root_session_id FROM blobs b JOIN session_blob_refs r USING(root_session_id, blob_id) " +
    "WHERE b.storage_kind = 'attachment' AND b.is_ephemeral = 0"
  ).all();
  assert.equal(saved.length, 3);
  for (const bytes of uploads) {
    const hash = createHash("sha256").update(bytes).digest("hex");
    assert.ok(saved.some(row => row.root_session_id === session.session_id &&
      row.sha256_hex === hash && row.byte_len === bytes.length));
  }
  if (!wire) return; // 真实驱动从独立测试环境的原生记录核对输入。
  const turns = wire.filter(frame => frame.method === "turn/start").map(frame => frame.params.input);
  assert.deepEqual(turns.map(input => input.length), [2, 2, 2]);
  const [note, card, only] = uploads;
  assert.deepEqual(turns.map(([text]) => [text.type, text.text]), [
    ["text", "已附加 1 个附件"], ["text", "Check image"], ["text", "已附加 1 个附件"],
  ]);
  assert.equal(turns[0][1].type, "text");
  assert.match(turns[0][1].text, /^\[附件 [^\]\n]+\]\n/);
  assert.equal(turns[0][1].text.split("\n").slice(1).join("\n"), note.toString("utf8"));
  for (const [i, image] of [[1, card], [2, only]]) {
    assert.equal(turns[i][1].type, "image");
    assert.equal(turns[i][1].url, "data:image/png;base64," + image.toString("base64"));
  }
}

// 双进程停机后、持有独占锁时核对原会话与文件。顺序由已验证的三轮发送字节决定。
export function verifyPasteRefs({ transcript, sessions }) {
  assert.equal(sessions.length, 1);
  const rows = transcript.prepare(
    "SELECT r.root_session_id, r.blob_id, r.created_at_ms, b.media_type, b.byte_len, b.sha256_hex " +
    "FROM session_blob_refs r JOIN blobs b USING (root_session_id, blob_id) " +
    "WHERE r.root_session_id=? AND b.is_ephemeral=0 AND b.expires_at_ms IS NULL " +
    "AND b.owner_client_id='local:owner' AND b.storage_kind='attachment' AND b.compression='none' " +
    "AND b.byte_len=b.raw_byte_len"
  ).all(sessions[0].session_id);
  assert.equal(rows.length, 3);
  assert.equal(transcript.prepare("SELECT count(*) AS n FROM session_blob_refs").get().n, 3);
  assert.equal(transcript.prepare("SELECT count(*) AS n FROM blobs").get().n, 3);
  const matched = pastedFiles.map(sample => {
    const bytes = Buffer.from(sample.base64, "base64");
    const hash = createHash("sha256").update(bytes).digest("hex");
    const matches = rows.filter(r => r.sha256_hex === hash && r.media_type === sample.type && r.byte_len === bytes.length);
    assert.equal(matches.length, 1);
    assert.match(matches[0].blob_id, /^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/);
    return matches[0];
  });
  const ids = matched.map(row => row.blob_id);
  assert.equal(new Set(ids).size, 3);
  return { ids, references: digest(matched) };
}

function check(state, mode, source, phase) {
  const result = verifyInteraction(state, mode, source);
  const root = process.argv[2];
  if (mode === "Loop") {
    assert.equal(source, "mock");
    const wire = readWire(root);
    const sent = method => wire.filter(frame => frame.method === method);
    assert.equal(sent("thread/start").length, 1);
    assert.equal(sent("thread/resume").length, 0);
    assert.equal(sent("turn/interrupt").length, 1);
    const turns = sent("turn/start");
    assert.deepEqual(turns.map(turn => turn.params.input.map(part => [part.type, part.text])), [
      [["text", "approval check"]], [["text", "interrupt check"]],
    ]);
    for (const { params } of [...sent("thread/start"), ...turns]) {
      for (const key of ["model", "effort", "config", "developerInstructions", "baseInstructions"]) {
        assert.equal(params[key] ?? null, null);
      }
    }
    const replies = wire.filter(frame => frame.id === 8801 && !frame.method).map(frame => frame.result.decision);
    assert.deepEqual(replies, ["accept", "cancel"]);
  }
  if (mode === "Paste") {
    assert.equal(source, "mock");
    const wire = readWire(root);
    assert.ok(["paste", "cold"].includes(phase) && !process.stdout.isTTY);
    const calls = verifyLocalWire(wire, state.sessions[0], 3);
    const records = JSON.stringify([wire, state.events]);
    for (const value of [previewOnly.name, previewOnly.base64, "IVS005_PREVIEW_ONLY"]) {
      assert.ok(!records.includes(value));
    }
    assert.deepEqual(pastedFiles.map(item => item.name), ["note.txt", "card.png", "only.png"]);
    const expected = pastedFiles.map(item => Buffer.from(item.base64, "base64"));
    assert.equal(new Set(expected.map(bytes => createHash("sha256").update(bytes).digest("hex"))).size, 3);
    verifyTurns(state, state.sessions[0], true);
    verifyAttachments(state, expected, wire);
    const { ids, references } = verifyPasteRefs(state);
    const { node_id } = state.control.prepare("SELECT node_id FROM node_identity").get();
    const sent = batch => digest([node_id, state.sessions[0].session_id, ...batch]);
    // 仅首次停机通过父进程重定向管道交接已核验的 ID。不得写入日志、文件或历史帧。
    return { ...localProof(state), ...calls, references, first: sent(ids.slice(0, 1)), next: sent(ids.slice(1)),
      ...(phase === "paste" ? { ids } : {}) };
  }
  if (mode === "Attachments") {
    const uploads = ["note.txt", "card.png", "only.png"].map(file => readFileSync(testFile(root, file)));
    verifyAttachments(state, uploads, source === "mock" ? readWire(root) : null);
  }
  if (source === "mock" && ["Approval", "RestartApproval", "restartPending", "Lifecycle", "Refresh"].includes(mode)) {
    const wire = readWire(root);
    const replies = wire.filter(frame => frame.id === 8801 && !frame.method).map(frame => frame.result.decision);
    assert.deepEqual(replies, result.decisions.map(decision => decision === "allow_once" ? "accept" : "cancel"));
    assert.equal(wire.filter(frame => frame.method === "turn/start").length, result.prompts);
    if (mode === "RestartApproval") {
      assert.ok(wire.some(frame => frame.method === "thread/resume" && digest(frame.params.threadId) === result.thread));
    } else if (mode === "Lifecycle" || mode === "Refresh") {
      assert.equal(wire.filter(frame => frame.method === "thread/start").length, 1);
      assert.equal(wire.filter(frame => frame.method === "thread/resume").length, 0);
    }
  }
  return result;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) runStateCheck(check);
