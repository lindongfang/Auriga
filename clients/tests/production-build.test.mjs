import assert from "node:assert/strict";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { resolve, join } from "node:path";
import { test } from "node:test";
import { build } from "vite";

const root = resolve("apps/desktop-workbench");
const out = join(root, "dist/web");
const forbidden = /desktop-workbench\/(?:src|candidate|vue\/dev)\/|node_modules\/(?:solid-js|@kobalte|vite-plugin-solid|eslint-plugin-solid)(?:\/|$)|mock-transport|\/fixtures\//;
const markers = /solid-js|@kobalte|vue-preview|vue-candidate|mock-transport|示例数据|__AURIGA_TEST/;

test("VPRD-001 生产构建只有 Vue 入口，所有分块均排除旧框架与模拟桥", async () => {
  for (const path of ["src", "vue/dev", "candidate", "vue.html", "vite.vue.config.ts", "vite.candidate.config.ts"])
    assert.equal(existsSync(join(root, path)), false, path);
  const lock = JSON.parse(readFileSync("package-lock.json", "utf8"));
  for (const name of Object.keys(lock.packages)) assert.doesNotMatch(name, forbidden);
  const tauri = JSON.parse(readFileSync("../crates/desktop/tauri.conf.json", "utf8"));
  assert.equal(resolve("../crates/desktop", tauri.build.frontendDist), out);
  const modules = new Set();
  await build({
    root, configFile: join(root, "vite.config.ts"), logLevel: "error",
    plugins: [{
      name: "verify-workbench",
      configResolved(config) {
        assert.equal(resolve(root, config.build.outDir), out);
        assert.ok(config.plugins.some(plugin => plugin.name === "vite:vue"));
      },
      moduleParsed(info) { modules.add(info.id.replaceAll("\\", "/")); },
    }],
  });
  for (const id of modules) assert.doesNotMatch(id, forbidden);
  assert.ok([...modules].some(id => id.includes("@tauri-apps")));
  assert.ok([...modules].some(id => id.endsWith("/vue/App.vue")));
  const files = readdirSync(out, { recursive: true, withFileTypes: true }).filter(f => f.isFile());
  assert.deepEqual(files.filter(f => f.name.endsWith(".html")).map(f => f.name), ["index.html"]);
  for (const file of files) {
    const path = join(file.parentPath, file.name);
    assert.doesNotMatch(readFileSync(path, "utf8"), markers, file.name);
  }
});

test("VPRD-001 拒绝旧组件、懒加载分块和测试标记", () => {
  for (const path of ["desktop-workbench/src/a.tsx", "desktop-workbench/vue/dev/a.vue", "node_modules/solid-js/dist/index.js"])
    assert.match(path, forbidden);
  for (const marker of ["mock-transport", "示例数据", "__AURIGA_TEST"]) assert.match(marker, markers);
});
