import assert from 'node:assert/strict';
import test from 'node:test';
import {configErrors} from './openspec-config.mjs';

test('接受升级后跨行的引号字符串、块文本和独立的结构化配置', () => {
  assert.deepEqual(configErrors(`schema: spec-driven
skillsScope: project
rules:
  tests:
    - '带 x-deferred: true 的变更
      暂不生成用例。'
    - >-
      编码前检查 schema: spec-driven
operations:
  apply:
    guidance:
      - "标记 skip_specs: true 时
        检查成功判据。"
references:
  - id: example
    remote: example
`), []);
});

test('拦截被 YAML 解析成对象的规则和操作指引', () => {
  const errors = configErrors(`schema: spec-driven
rules:
  tests:
    - x-deferred: true
operations:
  apply:
    guidance:
      - schema: spec-driven
`);
  assert.equal(errors.length, 2);
  assert.match(errors[0], /rules\.tests/);
  assert.match(errors[1], /operations\.apply\.guidance/);
});

test('拒绝非列表规则及无效操作结构', () => {
  assert.equal(configErrors('rules: {plan: text}\noperations: {apply: false}').length, 2);
});

test('YAML 语法错误报告位置，不回显配置正文', () => {
  const [error] = configErrors("rules:\n  tests: ['private-text");
  assert.match(error, /YAML.*第 2 行/);
  assert.doesNotMatch(error, /private-text/);
});
