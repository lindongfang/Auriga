# Plan

## Execution Model

- 执行：主执行者统筹，后续在独立于起草 `tests.md` 的全新 `coder` 会话中按工作包合并顺序推进并完成各自单元测试、边界检查与文档同步；集成阶段绑定本地功能分支干净 Git `commit SHA`，由不继承开发对话的独立 `tester` 与独立 `reviewer` 并行验收与检视。
- 隔离：编码前门禁与集成交付门禁的 `tester` / `reviewer` 均使用不继承 `coder` 对话的独立子会话；`WP1`~`WP5` 在本地功能分支 `feat/m4-desktop-multinode-and-remote-mode` 上按明确写范围有序推进（`WP3` 与 `WP1`/`WP2` 无写文件重叠可并推，涉及 `Cargo.lock` 与 `clients/tests/` 的 `WP1`/`WP2` 与 `WP3`/`WP4` 按序合并避免冲突）。
- 门禁：收敛为两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change m4-desktop-multinode-and-remote-mode` 与 `npm run check:spec` 通过后，独立双视角 `reviewer` 按绑定 `[Lens-*]` 靶点审阅方案与用例并完成受控两步收敛后在 `## Code Review` 标为 `passed`）；② 集成交付门禁（绑定受测 `commit SHA`，独立 `tester` 实测验收 + 独立 `reviewer` 双视角交付检视与受控两步收敛）。

## Parallel Assessment

