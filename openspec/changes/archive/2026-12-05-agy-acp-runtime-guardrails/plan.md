# Plan

## Execution Model

- 执行：主执行者统筹，`coder` 实现各工作包并完成对应单测/集成闭环；集成提交后由不继承开发对话的独立 `tester` 与独立 `reviewer` 针对同一本地分支干净 Git `commit SHA` 并行执行交付验收与检视。
- 隔离：编码前用例 `tests.md` 已由独立 `tester` 子会话起草；实施阶段在独立 worktree `D:/Project/Auriga/.worktrees/agy-acp-runtime-guardrails`（分支 `feat/agy-acp-runtime-guardrails`）串行推进，避免主工作区未跟踪内容冲突。
- 门禁：只设两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change agy-acp-runtime-guardrails` 与 `npm run check:spec` 通过后，独立 `reviewer` 按绑定 `[Lens-*]` 靶点审阅 6 份产物并完成受控两步收敛）；② 集成交付门禁（锁定干净 `commit SHA` 后并行验收与检视）。

## Parallel Assessment

- `WP1`（协议契约真源与前端传输内核）定义全部新增枚举、DTO 与三条管理指令，必须最先完成并生成 `contract.ts` 后，才能解耦 `WP2`（控制面）与 `WP5`（桌面工作台）。
- `WP2`（控制面编排与熔断短路）与 `WP3`（驱动增强与宿主风控护栏引擎）均消费 `WP1` 新增契约，且分别写入 `crates/control-plane/` 与 `crates/harness-driver/` + `crates/host/src/harness_*.rs`，在 `WP1` 完成后可逻辑并行（本 worktree 串行依次实现）。
- `WP4`（宿主运行时、`auri doctor` 与后端集成测试）依赖 `WP2` 与 `WP3` 提供的接口；`WP5`（桌面工作台与双内核 E2E）依赖 `WP1` 生成的 `@auriga/contract-client` 类型并与 `WP4` 共同在集成阶段联调验证。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 扩展协议错误分类、风控枚举、`HostDoctorSummary` 与本机 Harness 管理指令，同步 TS 契约与 `@auriga/contract-client`（覆盖 `PROT-020`、`PROT-021`） | none | coder | `crates/contract/src/lib.rs`, `crates/contract/tests/fixtures/v1/wire_samples.json`, `clients/packages/contract-client/src/`, `clients/tests/contract-types.test.ts` | 新增风控分类/枚举/DTO/指令、更新线上样本并刷新 `contract.ts` 与前端强类型命令映射 | `$env:AURIGA_UPDATE_TS_BINDINGS="1"; cargo test -p auriga-contract --locked; cargo test -p auriga-contract ts_bindings --locked; npm --prefix clients run check:static` |
| WP2 | 扩展 `HarnessPort`、配置指令 `LocalAdminToken` 授权裁剪与 `SessionHub`/外部会话熔断前置短路（覆盖 `PROT-020`、`ACP-033`） | WP1 | coder | `crates/control-plane/src/ports/harness.rs`, `crates/control-plane/src/domain/ops.rs`, `crates/control-plane/src/app/mod.rs`, `crates/control-plane/src/domain/session_hub.rs`, `crates/control-plane/src/tests.rs` | `HarnessPort` 新方法、控制面授权路由、熔断短路检查及单元测试 | `cargo test -p auriga-control-plane --locked` |
| WP3 | 落地内置 `agy` 注册探测、零凭证/环境净化、按 `harness_id` 并发信号量、只读 Singleflight、风控熔断器及子代理深度/速率护栏（覆盖 `ACP-031`、`ACP-032`、`ACP-033`） | WP1, WP2 | coder | `crates/harness-driver/src/`, `crates/harness-driver/tests/`, `crates/host/src/harness_guardrails.rs`, `crates/host/src/harness_adapter.rs`, `crates/host/src/lib.rs` | `harness_guardrails` 模块（`HarnessRuntimeStore`、`HarnessCircuitBreaker`、`HarnessConcurrencyGate`、`ReadOnlySingleflight`）、`HostHarnessAdapter` 接入与驱动/单测 | `cargo test -p auriga-harness-driver --locked; cargo test -p auriga-host --lib --locked` |
| WP4 | 串联宿主运行时、`auri doctor` 诊断与合规建议输出、预留真实 `agy` L6 探针及全链路集成测试（覆盖 `ACP-031..033`、`DAEM-024`、`DAEM-025`） | WP2, WP3 | coder | `crates/host/src/runtime.rs`, `crates/host/src/bin/auri.rs`, `crates/host/tests/agy_acp_guardrails.rs`, `crates/host/tests/headless_session_loop.rs`, `crates/host/tests/mock_acp_harness.rs` | `HeadlessHost` 装配、扩展 `auri doctor --probe-acp`、集成测试套件与 `#[ignore]` L6 探针 | `cargo test -p auriga-host --test agy_acp_guardrails --locked; cargo test -p auriga-host --test workspace_dependency_rules --locked` |
| WP5 | 桌面工作台接入 `Antigravity (agy)` 预设、本地 Harness 配置卡片、风控熔断横幅/手动重置、扩展 Doctor 展示与双内核回归（覆盖 `WKBN-016`） | WP1, WP4 | coder | `clients/apps/desktop-workbench/src/`, `clients/tests/` | `DesktopWorkbenchApp`/`ExternalSessionsPanel`/`HostOpsPanel` 改造、`mock-transport` 夹具、单测与 Playwright 双内核 E2E | `npm --prefix clients run check` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 协议 DTO 与生成的 `contract.ts` 是全部后端与前端工作包的编译前置依赖 | `cargo test -p auriga-contract --locked; npm --prefix clients run check:static` |
| 2 | WP2 | 控制面端口与授权/短路边界为宿主适配实现提供接口约束 | `cargo test -p auriga-control-plane --locked` |
| 3 | WP3 | 驱动与宿主风控护栏是运行时装配与集成测试的核心实现 | `cargo test -p auriga-harness-driver --locked; cargo test -p auriga-host --lib --locked` |
| 4 | WP4 | 将风控护栏接入 `HeadlessHost` 与 `auri doctor` 并验证全链路不变量 | `cargo test -p auriga-host --test agy_acp_guardrails --locked; cargo test -p auriga-host --test workspace_dependency_rules --locked` |
| 5 | WP5 | 完成桌面端全链路接入并在最后执行全仓静态、单测、Rust 与双内核回归 | `npm run check` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `npm run check:spec`（worktree 根目录） | 校验 `openspec/changes/agy-acp-runtime-guardrails` 6 产物结构、链接与 100% 需求覆盖率，退出码 `0` |
| PV2 | `cargo test -p auriga-contract --locked && cargo test -p auriga-control-plane --locked && cargo test -p auriga-harness-driver --locked`（worktree 根目录） | 验证 `PROT-020`、`PROT-021` 契约端、控制面权限裁剪及驱动边界全绿 |
| PV3 | `cargo test -p auriga-host --test agy_acp_guardrails --locked && cargo test -p auriga-host --test workspace_dependency_rules --locked`（worktree 根目录） | 验证 `ACP-031`、`ACP-032`、`ACP-033`、`DAEM-024` 集成端到端闭环与 7-Crate 依赖门禁全绿 |
| PV4 | `npm run check`（worktree 根目录，含 `check:web` 的 Vitest 与 Playwright `chromium` + `webkit` 及 `check:rust`） | 验证 `PROT-021`、`WKBN-016` 与全工作区 `fmt`/`clippy -D warnings`/全量测试及文档测试全绿 |
| PV5 | `cargo test -p auriga-host --locked --test headless_session_loop -- --ignored --exact daem_025_real_agy_acp_e2e`（worktree 根目录） | 对应 `DAEM-025`；仅当本机存在已登录官方 `agy` CLI 与 `AURIGA_AGY_ACP_CMD` 时运行，当前环境缺二进制按规范如实记 `not-run` |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 `reviewer`（不继承规划/用例起草会话） | `[Lens-Platform]` `[Lens-Contract]` `[Lens-Security]` `[Lens-Frontend]` 重点核查 BYO-CLI 零凭证边界、并发 Signal/Singleflight 死锁与进程树回收、风控分类误熔断防线、协议前向兼容与权限裁剪、`tests.md` 断言防假阳性 | `verify-suite.mjs --change agy-acp-runtime-guardrails` 与 `npm run check:spec` 全绿且无未闭环有效 `blocker`/`major` | passed | R1 (4 major + 1 minor fixed) -> R2 (clean-pass): 0 blocker, 0 major；已核验 `verify-suite.mjs` 与 `check:spec` 全绿、`Arc<HarnessLimiterState>` 单状态机与 RAII 许可回收、`connection.rs` `4096B` `stderr_tail` 50ms 排空及双层白名单脱敏、Windows `.cmd`/`.bat` 一致拒斥、控制面四处熔断前置短路与只读豁免，以及前端 `canManage() && localHostTransport() !== null` 守卫与 `ALLOWED_DOCTOR_KEYS` 白名单闭合 |
| 集成交付门禁 | 独立 `reviewer`（不继承开发会话） | `[Lens-Platform]` `[Lens-Contract]` `[Lens-Security]` `[Lens-Frontend]` 聚焦受测 `commit SHA` 的 `git diff`、零凭证触碰、并发许可与进程回收、`401/403/429` 熔断短路、前后端权限裁剪、双内核溢出与测试真实性 | `tests.md` 全部可执行用例通过（缺环境 L6 实记 `not-run`）且全部有效 `blocker`/`major` 达成两步收敛闭环 | passed | R1 (`2bcafa17`, 0 blocker, 0 major, 1 minor non-blocking) passed @ `1c27028b07838b764ce48c514b158a396767d0dd`：独立冷启动检视通过，核验 7-Crate 单向依赖、`LocalAdminToken` 授权、四处熔断前置短路与只读豁免、Windows `.cmd`/`.bat` 一致拒斥、单状态机并发闸门/Singleflight、4096B `stderr_tail` 排空双层脱敏与前端双内核防线；唯一 `minor`（`REL-001`）留存 Findings 不阻塞放行 |

