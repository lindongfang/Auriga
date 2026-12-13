// 提交信息 type/scope 的唯一机器定义；新模块落地时同步维护。
export const TYPES = ["feat", "fix", "docs", "style", "refactor", "perf", "test", "build", "ci", "chore", "revert"];
export const SCOPES = [
  "repo",
  "docs",
  "ci",
  "deps",
  "release",
  "scripts",
  "contract",
  "protocol",
  "platform",
  "workspace",
  "driver",
  "harness-api",
  "harness-runtime",
  "transcript",
  "control",
  "control-store",
  "gateway",
  "host", // 节点拆包前的提交仍在 PR 的校验范围内。
  "node",
  "extension",
  "desktop",
  "client",
  "clients",
];
export default {
  extends: ["@commitlint/config-conventional"],
  rules: {
    "type-enum": [2, "always", TYPES],
    "scope-enum": [2, "always", SCOPES],
    "subject-empty": [2, "never"],
    "subject-case": [0],
    "body-max-line-length": [0],
    "footer-max-line-length": [0]
  },
  ignores: [(message) => /^merge(?:\(|:)/i.test(message)]
};
