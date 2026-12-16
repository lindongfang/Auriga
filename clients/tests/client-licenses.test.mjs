import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { URL } from "node:url";

// 精确列出当前运行时锁中已核对的许可表达式。新表达式需先按准入规则审查。
const runtimeLicenses = new Set([
  "MIT", "ISC", "Apache-2.0", "Apache-2.0 OR MIT", "BSD-2-Clause", "BSD-3-Clause", "0BSD",
]);

function runtimeIssues(packages) {
  const issues = [];
  for (const [path, entry] of Object.entries(packages)) {
    if (!path.includes("node_modules/") || entry.dev) continue;
    if (entry.link && ["apps/desktop", "packages/contract-client", ".."].includes(entry.resolved)) continue;
    if (!runtimeLicenses.has(entry.license) || !entry.integrity)
      issues.push(path);
  }
  return issues;
}

test("工作台运行依赖均有准入许可和锁定摘要，原生 CSS 构建工具仅用于开发", () => {
  const { packages } = JSON.parse(readFileSync(new URL("../package-lock.json", import.meta.url), "utf8"));
  const entry = packages["apps/desktop"];
  for (const dep of ["vue", "pinia", "reka-ui", "solid-js", "@kobalte/core"]) {
    assert.ok(entry.dependencies[dep], dep);
    const pkg = packages["node_modules/" + dep];
    assert.ok(pkg?.version && !pkg.dev, dep);
  }
  assert.ok(packages["node_modules/lightningcss"]?.dev);
  assert.deepEqual(runtimeIssues(packages), []);
});

test("传递依赖缺许可、摘要或把构建期许可带入运行图均可检出", () => {
  const path = "node_modules/a/node_modules/b";
  for (const entry of [{ integrity: "example" }, { license: "MIT" }, { license: "MPL-2.0", integrity: "example" }])
    assert.deepEqual(runtimeIssues({ [path]: entry }), [path]);
  assert.deepEqual(runtimeIssues({ [path]: { license: "MIT", integrity: "example" } }), []);
});
