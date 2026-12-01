# 依赖选型、许可证与底层安全边界

本文记录 **Auriga** 在 Rust 工作区与前端工作区的依赖准入原则、当前骨架基线已锁定的工程依赖，以及后续各里程碑迁入能力时必须遵守的底层安全边界。精确版本号统一以根 [Cargo.toml](../../Cargo.toml)（及 `Cargo.lock`）、[clients/package.json](../../clients/package.json)（及 `clients/package-lock.json`）和根 [package.json](../../package.json)（及 `package-lock.json`）为唯一权威，不在本文重复抄写版本号。

## 1. 依赖准入原则

- **最小必要与锁文件固化**：仅在标准库或现有已审计库无法可靠满足时引入第三方依赖；所有 Rust 与前端依赖必须固定于锁文件并通过漏洞审计（`npm audit` / 供应链检查）。
- **密码学与 TLS 严禁自研**：后续迁入网络与身份模块时，继续固定采用 RustCrypto `p256`、`sha2`、`zeroize` 与 `rustls`（显式选用 `ring` provider，关闭 `aws-lc-rs` 与 OpenSSL），不手写椭圆曲线或随机数算法。
- **平台 `unsafe` 集中隔离**：Windows 专用调用（`windows-sys`）严格限制在受控平台封装模块内，启用 `unsafe_op_in_unsafe_fn = "deny"`，所有系统句柄、Token 与 DPAPI 缓冲区必须具备 RAII 确定性清理与清零路径。
- **Tauri 插件极简克制**：桌面端接入 Tauri v2 时，仅引入核心运行时框架包，不向 WebView 挂载开放任意命令执行（`plugin-shell`）或宽泛文件系统读写的社区插件；系统原生目录选择等能力优先在 Rust 宿主内通过已审计的原生接口受控封装。

## 2. 当前基线已启用工程依赖（Stage 0 工作区骨架）

### 2.1 Rust 工作区
当前 6 个工作区 Crate（`auriga-contract`、`auriga-harness-driver`、`auriga-transcript`、`auriga-control-plane`、`auriga-remote-gateway`、`auriga-host`）仅使用 Rust 标准库完成编译期模块依赖图、能力令牌边界与 `auri` CLI 入口骨架锁死，第三方运行时依赖数为 **0**；后续随 Milestone 1–4 实施按需逐批准入并同步更新本文列表。

### 2.2 前端与仓库工程开发依赖

| 依赖 | 所属工作区 | 许可证 | 用途与边界 |
|---|---|---|---|
| `TypeScript` | `clients/` | Apache-2.0 | 全工作区严格静态类型检查与 Project References 单向依赖门禁（仅开发期；骨架基线测试直接使用 Node.js 内置 `node:test`）。 |
| `@fission-ai/openspec`、`@commitlint/*`、`husky` | 根工程 | MIT | OpenSpec 规范结构校验与 Git 提交信息门禁（仅开发与 CI 期，不进入产品产物）。 |

## 3. 预设准入的技术栈边界（随里程碑落地时纳入）

- **契约导出（Milestone 2）**：`specta`（MIT），仅用于从 `auriga-contract` 导出 TypeScript 类型定义。
- **前端构建、视图与无头原语（Milestone 3）**：`vite`（MIT）、`vitest`（MIT）、`solid-js`（MIT，细粒度响应式视图内核）、`vite-plugin-solid`（MIT）、`eslint-plugin-solid`（MIT，强制拦截解构 `props` 等响应式误用）、`@kobalte/core`（MIT，跨 WebView 无样式可访问性弹出层/选择器原语）。`@auriga/remote-companion` 严禁依赖 `@tauri-apps/*`。
- **桌面宿主容器（Milestone 4）**：`tauri` v2 核心库与 `@tauri-apps/api`（Apache-2.0 OR MIT），仅限 `auriga-host` 与 `@auriga/desktop-workbench` 使用。

## 4. 迁入底层模块时必须保持的平台安全不变量

从 `v2` 分支向新架构迁入底层实现时，以下经真实验收确立的安全边界不得退化：

1. **DPAPI 当前用户范围隔离**：节点私钥独立存储并使用 `CryptProtectData` / `CryptUnprotectData` 当前用户范围与 `CRYPTPROTECT_UI_FORBIDDEN`，严禁设置 `CRYPTPROTECT_LOCAL_MACHINE` 或回退明文。
2. **Windows Job Object 进程树归零**：子进程无 Shell 直接调用 `CreateProcessW`，以 `CREATE_SUSPENDED` 挂起绑定 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` 后恢复运行，句柄继承仅限显式 `stdio` 白名单，停机以作业对象活动进程计数归零为完成判据。
3. **双轨 SQLite 确定性停机**：数据库关闭请求与后台工作线程物理 `join` 分离跟踪，宿主进程在确认全部数据库工作线程退出前不得提前释放运行时或目录独占锁。
