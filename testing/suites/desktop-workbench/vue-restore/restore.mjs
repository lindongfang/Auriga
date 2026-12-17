// IVS-016 developer fixture. run.ps1 checks the ACL, validates the artifacts
// and holds the source host.lock handles. Never open the source with SQLite.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  existsSync, lstatSync, mkdirSync, readFileSync, readdirSync, realpathSync, writeFileSync,
} from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { inspectState, verifyUpgrade } from "../vue-upgrade-state.mjs";
import { verifyAttachments, verifyInteraction } from "../vue-interaction-state.mjs";
import { uploads } from "../vue-paste.mjs";

const root = process.cwd();
const [upgradeScope, worker, workerHash, oldHash, newHash, pasteScope] = process.argv.slice(2);
const sourceHashes = new Map();
const results = {};
const samples = uploads.map(file => Buffer.from(file.base64, "base64"));
const hash = bytes => createHash("sha256").update(bytes).digest("hex");
const maxSize = 64 * 1024 * 1024;
let stage = "preflight";
let reason = "check";

function plain(path, dir = false) {
  const st = lstatSync(path);
  assert(!st.isSymbolicLink() && (dir ? st.isDirectory() : st.isFile() && st.nlink === 1));
  assert.equal(realpathSync.native(path).toLowerCase(), resolve(path).toLowerCase());
  return st;
}

function read(path, limit = maxSize) {
  const size = plain(path).size;
  assert(size <= limit);
  const bytes = readFileSync(path);
  assert.equal(bytes.length, size);
  return bytes;
}

function save(path, bytes) {
  plain(dirname(path), true);
  writeFileSync(path, bytes, { flag: "wx" });
  assert(read(path).equals(bytes));
}

function copy(source, target, limit = maxSize) {
  const bytes = read(source, limit);
  const digest = hash(bytes);
  if (!source.startsWith(root + "\\")) {
    if (sourceHashes.has(source)) assert.equal(sourceHashes.get(source), digest);
    else sourceHashes.set(source, digest);
  }
  save(target, bytes);
}

function fresh(parent, name) {
  assert(/^[a-zA-Z0-9 -]+$/.test(name));
  plain(parent, true);
  const path = join(parent, name);
  mkdirSync(path);
  plain(path, true);
  assert.equal(readdirSync(path).length, 0);
  return path;
}

function source(scope) {
  assert.match(scope, /^vi-[a-f0-9]{16}$/);
  const base = join(dirname(root), scope);
  plain(base, true);
  plain(join(base, "data"), true);
  return base;
}

function copyDb(from, to, db) {
  plain(from, true);
  assert(["control.db", "transcript.db"].includes(db));
  assert(!existsSync(join(from, db + "-journal")));
  copy(join(from, db), join(to, db));
  const wal = join(from, db + "-wal");
  if (existsSync(wal)) copy(wal, join(to, db + "-wal"));
}

// The Upgrade seed saved only LevelDB local storage. No other WebView data,
// key anchors, vault, credentials, profile, SHM or process files are copied.
function copyPreferences(from, to) {
  const prefs = join(from, "webview-profile");
  plain(prefs, true);
  let dir = prefs;
  let dest = fresh(to, "webview-profile");
  const names = [];
  for (let depth = 0; depth < 4; depth++) {
    const entries = readdirSync(dir);
    assert.equal(entries.length, 1);
    const [name] = entries;
    assert(/^(EBWebView|Default|Profile [0-9]+|Local Storage|leveldb)$/.test(name));
    dir = join(dir, name);
    plain(dir, true);
    dest = fresh(dest, name);
    names.push(name);
    if (name === "leveldb") break;
  }
  assert.deepEqual(names.slice(-2), ["Local Storage", "leveldb"]);
  const files = readdirSync(dir);
  assert(files.includes("CURRENT") && files.some(n => /^MANIFEST-\d+$/.test(n)));
  assert(files.some(n => /^\d+\.(log|ldb|sst)$/.test(n)));
  for (const name of files) {
    assert(/^(CURRENT|LOCK|LOG(?:\.old)?|MANIFEST-\d+|\d+\.(log|ldb|sst))$/.test(name));
    copy(join(dir, name), join(dest, name));
  }
  const current = read(join(dest, "CURRENT"), 128).toString("ascii").trim();
  assert.match(current, /^MANIFEST-\d+$/);
  assert(files.includes(current));
  return files.length;
}

