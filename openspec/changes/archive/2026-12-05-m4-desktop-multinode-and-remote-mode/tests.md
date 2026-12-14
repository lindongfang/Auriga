# Tests

## 共用执行条件与真实边界

- **隔离临时数据目录、密钥槽位、端口与独立通道端点**：所有平台原语、无头远程节点（`auri` / `HeadlessHost`）、`auri-desktop` 多节点客户端及 `auriga-blob` / 上行旁路用例均必须在各自独立创建的随机临时 `--data-dir`、`--log-dir`、临时工作区与环回随机绑定端口 `127.0.0.1:0` 中执行，严禁读写用户真实应用数据目录、`control.db` / `transcript.db`、真实密钥环生产项或用户配置。
- **受管进程树与临时资源回收**：每条用例结束、超时或断言失败中止时，均须按序关闭测试 WS/TLS 客户端连接、`NetworkChangeWatcher` 句柄与桌面进程，触发宿主停机或整树强杀回收全部受管子孙进程，等待释放 `host.lock` 后彻底删除临时目录与短路径 Unix Domain Socket 残留。
- **真实与可控替身边界**：
  - `PLAT-020` 在本机普通用户权限下真实验证对应平台的系统监听原语初始化、唤醒与注销路径，其中容器/受限环境初始化失败分支与并发注销压力测试通过内部可注入失败桩与真实 OS 句柄联动验证，完整 Windows/macOS/Linux 三平台闭环需在三平台本地及 GitHub Actions 矩阵（`windows-latest`、`ubuntu-latest`、`macos-latest`）分别验证；
  - `DESK-010`~`DESK-013` 使用正式编译的 `auri-desktop`、`HeadlessHost` 与真实 Direct TLS 1.3 + `auriga-remote-gateway` 环回无头远程节点运行端到端校验，半开丢包探测可通过本机受控 TCP 中继丢包桩与显式时钟跳变/IPC 探活接口组合复现确定性超时；
  - `WKBN-010`~`WKBN-013` 的纯内核状态机测试在 Vitest `environment: "node"` 运行，桌面工作台 UI 与交互回归在 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核下由受控内存多节点模拟传输层与 `HostPlatformPort`/`DesktopBridgePort` 测试桩驱动（含 `/?smoke=1` 与 `WKBN-003`~`WKBN-009` 零回归校验）。
- **产物与脱敏边界**：原始执行日志、脱敏扫描采样与双内核失败截图统一存放在被 `.gitignore` 忽略的 `testing/runs/m4-desktop-multinode-and-remote-mode/` 下（本文档仅用反引号路径提及，严禁写入 Markdown 超链接或用例执行结果）；所有测试禁止向日志或磁盘持久化私钥、`auriga-pair:v1:`、`pairingToken`、`pollToken` 与 ES256 JWS 原文。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/host-platform/spec.md | 三平台本地网络接口与路由变动只读监听与优雅降级 | 三平台路由变动监听句柄初始化、事件唤醒、安全关闭与受限失败返回 | PLAT-020 |
| specs/desktop-shell/spec.md | 桌面首次启动模式引导、纯远程零本机状态与按需切回本机 | 全新首次启动二选一、纯远程零本机痕迹、切回本机及老用户自动附着 | DESK-010 |
| specs/desktop-shell/spec.md | 桌面端独立设备身份、2A 配对客户端与多节点 SPKI 固定接入及自连拦截 | 桌面同时接入多远程节点并存、2A 在线配对、撤销实时踢出与自连拦截 | DESK-011 |
| specs/desktop-shell/spec.md | 桌面多节点 `auriga-blob` 安全代理下行与上行附件按节点分流 | 跨本机与远程节点的 `auriga-blob` Range 代理、主动载荷降级与上行分流 | DESK-012 |
| specs/desktop-shell/spec.md | 桌面多节点休眠时钟跳变与网络路由变动快速探活重连 | 半开死连接探活触发秒级重连而健康连接零中断复用 | DESK-013 |
| specs/desktop-workbench/spec.md | 纯协议多节点连接内核、状态按节点隔离与断线分类提示 | 多节点内核隔离调度、独立重连与错误分类上报 | WKBN-010 |
| specs/desktop-workbench/spec.md | 桌面首次启动二选一引导、纯远程无本机视图与多节点会话工作台 | 首次引导选择纯远程、启用本机与多节点分组侧栏在双内核下无溢出渲染 | WKBN-011 |
| specs/desktop-workbench/spec.md | 桌面端发起远程配对连接与断开重连及权限范围视图裁剪 | 粘贴配对码验证指纹提交 2A 配对、状态轮询反馈与重连删除 | WKBN-012 |
| specs/desktop-workbench/spec.md | 本机宿主远程网关热开关、配对码签发、2A 待审审批与已配对设备撤销界面 | 宿主运维面板热启远程网关、签发配对码、核对指纹审批 2A 请求与撤销设备 | WKBN-013 |

