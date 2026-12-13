import assert from "node:assert/strict";
import { Buffer } from "node:buffer";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { resolve, join } from "node:path";
import { test } from "node:test";
import { build } from "vite";

const root = resolve("apps/desktop-workbench");
const dist = join(root, "dist");
const configs = { web: "vite.config.ts", "vue-preview": "vite.vue.config.ts", "vue-candidate": "vite.candidate.config.ts" };

function snapshot(directory) {
  const files = new Map();
  for (const name of readdirSync(directory, { recursive: true })) {
    const path = join(directory, name);
    if (statSync(path).isFile()) files.set(name.replaceAll("\\", "/"), readFileSync(path));
  }
  return files;
}

function unchanged(before, after) {
  for (const name of new Set([...before.keys(), ...after.keys()])) {
    assert.ok(before.has(name) && after.has(name) && before.get(name).equals(after.get(name)), name);
  }
}

function checkOutput(entry, files, modules) {
  const preview = entry === "vue-preview";
  const candidate = entry === "vue-candidate";
  const forbidden = candidate ? /desktop-workbench\/(?:src|vue\/dev)\/|node_modules\/(?:solid-js|@kobalte)\/|mock-transport|\/fixtures\//
    : preview ? /desktop-workbench\/src\/|node_modules\/(?:solid-js|@kobalte|@tauri-apps)\//
    : /desktop-workbench\/vue\/|node_modules\/(?:vue|@vue|@lucide)\//;
  for (const id of modules) assert.doesNotMatch(id.replaceAll("\\", "/"), forbidden, id);
  assert.ok(files.has(preview ? "vue.html" : "index.html"));
  if (candidate) {
    assert.ok([...modules].some(id => id.includes("@tauri-apps")));
    assert.ok([...modules].some(id => id.includes("vue/App.vue")));
  }
  const markers = candidate ? /solid-js|@kobalte|vue-preview|mock-transport|示例数据|__AURIGA_TEST/
    : preview ? /__TAURI_INTERNALS__|solid-js|@kobalte|\/src\/app\.tsx/
    : /__VUE_OPTIONS_API__|__v_isRef|\/vue\/dev\/|vue-preview/;
  for (const [name, bytes] of files) {
    assert.doesNotMatch(name, markers, name);
    if (/\.(html|css|js|mjs|svg)$/.test(name)) assert.doesNotMatch(bytes.toString(), markers, name);
  }
}

async function compile(entry) {
  const modules = new Set();
  const result = await build({
    root: entry === "vue-candidate" ? join(root, "candidate") : root,
    configFile: join(root, configs[entry]), logLevel: "error",
    plugins: [{
      name: "verify-entry",
      configResolved(config) {
        assert.equal(resolve(root, config.build.outDir), join(dist, entry));
        const names = config.plugins.map((plugin) => plugin.name);
        assert.equal(names.includes("vite:vue"), entry !== "web");
        assert.equal(names.includes("solid"), entry === "web");
      },
      moduleParsed(info) { modules.add(info.id); },
    }],
  });
  const files = snapshot(join(dist, entry));
  for (const output of result.output) {
    assert.ok(files.has(output.fileName), output.fileName);
    if (output.type === "chunk") for (const id of output.moduleIds) modules.add(id);
  }
  assert.ok(modules.size > 0);
  checkOutput(entry, files, modules);
  return files;
}

test("detect added, deleted, changed and lazy cross-entry files", () => {
  const a = new Map([["file", Buffer.from("a")]]);
  assert.throws(() => unchanged(a, new Map()), /file/);
  assert.throws(() => unchanged(new Map(), a), /file/);
  assert.throws(() => unchanged(a, new Map([["file", Buffer.from("b")]])), /file/);
  assert.throws(() => checkOutput("web", new Map([["index.html", Buffer.from("")],
    ["lazy.js", Buffer.from("__v_isRef")]]), []), /lazy.js/);
  assert.throws(() => checkOutput("vue-preview", new Map(), ["desktop-workbench/src/lazy.ts"]), /lazy.ts/);
  assert.throws(() => checkOutput("vue-candidate", new Map(), ["desktop-workbench/vue/dev/lazy.ts"]), /lazy.ts/);
});

test("both build orders keep sibling outputs and TypeScript intact", async () => {
  const host = resolve("../crates/desktop");
  const config = JSON.parse(readFileSync(join(host, "tauri.conf.json"), "utf8"));
  assert.equal(resolve(host, config.build.frontendDist), join(dist, "web"));
  const main = join(dist, "main.js");
  const baseline = readFileSync(main);
  const outputs = new Map();
  for (const entry of [...Object.keys(configs), ...Object.keys(configs).reverse()]) {
    outputs.set(entry, await compile(entry));
    for (const [other, before] of outputs) {
      if (entry !== other) unchanged(before, snapshot(join(dist, other)));
    }
    assert.ok(baseline.equals(readFileSync(main)));
  }
});
