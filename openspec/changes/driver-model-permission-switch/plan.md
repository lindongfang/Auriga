# Plan

## Execution Model

- 执行：主执行者统筹，`coder` 在独立 worktree（`d:\Project\Auriga\.worktrees\b03-model-permission-switch`、分支 `feat/b03-model-permission-switch`、隔离 `CARGO_TARGET_DIR = d:\Project\Auriga\.target-wt\b03`）按顺序实施 WP1 → WP2 → WP3 并完成子包自测闭环，不触碰主工作区未提交的前端改动；集成后锁定本地分支干净 Git `commit SHA`，交独立 `tester` 验收与独立 `reviewer` 检视。
- 隔离：`tester` 与 `reviewer` 均使用不继承 `coder` 开发对话的独立子会话。
- 门禁：只设两道独立门禁——① 编码前（`node testing/suites/verify-suite.mjs --change driver-model-permission-switch` 与 `npm run check:spec` 通过后，由独立 `reviewer` 按绑定 `[Lens-Contract]`、`[Lens-Security]`、`[Lens-Platform]` 靶点审阅 6 份产物并完成受控收敛）；② 集成交付（固定本地分支干净 `commit SHA`，由独立 `tester` 与 `reviewer` 并行验收与检视）。

## Parallel Assessment