- `WP1`（`Cargo.toml`, `Cargo.lock`, `crates/platform/`）：补充 `windows-sys` `Win32_NetworkManagement_IpHelper`/`Ndis`/`WinSock` 同版本特性，落地跨三平台零新外部 crate 同步网络路由与接口变动监听器 `NetworkChangeWatcher`（Windows `NotifyIpInterfaceChange`/`NotifyRouteChange2` 半初始化与退出防 UAF 顺序注销、Linux `AF_NETLINK` + `pipe2`、macOS `PF_ROUTE` + `pipe` + `O_NONBLOCK`/`FD_CLOEXEC`、`300 ms` 防抖与最佳努力失败返回）及平台单测；
- `WP2`（`Cargo.lock`, `crates/host/Cargo.toml`, `crates/host/build.rs`, `crates/host/capabilities/main.json`, `crates/host/permissions/`, `crates/host/src/blob_read.rs`, `crates/host/src/logging.rs`, `crates/host/src/desktop/`, `crates/host/src/bin/auri_desktop.rs`, `crates/host/tests/`）：将已锁入工作区的客户端 TLS/WSS/HTTP 依赖仅挂为 `desktop-shell` 可选特性（无头 `auri` 零污染）；落地 `<data_dir>/desktop_client.json`、`KeyPurpose::DesktopDevice` 延迟按需初始化、`PendingModeChoice` / `RemoteOnly` / `LocalHost` 启动状态机（CLI `--mode` 不覆写配置）与运行期延迟附着 `OptionalLocalClientSlot`（承接主窗口回调并踢出同 `nodeId` 远程连接防环）、方案 A+ 四源单飞探活与 `RemoteNodePool`（SPKI 固定 Direct TLS 1.3 + `256 KiB` 帧上限 + IPv6 `ServerName`、`https://`/`wss://` 2A 配对提交与内存态 `pollToken` 隔离、`RemoteDisconnectCategory` 防盲目重连）、基于 `blob_read::sniff_safe_content_type_bytes` 的多节点 `auriga-blob` 安全流式代理与上行分流、新增白名单命令（含 `desktop_inspect_tls_cert`）与 `logging.rs` JSON 冒号形式脱敏规则及全链路端到端测试（与 `WP3` 写范围零重叠）；
- `WP3`（`clients/packages/contract-client/`, `clients/tests/unit/multinode-client.test.ts`）：在保持零 DOM 与零 `@tauri-apps/*` 约束下落地 `MultiNodeSessionManager` 纯协议多节点内核及 Vitest Node 单元测试（可与 `WP1`/`WP2` 并行实现）；
- `WP4`（`clients/apps/desktop-workbench/`, `clients/tests/unit/`, `clients/tests/e2e/`）：汇聚 `WP2`、`WP3`，更新 `workbench-store.ts` 与 `platform-port.ts`（含 `DesktopBootstrapState` 新增字段可选兼容、非 Tauri 单段 `/__mock_blobs/<id>?nodeId=` 兼容、`online`/`focus`/`visibilitychange` 节流探活与 `resolveBlobUrl(nodeId, blobId)`）、落地首次二选一引导、纯远程空态/切回本机、多节点分组侧栏、「添加/配对远程节点」向导（`https://`/`wss://` 解析、隐藏 `pairingToken`）及严格对齐 `auriga-contract` 真实字段与默认 `127.0.0.1:0` 的 `HostOpsPanel` 远程网关开关/配对码/2A 审批/设备撤销界面，完成 Vitest 单测与 Playwright `chromium` + `webkit` 双内核全回归校验；
- `WP5`（`docs/`, `README.md`）：登记 `ADR-0022`（桌面首次启动模式、方案 A+ 网络路由监听探活、多节点连接池与纯远程客户端），同步更新 `docs/architecture/{frontend,platform}.md`、`docs/dependencies.md`、`docs/roadmap.md` 与 `README.md`，跑通全仓 `npm run check` 与 `npm run build:rust`；
- `WP6`（`openspec/changes/m4-desktop-multinode-and-remote-mode/{plan.md,tasks.md}`）：锁定受测集成 `commit SHA`，交独立 `tester` 与双视角 `reviewer` 完成交付门禁闭环。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 在根 `Cargo.toml`/`Cargo.lock` 为 `windows-sys` 补充 `Win32_NetworkManagement_IpHelper`/`Ndis`/`WinSock` 特性（零新增外部 crate）；在 `auriga-platform` 落地同步三平台网络接口与路由变动监听器 `NetworkChangeWatcher`（防抖、半初始化撤销与幂等安全关闭防 UAF、受限环境降级）及导出（`PLAT-020`、`SC4`、`SC6`） | none | coder | `Cargo.toml`, `Cargo.lock`, `crates/platform/` | 三平台零新依赖网络路由监听原语、确定性注销守卫与平台单测 | `cargo test -p auriga-platform --locked && cargo clippy -p auriga-platform --all-targets --locked -- -D warnings` |
| WP2 | 在 `auriga-host`（严格限定于 `desktop-shell` 可选特性）落地首次引导状态机、`RemoteOnly` 零本机痕迹与延迟切回本机回调遗传/防环、`DesktopDevice` 按需初始化与 `desktop_client.json`、`RemoteNodePool`（SPKI 固定 TLS 1.3/`256 KiB`/IPv6 + `https://`/`wss://` 2A 配对/`pollToken` 不出壳 + 方案 A+ 单飞探活）、`blob_read::sniff_safe_content_type_bytes` 与流式 `2 MiB` `auriga-blob` 代理/上行分流、`logging.rs` JSON 冒号脱敏、含 `desktop_inspect_tls_cert` 在内的最小命令白名单及全链路脱敏端到端测试（`DESK-010`~`DESK-013`、`PLAT-020`、`SC1`~`SC4`、`SC6`、`SC7`） | WP1 | coder | `Cargo.lock`, `crates/host/Cargo.toml`, `crates/host/build.rs`, `crates/host/capabilities/main.json`, `crates/host/permissions/`, `crates/host/src/blob_read.rs`, `crates/host/src/logging.rs`, `crates/host/src/desktop/`, `crates/host/src/bin/auri_desktop.rs`, `crates/host/tests/` | 桌面纯远程分支、多节点池、跨节点安全 `Blob` 代理与方案 A+ 集成测试及六目标 `PV2` | `cargo test -p auriga-host --features desktop-shell --locked` 与 `PV2` |
| WP3 | 在 `@auriga/contract-client` 落地零 DOM/零 `@tauri-apps/*` 的 `MultiNodeSessionManager` 纯协议多节点内核及状态按 `(nodeId, sessionId)` 隔离、单节点掉线隔离重连与断线分类上报，并在 `clients/tests/unit/multinode-client.test.ts` 补齐并发与隔离单测（`WKBN-010`、`SC2`、`SC5`、`SC6`） | none | coder | `clients/packages/contract-client/`, `clients/tests/unit/multinode-client.test.ts` | 纯协议多节点管理器导出与纯 Node Vitest 单测 | `npm --prefix clients run build && npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| WP4 | 在 `@auriga/desktop-workbench` 落地首次二选一引导（含 `DesktopBootstrapState` 可选兼容性与非 Tauri 单段 `/__mock_blobs/<id>?nodeId=`）、纯远程空态与一键开启本机、`MultiNode` 分组会话树、添加与配对向导、`online`/`focus`/`visibilitychange` 节流探活及严格对齐真实 `auriga-contract` 字段与默认 `127.0.0.1:0` 的 `HostOpsPanel` 远程运维 UI，补齐单元与 Playwright 双内核零回归测试（`WKBN-011`~`WKBN-013`、`SC1`、`SC3`~`SC7`） | WP2, WP3 | coder | `clients/apps/desktop-workbench/`, `clients/tests/unit/`, `clients/tests/e2e/` | 多节点+纯远程+宿主远程运维前端实现、Store 单测与 Playwright 双内核 E2E 门禁 | `npm run check:web` |
| WP5 | 在 `docs/architecture/decisions.md` 登记 `ADR-0022`（桌面首次启动引导、方案 A+ 路由变动探活、多节点连接池与纯远程模式），同步更新 `docs/architecture/{frontend,platform}.md`、`docs/dependencies.md`、`docs/roadmap.md`（标记 Milestone 4 收官）与 `README.md`，跑通全仓静态、编译与测试基线（`PLAT-020`、`SC6`、`SC7`） | WP1, WP2, WP3, WP4 | coder | `docs/`, `README.md` | `ADR-0022`、架构/路线图/README 同步与全仓检查通过 | `npm run check && npm run build:rust` 与 `PV2` |
| WP6 | 锁定本地功能分支干净集成 `commit SHA`，交独立 `tester` 与独立双视角 `reviewer` 并行验收与检视，闭环全部发现并将精简结果写入 `plan.md` `Verification Results` 及在纯文档收尾 commit 勾选集成门禁任务（`PLAT-020`、`DESK-010`~`DESK-013`、`WKBN-010`~`WKBN-013`） | WP5 | tester & reviewer | `openspec/changes/m4-desktop-multinode-and-remote-mode/plan.md`, `openspec/changes/m4-desktop-multinode-and-remote-mode/tasks.md` | 绑定单一 `commit SHA` 的验收/审阅闭环证据与纯文档收尾 commit | `npm run check:spec`、`npm run check`、`PV1`~`PV5` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 首先在 `auriga-platform` 锁定 `windows-sys` 网络特性与三平台路由变动监听器 | `cargo test -p auriga-platform --locked && cargo clippy -p auriga-platform --all-targets --locked -- -D warnings` |
| 2 | WP3 | 并行/先期交付零 UI 与零桌面耦合的 `@auriga/contract-client` 多节点内核 | `npm --prefix clients run build && npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| 3 | WP2 | 在 `auriga-host` 接入 `WP1` 监听原语与 `desktop-shell` 多节点池/纯远程/代理/集成测试并跑通全量 `PV2` | `cargo test -p auriga-host --features desktop-shell --locked` 与 `PV2` |
| 4 | WP4 | 消费 `WP2` IPC 与 `WP3` 多节点内核完成 `@auriga/desktop-workbench` 与 Playwright 双内核验收 | `npm run check:web` |
| 5 | WP5 | 登记 `ADR-0022` 与同步治理文档，跑通全仓 `npm run check` 与 `npm run build:rust` | `npm run check && npm run build:rust` 与 `PV2` |
| 6 | WP6 | 锁定受测集成 `commit SHA` 后交独立 `tester` 与独立双视角 `reviewer` 完成交付门禁闭环 | `npm run check:spec && npm run check` 与 `PV1`~`PV5` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `npm run check:spec` 与 `node testing/suites/verify-suite.mjs --change m4-desktop-multinode-and-remote-mode`（仓库根目录） | OpenSpec 增量结构、四列映射 100% 覆盖、相对链接、`WP ↔ tasks` 双向绑定与校验器 0 错误通过 |
| PV2 | `cargo test -p auriga-host --test workspace_dependency_rules --locked && cargo test -p auriga-host --features desktop-shell --test workspace_dependency_rules --locked && cargo tree --locked --offline --duplicates && cargo deny check --locked`（仓库根目录） | `PLAT-020` 供应链部分覆盖：仅 `auriga-platform` 直接依赖 `windows-sys`/`libc`、`auriga-remote-gateway` 仅依赖 `auriga-contract`、无头 `auri` 零 GUI 依赖、六目标零 `option-ext`/`MPL-2.0`、`cargo-deny` 0 错误 |
| PV3 | `cargo test -p auriga-platform --locked && cargo clippy -p auriga-platform --all-targets --locked -- -D warnings`（仓库根目录） | `PLAT-020` 平台原语覆盖：三平台路由监听器初始化、防抖、顺序防 UAF 注销与受限降级单测及 clippy 0 警告通过 |
| PV4 | `cargo test -p auriga-host --features desktop-shell --locked`（仓库根目录） | `DESK-010`~`DESK-013` 覆盖：首次启动引导、纯远程零本机痕迹、双无头节点与本机并存、`auriga-blob`/上行分流、方案 A+ 半开死连接探活重连、命令白名单与脱敏扫描全绿 |
| PV5 | `npm run check:web && npm run check && npm run build:rust`（仓库根目录） | `WKBN-010`~`WKBN-013` 及全仓门禁通过：静态安全扫描、Vitest Node & Store 单测、Playwright `chromium` + `webkit` 双内核零溢出/零退化与全仓 Rust 构建全绿 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（方案与用例靶向审阅） | 独立双视角 reviewer（Tech/Sec + Spec/QA） | `[Lens-Platform] [Lens-Contract] [Lens-Security] [Lens-Frontend] [Lens-Governance]` 三平台 `NetworkChangeWatcher` 零新 crate 与退出防 UAF 顺序、`--smoke-exit-after-ready` 兼顾与纯远程零 `host.lock`/本机目录、TLS 1.3 SPKI 固定与自连回环防环、跨节点 `auriga-blob` 强降级与零磁盘缓存、方案 A+ 探活防误踢、最小命令白名单、`MultiNode` Store 隔离与双内核防溢出、`tests.md` 防假阳性 | `verify-suite.mjs --change m4-desktop-multinode-and-remote-mode` 与 `npm run check:spec` 通过且达成受控两步收敛放行判据 | passed | R1 -> R2 (clean-pass)：R1（Tech/Sec `45b4c2ea` + Spec/QA `9936e6d7`）13 条发现已全部闭环（`closed`）；冷启动 R2（`e5c88623`）复核通过（Exit ①，0 new blocker / 0 new major）；实施 FYI：① `WP2` 调用 `sign_jws_es256` 按真实 7 参传入 `desktop_device_id`；② `crates/host/Cargo.toml` 保留 `[dev-dependencies]` 兼容无特性测试；③ `logging.rs` 避免错误构造二次转义敏感字 |
| 集成交付门禁（绑定集成 Commit SHA） | 独立双视角 reviewer（Tech/Sec + Spec/QA） | `[Lens-Platform] [Lens-Contract] [Lens-Security] [Lens-Frontend] [Lens-Governance]` 受测 `commit SHA` 全量 `git diff`、三平台依赖闭包与 `auri` 无头零污染、纯远程与多节点端到端脱敏证据、双内核真实渲染检查及 `Verification Results` 真实性 | 全部有效高危问题达成受控两步收敛闭环 | passed | 绑定受测 `172e3151a7255e5b99d7200e2af6cf19ec584221`（继承基础 `2922859f`）；R1（Tech/Sec `28bad53e` + Spec/QA `281d3468`）达成 1 轮直通（0 `blocker` / 0 `major`；4 条 `minor` 经修复并经原 R1 双视角增量核对全部 `closed`，0 新增发现） |

