# Design: 工作区沙箱文件列表、按需 Git 变更统计与自适应只读源码读取（B-07）

## Context

- 前置契约单 `#300`（`C-02`，PR `#319`）已合入 `origin/main`（`333fd782`）：
  - `auriga-contract` 已定义 `WORKSPACE_READ_FILE_MAX_BYTES`（`524_288`）、`WORKSPACE_READ_FILE_INLINE_MAX_BYTES`（`131_072`）、`WorkspaceFileChangeKind`、`WorkspaceFilesListParams` / `WorkspaceFilesListResult`、`WorkspaceReadFileParams` / `WorkspaceReadFileResult` 及全部自定义脱敏 `Debug`；
  - `auriga-control-plane` 已将 `WorkspaceFilesList` / `WorkspaceReadFile` 归类为 `CommandDurability::Ephemeral`，在 `dispatch_admin_or_read_command` 中强制校验 `ClientReadToken`（拒斥 `LocalAdmin` 与 `RemoteNotifier`），并在 `app/mod.rs` 预留了返回 `CapabilityUnsupported` 的占位方法。
- 业务动机、成功判据与物理边界见 [proposal.md](proposal.md)。

## Goals / Non-Goals

**Goals:**
- 通过 `crates/control-plane/src/ports/workspace.rs` 窄端口保持控制面与操作系统/Git/文件系统实现及 `auriga-transcript` 零耦合，遵守 `workspace_dependency_rules.rs` 全工作区单向依赖门禁。
- 在 `crates/host/src/workspace_fs.rs` 实现跨平台（Windows / macOS / Linux）严格工作区沙箱、`ManagedProcessRegistry` 无 Shell 受管 Git 状态/统计采集、变更优先有界预算控制及「`<= 128 KiB` 内联 + `128..=512 KiB` 短期只读 `ws-*` Blob 旁路」自适应读取，并在 `crates/host/src/runtime.rs` 装配进 `ControlPlaneApp`。
- 复⽤既有的 `TranscriptStore` 临时 Blob 存储/到期清理与 `blob_read.rs` 下行读取端点（桌面 `auriga-blob://` 与远程 `/api/access/v1/blobs`），做到零数据库 Schema 变更、零 `clients/*` 改动、零 `crates/contract` 改动、零敏感路径/正文日志泄露。

**Non-Goals:**
- 不修改任何 `clients/*` 文件（前端工作区文件树与 `源码 / Split Diff` 审阅弹窗分别归属 `#311` `F-05` 与 `#313` `F-06`）。
- 不引入常驻全盘 `fs watch` 监听，不修改 `control.db` 或 `transcript.db` 的 SQLite Schema 版本。
- 不在本变更修改 `crates/contract` 线格式、不实现 `elicitation_respond`（归属 `#306`）。

## Decisions

### 1. 控制面依赖反转端口与会话校验（`crates/control-plane`）

1. **窄端口定义（`crates/control-plane/src/ports/workspace.rs`，严禁引入 `crate::domain` 或 `crate::ingress`）**：
   - `WorkspaceFilesListRequest`：`session_id: String`、`canonical_workspace_path: String`、`changed_only: bool`、`path_prefix: Option<String>`（手写脱敏 `Debug`，隐匿 `canonical_workspace_path` 与 `path_prefix`）。
   - `WorkspaceReadFileRequest`：`session_id: String`、`canonical_workspace_path: String`、`path: String`、`include_base: bool`（手写脱敏 `Debug`，隐匿 `canonical_workspace_path` 与 `path`）。
   - `pub trait WorkspaceFsPort: Send + Sync`：
     - `fn list_files(&self, req: &WorkspaceFilesListRequest) -> Result<WorkspaceFilesListResult, ContractErrorCategory>;`
     - `fn read_file(&self, req: &WorkspaceReadFileRequest) -> Result<WorkspaceReadFileResult, ContractErrorCategory>;`
   - `pub struct NoopWorkspaceFsPort;`：两个方法均返回 `Err(ContractErrorCategory::CapabilityUnsupported)`，用于纯内存单测及未注入工作区适配器的场景。