## Cases

### PLAT-020 三平台网络接口与路由变动监听、确定性停机防 UAF、受限降级与供应链门禁

- 用例级别：L3/L4（Windows/macOS/Linux）
- 操作步骤：在普通操作系统用户下执行 `cargo test -p auriga-platform --locked`、供应链合规与依赖隔离门禁校验：① **三平台非特权监听初始化、事件防抖合并与幂等顺序注销**：调用 `NetworkChangeWatcher::start(Duration::from_millis(300), sink)`（Windows 使用 `NotifyIpInterfaceChange` + `NotifyRouteChange2`；Linux 使用 `AF_NETLINK` + `pipe2` + `poll`；macOS 使用 `PF_ROUTE` + `pipe` + `fcntl(O_NONBLOCK/FD_CLOEXEC)`），通过可控测试唤醒桩连续注入高频变动脉冲验证 `300 ms` 防抖合并次数；随后在高频事件并发在途期间连续启停多轮并验证幂等 `shutdown(self)` / `Drop` 严格遵循“先撤销系统注册 / 写自管道等待回调与 `join()` 线程退出 → 再释放上下文”，另测试 Windows 半初始化（首个句柄成功、第二个句柄失败）先 `CancelMibChangeNotify2` 再释放上下文不泄漏；② **受限操作系统失败降级返回**：通过 `start_with_backend_for_test`（模拟禁用 `AF_NETLINK` / 系统注册报错）触发初始化失败，校验返回结构化 `PlatformError` 且无 panic/泄漏；③ **供应链合规与工作区隔离门禁**：检查根 `Cargo.toml`（仅 `windows-sys` 补充 `Win32_NetworkManagement_IpHelper`/`Ndis`/`WinSock` 同版本特性，零新增外部 crate）与 `crates/node/Cargo.toml`（客户端网络栈仅 `optional = true` 挂载于 `desktop-shell`），运行 `cargo test -p auriga-node --test workspace_dependency_rules --locked`、`cargo test -p auriga-node -p auriga-desktop --all-features --test workspace_dependency_rules --locked`、`cargo deny check --locked`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`，并对全部 6 个桌面目标运行 `cargo tree --locked --offline --target <triple> --edges normal,no-proc-macro` 对照无头 `auri` 与 `-p auriga-desktop`。
- 预期结果：① 三平台非特权用户下均安全初始化，Windows/Unix 句柄严格带 `FD_CLOEXEC`/`O_NONBLOCK` 且防抖合并有效；并发启停及半初始化失败零悬空回调、零 UAF 与零句柄泄漏；② 受限底层错误精确返回结构化 `PlatformError` 供降级；③ `workspace_dependency_rules`、`cargo deny check --locked` 与 `clippy` 全绿通过，仅 `auriga-platform` 直接依赖 `windows-sys`/`libc`、`node_layer_rules` 验证远程传输的工作区导入限于 `auriga-protocol`、无头 `auri` 零 GUI/远程客户端传递依赖，全部 6 个桌面目标零 `option-ext` 与运行时 `MPL-2.0` 依赖。

### DESK-010 首次启动模式引导、纯远程零本机痕迹、按需切回本机与老用户自动附着

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在独立隔离临时 `--data-dir`、`--log-dir` 中使用正式编译的 `auri-desktop` 及 `crates/node/tests` 桌面壳集成测试（`cargo test -p auriga-node -p auriga-desktop --all-features --locked`）依次验证六组路径：① **全新交互式首次冷启动（不提前初始化密钥文件）**：在空 `data_dir`（无 `desktop_client.json`、无 `control.db`、不传 `--mode` 与 `--smoke-exit-after-ready`）启动状态机读取 `DesktopBootstrapState`，确认处于 `pending_mode_choice` 且 `data_dir` 下零生成 `host.lock`、`control.db`、`transcript.db`、`blobs/`、`keys/` 及后台 `auri daemon`；另测 Linux 无密钥环下 `PendingModeChoice` 不阻断引导；② **选择纯远程、CLI `--mode` 覆盖与不覆写既有偏好**：先测试 `--mode remote-only --smoke-exit-after-ready` 在空目录正常退出且零创建本机文件/锁；测试先写 `startupMode: "local_host"` 再传 `--mode remote-only` 验证 CLI `--mode` 不覆写持久化配置；测试传入非法 `--mode invalid` 退出码 `2`；在交互态调用 `desktop_select_startup_mode("remote_only")` 后校验 `desktop_client.json` 与零本机库/锁/进程；③ **纯远程运行期按需切回并无缝附着本机宿主（含回调遗传与后置同 `nodeId` 自连踢出）**：在纯远程态且预先连入一个对应同目录 CLI 启动之本机守护的远端连接后，绑定主窗口 `ServerFrameCallback` 并调用 `desktop_enable_local_host`（与 `desktop_select_startup_mode("local_host")`），校验回调零丢帧遗传、自动拉起/附着取得 `LocalOwner`、`auriga-blob` 动态切至本机 `blobs_dir`，且先前的同 `nodeId` 远程连接被立即踢断为 `self_loopback`（停止自动重连）；④ **老用户历史 `control.db` 默认自动附着本机**：在仅预置 `control.db` 目录默认启动状态机，校验直接入 `local_host`；⑤ **既有 `--smoke-exit-after-ready` 空目录 CI 回归**：不带 `--mode` 执行 `auri-desktop --data-dir <empty> --log-dir <log> --smoke-exit-after-ready` 验证退出 0 随后清理停机。
- 预期结果：① 全新空目录首次启动 `mode == "pending_mode_choice"`（`connected == false`、`nodeId == ""`、`grantedScope == "unknown"`），零创建 `host.lock`/`control.db`/`transcript.db`/`blobs/`/`keys/` 与守护进程，Linux 无密钥环亦不阻塞引导；② `--mode remote-only` 与交互切纯远程保持零本机痕迹且 CLI `--mode` 不篡改已有 `desktop_client.json`，非法 `--mode` 返退出码 `2`；③ 运行期切回本机后零丢帧挂载 `LocalOwner`、`auriga-blob` 立即可读本地分片且自动踢除预先存在的同 `nodeId` 远程连接；④ 老库默认自动附着；⑤ 既有 `--smoke-exit-after-ready` 无回归退出 `0`。

### DESK-011 独立桌面设备身份、2A 在线配对、多节点 Direct TLS 1.3 SPKI 固定接入、自连拦截与全链路脱敏

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录运行 `cargo test -p auriga-node -p auriga-desktop --all-features --locked` 多节点端到端测试：启动 1 个本机宿主（`local_host`）与 2 台独立无头远程节点（`HeadlessHost` A 与 B，分别开启 `remote_enable` 于 `127.0.0.1:0` Direct TLS 1.3 Only 并分别导出默认 **`https://` 配对码**与 **`wss://` 兼容配对码**）：① **独立桌面设备身份与 2A 在线配对全正负向**：核对 `KeyPurpose::DesktopDevice` 派生的 `desktopDeviceId` 与本机 `NodeIdentity` 相互独立；调用 `desktop_preview_pairing_code` 解析节点 A（`https://` 默认格式，含 IPv6 `[::1]` 解析对照测试）与节点 B（`wss://` 格式）配对码，并验证畸形/`http://`/`ws://`/非 64 位 hex SPKI/含 query 的配对码全部被拒；调用 `desktop_submit_pairing`（仅返回不透明 `pairingSessionId`，确认 `pollToken` 不透出到 IPC 返回值）发起严格符合 `RemotePairingSubmitInput` 契约的请求并经 `desktop_poll_pairing` 观测 `pending`，同时构造格式合法但错误 `pairingToken` 的提交请求确认远端返回 `401` 拒绝；分别在节点 A、B 执行 `pairing_request_decide(Approve)`（另测 `Reject` 与过期 `401`/`404`），观测轮询收敛为 `approved` 并仅持久非敏感元数据进 `desktop_client.json`；② **多节点并发接入与 `256 KiB` 帧限制**：同步接入本机宿主与远程节点 A、B（各自 TLS 1.3 Only + SPKI 恒定时间比对 + `sign_jws_es256` 现签 `scope = "ws"` JWS 单次 `Hello(RemoteSessionClient)`），核对 `Welcome.nodeId` 并向节点 A、B 分别创建同名工作区会话确认 `auriga://remote-server-frame` 按 `nodeId` 严格隔离，且验证客户端 WSS 拒绝 `> 256 KiB` 下行帧；③ **异常分类与停止自动重连计数断言**：分别验证 a) 篡改期望 SPKI 指纹拒连报告 `tls_spki_mismatch`；b) 将本机宿主自身配对码传入 `desktop_preview_pairing_code`/`desktop_submit_pairing` 及强行注入 `Welcome.nodeId == local_node_id` 验证拦截并发 WS Close 帧断开报告 `self_loopback`；c) 关闭节点 B 监听端口报告 `network_unreachable`；d) 节点 A 调用 `device_revoke` 踢出桌面设备转态 `auth_rejected`；对 `tls_spki_mismatch`、`self_loopback` 与 `auth_rejected` 连续等待若干退避周期断言后台自动重连尝试计数 **严格等于 `0`**，随后移除节点核对 `desktop_client.json` 清除；④ **全链路脱敏扫描（含 JSON 冒号形式）**：对桌面日志（含构造包含 `"pairingToken":"..."`、`pairingToken=...`、`"pollToken":"..."`、`"compactJws":"..."`、`auriga-pair:v1:...` 的模拟错误文本过 `redact_sensitive_text`）、`desktop_client.json` 与错误输出扫描验证零泄漏。
- 预期结果：① 桌面设备身份与本机 `NodeIdentity` 严格隔离；`https://` 与 `wss://` 配对码均正常解析，明文与格式错误被拒绝；错 `pairingToken` 被远端返 `401`，`pollToken` 绝不跨 IPC 返回；② 本机与两台远程节点同时在线隔离协同，WSS 帧严格限制 `256 KiB`；③ 错 SPKI、自连、不可达与撤销四类断连精准区分，`tls_spki_mismatch`、`self_loopback`、`auth_rejected` 后自动重连次数恒为 `0`；④ 全链路日志、`desktop_client.json` 与 JSON 冒号形式错误扫描均零泄漏私钥、`auriga-pair:v1:`、`pairingToken`、`pollToken` 与 JWS。

