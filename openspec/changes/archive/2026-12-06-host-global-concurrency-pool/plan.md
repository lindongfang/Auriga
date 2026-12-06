# Plan

## Execution Model

- 执行：主执行者统筹，`coder` 实施 `WP1..WP4` 并完成子包单测与工程门禁自测；`tests.md` 由不继承 `coder` 对话的独立 `tester` 起草，集成后由独立 `tester` 与独立 `reviewer` 针对同一干净受测 `commit SHA` 并行执行交付验收与靶向检视。
- 隔离：`tester` 与 `reviewer` 均不继承开发会话；因 `WP1..WP4` 按层强依赖且需依次合入同一功能分支 `feat/b02-global-concurrency-pool`，串行落地、零无效工作树复制。
- 门禁：只设两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change host-global-concurrency-pool` 与 `npm run check:spec` 通过后，独立 `reviewer` 按 `[Lens-Security] [Lens-Platform] [Lens-Contract]` 审阅 6 份产物并达成收敛判据，将编码前门禁标 `passed` 方可开始编码）；② 集成交付门禁（锁定本地分支单一干净 Git `commit SHA` 后并行验收与靶向收敛检视）。

## Parallel Assessment

- `WP1`（全局并发池门控与持久化存储）被 `WP2`（只读池许可绑定与 SPI）和 `WP3`（控制面热状态驱动与宿主编排）共同依赖，须最先完成；
- `WP2`（`read_pool.rs`、`spi.rs`、`acp_backend.rs`、`codex_app_server_backend.rs`）与 `WP3` 中控制面部分（`session_hub.rs`、`app/mod.rs`）写范围完全正交，在 `WP1` 冻结 `ConcurrencyPermit` / `PermitKind` / `PoolBlockReason` 接口后可依次或并行推进，再于 `WP3` 宿主门面（`harness_adapter/mod.rs`、`runtime.rs`）汇合；
- `WP4`（集成测试更新与增补、Red Check 与全量检查）依赖 `WP1..WP3` 全部合入后统一执行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 落地节点级全局并发进程池存储与单一共享状态双层漏斗门控（默认 `8`、`1..=16` 校验与原子持久化、`agy <= 3` 隐式防封号上限、按根会话树计费、`PermitKind` 升降级），保持 `enabled`/`custom_program`/Windows `.cmd` 硬拦截/二态熔断器/合规提示 | none | coder | `crates/host/src/harness_guardrails.rs` | 重构后的 `HarnessRuntimeStore`、`HarnessConcurrencyGate`、`ConcurrencyPermit`、`PermitKind`、`PoolBlockReason` 及对应单元测试 | `cargo test -p auriga-host --lib harness_guardrails --locked` |
| WP2 | 实现 `ShortTtlReadPool` LRU/定向驱逐、驱动 SPI 短期许可回调与只读驱逐契约、`ExternalReadWarmer`/`CodexReadWarmer` 的 `WarmCache` 全生命期许可绑定与无阻塞 `try_lock` 驱逐，以及 `agy` 只读直连短期许可对齐与 `CodexAppServerBackend::delete_native_session` 短连对齐（消除双倍占槽） | WP1 | coder | `crates/host/src/harness_adapter/read_pool.rs`, `crates/host/src/harness_adapter/spi.rs`, `crates/host/src/harness_adapter/drivers/acp_backend.rs`, `crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs` | `ShortTtlReadPool::{evict_lru, evict_oldest_matching}`、`DriverRuntimeConfig.short_lived_permit_acquirer`、`HarnessDriverBackend::evict_one_idle_read_cache`、`agy` 只读直连许可绑定、`CodexAppServerBackend::delete_native_session` 短连改造及两侧 `ReadWarmer` 绑定实现与单元测试 | `cargo test -p auriga-host --lib harness_adapter --locked` |
| WP3 | 落地控制面 `SessionHub` 闲置热状态索引与受串行复核保护的 `evict_one_idle_warm_session`（`PrewarmOnly` > `PromptActive` LRU，绝不误杀 `is_busy`）、`host_concurrency_update` 入口校验、宿主 `HostHarnessAdapter` 三级优先驱逐编排与 `runtime.rs` `Weak<ControlPlaneApp>` 绑定 | WP1, WP2 | coder | `crates/control-plane/src/domain/session_hub.rs`, `crates/control-plane/src/app/mod.rs`, `crates/host/src/harness_adapter/mod.rs`, `crates/host/src/runtime.rs` | 控制面闲置热会话驱逐、入口范围校验、宿主 `host_concurrency_status`/`update_host_concurrency` 实现、优先驱逐编排与 `runtime.rs` 装配接线 | `cargo test -p auriga-control-plane --locked` 与 `cargo test -p auriga-host --lib --locked` |
| WP4 | 更新并增补 `ACP-032`、`ACP-047`、`ACP-048` 自动化验收测试，执行核心不变量 Red Check，运行全量工作区格式化、Clippy、全测试与 `npm run check:spec`，确认零 `clients/*` 与零 `crates/contract` 改动 | WP1, WP2, WP3 | coder | `crates/host/tests/agy_acp_guardrails.rs`, `crates/control-plane/src/tests.rs` | 完整覆盖默认 `8`/`1..=16`/`agy <= 3`/多子代理单槽位/三级优先驱逐/跨驱动隔离/保留红线的集成测试与 Red Check 证据 | `cargo test -p auriga-host --test agy_acp_guardrails --locked`、`cargo test -p auriga-host --test workspace_dependency_rules --locked`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`、`cargo test --workspace --all-targets --all-features --locked`、`npm run check:spec` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 定义 `HarnessConcurrencyGate`、`ConcurrencyPermit`、`PermitKind` 与 `HarnessRuntimeStore` 全局池真源接口 | `cargo test -p auriga-host --lib harness_guardrails --locked` |
| 2 | WP2 | 依赖 WP1 许可类型，完善只读池 `WarmCache` 绑定与无阻塞驱逐 | `cargo test -p auriga-host --lib harness_adapter --locked` |
| 3 | WP3 | 汇聚 WP1/WP2 与控制面 `SessionHub` 热会话驱逐，接通 `HostHarnessAdapter` 统一编排与 `runtime.rs` 装配 | `cargo test -p auriga-control-plane --locked`、`cargo test -p auriga-host --lib --locked` |
| 4 | WP4 | 基于全链路实施成果更新/补充集成验收用例、执行 Red Check 并跑通全量工程与依赖门禁 | `npm run check:spec`、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`、`cargo test --workspace --all-targets --all-features --locked`、`cargo test --workspace --doc --locked` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `npm run check:spec`（仓库根目录） | OpenSpec 变更、`specs/`、`tests.md`（`ACP-032`、`ACP-047`、`ACP-048`）、`plan.md` 与 `tasks.md` 结构及覆盖率 100% 校验通过，退出码 `0` |
| PV2 | `cargo test -p auriga-host --test agy_acp_guardrails --locked`（仓库根目录） | `ACP-032`、`ACP-047`、`ACP-048` 集成场景全绿，受管子进程树、临时目录与活跃计数归零，退出码 `0` |
| PV3 | `cargo test -p auriga-host --test workspace_dependency_rules --locked`（仓库根目录） | 7-Crate 工作区单向依赖、纯净 Crate 闭包与系统调用隔离门禁全绿，退出码 `0` |
| PV4 | `cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings && cargo test --workspace --all-targets --all-features --locked && cargo test --workspace --doc --locked`（Windows PowerShell 下按 `;` 分段校验 `$LASTEXITCODE`） | 全工作区零格式/Clippy 警告、全部单测/集成测试/文档测试全绿，退出码 `0`；且 `git diff --name-only origin/main..HEAD` 零 `clients/` 与零 `crates/contract/` 改动 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（`proposal`/`specs`/`design`/`tests`/`plan`/`tasks` 全套产物） | 独立 `reviewer` 子 Agent（不继承规划与 `tests.md` 对话） | `[Lens-Security]` `[Lens-Platform]` `[Lens-Contract]`：核查 `agy <= 3` 双层漏斗不可绕过性、无死锁锁序证明、`WarmCache` 升降级不双占不漏算、`is_busy` 二次复核与无 Shell `.cmd` 拦截、`C-01` 契约零破坏、零 `clients/*` 改动 | `verify-suite.mjs --change host-global-concurrency-pool` 与 `npm run check:spec` 通过，且 R1/R2 收敛后有效 `blocker`/`major` 为 `0` | passed | R1 -> R2 (clean-pass): 编码前门禁审阅通过（PRE-R1-01/PRE-R1-02 已闭环，[Lens-Security]/[Lens-Platform]/[Lens-Contract] 零新增有效高危） |
| 集成交付门禁（受测集成 `commit SHA`） | 独立 `reviewer` 子 Agent（不继承 `coder` 开发对话） | `[Lens-Security]` `[Lens-Platform]` `[Lens-Contract]`：核查受测 `commit SHA` 的 `git diff` 实际改动、并发锁序与进程组清理、`PermittedSessionHandle::shutdown` 先退后释槽、Red Check 证据、集成测试防假阳性及 `plan.md` 摘要真实性 | 全部有效高危问题完成 R1/R2 收敛闭环，独立 `tester` 与 `reviewer` 均达成通过 | passed | commit `52737d5f8d5fbc1d4c0fd55e3acec0b7a75e716b`: 独立 `tester` 全绿 PASS，独立 `reviewer` Clean Pass（0 `blocker` / 0 `major`；2 条非阻断 `minor`：`R1-MIN-01` 非 `agy` 超限显式覆写回显对齐、`R1-MIN-02` `ShortTtlReadPool::evict_oldest_matching` 仅单测直调路径） |

## Main E2E

```yaml
mode: required
```

本变更面向端到端宿主并发治理闭环，集成验收通过隔离临时 `--data-dir`、`--log-dir`（禁 ANSI）、独立工作区和跨进程 Mock ACP / `codex app-server` 子进程桩启动真实 `HeadlessHost` + `ControlPlaneApp` + `SessionHub` + `HostHarnessAdapter` 全链路，在每例结束后验证 `HeadlessHost::shutdown()`、受管进程树与临时资源彻底清零。

## Risks

- **并发锁序与自驱逐死锁风险**：若在持有 `HarnessConcurrencyGate`、`SessionHub.actors`、`SessionHub.warm_states` 或 `ReadWarmer.slots` 锁期间 `await` 异步关闭或发送 Actor 消息，极易触发死锁。缓解：门控锁内只做纯内存同步判断与增减；`ReadWarmer::evict_one_idle` 仅克隆槽位列表后释锁并对内部槽位只用 `try_lock()`；`SessionHub::evict_one_idle_warm_session` 在 `warm_states` 与 `actors` 锁外发送 `TryEvictIdleHarness`，且 `PermittedSessionHandle::shutdown` 先等底层进程关闭后再释放 `ConcurrencyPermit`。
- **只读连接池缓存命中双倍占槽风险**：若命中复用也申请 `ShortLived` 许可，会虚增并发占用甚至触发自锁。缓解：缓存连接直接持有 `WarmCache` 状态许可，复用时就地 `promote_to_short_lived()`，归还时 `demote_to_warm_cache()`，仅销毁/驱逐时释放。
- **既有测试语义演进**：`acp_032` 原先利用空闲已跑完回合的会话模拟占满；新方案落地闲置热进程优先驱逐后，旧空闲连接会被自动回收放行，必须同步修订 `acp_032` 区分“闲置优先驱逐放行”与“真实在途运行/待审批占满拒绝”。

## Handoff

- **功能分支**：`feat/b02-global-concurrency-pool`（基于 `origin/main` commit `0d434d0d`）。
- **门禁交接边界**：编码前由独立 `reviewer` 审阅 `openspec/changes/host-global-concurrency-pool/`；编码完成 `WP1..WP4` 后，`coder` 勾选 `tasks.md` 中 `1.1..1.4`、保留 `2.1` 为 `- [ ]` 并提交干净本地 `commit SHA`，交独立 `tester` 与 `reviewer` 并行验收/检视。
- **外部规范参考**：`AGENTS.md`、`openspec/config.yaml`、`crates/host/tests/workspace_dependency_rules.rs`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| PRE-R1-01 | Pre-code R1 (`[Lens-Security]`) | blocker | pre-code | `design.md` 第 2 节将只读 `ShortLived` 许可获取下放至 `ExternalReadWarmer::acquire`/`CodexReadWarmer::acquire` 调用 `DriverRuntimeConfig.short_lived_permit_acquirer`，但实际 `acp_backend.rs` 的 `list_external_sessions`（L651-670）与 `preview_external_session`（L724-748）中 `if spec.harness_id == "agy"` 分支**绕过了 `read_warmer.acquire` 直接建连**。若 `HostHarnessAdapter` 撤除外部 `acquire_launch_permit` 且 `design.md` 未覆盖该 `agy` 直连分支，`agy` 只读列举/预览将零占槽执行，直接破防 `agy <= 3`（Clause 6c / SC2）与全局池上限。建议：在 `design.md` 明确要求 `AcpBackend` 的 `agy` 直连分支在 `connect_acp` 前同样通过 `runtime.short_lived_permit_acquirer` 获取 `ShortLived` 许可并持有至 `close_connection` 完成后释放。 | pre-code | closed | R1 核验通过：`design.md` 第 2 节已补充 `agy` 直连分支 `short_lived_permit_acquirer` 持槽至 `close_connection` 完成，`plan.md` WP2 已同步纳入，无残留局部副作用 |
| PRE-R1-02 | Pre-code R1 (`[Lens-Platform]`) | blocker | pre-code | 实际 `harness_adapter/mod.rs`（L1109）的 `HostHarnessAdapter::delete_native_session` 在外层持有一个 `ShortLived` 许可并跨越 `backend.delete_native_session(...)` 调用，而 `codex_app_server_backend.rs` 的 `CodexAppServerBackend::delete_native_session`（L1100-1148）在 `read_warmer.evict` 后又调用了 `self.read_warmer.acquire(...)`（且 `borrowed.finish(true)` 会将连接回放入只读池）。`design.md` 第 2 节未界定 `delete_native_session` 许可归属：若 `CodexReadWarmer::acquire` 申请 `short_lived_permit_acquirer` 而外层仍持许可，则单次删除将占用 2 个槽位并在 `global_max_concurrent_processes == 1` 时确定性自锁失败；若撤除外层许可，则不走 `read_warmer` 的 `AcpBackend::delete_native_session`（L786-806）将失守无许可。建议：在 `design.md` 二选一明确收口——要么 `CodexAppServerBackend::delete_native_session` 改为与 `fork_thread`/`revert_thread` 及 `AcpBackend::delete_native_session` 一致的短生命直连（不走 `read_warmer.acquire`）并由外层统一持 `ShortLived` 许可，要么统一由各后端 `delete_native_session` 内部按直连/只读池路径申请 `short_lived_permit_acquirer`。 | pre-code | closed | R1 核验通过：`design.md` 第 2 节已冻结方案 A（外层统一持 1 个 `ShortLived` 许可，`CodexAppServerBackend::delete_native_session` 改为 `read_warmer.evict` 后短连直连并 `close_codex_connection`），`plan.md` WP2 已同步对齐，消除双倍占槽与自锁 |

## Verification Results

- 受测版本：`52737d5f8d5fbc1d4c0fd55e3acec0b7a75e716b`（分支 `feat/b02-global-concurrency-pool`，基于 `origin/main` `0d434d0d`；`git diff --name-only origin/main..52737d5f` 零 `clients/*` 与零 `crates/contract/*` 改动）
- 执行者与环境：开发自测 + 独立 `openspec-tester` + 独立 `openspec-reviewer`（Windows 11 / PowerShell 5.1，离线 Mock ACP / Mock `codex app-server` 跨进程桩）；独立验收日志：`testing/runs/host-global-concurrency-pool/2026-12-06-52737d5f.md`
- 验证命令及退出码：
  - Red Check：临时取消 `crates/host/src/harness_guardrails.rs:515` 的 `agy <= min(global, 3)` 钳制后执行 `cargo test -p auriga-host --test agy_acp_guardrails acp_047 --locked`（重编号前原 `acp_042`）精确失败（命中 `L2157`：`全局 16 下 agy 第 4 个活跃根会话仍须被 <= 3 拦截`），恢复后回归通过（`3.59s`，exit `0`）
  - `cargo fmt --all --check`（exit `0`）
  - `npm run check:spec`：13 active / 25 archived / schema valid / 12 durable suites，exit `0`
  - `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`：0 warnings / 0 errors，exit `0`
  - `cargo test -p auriga-host --test workspace_dependency_rules --locked`：`8 passed; 0 failed`，exit `0`
  - `cargo test -p auriga-host --test agy_acp_guardrails --locked`：`6 passed; 0 failed`，exit `0`
  - `cargo test -p auriga-host --lib --locked`：`37 passed; 0 failed`，exit `0`
  - `cargo test -p auriga-control-plane --locked`：unit `66 passed; 0 failed`、doctests `1 passed + 13 compile_fail passed`，exit `0`
  - `cargo test --workspace --all-targets --all-features --locked` & `cargo test --workspace --doc --locked`：全工作区测试及文档测试全通过，exit `0`

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| ACP-032 | 独立 `openspec-tester` | `52737d5f` | pass | `agy_acp_guardrails::acp_032` + `harness_guardrails` 单测全过（默认 2、1..=3 钳制、5 并发 Singleflight 去重、闲置优先驱逐放行与 resume、真实忙碌占满 `InternalUnavailable`、动态降限 1、Leader 错误/停机唤醒、停机进程与计数归零） |
| ACP-047 | 独立 `openspec-tester` | `52737d5f` | pass | `agy_acp_guardrails::acp_047`（重编号前原 `acp_042`）+ `harness_guardrails`/`control-plane` 单测全过（全局默认 8、四角色 RBAC、0/17 越界拒绝、原子写盘与重启保留 12、旧配置回填 8 与清理非 agy 覆写、全局 16 下 `agy <= 3` vs `codex` 4 并发、单根多子代理 `activeRootProcesses == 1` 与双根递增 2、停机归零） |
| ACP-048 | 独立 `openspec-tester` | `52737d5f` | pass | `agy_acp_guardrails::acp_048`（重编号前原 `acp_043`）+ `read_pool`/`control-plane` 单测全过（`WarmCache` 占槽与复用零增量、`try_lock()` 借出跳过不死锁、三级优先驱逐与同订阅流 `session/resume`、跨驱动不误驱 `codex`、`enabled`/`detected_program`/Windows `.cmd` 拦截/二态熔断/远程 `agy` 告警保持完好、零前端/契约改动与停机 OS 进程表归零） |

- 未执行项与已知限制：Windows 本机未运行 Linux / macOS 实机构建测试（均标记为本地 `not-run`，待 GitHub Actions CI 覆盖）；未运行真实远程大模型 L6 探针；独立 `tester` 记录 `ACP-047`（原 `ACP-042`）磁盘越界样本钳制由单测钳制函数覆盖、`ACP-048`（原 `ACP-043`）跨进程集成侧实测 `pi` `ExternalReadWarmer`（`CodexReadWarmer` 由同构单测覆盖）。
- 问题关闭依据：`PRE-R1-01`、`PRE-R1-02` 均已闭环关闭；集成审查零 `blocker`/`major`（仅 `R1-MIN-01`、`R1-MIN-02` 非阻断 `minor`，记入上表留存）。
