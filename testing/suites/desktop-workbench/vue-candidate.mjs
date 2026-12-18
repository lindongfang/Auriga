// 只在隔离输出里编译真实 Vue 候选，不修改默认 Tauri 配置或普通桌面制品。
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdtempSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join, resolve, relative, isAbsolute } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

const root = fileURLToPath(new URL("../../../", import.meta.url));
const app = join(root, "clients/apps/desktop");
const dist = join(app, "dist/vue-candidate");

function digest(file) {
  return createHash("sha256").update(readFileSync(file)).digest("hex");
}

function assets(distDir = dist, solid = false) {
  const dist = distDir;
  const html = readFileSync(join(dist, "index.html"), "utf8");
  assert.match(html, solid ? /id="root"/ : /id="workbench"/);
  assert.match(html, /<script[^>]*type="module"/);
  const files = readdirSync(dist, { recursive: true, withFileTypes: true })
    .filter(entry => entry.isFile()).map(entry => join(entry.parentPath, entry.name)).sort();
  const hash = createHash("sha256");
  for (const file of files) hash.update(relative(dist, file).replaceAll("\\", "/")).update("\0").update(digest(file));
  return hash.digest("hex");
}

// 观察脚本仅进入独立测试目录。交叠、文件、粘贴与回执组在测试副本包装桥调用，其余组直接复制已构建资产。
function withObserver(kind, source) {
  const solid = kind === "blob-solid" || kind === "blob-solid-catalog";
  const handover = kind === "handover";
  const dir = mkdtempSync(join(app, "dist", "qa-" + kind + "-"));
  if (handover || kind === "files" || kind === "receipts" || kind === "paste") {
    const testBuild = fileURLToPath(new URL("vue-handover-build.mjs", import.meta.url));
    const result = spawnSync(process.execPath, [testBuild, app, dir, kind], {
      cwd: app, stdio: ["ignore", "inherit", "inherit"], windowsHide: true,
    });
    assert.equal(result.status, 0);
  } else {
    cpSync(source, dir, { recursive: true, force: false, errorOnExist: true });
    assert.equal(assets(dir, solid), assets(source, solid));
  }
  const page = join(dir, "index.html");
  const html = readFileSync(page, "utf8");
  const entry = '<script type="module"';
  assert.ok(html.includes(entry));
  const flag = kind === "blob-solid-catalog" ? " data-solid-catalog" : "";
  writeFileSync(page, html.replace(entry, '<script type="module" src="/qa-observer.js"' + flag + '></script>\n    ' + entry));
  const script = kind.startsWith("blob-") ? "vue-blob.mjs" : ["files", "paste", "latency", "receipts"].includes(kind) ? `vue-${kind}.mjs` : "vue-refresh.mjs";
  const observer = readFileSync(new URL(script, import.meta.url), "utf8");
  const schedule = handover ? readFileSync(new URL("vue-handover.mjs", import.meta.url), "utf8") : "";
  writeFileSync(join(dir, "qa-observer.js"), observer + "\n" + schedule, { flag: "wx" });
  return dir;
}

export function candidate({ targetDir, release = false, withMock = false, observeRefresh = false, observeHandover = false, observeLatency = false, observePaste = false, observeFiles = false, observeReceipts = false, observeBlob }) {
  const config = JSON.parse(readFileSync(join(app, "src-tauri/tauri.conf.json"), "utf8"));
  assert.equal(config.build.frontendDist, "../dist/web");
  assert.ok(existsSync(join(app, "src/app.tsx")));
  assert.ok(targetDir && isAbsolute(targetDir), "请指定独立的绝对输出目录 --target-dir");
  const target = resolve(targetDir);
  assert.notEqual(target.toLowerCase(), resolve(root, "target").toLowerCase());
  assert.ok(!relative(root, target).startsWith("clients"), "输出目录不能位于 clients 中");
  assert.ok(observeBlob === undefined || ["solid", "solid-catalog", "vue"].includes(observeBlob));
  const solid = observeBlob === "solid" || observeBlob === "solid-catalog";
  const source = solid ? join(app, "dist/web") : dist;
  const webSha256 = assets(source, solid);
  const probes = [observeRefresh && "refresh", observeHandover && "handover", observeLatency && "latency", observePaste && "paste", observeFiles && "files",
    observeReceipts && "receipts", observeBlob && "blob-" + observeBlob].filter(Boolean);
  assert.ok(probes.length <= 1);
  const current = probes.length ? withObserver(probes[0], source) : source;
  const frontendDist = relative(join(app, "src-tauri"), current).replaceAll("\\", "/");
  const embedded = assets(current, solid);
  const build = spawnSync("cargo", ["build", "--locked", "-p", "auriga-node", "-p", "auriga-desktop",
    "--bin", "auri", "--bin", "auri-desktop", "--message-format=json-render-diagnostics",
    "--target-dir", target, ...(release ? ["--release"] : []),
    ...(withMock ? ["--test", "mock_codex_app_server"] : [])], {
    cwd: root, env: { ...process.env, TAURI_CONFIG: JSON.stringify({ build: { frontendDist } }) },
    stdio: ["ignore", "pipe", "inherit"], encoding: "utf8", windowsHide: true, maxBuffer: 32 * 1024 * 1024,
  });
  assert.equal(build.status, 0, "候选构建失败");
  assert.equal(assets(source, solid), webSha256, "构建期间候选资源发生变化，请重新构建");
  assert.equal(assets(current, solid), embedded, "构建期间嵌入资源发生变化");
  const artifacts = build.stdout.trim().split(/\r?\n/).map(line => JSON.parse(line));
  function executable(name) {
    const matches = artifacts.filter(a => a.reason === "compiler-artifact" && a.target.name === name && a.executable);
    assert.equal(matches.length, 1);
    const file = matches[0].executable;
    const rel = relative(join(target, release ? "release" : "debug"), file);
    assert.ok(!isAbsolute(rel) && !rel.startsWith(".."));
    return { path: file, sha256: digest(file) };
  }
  return {
    webSha256, release, ...(probes.length ? { testOnly: probes[0], observedWebSha256: embedded } : {}),
    desktop: executable("auri-desktop"), cli: executable("auri"),
    ...(withMock ? { mock: executable("mock_codex_app_server") } : {}),
  };
}

export function options() {
  const { values } = parseArgs({ options: {
    "target-dir": { type: "string" }, release: { type: "boolean" }, "with-mock": { type: "boolean" },
    "observe-refresh": { type: "boolean" }, "observe-handover": { type: "boolean" }, "observe-latency": { type: "boolean" },
    "observe-receipts": { type: "boolean" }, "observe-paste": { type: "boolean" }, "observe-files": { type: "boolean" }, "observe-blob": { type: "string" },
  } });
  return { targetDir: values["target-dir"], release: values.release, withMock: values["with-mock"],
    observeRefresh: values["observe-refresh"], observeHandover: values["observe-handover"], observeLatency: values["observe-latency"],
    observeReceipts: values["observe-receipts"], observePaste: values["observe-paste"], observeFiles: values["observe-files"], observeBlob: values["observe-blob"] };
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  console.log(JSON.stringify(candidate(options())));
}