## Main E2E

```yaml
mode: required
```

- 端到端链路与隔离边界：后端经 `crates/host/tests/agy_acp_guardrails.rs` 启动隔离临时 `--data-dir`、`--log-dir` 的真实 `HeadlessHost` 与确定性模拟 `agy` ACP stdio 子进程桩，贯通 `LocalOwner`/`LocalAdmin`/`RemoteClient` 通道下的对话回合、子代理护栏、并发信号量、Singleflight、风控熔断/重置与 `auri doctor` 诊断，停机后核查 OS 进程表无残留；前端经 Playwright `chromium` 与 `webkit` 双内核以受控 `mock-transport.ts` 验证新建/外部 `agy` 预设、`HostOpsPanel` 配置、扩展诊断、熔断告警重置及窄视口零溢出。真实官方 `agy acp` L6 探针（`DAEM-025`）受限于本机未安装 `agy` CLI 按规范记 `not-run`。

## Risks

- **本机无真实 `agy` CLI 导致协议细节未真机实测**：以标准 ACP v2/v1（无损保留 `Box<RawValue>` 扩展与能力摘要）与脱敏模拟桩完成实现及门禁，并将真实 `agy` 实测绑定到 `#[ignore]` L6 探针，验收报告如实标注 `not-run`。
- **并发门控与只读 Singleflight 取消竞态**：需通过单门控状态下的 RAII `ConcurrencyPermit` 与 Leader `Drop` 广播守卫保证异常/取消/停机不永久阻塞等待方或泄漏计数，并在 `ACP-032` 显式压测取消、动态调限与失败路径。
- **桌面工作台窄视口溢出**：`HostOpsPanel` 新增 Harness 卡片后需严格遵守样式防线并通过 Playwright `390×600` 双内核像素溢出检测。

