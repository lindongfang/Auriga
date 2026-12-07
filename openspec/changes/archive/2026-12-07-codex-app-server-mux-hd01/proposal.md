# 实现 Codex App Server 单连接多会话分流器（Mux）与 thread/unsubscribe 协议原语 (HD-01)

## Why

当前 `auriga-harness-driver` 的 `CodexAppServerConnection` 面向单会话独占进程设计，仅提供单一通知接收通道与连接级全局反向请求挂起计数，尚未支持原生 `thread/unsubscribe` 线程卸载原语，无法直接支撑全节点共享唯一 `codex app-server` 守护进程并发承载多项目/多 Worktree 会话（Wave 2 `HA-02` `SharedServer`）。在不触碰上层模块与共享契约的前提下先行落地 L2 协议卸载原语与按 `threadId` 隔离的连接内多路分流底座，可与同波次 `HA-01`、`CP-01`、`FE-01` 零文件冲突并发推进。

## Success Criteria

原样保留用户需求（Issue `#338`，关联主线 `#271` Phase 2C Wave 1 `HD-01`）、硬约束与非目标：

- **硬约束与独占写范围（Write Scope）**：
  - 核心实现写范围限定于 `crates/harness-driver/src/engines/codex_app_server/{mod.rs, protocol.rs, connection.rs, mux.rs}` 与 `crates/harness-driver/src/lib.rs`（配套跨进程模拟桩测试限定于同包 `crates/harness-driver/Cargo.toml` 与 `crates/harness-driver/tests/codex_app_server_mux.rs`）；
  - 严守 7-Crate 依赖门禁（`auriga-harness-driver` 仅依赖 `auriga-platform`、零依赖 `auriga-contract`）；
  - 严禁修改 `crates/contract`、`crates/control-plane`、`crates/host` 与 `clients/*`；保留现有 `connect_codex_app_server` 签名与行为兼容以便上游零改动编译。
- **非目标（Non-Goals）**：
  - 不在本变更重构 `crates/host` 中的 `CodexAppServerBackend` 连接拓扑、不引入 `SharedCodexDaemon` 节点级单进程共享守护与双代换血（由 Wave 2 `#342` `HA-02` 承接）；
  - 不修改任何上行客户端协议、控制面状态机、桌面前端或长期对外产品规格（本变更设置 `skip_specs: true`）。
- **可验证成功判据**：
  - **SC1（编译、Clippy 与 7-Crate 依赖门禁）**：`cargo test -p auriga-harness-driver --locked`、`cargo clippy -p auriga-harness-driver --all-targets -- -D warnings` 与 `cargo test -p auriga-host --test workspace_dependency_rules --locked` 全绿，且既有 `connect_codex_app_server` 调用方零改动通过编译与回归测试。
  - **SC2（`thread/unsubscribe` 原生线程卸载协议原语）**：对齐官方 `codex app-server` v2 Schema 新增 `ThreadUnsubscribeParams { thread_id }`、`ThreadUnsubscribeStatus`（兼容 `unsubscribed | notSubscribed | notLoaded` 及 `#[serde(other)] Unknown` 防御性兜底）、`ThreadUnsubscribeResult`（保留未知 `extra` 字段与超 `2^53` 大整数词法）与异步方法 `CodexAppServerConnection::thread_unsubscribe`；验证出站线格式省略 `jsonrpc` 头、正常响应解析、未知状态兜底、`-32601 -> DriverError::CapabilityUnsupported` 精确映射及其余错误脱敏分类。
  - **SC3（单连接多会话零窗口注册、子树动态归属与精准分流）**：新建 `mux.rs` 封装 `CodexMultiplexClient` 与 `CodexThreadRouteHandle`；单元测试与跨进程模拟桩测试验证同一 `codex app-server` 连接并发承载 `>= 3` 个独立根 `threadId`（含在读线程响应瞬间经 `OnResponseSync` 零窗口原子绑定紧邻通知/审批，以及严格校验外层 `thread_id == sender_thread_id` 且拒绝自指与跨树伪造的 `collabAgentToolCall` 子线程动态归属）时，流式增量、四态权限审批（`item/commandExecution/requestApproval`、`item/fileChange/requestApproval`）、多题提问卡（`item/tool/requestUserInput`）与 `serverRequest/resolved` 零串台、零漏接，未绑定 `threadId` 的越权反向请求在读线程立即回写取消响应且不进入任何会话通道。
  - **SC4（会话级人工交互挂起计数隔离、单会话注销保活与致命传输故障广播）**：每个 `CodexThreadRouteHandle` 独立维护自身的在途未决审批/提问计数 `watch::Receiver<usize>`（会话 A 在途审批/提问 `> 0` 时，会话 B 的在途计数保持 `0`）；单会话句柄显式注销或 `Drop` 时仅排空并取消自身挂起的反向请求（不中断同连接其他活跃会话）；底层 `stdout` 断流、超 `4 MiB` 帧或致命传输错误向全部活跃路由句柄广播关闭。

