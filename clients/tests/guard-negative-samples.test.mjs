import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { spawnSync } from "node:child_process";
import process from "node:process";
import { test } from "node:test";
import { ESLint } from "eslint";
import ts from "typescript";
import { build } from "vite";
import {
  CLIENTS_ROOT,
  FORBIDDEN_HARDCODED_MODELS,
  FORBIDDEN_HTML_SINKS,
  FORBIDDEN_NATIVE_SELECT,
  FORBIDDEN_TAURI_MARKERS,
  findViolations,
} from "./support/source-scan.mjs";
import { inspectSources } from "./support/vue-boundaries.mjs";

const desktopRoot = join(CLIENTS_ROOT, "apps/desktop");
const contractRoot = join(CLIENTS_ROOT, "packages/contract-client");

/**
 * 构造最小合法依赖图，确保每组样本仅聚焦单类边界违规，避免被无关未解析路径干扰。
 */
function baseGraph() {
  return new Map([
    ["vue/main.ts", "export const boot = true;"],
    ["vue/ui/index.ts", "export const UiButton = {};"],
    ["vue/ui/theme.css", ":root { --text: #111111; }"],
    ["vue/models/index.ts", "export const readState = () => 1;"],
    ["vue/models/sessions.ts", "export const internalStore = {};"],
    ["vue/actions/index.ts", "import type { SessionApi } from '@/backend/api'; export type { SessionApi };"],
    ["vue/backend/api/index.ts", "export interface SessionApi { ping(): void }"],
    ["vue/features/a/index.ts", "export const a = 1;"],
    ["vue/features/b/index.ts", "export const b = 2;"],
    ["vue/features/b/private.ts", "export const secret = 3;"],
    ["vue/services/window.ts", "export const win = 1;"],
    ["vue/shared/index.ts", "export const ok = true;"],
    ["preview/bridge.ts", "export const previewBridge = '__AURIGA_PREVIEW__';"],
  ]);
}

const defaultPorts = new Map([["vue/backend/api/index.ts", new Set(["SessionApi", "SystemApi", "NodeApi"])]]);

test("DESK-006 样本 01：模板语法与模板表达式漏扫正反例", () => {
  const file = "vue/features/a/Sample01.vue";
  const good = "<template><button :disabled=\"ready\">{{ title }}</button></template>\n<script setup lang=\"ts\">const ready = true; const title = 'ok';</script>";
  assert.deepEqual(inspectSources(new Map(baseGraph()).set(file, good), defaultPorts), []);

  const brokenTemplate = "<template>\n<p :key=\"row.kind === \"broken\"\" />\n</template>";
  assert.ok(inspectSources(new Map(baseGraph()).set(file, brokenTemplate), defaultPorts).some(e => e.startsWith(`${file}:2 parse`)));

  const badExpr = "<template>\n<button\n  @click=\"import('@/backend/api')\">bad</button>\n</template>";
  assert.ok(inspectSources(new Map(baseGraph()).set(file, badExpr), defaultPorts).some(e => e.startsWith(`${file}:3 layer backend`)));
});

test("DESK-006 样本 02：反向层导入（features->backend 与 backend->models）正反例", () => {
  const valid = new Map(baseGraph())
    .set("vue/features/a/Good.ts", "import { UiButton } from '@/ui'; export const x = UiButton;")
    .set("vue/backend/good.ts", "import { ok } from '@/shared'; export const y = ok;");
  assert.deepEqual(inspectSources(valid, defaultPorts), []);

  const featToBackend = inspectSources(
    new Map(baseGraph()).set("vue/features/a/Bad.ts", "import '@/backend/api';"),
    defaultPorts,
  );
  assert.ok(featToBackend.some(e => e.startsWith("vue/features/a/Bad.ts:1 layer backend")));

  const backendToModels = inspectSources(
    new Map(baseGraph()).set("vue/backend/bad.ts", "import '@/models';"),
    defaultPorts,
  );
  assert.ok(backendToModels.some(e => e.startsWith("vue/backend/bad.ts:1 layer models")));
});

