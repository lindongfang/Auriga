# 技术选型、依赖准入与许可证边界

本文定义 **Auriga** 在 Rust 工作区、桌面前端工作区及仓库工程层面的第三方依赖准入原则、准入技术栈与编译特性约束，以及许可证与供应链合规要求。

- 工作区内部模块划分与单向依赖规则见 [后端模块职责](architecture/modules.md) 与 [前端模块与样式架构](architecture/frontend.md)；
- 三平台系统原语调用与安全隔离机制见 [三平台原语与宿主生命周期](architecture/platform.md) 与 [安全与威胁模型](architecture/security.md)；
- 当前工作区实际已启用的依赖与精确版本号以根 [Cargo.toml](../Cargo.toml)（及 `Cargo.lock`）、[clients/package.json](../clients/package.json)（及 `clients/package-lock.json`）和根 [package.json](../package.json)（及 `package-lock.json`）为唯一权威，不在本文重复抄写版本号；各技术栈随能力落地纳入的时间节奏见 [演进路线图](roadmap.md)。

## 1. 依赖准入原则

1. **最小必要与锁文件固化**：仅在标准库或现有已准入库无法可靠满足时引入第三方依赖；所有 Rust 与前端依赖必须固定于锁文件，并通过自动化供应链漏洞与许可证审计（`npm audit` 与 `cargo-deny`）。
2. **密码学与 TLS 严禁自研**：网络传输、设备身份认证与推送摘要加密固定采用已审计的 RustCrypto 家族与 `rustls`（显式固定 `ring` 密码学后端，关闭 `aws-lc-rs` 与 OpenSSL），严禁手写椭圆曲线、AEAD、哈希或随机数原语。
3. **系统调用依赖集中隔离**：操作系统级 FFI 绑定库（如 Windows `windows-sys` 及对应 Unix 系统调用封装）严格限定仅由 `crates/platform`（`auriga-platform`）直接依赖，配合全工作区 `unsafe_op_in_unsafe_fn = "deny"` 收口 `unsafe` 边界，业务与协议模块严禁直接引入系统调用依赖。
4. **Tauri 宿主插件极简克制**：桌面端仅引入 Tauri v2 核心运行时包，严禁向 WebView 挂载开放任意命令执行（`plugin-shell`）或宽泛文件系统读写的社区插件；系统原生目录选择与自定义协议流读取统一在 Rust 宿主内受控封装。

## 2. 准入技术栈与模块调用边界

### 2.1 协议契约与序列化层

| 依赖 | 允许依赖的模块 | 许可证 | 选型定位与强制特性约束 |
|---|---|---|---|
| `serde` | `auriga-contract`（及需序列化的后端模块） | MIT OR Apache-2.0 | 关闭默认特性，显式启用 `derive`、`std`；定义跨端唯一线上 JSON 格式（枚举 `snake_case`、字段 `camelCase`），反序列化边界强制执行安全整数与不变量校验。 |
| `serde_json` | `auriga-contract`、`auriga-control-plane`、`auriga-harness-driver`、`auriga-transcript`、`auriga-host` 及 JSON-RPC / 传输适配模块 | MIT OR Apache-2.0 | 显式启用 `std` 与 `raw_value` 特性；承载 `auriga-contract` 帧同步编解码、`auriga-control-plane` 幂等载荷序列化与指纹编解码、`auriga-harness-driver` `Box<RawValue>` 扩展保真与大数词法保真、`auriga-transcript` 时间线增量载荷及依赖方向门禁测试。 |
| `ts-rs` | `auriga-contract`（仅 `dev-dependencies`） | MIT | 仅启用 `serde-compat`，以 `cfg_attr(test, ...)` 挂载派生宏，在 `cargo test` 时生成并逐字校验 [contract.ts](../clients/packages/contract-client/src/generated/contract.ts) 防漂移（选用稳定版 `ts-rs` 而非预发布态 `specta` 2.x，且零产品构建依赖）。 |
| `schemars`（`1.2.3`） | `auriga-contract`（仅 `dev-dependencies`） | MIT | 严格关闭默认特性，仅启用 `derive` 与 `std` 并以 `#[cfg_attr(test, ...)]` 挂载，仅在 `cargo test -p auriga-contract` 时生成并逐字校验 [auriga-protocol.v1.schema.json](../schemas/protocol/v1/auriga-protocol.v1.schema.json)（Draft 2020-12），零产品构建与 `auriga-remote-gateway` 传递依赖污染（见 [ADR-0025](architecture/decisions.md)）。 |

### 2.2 后端运行时、存储、密码学与宿主层

