# M1-3：三平台无头宿主单会话端到端闭环

## Why

M1-1 与 M1-2 已先后落地三平台系统原语、统一协议帧契约、标准 ACP v1/v2 下行驱动与双轨持久化存储（`transcript.db` 与 `control.db`），但 `auriga-control-plane` 尚未落地运行期异步编排（`app/`）、单根会话 `SessionActor` 与 `ingress` 帧分发循环，`auriga-host` 也尚未组装 `HeadlessHost` 根任务树、`tracing` 脱敏轮转日志及 `auri daemon | doctor` 真实运行逻辑。推进 M1-3 旨在补齐 Milestone 1 的最后一块纵切闭环，在 Windows / macOS / Linux 三平台上跑通无头守护宿主、`LocalAdmin` 管理通道与进程内协议测试客户端单会话流式端到端闭环，并完成 Milestone 1 安全边界与性能质量基线的首次实测验收。

## Success Criteria

遵循 M1-1 → M1-2 → M1-3 纵向推进排期，本变更交付 Milestone 1 第三阶段（三平台无头宿主单会话端到端闭环），须满足以下可验证判据：

- **SC1（`auriga-platform` 本机通道带超时探测、唤醒停机、分离启动与资源采样）**：在保持 `auriga-platform` 零工作区依赖、零 `tokio` 耦合与既有 `unsafe` 边界的前提下，为 `LocalOwnerStream` 增加跨平台带超时读取（Windows `PeekNamedPipe` 非阻塞探测 + 有界轮询；Unix `UnixStream` 读超时），为 `LocalOwnerListener` 增加可唤醒的受控停机受理出口（Unix `poll` 且对受理流显式清除 `O_NONBLOCK` 防止 macOS 继承；Windows 原子停止标志 + 哑自连唤醒）；新增不进 `ManagedProcessRegistry` 且不绑 `KILL_ON_JOB_CLOSE` 的 `spawn_detached_daemon` 后台分离启动原语与跨平台 `sample_process_metrics`（RSS 与 CPU 时间）采样原语。
- **SC2（`auriga-contract` 单订阅拒绝帧与 `auriga-control-plane` 四层编排）**：在 `auriga-contract` 的 `ServerFrame` 新增 `SubscriptionRejected { subscriptionId, category, message }` 变体并同步生成 `contract.ts` 与回归样本；在 `auriga-control-plane` 增设 `app` 用例编排层并将内部源码静态门禁升级为 `ingress → app → domain → ports` 四层单向守护；扩展 `ports::harness::HarnessPort`、`ports::snapshot::SnapshotWriteSink` 与 `ports::control_store::ControlStore`（绑定原生会话标识，同步更新 `InMemoryControlStore` 与宿主适配器）；落地单根会话 `SessionActor`（顺序无重入控制执行、经 `spawn_blocking` 异步桥接 `ControlStore`、独占 `SessionEventSequencer`、非下溢有界内存回放环优先续传）及 `ingress` 连接分发循环（强制 5 秒 `Hello` 握手超时、并发订阅与在途命令限流、按 `ConnectionGrant` 能力令牌校验 `LocalAdmin` 拒绝会话读写、`IndexedStreamCoalescer` 跨帧合并与慢流 `StreamLagged` 降级、停机 `Goodbye` 通知）。
- **SC3（`auriga-host` 无头守护宿主、五步停机、`tracing` 脱敏日志与 `auri` 管理命令）**：在 `auriga-host` 引入 `tokio` 多线程运行时与 `tracing` / `tracing-subscriber`（`>= 0.3.22`，仅 `"std"`, `"fmt"`，使用 `Targets` 过滤且关闭 ANSI 防安全漏洞与多版本重复）实现纯标准库按大小及天数轮转的脱敏日志（无头模式同时输出 `stderr`）；装配 `HostHarnessAdapter`（注入登录环境快照、剥离本机通道线索、支持可配置标准 ACP 启动命令）与有序 `SnapshotWriteSink`；交付 `auri daemon start [--foreground]`、`auri daemon status | stop`、`auri status | stop` 与 `auri doctor [--json]`（保持 `auri` CLI 物理不含会话交互/审批命令的 `ADR-0004` 硬约束），并严格按五步停机顺序完成确定性收敛。
- **SC4（进程内协议测试客户端单会话闭环、强杀脏恢复与 Milestone 1 安全/质量基线实测）**：在 `crates/host/tests/` 建立不入库产品发行的进程内协议测试客户端（复用 `auriga-contract::codec`）与纯测试自举进程桩，在进程内装配宿主经 `LocalOwner` 通道完成 `Hello`/`Welcome` → `session_create` → `Subscribe(CursorStream)` → `session_prompt` → 实时 `StreamDelta` → 游标续传 → `session_cancel` 全链路闭环；实测强杀重启后脏会话换新代际（下发 `StreamReset`）、干净停机会话原代续接；验证本机 Owner 通道拒绝受管 Harness 进程树连接且仅授予 `LocalAdmin`、`control.db` 运行期独占、深层路径（>120 字节）短路径 UDS 启动、日志与 `auri doctor` 诊断输出脱敏，以及在独立 Release 串行基准下实测 Milestone 1 性能与资源质量基线（无头启动可连 ≤ 500 ms、本机流式增量 p95 ≤ 50 ms、空闲常驻内存 ≤ 50 MB、空闲 CPU < 1%、正常停机 ≤ 5 s / 不响应子进程强杀回收 ≤ 10 s）。
- **SC5（真实 Codex ACP L6 验收与供应链/全仓门禁）**：提供独立的真实 Codex ACP（可配置适配器命令，缺失环境必须明确 `panic!` 由前置拦截记 `not-run`）L6 端到端探针测试，绝不以模拟替身冒充；新增 `tracing` / `tracing-subscriber` / `serde` / `serde_json` 与 `tokio` / `windows-sys` 特性同步登记至 `docs/dependencies.md` 与 `Cargo.lock`，通过 `deny.toml` 多版本及许可证合规校验与全仓 `npm run check`、`npm run build:rust`。
- **SC6（明确非目标与边界隔离）**：M1-3 **不**交付多子 Agent 派生协同与 `0ms` 子会话审批、空闲 `3600s` 自动卸载、上行 `Blob` 租约、`session_subagents` 侧表、Pi Harness 兼容或 `auri backup`（留待 M2）；**不**交付 Tauri v2 桌面工作台界面与桌面程序映像签名核验（留待 M3）；**不**交付设备配对持久化、硬件密钥环/TPM、`p256` 签名核验、真实网络 WSS/TLS 远程网关与桌面多节点（留待 M4，远程准入继续保持 `RejectAllDeviceSignatures` 失败关闭）。

