# 依赖准入与许可证边界

本文维护依赖准入规则与特殊限制。技术选型见[总体架构](overview.md)和[架构决策](decisions.md)。

- 工作区内部模块划分与单向依赖规则见 [后端模块职责](backend/overview.md) 与 [前端模块与样式架构](frontend/overview.md)；
- 三平台系统原语调用与安全隔离机制见 [三平台原语与宿主生命周期](backend/platform.md) 与 [安全与威胁模型](security.md)；
- 当前工作区实际已启用的依赖与精确版本号以各包清单、根 [Cargo.toml](../../Cargo.toml)（及 `Cargo.lock`）、[clients/package.json](../../clients/package.json)（及 `clients/package-lock.json`）和根 [package.json](../../package.json)（及 `package-lock.json`）为唯一权威，不在本文重复抄写版本号。

## 1. 依赖准入原则

1. **最小必要与锁文件固化**：仅在标准库或现有已准入库无法可靠满足时引入第三方依赖；所有 Rust 与前端依赖必须固定于锁文件，并通过自动化供应链漏洞与许可证审计（`npm audit` 与 `cargo-deny`）。
2. **密码学与 TLS 严禁自研**：网络传输、设备身份认证与推送摘要加密固定采用已审计的 RustCrypto 家族与 `rustls`（显式固定 `ring` 密码学后端，关闭 `aws-lc-rs` 与 OpenSSL），严禁手写椭圆曲线、AEAD、哈希或随机数原语。
3. **系统调用依赖集中隔离**：操作系统级 FFI 绑定库（如 Windows `windows-sys` 及对应 Unix 系统调用封装）严格限定仅由 `crates/platform`（`auriga-platform`）直接依赖，配合全工作区 `unsafe_op_in_unsafe_fn = "deny"` 收口 `unsafe` 边界，业务与协议模块严禁直接引入系统调用依赖。
4. **Tauri 宿主插件极简克制**：桌面端仅引入 Tauri v2 核心运行时包，严禁向 WebView 挂载开放任意命令执行（`plugin-shell`）或宽泛文件系统读写的社区插件；系统原生目录选择与自定义协议流读取统一在 Rust 宿主内受控封装。

### 供应链检查的数据要求

