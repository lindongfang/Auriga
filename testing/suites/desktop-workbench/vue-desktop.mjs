// IVS-009。普通桌面沿用默认壳配置。显式观察组只在独立网页副本上加入测试脚本。
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import { cpSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { basename, isAbsolute, join, relative, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { parseArgs } from "node:util";
import { contained, digest, equal, json, measure } from "../../ci/windows/material.mjs";
import { walk } from "../../ci/windows/source.mjs";
import { requireAssetPaths, requireEmbeddedAssets, webProof } from "../../ci/windows/workbench.mjs";
import { bridgeGroups, buildBridge } from "./vue-handover-build.mjs";

const root = fileURLToPath(new URL("../../../", import.meta.url));
const app = join(root, "clients/apps/desktop");
const dist = join(app, "dist");
const groups = [...bridgeGroups, "refresh", "latency", "blob"];

export function options(args = process.argv.slice(2)) {
  const flag = { type: "boolean" };
  const { values } = parseArgs({ args, options: {
    "target-dir": { type: "string" }, release: flag, "with-mock": flag,
    ...Object.fromEntries(groups.map(name => ["observe-" + name, flag])),
  } });
  const probes = groups.filter(name => values["observe-" + name]);
  assert.ok(probes.length <= 1, "观察组必须分开运行");
  return { targetDir: values["target-dir"], release: values.release, withMock: values["with-mock"], observer: probes[0] };
}

function fingerprint(files) {
  const hash = createHash("sha256");
  for (const { name, sha256 } of files) hash.update(name).update("\0").update(sha256);
  return hash.digest("hex");
}

export function checkFiles(dir, expected) {
  const actual = walk(dir).map(name => ({ name, ...measure(join(dir, name)) }));
  equal(actual, expected, "观察资源与本次构建不符");
}

function content(name, text) {
  return { name, bytes: Buffer.byteLength(text), sha256: digest(text) };
}

export function observerFiles(kind, html, assets) {
  assert.ok(groups.includes(kind), "未知观察组");
  equal(content("index.html", html), assets.find(file => file.name === "index.html"), "观察页与入口不符");
  const entry = '<script type="module"';
  assert.equal(html.split(entry).length, 2, "必须有唯一入口");
  const source = name => readFileSync(new URL("./vue-" + name + ".mjs", import.meta.url), "utf8");
  const script = kind === "handover" ? source("refresh") + "\n" + source("handover") : source(kind);
  const page = html.replace(entry, '<script type="module" src="/qa-observer.js"></script>\n    ' + entry);
  const files = assets.map(file => file.name === "index.html" ? content(file.name, page) : file);
  files.push(content("qa-observer.js", script));
  files.sort((a, b) => a.name < b.name ? -1 : a.name > b.name ? 1 : 0);
  return { page, script, files };
}

// 普通组逐件复制。需观测桥调用的组用同一正式配置重新编译，按模块集合和内存中生成的每件资源核对。
async function withObserver(kind, proof) {
  const dir = mkdtempSync(join(dist, "qa-" + kind + "-"));
  let assets = proof.web;
  if (bridgeGroups.includes(kind)) {
    const recorded = json(join(root, proof.webBuild.name));
    assets = await buildBridge(app, dir, kind, recorded.modules);
  } else {
    cpSync(join(dist, "web"), dir, { recursive: true, force: false, errorOnExist: true });
  }
  checkFiles(dir, assets);
  const index = join(dir, "index.html");
  const { page, script, files } = observerFiles(kind, readFileSync(index, "utf8"), assets);
  writeFileSync(join(dir, "qa-observer.js"), script, { flag: "wx" });
  writeFileSync(index, page);
  checkFiles(dir, files);
  return { dir, files };
}

export function cargoEnvironment(env, observerDir) {
  assert.ok(!Object.keys(env).some(key => key.toUpperCase() === "TAURI_CONFIG"), "不允许外部覆盖桌面配置");
  if (!observerDir) return { ...env };
  const name = basename(observerDir);
  const match = /^qa-([a-z]+)-[a-zA-Z0-9]{6}$/.exec(name);
  assert.ok(match && groups.includes(match[1]) && relative(join(dist, name), observerDir) === "", "观察目录不符");
  return { ...env, TAURI_CONFIG: JSON.stringify({ build: { frontendDist: "../dist/" + name } }) };
}

export async function buildDesktop({ targetDir, release = false, withMock = false, observer }) {
  assert.ok(targetDir && isAbsolute(targetDir), "请指定独立的绝对输出目录 --target-dir");
  const target = resolve(targetDir);
  assert.ok(relative(join(root, "target"), target) && !contained(join(root, "clients"), target), "须使用独立输出目录");
  assert.ok(observer === undefined || groups.includes(observer), "未知观察组");
  const env = cargoEnvironment(process.env);
  const production = () => webProof(root, { isolated: false });
  const proof = production();
  const observation = observer && await withObserver(observer, proof);
  const observerDir = observation?.dir;
  if (observation) equal(production(), proof, "观察组改写了正式构建");
  const build = spawnSync("cargo", ["build", "--locked", "-p", "auriga-node", "-p", "auriga-desktop",
    "--bin", "auri", "--bin", "auri-desktop", "--message-format=json-render-diagnostics",
    "--target-dir", target, ...(release ? ["--release"] : []),
    ...(withMock ? ["--test", "mock_codex_app_server"] : [])], {
    cwd: root, env: observation ? cargoEnvironment(env, observerDir) : env,
    stdio: ["ignore", "pipe", "inherit"], encoding: "utf8", windowsHide: true, maxBuffer: 32 * 1024 * 1024,
  });
  assert.equal(build.status, 0, "桌面构建失败");
  equal(production(), proof, "构建期间正式资源或构建记录发生变化");
  if (observation) checkFiles(observerDir, observation.files);
  const artifacts = build.stdout.trim().split(/\r?\n/).map(line => JSON.parse(line));
  const bin = join(target, release ? "release" : "debug");
  function executable(name) {
    const matches = artifacts.filter(a => a.reason === "compiler-artifact" && a.target.name === name && a.executable);
    assert.equal(matches.length, 1);
    const file = matches[0].executable;
    assert.ok(contained(bin, file), "程序不在本次输出目录内");
    if (name !== "mock_codex_app_server") {
      assert.equal(relative(bin, file), name + (process.platform === "win32" ? ".exe" : ""));
    }
    return { path: file, sha256: measure(file).sha256 };
  }
  const desktop = executable("auri-desktop");
  const depInfo = join(bin, "auri-desktop.d");
  const files = observation?.files ?? proof.web;
  // 只有 Windows x64 能同时核对程序内的资源字节，其余目标仅核对 Cargo 的依赖路径。
  const windows = process.platform === "win32" && process.arch === "x64";
  const verify = windows ? requireEmbeddedAssets : requireAssetPaths;
  const embedded = verify(readFileSync(depInfo, "utf8").trimEnd(), desktop.path, root, files, { observerDir });
  return {
    release, ...proof, webSha256: fingerprint(proof.web), depInfo: measure(depInfo),
    imageBytesChecked: windows, ...(windows && { embedded }),
    ...(observation && { testOnly: observer, observedWeb: files, observedWebSha256: fingerprint(files) }),
    desktop, cli: executable("auri"),
    ...(withMock ? { mock: executable("mock_codex_app_server") } : {}),
  };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  console.log(JSON.stringify(await buildDesktop(options())));
}