test("DESK-006 样本 03：ui/services 反向依赖与 Tauri 宿主越权访问正反例", () => {
  const valid = new Map(baseGraph())
    .set("vue/ui/Good.ts", "import { ok } from '@/shared'; export const v = ok;")
    .set("vue/services/good.ts", "import '@tauri-apps/api/window';");
  assert.deepEqual(inspectSources(valid, defaultPorts), []);

  assert.ok(
    inspectSources(new Map(baseGraph()).set("vue/ui/Bad.ts", "import '@/models';"), defaultPorts)
      .some(e => e.startsWith("vue/ui/Bad.ts:1 layer models")),
  );
  assert.ok(
    inspectSources(new Map(baseGraph()).set("vue/services/bad.ts", "import '@tauri-apps/api/core';"), defaultPorts)
      .some(e => e.startsWith("vue/services/bad.ts:1 host")),
  );
  assert.ok(
    inspectSources(new Map(baseGraph()).set("vue/features/a/RawHost.ts", "window.__TAURI_INTERNALS__.invoke('x');"), defaultPorts)
      .some(e => e.startsWith("vue/features/a/RawHost.ts:1 raw host")),
  );
});

test("DESK-006 样本 04：私有入口越界、动作取原始端口与模块循环依赖正反例", () => {
  assert.deepEqual(inspectSources(baseGraph(), defaultPorts), []);

  assert.ok(
    inspectSources(new Map(baseGraph()).set("vue/features/a/index.ts", "import '@/features/b/private';"), defaultPorts)
      .some(e => e.startsWith("vue/features/a/index.ts:1 private feature")),
  );
  assert.ok(
    inspectSources(new Map(baseGraph()).set("vue/shell/Bad.ts", "import '@/models/sessions';"), defaultPorts)
      .some(e => e.startsWith("vue/shell/Bad.ts:1 private model")),
  );
  assert.ok(
    inspectSources(new Map(baseGraph()).set("vue/actions/bad.ts", "import { sendRaw } from '@/backend/api'; export const x = sendRaw;"), defaultPorts)
      .some(e => e.startsWith("vue/actions/bad.ts:1 raw port")),
  );
  const cycleGraph = new Map(baseGraph())
    .set("vue/features/a/index.ts", "import '@/features/b';")
    .set("vue/features/b/index.ts", "import '@/features/a';");
  assert.ok(inspectSources(cycleGraph, defaultPorts).some(e => e.includes("cycle")));
});

test("DESK-006 样本 05：纯协议包零 DOM / 零 Vue / 零 Tauri 真实编译正反例", () => {
  const { options } = ts.getParsedCommandLineOfConfigFile(join(contractRoot, "tsconfig.json"), {}, ts.sys);
  const goodFile = join(contractRoot, "src/Desk006Good.ts");
  const badFile = join(contractRoot, "src/Desk006Bad.ts");
  const host = ts.createCompilerHost(options);
  const originalRead = host.readFile.bind(host);
  host.readFile = (file) => {
    const abs = resolve(file);
    if (abs === goodFile) return "export const seq: number = 1;\nexport const map = new Map<string, number>();";
    if (abs === badFile) return "export const doc = document.body;\nexport type NodeRef = HTMLElement;";
    return originalRead(file);
  };
  const program = ts.createProgram([goodFile, badFile], options, host);
  assert.deepEqual(program.getSemanticDiagnostics(program.getSourceFile(goodFile)), []);
  const badErrors = program.getSemanticDiagnostics(program.getSourceFile(badFile)).map(d => d.code);
  assert.deepEqual(badErrors, [2584, 2304]);
  assert.equal(findViolations("import { invoke } from '@tauri-apps/api/core';", FORBIDDEN_TAURI_MARKERS).length, 1);
});

test("DESK-006 样本 06：原始 HTML 注入（模板 v-html、camel 绑定与脚本 sink）正反例", () => {
  const file = "vue/features/a/Html.vue";
  const good = "<template><p>{{ text }}</p></template>\n<script setup lang=\"ts\">const text = '<b>safe</b>';</script>";
  assert.deepEqual(inspectSources(new Map(baseGraph()).set(file, good), defaultPorts), []);

  for (const [sample, expected] of [
    ["<template><p v-html=\"raw\" /></template>", `${file}:1 v-html`],
    ["<template><p :inner-h-t-m-l.camel=\"raw\" /></template>", `${file}:1 innerHTML compiled binding`],
    ["<template><p>ok</p></template>\n<script setup lang=\"ts\">el.innerHTML = raw;</script>", `${file}:2 innerHTML`],
    ["<template><p>ok</p></template>\n<script setup lang=\"ts\">el.insertAdjacentHTML('beforeend', raw);</script>", `${file}:2 insertAdjacentHTML`],
  ]) {
    assert.ok(inspectSources(new Map(baseGraph()).set(file, sample), defaultPorts).some(e => e.includes(expected)), sample);
  }
  assert.equal(findViolations("document.write(raw);", FORBIDDEN_HTML_SINKS).length, 1);
  assert.equal(findViolations("// innerHTML 仅注释", FORBIDDEN_HTML_SINKS).length, 0);
});

