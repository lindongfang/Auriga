# Tasks

## 1. 共享守护核心重构与跨工作区并发验证

- [x] 1.1 WP1 重构 `crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs`：引入 `SharedCodexDaemon`、`SharedDaemonInstance`、`DaemonOpLease` 与中立空目录隔离；物理移除 `CodexReadWarmer`（保留最小外部兼容签名）；将 `start_session`、`resume_session` 与 6 类一元 RPC 全量接入 `CodexMultiplexClient`；实现 `-c thread_unload_delay_secs=5` 默认参数注入、`shutdown()` 内 `unregister() -> thread/unsubscribe` 卸载、软取消隔离（`Draining` + 条件强杀）、双代平滑换血、空闲崩溃无感静默恢复与停机全代归零；完成判据：`codex_app_server_backend` 单元测试与 `cargo clippy -p auriga-host --all-targets --locked -- -D warnings` 零告警通过。
- [x] 1.2 WP2 升级 `crates/host/tests/mock_codex_app_server.rs`（递增 `threadId`、并发多线程模式、`thread/unsubscribe`、元信息与崩溃模拟），扩展 `crates/host/tests/codex_app_server_interop.rs`（修订 `ACP-035`/`ACP-036`，新增 `ACP-050`–`ACP-053`）并适配 `crates/host/tests/git_worktree_isolation.rs` 共享守护存活下 Worktree 秒删断言；完成关键不变量 Red Check 验证、确保 `cargo test --workspace --locked`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --all --check`、`workspace_dependency_rules` 与 `npm run check:spec` 全绿，核对 `git status` 零越界修改并提交受测集成 `commit SHA`（保持 `2.1` 为 `- [ ]`）。

## 2. 集成验收与交付检视

- [x] 2.1 WP3 基于受测集成 `commit SHA`，委派不继承开发对话的独立 `tester`（执行 `tests.md` 全部必需用例及本机就绪 L6 探针并将原始日志存入 `testing/runs/codex-shared-daemon-ha02/`）与独立 `reviewer`（按绑定 `[Lens-*]` 执行两步收敛交付检视），回填 `plan.md` `Verification Results` 与 `Code Review` 状态为 `passed`；完成判据：全部必需用例通过、L6 探针按真实前提如实执行或记 `not-run`、所有有效高危问题闭环。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（严禁裸跑 `openspec archive` CLI，且未获授权不自动推送远端）：① 将 `specs/acp-driver/spec.md` 合并至 `openspec/specs/acp-driver/spec.md` → ② 将变更目录移至 `openspec/changes/archive/YYYY-MM-DD-codex-shared-daemon-ha02/` 并补齐相对链接层级 → ③ 将新增/修订用例合入 `testing/suites/acp-driver/tests.md` 并更新 `Stable IDs`、`Source definitions` 与四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 与适用检查确认全绿并提交本地归档 commit。
