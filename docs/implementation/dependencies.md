# 依赖选型、许可证与底层安全边界

本文记录 **Auriga** 在 Rust 工作区与前端工作区的依赖准入原则、当前骨架基线已锁定的工程依赖，以及后续各里程碑迁入能力时必须遵守的跨平台底层安全边界。精确版本号统一以根 [Cargo.toml](../../Cargo.toml)（及 `Cargo.lock`）、[clients/package.json](../../clients/package.json)（及 `clients/package-lock.json`）和根 [package.json](../../package.json)（及 `package-lock.json`）为唯一权威，不在本文重复抄写版本号。

## 1. 依赖准入原则

- **最小必要与锁文件固化**：仅在标准库或现有已审计库无法可靠满足时引入第三方依赖；所有 Rust 与前端依赖必须固定于锁文件并通过自动化供应链与许可证审计（`npm audit` 及引入第三方 Crate 阶段同步启用的 `cargo-deny`）。
- **密码学与 TLS 严禁自研**：后续迁入网络、设备认证与推送摘要加密模块时，固定采用已审计的 RustCrypto 家族（`p256`、`sha2`、`hkdf`、`chacha20poly1305` / 标准 RFC 9180 HPKE、`zeroize`）与 `rustls`（显式选用 `ring` provider，关闭 `aws-lc-rs` 与 OpenSSL；节点自签 TLS 凭证使用经审计的 `rcgen` 或同级纯 Rust 实现），严禁手写椭圆曲线、AEAD 或随机数算法。
- **三平台系统调用与 `unsafe` 集中隔离**：Windows（`windows-sys`）、macOS 与 Linux 的底层系统调用统一收口于 `crates/platform`（Milestone 1 新建，达成 7-Crate 工作区），全工作区启用 `unsafe_op_in_unsafe_fn = "deny"`，所有系统句柄、进程组描述符与密钥材料缓冲区必须具备 RAII 确定性清理与清零路径。
- **Tauri 插件极简克制**：桌面端接入 Tauri v2 时，仅引入核心运行时框架包，不向 WebView 挂载开放任意命令执行（`plugin-shell`）或宽泛文件系统读写的社区插件；系统原生目录选择与自定义协议流读取统一在 Rust 宿主内受控封装。

## 2. 当前基线已启用工程依赖（Stage 0 工作区骨架）

### 2.1 Rust 工作区
当前 Stage 0 的 6 个初始工作区 Crate（`auriga-contract`、`auriga-harness-driver`、`auriga-transcript`、`auriga-control-plane`、`auriga-remote-gateway`、`auriga-host`）除下表外仅使用 Rust 标准库；Milestone 1 新建 `crates/platform`（`auriga-platform`）后形成 7-Crate 完整工作区，其余第三方依赖随 Milestone 1–3 按需逐批准入并同步更新本表。

| 依赖 | 使用范围 | 许可证 | 用途与边界 |
|---|---|---|---|
| `serde`（启用 `derive`、`std`，关闭默认特性） | `auriga-contract` 运行时依赖 | MIT OR Apache-2.0 | 定义跨端协议的唯一线上 JSON 格式（枚举 `snake_case`、字段 `camelCase`、时间线代际不透明字符串）；`TimelineEventStamp` 反序列化时重新执行安全整数与锚点顺序校验。 |
| `serde_json` | `auriga-contract` / `auriga-host` 仅开发期（`dev-dependencies`） | MIT OR Apache-2.0 | 线上格式往返、越界拒绝与 `cargo metadata` 依赖规则单元测试，不进入产品构建。 |
| `ts-rs`（仅启用 `serde-compat`） | `auriga-contract` 仅开发期（`dev-dependencies`，派生宏以 `cfg_attr(test, ...)` 挂载） | MIT | `cargo test` 时从 `auriga-contract` 渲染 [contract.ts](../../clients/packages/contract-client/src/generated/contract.ts) 并逐字比对，作为 Rust/TS 契约漂移门禁；64 位整数统一映射为 JS `number`（序号已在源头收紧到 `2^53 - 1`）。选用理由：原预设的 `specta` 2.x 截至准入时仍为预发布版本，`ts-rs` 为稳定版且不进入产品依赖图。 |

### 2.2 前端与仓库工程开发依赖

| 依赖 | 所属工作区 | 许可证 | 用途与边界 |
|---|---|---|---|
| `TypeScript` | `clients/` | Apache-2.0 | 全工作区严格静态类型检查与 Project References 单向依赖门禁（仅开发期；骨架基线测试直接使用 Node.js 内置 `node:test`）。 |
| `@fission-ai/openspec`、`@commitlint/*`、`husky` | 根工程 | MIT | OpenSpec 规范结构校验与 Git 提交信息门禁（仅开发与 CI 期，不进入产品产物）。 |