## Main E2E

```yaml
mode: required
```

- **真实入口**：经正式编译的 `auri-desktop`、`auri` 无头节点（`HeadlessHost` 启用 `remote_enable` Direct TLS 1.3 Only）及受控 TCP 半开模拟代理在各自独立临时 `--data-dir`/`--log-dir` 和 `127.0.0.1:0` 随机端口上运行，实测验证“全新空目录 `PendingModeChoice` → 纯远程零本机锁/库/守护 → 一键切回附着本机宿主 → 解析配对码发起 2A 配对与审批上线 → 同时连接本机与两台远程无头节点 → 跨节点 `auriga-blob` 与上行附件分流 → 方案 A+ 半开静默丢包秒级重连而健康连接零中断 → 撤销踢出与全链路零敏感信息泄漏”；同步在 Playwright `chromium` + `webkit` 双内核完成全量多节点、首次引导、配对与远程运维 UI 无溢出实测。
- **数据隔离与边界**：测试使用隔离临时目录与 `keyvault_prefer_hardware = false`（Linux 按策略显式守卫授权降级），并在退出时逐层停止监听句柄、关闭远程池与停机全部无头宿主，校验零残余受管子进程、零未删锁与全目录脱敏通过。

## Risks

- **Windows / macOS / Linux 原生路由监听跨平台编译差异与受限容器失败**：macOS `PF_ROUTE` 只能在 macOS 宿主或 CI 构建验证，极端沙箱容器可能禁用 `AF_NETLINK`。 → 全部系统套接字与 `IpHelper` API 严格收口在 `auriga-platform::net_watch`；先在可用本地平台严测防抖与注销时序，同时显式支持初始化失败返回 `PlatformError` 并由 `auriga-host` 降级至墙钟 + 前端事件 + 15s 心跳，三平台 CI 矩阵全量实证。
- **`auri-desktop` 引入客户端 TLS/WSS 依赖影响无头 `auri` 或六大目标 `MPL-2.0` 门禁**： → 将相关依赖全部在 `crates/host/Cargo.toml` 标为 `optional = true` 并仅绑定 `desktop-shell` feature，复用根工作区已审计版本，经 `PV2` 离线验证六大目标传递闭包零回归。
- **工作台新增多节点分组侧栏与远程运维面板引发窄视口 WebKit 溢出或破坏 `/?smoke=1`**： → 所有新增列表/弹窗挂载 `.scroll-region` 与 `min-width: 0; min-height: 0`，保留单本机节点无缝兼容路径并在 Playwright `chromium` + `webkit` `390×600` 实测全绿。