test("DESK-006 样本 07：禁止原生 <select> 控件正反例", () => {
  const file = "vue/features/a/Select.vue";
  const good = "<template><div role=\"listbox\"><button type=\"button\">选项</button></div></template>";
  assert.deepEqual(inspectSources(new Map(baseGraph()).set(file, good), defaultPorts), []);

  const bad = "<template>\n<select><option>bad</option></select>\n</template>";
  assert.ok(inspectSources(new Map(baseGraph()).set(file, bad), defaultPorts).some(e => e.startsWith(`${file}:2 `)));
  assert.equal(findViolations("/* <select> 注释不算违规 */", FORBIDDEN_NATIVE_SELECT).length, 0);
});

test("DESK-006 样本 08：样式防线（硬编码色值、裸 z-index、:deep 与 backdrop blur）正反例", () => {
  const file = "vue/features/a/Style.vue";
  const good = "<template><div class=\"box\" /></template>\n<style scoped>.box{color:var(--text-primary);z-index:var(--level-base);}</style>";
  assert.deepEqual(inspectSources(new Map(baseGraph()).set(file, good), defaultPorts), []);

  for (const [css, expected] of [
    [".box{color:#ff0000;}", "style"],
    [".box{background:rgb(1,2,3);}", "style"],
    [".box{z-index:99;}", "style"],
    [":deep(.inner){margin:0;}", "style"],
    [".box{backdrop-filter:blur(8px);}", "blur"],
  ]) {
    const sample = `<template><div class="box" /></template>\n<style scoped>${css}</style>`;
    assert.ok(inspectSources(new Map(baseGraph()).set(file, sample), defaultPorts).some(e => e.startsWith(`${file}:2 ${expected}`)), css);
  }
});

test("DESK-006 样本 09：通用图标收口与禁止业务层直引 Reka UI 原语正反例", () => {
  const file = "vue/features/a/Icon.vue";
  const good = "<template><button type=\"button\">ok</button></template>\n<script setup lang=\"ts\">import { UiButton } from '@/ui'; void UiButton;</script>";
  assert.deepEqual(inspectSources(new Map(baseGraph()).set(file, good), defaultPorts), []);

  const badIcon = "<template>\n<svg><path d=\"M0 0\" /></svg>\n</template>";
  assert.ok(inspectSources(new Map(baseGraph()).set(file, badIcon), defaultPorts).some(e => e.startsWith(`${file}:2 icon`)));

  const badReka = "<template><div /></template>\n<script setup lang=\"ts\">import { DialogRoot } from 'reka-ui'; void DialogRoot;</script>";
  assert.ok(inspectSources(new Map(baseGraph()).set(file, badReka), defaultPorts).some(e => e.startsWith(`${file}:2 ui primitive`)));
});

test("DESK-006 样本 10：预览模块与退役框架混入生产入口（含别名/转导出/懒分块）正反例", async () => {
  assert.deepEqual(inspectSources(baseGraph(), defaultPorts), []);

  for (const [src, reason] of [
    ["import '../preview/bridge';", "preview"],
    ["export type { X } from '../preview/bridge';", "preview"],
    ["import 'solid-js';", "framework"],
    ["import '../src-tauri/gen/file.ts';", "native"],
  ]) {
    assert.ok(
      inspectSources(new Map(baseGraph()).set("vue/main.ts", src), defaultPorts)
        .some(e => e.startsWith(`vue/main.ts:1 ${reason}`)),
      src,
    );
  }
  const entry = "virtual:desk006-entry";
  const relay = "virtual:desk006-relay";
  const previewMod = "virtual:apps/desktop/preview/bridge.ts";
  const vfs = new Map([
    [entry, "globalThis.load = () => import('@relay');"],
    [relay, "export { marker } from '@preview-mod';"],
    [previewMod, "export const marker = '__AURIGA_PREVIEW__';"],
  ]);
  const { output } = await build({
    configFile: false,
    logLevel: "error",
    resolve: { alias: { "@relay": relay, "@preview-mod": previewMod } },
    plugins: [{
      name: "desk006-preview-isolation",
      resolveId(id) { return vfs.has(id) ? id : undefined; },
      load(id) { return vfs.get(id); },
    }],
    build: { write: false, rollupOptions: { input: entry } },
  });
  const chunk = output.find(item => item.type === "chunk" && item.isDynamicEntry);
  assert.ok(chunk && Object.hasOwn(chunk.modules, previewMod));
  assert.match(chunk.code, /__AURIGA_PREVIEW__/);
});

