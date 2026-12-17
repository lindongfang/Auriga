import assert from "node:assert/strict";
import { existsSync, lstatSync, readFileSync, readdirSync, realpathSync } from "node:fs";
import { join, resolve } from "node:path";
import { marker } from "./vue-blob.mjs";
import { DatabaseSync } from "node:sqlite";
import { testFile } from "./vue-upgrade-state.mjs";

// 仅在两程序均已退出后读取本轮空根。不输出数据库内容、路径或身份。
function verify(root, catalog) {
  const tables = [
    ["control.db", ["sessions", "workspaces", "approval_audit"]],
    ["transcript.db", ["transcript_sessions", "transcript_events", "session_blob_refs", "blobs"]],
  ];
  for (const [file, names] of tables) {
    const db = new DatabaseSync(testFile(root, "data", file), { readOnly: true });
    try {
      assert.equal(db.prepare("PRAGMA integrity_check").get().integrity_check, "ok");
      assert.equal(db.prepare("PRAGMA foreign_key_check").get(), undefined);
      if (file === "control.db") assert.equal(db.prepare("SELECT count(*) AS n FROM node_identity").get().n, 1);
      for (const name of names) assert.equal(db.prepare("SELECT count(*) AS n FROM " + name).get().n, 0);
    } finally {
      db.close();
    }
  }
  if (catalog) {
    const pid = readFileSync(testFile(root, "driver.pid"), "utf8");
    assert.match(pid, /^[1-9][0-9]*$/);
    const frames = readFileSync(testFile(root, "mock.jsonl"), "utf8").trimEnd().split(/\r?\n/);
    assert.ok(frames.map(frame => JSON.parse(frame).method).join(",") === "initialize,initialized,model/list");
    return Number(pid);
  }
  for (const stamp of ["driver.pid", "mock.jsonl"]) assert.equal(existsSync(join(root, stamp)), false);
}

// 主窗附件组还检查物理分片目录、两库和本轮日志。仅读取独立测试根，不写入或删除。
function verifyCleaned(root) {
  const check = (...parts) => {
    const raw = readFileSync(testFile(root, ...parts));
    for (const pattern of [marker, Buffer.from(marker).toString("base64"), Buffer.from(marker, "utf16le")]) {
      assert.ok(!raw.includes(pattern));
    }
  };
  const entries = (...parts) => {
    const dir = join(root, ...parts);
    assert.ok(lstatSync(dir).isDirectory());
    assert.equal(realpathSync.native(dir).toLowerCase(), resolve(dir).toLowerCase());
    return readdirSync(dir, { withFileTypes: true });
  };
  for (const shard of entries("data", "blobs")) {
    assert.ok(shard.isDirectory() && /^[a-f0-9]{2}$/.test(shard.name));
    assert.equal(entries("data", "blobs", shard.name).length, 0);
  }
  function logs(...parts) {
    for (const child of entries(...parts)) {
      assert.ok(child.isDirectory() || child.isFile());
      if (child.isDirectory()) logs(...parts, child.name);
      else check(...parts, child.name);
    }
  }
  logs("logs");
  for (const db of ["control.db", "transcript.db"]) check("data", db);
}

try {
  const catalog = verify(process.argv[2], process.argv[3] === "BlobSolidCatalog");
  const cleaned = ["BlobSolid", "BlobVue", "BlobSolidCatalog"].includes(process.argv[3]);
  if (cleaned) verifyCleaned(process.argv[2]);
  console.log(JSON.stringify({ empty: true, catalog, ...(cleaned ? { cleaned } : {}) }));
} catch (error) {
  const position = /vue-empty-state\.mjs:\d+:\d+/.exec(error?.stack ?? "")?.[0] ?? "unknown";
  console.log(JSON.stringify({ failed: true, position }));
  process.exitCode = 1;
}