- 本变更为强上下游契约衔接的 Rust 后端纵向打通：WP1（`crates/harness-driver` 协议扩展）是 WP2（`crates/host` 后端实现）的前置依赖，WP2 与控制面校验辅助模块可部分衔接但仍需围绕 `ports/harness.rs` 与 `SessionActor` 串行合入，因此按 WP1 → WP2 → WP3 严格串行推进、在同一隔离 worktree 顺序集成验证，避免接口漂移或重复构建。
- 与主工作区正在进行的 `#308`/`workbench-shell-f01` 前端工作包通过 git worktree 与零 `clients/*` 改动实现物理完全隔离；控制面校验逻辑抽至独立文件 `crates/control-plane/src/domain/session_config.rs`，减小 `session_hub.rs` 合并冲突面。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 扩展 Codex `TurnStartParams`/`ThreadStartParams`/`model/list` 与 ACP `modes`/`models` 只读提取及 `session/set_mode`/`session/set_model` | none | coder | `crates/harness-driver/src/engines/codex_app_server/protocol.rs`, `crates/harness-driver/src/engines/codex_app_server/connection.rs`, `crates/harness-driver/src/engines/codex_app_server/mod.rs`, `crates/harness-driver/src/engines/acp/protocol.rs`, `crates/harness-driver/src/engines/acp/connection.rs`, `crates/harness-driver/src/engines/acp/mod.rs`, `crates/harness-driver/src/lib.rs` | 驱动协议模型、RPC 封装与单元测试 | `cargo test -p auriga-harness-driver --locked` |
| WP2 | 扩展 `OpenedHarnessSession` 窄端口、`HarnessDriverBackend::capabilities_for`、`PermittedSessionHandle::set_session_config` 转发，实现 `codex`/`agy`/`pi` 分轨道能力填充与配置透传 | WP1 | coder | `crates/control-plane/src/ports/harness.rs`, `crates/host/src/harness_adapter/spi.rs`, `crates/host/src/harness_adapter/mod.rs`, `crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs`, `crates/host/src/harness_adapter/drivers/acp_backend.rs`, `crates/host/tests/` | 宿主分轨道后端实现、测试替身补齐与跨驱动集成测试（`ACP-042`、`ACP-043`、`ACP-044`） | `cargo test -p auriga-host --test codex_app_server_interop --test agy_acp_guardrails --test m2_subagent_pi_e2e --test workspace_dependency_rules --locked` |
| WP3 | 新增 `domain::session_config` 校验辅助模块、打通 `SessionActor` 串行配置更新/冷重连同步/`SessionsSummary` 广播，替换 `ControlPlaneApp::session_config_update` 占位保护并补充跨端单测与集成验证 | WP2 | coder | `crates/control-plane/src/domain/mod.rs`, `crates/control-plane/src/domain/session_config.rs`, `crates/control-plane/src/domain/session_hub.rs`, `crates/control-plane/src/app/mod.rs`, `crates/control-plane/src/tests.rs`, `crates/host/tests/` | 控制面校验/状态/广播实现、占位测试对齐与全链路验收测试（`SESS-029`、`SESS-030`、`PROT-036`） | `cargo test --workspace --locked`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo fmt --all -- --check` |
| WP4 | 锁定干净集成 `commit SHA`，完成独立 `tester` 验收与独立 `reviewer` 交付检视闭环，回填摘要并按规程归档 | WP3 | tester & reviewer | `openspec/changes/driver-model-permission-switch/`, `openspec/specs/`, `testing/suites/` | 独立门禁 `passed` 记录与原子四步归档提交 | `node testing/suites/verify-suite.mjs --change driver-model-permission-switch`、`npm run check:spec` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 下行驱动协议底座，供 `auriga-host` 消费 | `cargo test -p auriga-harness-driver --locked` |
| 2 | WP2 | 窄端口与宿主后端依赖 WP1 新增结构 | `cargo test -p auriga-host --test workspace_dependency_rules --locked` |
| 3 | WP3 | 控制面调用 `HarnessSessionHandle::set_session_config` 与消费 `OpenedHarnessSession` | `cargo test --workspace --locked`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo fmt --all -- --check` |
| 4 | WP4 | 基于同一受测 `commit SHA` 执行独立门禁并完成纯文档归档 | `npm run check:spec` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change driver-model-permission-switch` & `npm run check:spec`（worktree 根） | 变更 6 产物结构、ID 唯一性、`WP ↔ tasks` 双向绑定与四列 100% 覆盖全部通过 |
| PV2 | `cargo test -p auriga-harness-driver --locked`（worktree 根，设 `CARGO_TARGET_DIR`） | 覆盖 `ACP-042`/`ACP-043` 驱动线格式、`extra` 原样保留与 `-32601` 精确映射 |
| PV3 | `cargo test -p auriga-control-plane --locked`（worktree 根，设 `CARGO_TARGET_DIR`） | 覆盖 `SESS-029`/`SESS-030`/`PROT-036` 控制面权限矩阵、幂等、广播与兼容性 |
| PV4 | `cargo test --workspace --locked`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo fmt --all -- --check`（worktree 根，设 `CARGO_TARGET_DIR`） | 全仓编译、依赖门禁与跨驱动集成测试全绿；零 `clients/*` 与 `crates/contract` 改动 |
| PV5 | `cargo test -p auriga-host --locked --test codex_app_server_interop -- --ignored acp_044 --nocapture`（worktree 根，仅本机具备前提时执行） | 覆盖 `ACP-044` 真实 `codex app-server --stdio` 能力与策略探针；缺失 `agy`/`pi` 真实环境时对应子探针如实记 `not-run` |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（6 产物方案与用例靶向审阅） | 独立 `reviewer`（`b03-reviewer`，不继承编码对话） | `[Lens-Contract]` `[Lens-Security]` `[Lens-Platform]`：核对 Codex `turn/start` `sandboxPolicy`/`approvalPolicy` 实机线格式、ACP `extra` 无损保留、`-32601` 不静默降级、控制面 `SessionWriteToken` 鉴权与只读拦截、BYO-CLI 红线与零 `clients/*`/`crates/contract` 越界、测试防假阳性 | `verify-suite.mjs` 与 `npm run check:spec` 全绿，且独立审阅达到 R1/R2 收敛判据 | passed | `R1 -> R2 (clean-pass / R2-001 closed)`；`verify-suite.mjs` 与 `npm run check:spec` 全绿，`R1-001`–`R1-003` 与 `R2-001` 全部核验关闭 |
| 集成交付门禁（受测集成 `commit SHA`） | 独立 `reviewer`（不继承开发对话） | `[Lens-Contract]` `[Lens-Security]` `[Lens-Platform]`：核查最终 `git diff`（零 `clients/*`/`crates/contract` 改动）、`PermittedSessionHandle` 转发、冷重连状态同步、驱动失败无脏写、BYO-CLI 无密钥泄漏与真实测试断言 | 全部有效高危问题完成 R1/R2 闭环闭单且与独立 `tester` 共享同一干净 `commit SHA` | pending | 待集成交付后锁定 `commit SHA` 检视 |

