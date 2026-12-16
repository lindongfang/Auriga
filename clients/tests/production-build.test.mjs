import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { join, resolve } from "node:path";
import { test } from "node:test";
import { build } from "vite";
import { CLIENTS_ROOT, declaredDependencies, displayPath } from "./support/source-scan.mjs";

const app = join(CLIENTS_ROOT, "apps/desktop");
const dist = join(app, "dist");
const targets = ["web", "vue-preview", "vue-candidate"];
const solidDependency = /(?:^|\/)(?:solid-js|@kobalte|@solid-primitives|vite-plugin-solid|eslint-plugin-solid|babel-preset-solid|solid-refresh|solid-presence|solid-prevent-scroll)(?:\/|$)/;
const vueDependency = /(?:^|\/)node_modules\/(?:vue|@vue|pinia|reka-ui|@vueuse)(?:\/|$)/;
const previewOnly = /(?:^|\/)(?:preview|dev|fixtures|__tests__|mock-transport)(?:\/|\.|$)/;
const previewData = /__AURIGA_PREVIEW__|auriga-preview-node|只读预览 · 项目概览|示例数据/;
const json = path => JSON.parse(readFileSync(path, "utf8"));

function checkModule(target, id) {
  // 仓库上级目录也可能叫 dev 或 tests，检查只从本工作区内的路径开始。
  const path = id.replaceAll("\\", "/").split("?")[0].replace(CLIENTS_ROOT.replaceAll("\\", "/"), "");
  assert.doesNotMatch(path, /\/(?:src-tauri|tests|dist\/(?:web|vue-preview|vue-candidate))\//);
  if (target === "web") {
    assert.doesNotMatch(path, vueDependency);
    assert.doesNotMatch(path, /\/apps\/desktop\/(?:vue|preview|code|markdown)\//);
    return;
  }
  assert.doesNotMatch(path, solidDependency);
  assert.doesNotMatch(path, /\/apps\/desktop(?:-workbench)?\/(?:src|candidate)\//);
  if (target === "vue-candidate") assert.doesNotMatch(path, previewOnly);
  else assert.doesNotMatch(path, /\/@tauri-apps\//);
}

function checkResource(target, name, text) {
  const reject = pattern => {
    const match = pattern.exec(name + "\n" + text);
    assert.ok(!match, target + "/" + name + " 含有 " + match?.[0]);
  };
  // 旧预览的合成会话正文提到 Rust 文件路径。原生目录需按真实模块与资源路径判定。
  assert.doesNotMatch(name, /(?:^|\/)src-tauri\//);
  reject(/__AURIGA_TEST|(?:^|\/)fixtures\/|vue-preview|vue-candidate/);
  if (target === "web") {
    reject(/__VUE_|reka-ui|\.ctx-ring\b|\.host-error\b/);
    reject(/StartupModeDialog|startupMode|remote_only|pending_mode_choice|\.wb-startup-dialog|\.wb-mode-/);
  } else {
    reject(/solid-js|@kobalte|mock-transport|src-tauri\/|\.kobalte-|\.aw-top-banner|\.ext-preview-container/);
  }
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
  const solid = target === "web";
  const preview = target === "vue-preview";
  const has = suffix => [...modules].some(id => id.endsWith(suffix));
  for (const id of modules) checkModule(target, id);
  assert.ok(has(solid ? "/src/app.tsx" : "/vue/main.ts"));
  assert.ok(has(solid ? "/src/workbench/DesktopWorkbenchApp.tsx" : "/vue/App.vue"));
  assert.ok(has(solid ? "/src/styles/tokens.css" : "/vue/ui/theme.css"));
  assert.ok([...modules].some(id => (solid ? solidDependency : vueDependency).test(id)));
  assert.equal(has("/preview/bridge.ts"), preview);
  for (const name of ["core", "event", "window"]) assert.equal(has("/@tauri-apps/api/" + name + ".js"), !preview, name);

  const html = readFileSync(join(root, "index.html"), "utf8");
  assert.deepEqual([...files.keys()].filter(name => name.endsWith(".html")), ["index.html"]);
  assert.ok(html.includes(solid ? 'id="root"' : 'id="workbench"'));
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
  return files.size;
}

async function buildTarget(target) {
  const solid = target === "web";
  const modules = new Set();
  const { output } = await build({
    ...(solid ? { root: app } : {}),
    configFile: join(app, solid ? "vite.config.ts" : "vite.vue.config.ts"),
    mode: target === "vue-preview" ? "preview" : "production",
    logLevel: "error",
    plugins: [{
      name: "verify-workbench",
      configResolved(config) {
        assert.equal(resolve(config.root), solid ? app : join(app, "vue"));
        // 写入前检查解析后的实际路径，避免错误的 emptyOutDir 清空兄弟产物。
        assert.equal(resolve(config.root, config.build.outDir), join(dist, target));
        for (const [plugin, expected] of [["solid", solid], ["vite:vue", !solid]]) {
          assert.equal(config.plugins.filter(p => p.name === plugin).length, Number(expected), plugin);
        }
      },
      moduleParsed(info) { modules.add(info.id.replaceAll("\\", "/").split("?")[0]); },
    }],
  });
  return checkOutput(target, output, modules);
}

test("IVS-002 / VPRD-001 正反序真实构建，逐次核对另外两个入口的完整清单与摘要", async t => {
  const native = join(app, "src-tauri");
  const tauri = json(join(native, "tauri.conf.json"));
  assert.equal(resolve(native, tauri.build.frontendDist), join(dist, "web"));
  const main = join(dist, "main.js");
  const compiled = existsSync(main) ? fingerprint(main) : null;
  for (const target of [...targets, ...targets.toReversed()]) {
    const before = new Map(targets.filter(other => other !== target).map(other => [other, snapshot(other)]));
    const size = await buildTarget(target);
    for (const [other, files] of before) assert.deepEqual(snapshot(other), files, target + " 改写了 " + other);
    assert.deepEqual(existsSync(main) ? fingerprint(main) : null, compiled, target + " 改写了 tsc 的 main.js");
    t.diagnostic(target + " 构建 " + size + " 个文件，另两份清单、SHA-256 和修改时间不变");
  }
});

// 过渡期保留指定的旧路径和依赖。切换后将路径、直接依赖及锁内依赖的预期一并收敛为空。
test("VPRD-001 区分过渡期仍在使用的文件、旧框架依赖与切换清退条件", () => {
  const paths = ["src", "vue/dev", "preview", "candidate", "vue.html", "vite.vue.config.ts", "vite.candidate.config.ts"];
  assert.deepEqual(paths.filter(path => existsSync(join(app, path))), ["src", "preview", "vite.vue.config.ts"]);
  const dependencies = [CLIENTS_ROOT, app].flatMap(root => declaredDependencies(json(join(root, "package.json"))));
  const legacy = ["@kobalte/core", "eslint-plugin-solid", "solid-js", "vite-plugin-solid"];
  assert.deepEqual(dependencies.filter(name => solidDependency.test(name)).sort(), legacy);
  const lock = json(join(CLIENTS_ROOT, "package-lock.json"));
  const legacyGroups = new Set();
  for (const [path, entry] of Object.entries(lock.packages)) {
    const name = path.split("node_modules/").at(-1);
    if (!solidDependency.test(name)) continue;
    legacyGroups.add(name.split("/")[0]);
    assert.equal(json(join(CLIENTS_ROOT, path, "package.json")).version, entry.version, path);
  }
  assert.deepEqual(legacyGroups, new Set([
    "@kobalte", "@solid-primitives", "babel-preset-solid", "eslint-plugin-solid", "solid-js",
    "solid-presence", "solid-prevent-scroll", "solid-refresh", "vite-plugin-solid",
  ]));
  for (const name of [...legacy, "vue", "pinia", "reka-ui", "@vitejs/plugin-vue"]) {
    assert.equal(json(join(CLIENTS_ROOT, "node_modules", name, "package.json")).version,
      lock.packages["node_modules/" + name].version, name);
  }
});

test("IVS-003 通过真实别名、转导出与懒分块验证候选拒绝预览模块及静态标记", async () => {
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
  assert.throws(() => checkModule("vue-candidate", bridge), /preview/);
  assert.throws(() => checkResource("vue-candidate", lazy.fileName, lazy.code), /__AURIGA_PREVIEW__/);
  for (const id of ["/apps/desktop/src/app.tsx", "/apps/desktop/vue/dev/a.vue", "/node_modules/solid-js/dist/index.js",
    "/apps/desktop/src-tauri/gen/index.ts", "/apps/desktop/fixtures/data.ts"]) {
    assert.throws(() => checkModule("vue-candidate", id), { code: "ERR_ASSERTION" });
  }
  assert.throws(() => checkModule("web", "/apps/desktop/vue/App.vue"), /App\.vue/);
  assert.throws(() => checkModule("vue-preview", "/node_modules/@tauri-apps/api/core.js"), /tauri-apps/);
  for (const [file, marker] of [["a.js", "mock-transport"], ["index.html", "示例数据"], ["data.json", "__AURIGA_TEST"],
    ["a.css", ".kobalte-item"], ["icon.svg", "auriga-preview-node"]]) {
    assert.throws(() => checkResource("vue-candidate", file, marker), /含有/);
  }
});
