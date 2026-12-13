// 对 Vue 正式入口单独采样。计时止于 desktop_bootstrap_state，不代表历史已渲染。
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { performance } from "node:perf_hooks";
import { fileURLToPath } from "node:url";
import assert from "node:assert/strict";

const root = fileURLToPath(new URL("../../../", import.meta.url));
const flags = process.argv.slice(2);
const release = flags.includes("--release");
assert.equal(flags.length, Number(release));
const app = "clients/apps/desktop-workbench";
const dist = app + "/dist/web";
const env = { ...process.env };
delete env.TAURI_CONFIG;
assert.ok(!existsSync(join(root, app, "src")) && !existsSync(join(root, app, "vue/dev")));
assert.match(readFileSync(join(root, dist, "index.html"), "utf8"), /id="workbench"/);
assert.match(readFileSync(join(root, dist, "index.html"), "utf8"), /<script[^>]*type="module"/);
const build = spawnSync("cargo", ["build", "--locked", "-p", "auriga-node", "-p", "auriga-desktop",
  "--bin", "auri", "--bin", "auri-desktop", "--message-format=json-render-diagnostics", ...(release ? ["--release"] : [])], {
  cwd: root, env,
  stdio: ["ignore", "pipe", "inherit"], encoding: "utf8", windowsHide: true, maxBuffer: 32 * 1024 * 1024,
});
assert.equal(build.status, 0, "Vue desktop build failed");
const artifacts = build.stdout.trim().split(/\r?\n/).map(line => JSON.parse(line));
function executable(name) {
  const matches = artifacts.filter(a => a.reason === "compiler-artifact" && a.target.name === name && a.executable);
  assert.equal(matches.length, 1);
  return matches[0].executable;
}
const desktop = executable("auri-desktop");
const cli = executable("auri");

function measure(hot, count) {
  const dir = mkdtempSync(join(tmpdir(), "auri-vue-start-"));
  const args = ["--data-dir", join(dir, "data"), "--log-dir", join(dir, "logs")];
  const options = { encoding: "utf8", windowsHide: true, timeout: 45000,
    env: { ...process.env, WEBVIEW2_USER_DATA_FOLDER: join(dir, "webview") } };
  const samples = [];
  try {
    for (let i = hot ? -1 : 0; i < count; i++) {
      const start = performance.now();
      const result = spawnSync(desktop, [...args, "--smoke-exit-after-ready"], options);
      const total = performance.now() - start;
      assert.equal(result.status, 0, "Vue window failed or timed out");
      const line = result.stdout.split(/\r?\n/).find(s => s.startsWith("{") && s.includes('"firstReadyMs"'));
      assert.ok(line, "missing desktop bootstrap measurements");
      const { attachHandshakeMs: attach, firstReadyMs: ready } = JSON.parse(line);
      assert.ok([attach, ready].every(ms => Number.isFinite(ms) && ms >= 0) && attach <= ready);
      if (i >= 0) samples.push({ attach, ready, total });
    }
  } finally {
    const stop = spawnSync(cli, [...args, "daemon", "stop"], options);
    assert.equal(stop.status, 0, "failed to stop isolated host");
  }
  return samples;
}

const rounds = 5;
const cold = Array.from({ length: rounds }, () => measure(false, 1)[0]);
const hot = measure(true, rounds);
function median(rows, key) {
  return rows.map(row => row[key]).sort((a, b) => a - b)[Math.floor(rows.length / 2)];
}
const coldReady = median(cold, "ready");
const coldTotal = median(cold, "total");
const hotAttach = median(hot, "attach");
console.log(JSON.stringify({ os: process.platform, arch: process.arch, release, cold, hot, coldReady, coldTotal, hotAttach }));
if (release) {
  assert.ok(coldReady <= 1500 && coldTotal <= 1500, "DESK-003 cold start exceeded 1500 ms");
  assert.ok(hotAttach <= 300, "DESK-003 hot attach exceeded 300 ms");
}
