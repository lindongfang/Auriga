# Tasks

## 1. 跨驱动模型与权限模式能力上报及运行期切换实现

- [x] 1.1 WP1 扩展 `crates/harness-driver` Codex 原生轨（`CodexSandboxPolicy`、`TurnStartParams`/`ThreadStartParams` 字段、`model/list`）与标准 ACP 轨（`AcpDiscoveredSessionConfig` 只读提取、`session/set_mode`/`session/set_model`）协议模型与连接方法；完成判据：`cargo test -p auriga-harness-driver --locked` 全绿且 `extra` 零丢失、`-32601` 精确映射 `CapabilityUnsupported`。
- [x] 1.2 WP2 扩展 `OpenedHarnessSession` 窄端口、`HarnessDriverBackend::capabilities_for` 与 `PermittedSessionHandle::set_session_config` 转发，在 `crates/host` 实现 `codex`、`agy`、`pi` 分轨道能力填充、缓存驱逐与运行期策略透传并补充跨驱动集成测试；完成判据：`cargo test -p auriga-host --test codex_app_server_interop --test agy_acp_guardrails --test m2_subagent_pi_e2e --test workspace_dependency_rules --locked` 全绿（覆盖 `ACP-042`/`ACP-043`）且零 BYO-CLI 凭据触碰。
- [x] 1.3 WP3 新建 `crates/control-plane/src/domain/session_config.rs` 校验辅助模块，打通 `SessionActor` 串行配置更新、冷重连自动同步与 `WatchTopic::SessionsSummary` 广播，替换 `ControlPlaneApp::session_config_update` 占位并更新/补充测试；完成判据：零 `clients/*` 与 `crates/contract` 改动，`cargo test --workspace --locked`、`cargo clippy --workspace --all-targets --locked -- -D warnings` 与 `cargo fmt --all -- --check` 全部通过（覆盖 `SESS-029`/`SESS-030`/`PROT-036`）。

## 2. 集成验收与交付检视

- [ ] 2.1 WP4 固定本地分支 `feat/b03-model-permission-switch` 干净集成 `commit SHA`，由独立 `tester` 与独立 `reviewer` 并行完成 `ACP-042`–`ACP-044`、`SESS-029`–`SESS-030`、`PROT-036` 验收及 `[Lens-Contract]`/`[Lens-Security]`/`[Lens-Platform]` 靶向检视；完成判据：全部阻断问题闭环、真实测试结果写入 `plan.md`、编码前与集成门禁均标 `passed`。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（本节保持普通列表，严禁使用 `- [ ]` 或 `- [x]`）：① 同步增量规范至 `openspec/specs/acp-driver/spec.md`、`openspec/specs/session-execution/spec.md` 与 `openspec/specs/client-protocol/spec.md` → ② 移动变更目录至 `openspec/changes/archive/2026-12-06-driver-model-permission-switch/` 并修正相对链接层级 → ③ 将 `ACP-042`–`ACP-044`、`SESS-029`–`SESS-030`、`PROT-036` 合入对应主能力 `testing/suites/<capability>/tests.md` 并更新四列 `## 需求关联` 表及清理不再适用的旧场景映射 → ④ 核查 `docs/governance/pitfalls.md` 并运行 `npm run check:spec` 校验全绿。
