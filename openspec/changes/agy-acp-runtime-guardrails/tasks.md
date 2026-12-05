# Tasks

## 1. 实现工作包

- [x] 1.1 WP1 扩展 `crates/contract` 风控错误分类、熔断与部署建议枚举、`HostDoctorSummary` 明细及三条仅本机管理指令（`harness_config_list` / `harness_config_update` / `harness_circuit_reset`），更新 `wire_samples.json` 与 `ts-rs` 绑定，并在 `@auriga/contract-client` 导出与补充正/负向强类型测试；完成判据：`cargo test -p auriga-contract --locked`、`cargo test -p auriga-contract ts_bindings --locked` 与 `npm --prefix clients run check:static` 全绿。
- [x] 1.2 WP2 扩展 `crates/control-plane` 的 `HarnessPort`、`command_durability` 与 `ControlPlaneApp` 授权路由（仅放行 `LocalOwner`/`LocalAdmin`，拒绝 `RemoteClient`/`RemoteNotifier`），并在 `SessionHub` 与外部会话编排入口接入熔断前置短路；完成判据：`cargo test -p auriga-control-plane --locked` 全绿且维持零依赖 `auriga-transcript`/`auriga-harness-driver`。
- [x] 1.3 WP3 落地 `crates/harness-driver` 脱敏风控错误识别与 `agy` 夹具测试，在 `crates/host` 新增 `harness_guardrails.rs`（`data_dir/harness-config.json` 原子存储、`HarnessCircuitBreaker`、`HarnessConcurrencyGate`、`ReadOnlySingleflight`、BYOK 部署建议）并在 `HostHarnessAdapter` 接入内置 `agy` 探测、环境净化、零凭证触碰、并发上限、Singleflight、熔断器与子代理深度/速率限制；完成判据：`cargo test -p auriga-harness-driver --locked` 与 `cargo test -p auriga-host --lib --locked` 全绿。
- [x] 1.4 WP4 在 `crates/host/src/runtime.rs` 与 `crates/host/src/bin/auri.rs` 串联 `HostHarnessAdapter` 数据目录/停机取消、扩展 `host_doctor` 与 `auri doctor`（默认探测 `codex`/`pi`/`agy`、支持 `--probe-acp` 熔断跳过与环境合规提示），新增 `crates/host/tests/agy_acp_guardrails.rs` 集成测试与 `headless_session_loop.rs` 预留 `daem_022_real_agy_acp_e2e` 探针；完成判据：`cargo test -p auriga-host --test agy_acp_guardrails --locked` 与 `cargo test -p auriga-host --test workspace_dependency_rules --locked` 全绿。
- [x] 1.5 WP5 在 `clients/apps/desktop-workbench` 为新建会话、外部原生会话与 presets 接入 `Antigravity (agy)`，在 `HostOpsPanel` 新增本地 Harness 配置与风控护栏卡片、扩展 `HostDoctorSummary` 展示、熔断告警横幅与手动重置交互，补齐 `mock-transport.ts`、Vitest 单测与 Playwright `chromium`/`webkit` 双内核回归；完成判据：`npm --prefix clients run check` 与 `npm run check` 全绿，且保持 `tasks.md` 2.1 未勾选并提交干净受测集成 `commit SHA`。

## 2. 集成验收与交付门禁

- [ ] 2.1 WP5 锁定受测集成 `commit SHA` 后交由独立 `tester` 与独立 `reviewer` 并行完成交付验收与 `[Lens-Platform | Lens-Contract | Lens-Security | Lens-Frontend]` 检视；完成判据：全部可执行用例（`ACP-026`..`ACP-028`、`PROT-018`..`PROT-019`、`DAEM-021`、`WKBN-014`）通过、缺环境 `DAEM-022` 如实记 `not-run`、有效阻断项完成收敛闭环且结果摘要回填 `plan.md`。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（本节保持普通列表，严禁使用 `- [ ]` 或 `- [x]`）：① 同步增量规范至 `openspec/specs/<capability>/spec.md` → ② 移动变更目录至 `openspec/changes/archive/2026-12-05-agy-acp-runtime-guardrails/` 并修正相对链接层级与 `README.md` 引用 → ③ 合并新增用例至主归属 `testing/suites/<capability>/tests.md` 并更新四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 校验全绿。