2. **编排入口（`crates/control-plane/src/app/mod.rs`）**：
   - `ControlPlaneApp` 新增 `workspace_fs: Arc<dyn WorkspaceFsPort>`（默认 `Arc::new(NoopWorkspaceFsPort)`）与 `pub fn with_workspace_fs(mut self, workspace_fs: Arc<dyn WorkspaceFsPort>) -> Self`。
   - `workspace_files_list(&self, _read: &ClientReadToken, params: WorkspaceFilesListParams)` 与 `workspace_read_file(&self, _read: &ClientReadToken, params: WorkspaceReadFileParams)` 执行统一校验序列：
     1. 校验 `params.session_id.trim().is_empty()` → `Err(ContractErrorCategory::InvalidRequest)`；
     2. 校验 `self.session_hub.is_deleting_session(&params.session_id)?`（若正在并发硬删除返回 `Err(ContractErrorCategory::InvalidRequest)`）；
     3. 在 `spawn_blocking` 中查询 `self.control_store.get_session(&session_id)`（`None` → `InvalidRequest`）及 `self.control_store.get_workspace(&session.workspace_id)`（`None` → `InvalidRequest`），取得可信物理路径 `workspace.canonical_path`（绝不信任客户端传来的任意工作区路径）；
     4. 在 `tokio::task::spawn_blocking` 中调用 `workspace_fs.list_files(&req)` / `workspace_fs.read_file(&req)`（`JoinError` 映射为 `ContractErrorCategory::InternalUnavailable`）。
   - **取舍**：同步 Trait + 控制面 `spawn_blocking` 与现有 `ControlStore`、`BlobLeasePort`、`SnapshotReadSource` 保持一致风格，避免为短期文件系统调用引入 `async-trait` 宏或额外堆分配 `BoxFuture`。

### 2. 沙箱路径校验与防逃逸规则（`crates/host/src/workspace_fs.rs`）

1. **工作区根目录校验**：
   - 使用 `auriga_platform::paths::canonicalize_workspace_path(Path::new(&req.canonical_workspace_path))` 再次规范化并验证 `canonical_root.is_dir()`，任何失败返回 `ContractErrorCategory::InvalidRequest`。
