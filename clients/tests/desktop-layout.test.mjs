import assert from "node:assert/strict";
import { once } from "node:events";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import test from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import { ESLint } from "eslint";
import ts from "typescript";
import { createServer } from "vite";
import { CLIENTS_ROOT, listSourceFiles } from "./support/source-scan.mjs";

const app = join(CLIENTS_ROOT, "apps/desktop");

test("Desktop keeps native and generated files outside the frontend toolchain", async () => {
  const lint = new ESLint({ cwd: CLIENTS_ROOT });
  for (const file of ["src/main.ts", "src/app.tsx", "vue/main.ts", "vue/App.vue", "preview/bridge.ts"])
    assert.equal(await lint.isPathIgnored(join(app, file)), false, file);
  const native = ["src-tauri/src/probe.ts", "src-tauri/gen/probe.ts", "src-tauri/gen/Probe.vue"].map(p => join(app, p));
  for (const path of native) assert.equal(await lint.isPathIgnored(path), true);
  const sources = listSourceFiles(app);
  assert.ok(!sources.some(file => file.startsWith(join(app, "src-tauri"))));
  for (const file of ["tsconfig.json", "tsconfig.app.json", "tsconfig.vue.json"]) {
    const path = join(app, file);
    const parsed = ts.getParsedCommandLineOfConfigFile(path, {}, {
      ...ts.sys,
      onUnRecoverableConfigFileDiagnostic: d => assert.fail(String(d.messageText)),
    }, undefined, undefined, [{ extension: ".vue", isMixedContent: true, scriptKind: ts.ScriptKind.Deferred }]);
    assert.deepEqual(parsed.errors, []);
    const vue = file === "tsconfig.vue.json";
    for (const option of ["strict", "noUncheckedIndexedAccess", "exactOptionalPropertyTypes", "verbatimModuleSyntax"])
      assert.equal(parsed.options[option], true, file + " " + option);
    const included = parsed.fileNames.map(file => resolve(file));
    assert.ok(included.includes(join(app, vue ? "vue/main.ts" : "src/main.ts")));
    assert.ok(!included.some(file => file.startsWith(join(app, vue ? "src/" : "vue/"))));
    if (vue) {
      assert.ok(included.includes(join(app, "preview/bridge.ts")));
      assert.equal(parsed.raw.vueCompilerOptions.strictTemplates, true);
      const components = sources.filter(path => path.endsWith(".vue"));
      assert.ok(components.includes(join(app, "vue/App.vue")));
      assert.deepEqual(components.filter(path => !included.includes(path)), []);
    }
    assert.ok(!parsed.fileNames.some(p => resolve(p).startsWith(join(app, "src-tauri"))));
    assert.ok(parsed.raw.exclude.includes("src-tauri"));
  }
});

test("IVS-005 only the main window and its registered desktop commands are authorized", async () => {
  const native = join(app, "src-tauri");
  const read = file => readFile(join(native, file), "utf8");
  const { app: settings } = JSON.parse(await read("tauri.conf.json"));
  const main = JSON.parse(await read("capabilities/main.json"));
  assert.equal(settings.withGlobalTauri, false);
  assert.deepEqual(settings.security.capabilities, ["main"]);
  assert.equal(main.identifier, "main");
  assert.deepEqual(main.windows, ["main"]);
  assert.equal(main.remote, undefined);
  const commands = [...(await read("build.rs")).matchAll(/"(desktop_[a-z_]+)"/g)]
    .map(([, command]) => "allow-" + command.replaceAll("_", "-"));
  assert.equal(commands.length, 17);
  const permissions = [
    "core:event:allow-listen", "core:event:allow-unlisten",
    "core:window:allow-start-dragging", "core:window:allow-internal-toggle-maximize",
    "core:window:allow-is-maximized", "core:window:allow-minimize",
    "core:window:allow-toggle-maximize", "core:window:allow-close",
    ...commands,
  ];
  assert.deepEqual(main.permissions.toSorted(), permissions.toSorted());
  const policy = settings.security.csp.split(";").map(part => part.trim());
  assert.deepEqual(policy.toSorted(), [
    "default-src 'self'", "script-src 'self'", "style-src 'self'",
    "connect-src 'self' ipc: http://ipc.localhost http://auriga-blob.localhost auriga-blob:",
    "img-src 'self' http://auriga-blob.localhost auriga-blob:",
    "base-uri 'self'", "form-action 'none'", "frame-ancestors 'none'", "object-src 'none'",
  ].toSorted());
});

for (const config of ["vite.config.ts", "vite.vue.config.ts"]) {
  test(config + " observes frontend updates without watching native rebuilds", t => checkWatcher(t, config));
}

async function checkWatcher(t, config) {
  const root = await mkdtemp(join(tmpdir(), "auriga-vite-"));
  let server;
  t.after(async () => {
    await server?.close();
    await rm(root, { recursive: true, force: true });
  });
  const native = join(root, "src-tauri");
  await mkdir(join(native, "gen"), { recursive: true });
  const rust = join(native, "build.rs");
  const generated = join(native, "gen", "test.json");
  const ignored = join(native, "gen", "Generated.vue");
  const web = join(root, "probe.ts");
  for (const file of [rust, generated, ignored, web]) await writeFile(file, "");
  assert.deepEqual(listSourceFiles(root), [web]);
  server = await createServer({
    configFile: join(app, config),
    root,
    logLevel: "error",
    optimizeDeps: { noDiscovery: true },
    server: { middlewareMode: true, hmr: false },
  });
  const events = [];
  server.watcher.on("all", (event, path) => events.push([event, resolve(path)]));
  if (!Object.entries(server.watcher.getWatched()).some(([p, files]) => resolve(p) === root && files.includes("probe.ts"))) {
    await once(server.watcher, "ready", { signal: globalThis.AbortSignal.timeout(10000) });
  }
  const changed = once(server.watcher, "change", { signal: globalThis.AbortSignal.timeout(10000) });
  await writeFile(rust, "fn main() {}");
  await writeFile(generated, "{}");
  await writeFile(ignored, "<template><p>native</p></template>");
  await writeFile(web, "export const value = 1;");
  const [file] = await changed;
  assert.equal(resolve(file), web);
  await delay(300);
  assert.ok(!events.some(([, p]) => p.startsWith(native)));
}
