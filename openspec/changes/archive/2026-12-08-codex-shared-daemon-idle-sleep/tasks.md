# Tasks

## 1. 全路由空置自动休眠核心实现与并发集成验证

- [x] 1.1 WP1 在 `crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs`、`crates/host/src/harness_adapter/mod.rs` 与 `crates/host/src/runtime.rs` 实现可配置空置休眠阈值（默认 `1800s`、环境变量 `AURIGA_CODEX_DAEMON_IDLE_SLEEP_SECS`、`0`/`None` 关闭及上界钳制）、`HostHarnessAdapter` 单实例配置透传、`InFlightOpGate::activity_epoch` 唤醒重置、`watch_active_idle_sleep` 弱引用后台监督及 `try_sleep_idle_active_instance` 零 TOCTOU 切入 `Draining` 回收；完成判据：`codex_app_server_backend` 单元测试与 `cargo clippy -p auriga-host --all-targets --locked -- -D warnings` 零告警通过。
- [x] 1.2 WP2 在 `crates/host/tests/codex_app_server_interop.rs`（及按需兼容扩展 `crates/host/tests/mock_codex_app_server.rs`）落地 `ACP-055` 集成测试，覆盖多会话卸载后自动休眠归零、活跃路由保活与一元 RPC 重置计时、休眠后历史会话透明 `thread/resume` 重拉起、空置到期临界高并发竞态零报错及 `0`/`None` 关闭边界；完成关键不变量 Red Check、`npm run check:spec`、`npm run check:rust` 与 `workspace_dependency_rules` 全绿验证，核对零越界修改后提交受测集成 `commit SHA`（保持 `2.1` 为 `- [ ]`）。

## 2. 集成验收与交付检视

- [x] 2.1 WP3 固定受测集成 `commit SHA`，委派不继承开发对话的独立 `tester`（执行 `tests.md` 全部必需用例与全工作区检查，日志写入 `testing/runs/codex-shared-daemon-idle-sleep/`）与独立 `reviewer`（按绑定 `[Lens-*]` 执行两步收敛交付检视），回填 `plan.md` `Verification Results` 与 `Code Review` 为 `passed`；完成判据：全部必需用例通过、零有效高危遗留。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（严禁裸跑 `openspec archive` CLI，且未获明确要求不自动推送远端）：① 将 `specs/acp-driver/spec.md` 增量合并至 `openspec/specs/acp-driver/spec.md` → ② 将变更目录移至 `openspec/changes/archive/YYYY-MM-DD-codex-shared-daemon-idle-sleep/` 并修正相对链接层级 → ③ 将新增用例正文合入 `testing/suites/acp-driver/tests.md` 并更新 `Stable IDs`、`Source definitions` 与四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 与适用检查确认全绿并提交纯文档归档 commit。