## 3. 预设准入的技术栈边界（随里程碑落地时纳入）

- **契约导出（已于 Stage 0 落地）**：`ts-rs` 生成 TypeScript 类型（见 2.1）；对外 JSON Schema 随 Milestone 5 协议探针宿主按需补充，届时再评估 `schemars` 等依赖。
- **后端核心异步运行时、嵌入式数据库与观测（Milestone 1）**：`tokio` 与 `tokio-util`（MIT，多线程异步运行时与结构化任务树取消令牌）、`rusqlite`（MIT，**强制启用 `bundled` 静态编译内置 SQLite**，保证 Windows、macOS、Linux 三平台的 WAL 并发、在线备份接口与 JSON/FTS 行为完全一致，不依赖发行版系统动态库）、`tracing` 与 `tracing-subscriber`（MIT，结构化脱敏日志）。
- **桌面前端构建、视图与无头原语（Milestone 3）**：`vite`（MIT）、`vitest`（MIT）、`solid-js`（MIT，细粒度响应式视图内核）、`vite-plugin-solid`（MIT）、`eslint-plugin-solid`（MIT，强制拦截解构 `props` 与 `innerHTML` 等误用）、`@kobalte/core`（MIT，跨桌面 WebView 无样式可访问性弹出层/选择器原语）。前端工作区固定保持 `@auriga/contract-client`（`lib: ["ES2023"]`，严禁依赖 `@tauri-apps/*` 或浏览器 DOM）与 `@auriga/desktop-workbench` 两个包。
- **跨平台桌面宿主容器（Milestone 3）**：`tauri` v2 核心库与 `@tauri-apps/api`（Apache-2.0 OR MIT），仅限 `auriga-host` 与 `@auriga/desktop-workbench` 使用。

## 4. 迁入底层模块时必须保持的跨平台安全不变量

向新架构迁入或新建底层实现时，以下跨平台安全边界不得退化：

1. **三平台节点私钥保管与无头降级约束**：节点私钥在 Windows 使用当前用户范围 DPAPI（`CRYPTPROTECT_UI_FORBIDDEN`，严禁 `CRYPTPROTECT_LOCAL_MACHINE`），在 macOS 使用 Keychain，在 Linux 使用 Secret Service；当 Linux 无头环境不存在系统密钥环时**默认拒绝启动**，仅允许显式指定权限为 `0600` 且属主为当前用户的密钥文件时放行，并在节点运行状态中明确标记降级保护。
2. **短路径本机 Owner 通道、非阻塞选主与对端身份核验**：宿主启动第一步执行非阻塞 `try_lock_exclusive()`，仅在内核确认锁被占时经有界退避窗口附着本机通道；Windows Named Pipe 强制核验对端当前用户 SID；macOS Unix Domain Socket 置于当前用户专属 `0700` 短临时目录（规避内核 `sun_path` **104 字节**上限，校验目录属主与非符号链接，并在数据目录锁文件中记录实际地址）并核验 `LOCAL_PEERCRED` / `getpeereid`；Linux Unix Domain Socket 置于 `$XDG_RUNTIME_DIR/auriga/` 并核验 `SO_PEERCRED`。
3. **无 Shell 拉起与标准轻量进程组回收守卫**：外部 Harness 严禁经 Shell 字符串拼接拉起，句柄继承仅限显式 `stdio` 白名单；Windows 挂起绑定 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` 作业对象，macOS 与 Linux 启动时绑定标准 Unix 独立进程组（`process_group(0)`，Linux 额外设置 `PR_SET_PDEATHSIG(SIGTERM)`），关闭时先走 ACP 协议优雅停止，超时按作业对象或 `-pgid`（`SIGTERM` → `SIGKILL`）回收受管进程组（Unix 严禁在完成 `-pgid` 信号与组排空前 `wait` 释放根子进程句柄，彻底阻断 PGID 复用误杀）。
4. **本地应用数据目录双库分置、确定性停机与会话级崩溃缺口隔离**：`control.db`、`transcript.db` 与 `Blob` 存储统一置于宿主本地系统应用数据目录（两库独立文件与独立写线程隔离，`transcript.db` 与 `blobs/` 在 macOS 标记 `NSURLIsExcludedFromBackupKey` 排除系统云同步）；宿主启动标识（用于时间线代际）必须取自操作系统随机源；数据库关闭请求与后台工作线程物理 `join` 分离跟踪，`transcript.db` 维护会话级 `active_dirty_sessions` 活跃脏表并在工作线程正常排空后清空，宿主在确认全部数据库线程退出前不得释放目录文件锁。