## Main E2E

```yaml
mode: required
```

- 端到端入口：通过隔离临时 `--data-dir` 与无 Shell 受管进程拉起 `HeadlessHost` / `ControlPlaneApp` 全链路，在统一 `Hello` 握手与 `ConnectionGrant` 授权下，分别对接真实/Mock `codex`（原生轨）、模拟 `agy`（标准 ACP 轨，带 `modes`/`models`）与模拟 `pi`（标准 ACP 轨，无 `modes`）验证能力上报、`session_config_update`、`WatchTopic::SessionsSummary` 广播以及后续 `turn/start` / `session/set_mode` 真实线上透传（BYO-CLI 进程环境净化并回收受管进程组）。

## Risks

- 部分外部 ACP 服务端仅在 `session/new` / `session/resume` 响应返回 `modes` / `models`，导致会话首次建连前缓存为空；通过 `SessionActor` 按需建连发现并在维度确认不存在时精确返回 `CapabilityUnsupported` 缓解。
- `OpenedHarnessSession` 扩展字段需同步补齐现有测试桩构造点；通过集中核对所有构造点并保持既有默认值 `None` 避免行为偏差。
- 若同时修改 `model` 与 `permission_mode` 时在标准 ACP 轨发生部分不支持或失败，需保证 `SessionActor` 不将半成功结果写入生效状态或广播错误摘要，保持原子回滚语义。

## Handoff

- 开发工作全部在隔离 worktree `d:\Project\Auriga\.worktrees\b03-model-permission-switch`（分支 `feat/b03-model-permission-switch`）完成；待 WP1–WP3 开发任务勾 `- [x]` 且工作区干净后，锁定唯一集成 `commit SHA` 交独立 `tester` 与 `reviewer` 并行验收与检视。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1-001 | R1 pre-code reviewer | major | pre-code | `SessionActor` 空闲卸载（`TryIdleShutdown` / `unload_session`）销毁 `ActorContext` 与 `live_summaries`，导致已选配置在冷/重连前丢失 | pre-code | closed | R1 已复核 `design.md` §3.2–3.3 与 `tests.md` `SESS-030` 并确认关闭 |
| R1-002 | R1 pre-code reviewer | major | pre-code | `ensure_harness_ready()` 建连后初始值覆盖优先级与配置同步失败清理不变量未定义 | pre-code | closed | R1 已复核 `design.md` §3.2 与 `tests.md` `SESS-030` 并确认关闭 |
| R1-003 | R1 pre-code reviewer | minor | pre-code | `model/list` 短超时联动 `shutdown_token`、`AcpHarnessSessionHandle` 携带 `harness_id`/`circuit_breaker`、`CodexModelEntry` 兼容 `id`/`model` | pre-code | closed | R1 已复核 `design.md` §2.3–2.4 并确认关闭 |
| R2-001 | R2 clean-pass reviewer | major | pre-code | `ensure_harness_ready()` 在调用 `set_session_config` 前先回填了 `opened.initial_*`，将对未配置会话与单维度冷探测误发 `set_session_config` | pre-code | closed | R2 同会话已复核 `design.md` §3.2–3.3 与 `tests.md` `SESS-030` 并确认关闭 |

## Verification Results

- 受测版本：待锁定集成 `commit SHA`
- 执行者与环境：待执行（Windows PowerShell 5.1，`CARGO_TARGET_DIR = d:\Project\Auriga\.target-wt\b03`）
- 验证命令及退出码：待执行

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| ACP-042 | pending | - | pending | 待独立门禁执行 |
| ACP-043 | pending | - | pending | 待独立门禁执行 |
| ACP-044 | pending | - | pending | 待独立门禁执行 |
| SESS-029 | pending | - | pending | 待独立门禁执行 |
| SESS-030 | pending | - | pending | 待独立门禁执行 |
| PROT-036 | pending | - | pending | 待独立门禁执行 |

- 未执行项与已知限制：待实测记录
- 问题关闭依据：none