2. **相对路径归一化（`normalize_relative_path(raw, allow_empty)`）**：
   - 拒绝：包含 `\0` 或任意控制字符（`c.is_control()`）、以 `/` 或 `\` 开头、包含 Windows 盘符前缀（如 `C:`）、`#[cfg(windows)]` 任意分段包含 `:`（防 NTFS Alternate Data Streams 如 `file.txt:stream`）、任意 `..` 分段、任意大小写不敏感 `.git` 分段；
   - 将 `\` 统一归一化为 `/`，跳过空分段（多余斜杠）与 `.` 分段；若 `allow_empty == false` 且归一化为空串，返回 `InvalidRequest`。
3. **物理路径防逃逸与读取（`workspace_read_file`）**：
   - 目标物理拼接路径 `candidate = canonical_root.join(rel_path_os)`；
   - **已存在文件**：经 `canonicalize_workspace_path(&candidate)` 解析真实路径，严格校验 `canonical_target.starts_with(&canonical_root)` 且 `canonical_target != canonical_root` 且 `canonical_target.is_file()`；若目标本身经过任何指向外部的符号链接（Unix `symlink` / Windows 文件 symlink / 目录 Junction），`canonicalize_workspace_path` 会解出外部真实路径并被 `starts_with(&canonical_root)` 拦截返回 `InvalidRequest`；随后通过 `auriga_platform::open_readonly_share_delete(&canonical_target)` 打开句柄，`metadata().len()` 若 `> WORKSPACE_READ_FILE_MAX_BYTES` 立即返回 `exceeds_size_limit: true` 而不读入全文，否则最多读 `WORKSPACE_READ_FILE_MAX_BYTES + 1` 字节兜底并发放大。
   - **不存在文件（支持已删除文件基线对比）**：检查 `candidate` 是否本身为悬空软链（`symlink_metadata` 存在且为 symlink 但目标不存在 → 立即拦截返回 `InvalidRequest`）；同时沿 `candidate` 父目录逐级检查每一段已存在父目录是否包含悬空软链，并对最近已存在祖先目录调用 `canonicalize_workspace_path`，确保仍在 `canonical_root` 内部（防止经过外部 Junction/软链目录探测外部不存在路径）；仅当 `req.include_base == true` 且 Git `HEAD` 存在该相对路径时视作已删除文件（当前内容为空、返回 `HEAD` 基线），否则返回 `InvalidRequest`。

### 3. 无 Shell 受管 Git 执行器与状态/统计解析

1. **可执行文件定位与环境隔离**：
   - 查找顺序：`git_executable_override`（测试可控注入） → `LoginEnvProvider::cached_snapshot()`（同步只读访问 `self.cell.get()`，完全非阻塞，避免在 `spawn_blocking` 中阻塞冷路径或依赖 Tokio 运行时） → 当前进程 `std::env::var_os("PATH")`。同步在 `crates/host/src/login_env.rs` 为 `LoginEnvProvider` 补充 `pub fn cached_snapshot(&self) -> Option<&LoginEnvSnapshot>`。
   - **关键平台差异（`[Lens-Platform]`）**：Windows 下 `auriga_platform::process::ManagedProcessRegistry` 通过 `CreateProcessW` 显式传入 `lpApplicationName`（不隐式搜 `PATH`），且不能误匹配 `PATH` 中无扩展名的 `git` 脚本，因此 Windows 下必须按 `PATH` 目录顺序显式匹配 `git.exe` 规范绝对路径再填入 `ManagedProcessSpec::executable`；Unix 仅接受 `is_file()` 且具备可执行权限位（`mode & 0o111 != 0`）的 `git`。
   - 构造 `ManagedProcessSpec`：`stdin = ProcessStdio::Null`、`stdout = ProcessStdio::Piped`、`stderr = ProcessStdio::Null`（避免无人读取 `stderr` 导致缓冲区满死锁）、`cwd = Some(canonical_root.clone())`，`env_overrides` 强制设置 `GIT_OPTIONAL_LOCKS=0`、`GIT_TERMINAL_PROMPT=0`、`LC_ALL=C`。
2. **有界超时、输出上限与整树回收**：
   - 通过 `process_registry.spawn_captured(&spec)` 拉起，在独立读线程从 `stdout` 读取最多 `MAX_GIT_OUTPUT_BYTES + 1`（`4 MiB + 1`）字节（超限立即丢弃读端关闭管道）；
   - 主线程按 `git_timeout`（默认 `5s`）调用 `wait_timeout` / 非阻塞轮询，一旦超时或读线程触发输出超限，立即调用 `group.terminate_and_wait(Duration::from_secs(2))` 终止整棵进程树并 `join` 读线程。
3. **无转义 NUL 分隔解析**：
   - 先执行 `git -c core.quotepath=false rev-parse --show-toplevel --show-prefix` 确认仓库根及当前工作区在仓库内的相对前缀 `repo_prefix`（解决会话打开于 Git 仓库子目录的场景）；失败或工作区外仓库直接安全降级为非 Git 模式；
   - 执行 `git -c core.quotepath=false status --porcelain=v1 -z -uall -- .`：按 `NUL` 分隔逐项解析两字符状态码（映射为 `Added` / `Modified` / `Deleted`；`R`/`C` 重命名与拷贝消费第二段原路径并按新路径归类为 `Added`；忽略 `!!`/子模块外部项，按 `repo_prefix` 裁剪并经过 `normalize_relative_path` 过滤；若指定 `path_prefix` 则按路径段边界匹配 `path == prefix || path.starts_with(&format!("{prefix}/"))`，避免误匹配同前缀目录）；
   - 执行 `git -c core.quotepath=false diff --numstat -z HEAD -- .`：解析 `add\tdel\t<path>\0` 与重命名 `add\tdel\t\0<old>\0<new>\0` 格式，**同样按 `repo_prefix` 裁剪并经 `normalize_relative_path` 过滤**（确保工作区处于 Git 仓库子目录时 `additions`/`deletions` 仍能精准对齐 `status` 条目）；遇到 Git 对二进制文件输出的 `-\t-\t<path>\0` 占位符时视作 `None` 安全跳过（不导致整条命令失败）；大整数钳制为 `u32::MAX`；若仓库尚无 `HEAD` 提交则自动跳过 `HEAD` diff、保留 `status` 中的 `Added` 状态；
   - 执行 `git -c core.quotepath=false show HEAD:<git_rel_path>` 获取基线字节，同样施加 `WORKSPACE_READ_FILE_MAX_BYTES + 1` 读取硬上限。

### 4. 有界预算工作区遍历与变更优先裁剪

1. **深度受限遍历与目录跳过**：
   - 使用显式栈进行 BFS/DFS 目录枚举（`max_walk_depth` 默认 `16`，`MAX_WALK_SCANNED_ENTRIES = 50_000`），仅通过 `fs::symlink_metadata` 识别文件/目录类型，**绝不跟随目录符号链接/Junction 递归展开**；对于符号链接文件仅当 `canonicalize_workspace_path` 仍在 `canonical_root` 内才收录。
   - 自动跳过重型构建与元数据目录（大小写敏感/Windows 大小写不敏感匹配：`.git`、`node_modules`、`target`、`dist`、`build`、`.next`、`.nuxt`、`.venv`、`venv`、`__pycache__`、`.turbo`、`.cache`）。
   - 若指定 `path_prefix`，目录遍历阶段同步按路径段边界（`path == prefix || path.starts_with(&format!("{prefix}/"))`）裁剪目录并精确匹配目标条目，避免误命中同前缀兄弟目录。
2. **三重预算与变更优先装填**：
   - 三重硬封顶：条目数 `max_list_entries`（默认 `2_500`）、累计路径 UTF-8 字节 `max_list_path_bytes`（默认 `160 * 1024`）、保守 JSON 帧估算上限 `MAX_WORKSPACE_FILES_FRAME_BUDGET_BYTES`（`200 * 1024`，逐条累计实测 `serde_json::to_vec(entry).len()` 含逗号与外层 `ServerFrame` 包装开销，确保最终编码帧严格 `< MAX_CONTROL_FRAME_BYTES = 256 KiB`）；
   - 先将全部变更文件（按字典序排序）在预算内优先装入（即使极其极端的工作区变更路径总和接近 `200 KiB` 也不会溢出 `256 KiB` 控制帧；仅当无法再塞入时设 `truncated = true`）；再装入未变更背景文件，任一预算触发即停止并置 `truncated = true`；结果按 `path` 字典序稳定输出，`total_count` 记录本次可见候选总数（含因预算未装入的条目）。

### 5. 二进制嗅探、自适应内联 vs 短期只读 `ws-*` Blob 分流与 GC

1. **二进制嗅探与超限校验**：
   - 对当前文件字节与可选 `HEAD` 基线字节各自检查：
     - 字节长度 `> WORKSPACE_READ_FILE_MAX_BYTES`（`512 KiB`）→ 立即置 `exceeds_size_limit: true`、`content: None`、`base_content: None`、`content_blob_id: None`、`base_content_blob_id: None`；
     - 前 `8 KiB`（`BINARY_SNIFF_BYTES`）含 `0x00` 字节，或全文非合法 UTF-8（`std::str::from_utf8` 失败）→ 置 `is_binary: true`，不返回文本与 Blob；
   - 注：若当前文件或基线任一为二进制或超限，均整响应安全降级标记对应标志位且不外泄原始二进制字节。
2. **自适应分流策略**：
   - 计算 `inline_total = current_bytes.len().saturating_add(base_bytes.as_ref().map_or(0, Vec::len))`；
   - **路径 A（内联直返 + JSON 膨胀防溢出兜底）**：当 `inline_total <= WORKSPACE_READ_FILE_INLINE_MAX_BYTES`（`128 KiB`）时，先构造内联候选响应并用 `serde_json::to_vec` 测算其序列化载荷字节（预留外层 `ServerFrame` 信封安全余量，要求结果 JSON 字节 `<= MAX_WORKSPACE_FILES_FRAME_BUDGET_BYTES` 即 `200 KiB`；常规文本远低于该上限可直接内联直返，而包含大量 `"`/`\`/控制字符导致 JSON 转义膨胀 `2x–6x` 的边界文本将自动触发安全降级）；仅当序列化后未越过 `200 KiB` 安全预算时才直接内联返回 `content` / `base_content`，`*_blob_id` 均为 `None`；
   - **路径 B（短期只读 `ws-*` Blob 旁路）**：`inline_total > 128 KiB` 或触发上述 JSON 膨胀兜底（且单份均 `<= 512 KiB`）：
     - 若某侧文本为空串 `""`（例如已删除文件的当前文本或新建空基线），保留内联 `Some(String::new())` 且不写 0 字节 Blob 文件；
     - 对非空文本侧生成 `ws-<32hex>`（调用两次 `auriga_platform::random::generate_host_boot_id()` 拼接 128-bit 密码学随机十六进制小写串，满足 `16..=64` 位校验且不在 `TranscriptStore` `cm-`/`tz-`/`df-` 保留前缀内）；
     - 以内部保留归属 `owner_client_id = "__auriga_workspace_readonly__"`、`media_type = "text/plain; charset=utf-8"`、`expires_at_ms = now_ms + ws_blob_ttl_ms`（默认 `300_000 ms`）调用 `blob_lease.stage_ephemeral_blob` 落盘；
     - **安全性**：前端/外部客户端在 `Hello` 握手中的 `client_id` 均绑定设备或 `"local:owner"` 等权威前缀，无法冒充 `"__auriga_workspace_readonly__"`，因此尝试通过 `claim_for_session` 转正或 `release_ephemeral` 删除 `ws-*` 会被 `TranscriptStore` 归属核验原子拒绝，且客户端断连清理 `release_owner_leases` 不会误删 `ws-*`；
     - **可读取性与 GC**：`blob_read.rs`（服务桌面 `auriga-blob://` 与远程 `/api/access/v1/blobs`）仅隔离 `tz-*` 并按合法 UTF-8 前缀自动输出 `text/plain; charset=utf-8`，故无需改动 `blob_read.rs` 或 `remote_gateway_adapter.rs` 即可跨双端安全读取；TTL 到期后由宿主已有后台任务 `spawn_ephemeral_blob_purge_task` 周期调用 `purge_expired` 自动回收；
     - **原子回滚**：若双份写入（`content` 成功而 `base_content` 写入失败），立即调用 `blob_lease.release_ephemeral(first_blob_id, WS_BLOB_INTERNAL_OWNER)` 回滚，避免孤儿残留。

