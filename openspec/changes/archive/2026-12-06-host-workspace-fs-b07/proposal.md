# Proposal: 实现工作区沙箱文件列表、按需 Git 变更统计与自适应只读源码读取（B-07）

## Why

前置契约单 `#300`（`C-02`）已冻结 `workspace_files_list` 与 `workspace_read_file` 的线格式、脱敏 `Debug` 与 `128 KiB` / `512 KiB` 阈值常量，现需承接 GitHub Issue `#307`（`B-07`，Track B 7/8）实现工作区沙箱只读文件检视、按需无 Shell 受管 Git 变更统计与「`<= 128 KiB` 内联 + `128..=512 KiB` 短期只读 `ws-*` Blob 旁路」自适应读取闭环，在严守 `256 KiB` 控制帧硬上限与沙箱安全红线的前提下，以零 `clients/*` 改动支撑下游 `#311`（`F-05`）与 `#313`（`F-06`）。

## Success Criteria

- **SC1（沙箱边界防穿越与只读安全）**：所有路径枚举与读取严格校验已登记会话对应的规范工作区物理路径 `canonical_workspace_path`，相对路径规范化并经过物理 `canonicalize` 后验证位于工作区根目录内部，硬拦截 `../` 路径穿越、绝对路径、`.git` 内部文件、NTFS ADS（Windows）及指向工作区外部的符号链接 / Junction / 悬空软链；在 `spawn_blocking` 中以 `open_readonly_share_delete` 读取，前 `8 KiB` 嗅探拦截含 `NUL` 或非合法 UTF-8 二进制文件，执行 `512 KiB`（`WORKSPACE_READ_FILE_MAX_BYTES`）硬上限保护（超限返回 `exceedsSizeLimit: true` 而不读入全文）。
- **SC2（有界预算文件树与按需受管 Git 变更统计）**：`workspace_files_list` 与 `workspace_read_file` 强制校验 `ClientReadToken`（拒斥 `LocalAdmin` 与 `RemoteNotifier`）并归类 `Ephemeral`；按需通过无 Shell 受管子进程（`ManagedProcessRegistry`，注入 `GIT_OPTIONAL_LOCKS=0`、`GIT_TERMINAL_PROMPT=0`、`LC_ALL=C` 与有界超时/输出上限）执行 `git status` / `git diff --numstat`（非 Git 目录或缺少 `git` 时安全降级为纯深度受限遍历），自动跳过 `.git`、`node_modules`、`target` 等重型目录，施加条目数（`<= 2,500`）与累计路径字节（`<= 160 KiB`）及保守 JSON 帧预算（`<= 200 KiB`）封顶，优先 100% 保留变更文件（含 `Added | Modified | Deleted`），超预算仅截断未变更背景文件并置 `truncated: true`。
- **SC3（`<= 128 KiB` 内联 + `128..=512 KiB` 短期只读 `ws-*` Blob 自适应旁路与 GC）**：`workspace_read_file` 在当前文本 + 可选 `HEAD` 基线合计 `<= 128 KiB`（`WORKSPACE_READ_FILE_INLINE_MAX_BYTES`）时内联返回；合计 `> 128 KiB` 且单份合法（`<= 512 KiB`）时写入短期 TTL（默认 `300s`、内部保留归属、纳入宿主周期 `purge_expired` GC）的只读 `ws-*` Blob 并返回 `contentBlobId` / `baseContentBlobId`（控制帧远低于 `256 KiB`），已删除文件 `includeBase: true` 支持空当前文本 + `HEAD` 基线；复用既有共享下行读取端点（桌面 `auriga-blob://` 与远程 `/api/access/v1/blobs`）安全读出全文，且阻止客户端对 `ws-*` 进行会话转正或越权释放。
- **SC4（零日志泄露与零前端/线格式改动边界）**：全链路 `tracing` 日志与错误文案零泄露工作区路径或源码正文；逻辑集中于 `crates/control-plane/src/ports/workspace.rs`、`crates/control-plane/src/app/mod.rs`、`crates/host/src/workspace_fs.rs`、`crates/host/src/login_env.rs`（只读同步缓存访问器）与 `crates/host/src/runtime.rs`，零 `clients/*`、`Cargo.toml`、`Cargo.lock` 与 `crates/contract/*` 修改，工作区依赖单向门禁全绿。

## What Changes

- **控制面工作区只读端口与编排（`crates/control-plane/src/ports/workspace.rs`、`crates/control-plane/src/ports/mod.rs`、`crates/control-plane/src/app/mod.rs`）**：
  - 新增窄端口 `WorkspaceFsPort` 与默认占位实现 `NoopWorkspaceFsPort`（返回 `CapabilityUnsupported`），请求对象实现自定义脱敏 `Debug` 隐匿路径。
  - 在 `ControlPlaneApp` 新增 `with_workspace_fs` 装配入口，将 `workspace_files_list` / `workspace_read_file` 占位替换为完整编排：校验非空 `sessionId`、拦截并发硬删除会话、查询 `ControlStore` 获取会话所属工作区 `canonical_path`，并在 `spawn_blocking` 中委托 `WorkspaceFsPort`。
