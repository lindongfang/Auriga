import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import test from "node:test";
import ts from "typescript";

import {
  FORBIDDEN_HARDCODED_MODELS,
  FORBIDDEN_HTML_SINKS,
  FORBIDDEN_NATIVE_SELECT,
  FORBIDDEN_TAURI_MARKERS,
  declaredDependencies,
  displayPath,
  extractModuleSpecifiers,
  findViolations,
  findWorkbenchLayerViolations,
  isDesktopPreviewOrMockFixture,
  listSourceFiles,
  loadWorkspaces,
} from "./support/source-scan.mjs";

const CONTRACT_PKG = "@auriga/contract-client";
const DESKTOP_APP = "@auriga/desktop-workbench";
const workspaces = loadWorkspaces();

function sources(ws) {
  if (ws.name === CONTRACT_PKG) return listSourceFiles(join(ws.dir, "src"));
  const roots = ["src", "vue", "code", "markdown", "preview"];
  return [join(ws.dir, "index.html"), ...roots.flatMap(folder => listSourceFiles(join(ws.dir, folder)))];
}

function scanWorkspaces(names, rules) {
  const violations = [];
  for (const name of names) {
    const ws = workspaces.get(name);
    for (const file of sources(ws)) {
      for (const hit of findViolations(readFileSync(file, "utf8"), rules, file)) {
        violations.push(`${displayPath(file)}:${hit.line} ${hit.rule}`);
      }
    }
  }
  return violations;
}

test("扫描器自检：能识别危险 HTML 注入接口且忽略注释", () => {
  const cases = [
    ["el.innerHTML = value;", ["innerHTML"]],
    ['el["innerHTML"] = value;', ["innerHTML"]],
    ["const v = <div innerHTML={raw} />;", ["innerHTML"]],
    ["node.outerHTML = raw;", ["outerHTML"]],
    ["el.insertAdjacentHTML('beforeend', raw);", ["insertAdjacentHTML"]],
    ["document.write(raw);", ["document.write"]],
    ["document . writeln(raw);", ["document.write"]],
    ["range.createContextualFragment(raw);", ["createContextualFragment"]],
    ["el.setHTMLUnsafe(raw);", ["setHTMLUnsafe / parseHTMLUnsafe"]],
    ["<iframe srcdoc={raw} />", ["srcdoc"]],
    ["<div dangerouslySetInnerHTML={x} />", ["dangerouslySetInnerHTML"]],
    ["// 严禁使用 innerHTML", []],
    ["/* outerHTML\n insertAdjacentHTML */ const a = 1;", []],
    ['const url = "https://example.com"; el.innerHTML = x;', ["innerHTML"]],
    ["el.textContent = value;", []],
  ];
  for (const [source, expected] of cases) {
    const rules = findViolations(source, FORBIDDEN_HTML_SINKS).map((hit) => hit.rule);
    assert.deepEqual(rules, expected, `样例：${source}`);
  }
});

