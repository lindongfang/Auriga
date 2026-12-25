import assert from "node:assert/strict";
import process from "node:process";
import { readFileSync, mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import { test } from "node:test";
import { ESLint } from "eslint";
import { CLIENTS_ROOT, displayPath, listSourceFiles } from "./support/source-scan.mjs";
import { inspectSources } from "./support/vue-boundaries.mjs";

const root = join(CLIENTS_ROOT, "apps/desktop");
test("scan Vue and shared sources", () => {
  const files = new Map();
  for (const dir of ["vue", "markdown", "code", "preview"]) {
    for (const file of listSourceFiles(join(root, dir))) {
      if (!file.endsWith(".html")) files.set(displayPath(file, root), readFileSync(file, "utf8"));
    }
  }
  for (const file of ["vue/App.vue", "vue/main.ts", "vue/ui/theme.css", "markdown/parser.ts",
    "code/density.ts", "code/diff-engine.ts", "preview/bridge.ts"]) assert.ok(files.has(file), file);
  assert.deepEqual(inspectSources(files), []);
});

test("shared density engine only calls the contract grouping helper", () => {
  for (const code of ["import 'vue'", "import { TimelineIndex } from '@auriga/contract-client'", "import '../src/bad'"]) {
    assert.deepEqual(inspectSources(new Map([["code/density.ts", code]])), ["code/density.ts:1 density dependency"]);
  }
});

test("shared diff engine permits contract types only", () => {
  for (const code of ["import 'vue'", "import { TimelineIndex } from '@auriga/contract-client'", "import '../src/bad'"]) {
    assert.deepEqual(inspectSources(new Map([["code/diff-engine.ts", code]])), ["code/diff-engine.ts:1 diff dependency"]);
  }
});

test("SFC blocks, scripts and styles report the offending line", () => {
  const file = "vue/features/a/View.vue";
  const valid = '<template><p>{{ value }}</p></template>\n<script lang="ts">export default {}</script>\n' +
    '<script setup lang="ts">watch(local, update)</script>\n<style>p{color:var(--text)}</style>\n<style scoped>p{margin:0}</style>';
  const check = (source) => inspectSources(new Map([[file, source]]));
  assert.deepEqual(check(valid), []);
  assert.ok(check('<template>\n<p :key="row.kind === "item"" />\n</template>').includes(file + ":2 parse"));
  assert.ok(check(valid.replace("<p>", '<p :inner-h-t-m-l.camel="value">')).includes(file + ":1 innerHTML compiled binding"));
  assert.deepEqual(inspectSources(new Map([["vue/ui/x.css", "/* color:#abc */"]])), []);
  for (const [before, after, reason] of [
    ["<p>", '<p v-html="value">', "1 v-html"], ["<p>", '<p :innerHTML="value">', "1 innerHTML"],
    ["<p>", "<p><svg><path /></svg>", "1 icon"],
    ["export default {}", "x.innerHTML=y", "2 innerHTML"], ["watch(local, update)", "x.outerHTML=y", "3 outerHTML"],
    ["update)", "update, {deep:true})", "3 deep watch"], ["update)", "()=>dispatch())", "3 watch command"],
    ["var(--text)", "#abc", "4 style"], ["margin:0", "z-index:3", "5 style"], ["p{margin", ":deep(p){margin", "5 style"],
  ]) assert.ok(check(valid.replace(before, after)).includes(file + ":" + reason), reason);
  for (const [file, source, reason] of [
    ["vue/ui/a.css", "p{color:#abc}", "style"], ["vue/models/a.ts", "watch(x,()=>invoke())", "watch command"],
    ["vue/ui/a.css", "p{color:red}", "style"],
    ["vue/ui/a.css", "p{backdrop-filter:blur(4px)}", "blur"],
    ["vue/models/a.ts", "import {watch as observe} from 'vue'; observe(x,f,{deep:true})", "deep watch"],
    ["vue/models/a.ts", "el.innerHTML=x", "innerHTML"], ["vue/models/a.ts", "watch(x,f,{deep:true})", "deep watch"],
  ]) assert.deepEqual(inspectSources(new Map([[file, source]])), [file + ":1 " + reason]);
});

test("template expressions use the same import boundaries and original lines", () => {
  const file = "vue/features/a/ProbeSample.vue";
  const check = (attr) => inspectSources(new Map([
    [file, '<template>\n<button\n ' + attr + '>demo</button></template>'],
    ["vue/ui/index.ts", ""], ["vue/backend/api/index.ts", ""],
  ]));
  const click = (value) => check('@click="import(' + value + ')"');
  assert.deepEqual(click("'@/ui'"), []);
  assert.deepEqual(click("'@tauri-apps/api/core'"), [file + ":3 host"]);
  assert.deepEqual(click("'@/backend/api'"), [file + ":3 layer backend"]);
  assert.deepEqual(click("name"), [file + ":3 dynamic"]);
  assert.deepEqual(check(':inner-h-t-m-l.camel="value"'), [file + ":3 innerHTML compiled binding"]);
  assert.deepEqual(check(':disabled="driver.id === other.id"'), []);
  assert.deepEqual(check(':disabled="driver.id === \'agy\'"'), [file + ":3 vendor capability"]);
  assert.deepEqual(check(':disabled="row.harnessId === \'codex\'"'), [file + ":3 vendor capability"]);
  assert.deepEqual(check(':disabled="row.harnessId.split(\':\')[0].toLowerCase() === \'codex\'"'), [file + ":3 vendor capability"]);
  assert.deepEqual(check(':title="({ codex: \'Codex\' })[row.harnessId]"'), [file + ":3 vendor capability"]);
  assert.deepEqual(check(':title="id === \'codex\' ? \'Codex\' : id"'), [file + ":3 vendor capability"]);
});

test("resolved imports, re-exports, types, dynamic paths, CSS and cycles", () => {
  const graph = new Map([
    ["vue/features/a/index.ts", "export { b } from '@/features/b'"],
    ["vue/features/b/index.ts", "export { b } from './private'"],
    ["vue/features/b/private.ts", "export const b = 1"],
    ["vue/models/index.ts", "import {type HelloFrame, makeSessionKey} from '@auriga/contract-client'"],
    ["vue/models/sessions.ts", "export const useSessions = () => {}"],
    ["vue/actions/index.ts", "import {start} from '@/backend/api'"],
    ["vue/backend/api/index.ts", "export const start = () => {}"],
    ["vue/dev/main.ts", ""], ["vue/dev/mock-transport.ts", ""],
    ["src/view.tsx", ""], ["src/state.ts", ""], ["src/style.css", ""], ["vue/ui/base.css", ""],
  ]);
  const ports = new Map([["vue/backend/api/index.ts", new Set(["start"])]]);
  assert.deepEqual(inspectSources(graph, ports), []);
  for (const [name, source, reason] of [
    ["features/a/index.ts", "import '@/features/b/private'", "private feature"],
    ["models/index.ts", "import type {Transport} from '@auriga/contract-client'", "contract"],
    ["shared/index.ts", "export * from '@auriga/contract-client'", "contract"],
    ["features/a/index.ts", "import '@/backend/api'", "layer"],
    ["shell/index.ts", "import {useSessions} from '@/models/sessions'", "private model"],
    ["features/a/index.ts", "import {DialogRoot} from 'reka-ui'", "ui primitive"],
    ["features/a/index.ts", "import('@tauri-apps/api/core')", "host"],
    ["features/a/index.ts", "window.__TAURI_INTERNALS__.invoke('read')", "raw host"],
    ["actions/index.ts", "import {command} from '@/backend/api'", "raw port"],
    ["actions/index.ts", "import * as api from '@/backend/api'; api.command()", "raw port"],
    ["actions/index.ts", "import('@/backend/api').then(api=>api.command())", "raw port"],
    ["actions/index.ts", "import {run} from '@/backend/api'", "raw port"],
    ["backend/api/index.ts", "export {command as start} from './raw'", "raw port"],
    ["features/a/index.ts", "type T = typeof import('@/backend/api')", "layer"],
    ["services/index.ts", "import '@tauri-apps/api/core'", "host"],
    ["backend/index.ts", "import '@/models'", "layer"],
    ["backend/index.ts", "import 'vue'", "framework"], ["backend/index.ts", "import 'pinia'", "framework"],
    ["ui/index.ts", "import '@/models'", "layer"],
    ["features/b/private.ts", "import '@/features/a'", "cycle"],
    ["main.ts", "import('../src/view')", "framework"],
    ["main.ts", "export * from '../src/state'", "framework"],
    ["ui/base.css", "@import '../../src/style.css'", "framework"],
    ["main.ts", "import(name)", "dynamic"], ["main.ts", "import('@/dev/mock-transport')", "preview"],
    ["main.ts", "import 'solid-js'", "framework"],
    ["main.ts", "export * from '@/../src/state'", "framework"],
    ["main.ts", "export type { Probe } from '@/../preview/bridge'", "preview"],
    ["main.ts", "import('../preview/bridge?raw')", "preview"],
    ["main.ts", "import.meta.glob('../preview/*.ts')", "dynamic"],
    ["main.ts", "import('../src-tauri/gen/file.ts')", "native"],
    ["ui/base.css", "@import url('@/../../desktop/preview/styles.css')", "preview"],
    ["ui/base.css", "p{background:url('../../src/logo.svg')}", "framework"],
    ["models/index.ts", "const canReview = ['codex', 'agy'].includes(driver)", "vendor capability"],
    ["models/index.ts", "const canSend = session.model.startsWith('gpt')", "vendor capability"],
    ["shared/index.ts", "const raw = harnessId.trim(); const base = raw.split(':')[0]; const ok = base === 'codex'", "vendor capability"],
    ["shared/index.ts", "const MAP = { codex: 'Codex', pi: 'Pi' }; export const label = (id: string) => MAP[id]", "vendor capability"],
    ["shared/index.ts", "const PAIRS = [['codex', 'Codex'], ['agy', 'Antigravity']] as const; export const f = (id: string) => PAIRS.find(([k]) => k === id)?.[1] ?? id", "vendor capability"],
    ["shared/index.ts", "export const f = (id: string) => id === 'codex' || /^claude(?:-code)?$/i.test(id)", "vendor capability"],
    ["../preview/bridge.ts", "import { invoke } from '@tauri-apps/api/core'", "preview dependency"],
    ["../preview/bridge.ts", "window.__TAURI_INTERNALS__.invoke('read')", "__TAURI"],
  ]) {
    const path = name.startsWith("../") ? name.slice(3) : "vue/" + name;
    const errors = inspectSources(new Map(graph).set(path, source), ports);
    assert.ok(errors.some((error) => error.startsWith(path + ":1 " + reason)), name + " " + errors);
  }
});

test("IVS-003 ESLint and vue-tsc reject errors in templates and both script blocks", async () => {
  const [result] = await new ESLint({ cwd: CLIENTS_ROOT }).lintText('<template><p v-html="html" /></template>', {
    filePath: join(root, "vue/ProbeSample.vue"),
  });
  assert.ok(result.messages.some((m) => m.ruleId === "vue/no-v-html" && m.line === 1));
  // 隔离负例，避免与源码扫描及并行的全工程类型检查相互污染。
  const dir = mkdtempSync(join(CLIENTS_ROOT, "node_modules/.auriga-vue-probe-"));
  try {
    const file = join(dir, "ProbeSample.vue");
    const config = join(dir, "tsconfig.json");
    writeFileSync(config, JSON.stringify({
      extends: join(root, "tsconfig.json"), include: [], files: ["ProbeSample.vue", "ValidSample.vue"],
    }));
    writeFileSync(join(dir, "ValidSample.vue"), '<template><p>{{ label }}</p></template>\n' +
      '<script lang="ts">export const title: string = "safe"</script>\n' +
      '<script setup lang="ts">const label: string = title</script>');
    writeFileSync(file, '<template><button :disabled="123"></button><button @click="click($event)">{{ missing }}</button></template>\n' +
      '<script lang="ts">export const title: string = 123</script>\n' +
      '<script setup lang="ts">const click = (n: number) => n; const label: boolean = title</script>');
    const check = spawnSync(process.execPath, [join(CLIENTS_ROOT, "node_modules/vue-tsc/bin/vue-tsc.js"),
      "--pretty", "false", "-p", config], { encoding: "utf8", timeout: 60000 });
    assert.equal(check.status, 2, check.stdout + check.stderr);
    assert.doesNotMatch(check.stdout, /ValidSample\.vue/);
    for (const line of [2, 3]) assert.match(check.stdout, new RegExp("ProbeSample.vue\\(" + line + ",.*TS2322"));
    for (const reason of ["Booleanish", "PointerEvent", "missing"]) {
      assert.match(check.stdout, new RegExp("ProbeSample.vue\\(1,.*" + reason));
    }
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