## What Changes

- **扩展平台原语（`host-platform` 修改）**：在 `crates/platform/src/ipc.rs` 增加 `LocalOwnerStream::read_with_timeout` 与 `LocalOwnerListener::accept_interruptible` / `wake_for_shutdown`；在 `crates/platform/src/process.rs` 增加纯分离守护启动 `spawn_detached_daemon` 与跨平台进程资源采样 `sample_process_metrics`。
- **补齐单订阅拒绝协议帧（`client-protocol` 修改）**：在 `crates/contract/src/lib.rs` 为 `ServerFrame` 新增 `SubscriptionRejected { subscription_id, category, message }` 变体，更新 `wire_samples.json` 与生成的 `clients/packages/contract-client/src/generated/contract.ts`。
- **落地控制面四层编排、`SessionActor` 与 `ingress` 连接循环（`session-execution` 新增）**：在 `auriga-control-plane` 引入 `tokio`/`tokio-util`；建立 `src/app/` 用例编排层并升级四层单向目录静态门禁（`ingress → app → domain → ports`）；扩展 `HarnessPort`、`SnapshotWriteSink` 与 `ControlStore`；实现单根 `SessionActor`（顺序无重入、独占定序器、非下溢有界内存回放环）、`ingress` 统一帧会话（5s 握手超时、并发限流、令牌鉴权、`IndexedStreamCoalescer`、订阅拒绝/慢流降级与停机 `Goodbye`）。
- **落地无头宿主运行时、脱敏日志、CLI 与单会话闭环（`host-daemon` 新增）**：在 `auriga-host` 引入 `tokio` 与 `tracing` 脱敏轮转日志；实现 `HostHarnessAdapter`、有序 `SnapshotWriteSink` 桥接与 `HeadlessHost`（五步停机、本机 Owner 通道以 `LocalAdmin` 开放、进程内通道以 `LocalOwner` 开放）；完善 `auri daemon start | status | stop`、`auri status | stop` 与 `auri doctor`；在 `crates/host/tests/` 落地进程内协议测试客户端闭环、纯测试自举进程强杀脏恢复、Release 质量基线实测与 L6 真实 Codex 可选探针。
- **同步工程门禁与依赖文档**：更新根 `Cargo.toml`、`Cargo.lock`、`crates/control-plane/Cargo.toml`、`crates/host/Cargo.toml`、`docs/dependencies.md`。