test("DESK-006 样本 11：深层 watch、监听器发命令与按厂商/模型名特判能力及固定名称表正反例", () => {
  const good = [
    "import { watch } from 'vue';",
    "const ok = (caps: { canReview: boolean }) => caps.canReview;",
    "watch(() => 1, () => { ok({ canReview: true }); });",
    "export const same = (a: { harnessId: string }, b: { harnessId: string }) => a.harnessId === b.harnessId;",
    "export const validId = (harnessId: string) => /^[a-z0-9][a-z0-9_-]{0,31}$/.test(harnessId);",
    "export const lookupObj = (harnessId: string, names?: Readonly<Record<string, string>>) => names && Object.hasOwn(names, harnessId) ? names[harnessId] : harnessId;",
    "export const lookupMap = (harnessId: string, names?: ReadonlyMap<string, string>) => names?.get(harnessId) ?? harnessId;",
    "export const dynamicSet = (rows: { id: string }[], harnessId: string) => new Set(rows.map(r => r.id)).has(harnessId);",
    "export const statusMap = { snapshot: '历史快照', following: '实时跟随' };",
    "export const guideNote = '按官方文档安装工具，例如 Codex 或 Claude Code';",
  ].join("\n");
  assert.deepEqual(inspectSources(new Map(baseGraph()).set("vue/models/good.ts", good), defaultPorts), []);

  // 唯一获准的品牌视觉图标豁免：仅 vue/ui/HarnessIcon.vue 允许图标分支，搬迁至其他文件即拦截
  const iconSample = [
    "<template><svg /></template>",
    "<script setup lang=\"ts\">",
    "const props = defineProps<{ harness?: string }>();",
    "const base = (props.harness ?? '').split(':')[0]?.trim().toLowerCase() ?? '';",
    "const kind = base === 'codex' ? 'codex' : 'custom';",
    "void kind;",
    "</script>",
  ].join("\n");
  assert.deepEqual(inspectSources(new Map(baseGraph()).set("vue/ui/HarnessIcon.vue", iconSample), defaultPorts), []);
  assert.ok(
    inspectSources(new Map(baseGraph()).set("vue/ui/OtherBadge.vue", iconSample), defaultPorts)
      .some(e => e.startsWith("vue/ui/OtherBadge.vue:5 vendor capability")),
  );

  assert.ok(
    inspectSources(new Map(baseGraph()).set("vue/models/bad1.ts", "watch(state, fn, { deep: true });"), defaultPorts)
      .some(e => e.startsWith("vue/models/bad1.ts:1 deep watch")),
  );
  assert.ok(
    inspectSources(new Map(baseGraph()).set("vue/models/bad2.ts", "watch(state, () => sendCommand());"), defaultPorts)
      .some(e => e.startsWith("vue/models/bad2.ts:1 watch command")),
  );
  assert.ok(
    inspectSources(new Map(baseGraph()).set("vue/models/bad3.ts", "export const ok = row.harnessId === 'codex';"), defaultPorts)
      .some(e => e.startsWith("vue/models/bad3.ts:1 vendor capability")),
  );

  // 补齐局部别名、拆分再比较、解构别名、正则品牌特判与等价固定名称表反例
  for (const [label, file, code, expectedLine] of [
    [
      "局部别名 + 冒号拆分比较（旧 formatHarnessLabel 模式）",
      "vue/shared/bad-alias.ts",
      "export function f(harnessId?: string) {\n  const raw = (harnessId ?? '').trim();\n  const base = raw.split(':')[0]?.trim().toLowerCase() ?? '';\n  if (base === 'codex') return 'Codex';\n  return raw;\n}",
      4,
    ],
    [
      "直接拆分归一化再比较",
      "vue/shared/bad-split.ts",
      "export const hit = (row: { harnessId: string }) =>\n  row.harnessId.split(':')[0].toLowerCase() === 'claude-code';",
      2,
    ],
    [
      "解构局部别名与 switch 分支",
      "vue/shared/bad-destruct.ts",
      "export function f(row: { harnessId: string }) {\n  const { harnessId: id } = row;\n  switch (id.trim()) {\n    case 'agy': return 'Antigravity';\n  }\n  return id;\n}",
      4,
    ],
    [
      "数组解构拆分别名与常量字符串比较",
      "vue/shared/bad-const.ts",
      "export function f(harnessId: string) {\n  const TARGET = 'opencode';\n  const [prefix] = harnessId.split(':');\n  return prefix === TARGET;\n}",
      4,
    ],
    [
      "静态对象字面量固定名称表索引",
      "vue/shared/bad-obj.ts",
      "const LABELS: Record<string, string> = { alpha: 'Alpha', beta: 'Beta' };\nexport const f = (harnessId: string) =>\n  LABELS[harnessId.toLowerCase()] ?? harnessId;",
      3,
    ],
    [
      "匿名静态对象查表与 Map/Set 固定表",
      "vue/shared/bad-map.ts",
      "const M = new Map([['custom-a', 'Custom A']]);\nexport const f = (driver: { id: string }) =>\n  M.get(driver.id.trim());",
      3,
    ],
    [
      "Set 静态集合判断",
      "vue/shared/bad-set.ts",
      "const KNOWN = new Set(['custom-a', 'custom-b']);\nexport const f = (harnessId: string) =>\n  KNOWN.has(harnessId.split(':')[0]);",
      3,
    ],
    [
      "Object.fromEntries 等价固定名称表",
      "vue/shared/bad-entries.ts",
      "const T = Object.fromEntries([['custom-a', 'A']]);\nexport const f = (harnessId: string) =>\n  T[harnessId];",
      3,
    ],
    [
      "独立导出的固定品牌名称表（防跨文件藏匿）",
      "vue/shared/bad-export-table.ts",
      "export const BRANDS = Object.freeze({\n  codex: 'Codex',\n  agy: 'Antigravity',\n  pi: 'Pi',\n});",
      1,
    ],
    [
      "品牌正则特判",
      "vue/shared/bad-regex.ts",
      "export const f = (harnessId: string) => {\n  const id = harnessId.trim();\n  return /^codex$/i.test(id);\n};",
      3,
    ],
    [
      "SFC 跨 script setup 与 template 静态名称表查表",
      "vue/features/a/BadTable.vue",
      "<template>\n<span>{{ NAMES[row.harnessId] }}</span>\n</template>\n<script setup lang=\"ts\">\nconst NAMES: Record<string, string> = { alpha: 'Alpha' };\nconst row = { harnessId: 'alpha' };\n</script>",
      2,
    ],
    [
      "旧 formatHarnessLabel 仅将形参名 harnessId 改为 id（不依赖变量名）",
      "vue/shared/bad-renamed-param.ts",
      "export function formatHarnessLabel(id?: string | null): string {\n  const raw = (id ?? '').trim();\n  const base = raw.split(':')[0]?.trim().toLowerCase() ?? '';\n  if (base === 'codex') return 'Codex';\n  return raw;\n}",
      4,
    ],
    [
      "单层辅助函数规范化后再与品牌/自定义字面量比较",
      "vue/shared/bad-helper-fn.ts",
      "function normalize(value: string) { return value.split(':')[0]?.trim().toLowerCase() ?? ''; }\nexport function label(harnessId: string) {\n  if (normalize(harnessId) === 'codex') return 'Codex';\n  if (normalize(harnessId) === 'custom-only') return 'Custom';\n  return harnessId;\n}",
      3,
    ],
    [
      "二元组数组 + find 等价固定品牌映射表",
      "vue/shared/bad-tuple-find.ts",
      "const BRAND_PAIRS: readonly (readonly [string, string])[] = [\n  ['codex', 'Codex'],\n  ['agy', 'Antigravity'],\n];\nexport function label(id: string) {\n  return BRAND_PAIRS.find(([k]) => k === id)?.[1] ?? id;\n}",
      1,
    ],
    [
      "非品牌名自定义二元组数组 + find 配合 harnessId 查表",
      "vue/shared/bad-custom-tuple.ts",
      "const PAIRS = [['acme-a', 'Acme A']] as const;\nexport function label(harnessId: string) {\n  const base = harnessId.split(':')[0] ?? '';\n  return PAIRS.find(([k]) => k === base)?.[1] ?? harnessId;\n}",
      4,
    ],
    [
      "非特定形参名的 switch 品牌判断",
      "vue/shared/bad-switch-raw.ts",
      "export function switchLabel(raw: string): string {\n  switch (raw.trim().toLowerCase()) {\n    case 'codex': return 'Codex';\n    case 'gemini-cli': return 'Gemini CLI';\n    default: return raw;\n  }\n}",
      3,
    ],
    [
      "非特定形参名的品牌正则匹配",
      "vue/shared/bad-regex-raw.ts",
      "export function labelOf(raw: string): string {\n  if (/^codex(?::|$)/i.test(raw)) return 'Codex';\n  return raw;\n}",
      2,
    ],
    [
      "非特定形参名的能力品牌判断",
      "vue/models/bad-cap-id.ts",
      "export function canReview(id: string): boolean {\n  return id === 'codex' || id === 'agy';\n}",
      2,
    ],
    [
      "Vue 模板中直接以局部变量 id 进行品牌特判",
      "vue/features/a/BadTemplateId.vue",
      "<template><span>{{ id === 'codex' ? 'Codex' : id }}</span></template>\n<script setup lang=\"ts\">const props = defineProps<{ id: string }>(); const id = props.id;</script>",
      1,
    ],
  ]) {
    const errors = inspectSources(new Map(baseGraph()).set(file, code), defaultPorts);
    assert.ok(
      errors.length > 0 && errors.every(e => e.includes("vendor capability")),
      `${label}: 存在非目标报错 ${JSON.stringify(errors)}`,
    );
    assert.ok(
      errors.some(e => e.startsWith(`${file}:${expectedLine} vendor capability`)),
      `${label}: 实际错误 ${JSON.stringify(errors)}`,
    );
  }
  assert.equal(findViolations("const fallback = ['gpt-5.4', 'claude-sonnet-4'];", FORBIDDEN_HARDCODED_MODELS).length, 2);
});