## Handoff

- **目标分支**：待开功能分支 `feat/m4-desktop-multinode-and-remote-mode`（基于当前最新 `main`）。
- **权威输入**：`AGENTS.md`、`openspec/config.yaml`、`docs/architecture/{overview,modules,frontend,platform,protocol,security,operations,decisions}.md`、`docs/dependencies.md`、`openspec/changes/m4-desktop-multinode-and-remote-mode/{proposal,design,tests,plan,tasks}.md` 及 `specs/`。
- **交接要求**：仅当编码前门禁在 `## Code Review` 标 `passed` 后，方可在**独立于起草 `tests.md` 的全新 `coder` 会话**按 `WP1`~`WP5` 推进；`coder` 勾选 `1.1`~`5.1` 并提交干净受测集成 `commit SHA`（保持 `6.1` 为 `- [ ]`）后，移交独立 `tester` 与独立 `reviewer` 并行验收和检视。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1-TS-01 | reviewer `45b4c2ea` | blocker | pre-code | `auriga-pair:v1:` 默认签发 `https://` URL，而原设计限死 `wss://` 会拒收标准配对码 | pre-code | closed | 已统一规范 `https://` 为主并兼容 `wss://`（拒绝 `http://`/`ws://`）并补 `tests.md`，原审阅者 `45b4c2ea` 复核确认闭环 |
| R1-TS-02 | reviewer `45b4c2ea` | blocker | pre-code | 运行期切回本机宿主存在 `auriga-blob` 静态路径过期、下行回调丢帧与预先存在同 `nodeId` 远程连接未踢除及断连帧写法笔误 | pre-code | closed | 已明确 `OptionalLocalClientSlot` 动态查询、回调遗传、激活后调用 `disconnect_self_loopback` 与 WS Close 断连，原审阅者 `45b4c2ea` 复核确认闭环 |
| R1-TS-03 | reviewer `45b4c2ea` | major | pre-code | `auriga-blob` 远端代理未明确纯内存字节魔数复检、非 0 偏移 `206` 分片防误降级与流式 `2 MiB` 上限 | pre-code | closed | 已引入 `blob_read::sniff_safe_content_type_bytes`、MIME 白名单、offset-0/200 复检与流式 `2 MiB` 截断，原审阅者 `45b4c2ea` 复核确认闭环 |
| R1-TS-04 | reviewer `45b4c2ea` | major | pre-code | `KeyVault` 签名与 `PendingModeChoice` 阶段提前落盘/Linux 无密钥环阻断冷启动风险 | pre-code | closed | 已对齐 `load_or_init_key`/`load_key_if_exists`/`sign_jws_es256` 并规定 `PendingModeChoice` 延迟初始化，原审阅者 `45b4c2ea` 复核确认闭环 |
| R1-TS-05 | reviewer `45b4c2ea` | major | pre-code | 客户端 WS 缺 `256 KiB` 帧上限、IPv6 `[::1]` 解析 `ServerName` 风险、探活重入与时钟回拨下溢风险 | pre-code | closed | 已补齐 WS `256 KiB` 限额、IPv6 去括号构造、每节点 single-flight 探活及安全 `duration_since` 检验，原审阅者 `45b4c2ea` 复核确认闭环 |
| R1-TS-06 | reviewer `45b4c2ea` | major | pre-code | 桌面配对命令名不一致、`pollToken` 出壳界限不清及 `logging.rs` 缺 JSON 冒号形式脱敏规则 | pre-code | closed | 已统一 `desktop_submit_pairing`/`desktop_poll_pairing` 锁定 `pollToken` 不出壳并补充 `logging.rs` JSON 冒号脱敏，原审阅者 `45b4c2ea` 复核确认闭环 |
| R1-TS-07 | reviewer `45b4c2ea` | minor | pre-code | Windows 半初始化撤回句柄、macOS `O_NONBLOCK`/`FD_CLOEXEC` 设置、CLI `--mode` 不覆写配置及默认地址对齐 | pre-code | closed | 已补齐半初始化 `CancelMibChangeNotify2`、macOS `fcntl` 设置、CLI `--mode` 非覆写及 `127.0.0.1:0`，原审阅者 `45b4c2ea` 复核确认闭环 |
| R1-SQ-01 | reviewer `9936e6d7` | blocker | pre-code | `auriga-pair:v1:` URL `https://` 与 `wss://` 契约冲突致真实配对失败 | pre-code | closed | 已在 `design.md`/`tests.md` 对齐 `https://` 主协议+`wss://` 兼容，原审阅者 `9936e6d7` 复核确认闭环 |
| R1-SQ-02 | reviewer `9936e6d7` | major | pre-code | 配对上传与 `HostOpsPanel` 存在未冻结虚构字段（`label`/设备名/推送 vs 轮询/审批次数） | pre-code | closed | 已全面对齐现行 `RemotePairingSubmitInput`、`PendingPairingRequestSummary`、`PairedDeviceSummary` 与轮询机制，原审阅者 `9936e6d7` 复核确认闭环 |
| R1-SQ-03 | reviewer `9936e6d7` | major | pre-code | 开启远程网关默认绑定应为 `127.0.0.1:0` 且自定义 PEM 确认弹窗缺少开启前叶证书 SPKI 获取通路 | pre-code | closed | 已对齐默认 `127.0.0.1:0` 并增设白名单只读预检命令 `desktop_inspect_tls_cert` 校验并算出叶 SPKI，原审阅者 `9936e6d7` 复核确认闭环 |
| R1-SQ-04 | reviewer `9936e6d7` | major | pre-code | 非 Tauri `/__mock_blobs/nodes/` 路径破坏 `WKBN-003` 单段 glob、`connected: false` 导致 `tauri-transport` 误报断连及 TS 字面量兼容性 | pre-code | closed | 已固定非 Tauri 使用 `/__mock_blobs/<id>?nodeId=`、TS 字段可选并更新引导分支 handshake 逻辑，原审阅者 `9936e6d7` 复核确认闭环 |
| R1-SQ-05 | reviewer `9936e6d7` | major | pre-code | `tests.md` 缺错误 `pairingToken` `401`、停止重连计数 `0`、三路探活去节流掩盖、`http://`/节流计数及 `m3_desktop_shell.rs` 夹具联动 | pre-code | closed | 已全面补齐 `DESK-011`~`DESK-013`、`WKBN-012` 精确断言与 `desk_004` 联动同步，原审阅者 `9936e6d7` 复核确认闭环 |
| R1-SQ-06 | reviewer `9936e6d7` | minor | pre-code | `keyvault` 符号名笔误、`blob_read.rs` 未入 `WP2` 写范围及 `WKBN-010` 节点名称前后不统一 | pre-code | closed | 已修正真实 API 名、`blob_read.rs`/`logging.rs` 补入 `WP2` 写范围并统一 `WKBN-010` 为 `"local"`/`remote-a`/`remote-b`，原审阅者 `9936e6d7` 复核确认闭环 |
| INT-R1-TS-01 | reviewer `28bad53e` | minor | `2922859f` | `RemoteNodeSnapshot::disconnect_category` 省略序列化导致初始 `undefined !== null` 误显 `"连接已断开。"` 提示 | `172e3151` | closed | 已在 `platform-port.ts`、`workbench-store.ts`（`?? null` 归一化）、`DesktopWorkbenchApp.tsx`（`Boolean(...)`）及 `workbench-multinode.test.ts` 补齐修复与单测，原审阅者 `28bad53e` 复核确认闭环 |
| INT-R1-SQ-01 | reviewer `281d3468` | minor | `2922859f` | `workbench-tauri-transport.test.ts` 两处字面量未补齐 `DesktopBridgePort` 新增方法 | `172e3151` | closed | 已通过 `...createDesktopBridgePort(() => "tauri-windows")` 补齐接口契约，原审阅者 `281d3468` 复核确认闭环 |
| INT-R1-SQ-02 | reviewer `281d3468` | minor | `2922859f` | 同 `INT-R1-TS-01`（`DesktopWorkbenchApp.tsx:1427` 与 `workbench-store.ts` 空值归一化） | `172e3151` | closed | 同 `INT-R1-TS-01` 修复并补充 `remote-init-omit` 单测断言，原审阅者 `281d3468` 复核确认闭环 |
| INT-R1-SQ-03 | reviewer `281d3468` | minor | `2922859f` | `m4_desktop_multinode_and_remote_mode.rs` 未单另构造无 `Content-Length` 分块 `413` 与代理端 `416` 用例 | `172e3151` | closed | 已通过 `StreamBody` 无 `Content-Length` 分块超 `2 MiB` 413 与越界 `Range` 416 透传测试实测通过，原审阅者 `281d3468` 复核确认闭环 |

