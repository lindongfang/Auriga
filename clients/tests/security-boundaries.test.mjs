import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";

import {
  FORBIDDEN_HTML_SINKS,
  FORBIDDEN_TAURI_MARKERS,
  declaredDependencies,
  displayPath,
  findViolations,
  listSourceFiles,
  loadWorkspaces,
  workspaceClosure,
} from "./support/source-scan.mjs";

const REMOTE_APP = "@auriga/remote-companion";
const workspaces = loadWorkspaces();

/** 扫描一组工作区包的 `src/`，返回 `路径:行号 规则` 形式的违规列表。 */
function scanWorkspaces(names, rules) {
  const violations = [];
  for (const name of names) {
    const ws = workspaces.get(name);
    for (const file of listSourceFiles(join(ws.dir, "src"))) {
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

test("扫描器自检：能识别 Tauri 宿主耦合标识", () => {
  assert.equal(findViolations('import { invoke } from "@tauri-apps/api/core";', FORBIDDEN_TAURI_MARKERS).length, 1);
  assert.equal(findViolations("if (window.__TAURI_INTERNALS__) {}", FORBIDDEN_TAURI_MARKERS).length, 1);
  assert.equal(findViolations("// 零 @tauri-apps/ 依赖", FORBIDDEN_TAURI_MARKERS).length, 0);
});

test("工作区包清单可被正确发现", () => {
  const groups = [...workspaces.values()].map((ws) => ws.group);
  assert.ok(groups.includes("packages"), "应发现 packages/* 工作区");
  assert.ok(groups.includes("apps"), "应发现 apps/* 工作区");
  assert.ok(workspaces.has(REMOTE_APP), `应发现 ${REMOTE_APP}`);
});

test("全部前端源码禁止原始 HTML 注入接口", () => {
  const violations = scanWorkspaces([...workspaces.keys()], FORBIDDEN_HTML_SINKS);
  assert.deepEqual(violations, [], `发现原始 HTML 注入：\n${violations.join("\n")}`);
});

test("远程伴侣端及其传递工作区依赖零 Tauri 依赖", () => {
  const closure = workspaceClosure(workspaces, REMOTE_APP);
  const manifestViolations = closure.flatMap((name) =>
    declaredDependencies(workspaces.get(name).pkg)
      .filter((dep) => dep.startsWith("@tauri-apps/"))
      .map((dep) => `${name} -> ${dep}`),
  );
  assert.deepEqual(manifestViolations, [], `远程伴侣端依赖闭包引入了 Tauri：\n${manifestViolations.join("\n")}`);

  const sourceViolations = scanWorkspaces(closure, FORBIDDEN_TAURI_MARKERS);
  assert.deepEqual(sourceViolations, [], `远程伴侣端依赖闭包源码耦合 Tauri：\n${sourceViolations.join("\n")}`);
});

test("共享包禁止硬编码 Tauri 宿主判断（通过 HostPlatformPort 能力倒置）", () => {
  const shared = [...workspaces.values()].filter((ws) => ws.group === "packages").map((ws) => ws.name);
  const manifestViolations = shared.flatMap((name) =>
    declaredDependencies(workspaces.get(name).pkg)
      .filter((dep) => dep.startsWith("@tauri-apps/"))
      .map((dep) => `${name} -> ${dep}`),
  );
  assert.deepEqual(manifestViolations, [], `共享包引入了 Tauri：\n${manifestViolations.join("\n")}`);
  const sourceViolations = scanWorkspaces(shared, FORBIDDEN_TAURI_MARKERS);
  assert.deepEqual(sourceViolations, [], `共享包源码耦合 Tauri：\n${sourceViolations.join("\n")}`);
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
