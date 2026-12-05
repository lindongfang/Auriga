# Tasks

## 1. 三平台零新依赖网络路由变动监听原语（WP1）

- [x] 1.1 WP1 在根 `Cargo.toml`、`Cargo.lock` 为 `windows-sys` 补充 `Win32_NetworkManagement_IpHelper`、`Win32_NetworkManagement_Ndis` 与 `Win32_Networking_WinSock` 同版本特性（零新增外部 crate 或多版本冲突），在 `auriga-platform` 落地同步模块 `net_watch`（Windows `NotifyIpInterfaceChange` + `NotifyRouteChange2` 半初始化失败先注销与退出严格先 `CancelMibChangeNotify2` 再停防抖线程与释放上下文、Linux `AF_NETLINK` + `pipe2` + `poll`、macOS `PF_ROUTE` + `pipe` + `fcntl(FD_CLOEXEC/O_NONBLOCK)`、`300 ms` 防抖合并及最佳努力受限降级 `PlatformError`）与对应单测；完成判据：`cargo test -p auriga-platform --locked && cargo clippy -p auriga-platform --all-targets --locked -- -D warnings` 全绿，满足 `PLAT-020` 平台原语要求。

## 2. 桌面多节点远程客户端、纯远程分支与跨节点安全旁路（WP2）

- [x] 2.1 WP2 在 `crates/host/Cargo.toml` 将已锁定客户端网络/TLS 依赖（`rustls`、`tokio-rustls`、`rustls-pki-types`、`ring`、`tokio-tungstenite`、`tungstenite`、`hyper` client、`hyper-util`、`http`、`http-body-util`、`bytes`、`futures-util`）仅设为 `optional = true` 并挂入 `desktop-shell`；落地 `<data_dir>/desktop_client.json` 独立节点元数据读写（原子写且零落盘敏感凭据）、`KeyPurpose::DesktopDevice` 延迟按需初始化（`load_or_init_key` / `load_key_if_exists`，`PendingModeChoice` 阶段零创建密钥文件与零阻断 Linux 引导），以及 `auri-desktop` `--mode local-host | remote-only` 启动状态机（CLI `--mode` 不覆写已有配置、空目录进 `pending_mode_choice`、`remote_only` 零生成 `host.lock`/`control.db`/`transcript.db`/`blobs/` 与零拉起 `auri daemon`、兼容老库 `control.db` 与既有 `--smoke-exit-after-ready`、运行期 `OptionalLocalClientSlot` 遗传主窗口回调附着并踢除同 `nodeId` 远程连接）；完成判据：`cargo test -p auriga-host --features desktop-shell --locked` 模式状态机测试通过 `DESK-010` 及 `PV2` 全量依赖门禁。
- [x] 2.2 WP2 落地 `crates/host/src/desktop/remote_pool.rs`（`RemoteNodePool`：Direct TLS 1.3 Only SPKI 固定校验、`256 KiB` WSS 帧/消息硬限、IPv6 去括号 `ServerName`、`https://`/`wss://` 2A 配对提交与内存态 `pollToken` 隔离、`sign_jws_es256` 单次 `Hello`、权威 `Welcome.nodeId` 与同 `nodeId` WS Close 自连回环踢出、`RemoteDisconnectCategory` 零盲目重连及方案 A+ 四源 single-flight `2s` Ping 快连与防回拨巡检），在 `crates/host/src/blob_read.rs` 抽离纯字节切片 `sniff_safe_content_type_bytes` 支撑多节点 `auriga-blob`（`/nodes/<nodeId>/<blobId>` 与兼容路径 `/<blobId>`、动态读取本机上下文、`2 MiB` 流式截断、MIME 白名单与 offset-0 复检防误降级及零明文磁盘缓存）与上行按 `x-auriga-node-id` 分流，在 `crates/host/src/logging.rs` 补齐 JSON 冒号形式敏感令牌脱敏规则，登记含 `desktop_inspect_tls_cert` 在内的全部新增 `"main"` 桌面命令至 `build.rs`、`capabilities/main.json`、`permissions/`、`desktop/security.rs` 与 `m3_desktop_shell.rs` `desk_004` 样本，并落地全链路多节点+半开代理+脱敏集成测试；完成判据：`cargo test -p auriga-host --features desktop-shell --locked` 全绿通过 `DESK-011`~`DESK-013`、`DESK-012` 白名单检查及零泄漏扫描。

