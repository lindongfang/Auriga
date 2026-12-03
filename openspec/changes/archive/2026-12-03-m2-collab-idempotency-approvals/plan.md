# Plan

## Execution Model

- 执行：主执行者统筹，独立 `coder` 按 `WP1 → WP2 → WP3 → WP4` 顺序推进并完成子包单测、TS 同步与文档更新；集成后锁定本地分支干净 Git `commit SHA`，交不继承开发对话的独立 `tester` 与独立双视角 `reviewer` 并行执行交付门禁。
- 隔离：编写 `tests.md` 的 `tester`、实施开发的 `coder` 与审阅/验收的 `reviewer`/`tester` 相互对话隔离；`WP1`~`WP4` 在本地功能分支 `feat/m2-collab-idempotency-approvals` 串行推进以避免 `Cargo.toml`、`Cargo.lock` 与跨 Crate 接口冲突。
- 门禁：只设两道独立门禁——① 编码前门禁（`verify-suite.mjs --change m2-collab-idempotency-approvals` 与 `npm run check:spec` 通过后，由独立双视角 `reviewer` 按绑定 `[Lens-*]` 完成审阅并达成受控两步收敛放行判据，在 `## Code Review` 标 `passed`）；② 集成交付门禁（绑定受测 `commit SHA`，由独立 `tester` 实测验收 + 独立双视角 `reviewer` 检视并达成收敛闭环）。

## Parallel Assessment