### DESK-012 多节点 `auriga-blob` 下行代理、主动载荷降级、上行按节点分流与最小权限白名单

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在同时挂载本机宿主与远程无头节点 R（及纯远程无本机宿主对照环境）的隔离测试集（`cargo test -p auriga-node -p auriga-desktop --all-features --locked`）执行校验：① **`auriga-blob` 兼容路径、本地别名与远端 `Range` 代理**：以主窗口（`"main"` + 平台 `MAIN_ORIGIN`）依次请求 `/<local_blob_id>`、`/nodes/<local_node_id>/<local_blob_id>`、远端全量 `/nodes/<remote_node_id>/<remote_png_id>`、起始偏移 0 分片（`Range: bytes=0-63`）、**非 0 偏移分片（`Range: bytes=8-127`，确认不被魔数嗅探误降级）**，以及故意构造返回 `> 2 MiB` 的远端流式超限载荷（含超大 `Content-Length` 与无头流式超 `2 MiB`）与越界 `Range`；② **远端主动载荷强降级与 `Content-Type` 白名单过滤**：在远端预置无扩展名 `<svg>` 与 `<html>` 载荷，以及伪装返回非法 MIME 的文本流，验证桌面本地 `sniff_safe_content_type_bytes` 与 MIME 白名单均强制降级为 `text/plain; charset=utf-8` 并附三项安全响应头；③ **`Origin` / 非法节点 / 穿越拦截及撤销断连即时拒拉**：测试缺失/多值/伪造 `Origin`、非 `"main"` 窗口、`..` 路径穿越（返 `400`）、未知或未配对 `<nodeId>`（返 `404`/`403`）、以及节点 R 断连或被撤销后重拉返 `503`/`403` 且桌面 `data_dir`/`log_dir` 下零落盘远端 `Blob` 明文文件；④ **上行附件按 `x-auriga-node-id` 分流**：分别向本机节点（含省略头、本机节点 ID 及纯远程缺节点头被拒）与远程节点 R 上传合法 PNG 及超 `16 MiB` 载荷（被拒），核实对应节点 `blobs/` 与租约状态；⑤ **白名单联动与回归同步检查**：验证所有新增白名单命令（含 `desktop_inspect_tls_cert` 预检合法与坏 PEM 报错）均强制检验 `window.label() == "main"` 并同步登记 `build.rs`、`permissions/autogenerated/`、`capabilities/main.json`、`desktop/security.rs` 与 `m3_desktop_shell.rs` `desk_004` 测试夹具样本。
- 预期结果：① 本机兼容路径、`/nodes/<local_node_id>/<id>`、远端全量、offset-0 `Range` 与非 0 offset `206` PNG 分片均返回准确状态与保留正确 `image/png`；远端响应超 `2 MiB` 在流式读取中止返 `413`、越界返 `416`；② 伪装 `<svg>`、`<html>` 与非白名单 MIME 全被降级 `text/plain; charset=utf-8` 且含完整三项安全头与精确 `Access-Control-Allow-Origin`；③ 错 `Origin`/非主窗口返 `403`，穿越返 `400`，未知节点与断连撤销及时拒拉且本地零缓存；④ 上行按节点准确分流并在纯远程缺头或超 `16 MiB` 时拒绝；⑤ 全套桌面命令白名单与 `desk_004` 负向拦截测试全绿通过。

