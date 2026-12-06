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
| 集成交付门禁（受测集成 `commit SHA`） | 独立 `reviewer`（`b03-reviewer`，不继承开发对话） | `[Lens-Contract]` `[Lens-Security]` `[Lens-Platform]`：核查最终 `git diff`（零 `clients/*`/`crates/contract` 改动）、`PermittedSessionHandle` 转发、冷重连状态同步、驱动失败无脏写、BYO-CLI 无密钥泄漏与真实测试断言 | 全部有效高危问题完成 R1/R2 闭环闭单且与独立 `tester` 共享同一干净 `commit SHA` | passed | `fbfe893295cc886260ace74cdc1f6ae42844d9e0`：`PASSED (0 blocking / 0 major)`；三大靶向视角直读核验全通过 |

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

- 归档同步：所有开发、测试与独立门禁均在隔离 worktree `d:\Project\Auriga\.worktrees\b03-model-permission-switch`（分支 `feat/b03-model-permission-switch`，集成基线 `fbfe893295cc886260ace74cdc1f6ae42844d9e0`）完成闭环，现按四步原子归档收尾（不推送远端）。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1-001 | R1 pre-code reviewer | major | pre-code | `SessionActor` 空闲卸载（`TryIdleShutdown` / `unload_session`）销毁 `ActorContext` 与 `live_summaries`，导致已选配置在冷/重连前丢失 | pre-code | closed | R1 已复核 `design.md` §3.2–3.3 与 `tests.md` `SESS-030` 并确认关闭 |
| R1-002 | R1 pre-code reviewer | major | pre-code | `ensure_harness_ready()` 建连后初始值覆盖优先级与配置同步失败清理不变量未定义 | pre-code | closed | R1 已复核 `design.md` §3.2 与 `tests.md` `SESS-030` 并确认关闭 |
| R1-003 | R1 pre-code reviewer | minor | pre-code | `model/list` 短超时联动 `shutdown_token`、`AcpHarnessSessionHandle` 携带 `harness_id`/`circuit_breaker`、`CodexModelEntry` 兼容 `id`/`model` | pre-code | closed | R1 已复核 `design.md` §2.3–2.4 并确认关闭 |
| R2-001 | R2 clean-pass reviewer | major | pre-code | `ensure_harness_ready()` 在调用 `set_session_config` 前先回填了 `opened.initial_*`，将对未配置会话与单维度冷探测误发 `set_session_config` | pre-code | closed | R2 同会话已复核 `design.md` §3.2–3.3 与 `tests.md` `SESS-030` 并确认关闭 |

## Verification Results

- 受测版本：`fbfe893295cc886260ace74cdc1f6ae42844d9e0`
- 执行者与环境：独立 `tester`（`b03-tester`）于 Windows PowerShell 5.1，`CARGO_TARGET_DIR = d:\Project\Auriga\.target-wt\b03`（原始日志：`testing/runs/driver-model-permission-switch/integration-run.md`）
- 验证命令及退出码：
  - `cargo test -p auriga-harness-driver --locked`：退出码 `0`（`29 passed; 0 failed; 0 ignored`）
  - `cargo test -p auriga-control-plane --locked`：退出码 `0`（`67 unit + 14 doctests passed; 0 failed`）
  - `cargo test -p auriga-contract --locked`：退出码 `0`（`32 passed; 0 failed; 0 ignored`）
  - `cargo test -p auriga-host --test driver_model_permission_switch --locked`：退出码 `0`（`2 passed; 0 failed; 3 ignored`）
  - `cargo test -p auriga-host --test workspace_dependency_rules --locked`：退出码 `0`（`8 passed; 0 failed; 0 ignored`）
  - `cargo test --workspace --locked`：退出码 `0`（`352 passed; 0 failed; 16 ignored`）
  - `cargo clippy --workspace --all-targets --locked -- -D warnings`：退出码 `0`
  - `cargo fmt --all -- --check`：退出码 `0`
  - `npm run check:spec`：退出码 `0`
  - L6 实机探针（`-- --ignored --nocapture`）：`codex` 退出码 `0`（`6.79s`）；`agy` 退出码 `0`（`0.18s`，仅握手与冷态能力）；`pi` `not-run`

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| ACP-042 | independent `b03-tester` | `fbfe893295cc886260ace74cdc1f6ae42844d9e0` | passed | `auriga-harness-driver`(29)、`acp_042_...` 与 `workspace_dependency_rules`(8) 全绿，诱饵环境变量与 `extra` 保真核验通过 |
| ACP-043 | independent `b03-tester` | `fbfe893295cc886260ace74cdc1f6ae42844d9e0` | passed | `acp_043_and_sess_026_...` 与驱动单测实测通过，涵盖 `session/set_mode`/`set_model`、`-32601` 及 Codex 三档 `turn/start` 线格式 |
| ACP-044 | independent `b03-tester` | `fbfe893295cc886260ace74cdc1f6ae42844d9e0` | partial (`codex` passed; `agy` handshake passed; `pi` not-run) | `codex` 实测 `model/list` + 只读回合 + `capabilities` 全绿；`agy` 实测 stdio `initialize` + 冷态 `capabilities`（探针未覆 `session/new` 及回合）；`pi` 因本机仅支持 `--mode rpc` 缺 stdio ACP CLI 记为 `not-run` |
| SESS-029 | independent `b03-tester` | `fbfe893295cc886260ace74cdc1f6ae42844d9e0` | passed | 分层门禁、RBAC 零驱动调用、语法/能力校验及 `Persistent` 幂等重放/冲突测试全绿（`SESS-025` 因 `main` 合入 `B-01` 与 `B-04` 顺延为 `SESS-029`） |
| SESS-030 | independent `b03-tester` | `fbfe893295cc886260ace74cdc1f6ae42844d9e0` | passed | 失败零脏写、`WatchTopic::SessionsSummary` 广播、`idle_reclaim_override` 卸载保持、重连同步失败回收与未配置 ACP 防误发全部通过（顺延为 `SESS-030`） |
| PROT-036 | independent `b03-tester` | `fbfe893295cc886260ace74cdc1f6ae42844d9e0` | passed | 契约回归、控制面双边界及 `git diff` 零 `clients/*` / `crates/contract` / SQLite Schema 变动核查全通过（`PROT-033` 因 `main` 合入 `C-02` 顺延为 `PROT-036`） |

- 未执行项与已知限制：`ACP-044` 中 `pi` 侧因本机无 stdio ACP 适配器且 `AURIGA_PI_ACP_CMD` 未配置而如实记为 `not-run`；`acp_044_real_agy_acp_probe` 实机覆盖至 `initialize` 握手与冷态 `capabilities("agy")`，未测真实 `agy` `session/new` 及切换回合；独立 `reviewer` 工具集无命令执行权限，由独立 `tester` 实测输出补齐工作树干净度与编译/命令退出码证据。
- 问题关闭依据：pre-code `R1-001`–`R1-003` 与 `R2-001` 已全部核验关闭；集成审查 `fbfe893295cc886260ace74cdc1f6ae42844d9e0` 零阻塞零重大问题。
