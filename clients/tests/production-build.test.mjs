import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { isAbsolute, join, resolve } from "node:path";
import { test } from "node:test";
import { build } from "vite";
import { CLIENTS_ROOT, declaredDependencies, displayPath } from "./support/source-scan.mjs";

const app = join(CLIENTS_ROOT, "apps/desktop");
const dist = join(app, "dist");
const targets = ["web", "vue-preview"];
const retiredDependency = /(?:^|\/)(?:solid-js|@kobalte|@solid-primitives|vite-plugin-solid|eslint-plugin-solid|babel-preset-solid|solid-refresh|solid-presence|solid-prevent-scroll|seroval|seroval-plugins)(?:\/|$)/;
const vueDependency = /(?:^|\/)node_modules\/(?:vue|@vue|pinia|reka-ui|@vueuse)(?:\/|$)/;
const previewOnly = /(?:^|\/)(?:preview|dev|fixtures|__tests__|mock-transport)(?:\/|\.|$)/;
const previewData = /__AURIGA_PREVIEW__|auriga-preview-node|只读预览 · 项目概览|示例数据/;
const json = path => JSON.parse(readFileSync(path, "utf8"));

function checkModule(target, id) {
  // 仓库上级目录也可能叫 dev 或 tests，检查只从本工作区内的路径开始。
  const path = id.replaceAll("\\", "/").split("?")[0].replace(CLIENTS_ROOT.replaceAll("\\", "/"), "");
  assert.doesNotMatch(path, /\/(?:src-tauri|tests|dist\/(?:web|vue-preview|vue-candidate))\//);
  assert.doesNotMatch(path, retiredDependency);
  assert.doesNotMatch(path, /\/apps\/desktop(?:-workbench)?\/(?:src|candidate)\//);
  if (target === "web") assert.doesNotMatch(path, previewOnly);
  else assert.doesNotMatch(path, /\/@tauri-apps\//);
}

function checkResource(target, name, text) {
  const reject = pattern => {
    const match = pattern.exec(name + "\n" + text);
    assert.ok(!match, target + "/" + name + " 含有 " + match?.[0]);
  };
  assert.doesNotMatch(name, /(?:^|\/)src-tauri\//);
  reject(/__AURIGA_TEST|(?:^|\/)fixtures\/|vue-preview|vue-candidate/);
  reject(/solid-js|@kobalte|mock-transport|src-tauri\/|\.kobalte-|\.aw-top-banner|\.ext-preview-container/);
  if (target === "vue-preview") reject(/__TAURI|@tauri-apps\//);
  else reject(previewData);
}

function fingerprint(path) {
  return {
    sha256: createHash("sha256").update(readFileSync(path)).digest("hex"),
    modified: statSync(path, { bigint: true }).mtimeNs,
  };
}

function snapshot(target) {
  const root = join(dist, target);
  const result = new Map();
  if (!existsSync(root)) return result;
  for (const file of readdirSync(root, { recursive: true, withFileTypes: true })) {
    if (file.isDirectory()) continue;
    assert.ok(file.isFile(), file.name);
    const path = join(file.parentPath, file.name);
    result.set(displayPath(path, root), fingerprint(path));
  }
  return result;
}

function checkOutput(target, output, modules) {
  const root = join(dist, target);
  const files = snapshot(target);
  const preview = target === "vue-preview";
  const has = suffix => [...modules].some(id => id.endsWith(suffix));
  for (const id of modules) checkModule(target, id);
  for (const suffix of ["/vue/index.html", "/vue/main.ts", "/vue/App.vue", "/vue/ui/theme.css"])
    assert.ok(has(suffix), suffix);
  assert.ok([...modules].some(id => vueDependency.test(id)));
  assert.equal(has("/preview/bridge.ts"), preview);
  for (const name of ["core", "event", "window"]) assert.equal(has("/@tauri-apps/api/" + name + ".js"), !preview, name);

  const html = readFileSync(join(root, "index.html"), "utf8");
  assert.deepEqual([...files.keys()].filter(name => name.endsWith(".html")), ["index.html"]);
  assert.ok(html.includes('id="workbench"'));
  const entries = output.filter(file => file.type === "chunk" && file.isEntry);
  assert.equal(entries.length, 1);
  assert.ok(html.includes('src="/' + entries[0].fileName + '"'));
  assert.ok(output.some(file => file.fileName.endsWith(".css") && html.includes('href="/' + file.fileName + '"')));
  for (const file of output) {
    assert.ok(files.has(file.fileName), file.fileName);
    if (file.type !== "chunk") continue;
    for (const id of Object.keys(file.modules)) checkModule(target, id);
    for (const name of [...file.imports, ...file.dynamicImports]) assert.ok(files.has(name), name);
  }
  const markers = ["__AURIGA_PREVIEW__", "auriga-preview-node"];
  const found = new Set();
  for (const name of files.keys()) {
    const text = readFileSync(join(root, name), "utf8");
    checkResource(target, name, text);
    for (const marker of markers) if (text.includes(marker)) found.add(marker);
  }
  assert.deepEqual(found, new Set(preview ? markers : []));
  assert.deepEqual(output.map(file => file.fileName).sort(), [...files.keys()].sort());
  if (!preview) {
    const paths = [...modules].filter(id => isAbsolute(id)).map(id => displayPath(id)).sort();
    const assets = [...files.keys()].sort().map(name => ({
      name,
      bytes: statSync(join(root, name)).size,
      sha256: files.get(name).sha256,
    }));
    assert.deepEqual(json(join(dist, "web-build.json")), {
      format: 1, workbench: "vue", entry: entries[0].fileName, modules: paths, assets,
    });
  }
  return files.size;
}

async function buildTarget(target) {
  const modules = new Set();
  const { output } = await build({
    configFile: join(app, "vite.config.ts"),
    mode: target === "vue-preview" ? "preview" : "production",
    logLevel: "error",
    plugins: [{
      name: "verify-workbench",
      configResolved(config) {
        assert.equal(resolve(config.root), join(app, "vue"));
        // 写入前检查解析后的实际路径，避免错误的 emptyOutDir 清空兄弟产物。
        assert.equal(resolve(config.root, config.build.outDir), join(dist, target));
        assert.ok(!config.publicDir);
        assert.equal(config.plugins.filter(p => p.name === "vite:vue").length, 1);
        assert.ok(!config.plugins.some(p => p.name === "solid"));
      },
      moduleParsed(info) { modules.add(info.id.replaceAll("\\", "/").split("?")[0]); },
    }],
  });
  return checkOutput(target, output, modules);
}

test("IVS-002 / VPRD-001 正反序真实构建，逐次核对另一入口的清单与摘要", async t => {
  const native = join(app, "src-tauri");
  const tauri = json(join(native, "tauri.conf.json"));
  assert.equal(resolve(native, tauri.build.frontendDist), join(dist, "web"));
  const manifest = join(dist, "web-build.json");
  for (const target of [...targets, ...targets.toReversed()]) {
    const other = targets.find(name => name !== target);
    const before = snapshot(other);
    const previous = existsSync(manifest) ? fingerprint(manifest) : null;
    const size = await buildTarget(target);
    assert.deepEqual(snapshot(other), before, target + " 改写了 " + other);
    if (target === "vue-preview") assert.deepEqual(fingerprint(manifest), previous);
    t.diagnostic(target + " 构建 " + size + " 个文件，另一份清单、SHA-256 和修改时间不变");
  }
});

test("VPRD-001 旧入口、旧命令与旧框架不在工作区、锁及实际安装中", () => {
  for (const path of ["src", "index.html", "vue/dev", "candidate", "vue.html", "vite.vue.config.ts",
    "vite.candidate.config.ts", "tsconfig.vue.json", "tsconfig.app.json", "dist/vue-candidate", "dist/main.js"])
    assert.ok(!existsSync(join(app, path)), path);
  for (const path of ["playwright.vue.config.ts", "tests/tsconfig.vue.json"])
    assert.ok(!existsSync(join(CLIENTS_ROOT, path)), path);
  for (const root of [CLIENTS_ROOT, app, join(CLIENTS_ROOT, "packages/contract-client")]) {
    const pkg = json(join(root, "package.json"));
    assert.deepEqual(declaredDependencies(pkg).filter(name => retiredDependency.test(name)), []);
    assert.doesNotMatch(JSON.stringify(pkg.scripts ?? {}), /vite\.vue|playwright\.vue|vue-candidate|solid|build:vue|test:e2e:vue/);
  }
  const { packages } = json(join(CLIENTS_ROOT, "package-lock.json"));
  assert.deepEqual(Object.keys(packages).filter(name => retiredDependency.test(name)), []);
  function checkInstall(root) {
    if (!existsSync(root)) return;
    for (const file of readdirSync(root, { withFileTypes: true })) {
      if (file.name.startsWith(".")) continue;
      assert.doesNotMatch(file.name, retiredDependency);
      if (file.isDirectory()) {
        const path = join(root, file.name);
        checkInstall(file.name.startsWith("@") ? path : join(path, "node_modules"));
      }
    }
  }
  for (const path of ["", "apps/desktop", "packages/contract-client"]) checkInstall(join(CLIENTS_ROOT, path, "node_modules"));
  for (const name of ["vue", "pinia", "reka-ui", "@vitejs/plugin-vue", "@tauri-apps/api"]) {
    assert.equal(json(join(CLIENTS_ROOT, "node_modules", name, "package.json")).version,
      packages["node_modules/" + name].version, name);
  }
});

test("IVS-003 通过真实别名、转导出与懒分块验证生产版拒绝预览模块及静态标记", async () => {
  const entry = "virtual:entry";
  const reexport = "virtual:reexport";
  const bridge = "virtual:apps/desktop/preview/bridge.ts";
  const sources = new Map([
    [entry, "globalThis.load = () => import('@probe');"],
    [reexport, "export { count } from '@bridge';"],
    [bridge, "export const count = '__AURIGA_PREVIEW__';"],
  ]);
  const { output } = await build({
    configFile: false, logLevel: "error",
    resolve: { alias: { "@probe": reexport, "@bridge": bridge } },
    plugins: [{
      name: "synthetic-boundary-test",
      resolveId(id) { if (sources.has(id)) return id; },
      load(id) { return sources.get(id); },
    }],
    build: { write: false, rollupOptions: { input: entry } },
  });
  const lazy = output.find(file => file.type === "chunk" && file.isDynamicEntry);
  assert.ok(lazy && Object.hasOwn(lazy.modules, bridge));
  assert.throws(() => checkModule("web", bridge), /preview/);
  assert.throws(() => checkResource("web", lazy.fileName, lazy.code), /__AURIGA_PREVIEW__/);
  for (const id of ["/apps/desktop/src/app.tsx", "/apps/desktop/vue/dev/a.vue", "/node_modules/solid-js/dist/index.js",
    "/apps/desktop/src-tauri/gen/index.ts", "/apps/desktop/fixtures/data.ts"]) {
    assert.throws(() => checkModule("web", id), { code: "ERR_ASSERTION" });
  }
  assert.throws(() => checkModule("vue-preview", "/node_modules/@tauri-apps/api/core.js"), /tauri-apps/);
  for (const [file, marker] of [["a.js", "mock-transport"], ["index.html", "示例数据"], ["data.json", "__AURIGA_TEST"],
    ["a.css", ".kobalte-item"], ["icon.svg", "auriga-preview-node"]]) {
    assert.throws(() => checkResource("web", file, marker), /含有/);
  }
});