## Handoff

- 开发工作区：`D:/Project/Auriga/.worktrees/agy-acp-runtime-guardrails`（分支 `feat/agy-acp-runtime-guardrails`），交接时需确保 `git status` 无未提交修改且将干净 `commit SHA`（`git rev-parse HEAD`）交给独立 `tester` 与独立 `reviewer`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| PRE-001 | R1 reviewer (`[Lens-Platform]`/`[Lens-Security]`) | major | pre-code | `design.md` 第 4 节规定动态修改并发上限时直接以新 `Semaphore::new(new_limit)` 替换旧信号量，但旧在途 `OwnedSemaphorePermit` 不占用新信号量配额，并发期间实际在途 `agy` 进程数可达到 `old_active + new_limit`（如在途 2 进程时调至 1 可达 3 进程、调至 3 可达 5 进程），直接击穿 `specs/acp-driver/spec.md` `1..=3` 全局并发硬上限。建议：改用单门控状态（如 `Mutex<GateState { limit, active }>` + `tokio::sync::Notify` 与 RAII 释放守卫），保证任意时刻仅当 `active < limit` 时准入并同步支持动态扩缩容。 | pre-code | closed | R1 增量核验通过：`design.md` 第 77–82 行已改为单一 `Arc<HarnessLimiterState>`（`Mutex<GateState>` + `Notify` + RAII `ConcurrencyPermit` 绑定至 `AcpSessionPump` `close_connection` 后释放），`tests.md` `ACP-027` 已补齐动态缩/扩容压测 |
| PRE-002 | R1 reviewer (`[Lens-Platform]`/`[Lens-Security]`) | major | pre-code | `design.md` 第 4 节假定 `AcpDriverError::JsonRpcError { message }` 与 `TransportClosed { stderr_summary }` 已承载对端真实风控文本，但现有 `crates/harness-driver/src/connection.rs` 中 `map_rpc_error` 硬编码丢弃 `error.message`（固定返回 `"对端拒绝请求"`）、`spawn_stderr_reader_thread` 仅置位 `stderr_seen` 布尔标志并丢弃全部字节，且 `stdout` 读线程 EOF 立即触发 `fail_pending()` 存在未等 `stderr` 排空的关闭竞态；同时 `AcpDriverError::fmt` 直接打印两字段且 `host::logging::redact_sensitive_text` 仅脱敏特定前缀，若 `stderr` 含无标准前缀哨兵（如 `ACP-026`/`ACP-028` 合成秘文）可能随 `PumpFailure`/`circuit_detail` 泄漏。建议：在 `design.md` 补全 `connection.rs` 有界 `stderr` 尾缓冲捕获、`stdout` EOF 前对 `stderr` 读线程的短超时排空同步、`JsonRpcError.message` 有界保留及驱动/宿主双层脱敏，并限定 `circuit_detail` 仅存白名单脱敏标签。 | pre-code | closed | R1 增量核验通过：`design.md` 第 73–76、86–93 行已补齐 `connection.rs` `4096B` `stderr_tail`、EOF 前 `50ms` 排空等待、`map_rpc_error` 有界保留与双层脱敏及白名单安全文案铁律，`tests.md` `ACP-028` 已补齐瞬态 `stderr` 与零自由文本泄漏断言 |
| PRE-003 | R1 reviewer (`[Lens-Platform]`) | major | pre-code | Windows `.cmd`/`.bat` 策略自相矛盾：`design.md` 第 65/103 行沿用 `LoginEnvSnapshot::probe_paths`（`crates/platform/src/env.rs` 在 Windows 遍历 `PATHEXT` 会命中 `.cmd`/`.bat`），而 `crates/platform/src/process.rs` 直接以 `lpApplicationName` 调用 `CreateProcessW`，Windows 原生无法直接拉起 `.cmd`/`.bat`（必报 `ERROR_BAD_EXE_FORMAT` 193）；`design.md` 第 103 行“如需验证则显式测试可执行策略”与 `tests.md` `ACP-026`“含 Windows `.cmd`/`.bat` 无 Shell 策略校验”均未明确裁决是拒绝/跳过 `.cmd`/`.bat` 还是如何处理，将导致 `auri doctor` 报 `binary_found: true` 而运行时必败。建议：在 `design.md` 与 `tests.md` 明确统一策略（如在无 Shell 红线下于路径探测与 `custom_program` 校验阶段统一过滤/拒绝 `.cmd`/`.bat` 并返回明确错误提示，同步核对 `ACP-026` 预期断言）。 | pre-code | closed | R1 增量核验通过：`design.md` 第 68、113 行与 `tests.md` `ACP-026` 已统一裁决 Windows 严守无 Shell 红线，显式配置与 PATH 自动探测均一致拒斥/过滤 `.cmd`/`.bat` 并要求原生 `.exe` |
| PRE-004 | R1 reviewer (`[Lens-Security]`/`[Lens-Contract]`) | major | pre-code | `design.md` 第 2 节前置熔断短路仅覆盖“创建会话与懒加载恢复前”及外部列表/预览/接管入口，存在三处状态机缺口：① `crates/control-plane/src/domain/session_hub.rs` 中 `ensure_harness_ready` 在 `self.harness.is_some()` 时直接返回旧句柄，若同 `harness_id` 另一会话已触发熔断，已驻留内存的会话仍可继续执行 `SessionPrompt`；② `ControlPlaneApp::session_prompt` 在 `attachment_blob_ids` 非空时先调用 `blob_lease.claim_for_session` 转正临时附件后才进入 `prompt_session`，且 `external_session_prompt` 若不在 `find_or_register_external_session` 前拦截将先写库再回滚；③ 若把熔断检查误放在 `get_or_recover_actor`/`ensure_actor_for_record` 会连带阻断只读 `SessionSubscribe`。建议：在 `design.md` 明确于 `SessionHub::create_session`、`ControlPlaneApp::external_sessions_list`/`external_session_preview`/`external_session_prompt`（入库前）、`ControlPlaneApp::session_prompt`（`claim_for_session` 前）及 `SessionActor::handle_prompt`/`handle_resume_only`（`ensure_harness_ready` 之前且不依赖 `self.harness.is_none()`）统一执行 `circuit_open_error` 短路，同时保持只读 `SessionSubscribe` 可用。 | pre-code | closed | R1 增量核验通过：`design.md` 第 55–57 行已精确落地四处熔断短路位置与只读操作豁免，`tests.md` `ACP-028` 已同步补充覆盖已驻留句柄、`Blob` 未误转正、外部不落库及 `SessionSubscribe` 豁免断言 |
| PRE-005 | R1 reviewer (`[Lens-Frontend]`/`[Lens-Contract]`) | minor | pre-code | ① `DesktopWorkbenchApp.tsx` 主工作台顶部风控熔断警告横幅及 `harness_config_list` 查询须严格绑定 `canManage() && localHostTransport() !== null`，防止多节点切至 `remote_client` 时误发起请求或暴露重置按钮，并明确 `HostOpsPanel` 重置熔断后与顶部横幅的共享状态刷新路径；② `ops-helpers.ts` 的 `ALLOWED_DOCTOR_KEYS` 需同步纳入 `harnesses` 及嵌套 `HarnessDoctorEntry` 字段白名单脱敏检查；③ `HarnessConfigUpdateParams.custom_program` 建议加 `#[serde(default)]` 并约定空串 `""` 归一化为 `None`。 | pre-code | closed | R1 增量核验通过：`design.md` 第 39、107、108 行已完整吸收上述三项约束 |
| REL-001 | R1 reviewer (`[Lens-Contract]`) | minor | 1c27028b | `crates/host/src/bin/auri.rs#L751-L764` 非 `--json` 纯文本诊断行仅打印 `circuit_state` 未附带 `circuit_reason`（`--json` 输出已完整携带 `circuitReason`）。 | none (deferred) | closed (non-blocking) | 不影响协议契约与核心功能，遵循纯文档收尾继承原快照结论规则暂不改动代码 |