- `WP1`（`auriga-contract` + `auriga-transcript`）、`WP2`（`auriga-control-plane`）、`WP3`（`auriga-host` 运行时与存储迁移装配）与 `WP4`（跨 Crate 集成闭环测试与 `mock_acp_harness` 扩展）之间存在严格上下游契约与依赖图传递关系（`contract`/`transcript` → `control-plane` → `host` → `host/tests`），且共同涉及根 `Cargo.toml`/`Cargo.lock` 与 `contract.ts`，因此在同一本地功能分支串行推进最为高效稳定。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 在 `auriga-contract` 落地 `ApprovalDecide`、`BlobLeaseRelease`、`PermissionOptionWire`（双轨 `option_id` + `option_id_raw_json` + `raw_json`）、`ApprovalCardPayload`、`SessionSummary.queuedInputs`、更新 `wire_samples.json` 与 `contract.ts` 及前端强类型单测（保持零新增外部运行时依赖、公开 DTO 零 `RawValue` 暴露、保留既有 `serde`+`serde_json` 同步编解码）；在 `auriga-transcript` 落地 `owner_client_id`、单附件字节硬上限、防覆写冲突拦截、归属校验原子转正、幂等释放、按连接/TTL 清理及更新现有 `TimelineDelta` 构造与集成测试（`PROT-009`、`PROT-010`、`TRNS-006`、`TRNS-007`、`SC1`、`SC5`） | none | coder | `crates/contract/Cargo.toml`, `crates/contract/src/`, `crates/contract/tests/`, `clients/packages/contract-client/src/generated/contract.ts`, `clients/tests/contract-types.test.ts`, `crates/transcript/src/`, `crates/transcript/tests/` | 新增审批与租约强类型契约及 TS 同步；`transcript.db`/`blobs/` 临时租约完整实现、防覆写保护及单测/集成测试 | `cargo test -p auriga-contract --locked`、`npm run check:web`、`cargo test -p auriga-transcript --locked` |
| WP2 | 在 `auriga-control-plane` 新建 `ports/blob.rs`（`BlobLeasePort`）；扩展 `ControlStore`（持久幂等与审批最小审计）及 `InMemoryControlStore`（`schema_version` 对齐为 `2`）；扩展 `HarnessPort`（`PermissionRequested` 反向审批）；`TrustGate` 增加权威 `client_id`/审计来源、`compile_fail` doctest 签名对齐及撤销代际广播；`domain::ops` 落地 `TwoTierIdempotencyService`（`sha2`+`serde_json` 复用工作区锁版本、同步临界区原子占位防 TOCTOU、`Drop` 清理守卫与 `InternalUnavailable` 不锁死）；`domain::session_hub` 落地先到唯一裁决与多端免顶号输入队列；`ingress` 落地设备撤销主动 `Goodbye`（含 `Lagged` 全量扫除）、动态 `WatchUpdate`、`meta_by_anchor` 保留 `approval_card` 与同 `client_id` 连接归零清理临时 `Blob`（`CSTR-006`、`SESS-007`~`SESS-010`、`APPR-001`~`APPR-003`、`SC2`~`SC5`） | WP1 | coder | `Cargo.lock`, `crates/control-plane/Cargo.toml`, `crates/control-plane/src/`, `docs/dependencies.md` | 控制面多端协同、两级有界幂等、严格权限审批与窄端口租约实现及假 Harness 并发单测/doctest（严守四层单向门禁） | `cargo test -p auriga-control-plane --locked`、`cargo test -p auriga-control-plane --doc --locked` |
| WP3 | 在 `auriga-host` 完成 `SqliteControlStore` 空库直接建齐 v2（零多余初始备份）、v1→v2 在线备份只前进迁移（`command_idempotency`、`approval_audit`）与新端口实现；`HostHarnessAdapter` 桥接 `permission_handler`；新增 `HostBlobLeaseAdapter` 适配 `TranscriptStore`；在 `HeadlessHost` 装配撤销广播踢出任务、周期孤儿临时 `Blob` 清理任务及测试受控预授权入口 `open_pre_authorized_channel`；同步更新 `crates/host/tests/storage_integration.rs` 中既有 `TimelineDelta` 字面量、动态化 `CSTR-002` 版本基线并落地 `CSTR-005`/`CSTR-006`（`CSTR-005`、`CSTR-006`、`APPR-003`、`SC2`、`SC4`、`SC5`） | WP1, WP2 | coder | `crates/host/src/`, `crates/host/tests/storage_integration.rs` | 宿主 v2 迁移、反向审批桥接、临时 `Blob` 适配器、后台清理/撤销监听任务及真实 SQLite 存储集成测试 | `cargo test -p auriga-host --lib --bins --locked`、`cargo test -p auriga-host --test storage_integration --locked`、`cargo test -p auriga-host --test workspace_dependency_rules --locked` |
| WP4 | 扩展 `crates/host/tests/` 的 `mock_acp_harness.rs` 支持交互式 `session/request_permission` 多选项请求与响应校验；扩展 `support/mod.rs` 的 `InProcessProtocolClient` 支持多客户端（含 `RemoteClient` 预授权连接）与临时 `Blob` 旁路接口；补齐宿主级端到端多客户端排队、抢批、伪造选项拒斥、`Ephemeral` 不写持久表、跨重启持久幂等重放、最小审计零泄漏、临时 `Blob` 转正/清理集成测试（`DAEM-008`、`DAEM-009`、`APPR-001`~`APPR-003`、`SC6`） | WP3 | coder | `crates/host/tests/` | 完整跨 Crate 端到端集成闭环测试与全仓门禁无退化验证 | `cargo test -p auriga-host --locked`、`npm run check`、`npm run build:rust` |
| WP5 | 固定本地功能分支干净集成 `commit SHA`（保持 `tasks.md` 集成任务为 `- [ ]`），交不继承开发对话的独立 `tester` 与独立双视角 `reviewer` 并行完成验收、全量 `git diff` 审查及收敛闭环，回填摘要收口（`PROT-009`~`010`、`CSTR-005`~`006`、`SESS-007`~`010`、`TRNS-006`~`007`、`APPR-001`~`003`、`DAEM-008`~`009`） | WP1, WP2, WP3, WP4 | tester & reviewer | `openspec/changes/m2-collab-idempotency-approvals/plan.md`, `openspec/changes/m2-collab-idempotency-approvals/tasks.md` | 绑定受测 `commit SHA` 的 `Verification Results` 摘要、问题闭环与集成交付门禁 `passed` | `npm run check:spec`、`npm run check`、`npm run build:rust` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 首先冻结 `auriga-contract` 强类型协议、同步 TS 契约并落地 `auriga-transcript` 临时 `Blob` 租约原子原语与集成测试 | `cargo test -p auriga-contract --locked && npm run check:web && cargo test -p auriga-transcript --locked` |
| 2 | WP2 | 在新契约与窄端口之上落地 `auriga-control-plane` 两级幂等、连接撤销、`SessionActor` 审批裁决与多连接排队 | `cargo test -p auriga-control-plane --locked && cargo test -p auriga-control-plane --doc --locked` |
| 3 | WP3 | 在 `auriga-host` 落地 `control.db` v1→v2 在线迁移、反向审批与 `Blob` 适配器装配并更新 `storage_integration.rs` | `cargo test -p auriga-host --lib --bins --test storage_integration --test workspace_dependency_rules --locked` |
| 4 | WP4 | 落地跨 Crate 端到端交互式模拟 ACP 审批闭环、跨重启幂等重放与临时 `Blob` 清理集成测试 | `npm run check && npm run build:rust` |
| 5 | WP5 | 在所有开发与入库验收测试代码提交至单一干净 `commit SHA` 后，交独立 `tester` 与独立 `reviewer` 门禁 | `npm run check:spec && npm run check && npm run build:rust` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change m2-collab-idempotency-approvals && npm run check:spec`（仓库根目录） | OpenSpec 变更结构、四列映射 `9/9`、用例 ID 唯一性与全局规程 `0` 错误通过 |
| PV2 | `cargo test -p auriga-contract --locked && npm run check:web && cargo test -p auriga-transcript --locked`（仓库根目录） | `PROT-009`、`PROT-010`、`TRNS-006`、`TRNS-007` 全部通过且 `contract.ts` 零漂移 |
| PV3 | `cargo test -p auriga-control-plane --locked && cargo test -p auriga-control-plane --doc --locked`（仓库根目录） | `CSTR-006`、`SESS-007`~`SESS-010`、`APPR-001`~`APPR-003`、控制面四层单向门禁与 13+ `compile_fail` doctest 全绿 |
| PV4 | `cargo test -p auriga-host --locked`（仓库根目录） | `CSTR-005`、`DAEM-008`、`DAEM-009`、工作区依赖方向门禁及全部既有宿主集成测试全绿 |
| PV5 | `npm run check && npm run build:rust`（仓库根目录） | 全仓 `check:spec`、`check:web`、`rustfmt`、`clippy -D warnings`、工作区全部单元测试/文档测试及二进制构建通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（方案与用例靶向审阅） | 独立双视角 reviewer（R1 Tech/Sec `a3b1077e` + R1 Spec/QA `567deaed` + R2 冷启动 `1f9cb5cd`） | `[Lens-Contract]` `[Lens-Security]` `[Lens-Platform]` `[Lens-Governance]` `auriga-contract` 保持已有同步编解码依赖且公开 DTO 零 `RawValue` 暴露、ACP `optionId` 词法保真、`control-plane` 与 `transcript` 零依赖隔离及四层单向门禁、`TrustGate` 防伪造与设备撤销主动踢出、两级幂等同步原子占位防 TOCTOU 与持久重放、先审计落库后回送 Harness、`control.db` 空库建齐 v2 与 `Write Scope` 无死锁 | `verify-suite.mjs --change m2-collab-idempotency-approvals` 与 `npm run check:spec` 通过且达成受控两步收敛放行判据 | passed | `R1 -> R2 (clean-pass)`: R1 双视角(`a3b1077e`, `567deaed`) 12 项均已修复并核验关闭；冷启动 R2(`1f9cb5cd`) 给出出口 ① `0 findings / clean-pass` 放行编码 |
| 集成交付门禁（绑定集成 Commit SHA） | 独立双视角 reviewer（R1 Tech/Sec `995c1e15` + R1 Spec/QA `d0f30eb8` + R2 冷启动 `df785732`） | `[Lens-Contract]` `[Lens-Security]` `[Lens-Platform]` `[Lens-Governance]` 全量 `git diff` 依赖方向与防伪造令牌守卫、并发抢批与取消/停机失败关闭、SQLite v1→v2 迁移原子回滚、临时 `Blob` 越权防删与全链路敏感样本零泄漏、验收断言真实性 | 全部有效高危问题达成两步收敛闭环 | passed | `R1 -> R2 (clean-pass)`: 受测 SHA `690c9be3ee368f764dac2bf9b84aae63c62ec6df`；独立 `tester`（`1a860989`）15/15 全绿；R1 Tech/Sec（`995c1e15`）`0 blocker, 0 major`；R1 Spec/QA（`d0f30eb8`）2 项均在 `690c9be3` 核销关闭；冷启动 R2（`df785732`）裁定 `0 findings / clean-pass` |

## Main E2E

```yaml
mode: required
```

- **真实入口**：通过 `InProcessProtocolClient`（`LocalOwner`）与经 `TrustGate` + `open_pre_authorized_channel` 授权的多个 `RemoteClient` 连接驱动完整装配的 `HeadlessHost`（含真实 `SqliteControlStore`、`TranscriptStore`、`HostHarnessAdapter`、`HostBlobLeaseAdapter`）与跨进程交互式模拟 ACP 审批子进程，端到端完成并发入队、交互式审批抢批、跨重启持久幂等重放、设备撤销 `Goodbye` 及临时 `Blob` 暂存转正与孤儿清理全流程。
- **数据隔离与清理验证**：全量测试使用独立随机临时 `--data-dir`、`--log-dir`、隔离临时工作区及隔离测试通道，绝不触碰用户真实应用数据目录与 `~/.codex`；每条用例结束或异常退出时确认关闭所有客户端连接、回收受管进程组归零、退出 SQLite 专用写线程、释放 `host.lock` 并清理临时目录。

## Risks

- **`auriga-control-plane` 新增 `sha2` / `serde_json` 依赖与多版本门禁**：根 `Cargo.toml` 已锁定 `sha2 = 0.10.9` 与 `serde_json = 1.0.154`，在 `crates/control-plane/Cargo.toml` 复用 `[workspace.dependencies]` 并随 WP2 同步登记至 `docs/dependencies.md`，不得引入重复次版本破坏 CI `cargo-deny` 唯一版本门禁。
- **在途幂等防重表死锁或异常传播风险**：同 `(clientId, requestId)` 首个执行任务须在同一同步锁内完成查表与占位，并配 RAII `InFlightGuard` 确保取消或 panic 时清理槽位并唤醒等待者返回 `InternalUnavailable`，绝不允许同 `requestId` 永久挂死。
- **并发审批与会话取消交错竞态**：`SessionActor` 单线程邮箱串行模型可根除多任务写 `pending_approvals` 的数据竞争，但向 `ControlStore` 写入审计时经 `spawn_blocking` `.await` 期间，邮箱必须保持顺序等待（遵循 ADR-0012）以防等待落盘窗口内出现并发重入抢批。

## Handoff

- **功能分支**：`feat/m2-collab-idempotency-approvals`（基线自 `main`）。
- **权威输入**：`AGENTS.md`、`openspec/config.yaml`、`docs/architecture/{overview,modules,platform,protocol,security,operations,decisions}.md`、`docs/dependencies.md`、`openspec/changes/m2-collab-idempotency-approvals/{proposal,design,tests,plan,tasks}.md` 及 `specs/`。
- **交接要求**：仅当本表编码前门禁标为 `passed` 后方可启动独立 `coder` 实施 `WP1`~`WP4`；`coder` 完成开发任务并勾选 `1.x`~`4.x`（保持 `5.1 WP5` 为 `- [ ]`）且提交干净集成 `commit SHA` 后停手，交独立 `tester` 与独立 `reviewer` 针对同一 `commit SHA` 并行门禁。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1-TS-001 | R1 Tech/Sec (`a3b1077e`) | blocker | pre-code | `design.md`/`proposal.md`/`plan.md`/`tasks.md`/`tests.md` (`PROT-009`) 误将契约边界写为“运行时零 `serde_json` 依赖”，与 `crates/contract/Cargo.toml` & `codec.rs` & `docs/dependencies.md` 冲突 | pre-code（修正为“零新增外部运行时依赖、公开 DTO 零 `RawValue` 暴露、保留既有 `serde`+`serde_json` 用于 `codec` 同步编解码”） | closed | 原 R1 Tech/Sec (`a3b1077e`) 核验关闭 |
| R1-TS-002 | R1 Tech/Sec (`a3b1077e`) | blocker | pre-code | `WP1` 缺少 `crates/transcript/tests/` 且 `WP3` 缺少 `crates/host/tests/storage_integration.rs`，导致 `TimelineDelta` 新增字段与 `v2` 迁移破坏既有 `CSTR-002` 时产生写范围与 `Verify` 死锁 | pre-code（将 `crates/transcript/tests/` 纳入 `WP1`，将 `crates/host/tests/storage_integration.rs` 纳入 `WP3` 并明确动态化 `CSTR-002`） | closed | 原 R1 Tech/Sec (`a3b1077e`) 核验关闭 |
| R1-TS-003 | R1 Tech/Sec (`a3b1077e`) | blocker | pre-code | `control.db` `existing_ver == 0` 路径若直接套用 `init_v1_schema` 并将 `current_ver` 设为 `2` 会跳过建新表或对空库多余备份，且 `open` 当前传 `&[]` 未接入 `DEFAULT_MIGRATIONS` | pre-code（更新 `design.md` D5：空库单事务直接建齐 v2 四表且不生成多余初始备份，仅 `0 < ver < supported` 备份+迁移，`open` 接入 `DEFAULT_MIGRATIONS`） | closed | 原 R1 Tech/Sec (`a3b1077e`) 核验关闭 |
| R1-TS-004 | R1 Tech/Sec (`a3b1077e`) | major | pre-code | `design.md` D3 先查 `InFlight` 再 `.await` 查库后占位存在 TOCTOU 竞态；且对 `InternalUnavailable` 描述为二选一模糊表述 | pre-code（更新 `design.md` D3：同一次同步锁内原子完成查表+占位并配 `InFlightGuard`，明确 `InternalUnavailable` 不写入持久表与内存 LRU） | closed | 原 R1 Tech/Sec (`a3b1077e`) 核验关闭 |
| R1-TS-005 | R1 Tech/Sec (`a3b1077e`) | major | pre-code | `stage_ephemeral_blob` 若沿用 `ON CONFLICT DO UPDATE` 会允许客户端乙覆盖他人或已转正 `Blob`，且转正未显式清空 `expires_at_ms` | pre-code（更新 `design.md` D6 与 `specs/session-transcript/spec.md`：写入前防碰撞冲突拒绝覆写，`claim_for_session` 校验 `is_ephemeral = 1` 并同时置 `is_ephemeral = 0`、`expires_at_ms = NULL`） | closed | 原 R1 Tech/Sec (`a3b1077e`) 核验关闭 |
| R1-QA-01 | R1 Spec/QA (`567deaed`) | blocker | pre-code | 同 `R1-TS-001`：`auriga-contract`“运行时零 `serde_json`”前提与 `PROT-009` 断言和仓库实际源码冲突 | pre-code（同 `R1-TS-001` 对齐真实契约边界与 `PROT-009` 核查项） | closed | 原 R1 Spec/QA (`567deaed`) 核验关闭 |
| R1-QA-02 | R1 Spec/QA (`567deaed`) | blocker | pre-code | 同 `R1-TS-002` 并补充 `WP2` 遗漏 `Cargo.lock` 写范围及 `InMemoryControlStore::new()` `schema_version = 2` 对齐要求 | pre-code（补入 `Cargo.lock` 至 `WP2`、`crates/transcript/tests/` 至 `WP1`、`crates/host/tests/storage_integration.rs` 至 `WP3` 并对齐 `schema_version = 2`） | closed | 原 R1 Spec/QA (`567deaed`) 核验关闭 |
| R1-TS-M01 | R1 Tech/Sec (`a3b1077e`) | minor | pre-code | `design.md` D3 称 `sha2`/`serde_json` 已准入 `control-plane`，实际 `docs/dependencies.md` 尚待 WP2 同步登记 | pre-code（已修正 `design.md` D3 与 `proposal.md` 措辞，明确随 WP2 更新 `docs/dependencies.md`） | closed | 原 R1 Tech/Sec (`a3b1077e`) 核验关闭 |
| R1-TS-M02 | R1 Tech/Sec (`a3b1077e`) | minor | pre-code | `optionId` 字面量与匹配规则待细化，且 `CursorStream` `meta_by_anchor` 与快照 `PendingAnchor` 需保留 `approval_card` | pre-code（已更新 `design.md` D1 明确 `option_id` + `option_id_raw_json` 规则及 `meta_by_anchor` / `PendingAnchor` 保真） | closed | 原 R1 Tech/Sec (`a3b1077e`) 核验关闭 |
| R1-TS-M03 | R1 Tech/Sec (`a3b1077e`) | minor | pre-code | 同 `client_id` 并发重连断连清理误删、`ControlPlaneApp` 直接收 `&ConnectionGrant` 与 `trust.rs` `compile_fail` doctest 同步 | pre-code（已更新 `design.md` D2 & D6 及 `plan.md` `WP2`：按 `client_id` 连接归零清理、直接收 `&ConnectionGrant`、同步 doctest） | closed | 原 R1 Tech/Sec (`a3b1077e`) 核验关闭 |
| R1-QA-03 | R1 Spec/QA (`567deaed`) | minor | pre-code | `tests.md` `SESS-009` 默认容量 `3` 与“第 3 个排队即超限”不对齐 | pre-code（已在 `tests.md` `SESS-009` 显式配置 `max_queued_inputs_per_session: 2`） | closed | 原 R1 Spec/QA (`567deaed`) 核验关闭 |
| R1-QA-04 | R1 Spec/QA (`567deaed`) | minor | pre-code | `DAEM-008` 补充 `Ephemeral` 不写 `control.db` 持久表断言，且 `WP3` 暴露受控 `open_pre_authorized_channel` 测试入口 | pre-code（已补充至 `tests.md` `DAEM-008`、`design.md` D7 与 `plan.md` `WP3`） | closed | 原 R1 Spec/QA (`567deaed`) 核验关闭 |
| R1-QA-M2-01 | R1 Spec/QA (`d0f30eb8`) | major | 956a7f0d | `m2_tests.rs` `sess_008` 循环配对新 `dev-flood-{i}` 未触发重复配对广播，未真实溢出 64 槽位触发 `RecvError::Lagged` 与 `sweep_revoked_connections`（测试假阳性） | `690c9be3`（增加 `#[cfg(test)] lagged_sweeps` 计数，在无 `.await` 同步块内先撤销 `dev-3` 再 80 次重配对已有 `dev-flood` 真实溢出 64 槽位触发 `Lagged` 扫除） | closed | 原 R1 Spec/QA (`d0f30eb8`) 核验关闭；冷启动 R2 (`df785732`) `clean-pass` |
| R1-QA-M2-02 | R1 Spec/QA (`d0f30eb8`) | minor | 956a7f0d | `m2_tests.rs` `appr_002` 订阅了 `watch-fc` 但未消费校验 `SessionsSummary` 中 `pending_approvals` 最终归零 | `690c9be3`（新增 `wait_for_session_summary`，验证 `cancel`/`driver_drop` 两条路径 `pending_approvals` 由 `1` 随 `revision` 递增归 `0`） | closed | 原 R1 Spec/QA (`d0f30eb8`) 核验关闭；冷启动 R2 (`df785732`) `clean-pass` |