test("扫描器自检：能识别 Tauri 耦合与桌面工作台内部反向分层导入", () => {
  assert.equal(findViolations('import { invoke } from "@tauri-apps/api/core";', FORBIDDEN_TAURI_MARKERS).length, 1);
  assert.equal(findViolations("if (window.__TAURI_INTERNALS__) {}", FORBIDDEN_TAURI_MARKERS).length, 1);
  assert.equal(findViolations("// 零 @tauri-apps/ 依赖", FORBIDDEN_TAURI_MARKERS).length, 0);

  const fakeSrc = join(workspaces.get(DESKTOP_APP).dir, "src");
  const badStyleImport = findWorkbenchLayerViolations(
    fakeSrc,
    join(fakeSrc, "styles", "theme.ts"),
    'import { DESKTOP_APP_ID } from "../workbench/shell.js";',
  );
  assert.equal(badStyleImport.length, 1);

  const badTimelineImport = findWorkbenchLayerViolations(
    fakeSrc,
    join(fakeSrc, "components", "timeline", "model.ts"),
    'import type { WorkbenchSessionPaneState } from "../../workbench/shell.js";',
  );
  assert.equal(badTimelineImport.length, 1);

  const validTimelineImport = findWorkbenchLayerViolations(
    fakeSrc,
    join(fakeSrc, "components", "timeline", "model.ts"),
    'import type { ThemeScheme } from "../../styles/theme.js";',
  );
  assert.equal(validTimelineImport.length, 0);
  for (const [path, code, detail] of [
    ["workbench/item.ts", "export { Item } from '../../vue/App.vue'", "不得越出"],
    ["workbench/item.ts", "import('@/features/status')", "跨入口"],
    ["workbench/item.ts", "import(target)", "无法静态解析"],
    ["workbench/item.ts", "type T = typeof import('vue')", "跨入口"],
    ["styles/item.css", "@import '../../vue/ui/theme.css';", "不得越出"],
    ["styles/item.css", "@import '../workbench/app.css';", "禁止反向"],
    ["components/item.ts", "const canReview = driver === 'codex'", "推断能力"],
  ]) {
    const errors = findWorkbenchLayerViolations(fakeSrc, join(fakeSrc, path), "\n" + code);
    assert.equal(errors.length, 1, path);
    assert.equal(errors[0].line, 2);
    assert.ok(errors[0].detail.includes(detail), path + " " + errors[0].detail);
  }
});

test("前端工作区精确收敛为 contract-client 与 desktop-workbench 两包结构", () => {
  assert.deepEqual(
    [...workspaces.keys()].sort(),
    [CONTRACT_PKG, DESKTOP_APP].sort(),
    "前端工作区应精确仅含纯协议内核与桌面工作台两个包",
  );
});

test("全部前端源码禁止原始 HTML 注入接口", () => {
  const violations = scanWorkspaces([...workspaces.keys()], FORBIDDEN_HTML_SINKS);
  assert.deepEqual(violations, [], `发现原始 HTML 注入：\n${violations.join("\n")}`);
});

test("桌面工作台禁止使用原生 <select> 控件", () => {
  assert.equal(findViolations("<select><option>a</option></select>", FORBIDDEN_NATIVE_SELECT).length, 1);
  assert.equal(findViolations("// <select> 禁止使用", FORBIDDEN_NATIVE_SELECT).length, 0);
  const violations = scanWorkspaces([DESKTOP_APP], FORBIDDEN_NATIVE_SELECT);
  assert.deepEqual(violations, [], `发现原生 <select>：\n${violations.join("\n")}`);
});

test("ESLint SolidJS 规则负向自检：拦截 innerHTML、props 解构、响应式丢失与直接 map", async () => {
  const { ESLint } = await import("eslint");
  const eslint = new ESLint({ cwd: join(import.meta.dirname, "..") });
  const results = await eslint.lintText(
    [
      "export function Bad({ label }: { label: string }) {",
      '  return <div innerHTML={label} />;',
      "}",
      "export function BadList(props: { title: string; rows: string[] }) {",
      "  const title = props.title;",
      "  return <div>{title}{props.rows.map(row => <span>{row}</span>)}</div>;",
      "}",
    ].join("\n"),
    { filePath: join(workspaces.get(DESKTOP_APP).dir, "src", "components", "__bad_sample__.tsx") },
  );
  const ruleIds = new Set(results.flatMap((r) => r.messages.map((m) => m.ruleId)));
  assert.ok(ruleIds.has("solid/no-destructure"), `应拦截 props 解构，实际规则：${[...ruleIds]}`);
  assert.ok(ruleIds.has("solid/no-innerhtml"), `应拦截 innerHTML，实际规则：${[...ruleIds]}`);
  for (const [rule, line] of [["solid/no-destructure", 1], ["solid/no-innerhtml", 2],
    ["solid/reactivity", 5], ["solid/prefer-for", 6]]) {
    assert.ok(results[0].messages.some(m => m.ruleId === rule && m.severity === 2 && m.line === line), rule);
  }
});

