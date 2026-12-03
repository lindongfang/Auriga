# Tasks

## 1. M2-1 协议契约、临时 Blob 租约与控制面/宿主开发落地

- [x] 1.1 WP1 在 `auriga-contract` 新增 `ApprovalDecide`、`BlobLeaseRelease`、`PermissionOptionWire`（双轨 `option_id` + `option_id_raw_json` + `raw_json`）、`ApprovalCardPayload`、`SessionSummary.queuedInputs`，更新 `wire_samples.json` 与 `contract.ts` 及前端强类型单测（保持零新增外部运行时依赖、公开 DTO 零 `RawValue` 暴露、保留既有 `serde`+`serde_json` 同步编解码）；完成判据：`cargo test -p auriga-contract --locked` 与 `npm run check:web` 全绿（覆盖 `PROT-009`、`PROT-010`）。
- [x] 1.2 WP1 在 `auriga-transcript` 落地 `owner_client_id`、单附件字节硬上限校验、防覆写冲突拦截、`claim_ephemeral_blobs` 原子归属转正、`release_ephemeral_blob` 幂等释放与按连接/TTL 清理，同步更新 `crates/transcript/tests/` 既有 `TimelineDelta` 字面量与集成测试及实现文档；完成判据：`cargo test -p auriga-transcript --locked` 全绿（覆盖 `TRNS-006`、`TRNS-007`）。
- [x] 1.3 WP2 在 `auriga-control-plane` 新建 `ports::blob::BlobLeasePort`，扩展 `ControlStore`（持久幂等、审批最小审计）及 `InMemoryControlStore`（`schema_version` 对齐至 `2`），扩展 `HarnessPort`（`PermissionRequested`），增强 `TrustGate`（权威 `client_id` 派生、更新 `compile_fail` doctest 签名与撤销广播）并完善四层单向静态检查、`Cargo.lock` 与依赖文档同步；完成判据：`cargo test -p auriga-control-plane --locked` 与 `--doc --locked` 全部单测及 13+ `compile_fail` doctest 通过（覆盖 `CSTR-006`）。
- [x] 1.4 WP2 在 `auriga-control-plane` 落地 `domain::ops::TwoTierIdempotencyService`（`sha2`+`serde_json`、同步原子占位防 TOCTOU、`Drop` 清理守卫、`InternalUnavailable` 不锁死）、`domain::session_hub` 严格审批先到唯一裁决/取消停机失败关闭/多连接免顶号队列，以及 `ingress` 连接注册表主动 `Goodbye` 断连（含 `Lagged` 扫除）、动态 `WatchUpdate`、`meta_by_anchor` 保留 `approval_card` 与按 `client_id` 归零清理临时 `Blob`；完成判据：`cargo test -p auriga-control-plane --locked` 全绿（覆盖 `SESS-007`~`SESS-010`、`APPR-001`~`APPR-003`）。
- [x] 1.5 WP3 在 `auriga-host` 落地 `SqliteControlStore` 空库直建 v2、v1→v2 在线备份只前进迁移与新端口实现、`HostHarnessAdapter` 反向审批桥接、`HostBlobLeaseAdapter`、`HeadlessHost` 撤销监听/周期清理任务与受控 `open_pre_authorized_channel` 入口，同步更新 `crates/host/tests/storage_integration.rs` 既有 `TimelineDelta` 构造、动态化 `CSTR-002` 版本基线并落地 `CSTR-005`/`CSTR-006`；完成判据：`cargo test -p auriga-host --lib --bins --test storage_integration --test workspace_dependency_rules --locked` 全绿（覆盖 `CSTR-005`、`CSTR-006`、`APPR-003`）。
- [x] 1.6 WP4 扩展 `crates/host/tests/mock_acp_harness.rs` 与 `support/mod.rs` 并补齐宿主级端到端协同排队、抢批、`Ephemeral` 不落盘、跨重启持久幂等重放、最小审计零泄漏、临时 `Blob` 转正/清理与全仓边界集成测试，同步更新相关实现文档；完成判据：`npm run check` 与 `npm run build:rust` 全绿，勾选 `1.1`~`1.6` 后在本地分支提交干净的受测集成 `commit SHA`（覆盖 `DAEM-008`、`DAEM-009`）。

## 2. 独立集成验收与交付检视

- [ ] 2.1 WP5 在 `1.1`~`1.6` 提交为干净本地分支集成 `commit SHA` 后（本条目在受测 `commit SHA` 中保持 `- [ ]`），交不继承开发对话的独立 `tester` 与独立双视角 `reviewer` 并行验收、靶向检视全量 `git diff` 并闭环全部问题；完成判据：全部适用用例通过、阻断问题闭环、`## Code Review` 标为 `passed` 且 `Verification Results` 回填至 `plan.md`。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一纯文档本地提交内完成收尾（严禁使用 `- [ ]` 或 `- [x]`）：① 核对 `docs/governance/pitfalls.md` 并同步增量规格至 `openspec/specs/<capability>/spec.md`（含新建 `openspec/specs/permission-approvals/spec.md`） → ② 移动变更目录至 `openspec/changes/archive/YYYY-MM-DD-<name>/`（按实际归档日期命名）并修正外链 `../` 层级及更新 `README.md`、`docs/roadmap.md` → ③ 将 `PROT-009`~`010`、`CSTR-005`~`006`、`SESS-007`~`010`、`TRNS-006`~`007`、`DAEM-008`~`009`、`APPR-001`~`003` 正文与 `Source definitions` 并入对应 `testing/suites/<capability>/tests.md` 并更新四列映射表 → ④ 运行 `npm run check:spec` 与 `npm run check` 确保全绿。