## Verification Results

- 受测版本：`690c9be3ee368f764dac2bf9b84aae63c62ec6df`（分支 `feat/m2-collab-idempotency-approvals`）
- 执行者与环境：独立 `openspec-tester`（`1a860989-90a3-49cf-9420-6baa42d23812`），Windows 11 本地实测；详细日志位于 `testing/runs/m2-collab-idempotency-approvals/`
- 验证命令及退出码：
  - `node testing/suites/verify-suite.mjs --change m2-collab-idempotency-approvals`（`0`，15 cases）
  - `npm run check`（`0`）：`check:spec`（8 active + 3 archived + 7 durable suites 50 cases, 44/44 scenarios）、`check:web`（`tsc --build` + `tsc --noEmit` + 8/8 测试）、`check:rust`（`rustfmt`、`clippy -D warnings`、工作区 110 passed / 0 failed / 2 ignored [`daem_006`, `daem_007`]、doctest 14/14 含 13 个 `compile_fail`）
  - `cargo test -p auriga-control-plane --locked -- --nocapture`（`0`）：26/26 单测 + 14/14 doctest（验证 `compile_fail` 真实编译报错与 `SESS-008`/`APPR-002`）
  - `npm run build:rust`（`0`）：前端与 Rust 全工作区构建通过

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| PROT-009 | openspec-tester (`1a860989`) | 690c9be3 | passed | `auriga-contract` 15/15 通过；新增指令/审批卡往返、v1 兼容、零新增依赖且公开 DTO 零 `RawValue` |
| PROT-010 | openspec-tester (`1a860989`) | 690c9be3 | passed | `ts_bindings` 零漂移，`clients/tests/contract-types.test.ts` 5 组 `// @ts-expect-error` 与 `check:web` 全绿 |
| CSTR-005 | openspec-tester (`1a860989`) | 690c9be3 | passed | Windows 实测 v1→v2 在线备份升级、失败事务回滚、空库直建 v2 无多余备份与高版本零字节拒启（Unix 待 CI） |
| CSTR-006 | openspec-tester (`1a860989`) | 690c9be3 | passed | `InMemoryControlStore` 与 `SqliteControlStore` 在 24h/512 条幂等裁剪与 `approval_audit` 唯一约束语义一致 |
| SESS-007 | openspec-tester (`1a860989`) | 690c9be3 | passed | 同步占位并发合并、同键异参冲突、跨 `clientId` 隔离、`Ephemeral` LRU 与 `InternalUnavailable` 不锁死全绿 |
| SESS-008 | openspec-tester (`1a860989`) | 690c9be3 | passed | 撤销/重配对 `Goodbye` 及 `80` 次同步重配对真实溢出 `Lagged`（`lagged_sweep_count() >= 1`）全绿 |
| SESS-009 | openspec-tester (`1a860989`) | 690c9be3 | passed | 多连接无锁共享 FIFO 排队（`max_queued_inputs_per_session: 2` 超限拒斥）与 `WatchUpdate` 递增 `revision` 全绿 |
| SESS-010 | openspec-tester (`1a860989`) | 690c9be3 | passed | `BlobLeasePort` 维持控制面零依赖，非法/越权/过期附件拦截及同 `clientId` 连接归零自动清理全绿 |
| TRNS-006 | openspec-tester (`1a860989`) | 690c9be3 | passed | Windows 实测 16 MiB 上限、先查防覆写（`BlobConflict`）、非法组合整批回滚与原子转正（Unix 待 CI） |
| TRNS-007 | openspec-tester (`1a860989`) | 690c9be3 | passed | Windows 实测越权保护、幂等释放、持久附件防误删、按归属/TTL 清理全绿（Unix 待 CI） |
| APPR-001 | openspec-tester (`1a860989`) | 690c9be3 | passed | `option_id_raw_json` 原样透传、`LocalAdmin`/`RemoteNotifier` 拒斥、伪造选项不消费与并发抢批先到唯一生效全绿 |
| APPR-002 | openspec-tester (`1a860989`) | 690c9be3 | passed | 取消/驱动断开/宿主停机失败关闭均回送 `Cancelled`，`cancel`/`driver_drop` 实测 `WatchUpdate` 归零 |
| APPR-003 | openspec-tester (`1a860989`) | 690c9be3 | passed | 控制面写失败阻断 Harness 响应与真实 `control.db` 最小审计/全日志敏感样本零泄漏全绿 |
| DAEM-008 | openspec-tester (`1a860989`) | 690c9be3 | passed | Windows 实测真实宿主 + 模拟交互式 ACP 多端排队/抢批/`Ephemeral` 不落盘/跨重启零重派发/零泄漏（Unix 待 CI） |
| DAEM-009 | openspec-tester (`1a860989`) | 690c9be3 | passed | Windows 实测临时 `Blob` 转正保留/断连清盘/周期 TTL 清理、7-Crate/四层门禁与 13 `compile_fail` 全绿（Unix 待 CI） |

- 合并后在 `main` 提交 `e403976c`，Linux/macOS 的 `CSTR-005`、`TRNS-006`、`TRNS-007`、`DAEM-008`、`DAEM-009` 及三平台常规检查均通过。真实适配器补验按 `DAEM-007` / `ACP-020` 和 `ACP-009` 分别记录。[主线 CI](https://github.com/lindongfang/Auriga/actions/runs/47046058736)
- 问题关闭依据：`R1-QA-M2-01`、`R1-QA-M2-02` 经 `690c9be3` 修复并由原 R1 Spec/QA（`d0f30eb8`）及独立 `tester`（`1a860989`）核验关闭；冷启动 R2（`df785732`）给出 `0 findings / clean-pass`。