function contractImports(root, file, text) {
  return extractModuleSpecifiers(text, file).filter(({ specifier }) =>
    !specifier?.startsWith(".") || relative(root, resolve(dirname(file), specifier)).startsWith(".."));
}

test("纯协议内核包 (@auriga/contract-client) 保持零 Tauri 与零 DOM 编译库绑定", () => {
  const contractWs = workspaces.get(CONTRACT_PKG);
  const manifestViolations = declaredDependencies(contractWs.pkg)
    .filter((dep) => /^(?:@tauri-apps\/|vue$|@vue\/|pinia$|reka-ui$|solid-js$|@kobalte\/)/.test(dep))
    .map((dep) => `${CONTRACT_PKG} -> ${dep}`);
  assert.deepEqual(manifestViolations, []);

  const sourceViolations = scanWorkspaces([CONTRACT_PKG], FORBIDDEN_TAURI_MARKERS);
  assert.deepEqual(sourceViolations, [], `纯协议包源码耦合 Tauri：\n${sourceViolations.join("\n")}`);

  const tsconfig = JSON.parse(readFileSync(join(contractWs.dir, "tsconfig.json"), "utf8"));
  const libs = (tsconfig.compilerOptions?.lib ?? []).map((x) => String(x).toUpperCase());
  assert.deepEqual(libs, ["ES2023"]);
  assert.ok(libs.length > 0, "@auriga/contract-client 必须显式声明 compilerOptions.lib 以隔离默认 DOM 库");
  assert.ok(
    !libs.some((lib) => lib.includes("DOM")),
    `@auriga/contract-client 的 compilerOptions.lib 不得包含 DOM：${libs.join(", ")}`,
  );
  const root = join(contractWs.dir, "src");
  for (const file of sources(contractWs))
    assert.deepEqual(contractImports(root, file, readFileSync(file, "utf8")), [], displayPath(file));
  const probe = join(root, "probe.ts");
  for (const path of ["vue", "@tauri-apps/api/core", "../../../apps/desktop/vue/main"]) {
    assert.deepEqual(contractImports(root, probe, "\nexport * from '" + path + "'"), [{ specifier: path, line: 2 }]);
  }
  assert.deepEqual(contractImports(root, probe, "import type { HelloFrame } from './index.js'"), []);
});

test("IVS-003 以真实协议包编译选项拒绝 DOM 类型和浏览器全局对象", () => {
  const ws = workspaces.get(CONTRACT_PKG);
  const { options } = ts.getParsedCommandLineOfConfigFile(join(ws.dir, "tsconfig.json"), {}, ts.sys);
  const probe = join(ws.dir, "src/Probe.ts");
  const host = ts.createCompilerHost(options);
  const read = host.readFile;
  host.readFile = (file) => resolve(file) === probe
    ? "export const ok: number = 42;\nexport const body = document.body;\nexport type Element = HTMLElement;"
    : read(file);
  const program = ts.createProgram([probe], options, host);
  const source = program.getSourceFile(probe);
  assert.ok(source);
  const errors = program.getSemanticDiagnostics(source).map(error => [
    source.getLineAndCharacterOfPosition(error.start).line + 1, error.code,
  ]);
  assert.deepEqual(errors, [[2, 2584], [3, 2304]]);
});

test("桌面工作台 (@auriga/desktop-workbench) 内部遵守 styles -> components -> workbench 单向导入", () => {
  const srcRoot = join(workspaces.get(DESKTOP_APP).dir, "src");
  const violations = [];
  for (const file of listSourceFiles(srcRoot)) {
    if (file.endsWith(".html")) continue;
    for (const hit of findWorkbenchLayerViolations(srcRoot, file, readFileSync(file, "utf8"))) {
      violations.push(`${displayPath(file)}:${hit.line} ${hit.detail}`);
    }
  }
  assert.deepEqual(violations, [], `发现违反桌面内部单向分层的反向导入：\n${violations.join("\n")}`);
});

