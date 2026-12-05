# Tasks

## 1. 协议契约、控制面占位桩与跨端类型同步

- [x] 1.1 WP1 在 `crates/contract/src/lib.rs` 扩展 `HarnessCapabilities`（`HarnessPermissionModeWire`、`models`/`defaultModel`/`permissionModes`/`defaultPermissionMode`）、并发池常量与 `HarnessConfigListResult`/`HarnessConfigUpdateParams`、会话重命名/配置更新指令、Worktree 生命周期字段、`PairingRequestDecideParams.grantedRole` 及自定义脱敏 `Debug`，同步生成 `contract.ts`、`auriga-protocol.v1.schema.json`、`schemas/protocol/v1/README.md` 与 `v1/wire_samples.json`（含单测与注释同步）；完成判据：`cargo test -p auriga-contract --all-targets --all-features --locked` 退出码为 `0` 且无 TS/Schema 漂移
- [x] 1.2 WP2 在 `crates/control-plane` 为新指令设置 `command_durability`、预置 `HarnessPort` / `HarnessSessionHandle` 默认方法及准入占位路由与未实现可选参数非静默拒绝逻辑，更新 `crates/host`（含 `HarnessRuntimeStore::update` 对可选 `max_concurrent_processes` 兼容）与全仓结构体字面量及控制面单测；完成判据：`cargo test -p auriga-control-plane -p auriga-host --all-targets --all-features --locked`（含 `workspace_dependency_rules`）退出码为 `0`
- [x] 1.3 WP3 更新 `clients/tests/contract-types.test.ts` 正负向类型断言（将原 `PROT-021` 缺失 `maxConcurrentProcesses` 的 `// @ts-expect-error` 替换为缺 `enabled`/错类型断言并新增 `maxConcurrentProcesses` 省略正向与新契约正负向断言），并最小化同步 `mock-transport.ts` 与相关前端单测（保持零 UI 重构）；完成判据：`npm run check:web` 退出码为 `0`

## 2. 集成验收与交付检视

- [x] 2.1 WP1 WP2 WP3 锁定功能分支 `feat/contract-workbench-c01` 干净的受测集成 `commit SHA`，运行全量 `npm run check:spec`、`npm run check:web`、`npm run check:rust` 并交独立 `tester` 与独立 `reviewer` 并行验收与检视收敛；完成判据：必需用例全部通过、高危问题全部闭环且精简验证摘要写入 `plan.md`

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地纯文档提交内完成收尾（严禁使用任务复选框）：① 将 `specs/client-protocol/spec.md` 增量同步合并至 `openspec/specs/client-protocol/spec.md` → ② 将变更目录移至 `openspec/changes/archive/2026-12-06-contract-workbench-c01/` 并补齐内部指向外部相对链接的一层 `../` → ③ 将 `PROT-030`–`PROT-032` 合入 `testing/suites/client-protocol/tests.md`（同步修订 `PROT-021` 中 `maxConcurrentProcesses` 可选化后的负向断言描述）并追加 `Source definitions`、更新 `Stable IDs` 与四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 校验全绿（不执行 `git push`）。