function copyObjects(from, to, expected) {
  const src = join(from, "blobs");
  const dst = fresh(to, "blobs");
  if (!existsSync(src)) return assert.equal(expected, 0);
  plain(src, true);
  let count = 0;
  for (const prefix of readdirSync(src)) {
    assert(/^[a-z0-9-]{2}$/.test(prefix));
    const folder = join(src, prefix);
    plain(folder, true);
    const shard = fresh(dst, prefix);
    for (const id of readdirSync(folder)) {
      assert(/^[a-z0-9-]{16,64}$/.test(id) && id.startsWith(prefix));
      assert(!/^(cm|tz|df)-/.test(id));
      assert(++count <= expected);
      const bytes = read(join(folder, id), 1024);
      assert(samples.some(s => s.equals(bytes)));
      copy(join(folder, id), join(shard, id), 1024);
    }
  }
  assert.equal(count, expected);
}

function attachSnapshot(from, to, which) {
  plain(from, true);
  if (which === "seed") {
    const allowed = new Set(["transcript.db", "transcript.db-wal", "webview-profile", "blobs"]);
    assert(readdirSync(from).every(file => allowed.has(file)));
  }
  copyDb(from, to, "transcript.db");
  copyObjects(from, to, which === "paste" ? 3 : 0);
  return which === "seed" ? copyPreferences(from, to) : 0;
}

function call(file, sha256, cwd, args, expected) {
  assert.match(sha256, /^[0-9a-f]{64}$/i);
  assert.equal(hash(read(file, 512 * 1024 * 1024)), sha256.toLowerCase());
  const result = spawnSync(file, args, {
    cwd, windowsHide: true, encoding: "utf8", timeout: 30000, maxBuffer: 65536,
    stdio: ["ignore", "pipe", "pipe"], shell: false,
  });
  if (result.error || result.status !== 0) {
    reason = /^fixture:([a-z-]+)\s*$/.exec(result.stderr ?? "")?.[1] ??
      (result.error ? "child-process" : "child-exit");
    throw new Error();
  }
  if (expected) assert.equal(result.stdout.trim(), expected);
}

function cli(image, command, data, bundle) {
  assert(["verify", "create"].includes(command));
  if (command === "create") assert(!existsSync(bundle));
  call(image.file, image.sha, root, [
    "backup", command, command === "create" ? "--output" : "--input", bundle,
    "--data-dir", data, "--log-dir", join(root, "logs"),
  ]);
}

function unpack(bundle, output) {
  const bytes = read(bundle);
  assert(bytes.subarray(0, 10).equals(Buffer.from("AURIGABK\x00\x01", "binary")));
  const len = bytes.readUInt32BE(10);
  assert(len > 0 && len <= 65536 && bytes.length > len + 14);
  const manifest = JSON.parse(bytes.subarray(14, 14 + len).toString("utf8"));
  const payload = bytes.subarray(14 + len);
  assert.equal(manifest.format_version, 1);
  assert.equal(manifest.control_schema_version, 9);
  assert.equal(manifest.excludes_transcript_db, true);
  assert.equal(manifest.control_db_bytes, payload.length);
  assert.equal(manifest.control_db_sha256, hash(payload));
  assert(manifest.node_id && manifest.identity_fingerprint);
  assert.equal(payload.subarray(0, 16).toString("ascii"), "SQLite format 3\0");
  save(join(output, "control.db"), payload);
  return manifest;
}

function withDb(folder, name, fn) {
  const path = join(folder, name);
  plain(path);
  const db = new DatabaseSync(path, { readOnly: true });
  try {
    db.exec("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF");
    const rows = db.prepare("PRAGMA integrity_check").all();
    assert.deepEqual(rows.map(row => row.integrity_check), ["ok"]);
    assert.equal(db.prepare("PRAGMA foreign_key_check").get(), undefined);
    assert.equal(db.prepare("PRAGMA user_version").get().user_version, name === "control.db" ? 9 : 7);
    return fn(db);
  } finally {
    db.close();
  }
}

function all(db, sql) {
  return db.prepare(sql).all();
}

function rows(db, table) {
  assert.match(table, /^[a-z_]+$/);
  return all(db, "SELECT * FROM " + table).sort((a, b) => {
    const x = JSON.stringify(a), y = JSON.stringify(b);
    return x === y ? 0 : x < y ? -1 : 1;
  });
}