## Verification Results

- 受测版本：`1c27028b07838b764ce48c514b158a396767d0dd`（`feat/agy-acp-runtime-guardrails`）
- 执行者与环境：独立 `Delivery Gate Tester`（`d42c57fb`）与独立 `Delivery Gate Reviewer`（`2bcafa17`）；Windows 11 本地，受测工作区干净；本机未检测到官方 `agy` CLI（`Get-Command agy` 为空且 `AURIGA_AGY_ACP_CMD` 未设置），零读取任何用户真实凭据。
- 验证命令及退出码：
  - `npm run check:spec`：退出码 `0`（13 specs + 15 archived changes + 12 suites / 169 cases / 126/126 scenarios）
  - `cargo test -p auriga-contract --locked`：退出码 `0`（`20 passed`）
  - `cargo test -p auriga-control-plane --locked`：退出码 `0`（`47 unit + 1 + 13 doctests passed`）
  - `cargo test -p auriga-harness-driver --locked`：退出码 `0`（`4 unit + 14 integration passed`）
  - `cargo test -p auriga-host --test agy_acp_guardrails --locked`：退出码 `0`（`4 passed`）
  - `cargo test -p auriga-host --test workspace_dependency_rules --locked`：退出码 `0`（`8 passed`）
  - `npm run check`：退出码 `0`（含 `check:spec`、`check:web` 的 `check:static` 10/10 / Vitest 10 文件 35 用例 / `vite build` / Playwright Chromium+WebKit `24 passed`，及 `check:rust` 的 `cargo fmt --check` / `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` / 全工作区 tests 与 14 doctests）；原始日志保存在被忽略路径 `testing/runs/agy-acp-runtime-guardrails/`（`check-spec.log`、`rust-targeted.log`、`full-check.log`、`tester-report.md`、`review-r1.md`）。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| ACP-031 | Delivery Gate Tester | 1c27028b | passed | `agy_acp_guardrails` + `acp_driver_integration` + `workspace_dependency_rules` 8 项全绿（基于确定性 Mock ACP stdio 桩；原编号 `ACP-026`） |
