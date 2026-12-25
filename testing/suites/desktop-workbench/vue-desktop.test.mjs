// 只检查构建输入与观察脚本，不启动桌面、节点或驱动。
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, realpathSync, rmdirSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { digest } from "../../ci/windows/material.mjs";
import { requireAssetPaths } from "../../ci/windows/workbench.mjs";
import { buildDesktop, cargoEnvironment, checkFiles, observerFiles, options } from "./vue-desktop.mjs";
import { buildBridge } from "./vue-handover-build.mjs";

const root = fileURLToPath(new URL("../../../", import.meta.url));
const app = join(root, "clients/apps/desktop");
const dist = join(app, "dist");
const web = join(dist, "web");
const qa = join(dist, "qa-blob-aB4567");
const html = '<main id="workbench"></main><script type="module" src="/main.js"></script>';
const record = (name, body) => ({ name, bytes: Buffer.byteLength(body), sha256: digest(body) });
const assets = [record("index.html", html), record("main.js", "app")];

test("普通桌面禁用外部配置，观察组只能使用独立目录且不能混选", async () => {
  assert.equal(options(["--release"]).observer, undefined);
  assert.equal(options(["--observe-blob"]).observer, "blob");
  assert.throws(() => options(["--observe-blob", "vue"]), { code: "ERR_PARSE_ARGS_UNEXPECTED_POSITIONAL" });
  assert.throws(() => options(["--observe-files", "--observe-blob"]), /观察组必须分开/);
  const env = { PATH: "test" };
  assert.deepEqual(cargoEnvironment(env), env);
  assert.deepEqual(JSON.parse(cargoEnvironment(env, qa).TAURI_CONFIG), { build: { frontendDist: "../dist/qa-blob-aB4567" } });
  assert.equal(env.TAURI_CONFIG, undefined);
  for (const key of ["TAURI_CONFIG", "tauri_config"]) {
    assert.throws(() => cargoEnvironment({ [key]: "{}" }), /外部覆盖/);
  }
  for (const dir of [web, join(dist, "vue-preview"), join(web, "qa-blob-aB4567"), join(dist, "qa-other-aB4567")]) {
    assert.throws(() => cargoEnvironment(env, dir), /观察目录/);
  }
  await assert.rejects(buildDesktop({ targetDir: web }), /独立输出/);
  await assert.rejects(buildBridge(app, web, "handover", []), { code: "ERR_ASSERTION" });
});

test("自动退出计时拒绝带观察脚本的程序", () => {
  const script = fileURLToPath(new URL("./vue-startup.mjs", import.meta.url));
  const result = spawnSync(process.execPath, [script, "--observe-refresh"], { encoding: "utf8", windowsHide: true });
  assert.equal(result.status, 1);
  assert.match(result.stderr, /普通启动计时不接受观察组/);
});

test("观察页只增加指定脚本，原始入口、懒分块与观察脚本逐件核对", t => {
  const dir = mkdtempSync(join(realpathSync.native(tmpdir()), "auri-vue-files-"));
  const names = new Set();
  function put(name, body) {
    writeFileSync(join(dir, name), body);
    names.add(name);
  }
  t.after(() => {
    for (const file of names) unlinkSync(join(dir, file));
    rmdirSync(dir);
  });
  const baseline = [...assets, record("part.js", "part")];
  const { page, script, files } = observerFiles("blob", html, baseline);
  assert.equal(script, readFileSync(new URL("./vue-blob.mjs", import.meta.url), "utf8"));
  assert.equal(page.replace('<script type="module" src="/qa-observer.js"></script>\n    ', ""), html);
  assert.throws(() => observerFiles("blob", html + " ", baseline), /观察页与入口不符/);
  assert.throws(() => observerFiles("blob", html + html, [record("index.html", html + html)]), /唯一入口/);
  put("index.html", page);
  put("main.js", "app");
  put("qa-observer.js", script);
  assert.throws(() => checkFiles(dir, files), /观察资源/);
  put("part.js", "part");
  checkFiles(dir, files);
  for (const [file, body] of [["main.js", "app"], ["part.js", "part"], ["qa-observer.js", script]]) {
    put(file, "x".repeat(Buffer.byteLength(body)));
    assert.throws(() => checkFiles(dir, files), /观察资源/);
    put(file, body);
  }
  checkFiles(dir, files);
  put("extra.js", "extra");
  assert.throws(() => checkFiles(dir, files), /观察资源/);
});

test("Cargo 依赖核对区分普通目录、指定观察目录及同名混装", () => {
  const exe = join(root, "QA builds", "auri-desktop.exe");
  const escape = path => path.replaceAll(" ", "\\ ");
  const line = (first, second) => escape(exe) + ": " + escape(join(first, "index.html")) + " " + escape(join(second, "main.js"));
  requireAssetPaths(line(web, web), exe, root, assets);
  requireAssetPaths(line(qa, qa), exe, root, assets, { observerDir: qa });
  assert.throws(() => requireAssetPaths(line(qa, qa), exe, root, assets), /wrong-embedded-workbench/);
  for (const dirs of [[web, web], [qa, web], [qa, join(dist, "qa-blob-123456")]]) {
    assert.throws(() => requireAssetPaths(line(...dirs), exe, root, assets, { observerDir: qa }), /wrong-embedded-workbench/);
  }
});