function controlState(db, rotated, manifest) {
  const keep = {};
  const tables = all(db, "SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%'");
  const clear = ["command_idempotency", "extension_publication", "extension_policy"];
  const forbidden = ["approval_audit", "paired_devices", "push_targets", "extension_grants", "extension_delivery"];
  for (const key of forbidden) assert.equal(rows(db, key).length, 0);
  for (const { name } of tables) {
    if (name !== "node_identity" && !clear.includes(name)) keep[name] = rows(db, name);
  }
  const identities = rows(db, "node_identity");
  assert.equal(identities.length, 1);
  const [identity] = identities;
  assert(identity.node_id && identity.identity_fingerprint);
  if (manifest) {
    assert.equal(identity.node_id, manifest.node_id);
    assert.equal(identity.identity_fingerprint, manifest.identity_fingerprint);
  }
  const reset = Object.fromEntries(clear.map(k => [k, rows(db, k)]));
  if (rotated) for (const table of clear) assert.equal(reset[table].length, 0);
  assert.equal(all(db, "SELECT * FROM extension_policy WHERE enabled != 0").length, 0);
  return { identity, keep, reset };
}

function verifyObjects(state, folder, isPaste) {
  const db = state.transcript;
  const blobs = rows(db, "blobs");
  const refs = rows(db, "session_blob_refs");
  assert.equal(blobs.length, isPaste ? 3 : 0);
  assert.equal(refs.length, blobs.length);
  if (!isPaste) return;
  verifyAttachments(state, samples, null);
  assert.equal(new Set(blobs.map(row => row.sha256_hex)).size, samples.length);
  for (const blob of blobs) {
    const id = blob.blob_id;
    assert.match(id, /^[a-z0-9-]{16,64}$/);
    assert(!/^(cm|tz|df)-/.test(id));
    assert.equal(blob.root_session_id, state.sessions[0].session_id);
    assert.equal(blob.storage_kind, "attachment");
    assert.equal(blob.compression, "none");
    assert.equal(blob.is_ephemeral, 0);
    assert.equal(blob.expires_at_ms, null);
    assert.equal(refs.filter(r => r.root_session_id === blob.root_session_id && r.blob_id === id).length, 1);
    const bytes = read(join(folder, "blobs", id.slice(0, 2), id), 1024);
    const index = samples.findIndex(sample => sample.equals(bytes));
    assert(index >= 0);
    assert.equal(blob.media_type, uploads[index].type);
    assert.equal(blob.sha256_hex, hash(bytes));
    assert.equal(blob.byte_len, bytes.length);
    assert.equal(blob.raw_byte_len, bytes.length);
  }
}

function verifyTurns(state, session, isPaste) {
  const expected = isPaste ? ["已附加 1 个附件", "Check image", "已附加 1 个附件"]
    : [session.title === "LegacyCheck" ? "HistoryCheck" : "CandidateRound"];
  const events = state.events.filter(row => row.root_session_id === session.session_id);
  assert.equal(events.length, expected.length * 3);
  assert.equal(new Set(events.map(row => row.anchor_seq)).size, events.length);
  assert.equal(new Set(events.map(row => row.event_seq)).size, events.length);
  for (const [index, text] of expected.entries()) {
    const turn = events.filter(row => row.turn_index === index).sort((a,b) => a.anchor_seq - b.anchor_seq);
    assert.deepEqual(turn.map(r => r.item_kind), ["user_prompt", "assistant_message", "assistant_message"]);
    for (const row of turn) {
      assert.equal(row.subagent_session_id, "");
      assert.equal(row.truncated_bytes, 0);
      assert.equal(row.payload_blob_id, null);
      assert.equal(row.compacted_at_ms, null);
      assert.equal(row.approval_card_json, null);
      assert.equal(row.extracted_blobs_json, null);
    }
    const [prompt, answer, end] = turn.map(r => JSON.parse(r.payload_json));
    assert.equal(prompt.textDelta, text);
    assert.equal(prompt.isComplete, true);
    assert.match(answer.textDelta, /^ok-pid=[1-9]\d*\u2028line2\u2029line3$/u);
    assert.equal(end.itemKey, "t" + index + ":turn_end");
    assert.equal(end.textDelta, "");
    assert.equal(end.isComplete, true);
  }
}

