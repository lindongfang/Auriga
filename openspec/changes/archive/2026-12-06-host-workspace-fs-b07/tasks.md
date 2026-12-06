# Tasks

## 1. 端口、控制面编排、宿主工作区沙箱实现与自动化测试

- [x] 1.1 WP1 在 `crates/control-plane/src/ports/workspace.rs` 与 `crates/control-plane/src/ports/mod.rs` 定义脱敏只读端口 `WorkspaceFsPort` 与 `NoopWorkspaceFsPort`，在 `crates/control-plane/src/app/mod.rs` 实现 `ControlPlaneApp::with_workspace_fs`、非空/硬删除/持久工作区路径核验及 `spawn_blocking` 委托；完成判据：同步更新 `prot_034_035_c02` 断言并新增 `b07_workspace_fs_tests` 覆盖四角色鉴权、会话与工作区校验、脱敏 `Debug` 与 `Ephemeral` 分类且 `cargo test -p auriga-control-plane --locked` 通过
- [x] 1.2 WP1 在 `crates/host/src/workspace_fs.rs` 实现 `HostWorkspaceFsAdapter`（跨平台相对路径校验、`canonicalize` 与 `open_readonly_share_delete` 防穿越/外链/Junction/NTFS ADS/`.git` 拦截、无 Shell `ManagedProcessRegistry` 受管 `GIT_OPTIONAL_LOCKS=0` 状态与 `-z` numstat 解析及非 Git 降级、重型目录跳过、变更优先三重有界截断、前 `8 KiB` 二进制嗅探与 `512 KiB` 硬上限、`<= 128 KiB` 内联 vs `ws-*` 短期只读 Blob 旁路及失败回滚、全链路零路径/正文日志），并在 `crates/host/src/lib.rs` 导出；完成判据：模块中文文档注释完整且模块内置单测全部通过
- [x] 1.3 WP1 在 `crates/host/src/login_env.rs` 为 `LoginEnvProvider` 新增非阻塞同步缓存访问器 `cached_snapshot`，并在 `crates/host/src/runtime.rs` 将 `HostWorkspaceFsAdapter` 装配注入 `ControlPlaneApp`（复用 `ManagedProcessRegistry`、`HostBlobLeaseAdapter` 与 `LoginEnvProvider`），保持零 `clients/*`、`Cargo.toml`、`Cargo.lock` 与 `crates/contract/*` 改动；完成判据：`workspace_dependency_rules` 与全工作区编译通过
- [x] 1.4 WP1 在 `crates/host/tests/workspace_fs_sandbox.rs` 编写并执行真实沙箱、受管 Git、超限/二进制、有界截断帧上限、`<= 128 KiB` 内联与 `220 KiB + 220 KiB` `ws-*` 旁路、共享 Blob 下行读取、防越权认领/释放、TTL 到期自动 GC 与全程日志零泄露端到端测试（含核心安全不变量 Red Check 记录）；完成判据：`DAEM-030`、`DAEM-031`、`DAEM-032`、`npm run check:rust`、`npm run check:spec` 全部通过且 `git diff --name-only origin/main..HEAD` 零 `clients/*` 改动

## 2. 独立集成门禁与交付收尾

- [x] 2.1 WP2 固定本地分支 `feat/b07-workspace-fs` 干净受测集成 `commit SHA`，交由独立 `tester` 与独立 `reviewer` 并行完成集成交付门禁验收与收敛检视；完成判据：`DAEM-030`、`DAEM-031`、`DAEM-032` 及全量检查通过、所有有效高危问题闭环、`## Code Review` 标为 `passed` 且精简摘要写入 `plan.md`

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地纯文档提交内完成收尾（严禁使用任务复选框）：① 将 `specs/host-daemon/spec.md` 与 `specs/client-protocol/spec.md` 增量同步合并至 `openspec/specs/host-daemon/spec.md` 与 `openspec/specs/client-protocol/spec.md` → ② 将变更目录移至 `openspec/changes/archive/2026-12-06-host-workspace-fs-b07/` 并将内部指向仓库外部的相对链接补齐一层 `../` → ③ 按单一主归属能力将 `DAEM-030`–`DAEM-032` 正文与 `Source definitions` 合入 `testing/suites/host-daemon/tests.md` 并更新 `Stable IDs`、同步更新 `testing/suites/host-daemon/tests.md` 与 `testing/suites/client-protocol/tests.md` 四列 `## 需求关联` 表保持 100% 覆盖 → ④ 运行 `npm run check:spec` 校验全绿（不执行 `git push`）。