| 依赖 | 允许依赖的模块 | 许可证 | 选型定位与强制特性约束 |
|---|---|---|---|
| `tokio`、`tokio-util` | `auriga-host`、`auriga-control-plane`、`auriga-harness-driver`、`auriga-remote-gateway` | MIT | 多线程异步运行时（与 Tauri v2 共用）及结构化任务树取消令牌（`CancellationToken` / `JoinSet`）；`auriga-contract` 与 `auriga-platform` 纯同步原语保持零异步运行时耦合。 |
| `rusqlite` | 存储适配层（`auriga-transcript`、`auriga-host` 控制面存储实现） | MIT | **强制启用 `bundled` 与 `backup` 特性静态编译内置 SQLite**，确保 Windows、macOS、Linux 三平台的 WAL 并发、迁移前 `rusqlite::backup::Backup` 在线备份、`incremental_vacuum` 与 JSON/FTS 行为完全一致，不依赖系统动态库。 |
| `zstd` | `auriga-transcript` | BSD-3-Clause | **关闭默认特性并严禁开启 `pkg-config` 与 `zstdmt`**，静态编译官方 C 源码；仅用于 `transcript.db` 下行重型文本透明压缩外置（`tz-*`）与只读/跨批还原流式限长解压。 |
| `RustCrypto（p256、sha2、zeroize 等）` 与 `base64` | `auriga-platform`、`auriga-transcript`、`auriga-control-plane`、`auriga-host`、`auriga-remote-gateway` | Apache-2.0 OR MIT | `auriga-transcript` 计算 `Blob` 内容 `SHA-256` 并以严格标准 `base64` 解码剥离下行内联安全光栅图像（PNG/JPEG/GIF/WebP）；`auriga-control-plane` 计算命令幂等指纹、执行 `P-256` ES256 JWS 与信任账本签名验签并用 `zeroize`（`Zeroizing`）清零定长 HPKE 摘要明文缓冲；`auriga-platform` 管理三平台 `P-256` 密钥保管、`zeroize`（`Zeroizing`）内存清零与标准/URL-Safe `base64` SPKI/JWS 编解码。 |
| `hpke` | `auriga-control-plane`、`auriga-host`（`dev-dependencies` 解密验证） | Apache-2.0 OR MIT | 纯 Rust RFC 9180 HPKE Base 模式协议栈（`default-features = false`，仅启用 `alloc`、`getrandom`、`nistp`、`chacha` 特性），基于 `DHKEM(P-256, HKDF-SHA256)` + `HKDF-SHA256` + `ChaCha20Poly1305` 为 `Watch<AttentionDigest>` 签发固定 `337 B` 密文；`auriga-host` 仅于测试中作为外部推送目标端解密验证，`auriga-contract` 与 `auriga-remote-gateway` 零引入。 |
| `rustls`、`tokio-rustls`、`rustls-pki-types`、`rcgen`、`der`、`ring` | `auriga-remote-gateway`、`auriga-host`（可选特性 `desktop-shell` 及测试端客户端） | Apache-2.0 OR ISC OR MIT | 纯 Rust Direct TLS 1.3 Only 协议栈（**显式固定 `ring` provider，物理关闭 `tls12` 与 `aws-lc-rs`**）、`der` 严格解析 X.509 叶证书 SPKI DER 与节点不可导出身份私钥适配签发 `SelfSignedSpkiPinned` 自签名证书；客户端挂载于 `auriga-host` 可选 `desktop-shell` 后方，默认无头 `auri` 零传递依赖。 |
| `hyper`、`hyper-util`、`http`、`http-body-util`、`bytes`、`futures-util`、`tokio-tungstenite`、`tungstenite` | `auriga-remote-gateway`、`auriga-host`（可选特性 `desktop-shell` 及测试端客户端） | MIT OR Apache-2.0 | 单端口 HTTP/1.1 服务与 WebSocket 帧升级协议栈（基于 `WebSocketConfig` 强制 `256 KiB` 控制帧硬上限、无静态网页路由及流式受限请求体/响应体读取；客户端仅经 `desktop-shell` 按需开启）。 |
| `tracing`、`tracing-subscriber` | 后端运行时各模块（日志初始化集中于 `auriga-host`） | MIT | 结构化诊断日志与纯标准库文件轮转（`tracing-subscriber` `>= 0.3.22` 且关闭默认特性，仅启用 `std` 与 `fmt`，严禁开启 `env-filter` 与 `ansi` 以规避 `RUSTSEC-2025-0055`、`regex-automata` 多版本冲突与遗留 Win32 绑定）；敏感字段必须经专用脱敏包装类型输出。 |
| `windows-sys` 及 Unix 系统接口库（`libc`） | 仅限 `auriga-platform` | MIT OR Apache-2.0 | 封装命名管道、UDS 对端凭据、文件独占锁、DPAPI / CNG（`Win32_Security_Cryptography`）、系统网络与路由变动监听（`Win32_NetworkManagement_IpHelper`、`Win32_NetworkManagement_Ndis`、`Win32_Networking_WinSock`）及受管进程组原语（`windows-sys` 仅开启所需最小特性集；`ring` 传递引入的旧版本于 [deny.toml](../deny.toml) `[bans.skip]` 登记豁免）。 |
| `getrandom` | `auriga-platform`、`auriga-control-plane` | MIT OR Apache-2.0 | 仅启用 `std` 特性，读取操作系统密码学安全随机熵源生成宿主启动标识、2A 在线配对窗口高熵 `pairingToken`/`pollToken`、独立随机不透明 `pushTargetId`（`pt_<32hex>`）以及 `hpke` 一次性 KEM 封装随机性（`ring` 传递引入的 `0.2.x` 与 Tauri `0.3.x` 于 [deny.toml](../deny.toml) `[bans.skip]` 登记豁免）。 |
| `tauri`（v2 核心库） | 仅限 `auriga-host` | Apache-2.0 OR MIT | 跨平台桌面窗口、原生菜单/托盘与 `auriga-blob` 自定义协议宿主容器。 |