function inspect(folder, which, rotated = false, manifest) {
  return withDb(folder, "control.db", control => withDb(folder, "transcript.db", transcript => {
    const state = inspectState(control, transcript);
    const ctl = controlState(control, rotated, manifest);
    const isPaste = which === "paste";
    const phase = isPaste ? verifyInteraction(state, "Paste", "mock") : verifyUpgrade(state, which);
    const n = which === "repeat" ? 2 : 1;
    assert.equal(state.sessions.length, n);
    assert.equal(ctl.keep.sessions.length, n);
    assert.equal(ctl.keep.workspaces.length, n);
    // V8+ allows unknown provenance, including a missing row. Retain it exactly.
    assert(ctl.keep.session_provenance.every(r => state.sessions.some(s => s.session_id === r.session_id)));
    assert.equal(state.streams.length, n);
    assert.equal(ctl.keep.transcript_recovery.length, n);
    const points = rows(transcript, "transcript_recovery");
    assert.equal(points.length, n);
    const history = {};
    for (const row of all(transcript, "SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%'")) {
      history[row.name] = rows(transcript, row.name);
    }
    for (const key of ["active_dirty_sessions", "gap_ranges", "history_segments", "session_subagents"]) {
      assert.equal(history[key].length, 0);
    }
    assert.equal(history.execution_records.length, state.events.length);
    for (const session of state.sessions) {
      assert.match(session.native_session_id, /^codex-thread:codex-raw-root-[1-9]\d*$/);
      const sid = session.session_id;
      const p = ctl.keep.session_provenance.find(r => r.session_id === sid);
      if (p) {
        assert(p.creation_source === null || p.creation_source === "internal");
        assert(p.first_managed_at_ms === null || p.first_managed_at_ms > 0);
      }
      const stream = state.streams.find(r => r.root_session_id === sid);
      const c = ctl.keep.transcript_recovery.find(r => r.session_id === sid);
      const t = points.find(r => r.root_session_id === sid);
      assert(c && t && stream && c.close_receipt && c.pair_id);
      assert.equal(c.pending_action, null);
      assert.equal(c.run_id, null);
      assert.equal(c.revert_from_turn, null);
      for (const field of ["pair_id", "generation", "close_receipt", "watermark"]) {
        assert.equal(c[field], t[field]);
      }
      assert.equal(stream.generation, c.generation);
      assert.equal(stream.last_event_seq, c.watermark);
      assert.equal(stream.last_event_seq, Math.max(...state.events.filter(r => r.root_session_id === sid).map(r => r.event_seq)));
      verifyTurns(state, session, isPaste);
    }
    verifyObjects(state, folder, isPaste);
    return { ctl, history, phase, prompts: state.prompts.length };
  }));
}

function verifyRotation(before, after) {
  assert.notEqual(before.ctl.identity.node_id, after.ctl.identity.node_id);
  assert.notEqual(before.ctl.identity.identity_fingerprint, after.ctl.identity.identity_fingerprint);
  assert(after.ctl.identity.rotated_at_ms > 0);
  assert.deepEqual(before.ctl.keep, after.ctl.keep);
  assert.deepEqual(before.history, after.history);
}

function compareLegacy(seed, repeat) {
  assert.deepEqual(seed.ctl.identity, repeat.ctl.identity);
  assert.equal(seed.phase.legacy, repeat.phase.legacy);
  const id = seed.ctl.keep.sessions[0].session_id;
  assert.deepEqual(seed.ctl.keep.session_provenance, repeat.ctl.keep.session_provenance.filter(r => r.session_id === id));
  for (const key of ["execution_records", "session_turn_anchors", "transcript_events", "session_blob_refs"]) {
    assert.deepEqual(seed.history[key], repeat.history[key].filter(r => r.root_session_id === id));
  }
}

// Each executable receives its own keyless *copy*. backup create actually opens the
// control store and exports a new payload. The other version verifies that payload.
function crossRead(images, which, restored, expected) {
  for (const [i, image] of images.entries()) {
    stage = which + "-read-" + image.name;
    const data = fresh(root, which + "-reopen-" + image.name);
    copyDb(restored, data, "control.db");
    const output = join(root, which + "-" + image.name + ".aurigabk");
    cli(image, "create", data, output);
    cli(images[1 - i], "verify", data, output);
    const extracted = fresh(root, which + "-reread-" + image.name);
    const manifest = unpack(output, extracted);
    const actual = withDb(extracted, "control.db", db => controlState(db, true, manifest));
    assert.deepEqual(actual, expected);
  }
}

