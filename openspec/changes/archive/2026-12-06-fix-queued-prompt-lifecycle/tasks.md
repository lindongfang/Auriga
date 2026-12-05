# Tasks

## 1. 协议契约、控制面队列与前端修复实现

- [x] 1.1 WP1 扩展 `UserPromptStatus` 与 `TimelineDelta`/`TimelineHistoryItem` 可选 `prompt_status` 字段，重新生成 `contract.ts` 与 `auriga-protocol.v1.schema.json`，更新 `v1` 样本并在 `crates/transcript` 与 `crates/host/src/snapshot_adapter.rs` 透传读写（含单测与注释同步）；完成判据：`cargo test -p auriga-contract -p auriga-transcript --all-targets --all-features --locked` 退出码为 `0` 且无契约漂移
- [x] 1.2 WP2 执行 Red Check 复现后，将 `BlobLeasePort::claim_for_session` 收口至 `SessionActor` 并实现 `drain_queued_prompts_as_cancelled`（覆盖 `session_cancel`、前序 `Failed`、出队派发失败与 `handle_shutdown`），补充控制面单测与 `HeadlessHost` 真库集成测试及实现注释；完成判据：`cargo test -p auriga-control-plane -p auriga-host --all-targets --all-features --locked`（含 `workspace_dependency_rules`）退出码为 `0`
- [x] 1.3 WP3 扩展 `@auriga/contract-client` 投影器透传 `promptStatus`，在桌面端 `MessageCard` 以零 `innerHTML` 渲染「已取消（未派发）」徽章并完善 `mock-transport.ts`、TS 正反类型断言、Vitest 单测与 Playwright 双内核 E2E（含文档与样式防线）；完成判据：`npm run check:web` 退出码为 `0` 且双内核全绿

## 2. 集成验收与交付检视

- [x] 2.1 WP1 WP2 WP3 锁定隔离功能分支干净的受测集成 `commit SHA`，运行全量 `npm run check:spec`、`npm run check:web`、`npm run check:rust` 并交独立 `tester` 与独立 `reviewer` 并行验收与检视收敛；完成判据：必需用例全部通过、高危问题全部闭环且精简验证摘要写入 `plan.md`

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地纯文档提交内完成收尾（严禁使用任务复选框）：① 将 `specs/client-protocol/spec.md`、`specs/session-execution/spec.md`、`specs/desktop-workbench/spec.md` 增量同步合并至 `openspec/specs/` 对应主规格 → ② 将变更目录移至 `openspec/changes/archive/2026-12-06-fix-queued-prompt-lifecycle/` 并补齐内部指向外部相对链接的一层 `../` → ③ 将 `PROT-025`、`SESS-020`、`SESS-021`、`WKBN-018` 合入对应主能力 `testing/suites/<capability>/tests.md` 并追加 `Source definitions`、更新 `Stable IDs` 与四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 校验全绿（不执行 `git push`）。