test("DESK-006 样本 12：隔离目录真实 ESLint 与 vue-tsc 双脚本块及模板类型检查正反例", async () => {
  const eslint = new ESLint({ cwd: CLIENTS_ROOT });
  const [goodLint] = await eslint.lintText("<template><p>{{ msg }}</p></template>\n<script setup lang=\"ts\">const msg = 'ok';</script>", {
    filePath: join(desktopRoot, "vue/Desk006LintGood.vue"),
  });
  assert.equal(goodLint.errorCount, 0);
  const [badLint] = await eslint.lintText("<template><div v-html=\"raw\" /></template>", {
    filePath: join(desktopRoot, "vue/Desk006LintBad.vue"),
  });
  assert.ok(badLint.messages.some(m => m.ruleId === "vue/no-v-html" && m.line === 1));

  const dir = mkdtempSync(join(CLIENTS_ROOT, "node_modules/.auriga-desk006-"));
  try {
    const configPath = join(dir, "tsconfig.json");
    writeFileSync(configPath, JSON.stringify({
      extends: join(desktopRoot, "tsconfig.json"),
      include: [],
      files: ["GoodSfc.vue", "BadSfc.vue"],
    }));
    writeFileSync(
      join(dir, "GoodSfc.vue"),
      "<template><button :disabled=\"flag\">{{ label }}</button></template>\n"
      + "<script lang=\"ts\">export const text: string = 'safe';</script>\n"
      + "<script setup lang=\"ts\">const flag = false; const label: string = text;</script>\n",
    );
    writeFileSync(
      join(dir, "BadSfc.vue"),
      "<template><button :disabled=\"123\">{{ undeclaredProp }}</button></template>\n"
      + "<script lang=\"ts\">export const text: string = 999;</script>\n"
      + "<script setup lang=\"ts\">const flag: boolean = text;</script>\n",
    );
    const run = spawnSync(
      process.execPath,
      [join(CLIENTS_ROOT, "node_modules/vue-tsc/bin/vue-tsc.js"), "--pretty", "false", "-p", configPath],
      { encoding: "utf8", timeout: 60_000 },
    );
    assert.equal(run.status, 2, run.stdout + run.stderr);
    assert.doesNotMatch(run.stdout, /GoodSfc\.vue/);
    assert.match(run.stdout, /BadSfc\.vue\(1,.*(?:Booleanish|undeclaredProp)/);
    assert.match(run.stdout, /BadSfc\.vue\(2,.*TS2322/);
    assert.match(run.stdout, /BadSfc\.vue\(3,.*TS2322/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
