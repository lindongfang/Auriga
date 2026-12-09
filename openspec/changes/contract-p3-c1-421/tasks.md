# Tasks

## 1. 协议契约增量、跨端生成与控制面占位适配

- [x] 1.1 `WP1` 在 `crates/contract/src/lib.rs` 新增 `TurnIdleWarningPayload` 并向后兼容扩展 `SessionSummary.idle_warning`；新增 `HarnessReloadEnvParams`、`HarnessReloadEnvResult` 与 `harness_reload_env` 指令；新增 `HarnessIntegrationSource`、`HarnessCatalogEntry`、`HarnessConfigRemoveParams`、`HarnessConfigRemoveResult`、`harness_config_remove` 指令与 `HarnessConfigListResult`/`HarnessRuntimeConfigItem`/`HarnessConfigUpdateParams` 声明式配置字段（`44` 变体闭合），完善自定义脱敏 `Debug`、`v1/wire_samples.json` 样本及覆盖 `PROT-041`/`PROT-042`/`PROT-043` 的单元测试；完成判据：`cargo test -p auriga-contract --all-targets --all-features --locked` 全绿通过且零新增运行时依赖。
- [x] 1.2 `WP1` 重新生成 `clients/packages/contract-client/src/generated/contract.ts`、`schemas/protocol/v1/auriga-protocol.v1.schema.json`，同步更新 `schemas/protocol/v1/README.md`，并在 `clients/tests/contract-types.test.ts` 补齐正负向 `// @ts-expect-error` 类型断言；完成判据：未设置更新环境变量时 `ts_bindings` 与 `json_schema` 零漂移通过，且 `npm run check:web` 退出码 `0`（`clients/apps/desktop-workbench` 零改动）。
- [x] 1.3 `WP1` 在 `crates/control-plane` 完成 `HarnessReloadEnv`/`HarnessConfigRemove` 的 `Ephemeral` 归类、`LocalAdminToken` 占位权鉴路由、`harness_config_list` 远程 `custom_args` 清空及四角色权限单测，并在 `crates/control-plane` 与 `crates/host` 补齐既有字面量新字段默认值（零业务调度改动）；完成判据：`cargo test -p auriga-control-plane --locked`、`cargo test -p auriga-host --test workspace_dependency_rules --locked` 与 `$env:CARGO_BUILD_JOBS="2"; npm run check:rust` 全绿通过。

## 2. 集成验收与交付检视

- [ ] 2.1 `WP2` 锁定本地分支干净集成 `commit SHA`，委派不继承开发对话的独立 `tester` 与独立 `reviewer` 并行完成集成验收与交付检视（`PROT-041`、`PROT-042`、`PROT-043`）；完成判据：必需用例全部通过、`Code Review` 两道门禁均标为 `passed` 且精简摘要回填至 `plan.md`。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一纯文档本地提交内完成收尾（严禁裸跑 `openspec archive` CLI，本节保持普通列表）：① 将增量规格合并至 `openspec/specs/client-protocol/spec.md`（保留标准结构，无增量头或断链）；② 回填 `plan.md`/`tasks.md` 并将 `openspec/changes/contract-p3-c1-421/` 移至 `openspec/changes/archive/2026-12-09-contract-p3-c1-421/`（检查并补齐变更内外部相对链接层级）；③ 按单一主归属将 `PROT-041`、`PROT-042`、`PROT-043` 合入 `testing/suites/client-protocol/tests.md`，同步更新 `Stable IDs`、按日期升序追加 `Source definitions` 与四列 `## 需求关联` 表；④ 运行 `npm run check:spec` 与 `git diff --check` 确保全绿。
