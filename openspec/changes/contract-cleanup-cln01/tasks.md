# Tasks

## 1. 契约净身、控制面/宿主清理、工作台对接与规范沉淀

- [x] 1.1 WP1 物理移除 `crates/contract` 中 `SessionPrewarm`、`HostConcurrencyUpdate`、`HarnessCircuitReset`、并发上限常量/字段、风控熔断枚举、`HarnessCircuitOpen` 及 `guardrailNotice`，重新生成零漂移 `contract.ts`、`auriga-protocol.v1.schema.json` 与 `wire_samples.json` 并更新 `clients/tests/contract-types.test.ts`（含 41 变体与负向类型断言）；完成判据：`AURIGA_UPDATE_*` 清除后 `cargo test -p auriga-contract --locked` 与前端类型检查全部通过。
- [x] 1.2 WP2 物理清理 `crates/control-plane`（`ports/harness.rs`、`app/mod.rs`、`domain/ops.rs`、`domain/session_hub.rs` 及对应测试）与 `crates/host`（`probe_harness.rs`、`harness_guardrails.rs`、`harness_adapter/*`、`runtime.rs`、`bin/auri.rs` 及集成测试）废弃死代码与旧读池兼容签名，保留 `LoginEnvProvider::spawn_prewarm` 与旧 `harness-config.json` 宽容读取；完成判据：`npm run check:rust` 与 `cargo deny --all-features --locked check` 退出码为 `0`。
- [x] 1.3 WP3 清理 `mock-transport.ts`、`SettingsCenterPreview.tsx`、`ComposerPreview.tsx`、`ops-helpers.ts` 废弃分支，实现 `resolveInitialPermissionModeForHarness`、`NewSessionModal` 能力驱动模型/权限选择器及 `DesktopWorkbenchApp` 对 `session_create.{model, permissionMode}` 透传（维持 `useWorktree` 默认 `false`），同步更新 Vitest 与 Playwright 测试；完成判据：`npm run check`（含 `chromium` + `webkit` 双内核全量 E2E 与静态守卫）退出码为 `0`。
- [x] 1.4 WP4 在 `docs/architecture/decisions.md` 登记 `ADR-0026`（状态标为 `已实现`）并在 `ADR-0023` 顶部追加修订指向，同步更新 `docs/architecture/{overview.md, modules.md, frontend.md, protocol.md}`、`README.md` 与全仓废弃符号零残留核查；完成判据：`npm run check:spec` 通过且全仓废弃符号检索无死代码残留。

## 2. 集成验收与交付检视

- [ ] 2.1 WP5 锁定 `refactor/cln01-contract-cleanup` 本地分支干净受测集成 `commit SHA`，交独立 `tester` 与 `reviewer` 并行完成验收、靶向检视与两步收敛闭环；完成判据：必需用例通过、阻断问题清零且摘要回填 `plan.md`。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（严禁裸跑 `openspec archive` CLI，本节保持普通无序列表）：① 同步 6 份增量规范至 `openspec/specs/<capability>/spec.md` → ② 将变更目录移至 `openspec/changes/archive/2026-12-07-contract-cleanup-cln01/` 并补齐相对链接层级 → ③ 将新增/修订用例合并至对应主归属 `testing/suites/<capability>/tests.md` 并更新四列 `## 需求关联` 表、清理已移除需求映射 → ④ 运行 `npm run check:spec` 全绿并确认纯文档归档提交零产品/测试代码差异。