- **宿主工作区沙箱文件系统与自适应读取适配器（`crates/host/src/workspace_fs.rs`、`crates/host/src/login_env.rs`、`crates/host/src/lib.rs`、`crates/host/src/runtime.rs`）**：
  - 在 `crates/host/src/login_env.rs` 为 `LoginEnvProvider` 新增同步非阻塞缓存访问器 `cached_snapshot(&self) -> Option<&LoginEnvSnapshot>`。
  - 实现 `HostWorkspaceFsAdapter` 适配 `WorkspaceFsPort`：跨平台相对路径安全校验与 `canonicalize` 防逃逸、受限深度目录遍历与重型构建目录过滤、无 Shell 受管 `ManagedProcessRegistry` Git 执行器（`GIT_OPTIONAL_LOCKS=0` + `-z` 零歧义解析 + 超时强杀回收）、变更优先有界预算裁剪、`512 KiB` 硬上限与 `8 KiB` 二进制嗅探、`<= 128 KiB`（兼顾 JSON 序列化膨胀兜底）内联 vs `ws-*` 短期只读 Blob 旁路写入（部分失败即时回滚）。
  - 在 `runtime.rs` 无头宿主装配链中实例化并注入 `HostWorkspaceFsAdapter`，零改动 `clients/*`、`crates/transcript`、`crates/platform` 与 `crates/contract`。
- **单元与宿主沙箱集成测试（`crates/control-plane/src/tests.rs`、`crates/host/tests/workspace_fs_sandbox.rs`）**：
  - 同步更新控制面 `C-02` 占位测试断言并新增控制面编排单测；
  - 新增宿主端到端沙箱集成测试，覆盖路径穿越/软链与 Windows Junction 逃逸、`>512 KiB`/二进制文件拦截、四角色鉴权、Git 变更统计/重型目录跳过/有界截断帧上限、小文件内联与双份 `220 KiB`（共 `440 KiB`）`ws-*` 旁路、共享 Blob 下行读取与 TTL 到期 GC、防越权认领/释放及日志零泄露扫描。

## Capabilities

### New Capabilities
- 无

### Modified Capabilities
- `host-daemon`: 新增工作区沙箱只读文件列表、按需无 Shell 受管 Git 变更统计与自适应内联加 `ws-*` 短期只读 Blob 源码/基线读取规范。
- `client-protocol`: 将 `workspace_files_list` 与 `workspace_read_file` 的控制面占位行为修订为校验 `ClientReadToken` 后委托工作区只读端口真实执行（未装配端口时回退 `CapabilityUnsupported`）。

## Impact

- **受影响代码模块**：`crates/control-plane/src/ports/workspace.rs`（新增）、`crates/control-plane/src/ports/mod.rs`、`crates/control-plane/src/app/mod.rs`、`crates/control-plane/src/tests.rs`、`crates/host/src/workspace_fs.rs`（新增）、`crates/host/src/login_env.rs`、`crates/host/src/lib.rs`、`crates/host/src/runtime.rs`、`crates/host/tests/workspace_fs_sandbox.rs`（新增）。
- **前置与协同关系**：依赖已合入 `origin/main` 的 `#300`（`C-02`）；与 Track B 其他后端单正交，支撑前端 `#311`（`F-05`）与 `#313`（`F-06`），严禁修改 `clients/*`。

## Exploration

- **用户已确认需求**：通过 GitHub Issue `#307`（`[B-07]`）明确实现工作区沙箱文件列表、按需 Git 变更统计（`GIT_OPTIONAL_LOCKS=0`）、有界预算截断及「`<= 128 KiB` 内联 + `128..=512 KiB` 短期只读 `ws-*` Blob 旁路」自适应源码读取，保持零 `clients/*` 改动。
- **代码基线核实**：`origin/main`（`333fd782`）已包含 `C-02`（PR `#319`）：`crates/contract` 已冻结 `WORKSPACE_READ_FILE_MAX_BYTES`（`524_288`）、`WORKSPACE_READ_FILE_INLINE_MAX_BYTES`（`131_072`）与相关请求/响应类型及脱敏 `Debug`；`crates/transcript/src/store.rs` `stage_ephemeral_blob` 已放行非 `cm-`/`tz-`/`df-` 前缀的合法 `blob_id` 暂存并在 `purge_expired_ephemeral_blobs` 按 `expires_at_ms` 原子清理；`crates/host/src/blob_read.rs` 已统一放行非 `tz-` Blob 的安全读取与 UTF-8 嗅探。
- **术语与 ADR 复核**：已核对 [领域术语表](../../../../docs/architecture/glossary.md) 与 [架构决策记录](../../../../docs/architecture/decisions.md)，本变更遵循既有端口化分层（ADR-0013）、能力令牌鉴权及受管进程生命周期约束，无新增术语或架构级决策，无需新增 ADR。