### 6. 全链路脱敏与零日志泄露

- `WorkspaceFilesListRequest`、`WorkspaceReadFileRequest`、`HostWorkspaceFsAdapter` 均手写 `fmt::Debug`，绝不输出工作区根路径、相对路径、`path_prefix` 或源码文本；
- 模块内部不打印包含文件路径或文件内容的 `tracing` 日志，错误返回仅使用 `ContractErrorCategory` 枚举变体与静态中文提示。

## Risks / Trade-offs

- [超低预算或超大变更集工作区下变更文件自身逼近 `200 KiB` JSON 帧预算] → 在装填变更文件循环中同样检查 `MAX_WORKSPACE_FILES_FRAME_BUDGET_BYTES` 硬底线，若连变更文件也触及硬底线则截断并置 `truncated: true`，确保任何情况都不违反 `256 KiB` 控制帧硬上限。
- [Windows 非管理员环境下无法创建传统符号链接，需确保 Junction 与跨平台软链均被拦截] → 在路径校验中使用标准库 `fs::canonicalize`（在 Windows 可解析目录 Junction 与 symlink 为真实物理卷路径），并在测试中使用 `#[cfg(windows)]` `cmd /c mklink /J`（无需管理员权限）及 `#[cfg(unix)]` `std::os::unix::fs::symlink` 实测逃逸拦截。
- [既有 `C-02` 占位单测 `prot_034_035_c02_control_plane_stubs_durability_and_auth` 原先断言未注册会话返回 `CapabilityUnsupported`] → 在 `crates/control-plane/src/tests.rs` 同步更新为：`workspace_files_list` / `workspace_read_file` 对未注册会话返回 `InvalidRequest`，对已注册会话但默认 `NoopWorkspaceFsPort` 返回 `CapabilityUnsupported`，保留 `elicitation_respond` 占位断言。