## Capabilities

### New Capabilities
- `session-execution`: 核心控制面单根会话运行时编排与协议入口分发边界，涵盖 `ingress → app → domain → ports` 四层单向结构、受能力令牌约束的 `Command` / `Watch` / `CursorStream` 会话处理、5 秒首帧握手超时与连接并发限流、单根会话 `SessionActor` 串行定序及有界内存回放环优先续传。
- `host-daemon`: 无头宿主节点生命周期、结构化脱敏诊断与管理 CLI 边界，涵盖 `host.lock` 选主启动与五步确定性停机、`tracing` 轮转日志与敏感字段全链路脱敏、`auri daemon | status | stop | doctor` 本机管理入口、进程内单会话闭环与崩溃脏恢复及 Milestone 1 安全与质量基线指标。

### Modified Capabilities
- `host-platform`: 扩展“短路径本机 Owner 通道与对端用户及进程树核验”与平台原语，增加带超时非阻塞探测读取、可中断停机唤醒、非受管后台分离启动原语及跨平台进程资源采样能力。
- `client-protocol`: 扩展“统一顶层协议帧联合与长度前缀硬上限编解码”，在 `ServerFrame` 补充与 `Subscribe.subscriptionId` 关联的 `SubscriptionRejected` 拒绝帧契约。

## Impact

- **受影响代码与文档**：`Cargo.toml`、`Cargo.lock`、`crates/platform/src/{ipc,process,lib}.rs`、`crates/contract/`、`clients/packages/contract-client/src/generated/contract.ts`、`crates/control-plane/`、`crates/host/`（`Cargo.toml`、`src/`、`tests/`）、`docs/dependencies.md`、`docs/architecture/platform.md`。
- **工作区依赖方向与新增依赖**：`auriga-control-plane` 仅新增外部依赖 `tokio`、`tokio-util`（工作区依赖仍严格仅含 `auriga-contract`）；`auriga-host` 新增 `auriga-harness-driver`、`tokio`、`tokio-util`、`tracing`、`tracing-subscriber`（`>= 0.3.22`，仅 `std`/`fmt`）、`serde`、`serde_json`；`windows-sys` 新增 `Win32_System_ProcessStatus` 特性。`auriga-platform` 与 `auriga-contract` 维持零 `tokio`、`rusqlite`、`tracing` 传递依赖；`auriga-remote-gateway` 维持传递闭包仅含 `auriga-contract`。
- **跨变更前置关系**：本变更承接 M1-1（`2026-12-02-m1-platform-and-contract`）与 M1-2（`2026-12-02-m1-driver-and-storage`）的交付基线，完成 Milestone 1 全目标后为 Milestone 2 与并行 Tauri v2 桌面原型验证奠定运行期底座。

## Exploration

- **用户明确确认的推进指令**：用户于 `2026-12-02` 明确确认 M1-1、M1-2 已合入 `main` 分支，指示继续推进 **M1-3**。
- **本机 Codex 环境实测结论**：已检查本机存在 `codex-cli 0.172.0` 与 `~/.codex/auth.json`，`codex.exe` 当前无原生 `acp` 子命令；`origin/v2` 通过独立外部适配器 `@agentclientprotocol/codex-acp` 对接 ACP stdio，目前仓库内未安装该外部 npm 包。据此冻结方案：`HostHarnessAdapter` 支持通过通用配置拉起任何标准 ACP stdio 进程，仓库内自动化测试以确定性模拟 ACP 子进程在三平台运行，真实 Codex L6 用例独立标记 `#[ignore]` 并支持 `AURIGA_CODEX_ACP_CMD` 探测；缺失外部适配器时如实记 `not-run`。
- **既有架构决策依据**：严格承接 `ADR-0002`、`ADR-0003`、`ADR-0004`、`ADR-0005`、`ADR-0007`（正式版发布前新增 `ServerFrame::SubscriptionRejected`）、`ADR-0008`、`ADR-0011`、`ADR-0012`、`ADR-0013`、`ADR-0015`、`ADR-0017` 与 `ADR-0018`。无需新增或修订 ADR。
- **术语表复核**：已核对 [docs/glossary.md](../../../../docs/architecture/glossary.md) 与 [openspec/specs/](../../../../openspec/specs/) 既有 5 份长期规格，术语与能力域命名无重叠或冲突，无残余阻断性未知。
