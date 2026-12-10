# Tasks

## 1. 标准 ACP 按需单飞前置探测、零落盘护栏与权威文档同步

- [x] 1.1 WP1 在 `crates/host/src/harness_guardrails.rs`（新增 `HarnessRuntimeStore::data_dir`）与 `crates/host/src/harness_adapter/{spi.rs, mod.rs}` 更新 `refresh_capabilities` 接口语义并透传测试缩时冷却开关；完成判据：`cargo check -p auriga-host --tests --locked` 编译通过且无告警。
- [x] 1.2 WP1 在 `crates/host/src/harness_adapter/drivers/acp_backend.rs` 实现 `AcpHarnessProbeState` 单锁世代管理、`(harness_id, generation)` `SingleflightGroup` 探测合并、`min(request_timeout, 5s)` 有界超时、停机取消即时回收进程组、`30s` 失败冷却、`<data_dir>/runtime/acp-probe-cwd` 中立空目录（含纯内存 `Drop` 清理）、同世代非降级合并（`merge_capabilities_preserving_richer`）及对应单元测试，并同步更新 `probe_single_acp_handshake`、`start_session` 与 `resume_session`；完成判据：`cargo test -p auriga-host --lib acp_backend --locked` 全绿。
- [x] 1.3 WP1 扩充 `crates/host/tests/mock_acp_harness.rs` 探针日志、延迟/失败注入与动态模型文件能力，并在 `crates/host/tests/driver_model_permission_switch.rs` 落地 `ACP-057` 与 `ACP-058` 跨进程集成测试（覆盖单飞、中立空目录、进程归零、冷却、白名单失效、停机取消、0 Token 建连同步、非降级合并与线缆零覆写）；完成判据：`cargo test -p auriga-host --test driver_model_permission_switch --locked` 全绿且 `harness_governance_rules`、`workspace_dependency_rules` 全绿。
- [x] 1.4 WP1 同步更新 `docs/architecture/harness.md`（第 2、5 条与顶部导言）及 `docs/architecture/decisions.md`（`ADR-0028`），在锁定受测集成 `commit SHA` 前跑通 `npm run check:spec`、`npm run check:web` 与 `$env:CARGO_BUILD_JOBS="2"; npm run check:rust` 全量验证并勾选 `1.x` 提交本地功能分支；完成判据：三项全量门禁退出码 `0` 且 `git status` 干净无无关文件。

## 2. 集成验收与交付检视

- [ ] 2.1 WP2 固定本地分支受测集成 `commit SHA`，由不继承开发对话的独立 `tester` 与独立 `reviewer` 并行执行 `ACP-057`/`ACP-058` 实测、全量回归与 `[Lens-Harness]` `[Lens-Platform]` 两步收敛检视；完成判据：门禁 `passed`、阻断问题全闭环且摘要回填 `plan.md`。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一纯文档本地提交内完成收尾（本节保持普通列表，严禁使用 `- [ ]` 或 `- [x]`）：① 将增量 `specs/acp-driver/spec.md` 合并至 `openspec/specs/acp-driver/spec.md` → ② 将变更目录移至 `openspec/changes/archive/2026-12-10-standard-acp-ondemand-probe-460/` 并修正相对链接层级 → ③ 将 `ACP-057`/`ACP-058` 正文、Stable IDs、升序 `Source definitions` 与四列映射合入 `testing/suites/acp-driver/tests.md` → ④ 运行 `npm run check:spec` 校验全绿并确认 `git diff <tested-sha>..HEAD` 零产品/测试代码改动。
