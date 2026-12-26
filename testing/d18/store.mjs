// From the workspace root run node testing/d18/store.mjs with a dedicated CARGO_TARGET_DIR and TEMP.
// Only this supervisor and the writer see the input bytes. No raw stream is logged or saved.
import assert from "node:assert/strict";
import { Buffer } from "node:buffer";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, lstatSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync } from "node:fs";
import { release, tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import process from "node:process";

const hash = bytes => createHash("sha256").update(bytes).digest("hex");
const manifest = readFileSync(new URL("../fixtures/d18/fulltext-positive-v1.json", import.meta.url));
const { id, specimens, identity } = JSON.parse(manifest);
const bodies = specimens.map(s => {
  const unit = Buffer.from(s.label + "|字|🚀\r\n");
  const tail = Buffer.from(s.label + ":EOF\t  ");
  const n = s.nBytes - tail.length;
  const body = Buffer.concat([Buffer.from(unit.toString().repeat(Math.floor(n / unit.length))),
    Buffer.alloc(n % unit.length, s.fillAscii), tail]);
  assert.equal(body.length, 700022);
  assert.equal(hash(body), s.sha256);
  return body;
});
assert(process.env.CARGO_TARGET_DIR, "provide an independent Cargo target directory");
const build = spawnSync("cargo", [
  "test", "--locked", "--offline", "-p", "auriga-transcript-store", "--features", "performance-probe",
  "--test", "d18_store_writer", "--test", "d18_store_reader", "--no-run", "--message-format=json",
], { stdio: ["ignore", "pipe", "inherit"], encoding: "utf8", timeout: 600000, maxBuffer: 16 * 1024 * 1024 });
assert.equal(build.status, 0, "Store test targets did not compile");
const cargo = build.stdout.trim().split(/\r?\n/).map(line => JSON.parse(line));
assert.equal(cargo.at(-1).success, true);
const roles = ["writer", "reader"].map(role => {
  const target = "d18_store_" + role;
  const matches = cargo.filter(x => x.executable && x.target.name === target && x.target.kind.includes("test"));
  assert.equal(matches.length, 1);
  const file = realpathSync(matches[0].executable);
  assert.equal(dirname(file), realpathSync(join(process.env.CARGO_TARGET_DIR, "debug", "deps")));
  assert.match(basename(file), new RegExp("^" + target + "-[0-9a-f]+(\\.exe)?$"));
  return file;
});
const sources = ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "testing/d18/store.mjs"];
for (const crate of ["platform", "protocol", "transcript-store"]) {
  const dir = "crates/" + crate;
  sources.push(dir + "/Cargo.toml");
  for (const file of readdirSync(dir + "/src", { recursive: true })) {
    if (file.endsWith(".rs")) sources.push(dir + "/src/" + file.replaceAll("\\", "/"));
  }
}
for (const file of ["d18/mod.rs", "d18_store_reader.rs", "d18_store_writer.rs"]) {
  sources.push("crates/transcript-store/tests/" + file);
}
const sourceDigest = hash(sources.sort().map(path => hash(readFileSync(path)) + "  " + path + "\n").join(""));
const receipt = { id, sourceDigest, sourceCount: sources.length, manifest: hash(manifest), os: process.platform, release: release(), arch: process.arch,
  roles: [], fields: [], passed: false };
