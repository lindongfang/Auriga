import assert from "node:assert/strict";
import { once } from "node:events";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import test from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import { ESLint } from "eslint";
import ts from "typescript";
import { createServer } from "vite";
import { CLIENTS_ROOT } from "./support/source-scan.mjs";

const app = join(CLIENTS_ROOT, "apps/desktop");

test("Desktop keeps native and generated files outside the frontend toolchain", async () => {
  const lint = new ESLint({ cwd: CLIENTS_ROOT });
  const frontend = join(app, "src/main.ts");
  assert.equal(await lint.isPathIgnored(frontend), false);
  const native = ["src-tauri/src/probe.ts", "src-tauri/gen/probe.ts"].map(p => join(app, p));
  for (const path of native) assert.equal(await lint.isPathIgnored(path), true);
  for (const file of ["tsconfig.json", "tsconfig.app.json"]) {
    const path = join(app, file);
    const parsed = ts.getParsedCommandLineOfConfigFile(path, {}, {
      ...ts.sys,
      onUnRecoverableConfigFileDiagnostic: d => assert.fail(String(d.messageText)),
    });
    assert.deepEqual(parsed.errors, []);
    assert.ok(parsed.fileNames.some(p => resolve(p) === frontend));
    assert.ok(!parsed.fileNames.some(p => resolve(p).startsWith(join(app, "src-tauri"))));
    assert.ok(parsed.raw.exclude.includes("src-tauri"));
  }
});

test("Vite observes frontend updates without watching native rebuilds", async t => {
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
  const web = join(root, "probe.ts");
  for (const file of [rust, generated, web]) await writeFile(file, "");
  server = await createServer({
    configFile: join(app, "vite.config.ts"),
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
  await writeFile(web, "export const value = 1;");
  const [file] = await changed;
  assert.equal(resolve(file), web);
  await delay(300);
  assert.ok(!events.some(([, p]) => p.startsWith(native)));
});
