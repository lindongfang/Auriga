# Plan

## Execution Model

- 执行：主执行者统筹，按 `WP1 -> WP2 -> WP3` 在独立 worktree 分支 `feat/codex-app-server-driver` 串行落位，完成子包单测与文档闭环后，提交干净的受测集成 `commit SHA` 交接给独立 `tester` 与独立 `reviewer`。
- 隔离：`tests.md` 已由不参与编码的独立 `tester` 子会话起草；主执行者（独立于 `tests.md` 起草会话）担任 `coder` 实施开发；正式集成交付门禁交由不继承开发对话的独立 `tester` 与独立 `reviewer` 并行验收与检视。
- 门禁：只设两道独立门禁——① 编码前（`node testing/suites/verify-suite.mjs --change codex-app-server-driver` 与 `npm run check:spec` 通过后，由独立 `reviewer` 按绑定 `[Lens-*]` 靶点审阅 6 份产物并完成受控两步收敛后标 `passed`）；② 集成交付（绑定受测集成 `commit SHA` 执行验收与靶向收敛检视）。

## Parallel Assessment

- `WP1`（`crates/harness-driver`）定义 `CodexAppServerCodec` 与 `CodexAppServerConnection` 的公开类型；`WP2`（`crates/host` 适配层）直接消费 `WP1` 导出接口，且 `WP3` 集成测试依赖于 `WP1` + `WP2` 闭环后的端到端行为。
- 三个工作包均在同一本地 worktree 推进，存在强编译依赖与集成验证耦合，故按 `WP1 -> WP2 -> WP3` 串行推进并依次执行定向检查，避免无意义的重复源码复制与冷编译开销。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 在 `auriga-harness-driver` 落地 L2 `codex_app_server` 引擎：无帧头 JSONL 分帧、双阶段握手、防御性 `serde` 模型、`thread/*` 与 `turn/*` 协议客户端、`-32601` 与风控脱敏、反向四态审批与 `serverRequest/resolved`（`ACP-031`） | none | coder | `crates/harness-driver/src/engines/codex_app_server/`, `crates/harness-driver/src/engines/mod.rs`, `crates/harness-driver/src/lib.rs` | `codex_app_server` 模块与全部协议/传输/容错/脱敏单元测试 | `cargo test -p auriga-harness-driver --locked` |
| WP2 | 在 `auriga-host` 落地 L3 `CodexAppServerBackend`、只读短 TTL 池、`codex-thread:` 编解码、双轨静态选路与零静默回退、`collabAgentToolCall` 多路泵、无损 `turn/interrupt` 与 `image`/`localImage` 安全附件透传（`ACP-032`, `ACP-033`, `ACP-034`, `ACP-035`） | WP1 | coder | `crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs`, `crates/host/src/harness_adapter/drivers/mod.rs`, `crates/host/src/harness_adapter/mod.rs`, `crates/host/src/harness_adapter/blob_bridge.rs`, `crates/host/src/runtime.rs`, `docs/architecture/modules.md` | `CodexAppServerBackend`、双轨静态选路、安全附件守卫与宿主默认装配及对应单元测试 | `cargo test -p auriga-host --lib --locked` |
| WP3 | 新增确定性 Mock `codex app-server` 集成测试与本机真实 `codex app-server --stdio` L6 探针，跑通全量工作区测试与依赖门禁（`ACP-031`..`ACP-035` + `ACP-001`..`ACP-030` 回归） | WP1, WP2 | coder | `crates/host/tests/codex_app_server_interop.rs`, `crates/host/Cargo.toml` | 集成测试套件（含跨平台内置 Mock 桩与独立 `#[ignore]` L6 探针）及全量检查证据 | `cargo test -p auriga-host --test codex_app_server_interop --locked; cargo test -p auriga-host --test codex_acp_interop --locked; cargo test -p auriga-host --test workspace_dependency_rules --locked` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 下层 `auriga-harness-driver` 协议引擎无上层工作区反向依赖，先确立 L2 类型边界 | `cargo test -p auriga-harness-driver --locked` |
| 2 | WP2 | `auriga-host` 消费 `WP1` 导出类型实现 L3 后端与双轨选路，同步确认不破坏既有 ACP 测试 | `cargo test -p auriga-host --lib --locked; cargo test -p auriga-host --test codex_acp_interop --locked` |
| 3 | WP3 | 补齐全链路 Mock 集成用例、L6 探针并做全工作区静态与回归收口 | `cargo fmt --all -- --check; cargo clippy --workspace --all-targets -- -D warnings; cargo test --workspace --locked` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change codex-app-server-driver` & `npm run check:spec`（worktree 根） | 6 产物结构、四列需求映射 100% 覆盖、ID 唯一性及链接合法性全部通过 |
| PV2 | `cargo test -p auriga-harness-driver --locked`（worktree 根） | 覆盖 `ACP-031` 单元与跨进程测试，全部通过且无新警告 |
| PV3 | `cargo test -p auriga-host --test workspace_dependency_rules --locked` & `cargo test -p auriga-host --test codex_acp_interop --locked` & `cargo test -p auriga-host --test codex_app_server_interop --locked`（worktree 根） | 覆盖 `ACP-031`..`ACP-035` 与 `ACP-001`..`ACP-030` 长期回归、7-Crate 单向依赖与零新依赖校验，全部通过 |
| PV4 | `cargo fmt --all -- --check` & `cargo clippy --workspace --all-targets -- -D warnings` & `cargo test --workspace --locked`（worktree 根） | 全工作区编译、格式、Lint 与单元测试全绿 |
| PV5 | `cargo test -p auriga-host --locked --test codex_app_server_interop -- --ignored acp_035_real_codex_app_server`（worktree 根） | 覆盖 `ACP-035` 本机真实 `codex app-server --stdio` L6 探针（按环境实际前提分别执行或准确记 `not-run`） |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（方案与用例靶向审阅） | 独立 `reviewer` 子会话（不继承开发与 `tests.md` 起草对话） | `[Lens-Platform]`（三平台无 Shell 拉起/回收与 Windows 临时只读文件锁清理）、`[Lens-Contract]`（省略 `jsonrpc` 线格式、防御性 `serde` 与实测 `codex-cli 0.172.0` Schema 对齐、`codex-thread:` 隔离与零 `auriga-contract` 改动）、`[Lens-Security]`（四态审批归属、`response_committed`、附件 `session_blob_refs` 校验、主动载荷防伪装与脱敏） | `verify-suite.mjs --change codex-app-server-driver` 与 `npm run check:spec` 通过且无未闭环 `blocker`/`major` | passed | R1 -> R2 (clean-pass)：R1 检出 1 blocker（`R1-Contract-01`）与 2 major（`R1-Contract-02`, `R1-Platform-01`）及 3 minor 并于 `design.md` 修复且经 R1 销单；R2 冷启动收敛审 0 findings 通过 |
| 集成交付门禁（绑定受测集成 `commit SHA`） | 独立 `reviewer` 子会话（不继承开发对话） | `[Lens-Platform]`、`[Lens-Contract]`、`[Lens-Security]`，核查 `git diff 188bb0bb..<tested-sha>`、看门狗/软取消并发与进程组回收、临时 `localImage` 清理、Red Check 证据及 `ACP-031`..`ACP-035` 断言防假阳性 | 全部有效高危问题达成两步收敛闭环且 `Verification Results` 与实际产出一致 | pending | 待受测集成 `commit SHA` 锁定后执行 |

## Main E2E

```yaml
mode: required
```

端到端验收覆盖两层：
1. **自动化端到端（`L5`，Mock 子进程）**：在隔离临时 `--data-dir`、`--log-dir`、独立 `blobs_dir` 与工作区下启动完整 `HeadlessHost` -> `ControlPlaneApp` -> `SessionActor` -> `HostHarnessAdapter` -> `CodexAppServerBackend` -> `CodexAppServerConnection` -> 真实跨进程 Mock `codex app-server` 子进程，验证握手、列举、无重放预览、新建/恢复、流式回合、看门狗、`turn/interrupt` 保活与宽限强杀、四态审批、`collabAgentToolCall` 子树、小图 `image`/大图受控临时 `localImage` 清理、双轨静态选路与 `HeadlessHost::shutdown()` 全进程归零。
2. **本机真实端到端探针（`L6`，真实 `codex app-server --stdio`）**：在隔离临时目录与 `keyvault_prefer_hardware = false` 下直接拉起本机 `codex app-server --stdio` 执行生命周期与（如凭据就绪）模型回合探针，停机后核验进程表无残留且日志脱敏。

## Risks

- **Windows 临时 `localImage` 只读文件删除竞争** → 在写入临时副本并设为只读后立即关闭宿主侧文件句柄；`shutdown()` 清理阶段先确保受管子进程组彻底回收退出，再取消只读属性并删除临时文件与独占目录（同时在 `Drop` 中做尽力兜底清理）。
- **既有 `"codex"` ACP 集成测试流量误抢占** → `DriverTrack::Auto` 选路显式检查：仅配置了标准 ACP 命令而未配置原生命令时静态定轨 `StandardAcp`，保护 `codex_acp_interop.rs` 100% 零回归。
- **本机 `codex` CLI 版本或在线模型凭据差异** → 防御性 `serde` 放行未知字段/变体；真实 L6 探针拆分为生命周期与认证模型回合两项独立 `#[ignore]` 探针，缺凭据时显式阻断假阳性并如实记 `not-run`。