const parent = realpathSync(tmpdir());
const dir = mkdtempSync(join(parent, "d18-store-"));
const initial = lstatSync(dir, { bigint: true });
const guard = () => {
  const current = lstatSync(dir, { bigint: true });
  assert(current.isDirectory() && current.dev === initial.dev && current.ino === initial.ino);
  assert(realpathSync(dir) === dir && dirname(dir) === parent);
};
const deadline = Date.now() + 60000;
function run(index, input) {
  guard();
  const exe = roles[index];
  const sha256 = hash(readFileSync(exe));
  const timeout = deadline - Date.now();
  assert(timeout > 0);
  const started = new Date().toISOString();
  // spawnSync waits on this child and drains both pipes before returning.
  const result = spawnSync(exe, ["--d18"], {
    cwd: dir, input, env: { SystemRoot: process.env.SystemRoot, TEMP: dir, TMP: dir },
    timeout, maxBuffer: index ? 4 * 1024 * 1024 : 4096, windowsHide: true,
  });
  const { pid, status, signal, stdout, stderr } = result;
  receipt.roles.push({ role: index ? "reader" : "writer", sha256, pid, started,
    waited: new Date().toISOString(), status, signal, stdinBytes: input.length, stdoutBytes: stdout?.length });
  if (index && status !== 0 && stdout) {
    // Keep only page metadata when a reader assertion aborts the transfer.
    const pages = [];
    for (let pos = 0; pos < stdout.length;) {
      const end = stdout.indexOf(10, pos);
      if (end < pos || end - pos > 512) break;
      const { offset, len, next, decoded, field, status: state } = JSON.parse(stdout.subarray(pos, end));
      if (!Number.isInteger(len) || len <= 0) break;
      pages.push({ field, offset, len, next, decoded, state });
      pos = end + 1 + len;
    }
    receipt.lastPages = pages.slice(-6);
  }
  assert(!result.error && status === 0 && signal === null && stderr.length === 0, "Store role failed");
  return stdout;
}
function verify(stream) {
  let cursor = 0;
  let total = 0;
  for (const [i, spec] of specimens.entries()) {
    const expected = bodies[i];
    const record = { item: spec.item, field: spec.field, revision: spec.expectedRevision,
      expectedBytes: spec.nBytes, expectedSha256: spec.sha256, offsets: [], peakDecoded: 0 };
    receipt.fields.push(record);
    const chunks = [];
    let offset = 0;
    for (;;) {
      const end = stream.indexOf(10, cursor);
      assert(end > cursor && end - cursor < 512);
      const page = JSON.parse(stream.subarray(cursor, end));
      assert(page.item === spec.item && page.field === spec.field && page.revision === spec.expectedRevision);
      assert(page.status === "complete" && page.offset === offset && page.len > 0 && page.len <= 65536);
      assert(page.decoded <= 65536);
      record.offsets.push(offset);
      record.peakDecoded = Math.max(record.peakDecoded, page.decoded);
      chunks.push(stream.subarray(end + 1, end + 1 + page.len));
      cursor = end + 1 + page.len;
      offset += page.len;
      if (page.next === null) break;
      assert.equal(page.next, offset);
    }
    const actual = Buffer.concat(chunks);
    const tail = Buffer.from(spec.label + ":EOF\t  ");
    Object.assign(record, { bytes: actual.length, sha256: hash(actual), terminal: offset,
      tail: actual.subarray(-tail.length).equals(tail), equal: actual.equals(expected) });
    assert(record.equal && record.tail && record.sha256 === spec.sha256 && offset === spec.nBytes, "incomplete field");
    total += offset;
  }
  assert.equal(total, identity.totalBytes);
  assert(stream.subarray(cursor).equals(Buffer.from("D18/COLD/END/v1")));
  Object.assign(receipt, { total, terminalAndEof: true, listDecoded: 0, blobWritesDuringReads: 0 });
}
try {
  assert.equal(readdirSync(dir).length, 0);
  const writer = run(0, Buffer.concat(bodies));
  const loc = JSON.parse(writer);
  assert.deepEqual(Object.keys(loc).sort(), ["generation", "items", "root"]);
  assert.match(loc.root, /^d18-[a-f0-9]{16}$/);
  assert.match(loc.generation, /^tg1_[0-9a-f]{16}_[0-9a-f]{16}$/);
  assert.deepEqual(loc.items, [specimens[0], specimens[3]].map(s => [s.item, s.expectedRevision]));
  receipt.locator = loc;
  receipt.clean = true;
  assert.deepEqual(readdirSync(dir), ["store"]);
  const db = lstatSync(join(dir, "store", "transcript.db"), { bigint: true });
  assert(db.isFile() && db.size > 0n);
  verify(run(1, Buffer.from(JSON.stringify(loc))));
  const after = lstatSync(join(dir, "store", "transcript.db"), { bigint: true });
  assert(after.isFile() && db.ino === after.ino && db.dev === after.dev);
  receipt.sameDatabase = true;
  receipt.passed = true;
} finally {
  guard();
  rmSync(dir, { recursive: true });
  receipt.cleaned = !existsSync(dir);
  receipt.passed &&= receipt.cleaned;
  process.stdout.write(JSON.stringify(receipt, null, 2) + "\n");
  assert(receipt.cleaned);
}