## Verification Results

- 受测版本：`feat/m4-desktop-multinode-and-remote-mode` @ `172e3151a7255e5b99d7200e2af6cf19ec584221`（基础全量 `2922859f9c656cf1dc62cf3f678bcef74a0590e2`）
- 执行者与环境：独立 `tester`（会话 `9171ae59`），Windows 本机隔离目录执行，原始汇总日志见 `testing/runs/m4-desktop-multinode-and-remote-mode/wp6-verify.log` 与 `testing/runs/m4-desktop-multinode-and-remote-mode/wp6-verify-r1fix.log`
- 验证命令及退出码：
  - `PV1`：`npm run check:spec`（13 项 spec/change、12 归档变更、12 套件 146 用例与 107/107 映射）及 `node testing/suites/verify-suite.mjs --change m4-desktop-multinode-and-remote-mode` -> exit `0`（`2922859f` & `172e3151`）
  - `PV2`：`workspace_dependency_rules`（默认无头 8/8 + `--features desktop-shell` 8/8）、`cargo tree --locked --offline --duplicates`、`cargo deny --locked --offline check bans licenses sources` 与 `cargo deny --locked check advisories` -> exit `0`（`2922859f` 同源复用）
  - `PV3`：`cargo test -p auriga-platform --locked`（30 passed, 1 ignored [物理 TPM]）及 `cargo clippy -p auriga-platform --all-targets --locked -- -D warnings` -> exit `0`（`2922859f` 同源复用）
  - `PV4`：`cargo test -p auriga-host --features desktop-shell --locked`（含 `m4_desktop_multinode_and_remote_mode` 5/5、`client_config`/`remote_pool`/`logging` 单测及 `m3_desktop_shell` 5 passed/3 ignored）-> exit `0`（`172e3151` 增量实测）
  - `PV5`：`npm run check:web`（`tsc` + `eslint` 0 错 + 10 项静态边界 + 34 项 Vitest + `vite build` + 22 项 Playwright `chromium` & `webkit` 全绿）-> exit `0`（`172e3151` 增量实测）；`npm run check:rust`（含 14 doc-tests）与 `npm run build:rust` -> exit `0`（`2922859f` 全仓验证）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| PLAT-020 | tester `9171ae59` | `2922859f` | passed | 同源复用 `2922859f`（`crates/platform/`/`Cargo.toml`/`Cargo.lock` 未变动）；Windows 本机 `net_watch::tests` 4/4 与六目标供应链门禁通过，Linux `AF_NETLINK` / macOS `PF_ROUTE` 真机运行时需三平台 CI 矩阵补齐 |
