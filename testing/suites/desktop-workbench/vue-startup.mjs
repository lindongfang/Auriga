// 对 Vue 正式入口单独采样。计时止于 desktop_bootstrap_state，不代表历史已渲染。
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync } from "node:fs";
import { once } from "node:events";
import { setTimeout as delay } from "node:timers/promises";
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

// The foreground child holds the exclusive directory lock. Its process handle
// distinguishes a replacement even when the node ID and data directory survive.
function checkHost(child, original) {
  assert.ok(Number.isInteger(original) && original > 0 && child.pid === original &&
    child.exitCode === null && child.signalCode === null, "isolated host changed or exited");
}

async function measure(hot, count) {
  const dir = mkdtempSync(join(tmpdir(), "auri-vue-start-"));
  const args = ["--data-dir", join(dir, "data"), "--log-dir", join(dir, "logs")];
  const options = { encoding: "utf8", windowsHide: true, timeout: 45000,
    env: { ...process.env, WEBVIEW2_USER_DATA_FOLDER: join(dir, "webview") } };
  const samples = [];
  let host, original;
  const admin = action => spawnSync(cli, [...args, "daemon", action], { ...options, stdio: "ignore", timeout: 10000 });
  try {
    if (hot) {
      host = spawn(cli, [...args, "daemon", "start", "--foreground"],
        { env: options.env, windowsHide: true, stdio: "ignore" });
      await once(host, "spawn");
      original = host.pid;
      const deadline = performance.now() + 30000;
      while (admin("status").status !== 0) {
        checkHost(host, original);
        assert.ok(performance.now() < deadline, "isolated host did not become ready");
        await delay(100);
      }
    }
    for (let i = hot ? -1 : 0; i < count; i++) {
      if (hot) checkHost(host, original);
      const start = performance.now();
      const result = spawnSync(desktop, [...args, "--smoke-exit-after-ready"], options);
      const total = performance.now() - start;
      assert.equal(result.status, 0, "Vue window failed or timed out");
      const line = result.stdout.split(/\r?\n/).find(s => s.startsWith("{") && s.includes('"firstReadyMs"'));
      assert.ok(line, "missing desktop bootstrap measurements");
      const { attachHandshakeMs: attach, firstReadyMs: ready } = JSON.parse(line);
      assert.ok([attach, ready].every(ms => Number.isFinite(ms) && ms >= 0) && attach <= ready);
      if (hot) {
        await delay(20);
        checkHost(host, original);
        assert.equal(admin("status").status, 0, "isolated host not responding");
      }
      if (i >= 0) samples.push({ attach, ready, total });
    }
  } finally {
    const stop = admin("stop");
    if (host?.pid) {
      const deadline = performance.now() + 10000;
      while (host.exitCode === null && host.signalCode === null && performance.now() < deadline) await delay(50);
      if (host.exitCode === null && host.signalCode === null) host.kill();
      assert.equal(host.exitCode, 0, "foreground host did not stop cleanly");
      assert.throws(() => checkHost(host, original), /host changed or exited/);
    }
    assert.equal(stop.status, 0, "failed to stop isolated host");
  }
  return samples;
}

const rounds = 5;
const cold = [];
for (let i = 0; i < rounds; i++) cold.push((await measure(false, 1))[0]);
const hot = await measure(true, rounds);
assert.throws(() => checkHost({ pid: 2, exitCode: null, signalCode: null }, 1), /host changed or exited/);
assert.throws(() => checkHost({}, undefined), /host changed or exited/);
console.log("PASS same foreground host through warmup and five attaches, replacement and missing identity rejected");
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
