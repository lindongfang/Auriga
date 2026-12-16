import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { testFile } from "./vue-upgrade-state.mjs";

// 仅在两程序均已退出后读取本轮空根。不输出数据库内容、路径或身份。
function verify(root) {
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
  for (const stamp of ["driver.pid", "mock.jsonl"]) assert.equal(existsSync(join(root, stamp)), false);
}

try {
  verify(process.argv[2]);
  console.log(JSON.stringify({ empty: true }));
} catch (error) {
  const position = /vue-empty-state\.mjs:\d+:\d+/.exec(error?.stack ?? "")?.[0] ?? "unknown";
  console.log(JSON.stringify({ failed: true, position }));
  process.exitCode = 1;
}