| ACP-032 | Delivery Gate Tester | 1c27028b | passed | `agy_acp_guardrails` + `harness_guardrails` 单测全绿（`1..=3` 钳制、动态调限、`ReadOnlySingleflight`、停机归零，Mock 桩；原编号 `ACP-027`） |
| ACP-033 | Delivery Gate Tester | 1c27028b | passed | `agy_acp_guardrails` + `harness-driver` + `control-plane` 单测全绿（`401/403/429` 分类熔断、四处短路、仅本机重置与双层脱敏；原编号 `ACP-028`） |
| PROT-020 | Delivery Gate Tester | 1c27028b | passed | `auriga-contract` 20 passed + `auriga-control-plane` 47 passed + `workspace_dependency_rules` 8 passed（协议帧与授权裁剪；原编号 `PROT-018`） |
| PROT-021 | Delivery Gate Tester | 1c27028b | passed | `ts_bindings` 无更新环境变量校验通过 + `contract-types.test.ts` 正负断言 + `npm run check:web` 全绿（原编号 `PROT-019`） |
| DAEM-024 | Delivery Gate Tester | 1c27028b | passed | `agy_acp_guardrails` + `harness_guardrails` 单测全绿（`auri doctor` 离线/在线/`--probe-acp`/BYOK 提示与零泄漏；原编号 `DAEM-021`） |
| DAEM-025 | Delivery Gate Tester | 1c27028b | not-run | 已核查 `headless_session_loop.rs` `#[ignore] daem_025_real_agy_acp_e2e` 断言完整；因本机缺失已登录官方 `agy` CLI 按规范记 `not-run`（原编号 `DAEM-022`） |
| WKBN-016 | Delivery Gate Tester | 1c27028b | passed | Playwright `chromium` + `webkit` 双内核 24 passed + Vitest 35 passed + `check:static` 10/10（基于受控 `mock-transport.ts`；原编号 `WKBN-014`） |

- 未执行项与已知限制：`DAEM-025` 因本机未安装官方 `agy` CLI 可执行文件且未设 `AURIGA_AGY_ACP_CMD` 按 L6 规范严格记为 `not-run`；可执行自动化用例均在隔离目录使用仓库确定性 Mock ACP stdio 桩与 `mock-transport.ts` 验证，未启动 Tauri 原生壳窗口。
- 合并顺延说明：合入 `origin/main`（`188bb0bb`）后因 `ACP-026..030`、`PROT-018..019`、`DAEM-021..023`、`WKBN-014..015` 已被主干既有变更占用，#273 用例统一顺延重编号为 `ACP-031..033`、`PROT-020..021`、`DAEM-024..025`、`WKBN-016`。
- 问题关闭依据：`tester` 7/7 可执行用例 `passed`（`DAEM-025` `not-run`）；`reviewer` R1 零 `blocker`/零 `major`（`REL-001` 非阻断 `minor` 登记闭环），集成交付门禁正式通过。