按[外部数据复用规则](operations.md#4-验收中的外部数据复用)区分固定依赖包和会更新的风险数据。日常开发及允许等价验证的独立验收中，动态公告、撤回索引分别以最近一次官方核实后 **24 小时内** 为限。若上游或验收计划要求更严，按更严条件执行。正式 CI 和发布保留在线检查。

- Rust 默认执行 `npm run check:supply:rust`。只有独立核实 RustSec 公告库、锁定依赖所需的注册表索引（含撤回状态）及其他必要数据后，才可在隔离环境中执行 `npm run check:supply:rust:offline`。核对同一工具版本、锁文件、特性、目标与 [deny.toml](../../deny.toml)，确认公告、禁用项、许可证和来源四类全部执行。索引缺失、撤回检查跳过或覆盖不明时，退出码为零也不足以放行。
- 前端的 `npm audit` 需要当前服务返回审计结果。依赖包缓存不能替代审计响应。其他工具同样按实际输入和检查能力判断。

## 2. 特殊依赖与模块边界

仅在限制发生变化时更新本节。普通依赖清单及版本以工程配置与锁文件为准。

| 依赖 | 允许范围 | 特性与隔离要求 |
|---|---|---|
| `serde` | `auriga-protocol`（及需序列化的后端模块） | 关闭默认特性，仅启用 `derive` 和 `std`。线上格式见[客户端协议](protocol.md)。 |
| `serde_json` | `auriga-desktop`、`auriga-harness-runtime`、`auriga-client`、`auriga-protocol`、`auriga-harness-protocol`、`auriga-transcript-store`、`auriga-control-store`（仅库内回执及旧库转换）、`auriga-node` 及 JSON-RPC / 传输适配模块 | 显式启用 `std`、`raw_value`，保留原始扩展和大数词法。 |
| `ts-rs` | `auriga-protocol`（仅 `dev-dependencies`） | 仅启用 `serde-compat`，仅测试时生成并校验 TypeScript 契约。 |
| `schemars` | `auriga-protocol`（仅 `dev-dependencies`） | 关闭默认特性，仅启用 `derive` 和 `std`。仅测试时生成 JSON Schema，避免进入产品依赖闭包。 |
| `tokio`（仅 `sync`） | `auriga-harness-api` | 为独立驱动提供有界事件通道与一次性应答。独立消费不启用执行器、网络、信号或计时器。 |
| `tokio`、`tokio-util` | `auriga-desktop`、`auriga-harness-runtime`、`auriga-client`、`auriga-node`、`auriga-harness-protocol` | 与 Tauri 共用运行时。协议和平台原语保持零异步运行时依赖。 |
| `rusqlite` | `auriga-desktop`（仅测试）、存储适配层（`auriga-transcript-store`、`auriga-control-store` 及 `auriga-node` 测试） | 必须启用 `bundled`、`backup`，不依赖系统动态库。 |
| `zstd` | `auriga-transcript-store` | 关闭默认特性，禁止 `pkg-config` 和 `zstdmt`。静态编译，流式解压必须限长。 |
| `RustCrypto（p256、sha2、zeroize 等）` 与 `base64` | `auriga-desktop`、`auriga-harness-runtime`、`auriga-platform`、`auriga-transcript-store`、`auriga-node` | 只使用已审计实现。敏感缓冲区用 `zeroize` 清零，严格区分标准与 URL 安全编码。 |
| `hpke` | `auriga-node`（生产仅限 domain::trust 公钥校验及 domain::hpke_digest 摘要加密） | 关闭默认特性，仅启用 `alloc`、`getrandom`、`nistp`、`chacha`。宿主仅测试解密，禁止契约与网关引入。 |
| `rustls`、`tokio-rustls`、`rustls-pki-types`、`rcgen`、`der`、`ring` | `auriga-client`、`auriga-desktop`（仅测试）、`auriga-node`（服务端限远程传输） | 仅 TLS 1.3，固定 `ring`，关闭 `tls12` 和 `aws-lc-rs`。桌面仅在测试中直连 TLS，生产经 Client 传输。 |
| `hyper`、`hyper-util`、`http`、`http-body-util`、`bytes`、`futures-util`、`tokio-tungstenite`、`tungstenite` | `auriga-harness-runtime`、`auriga-client`、`auriga-desktop`（仅测试）、`auriga-node`（服务端限远程传输） | 限制于网关、独立客户端传输及宿主桌面客户端和测试。帧与载荷限制见[协议](protocol.md)。 |
| `syn` | `auriga-node` 开发依赖 | 使用已锁定的 2.x 版本（MIT 或 Apache-2.0），仅启用 full、parsing、visit。跨平台解析 Rust 源码检查路径和导入，无新增生产依赖。 |
| `toml_edit` | `auriga-node`、`auriga-desktop` | 直接依赖关闭默认特性，仅打开 `parse`。复用锁定的 toml-rs 跨平台解析器（MIT 或 Apache-2.0），避免手写逐行扫描误读授权。不得将配置正文和解析错误写入日志。 |
| `tracing`、`tracing-subscriber` | `auriga-harness-runtime`、后端运行时各模块（节点命令与桌面入口各自初始化日志，嵌入库不接管全局订阅器，Client 各传输组合均不引入 `tracing-subscriber`） | `tracing-subscriber` 关闭默认特性，仅启用 `std`、`fmt`。禁用 `env-filter` 和 `ansi`，风险依据见 `RUSTSEC-2025-0055`。 |
| `getrandom` | `auriga-platform`、`auriga-node` | 仅启用 `std`，使用系统安全熵源。传递依赖的版本例外见 [deny.toml](../../deny.toml) 的 `bans.skip`。 |

- Tauri 与构建工具仅用于 `auriga-desktop`，关闭默认特性，运行时仅启用 `wry`、`custom-protocol`、`x11`。仓库根 `[patch.crates-io]` 使用保留 MIT／Apache-2.0 原许可的 `patches/dirs-sys/` 最小补丁，以标准库等值比较移除 `option-ext` 运行依赖；[license 审计策略](../../deny.toml) 仅对四项构建期脚本包精确登记 `MPL-2.0` 例外，并由 [工作区依赖方向与闭包守卫测试](../../crates/node/tests/workspace_dependency_rules.rs) 对全部六大桌面目标强制验证运行时零 `option-ext`、零 `MPL-2.0` 与默认无头 `auri` 零 GUI 依赖。
- 桌面 UI 依赖仅限工作台，`@tauri-apps/api` 限于获准的通信和平台适配模块。协议内核保持零 DOM、零桌面运行时依赖。构建、测试与仓库工具不得进入产品运行时闭包。

### 节点整合后的模块准入

上表约束当前工程，控制面已合入 Node。以下仅列[整合步骤](../plans/backend-refactor/overview.md#三个模块的整合顺序)涉及的变化，随相应代码与检查一起切换。现有算法、特性、许可证和测试限制继续有效。

| 切换点 | 目标生产依赖范围 | 检查要点 |
|---|---|---|
| Client 解耦 | 客户端 TLS、WSS、HTTPS 实现归 `auriga-client` 的 `remote` 特性 | 桌面生产仅直接使用 HTTP 类型和字节容器，网络实现依赖仅供测试。纯本机传输不启用远程栈 |
| 控制面并入 Node | Node 内 `hpke` 仅供 `domain::hpke_digest` 加密推送摘要和 `domain::trust` 解析、校验推送公钥 | 解密验证仅限测试，传输层不得使用 |
| 网关并入 Node | Node 内 `http`、`der`、`ring`、`hyper`、`hyper-util`、`http-body-util`、`rustls`、`rustls-pki-types`、`tokio-rustls`、`rcgen`、`tokio-tungstenite`、`tungstenite` 仅供 `transport::remote` | 仅按入站 HTTP、WSS、证书与 TLS 服务端需要引入。测试客户端特性不得自动进入生产构建 |
| 双库适配 | `control-store` 的工作区直接依赖上限收紧为 `protocol`，`transcript-store` 保留 `protocol` 和 `platform` | Node 直接使用 `rusqlite` 仍仅限测试 |

`transport::remote` 禁止直接使用 `auriga_platform`、`auriga_control_store`、`auriga_transcript_store`、`auriga_harness_runtime`、`auriga_workspace`、`std::fs` 和 `tokio::fs`。证书材料、身份签名和附件操作通过受限接口提供。按[隔离目标](security.md#节点合包后的隔离目标)检查别名、重导出及公开接口，不能用包装函数绕开限制。

## 3. 许可证合规红线

- 产品运行时依赖（进入二进制或桌面安装包传递闭包）仅允许宽松开源许可证（如 `MIT`、`Apache-2.0`、`BSD-2-Clause`、`BSD-3-Clause`、`ISC`、`Unicode-3.0`）。
- 严禁在产品依赖闭包中引入传染性许可证（`GPL-*`、`AGPL-*`、`LGPL-*`（动态链接例外亦默认禁止以保持单文件静态分发纯净性）、`SSPL`）或商业限制性源码可用许可证。
- 工作台通过[客户端锁文件检查](../../clients/tests/client-licenses.test.mjs)核对运行依赖的许可表达式与摘要字段，安装时仍由 npm 校验实际完整性。Vue、Pinia、Reka UI 进入工作台运行图，Vite 插件、vue-tsc、Tailwind 和 lightningcss 仅在构建或检查时使用。浏览器用例及注入桥也在独立的严格类型检查中编译，`@types/node` 与其传递的 `undici-types` 仅提供测试所需的 Node 文件与缓冲区声明，不能给桌面运行图引入 Node 接口。lightningcss 及其平台包的 `MPL-2.0` 不进入运行图。真实构建和分块检查另见[生产与预览构建隔离](../../testing/guides/vue-workbench.md#生产与预览构建隔离)。
- 新增任何第三方依赖时，必须在同一变更中更新锁文件、通过许可证与漏洞扫描，并在核对模块调用边界符合第 2 节后合入。