## Handoff

- 交接仓库与分支：`D:\Project\Auriga\.worktrees\codex-app-server-driver`（本地分支 `feat/codex-app-server-driver`，基线 `188bb0bb`，严禁推送远端或触碰主仓 `main`）。
- 交接规则：`AGENTS.md`、`openspec/config.yaml`、`openspec/role/{tester,reviewer}.md`、变更目录 `openspec/changes/codex-app-server-driver/` 及详细日志输出目录 `testing/runs/codex-app-server-driver/`（`l6-probe.log` 与 `workspace-checks.log`，被 `.gitignore` 忽略）。
- 变更边界：Phase 2A 无感换芯，仅覆盖 `auriga-harness-driver`（`codex_app_server` 模块）、`auriga-host`（`CodexAppServerBackend`、附件桥接与双轨静态选路、集成测试与模拟桩）与 `docs/architecture/modules.md`；`auriga-contract`、前端 `clients/`、工作区其余 Crate 与根目录依赖清单零改动。
- 受测集成 `commit SHA`：`HEAD` 已准备锁入本地受测提交（`1.1..1.4` 勾选、`2.1` 留待独立门禁通过后由纯文档提交收尾）。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1-Contract-01 | R1 pre-code reviewer | blocker | pre-code | `design.md` D1.2 使用 `#[serde(flatten)]` + `Box<RawValue>`，在 `serde_json` 未启用 `arbitrary_precision` 下会破坏原始词法并失败 | pre-code | closed | R1 已复核 `design.md` D1.2 改用显式 `Visitor::visit_map` + `SerializeMap` 并关闭 |
| R1-Contract-02 | R1 pre-code reviewer | major | pre-code | `design.md` D3.2 透传裸 `senderThreadId` 无法与 `codex-thread:` 前缀 `native_session_id` 归一化匹配，且缺 `senderThreadId` 归属校验 | pre-code | closed | R1 已复核 `design.md` D3.2 补齐前缀对齐与源归属校验并关闭 |
| R1-Platform-01 | R1 pre-code reviewer | major | pre-code | `design.md` D4 缺只读先解属性、绑定进程组回收后清理、防同 `blob_id` 只读覆盖冲突与独立 `turn/start` 帧预算约束 | pre-code | closed | R1 已复核 `design.md` D4 补齐单调命名、流式复制与回收后清理契约并关闭 |

## Verification Results

- 受测版本：待锁定
- 执行者与环境：待执行
- 验证命令及退出码：待执行

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| ACP-031 | pending | - | not-run | 待实现与独立验收 |
| ACP-032 | pending | - | not-run | 待实现与独立验收 |
| ACP-033 | pending | - | not-run | 待实现与独立验收 |
| ACP-034 | pending | - | not-run | 待实现与独立验收 |
| ACP-035 | pending | - | not-run | 待实现与独立验收 |

- 未执行项与已知限制：待实测记录
- 问题关闭依据：none
