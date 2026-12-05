# Tasks

## 1. 架构治理与多协议传输底座拆层（WP1）

- [x] 1.1 WP1 在 `docs/architecture/decisions.md` 顺延登记 `ADR-0023` 并刷新 `docs/architecture/modules.md` 中 `auriga-harness-driver` 与 `auriga-host` 模块职责边界；完成判据：文档交叉链接合法且 `npm run check:spec` 无断链错误
- [x] 1.2 WP1 完成 `crates/harness-driver` 拆层为协议中立 `DriverError`（含风控分类提示 `DriverErrorHint` 与 `AcpDriverError` 兼容别名）、`transport/{spawner,framing,router}`（严格 `\n` 分帧、4 MiB 分配前上限、`ALLOW_BLANK_LINES`、`RpcCorrelationId`、`RpcTimeout`、`PendingPermissionRegistry` 与 `on_response_sync` 读线程同步钩子）与 `engines/acp/` 并补齐 L1 单测；完成判据：`cargo test -p auriga-harness-driver --all-targets --locked` 全绿（覆盖 `ACP-001`..`ACP-012` 与 `ACP-026`）

## 2. 宿主多驱动 SPI 与门面拆层（WP2）

- [x] 2.1 WP2 将 `crates/host/src/harness_adapter.rs` 拆分为 `crates/host/src/harness_adapter/{mod.rs,spi.rs,read_pool.rs,drivers/acp_backend.rs}`，落地三段式门面骨架、`HarnessDriverBackend`、`DriverTrack` 静态定轨、跨轨 `native_session_id` 隔离校验、`ShortTtlReadPool<C>`，并在 `HeadlessHost::shutdown()` Step 3 调用 `harness_adapter.shutdown().await`；完成判据：`ShortTtlReadPool`、`DriverTrack` 隔离单测、`workspace_dependency_rules` 与 `codex_acp_interop`/`m2_*` 回归全部通过（覆盖 `ACP-027`）

## 3. 运行期加固增量与集成测试闭环（WP3）

- [x] 3.1 WP3 落地独立纯计时状态机 `TurnIdleWatchdog`（含初始审批计数同步）与 `HeadlessHostConfig` 三元组超时（`harness_approval_timeout: Option<Duration>` 默认 `None`，支持 `Some(dur)` 有限审批超时），并在 `AcpSessionPump` 落地两阶段非阻塞软取消（`cancel()` 立即返回，宽限期届满后台异步强杀受管进程组并以 `Failed` 退出泵清理句柄）；完成判据：`TurnIdleWatchdog` 单测、僵死进程软取消测试与 `ACP-016`/`ACP-017`/`ACP-022`/`ACP-023`/`ACP-028` 全部通过
- [x] 3.2 WP3 在 `NativeSessionRoute::observe_delegation` 落地 ANSI `\u001b` 与非 ASCII 转义免疫零分配字节预筛及 last-wins `Visitor` 反序列化保真，并在 `HarnessLaunchSpec`（含 `app/mod.rs`、`session_hub.rs`）、`TranscriptStore::is_claimed_session_attachment` 与 `blob_bridge.rs` 落地基于 `root_session_id` + `session_blob_refs` + `storage_kind == 'attachment'` 强归属校验及多附件内联总预算降级守卫，同步更新 `acp_025_4a` 与 `verify_acp025_degrade_and_overbudget_cases` 兼容断言；完成判据：大体积 ANSI 探针/尾部转义重复键单测、跨会话越权/`cm-*`/`tz-*`/临时 Blob 拦截与预算降级测试及 `ACP-024`/`ACP-025`/`ACP-029`/`ACP-030` 全部通过
- [x] 3.3 WP3 在独立 worktree 运行全量工程检查并提交干净的受测集成 `commit SHA`（保持 `4.1 WP4` 为未勾选状态）；完成判据：`npm run check`（`check:spec` + `check:web` + `check:rust`）全部退出码 `0`，`git status` 干净

## 4. 独立集成验收、交付检视与归档收尾（WP4）

- [x] 4.1 WP4 针对受测集成 `commit SHA` 由独立 `tester` 与独立 `reviewer` 并行完成 `ACP-001`..`ACP-030` 验收与 `[Lens-Platform] [Lens-Contract] [Lens-Security]` 靶向收敛检视，回填 `plan.md` 摘要并将门禁状态标为 `passed`；完成判据：全部有效高危问题零遗留闭环且验证证据真实写入 `plan.md`

## Workflow follow-up

- 核对 `docs/governance/pitfalls.md` 是否有满 3 次复发需晋升至 `docs/governance/hard-rules.md` 的规则，并按 `openspec/config.yaml` 归档原子四步在同一本地纯文档提交内完成收尾（不执行 `git push`）：① 同步 `specs/acp-driver/spec.md` 增量至 `openspec/specs/acp-driver/spec.md` → ② 将变更目录移至 `openspec/changes/archive/2026-12-05-harness-transport-and-multi-driver-spi/` 并修正相对链接层级与外部引用 → ③ 将 `ACP-026`..`ACP-030` 正文合入 `testing/suites/acp-driver/tests.md` 并更新 `Stable IDs`、`Source definitions` 与四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 确保全绿并保留本地提交。