## What Changes

- 在 `crates/harness-driver/src/engines/codex_app_server/protocol.rs` 新增 `ThreadUnsubscribeParams`、`ThreadUnsubscribeStatus` 与 `ThreadUnsubscribeResult`，沿用显式 `Visitor::visit_map` + `SerializeMap` 无损保留未知 `extra` 字段并对未来状态变体提供 `Unknown` 兜底。
- 在 `crates/harness-driver/src/engines/codex_app_server/connection.rs` 新增 `CodexAppServerConnection::thread_unsubscribe`，并在保持既有公开接口 100% 兼容的前提下抽离内部可插拔入站分发器与单次请求级 `thread/start` / `thread/resume` 同步建连钩子。
- 新建 `crates/harness-driver/src/engines/codex_app_server/mux.rs` 并在 `mod.rs`、`crates/harness-driver/src/lib.rs` 导出 `CodexMultiplexConfig`、`CodexMultiplexClient`、`CodexThreadRouteConfig`、`CodexThreadRouteHandle` 与 `connect_codex_multiplex_client`，实现单连接多根会话树零窗口原子路由、子智能体动态归属、越权反向请求即时取消回写、按会话独立挂起计数与舱壁隔离注销。
- 在 `crates/harness-driver` 补充协议与多路分流单元测试及 `tests/codex_app_server_mux.rs` 纯净 `stdio` 跨进程模拟桩集成测试。

## Capabilities

### New Capabilities

无（本次变更仅在 `auriga-harness-driver` 新增 L2 内部协议原语与多路分流器底座，`.openspec.yaml` 标记 `skip_specs: true`）。

### Modified Capabilities

无（宿主层接入共享守护进程后的对外规格行为由后续 Wave 2 `#342` `HA-02` 在 `acp-driver` 规格统一收敛）。

## Impact

- **代码模块**：仅修改 `crates/harness-driver/src/engines/codex_app_server/{mod.rs, protocol.rs, connection.rs, mux.rs}`、`crates/harness-driver/src/lib.rs`、`crates/harness-driver/Cargo.toml`（仅追加 `[[test]]` 目标）与 `crates/harness-driver/tests/codex_app_server_mux.rs`。
- **依赖与门禁**：零新增第三方依赖，严格维持 `auriga-harness-driver -> auriga-platform` 单向依赖且零 `auriga-contract` 依赖；与同波次 `#339`（`FE-01`）、`#340`（`HA-01`）、`#341`（`CP-01`）零文件交集。
- **下游衔接**：直接为 Wave 2 `#342`（`HA-02` `SharedCodexDaemon`）提供开箱即用的 `CodexMultiplexClient`、`CodexThreadRouteHandle`、活跃路由计数观察与 `thread/unsubscribe` 卸载能力。

## Exploration

- **用户已确认依据**：用户明确指定在新分支 `issue338_auriga` 推进 GitHub Issue `#338`（`[HD-01]`）；Issue 正文已明确界定波次隔离边界、协议类型名、分流器行为不变量与四项验收判据，无阻断性未知项。
- **官方 Schema 实测核对**：已通过本机 `codex-cli 0.172.0` 执行 `codex app-server generate-json-schema` 核实 `v2/ThreadUnsubscribeParams.json`（必填 `threadId: string`）与 `v2/ThreadUnsubscribeResponse.json`（必填 `status: "notLoaded" | "notSubscribed" | "unsubscribed"`），与需求定义完全一致。
- **跨进程测试落点确认**：为在不依赖外部脚本解释器且避免 Rust `libtest` 框架向 `stdout` 输出 `running N tests` 污染 JSONL 管道的前提下交付跨进程模拟桩测试，沿用本包 `tests/acp_driver_integration.rs` 的成熟模式在 `crates/harness-driver/Cargo.toml` 注册 `harness = false` 集成测试目标 `codex_app_server_mux`；该变更完全处于 `crates/harness-driver/` 包独占目录内，不触碰任何其他工作区 Crate 或长期规格文件。
- **术语表与 ADR 复核**：已复核 `docs/glossary.md` 与 `docs/architecture/decisions.md`（`ADR-0023` 非对称混合双轨控制面与多方言驱动底座）；本次变更属于 `ADR-0023` 既定 L2 `codex_app_server` 方言引擎内部演进，不引入新的跨模块领域概念或架构级边界变更，无需新增术语或新 ADR。