### DESK-013 方案 A+ 四源单飞探活、半开死连接秒级重连、健康连接复用与降级容错

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在隔离测试集（`cargo test -p auriga-node -p auriga-desktop --all-features --locked`）启动桌面 `RemoteNodePool` 并同时经 Direct TLS 1.3 SPKI 固定连接 2 台真实无头远程节点（节点 A 经受控 TCP 中继代理转发以便静默切断流量制造真实半开连接；节点 B 直连无头节点保持健康并挂活跃流）：① **三路触发源各自独立校验与单飞节流防风暴**：在保持节点 B 正常收发、静默切断节点 A 代理流量形成半开死连接下，依次独立验证：a) 注入 `> 5s` 墙钟前进跳变探测（并对照注入 `SystemTime` 向后回拨 `10s` 验证不误踢也不下溢 panic），待恢复/重置后在距上次探测超过 `1s` 抑制窗外独立验证；b) 调用 `desktop_probe_remote_connections`（并在 `200ms` 窗口内连续高频调用 `5` 次，断言对节点 B 仅实际下发 `1` 次 WebSocket `Ping`）；c) 在超过抑制窗且重建单侧半开态下经 `NetworkChangeSink` 触发路由变更脉冲；② **半开秒级断连快连与健康零中断**：观测节点 B 连接代数/流句柄保持不变且零断连，节点 A 在 `2s` 单飞 Ping 超时后立即触发 `network_unreachable` 并闭合旧 TLS/TCP 句柄，恢复代理后有界指数退避自动重连；③ **路由监听初始化失败静默降级**：注入失败版 `NetworkChangeWatcher` 测试桩构造桌面连接管理器与状态，校验记脱敏 `WARN` 日志而其余探活与连接功能正常。
- 预期结果：① 墙钟前进跳变、IPC 主动探测与路由变动脉冲三路各自独立验证均可在 `~2s` 内准确识别半开死连接，而墙钟回拨绝不引发下溢或误踢；② 高频重复调用与并发在途请求受 single-flight 严格钳制（5 次连调仅发 `1` 次 Ping）；健康节点 B 全程零中断复用，半开节点 A 超时断开并在恢复后自动重连；③ 路由监听失败降级输出脱敏警告而不阻塞启动与其余探活通路。

