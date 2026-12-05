# Tasks

## 1. WP1 跨端强类型预热契约与 TypeScript 同步

- [x] 1.1 WP1 在 `crates/contract/src/lib.rs` 与 `crates/contract/tests/fixtures/v1/wire_samples.json` 新增 `SessionPrewarmParams`、`SessionPrewarmResult`、`CommandPayload::SessionPrewarm` 与 `CommandResponse::SessionPrewarm` 及 `v1` 线上样本与编解码单测；完成判据：`cargo test -p auriga-contract --locked` 全部通过。
- [x] 1.2 WP1 刷新 `clients/packages/contract-client/src/generated/contract.ts` 并在 `clients/tests/contract-types.test.ts` 补充 `session_prewarm` 正负向（`// @ts-expect-error`）类型断言及 `ts_bindings` 零漂移校验；完成判据：`cargo test -p auriga-contract ts_bindings --locked` 与 `npm --prefix clients run check:static` 全绿且 `PROT-018` 达标。

## 2. WP2 控制面 `SessionPrewarm` 编排与空预热 `180s` 短 TTL 状态机

- [x] 2.1 WP2 在 `crates/control-plane/src/domain/ops.rs` 与 `crates/control-plane/src/app/mod.rs` 将 `CommandPayload::SessionPrewarm` 归类为 `CommandDurability::Ephemeral` 并实现 `SessionWriteToken` 鉴权与参数校验；在 `crates/control-plane/src/domain/session_hub.rs` 扩展 `SessionResourcePolicy`（`prewarm_idle_reclaim_seconds = 180`）、`ActorCommand::Prewarm` 与 `ActorContext` 空预热/标准阈值状态转换及 `ActorClosed` 重试，同步补齐 `crates/control-plane/src/{m2_tests.rs,tests.rs}` 与单向分层校验；完成判据：`cargo test -p auriga-control-plane --locked` 全绿且控制面层面满足 `SESS-019`。

## 3. WP3 宿主 `Short-TTL Read Warmer`、跨会话隔离与停机/驱逐闭环

- [x] 3.1 WP3 在 `crates/host/src/runtime.rs` 与 `crates/host/src/harness_adapter.rs` 为 `HeadlessHostConfig` 新增 `prewarm_idle_reclaim_override` 与 `external_read_warmer_ttl`（默认 `45s`），实现 `ExternalReadWarmer`（按规范化工作区与 Harness 键串行借用、借前排空、错误/超时/`-32601` 销毁、写接管/删除主动驱逐与 TTL 回收）、`PreviewScopeTracker` 跨会话作用域隔离及 `HeadlessHost::shutdown()` 五步停机排空，并补齐 `crates/host/tests/{m2_lifecycle_external_backup.rs,mock_acp_harness.rs}` 端到端集成测试；完成判据：`cargo test -p auriga-host --locked` 与 `cargo test -p auriga-host --test workspace_dependency_rules --locked` 全绿，覆盖 `SESS-016`（修订）、`SESS-019` 与 `SESS-013`–`SESS-018` 回归。

## 4. WP4 桌面工作台无阻塞后台预热接入与双内核验证

- [x] 4.1 WP4 在 `clients/apps/desktop-workbench/src/workbench/{ops-helpers.ts,DesktopWorkbenchApp.tsx,mock-transport.ts}` 提取纯逻辑预热防抖/权限/冷却判定并接入新建会话挂流后异步预热及冷会话主动聚焦/首字输入防抖预热（纯历史浏览与程序聚焦零触发、预热失败静默降级），同步在 `clients/tests/unit/workbench-ops-inspector.test.ts` 与 `clients/tests/e2e/desktop-workbench.spec.ts` 补充单测与 Playwright `chromium` + `webkit` 双内核验证；完成判据：`npm --prefix clients run check:static`、`npm --prefix clients run test:unit` 与 `npm --prefix clients run test:e2e` 全部通过（覆盖 `WKBN-014` 及 `WKBN-005`–`WKBN-007` 零退化）。

## 5. WP5 集成交付门禁与独立验收检视

- [x] 5.1 WP5 在开发任务（`1.1`–`4.1`）全部勾选并提交干净本地功能分支集成 `commit SHA` 后，交接独立 `tester` 与独立 `reviewer` 并行完成 `PROT-018`、`SESS-019`、`SESS-016`（修订）、`WKBN-014` 验收与 `R1`/`R2` 交付收敛检视；完成判据：全部必需测试与工程检查通过、有效高危问题闭环、精简摘要写入 `plan.md` `## Verification Results` 且 `## Code Review` 集成交付门禁标为 `passed`。

## Workflow follow-up

- 待 `WP5` 集成交付门禁通过并完成纯文档收尾后，按 `openspec/config.yaml` 归档原子四步在同一本地提交内收尾（本节严禁出现 checkbox）：① 将三份增量规格同步合并至 `openspec/specs/{client-protocol,session-execution,desktop-workbench}/spec.md` → ② 将变更目录移至 `openspec/changes/archive/YYYY-MM-DD-acp-prewarm-and-read-warmer/` 并修正内部相对链接层级 → ③ 按主归属将 `PROT-018` 合入 `testing/suites/client-protocol/tests.md`、`SESS-016`（修订）与 `SESS-019` 合入 `testing/suites/session-execution/tests.md`、`WKBN-014` 合入 `testing/suites/desktop-workbench/tests.md` 并同步更新 `Stable IDs`、`Source definitions` 与四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 确保全绿。