## 3. `@auriga/contract-client` 纯协议多节点内核（WP3）

- [x] 3.1 WP3 在 `clients/packages/contract-client/src/multinode.ts`（并经 `index.ts` 导出）落地零 DOM 与零 `@tauri-apps/*` 的 `MultiNodeSessionManager` 纯协议多节点协调管理器（独立节点状态/断线分类、复用 `FrameSessionTransport`、`createStreamWithRecovery` 与 `(nodeId, sessionId)` 隔离、单节点掉线与重连零干扰他节点），并在 `clients/tests/unit/multinode-client.test.ts` 补齐并发调度与隔离单测；完成判据：`npm --prefix clients run build && npm --prefix clients run check:static && npm --prefix clients run test:unit` 全绿通过 `WKBN-010`。

## 4. `@auriga/desktop-workbench` 多节点、纯远程引导与宿主远程运维界面（WP4）

- [x] 4.1 WP4 升级 `workbench-store.ts`、`platform-port.ts`（`DesktopBootstrapState` 扩展字段向后可选、非 Tauri 单段 `/__mock_blobs/<id>?nodeId=` 兼容、`resolveBlobUrl(nodeId, blobId)`、`stageEphemeralBlob(..., nodeId)` 与 `online`/`focus`/`visibilitychange` 节流探活联动）、`DesktopWorkbenchApp.tsx`（先检查 `mode` 再按需激活本机通道）与多节点组件：交付全新首次启动二选一引导弹窗、纯远程零本机视图与一键开启本机入口、左侧按 `nodeId` 分组会话树与跨节点权限裁剪、「添加/配对远程节点」向导（`https://`/`wss://` 配对码、隐藏 `pairingToken`、2A 轮询、断连分类与移除重连）以及严格对齐真实 `auriga-contract` 字段与默认 `127.0.0.1:0`（含自定义 PEM 调用 `desktop_inspect_tls_cert` 预检 SPKI）的 `HostOpsPanel` 远程网关热开关确认弹窗、短期配对码签发复制、2A 轮询待审审批/拒绝与已配对设备撤销界面（`RemoteNotifier` 保留至 M5），全链路严守零 `innerHTML`、零原生 `<select>` 与防 WebKit 溢出，并补齐 Vitest 与 Playwright `chromium` + `webkit` 双内核（含 `390×600` 窄视口及 `/?smoke=1`、`WKBN-003` 回归）测试；完成判据：`npm run check:web` 全绿通过 `WKBN-011`~`WKBN-013`。

## 5. 架构文档同步与全仓基线校验（WP5）

- [x] 5.1 WP5 在 `docs/architecture/decisions.md` 登记 `ADR-0022`（桌面首次启动引导、方案 A+ 路由变动探活、多节点连接池与纯远程模式），同步更新 `docs/architecture/frontend.md`、`docs/architecture/platform.md`、`docs/dependencies.md`、`docs/roadmap.md`（更新 Milestone 4 收官状态）与 `README.md`，并执行全仓静态校验、依赖门禁、双内核检查与构建；完成判据：`npm run check && npm run build:rust` 与 `PV2` 全绿通过。

## 6. 集成验收与交付检视门禁（WP6）

- [x] 6.1 WP6 锁定本地功能分支干净集成 `commit SHA`（确保 `1.1`~`5.1` 已完成并提交，本项保持未勾选交接），由不继承开发对话的独立 `tester` 与独立双视角 `reviewer` 并行完成 `tests.md` 全量实测/环境边界记录及受控两步收敛检视；完成判据：全部阻断问题闭环、精简实测摘要回填 `plan.md` `Verification Results`，门禁全绿后在纯文档收尾 commit 勾选本项。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（本节保持普通列表，严禁使用 `- [ ]` 或 `- [x]`）：① 同步增量规范至 `openspec/specs/{host-platform,desktop-shell,desktop-workbench}/spec.md` → ② 移动变更目录至 `openspec/changes/archive/YYYY-MM-DD-m4-desktop-multinode-and-remote-mode/` 并补齐相对链接层级及文档引用 → ③ 合并新增用例至主归属 `testing/suites/{host-platform,desktop-shell,desktop-workbench}/tests.md` 并更新四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 校验全绿。