### WKBN-010 `@auriga/contract-client` `MultiNodeSessionManager` 并发隔离、独立重连与零 DOM/Tauri 边界

- 用例级别：L1/L2/L4
- 操作步骤：在 `clients/` 下运行 Vitest Node 单测与静态边界测试（`npm --prefix clients run build && npm --prefix clients run check:static && npm --prefix clients run test:unit`）：① **三节点并发调度与 `(nodeId, sessionId)` 严格隔离**：在 `environment: "node"` 于 `clients/tests/unit/multinode-client.test.ts` 驱动 `MultiNodeSessionManager` 同时挂载 `"local"`、`remote-a`、`remote-b` 三个模拟 `RawFrameChannel` 节点，向三节点同一逻辑名称 `"sess-shared"` 交错发指令（含乱序响应）与订阅 `CursorStream`；② **单节点断连重连与错误分类相互绝缘**：对 `remote-a` 注入 2 个在途请求后触发 `network_unreachable` 断线并恢复重连；向 `remote-b` 分别注入 `tls_spki_mismatch` 与 `auth_rejected`（`DeviceRevoked`）；期间持续向 `"local"` 节点推送高频 `StreamDelta` 增量帧；③ **零 DOM 与零 `@tauri-apps/*` 静态守卫**：运行 `npm --prefix clients run check:static` 核实 `packages/contract-client/tsconfig.json` 保持 `"lib": ["ES2023"]` 与严格模式，且 `security-boundaries.test.mjs` / `workspace-boundaries.test.mjs` / ESLint 校验 `multinode.ts` 零 DOM 与零 Tauri 绑定。
- 预期结果：① `"local"`、`remote-a`、`remote-b` 即使复用同名会话也维持各自独立状态、游标与响应映射；② `remote-a` 断线仅拒斥其自身 2 个在途请求并在重连后恢复；`remote-b` 错误精确归类而绝不波及 `"local"` 与 `remote-a`；`"local"` 实时流全程零掉帧与零中断；③ `@auriga/contract-client` 纯 Node 与零 DOM/Tauri 静态门禁全绿。

