# Tasks

## 1. 协议契约、控制面占位桩与跨端类型同步

- [x] 1.1 WP1 在 `crates/contract/src/lib.rs` 新增工作区文件读取阈值常量（`WORKSPACE_READ_FILE_MAX_BYTES` / `WORKSPACE_READ_FILE_INLINE_MAX_BYTES`）、扩展 `TimelineItemKind`（`PlanChecklist` / `ElicitationCard`）与 `TimelineDelta`/`TimelineHistoryItem`、冻结 `PlanChecklistPayload` / `ElicitationCardPayload` / `ElicitationRespondParams` / `WorkspaceFilesListParams|Result` / `WorkspaceReadFileParams|Result`、闭合枚举 `ElicitationDecisionInput` 及全量自定义脱敏 `Debug`，同步更新 `ts_bindings`、`json_schema`（`44` 个变体）、`schemas/protocol/v1/README.md` 与 `v1/wire_samples.json`（含内联与 `blobId` 旁路双样本与单元测试）；完成判据：`cargo test -p auriga-contract --all-targets --all-features --locked` 退出码为 `0` 且无 TS/Schema 漂移
- [x] 1.2 WP2 在 `crates/control-plane` 为 `ElicitationRespond` / `WorkspaceFilesList` / `WorkspaceReadFile` 设置 `command_durability`、注册准入权限与 `CapabilityUnsupported` 占位路由、在 `ingress/session.rs` 增量流合并中透传 `plan_checklist` 与 `elicitation_card`，并补齐 `crates/control-plane`、`crates/transcript` 与 `crates/host` 结构体字段及控制面单测；完成判据：`cargo test -p auriga-control-plane -p auriga-transcript -p auriga-host --all-targets --all-features --locked` 退出码为 `0`
- [x] 1.3 WP3 更新 `clients/tests/contract-types.test.ts` 正负向类型断言（覆盖 `PlanChecklistPayload`、`ElicitationCardPayload`、`elicitation_respond`、`workspace_files_list`、`workspace_read_file` 内联与 Blob 旁路模式及新常量），并最小化同步 `mock-transport.ts` 占位指令分支（保持零 UI 重构）；完成判据：`npm run check:web` 退出码为 `0`

## 2. 集成验收与交付检视

- [x] 2.1 WP1 WP2 WP3 锁定功能分支 `feat/contract-workbench-c02` 干净的受测集成 `commit SHA`，运行全量 `npm run check:spec`、`npm run check:web`、`npm run check:rust` 并交独立 `tester` 与独立 `reviewer` 并行验收与检视收敛；完成判据：必需用例全部通过、高危问题全部闭环且精简验证摘要写入 `plan.md`

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地纯文档提交内完成收尾（严禁使用任务复选框）：① 将 `specs/client-protocol/spec.md` 增量同步合并至 `openspec/specs/client-protocol/spec.md` → ② 将变更目录移至 `openspec/changes/archive/2026-12-06-contract-workbench-c02/` 并补齐内部指向外部相对链接的一层 `../` → ③ 将 `PROT-033`–`PROT-035` 合入 `testing/suites/client-protocol/tests.md` 并追加 `Source definitions`、更新 `Stable IDs` 与四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 校验全绿（不执行 `git push`）。