function examine(which, dir, images) {
  const seed = which === "seed";
  const from = join(dir, seed ? "snapshot" : "data");
  const input = fresh(root, which);
  const bundle = join(input, "input.aurigabk");
  const pristine = fresh(root, which + "-pristine");
  stage = which + "-snapshot";
  const prefCount = attachSnapshot(from, pristine, which);
  stage = which + "-pack";
  if (seed) {
    copy(join(dir, "control.aurigabk"), bundle);
  } else {
    copyDb(from, pristine, "control.db");
    // Prove this is the specified synthetic run before invoking either executable.
    inspect(pristine, which);
    const pack = fresh(root, which + "-pack");
    copyDb(from, pack, "control.db");
    cli(images[1], "create", pack, bundle);
  }
  const digest = hash(read(bundle));
  for (const image of images) {
    stage = which + "-verify-" + image.name;
    const sandbox = fresh(root, which + "-verify-" + image.name);
    cli(image, "verify", sandbox, bundle);
    assert.equal(hash(read(bundle)), digest);
  }
  stage = which + "-validate-input";
  const decoded = seed ? pristine : fresh(root, which + "-decoded");
  const manifest = unpack(bundle, decoded);
  const before = inspect(pristine, which, false, manifest);
  if (!seed) {
    const packed = withDb(decoded, "control.db", db => controlState(db, false, manifest));
    assert.deepEqual(packed, before.ctl);
  }
  stage = which + "-host";
  call(worker, workerHash, input, ["restore-fixture"], "OK cross-rotated");
  assert.equal(hash(read(bundle)), digest);
  const target = join(input, "restored");
  plain(target, true);
  stage = which + "-restore-history";
  assert.equal(attachSnapshot(from, target, which), prefCount);
  const after = inspect(target, which, true);
  verifyRotation(before, after);
  if (which === "paste") {
    stage = "paste-blob-read";
    call(worker, workerHash, input, ["read-paste"], "OK paste-read");
  }
  crossRead(images, which, target, after.ctl);
  stage = which + "-final";
  assert.deepEqual(inspect(target, which, true), after);
  assert.equal(hash(read(bundle)), digest);
  results[which] = {
    sessions: after.ctl.keep.sessions.length, events: after.history.transcript_events.length,
    prompts: after.prompts, answers: after.prompts, closurePairs: after.history.transcript_recovery.length,
    provenanceRows: after.ctl.keep.session_provenance.length,
    attachments: after.history.session_blob_refs.length, fullReads: which === "paste" ? 3 : 0,
    rangeReads: which === "paste" ? 3 : 0, preferencesFiles: prefCount, schema: [9, 7],
    verifiedBy: ["baseline", "candidate"], reopenedBy: ["baseline", "candidate"],
    protectedHistoryEqual: true, identityRotated: true, oldReceipts: before.ctl.reset.command_idempotency.length,
    restoredReceipts: after.ctl.reset.command_idempotency.length, approvals: 0, pairedDevices: 0, extensionGrants: 0,
  };
  return before;
}

try {
  assert.equal(process.platform, "win32");
  assert.match(basename(root), /^ivr-[a-f0-9]{32}$/);
  plain(root, true);
  assert.deepEqual(readdirSync(root).sort(), ["logs", "profile", "tmp"]);
  const upgrade = source(upgradeScope);
  const images = [
    { name: "baseline", file: join(upgrade, "bin", "Baseline", "auri.exe"), sha: oldHash },
    { name: "candidate", file: join(upgrade, "bin", "Candidate", "auri.exe"), sha: newHash },
  ];
  const seed = examine("seed", upgrade, images);
  const repeat = examine("repeat", upgrade, images);
  stage = "legacy-continuity";
  compareLegacy(seed, repeat);
  results.legacyEqual = true;
  if (pasteScope) {
    assert.notEqual(pasteScope, upgradeScope);
    examine("paste", source(pasteScope), images);
  } else results.paste = "not-run";
  stage = "immutable-sources";
  for (const [path, expected] of sourceHashes) assert.equal(hash(read(path)), expected);
  results.sourcesUnchanged = true;
  console.log(JSON.stringify({ ok: true, results }));
} catch (error) {
  const line = /(?:restore|vue-[a-z-]+)\.mjs:(\d+):\d+/.exec(error?.stack ?? "")?.[1] ?? "unknown";
  console.log(JSON.stringify({ ok: false, stage, reason, line, results }));
  process.exitCode = 1;
}