### WKBN-011 桌面工作台首次二选一引导、纯远程无本机视图、多节点分组侧栏与双内核零回归

- 用例级别：L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在 Vitest Store 单测及 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核（`npm --prefix clients run check`）下验证：① **首次引导与纯远程态**：以 `mode = "pending_mode_choice"` 初始化工作台，校验居中二选一引导弹窗（「本机 + 远程宿主」与「纯远程客户端」），选「纯远程客户端」后验证进入 `remote_only` 空态：隐藏 `HostOpsPanel` Tab、展示添加远程节点空态指引与「开启本机宿主」快捷按钮；点击「开启本机宿主」恢复本机节点与运维面板；并同步验证 `mode = "local_host"` 时绝不弹窗阻断；② **多节点分组侧栏、跨节点 `auriga-blob` 单段兼容参数与权限裁剪**：同时挂载 1 个本机节点（`local_owner`）与 2 台远程节点（在线 `remote_client` 与 `remote_notifier`/断连节点），验证分组侧栏切换与各自新建会话；触发跨节点 `loadBlobRange` 验证非 Tauri 模拟测试请求发送 `/__mock_blobs/<blobId>?nodeId=<nodeId>`（单段路径兼容）；验证远程节点隐藏宿主运维入口、`remote_notifier` 隐藏会话写入口；③ **双内核防溢出、零原语违规与全面回归**：在 `390×600` 窄视口与 `1280×800` 视口注入超长节点名/标题，检验 `chromium` 与 `webkit` 下无水平/垂直溢出、零原生 `<select>`、零 `innerHTML`、零控制台报错，并复跑既有 `/?smoke=1` 与 `WKBN-003`~`WKBN-009`（核对 `WKBN-003` `**/__mock_blobs/*` 路由拦截全绿）。
- 预期结果：① 引导、纯远程切本机与自动跳过逻辑准确且不触发本机断连错误横幅；② 多节点分组侧栏、`(nodeId, sessionId)` 切换、`/ __mock_blobs/<id>?nodeId=` 参数透传及权限裁剪均严格生效；③ `chromium` 与 `webkit` 双内核窄/宽视口零溢出、零 `<select>`、零 `innerHTML`、零 `console.error`/`pageerror`，`/?smoke=1` 与既有 `WKBN-003`~`WKBN-009` 全绿零回归。

### WKBN-012 工作台添加与配对远程节点向导、2A 轮询反馈、节点操作与双内核无溢出