| DESK-010 | tester `9171ae59` | `172e3151` | passed | `172e3151` 增量实测通过；覆盖 `auri-desktop --mode remote-only --smoke-exit-after-ready` 零本机痕迹、非法 `--mode` 退出码 `2`、老库/`smoke` 回归、切回本机回调遗传及 `self_loopback`（Linux 无密钥环引导依赖 CI 验证） |
| DESK-011 | tester `9171ae59` | `172e3151` | passed | `172e3151` 增量实测通过；覆盖 `DesktopDevice` 身份隔离、`https://`/`wss://`/`[::1]` 解析、错 `pairingToken` `401`、`pollToken` 不出壳、双无头并发、`256 KiB` WSS 截断、非网络断线重连次数 `0` 与 JSON 冒号脱敏 |
| DESK-012 | tester `9171ae59` | `172e3151` | passed | `172e3151` 增量实测通过；含无 `Content-Length` `StreamBody` 分块超 `2 MiB` `413` 与越界 `Range` 透传 `416` 实测、offset-0 与非 0 `206` PNG、`svg/html` 强降级零缓存、Origin/穿越/撤销拦截、远程上行及 19 命令白名单 |
| DESK-013 | tester `9171ae59` | `172e3151` | passed | `172e3151` 增量实测通过；经真实可控半开中继与双无头节点验证路由失败降级、墙钟回拨不误踢、5 连调仅发 1 次 Ping 与三路探活秒级恢复及健康节点 `connection_generation` 零中断 |
| WKBN-010 | tester `9171ae59` | `2922859f` | passed | 同源复用 `2922859f` 且 `172e3151` 复跑 `npm run check:web` 全绿；覆盖三节点乱序并发与 `(nodeId, sessionId)` 隔离、单节点断线绝缘及零 DOM / 零 `@tauri-apps/*` |
| WKBN-011 | tester `9171ae59` | `172e3151` | passed | `172e3151` 增量实测通过；含省略 `disconnectCategory` 归一化为 `null` 断言与双内核引导/纯远程切本机/多节点分组/单段 `/__mock_blobs/<id>?nodeId=` 及 `390×600` 零溢出 |
| WKBN-012 | tester `9171ae59` | `172e3151` | passed | `172e3151` 增量实测通过；双内核实测明文/畸形拦截、`pairingToken`/`auriga-pair:v1:` DOM 零残留、2A 轮询、四类断连文案与 300ms 5 次系统事件节流仅 1 次探测 |
| WKBN-013 | tester `9171ae59` | `172e3151` | passed | `172e3151` 增量实测通过；双内核实测按 scope 隐藏远程运维、默认 `127.0.0.1:0` 与自定义 PEM 预检确认弹窗、TTL 边界与倒计时、2A 审批/拒绝、设备撤销及窄视口零溢出 |

- 未执行项与已知限制：① Linux（`AF_NETLINK` / 无密钥环引导 / `WebKitGTK`）与 macOS（`PF_ROUTE` / `WKWebView`）原生运行时受限于当前 Windows 宿主环境无法本机实跑，留待三平台 CI 矩阵验收；② Playwright E2E 按 `tests.md` 边界约定采用受控内存模拟传输层。
- 问题关闭依据：WP6 独立集成验收（`2922859f` + `172e3151`）`0 defects`；R1 双视角检视（`28bad53e` / `281d3468`）`0 blocker` / `0 major`，4 条 `minor` 均修复于 `172e3151` 并经原审阅者增量复核 `closed`。