正式依赖锁定的 `tauri = "=2.13.0"`（`default-features = false`，仅启用 `wry`、`custom-protocol`、`x11`）与构建工具 `tauri-build = "=2.8.0"`（均为 `Apache-2.0 OR MIT`，置于 `auriga-host` 可选特性 `desktop-shell` 后方）。仓库根 `[patch.crates-io]` 使用保留 MIT／Apache-2.0 原许可的 `patches/dirs-sys/` 最小补丁，以标准库等值比较移除 `option-ext` 运行依赖；[license 审计策略](../deny.toml) 仅对四项构建期脚本包精确登记 `MPL-2.0` 例外，并由 [工作区依赖方向与闭包守卫测试](../crates/host/tests/workspace_dependency_rules.rs) 对全部六大桌面目标强制验证运行时零 `option-ext`、零 `MPL-2.0` 与默认无头 `auri` 零 GUI 依赖。

### 2.3 桌面前端与仓库工程工具链

| 依赖 | 允许依赖的范围 | 许可证 | 选型定位与强制边界约束 |
|---|---|---|---|
| `TypeScript` | `clients/` 全工作区（开发期） | Apache-2.0 | 严格模式静态类型检查与 Project References 单向依赖门禁；`@auriga/contract-client` 固定 `"lib": ["ES2023"]`，严禁引入 DOM 或 `@tauri-apps/*` 类型。 |
| `solid-js`、`vite`、`vite-plugin-solid` | 仅限 `@auriga/desktop-workbench` | MIT | 无虚拟 DOM 细粒度响应式视图内核与前端构建工具。 |
| `eslint-plugin-solid` | `clients/`（开发期） | MIT | 静态阻断解构 `props`、破坏响应式追踪及 `innerHTML` 原始注入等误用。 |
| `@kobalte/core` | 仅限 `@auriga/desktop-workbench` | MIT | 无样式可访问性交互原语（替代跨平台外观分裂的原生 `<select>`、复选框等控件）。 |
| `@tauri-apps/api` | 仅限 `@auriga/desktop-workbench` 平台适配层 | Apache-2.0 OR MIT | 桌面端与 `auriga-host` 的桥接调用；业务与时间线组件通过 `HostPlatformPort` 消费，不得直接耦合底层全局对象。 |
| `vitest`、`@playwright/test` | `clients/`（开发与 CI 期） | MIT / Apache-2.0 | 前端单测及 `chromium`（Blink）+ `webkit`（WebKit）双内核跨平台样式与交互门禁。 |
| `@fission-ai/openspec`、`@commitlint/*`、`husky` | 根工程（开发与 CI 期） | MIT | OpenSpec 规范校验与 Git 提交信息门禁，不进入任何产品分发产物。 |

## 3. 许可证合规红线

- 产品运行时依赖（进入二进制或桌面安装包传递闭包）仅允许宽松开源许可证（如 `MIT`、`Apache-2.0`、`BSD-2-Clause`、`BSD-3-Clause`、`ISC`、`Unicode-3.0`）。
- 严禁在产品依赖闭包中引入传染性许可证（`GPL-*`、`AGPL-*`、`LGPL-*`（动态链接例外亦默认禁止以保持单文件静态分发纯净性）、`SSPL`）或商业限制性源码可用许可证。
- 新增任何第三方依赖时，必须在同一变更中更新锁文件、通过许可证与漏洞扫描，并在核对模块调用边界符合上表后合入。