- 用例级别：L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在 Playwright `chromium` 与 `webkit` 双内核（含 `390×600` 窄视口与 `1280×800` 视口）及 Vitest 下驱动「添加远程节点」向导与探活交互：① **无效输入前端立即拦截**：分别粘贴空串、非 `auriga-pair:v1:` 前缀、畸形 Base64、明文 `http://`、`ws://` URL 与非 64 位 hex `spkiSha256`，核验前端报错阻断且 `submitPairing` 调用次数保持 `0`；② **有效配对码指纹展示、脱敏与 2A 轮询**：先后粘贴合法 `https://` 与 `wss://` 配对码，确认面板回显目标地址、`nodeId` 与 4 字符分组 SPKI 指纹并扫描弹窗全部 DOM 文本及属性确认零出现 `pairingToken`/`auriga-pair:v1:` 原文；提交后轮询观测 `pending` → `approved` 自动出现在左侧在线分组，并另测 `rejected` 与 `expired` 错误反馈；③ **断连分类、重连移除与高并发系统事件节流断言**：分别注入 `network_unreachable`、`tls_spki_mismatch`、`auth_rejected`、`self_loopback` 核对区分文案，测试手动断开/重连/移除节点，并在 `300ms` 内连续派发 `5` 次 `window` `online` + `focus` + `visibilitychange` 事件，断言测试桩 `probeRemoteConnections` 被节流钳制仅触发 `=== 1` 次；④ 测量双内核窄视口零溢出与零报错。
- 预期结果：① 非法前缀/`http://`/`ws://`/非 64-hex SPKI 均在前端零发请求拦截；② `https://` 与 `wss://` 有效配对码均精准展示目标地址与分段 SPKI 且 DOM 零泄漏 `pairingToken`；2A 轮询状态流转准确；③ 四类断连提示明确区分，连续多事件派发严格节流至 `1` 次探测调用，节点操作无误；④ 双内核零 `<select>`、零 `innerHTML`、零溢出与零控制台报错。

### WKBN-013 `HostOpsPanel` 本机远程网关热开关、配对码签发、2A 审批与设备撤销界面

- 用例级别：L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在 Playwright `chromium` 与 `webkit` 双内核（含 `390×600` 窄视口与 `1280×800` 视口）及 Vitest 单元测试下验证宿主远程运维 UI：① **权限隐藏对照**：以 `grantedScope = "remote_client"`（及 `"remote_notifier"`）加载，确认彻底隐藏整个 `HostOpsPanel` 及全部远程开关、配对码、2A 审批与设备撤销按钮；② **热开关默认地址 `127.0.0.1:0` 与自定义证书预检弹窗**：以 `local_owner`（对照 `local_admin`）进入运维面板远程区，留空监听地址以自签名点击「开启远程网关」确认弹窗回显默认 `127.0.0.1:0`、`SelfSignedSpkiPinned` 与 `hostStatus.identityFingerprint` 分组 SPKI；再填写自定义监听地址与模拟 PEM 路径，验证通过 `inspectTlsCert` 预检返回真实叶证书 SPKI 指纹后再弹出 `ConfirmDialog`（先点取消零发送 `remote_enable`，再确认后发送 `remote_enable` 并显示 `listenAddr` 与「关闭远程网关」）；点击关闭验证 `remote_disable`；③ **短期配对码生成与安全复制**：输入可选通告地址（校验页面存在无中继、需自行保障网络可达性的提示文案）与 TTL（测 `<30` / `>600` 前端与校验拦截），生成后观测倒计时、调用受控剪贴板复制并核验不显示永久私钥；④ **2A 轮询队列真实契约审批/拒绝**：通过 `pairing_requests_list` 轮询获取真实字段（`requestId`、`deviceId`、`role`、4 字符分组 `publicKeyFingerprint`、`createdAtMs`、`expiresAtMs`，无虚构设备名），经 `ConfirmDialog` 批准第一条触发 `pairing_request_decide(Approve)`，拒绝第二条触发 `Reject`；⑤ **已配对设备清单与二次确认撤销**：合并 `WatchTopic::PairedDevices` 与 `device_list`（展示 `deviceId`、`role`、`revoked`、`authGeneration`、`publicKeyFingerprint`、`tamperedRecordCount`），点击撤销先测弹窗取消再确认触发 `device_revoke` 并核验列表刷新为 `revoked: true`；全程检验零 `<select>`、零 `innerHTML`、窄视口无溢出与零报错。
- 预期结果：① `remote_client`/`remote_notifier` 下远程运维彻底不可见；② 开启默认回退 `127.0.0.1:0`，自签名与自定义 PEM 均经受控 `ConfirmDialog` 展示真实监听地址、模式与叶证书 SPKI 指纹后才执行；③ 短期配对码显示倒计时与无中继提示、边界拦截有效且可复制；④ 2A 队列字段完全对齐 `auriga-protocol`，审批与拒绝即时更新列表；⑤ 设备撤销经二次确认生效；双内核零原生 `<select>`、零 `innerHTML`、窄/宽视口零溢出及零 `console.error`/`pageerror`。
