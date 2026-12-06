# Tasks

## 1. 无 Shell Git Worktree 隔离核心开发

- [x] 1.1 WP1 在 `crates/platform/src/worktree.rs` 实现无 Shell `git` 执行器（有界超时强杀与超限读空防孙进程阻塞）、严格 Git Ref 白名单、受控两级隔离路径生成/`gitdir`+`commondir` 解析/防越界校验与仓库/Worktree 探测创建清理原语并修复 `ManagedProcessSpec::build_clean_env` 环境净化及大小写覆盖；完成判据：`cargo test -p auriga-platform --locked` 通过且覆盖非法分支名零进程拦截、超时全树强杀与越界防误删单测。
- [x] 1.2 WP2 在 `crates/control-plane` 新增 `ports::worktree::WorktreePort`（含 `UnsupportedWorktreePort`）、扩展 `ControlStore`（`SessionRecord` 4 个 Worktree 字段与 `mark_session_worktree_cleaned`）与 `HarnessPort::evict_read_warmers_for_workspace`，在 `SessionHub` 与 `ControlPlaneApp` 实现创建/Fork 挂载、失败回滚、`cleanupWorktree` 防误删与先排空后清理编排并填充 `SessionSummary`；完成判据：`cargo test -p auriga-control-plane --locked` 通过（含 `C-01` 默认兼容、失败回滚、双轨接口单测与四层单向依赖门禁）。
- [x] 1.3 WP3 在 `crates/host` 将 `control.db` 在线迁移至 `v6`（新增 `sessions` 4 列与清理状态更新）、在 `HarnessDriverBackend`/`AcpBackend`/`CodexAppServerBackend`/`HostHarnessAdapter` 实现按工作区路径全后端驱逐 `ExternalReadWarmer`、新建 `src/worktree_adapter.rs` 并在 `HeadlessHost` 运行时完成装配；完成判据：`cargo test -p auriga-host --lib --locked` 通过（含 `v5->v6` 迁移、失败回滚、`v7` 零触碰拒启及跨后端驱逐单测）。
- [x] 1.4 WP4 新增 `crates/host/tests/git_worktree_isolation.rs` 端到端集成测试并完成全工作区构建与检查（含 `clients/*` 与 `crates/contract` 零改动核验）；完成判据：`cargo test -p auriga-host --test git_worktree_isolation --test workspace_dependency_rules --locked`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 与 `cargo test --workspace --all-targets --all-features --locked` 全部通过。

## 2. 集成验收与交付检视

- [x] 2.1 WP1 WP2 WP3 WP4 固定本地分支受测集成 `commit SHA`，由不继承开发对话的独立 `tester` 与独立 `reviewer` 并行完成集成验收与靶向收敛检视；完成判据：`tests.md` 必需用例通过、全部有效高危问题完成两步收敛闭环且摘要回填 `plan.md`。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（本节保持普通列表，严禁使用 `- [ ]` 或 `- [x]`）：① 同步增量规范至 `openspec/specs/host-platform/spec.md`、`openspec/specs/control-store/spec.md` 与 `openspec/specs/session-execution/spec.md` → ② 移动变更目录至 `openspec/changes/archive/YYYY-MM-DD-git-worktree-isolation/` 并补齐变更内指向外部的相对链接层级 → ③ 合并新增用例至主归属 `testing/suites/{host-platform,control-store,session-execution}/tests.md` 并更新 `Source definitions` 与四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 校验全绿。