test("工作区包依赖方向：共享包不得依赖应用，应用之间互不依赖", () => {
  const violations = [];
  for (const ws of workspaces.values()) {
    for (const dep of declaredDependencies(ws.pkg)) {
      const target = workspaces.get(dep);
      if (target?.group === "apps") violations.push(`${ws.name} -> ${dep}`);
    }
  }
  assert.deepEqual(violations, [], `发现违反单向依赖的工作区引用：\n${violations.join("\n")}`);
});

test("扫描器自检：能拦截生产代码中硬编码厂商模型名，忽略注释且精确区分预览夹具", () => {
  const negativeCases = [
    ['const FALLBACK = ["gpt-5-codex", "o3"];', ["hardcoded OpenAI GPT model", "hardcoded OpenAI o-series model"]],
    ['const m = "gpt-5.4";', ["hardcoded OpenAI GPT model"]],
    ["const c = ['claude-sonnet-4', 'claude-haiku-3.5'];", ["hardcoded Anthropic Claude model"]],
    ['const g = "gemini-2.5-pro";', ["hardcoded Google Gemini model"]],
    ["const o = `o4-mini`;", ["hardcoded OpenAI o-series model"]],
  ];
  for (const [source, expectedRules] of negativeCases) {
    const actual = [...new Set(findViolations(source, FORBIDDEN_HARDCODED_MODELS).map((hit) => hit.rule))];
    assert.deepEqual(actual, expectedRules, `负向样例应命中规则：${source}`);
  }

  const benignCases = [
    '// 示例模型 "gpt-5-codex"、"claude-sonnet-4"、"o3"',
    '/* "gemini-2.5-pro" "o4-mini" */ const ok = 1;',
    'const harnessIds = ["codex", "agy", "pi", "claude-code"];',
    'const hero3 = "hello3"; const models = (caps) => caps.models;',
  ];
  for (const source of benignCases) {
    assert.deepEqual(
      findViolations(source, FORBIDDEN_HARDCODED_MODELS),
      [],
      `正向样例不应误报：${source}`,
    );
  }

  assert.equal(isDesktopPreviewOrMockFixture("apps/desktop/src/workbench/mock-transport.ts"), true);
  assert.equal(
    isDesktopPreviewOrMockFixture("apps/desktop/src/workbench/composer/ComposerPreview.tsx"),
    true,
  );
  assert.equal(
    isDesktopPreviewOrMockFixture("apps/desktop/src/workbench/settings/SettingsCenterPreview.tsx"),
    true,
  );
  assert.equal(
    isDesktopPreviewOrMockFixture("apps/desktop/src/workbench/sidebar/SidebarPreviewApp.tsx"),
    true,
  );
  assert.equal(
    isDesktopPreviewOrMockFixture("apps/desktop/src/components/ExternalPreviewList.tsx"),
    false,
  );
  assert.equal(
    isDesktopPreviewOrMockFixture("apps/desktop/src/components/external-preview-model.ts"),
    false,
  );
  assert.equal(
    isDesktopPreviewOrMockFixture("apps/desktop/src/workbench/settings/HarnessesTab.tsx"),
    false,
  );
});

test("前端生产源码禁止硬编码具体厂商模型名候选列表", () => {
  const violations = [];
  let scannedCount = 0;

  for (const name of [CONTRACT_PKG, DESKTOP_APP]) {
    const ws = workspaces.get(name);
    for (const file of sources(ws)) {
      const path = displayPath(file, ws.dir);
      if (name === DESKTOP_APP && (path.startsWith("preview/") ||
          (path.startsWith("src/") && isDesktopPreviewOrMockFixture(file)))) continue;
      scannedCount += 1;
      for (const hit of findViolations(readFileSync(file, "utf8"), FORBIDDEN_HARDCODED_MODELS, file)) {
        violations.push(`${displayPath(file)}:${hit.line} ${hit.rule}`);
      }
    }
  }

  assert.ok(scannedCount > 10, `预期扫描前端生产文件数 > 10，实际为 ${scannedCount}`);
  assert.deepEqual(violations, [], `发现前端生产源码硬编码厂商模型名：\n${violations.join("\n")}`);
});
