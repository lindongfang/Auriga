# session-execution 长期验收套件

- 对应长期规格：openspec/specs/session-execution/spec.md
- Stable IDs: SESS-001, SESS-002, SESS-003, SESS-004, SESS-005, SESS-006, SESS-007, SESS-008, SESS-009, SESS-010, SESS-011, SESS-012, SESS-013, SESS-014, SESS-015, SESS-016, SESS-017, SESS-018, DAEM-012, SESS-020, SESS-021, SESS-022, SESS-023, SESS-024, SESS-025, SESS-026, SESS-027, SESS-028, SESS-029, SESS-030, SESS-031, SESS-032, SESS-033, SESS-034, SESS-035, SESS-036, SESS-037, SESS-038, SESS-039, SESS-040, SESS-041, SESS-042, SESS-043, SESS-044, SESS-045, SESS-046, SESS-047, SESS-048, SESS-049, SESS-050, SESS-051, SESS-052, SESS-053, SESS-054, SESS-055, SESS-056, SESS-057, SESS-058, SESS-059, SESS-060, SESS-061, SESS-062, SESS-063, SESS-064, SESS-065, SESS-066, SESS-067, SESS-068, SESS-069, SESS-070, SESS-071, WGIT-007, WGIT-008, WGIT-009, IMB-010, IMB-011, IMB-016, IMB-027, CPN-001, CPN-002, CPN-003, CPN-004, CPN-005, CPN-006, CPN-007, IVL-001, IVL-002, IVL-003, IVL-004, IVL-005
- Source definitions: openspec/changes/archive/2026-12-02-m1-headless-session-loop/tests.md, openspec/changes/archive/2026-12-03-m2-collab-idempotency-approvals/tests.md, openspec/changes/archive/2026-12-03-m2-lifecycle-external-backup/tests.md, openspec/changes/archive/2026-12-03-m2-subagent-tree-pi-compat/tests.md, openspec/changes/archive/2026-12-05-acp-prewarm-and-read-warmer/tests.md, openspec/changes/archive/2026-12-06-codex-superset-control-plane/tests.md, openspec/changes/archive/2026-12-06-control-session-rename-b01/tests.md, openspec/changes/archive/2026-12-06-driver-model-permission-switch/tests.md, openspec/changes/archive/2026-12-06-elicitation-barrier-b06/tests.md, openspec/changes/archive/2026-12-06-fix-queued-prompt-lifecycle/tests.md, openspec/changes/archive/2026-12-06-git-worktree-isolation/tests.md, openspec/changes/archive/2026-12-07-contract-cleanup-cln01/tests.md, openspec/changes/archive/2026-12-07-control-session-init-config-cp01/tests.md, openspec/changes/archive/2026-12-10-p3-qa1-harness-alignment-428/tests.md, openspec/changes/archive/2026-12-11-acp-url-elicitation-reverse-notice-420/tests.md, openspec/changes/archive/2026-12-12-fix-watch-summary-refresh/tests.md, openspec/changes/archive/2026-12-12-harness-capabilities-session-options-498/tests.md, openspec/changes/archive/2026-12-12-isolate-root-session-recovery/tests.md, openspec/changes/archive/2026-12-12-isolate-shared-server-hot-bindings/tests.md, openspec/changes/archive/2026-12-12-session-recovery-enforcement/tests.md, openspec/changes/archive/2026-12-12-track-permission-mode-discovery/tests.md, openspec/changes/archive/2026-12-14-harden-workspace-git/tests.md, openspec/changes/archive/2026-12-14-integrate-main-backend/tests.md, openspec/changes/archive/2026-12-14-merge-control-plane-into-node/tests.md, openspec/changes/archive/2026-12-26-integrate-vue-workbench/tests.md
- [IVL-001 至 IVL-005 的共用执行条件与真实边界](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/tests.md#共用执行条件与真实边界)

## 需求关联

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/session-execution/spec.md | 控制面四层单向分层与能力令牌鉴权 | 四层单向依赖守护与越权指令拦截 | SESS-001、SESS-002 |
| openspec/specs/session-execution/spec.md | 协议入口连接生命周期、握手超时与资源限流 | 首帧握手超时、协议不兼容与在途并发限流 | SESS-003、SESS-004 |
| openspec/specs/session-execution/spec.md | 单根会话 `SessionActor` 串行定序、无阻塞落库与回放环续传 | 单会话流式执行、回放环无缝续传、取消与慢连接隔离 | SESS-005、SESS-006、SESS-012 |
| openspec/specs/session-execution/spec.md | 单根会话 `SessionActor` 串行定序、无阻塞落库与回放环续传 | 多子 Agent 交错索引合并保真、多次委派与无身份工具结果不伪造子会话 | SESS-011 |
| openspec/specs/session-execution/spec.md | 零进程拉起的历史只读分页与子 Agent 侧表查询编排 | 跨重启零进程拉起命中快照首屏与越权读拦截 | SESS-013 |
| openspec/specs/session-execution/spec.md | `(clientId, requestId)` 两级有界幂等、在途防重与设备撤销主动断连 | 两级有界幂等在途合并、同键异参冲突与设备撤销主动断开 | SESS-007、SESS-008 |
| openspec/specs/session-execution/spec.md | 多连接免顶号共享输入队列、动态状态推送与 Blob 租约旁路接入 | 多连接免顶号排队执行、动态 Watch 推送与非法附件拦截 | SESS-009、SESS-010 |
| openspec/specs/session-execution/spec.md | 多连接免顶号共享输入队列、动态状态推送与 Blob 租约旁路接入 | 排队提示词在取消、前序失败、派发失败与停机时的终态留痕 | SESS-020 |
| openspec/specs/session-execution/spec.md | 多连接免顶号共享输入队列、动态状态推送与 Blob 租约旁路接入 | `Blob` 认领收口至 `SessionActor` 杜绝队满与唤醒失败孤儿泄漏 | SESS-021 |
| openspec/specs/session-execution/spec.md | 人工交互会话空闲静默卸载、透明唤醒与每会话内存基线 | 默认策略、并发输入防误杀、缩时自动空闲卸载与原代际无感唤醒及内存基线 | SESS-014、SESS-015、SESS-036、SESS-067、DAEM-012 |
| openspec/specs/session-execution/spec.md | 人工交互会话空闲静默卸载、透明唤醒与每会话内存基线 | 满容量下浏览冷会话和重看热会话 | SESS-063、SESS-064、SESS-067、SESS-036 |
| openspec/specs/session-execution/spec.md | 人工交互会话空闲静默卸载、透明唤醒与每会话内存基线 | 绑定失败、换代与退出的容量归属 | SESS-045、SESS-047、SESS-065、SESS-067、SESS-036、SESS-071 |
| openspec/specs/session-execution/spec.md | 人工交互会话空闲静默卸载、透明唤醒与每会话内存基线 | 超限时跳过受保护的会话 | SESS-036、SESS-066、SESS-014 |
| openspec/specs/session-execution/spec.md | 人工交互会话空闲静默卸载、透明唤醒与每会话内存基线 | 原连接可用与恢复能力未知 | SESS-015、SESS-068 |
| openspec/specs/session-execution/spec.md | 人工交互会话空闲静默卸载、透明唤醒与每会话内存基线 | 原生续接与加载的方法选择 | SESS-015、SESS-069 |
| openspec/specs/session-execution/spec.md | 人工交互会话空闲静默卸载、透明唤醒与每会话内存基线 | 恢复不可用与暂时故障的区分 | SESS-069、SESS-070、SESS-071 |
| openspec/specs/session-execution/spec.md | 活跃回合内存态静默软提示状态流转 | 10 分钟静默软提示跨重订阅保活、中途新输出消退与 `transcript.db` 零落库 | SESS-037 |
| openspec/specs/session-execution/spec.md | 本机登录环境重载与声明式配置移除的控制面转发 | `harness_reload_env` 与 `harness_config_remove` 权鉴及真实端口转发 | SESS-038 |
| openspec/specs/session-execution/spec.md | 外部原生会话零副作用浏览与发消息自动登记恢复 | 外部原生会话只读浏览零落库、发消息自动登记恢复与不支持能力报错 | SESS-016、SESS-017 |
| openspec/specs/session-execution/spec.md | 外部原生会话零副作用浏览与发消息自动登记恢复 | 外部原生会话只读连接池复用、跨会话预览隔离、写接管驱逐与五步停机归零 | SESS-016 |
| openspec/specs/session-execution/spec.md | 会话列表、归档控制与级联硬删除闭环 | 会话归档筛选与彻底硬删除在线订阅通知及全链路清理 | SESS-018 |
| openspec/specs/session-execution/spec.md | 唯一根 `SessionActor` 超集写指令定序与 `AccessScope` 权限隔离 | 活跃 `steer`、空闲 `fork`/`review` 串行定序及越权/状态校验拒绝 | SESS-022、CPN-001、CPN-002、CPN-003、CPN-004、CPN-005、CPN-006、CPN-007 |
| openspec/specs/session-execution/spec.md | `SessionRevert` 原生锚点映射、换代历史裁剪与在线订阅同步 | `SessionRevert` 跨轮次精确回退、在线订阅重同步与工作区磁盘零改写 | SESS-023 |
| openspec/specs/session-execution/spec.md | 控制面结构化 Diff 阈值裁剪与受管只读 Blob 旁路外置 | 超限 Diff 旁路写入只读 `df-` Blob、控制流裁剪与鉴权读取 | SESS-024 |
| openspec/specs/session-execution/spec.md | 会话重命名持久幂等执行、标题归一化脱敏与摘要实时广播 | `session_rename` 权限隔离、标题归一化脱敏、状态校验与零进程执行 | SESS-025、IMB-016 |
| openspec/specs/session-execution/spec.md | 会话重命名持久幂等执行、标题归一化脱敏与摘要实时广播 | `session_rename` 跨连接 `SessionsSummary` 实时广播与持久幂等跨重启重放 | SESS-026、IMB-016 |
| openspec/specs/session-execution/spec.md | Git Worktree 隔离创建、原生 Fork 挂载与按需先排空回收 | 并发双 Worktree 隔离创建、原生 Fork 挂载、冲突报错与失败补偿回滚 | SESS-027、SESS-035、WGIT-009 |
| openspec/specs/session-execution/spec.md | Git Worktree 隔离创建、原生 Fork 挂载与按需先排空回收 | `cleanupWorktree: false` 防误删保护与 `cleanupWorktree: true` 句柄先排空清理 | SESS-028、SESS-035、WGIT-007、WGIT-008、WGIT-009 |
| openspec/specs/session-execution/spec.md | 会话运行配置动态切换串行校验、权限拦截与摘要广播 | `session_config_update` 权限矩阵、能力与枚举校验、幂等重放及 `SessionsSummary` 实时广播 | SESS-029、SESS-030、IMB-010、IMB-011、IMB-016 |
| openspec/specs/session-execution/spec.md | 控制面结构化提问单次裁决屏障、状态持久化与隐私脱敏 | 权鉴校验、答案合法性约束、并发抢答互斥、持久幂等与历史还原 | SESS-031 |
| openspec/specs/session-execution/spec.md | 控制面结构化提问单次裁决屏障、状态持久化与隐私脱敏 | 全生命周期自动 `Cancelled` 失败关闭、`AttentionTracker` 联动与零文本泄漏 | SESS-032 |
| openspec/specs/session-execution/spec.md | 会话创建期初始模型与权限模式零进程校验、冷态回显及首轮唤醒同步 | 创建期权限矩阵、零子进程能力与枚举校验、冷态即时回显及持久幂等 | SESS-033 |
| openspec/specs/session-execution/spec.md | 会话创建期初始模型与权限模式零进程校验、冷态回显及首轮唤醒同步 | 首轮唤醒自动配置同步、未探测标准 ACP 复核拦截与失败原子回收 | SESS-034 |
| openspec/specs/session-execution/spec.md | URL 模式网页授权仅限本机拥有者操作、完整 URL 仅驻留宿主内存与只读诊断卡片投射 | URL 模式授权仅限 LocalOwner 打开系统浏览器与完成确认，完整 URL 零落库零日志零外发 | SESS-039、PLAT-028 |
| openspec/specs/session-execution/spec.md | URL 模式网页授权仅限本机拥有者操作、完整 URL 仅驻留宿主内存与只读诊断卡片投射 | 未知反向请求与拦截危险 URL 投射为只读 DiagnosticNotice 卡片且不污染 AttentionTracker | SESS-039 |
| openspec/specs/session-execution/spec.md | 可扩展会话与轮次选项的控制面安全/能力强校验、零覆写边界及部分成功状态同步 | 扩展选项语法/保留键/作用域/未声明能力校验、默认值零覆写及 ACP 部分成功同步闭环 | SESS-040、SESS-041 |
| openspec/specs/session-execution/spec.md | 不同根会话独立恢复与同根唯一发布 | 独立根在慢恢复期间继续服务 | SESS-042 |
| openspec/specs/session-execution/spec.md | 不同根会话独立恢复与同根唯一发布 | 同根合并、等待者取消与失败重试 | SESS-043、SESS-044 |
| openspec/specs/session-execution/spec.md | 不同根会话独立恢复与同根唯一发布 | 创建和派生中的会话不可提前使用 | SESS-045 |
| openspec/specs/session-execution/spec.md | 不同根会话独立恢复与同根唯一发布 | 硬删除与工作区清理使在途恢复失效 | SESS-046 |
| openspec/specs/session-execution/spec.md | 不同根会话独立恢复与同根唯一发布 | 卸载重建与停机隔离旧实例 | SESS-047、SESS-048、SESS-050 |
| openspec/specs/session-execution/spec.md | 不同根会话独立恢复与同根唯一发布 | 正常恢复保持定序和审批归属 | SESS-049、SESS-050 |
| openspec/specs/session-execution/spec.md | Watch 首帧交接与会话摘要查询复用 | 首帧期间唯一一次更新与慢订阅收敛 | SESS-051、SESS-052、SESS-056 |
| openspec/specs/session-execution/spec.md | Watch 首帧交接与会话摘要查询复用 | 多观察者共享查询并保持实时状态和授权隔离 | SESS-053、SESS-054、SESS-055、SESS-056 |
| openspec/specs/session-execution/spec.md | 权限模式按发现阶段与创建范围校验 | 仅握手允许先登记合法请求 | SESS-057、SESS-058、SESS-062 |
| openspec/specs/session-execution/spec.md | 权限模式按发现阶段与创建范围校验 | 首次建连复核并原子应用 | SESS-058、SESS-059、SESS-060、SESS-062 |
| openspec/specs/session-execution/spec.md | 权限模式按发现阶段与创建范围校验 | 按工作区和配置世代隔离确认结果 | SESS-059、SESS-060、SESS-061 |
| openspec/specs/session-execution/spec.md | 受管工作树清理须具备可复核的归属证据 | 首次清理归属不足 | PLAT-023、WGIT-007、WGIT-009、IMB-027 |
| openspec/specs/session-execution/spec.md | 受管工作树清理须具备可复核的归属证据 | 已验证移除途中发生解绑或路径替换 | WGIT-008、WGIT-009 |
| openspec/specs/session-execution/spec.md | 持久和瞬态命令共享请求键 | 跨窗口同键异参 | IMB-015 |
| openspec/specs/session-execution/spec.md | 同主体断开与重连时临时附件的归属和清理 | 最后断开与新暂存的三种时序 | IVW-018、IVL-001、IVL-002 |
| openspec/specs/session-execution/spec.md | 同主体断开与重连时临时附件的归属和清理 | 连续重连与迟到操作隔离 | IVW-018、IVL-002、IVL-003、IVL-004、IVL-005 |
| openspec/specs/session-execution/spec.md | 同主体断开与重连时临时附件的归属和清理 | 旁路先上传与已授权连接接手 | IVL-001、IVL-003、IVL-004、IVL-005 |

## Cases

### SESS-001 控制面四层单向分层与全工作区依赖门禁

- 用例级别：L1/L3
- 操作步骤：在仓库根目录依次执行 `cargo test -p auriga-node control_plane_internal_directories_enforce_one_way_layering --locked` 与 `cargo test -p auriga-node --test workspace_dependency_rules --test node_layer_rules --locked`，检查 `crates/node/src/` 下 `ingress`、`app`、`domain`、`ports` 四层源码的静态导入扫描结果以及工作区成员传递依赖图（含 `auriga-node`、`auriga-platform`、`auriga-protocol`）及 `transport::remote` 分层检查（两入口）。
- 预期结果：两项静态依赖门禁全部通过（退出码 `0`）；确认 `auriga-node` 内部严格保持 `ingress → app → domain → ports` 单向依赖（`app` 不得引用 `ingress`，`domain` 不得引用 `app`/`ingress`，`ports` 零内部向上依赖）；`node_layer_rules` 验证控制面仅经端口访问存储与驱动，`auriga-platform` 与 `auriga-protocol` 保持零 `tokio` / `tracing` 传递依赖，且 `node_layer_rules` 验证远程传输的工作区导入限于 `auriga-protocol`。

### SESS-002 基于能力令牌的越权指令拦截与订阅拒绝断言

- 用例级别：L3/L5
- 操作步骤：在 `crates/node` 测试中构造注入 `FakeHarnessPort`、`InMemoryControlStore` 与内存 `SnapshotRecoverySource` / `SnapshotWriteSink` 的 `ControlPlaneApp`，通过共享 `ingress::serve_connection` 入口建立三类已授权测试连接：① `LocalAdmin` 连接（`ClientKind::LocalAdminCli`，经 `TrustGate::admit_local` 授予 `AccessScope::LocalAdmin`）；② `LocalOwner` 连接（`ClientKind::LocalWorkbench`，经 `TrustGate::admit_local` 授予 `AccessScope::LocalOwner`）；③ `RemoteNotifier` 模拟授权连接（仅持 `NotifierWatchToken`）。依次向 `LocalAdmin` 与 `RemoteNotifier` 发送 `SessionCreate`、`SessionPrompt`、`SessionCancel`、`Subscribe(WatchTopic::HostStatus)`（测 `RemoteNotifier` 越权）、`Subscribe(WatchTopic::PairedDevices)`（测 `RemoteNotifier` 越权）、`Subscribe(WatchTopic::SessionsSummary)` 与 `Subscribe(CursorStream)`（同时验证 `LocalAdmin` 的合法 `HostStatus`/`HostDoctor` 命令不受影响）；随后通过 `LocalOwner` 连接执行合法会话创建/订阅/提示与取消，并以同一 `request_id` 先后发送参数不同的 `SessionCreate` 验证幂等冲突，结束后关闭所有连接与任务。
- 预期结果：① `LocalAdmin` 的 `HostStatus` / `HostDoctor` 正常成功，但其发起的 `SessionCreate`、`SessionPrompt`、`SessionCancel` 一律返回 `CommandOutcome::Err { category: ContractErrorCategory::Unauthorized, .. }`，其发起的 `Subscribe(WatchTopic::SessionsSummary)` 与 `Subscribe(CursorStream)` 一律返回 `ServerFrame::SubscriptionRejected { subscription_id, category: ContractErrorCategory::Unauthorized, .. }`（不创建会话、不调用 `FakeHarnessPort`、不破坏该连接既有合法订阅）；② `RemoteNotifier` 发起的任意会话读写命令返回 `CommandOutcome::Err { category: Unauthorized, .. }`，且发起 `Subscribe(WatchTopic::HostStatus)`、`WatchTopic::PairedDevices`、`WatchTopic::SessionsSummary` 与 `CursorStream` 均返回 `ServerFrame::SubscriptionRejected { subscription_id, category: Unauthorized, .. }`；③ `LocalOwner` 所有会话指令与订阅正常通过；④ 同 `request_id` 异参数重复请求确定性返回 `CommandOutcome::Err { category: ContractErrorCategory::InvalidRequest, .. }`。

### SESS-003 首帧 5 秒握手超时、非 `Hello` 首帧与不兼容版本拒连

- 用例级别：L4/L5
- 操作步骤：通过 `ingress::serve_connection` 启动四组独立连接边界测试（保持至少 1 条健康对照连接同步运行）：① **静默超时**：客户端建连后不发送任何帧持续静默超过 `5 s`（`HANDSHAKE_TIMEOUT`）；② **首帧非 `Hello`**：客户端首帧直接发送 `ClientFrame::Command`（如 `HostStatus`）；③ **协议主版本不兼容**：客户端首帧发送 `HelloFrame { protocol_version: PROTOCOL_VERSION + 1, .. }`；④ **未知客户端形态**：客户端首帧发送 `HelloFrame { client_kind: ClientKind::Unknown, .. }`。记录各连接下行收到的帧及服务端连接任务退出耗时，结束后关闭健康对照连接。
- 预期结果：① 静默连接在 `5 s` 超时窗口到达后（约 `5.0 s ~ 5.5 s` 内）被服务端主动断开（未返回 `Welcome`）；② 首帧非 `Hello` 连接在毫秒级立即被拒绝并关闭（未返回 `Welcome`）；③ 协议版本不兼容连接精确收到 `ServerFrame::Goodbye { reason: DisconnectReason::ProtocolIncompatible }` 后关闭；④ `ClientKind::Unknown` 连接精确收到 `ServerFrame::Goodbye { reason: DisconnectReason::Unauthorized }` 后关闭；上述 4 类异常连接全程零影响健康对照连接。

### SESS-004 单帧 `256 KiB` 上限、最大并发订阅数与在途命令数限流

- 用例级别：L3/L5
- 操作步骤：使用 `auriga-protocol::codec` 与 `ingress::serve_connection` 在单条已握手的 `LocalOwner` 连接上执行三项限流断言：① **单帧上限**：尝试经由编解码入口投递长度为 `MAX_CONTROL_FRAME_BYTES + 1`（`262145` 字节）的帧；② **并发订阅上限**：在单连接连续发起 `MAX_CONCURRENT_SUBSCRIPTIONS_PER_CONN`（`16`）个合法 `Subscribe` 均成功建立后，再发起第 `17` 个 `Subscribe`，核验其拒绝帧及前 `16` 个既有订阅正常推送，随后退订 1 个订阅再重发第 `17` 个订阅；③ **在途命令上限**：配置 `FakeHarnessPort` 挂起命令响应直至手动放行，连续发送 `MAX_IN_FLIGHT_COMMANDS_PER_CONN`（`16`）条 `SessionPrompt` 使 16 条命令同时处于在途态后，立即发送第 `17` 条 `Command`，核对拒绝结果后再放行前 16 条在途命令并补发新命令，最后清理连接与任务。
- 预期结果：① 超出 `262144` 字节的帧在读取长度头阶段即返回 `FrameCodecError::FrameTooLarge` 并中断通道，未分配载荷缓冲；② 第 `17` 个并发订阅立即精确收到 `ServerFrame::SubscriptionRejected { subscription_id, category: ContractErrorCategory::InvalidRequest, .. }`，且前 `16` 个既有订阅连接不断开并继续正常接收更新；退订释放槽位后新订阅恢复成功；③ 在途命令满 `16` 条时第 `17` 条命令立即精确收到 `CommandOutcome::Err { category: ContractErrorCategory::InvalidRequest, .. }`（不无界入队阻塞），待在途命令完成释放槽位后新命令正常受理执行。

### SESS-005 单根会话 `SessionActor` 串行定序、阻塞写不卡死与非下溢回放环续传

- 用例级别：L4/L5
- 操作步骤：装配带可控阻塞 `FakeHarnessPort`、带阻塞门闩（模拟持久化写阻塞态）的受控测试 `SnapshotWriteSink`（并在宿主集成对照中使用 `TranscriptStore::set_block_writer_for_test` 真实阻塞后台写线程）及 `InMemoryControlStore` 的 `ControlPlaneApp`，通过 `LocalOwner` 连接执行：① 创建会话并订阅 `CursorStream`（`resume_cursor: None`），开启 `SnapshotWriteSink` 阻塞门闩（使落盘侧处于阻塞态）后并发提交 2 个 `SessionPrompt`，由 `FakeHarnessPort` 连续发出 20 条混合 `Append`/`Replace` 增量事件，测量 `SessionActor` 派发与客户端收到全部 `StreamDelta` 耗时，随后释放阻塞门闩；② 记录收到第 `10` 条 `StreamDelta` 时的 `(generation, event_seq)` 后客户端主动断开，等待剩余第 `11..=20` 条事件发出后，携带 `StreamResumeCursor { generation, last_event_seq: seq_10 }` 重新发起 `Subscribe(CursorStream)`；③ 向同会话注入超过内存回放环容量上限（`> 512` 帧）的突发事件流后，以过旧的 `seq_10` 游标重续订阅（同时验证干净重启空环状态下持旧序号 `seq < current_seq` 同代际重续或跨代际重续不发生 `u64` 下溢）；④ 以错误的旧代际 `TimelineGeneration` 重续订阅。测试结束后关闭会话与任务。
- 预期结果：① 即使在真实写入阻塞门闩锁住期间，`SessionActor` 仍顺序完成控制指令与 `spawn_blocking` `bind_native_session_id`，并在亚秒级内无阻塞向订阅端发出全部 `StreamDelta`，所有事件 `stamp.event_seq` 严格单调递增、无乱序无重复；② 带第 `10` 条水位重续时，客户端从内存回放环精确补齐第 `11..=20` 条全部缺口事件（零丢失、零重复、不发 `StreamReset`）；③ 游标落后超出回放环下界（`resume_cursor.last_event_seq < resumable_floor`，无任何下溢 panic）时立即下发 `ServerFrame::StreamLagged { subscription_id, notice: StreamLaggedNotice { generation, watermark_event_seq } }` 并紧跟 `ServerFrame::SubscriptionClosed { subscription_id, reason: SubscriptionCloseReason::Lagged }`；④ 代际不匹配时先行下发 `ServerFrame::StreamReset { generation }` 再推送当前代际缓冲事件。

### SESS-006 在途运行取消、慢连接背压隔离与停机 `Goodbye` 通知

- 用例级别：L4/L5
- 操作步骤：在 `ControlPlaneApp` 上创建会话并同时挂接两条 `LocalOwner` 订阅连接：健康订阅端 A 持续读取全部帧；慢连接订阅端 B 建立后停止从接收通道读取帧直至触及积压硬上限。通过 `FakeHarnessPort` 持续产生带不同 `anchor_seq` 的高吞吐增量事件直至慢连接 B 触顶降级；随后通过健康连接 A 发送 `CommandPayload::SessionCancel` 中断仍在进行的模拟运行，检查健康端 A 收到的终态帧与 `SnapshotWriteSink` 的最终 `flush_session_clean` 调用；最后向 `ControlPlaneApp` 触发宿主停机广播并检查全部剩余活跃连接收到的帧，结束后清理任务。
- 预期结果：慢连接 B 触及积压硬上限时精确收到 `ServerFrame::StreamLagged` 并紧跟 `ServerFrame::SubscriptionClosed { subscription_id, reason: SubscriptionCloseReason::Lagged }`，而健康订阅端 A 全程零丢帧（同类锚点按 `Append`/`Replace` 合法合并且 `event_seq` 严格递增）、接收延迟不受慢连接 B 拖累；`SessionCancel` 成功受理并调用底层 `HarnessSessionHandle::cancel()`，当前回合在超时前中断并将 `is_complete: true` 终态事件交付至健康订阅端 A 且顺序触发 `SnapshotWriteSink::flush_session_clean`；宿主停机广播触发后，所有活跃连接通过 `ConnectionRegistry` 收到 `ServerFrame::Goodbye { reason: DisconnectReason::HostShutdown }` 并有序关闭。

### SESS-007 两级有界幂等、权威 clientId 隔离与在途并发防重合并

- 用例级别：L3/L5
- 操作步骤：在 `crates/node` 测试中构造挂载 `FakeHarnessPort`（支持手动挂起/放行 `create_session` / `prompt`）与可注入故障的 `ControlStore` 的 `ControlPlaneApp`，经 `ingress::serve_connection` 与 `TrustGate` 建立 `LocalOwner` 与已配对 `RemoteClient` 连接：① 配置 `FakeHarnessPort` 挂起 `SessionCreate`，在同一 `LocalOwner` 连接上并发发送两条携带完全相同 `(request_id, params)` 的 `SessionCreate` 请求（同时覆盖高并发 `join!` 竞争同步占位路径），随后放行 Harness 并比对两条返回结果；② 使用同一 `request_id` 但不同工作区/标题参数再发送一次 `SessionCreate`；③ 由另一次配对的 `RemoteClient`（不同权威 `client_id`）使用相同 `request_id` 发送 `SessionCreate`；④ 发送超过内存有界 LRU 容量（128 条）的 `Ephemeral` 指令（`HostStatus`、`BlobLeaseRelease`），校验最旧键被淘汰且 `ControlStore` 持久幂等表未写入任何 `Ephemeral` 记录；⑤ 注入 `ControlStore` 瞬态 `InternalUnavailable` 错误测试失败后，关闭故障开关再用同一 `request_id` 与参数重试，完成后关闭任务。
- 预期结果：① 并发同键同参 `SessionCreate` 仅向 `FakeHarnessPort` 派发 `1` 次实际执行，两条在途请求合并等待并收到字节语义完全一致的 `CommandOutcome::Ok`；② 同 `clientId` 同 `requestId` 异参请求立即返回 `CommandOutcome::Err { category: ContractErrorCategory::InvalidRequest, .. }`；③ 不同权威 `clientId` 连接复用相同 `requestId` 各自独立执行互不串扰；④ `Ephemeral` 指令仅走容量 128 的内存 LRU 去重而不落持久表；⑤ 瞬态 `InternalUnavailable` 失败不写持久幂等与内存 LRU 缓存，后续同键合法重试正常成功。

### SESS-008 设备撤销与重配对推进代际时连接注册表主动 Goodbye 断连

- 用例级别：L4/L5
- 操作步骤：装配绑定 `TrustGate` 与 `ConnectionRegistry` 的 `ControlPlaneApp`：① 配对设备 `dev-1` 并由 `TrustGate::admit_remote` 建立持有旧认证代际 `gen_1` 的在线 `RemoteClient` 连接（同时挂接一条长期 `Subscribe(WatchTopic::SessionsSummary)` 与一条 `LocalOwner` 对照连接），随后通过 `TrustGate::revoke_device("dev-1")` 撤销该设备；② 为另一已配对设备 `dev-2` 建立基于旧代际的在线连接并再次执行 `TrustGate::approve_pairing` 推进至新代际 `gen_2`；③ 在模拟高频广播导致 `broadcast` 接收通道触发 `RecvError::Lagged` 的极端条件下撤销第 3 个在线设备 `dev-3`，并在断连窗口内尝试通过旧句柄提交指令，最后关闭测试任务。
- 预期结果：① `revoke_device("dev-1")` 后，对应在线连接立即收到 `ServerFrame::Goodbye`（携带撤销原因）并终止活跃订阅与连接任务，而 `LocalOwner` 对照连接不受影响；② 重配对推进代际 `gen_2` 时，`dev-2` 旧代际连接同样立即收到 `Goodbye` 主动踢出；③ 即使发生 `broadcast` `Lagged`，`ConnectionRegistry` 兜底遍历扫描与 `dispatch_command` 的 `TrustGate::is_grant_current` 二道防线仍能彻底踢出并拦截 `dev-3` 旧连接。

### SESS-009 多连接免顶号共享输入队列与动态 Watch 修订增量推送

- 用例级别：L4/L5
- 操作步骤：在 `ControlPlaneApp` 中配置 `SessionResourcePolicy { max_queued_inputs_per_session: 2, .. }`，通过 `LocalOwner` 创建会话并建立另一条持有 `SessionWriteToken` 的已授权 `RemoteClient` 连接及一条订阅 `WatchTopic::SessionsSummary` 与 `WatchTopic::HostStatus` 的观察连接：① 配置 `FakeHarnessPort` 挂起首轮 `SessionPrompt` 执行；② 先由 `LocalOwner` 提交 Prompt A 使会话处于运行中，随后在无显式锁抢占下交替由 `RemoteClient` 与 `LocalOwner` 连续向同一会话提交 Prompt B、Prompt C（填满容量 2 的队列），再提交第 3 个排队请求 Prompt D 验证超限拦截；③ 逐轮放行 `FakeHarnessPort` 完成各轮执行，全程记录执行顺序、各次 `WatchUpdate` 的 `revision` 与 `SessionsSummary` 中的运行态、`queuedInputs` 和 `pendingApprovals` 字段值，结束后关闭连接。
- 预期结果：两个连接无需顶号抢锁即可向同一会话入队；Prompt B、C 进入唯一 `SessionActor` 有界共享输入队列并在 Prompt A 完成后严格按 FIFO 顺序依次唤醒执行，超出队列容量 `2` 的 Prompt D 被明确拒绝返回 `InvalidRequest`；观察连接持续收到 `revision` 严格单调递增的 `WatchUpdate`，准确反映运行中、`queuedInputs` 增减与最终归零状态。

### SESS-010 控制面 BlobLeasePort 租约接入、非法附件拦截与断连自动清理

- 用例级别：L3/L5
- 操作步骤：在 `crates/node` 测试中构建带探针记录的 `FakeBlobLeasePort` 与 `ControlPlaneApp`（同时运行 `node_layer_rules` 检查控制面不直连展示库）：① 为 `LocalOwner` 暂存合法临时 `blob-valid-1`，由另一客户端 `RemoteClient` 暂存归属于 `RemoteClient` 的 `blob-other-1`，另预设已过期 `blob-expired-1`；② 由 `LocalOwner` 分别提交携带 `blob-other-1`（越权）、`blob-expired-1`（过期）、`"../bad"`（格式非法）与未注册 `blob-missing-1` 的 `SessionPrompt`，记录是否调用 `FakeHarnessPort::prompt`；③ `LocalOwner` 提交携带 `blob-valid-1` 的合法 `SessionPrompt` 验证转正并执行；④ 对同一个 `client_id`（`RemoteClient`）建立两条并发连接，暂存 `blob-orphan-1` 后先断开第 1 条连接确认未误清，再断开第 2 条连接使该 `client_id` 活跃连接数归零（同时测试 `BlobLeaseRelease` 幂等释放与同连接内释放），结束后清理任务。
- 预期结果：① 所有携带非法、不存在、过期或越权 `blobId` 的 `SessionPrompt` 均在送入 `SessionActor` 与 `FakeHarnessPort` 前被立即拒绝返回 `CommandOutcome::Err { category: ContractErrorCategory::InvalidRequest, .. }`；② 合法 `blob-valid-1` 经 `BlobLeasePort::claim_for_session` 转正后正常派发提示词执行；③ 当 `RemoteClient` 首条连接断开而尚有同 `client_id` 连接在线时不误删 `blob-orphan-1`，待该 `client_id` 活跃连接数归零时自动触发 `BlobLeasePort::release_owner_leases` 清理未转正 `blob-orphan-1` 而不影响已转正 `blob-valid-1`。

### SESS-011 唯一根 `SessionActor` 主子定序、可靠身份委派约束与多子交错合并保真

- 用例级别：L4/L5
- 操作步骤：在 `crates/node`（`cargo test -p auriga-node --locked`）与 `crates/node` 单元测试中装配挂载 `FakeHarnessPort` 的 `ControlPlaneApp` 及独立 `IndexedStreamCoalescer` / `ingress::session` 测试：① 通过 `LocalOwner` 创建根会话并订阅 `CursorStream`，由 `FakeHarnessPort` 在同一根会话上连续派发：同一 `subagent_session_id = "sub-1"` 的两次不同委派（`del-1`、`del-2`）、嵌套二级子委派（`parent_session_id = "sub-1"`, `subagent_session_id = "sub-2"`）、并行的 `"sub-1"` 与 `"sub-2"` 流式输出，以及一条仅含 `tool_call` 但无可靠非空子会话 ID 的工具调用结果（并对照验证空/纯空白 `subagent_session_id` 不得伪造子会话）；② 在 `IndexedStreamCoalescer` 与 `ingress::session` 积压合并测试中，在未发出窗口内连续推入交错帧序列 `[Sub1#10(Append, sub="sub-1", del=del-1), Sub2#11(Replace, sub="sub-2"), Sub1#10(Append, sub="sub-1", del=None), Sub2#11(Append, sub="sub-2")]`，再弹出合并后下发给订阅端的 `ServerFrame::StreamDelta`。
- 预期结果：① 整棵主子会话树全部经唯一根 `SessionActor` 与共享 `SessionEventSequencer` 串行定序，全部输出 `event_seq` 严格单调递增；② 两次委派 `del-1` 与 `del-2` 均在父作用域分别生成独立 `delegation:{id}` 与不同 `anchor_seq`，嵌套 `sub-2` 委派归属 `subagent_session_id: Some("sub-1")`，子正文与工具增量携带各自 `sub:{sub_id}:t{turn}:{item_key}` 与 `subagent_session_id: Some(sub_id)`；③ 无可靠子会话 ID 的工具调用仅产生 `TimelineItemKind::ToolCall`（`subagent_session_id: None`），严禁伪造子会话或委派事件；④ 积压合并后弹出下发的 `ServerFrame::StreamDelta` 必须严格合并为 **`2` 帧**（锚点 `#10` 与 `#11` 各 1 帧，杜绝提前排空成 4 帧未合并而误绿）且对应 **`frame.coalesced == true`**，保持 `event_seq` 严格递增、`#11` 粘滞 `Replace` 语义以及各自 `subagentSessionId` 与首帧 `delegation` 元数据无丢失。

### SESS-012 慢连接 mid-turn `StreamLagged` 降级、不清除脏标快照补齐与新水位重续恢复闭环

- 用例级别：L4/L5
- 操作步骤：在 `crates/node` 集成测试中装配真实 `TranscriptStore`（v2，保留 50ms 批落盘时间窗）、`HostSnapshotRecoveryAdapter`、`SqliteControlStore`（v3）与 `ControlPlaneApp`（设定有界小积压字节上限以确定性触发慢流），建立两条 `LocalOwner` 连接订阅同一会话的 `CursorStream`：健康连接 A 持续消费全部下行帧，慢连接 B 建立并收到初始几帧后暂停读取，在**回合尚未结束（mid-turn，未触发 `flush_session_clean` 且 `active_dirty_sessions` 仍保持脏标）**的阶段持续驱动根会话及多个并行子会话产生多轮交错流式增量，直至慢连接 B 积压超限触发 `StreamLagged`（期间并另测一条短断连重续连接 C 命中内存回放环无缝补帧、一次模拟脏崩溃换代触发 `StreamReset` 以及一次 `SessionCancel` 取消终态交付）。当慢连接 B 在 mid-turn 收到 `StreamLagged` 后，先只读检查 `transcript.db` `active_dirty_sessions` 确认当前会话仍为脏标，随后立即调用 `CommandPayload::SessionHistoryPage`（分别查询主会话与相关子会话隔离页，触发内置不清除脏标的队列排空屏障 `flush_pending_keep_dirty` 并返回 `persistedWatermarkSeq`），再核对 `active_dirty_sessions` 仍保持脏标，随后以已确认的 `persistedWatermarkSeq`（对齐 `notice.watermark_event_seq`）作为 `StreamResumeCursor { generation: notice.generation, last_event_seq: persisted_watermark_seq }` 重新发起 `Subscribe(CursorStream)` 并放行该回合剩余增量直至回合自然结束，最后将慢连接 B 通过快照分页补齐的条目与重续后收到的实时事件按 `event_seq` 拼接并清理临时目录。
- 预期结果：① 慢连接 B 在 mid-turn 触及积压硬上限时精确收到 `ServerFrame::StreamLagged { subscription_id, notice }` 与 `ServerFrame::SubscriptionClosed { reason: Lagged }`，全程零阻塞健康连接 A 与 `SessionActor`；② 短断连连接 C 命中内存回放环无缝补发缺口不发 `StreamReset`，换代场景先下发 `StreamReset` 再推送新代际事件，`SessionCancel` 将终态完整投递至订阅端与快照库；③ `SessionHistoryPage` 通过 `flush_pending_keep_dirty` 将 50ms 落盘窗口内在途增量原子刷盘并返回准确 `persistedWatermarkSeq`，且整个补齐过程中 `active_dirty_sessions` 未被提前抹除（直到回合正常结束或停机才清脏）；④ 慢连接 B 携 `persistedWatermarkSeq` 重续订阅后无缝恢复实时接收，最终重拼序列 `[1..=final_seq]` 严格连续、零丢帧、零重复。

### SESS-013 跨重启零进程拉起命中快照首屏、`LocalAdmin`/`RemoteNotifier` 越权拦截与 Release 200ms 基准

- 用例级别：L3/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录执行权限边界与跨重启只读基线两项验证：① **控制面权限、降级态与零进程隔离边界**：在 `crates/node` 验证 控制面四层不直连展示库；通过 `ingress::serve_connection` 以 `LocalAdmin`、`RemoteNotifier`、`LocalOwner` 连接发起 `SessionHistoryPage`（覆盖传入 `TurnPageDirectionWire::Unknown`、`subagent_session_id: Some("")`/`Some("  ")` 与未登记 `session_id`）及 `SessionSubagentsList`（覆盖 `parent_session_id: Some("")`/`Some("  ")`），确认两类指令映射为 `CommandDurability::Ephemeral` 且 `FakeHarnessPort` 的 `start_calls == 0 && resume_calls == 0`；同时验证 `HostSnapshotRecoveryAdapter::unavailable()` 降级态下调用 `SnapshotReadSource`（`SessionHistoryPage` / `SessionSubagentsList`）返回 `ContractErrorCategory::InternalUnavailable`；② **跨重启零进程首屏与 Release 200ms 基线**：作为独立 `#[ignore = "SESS-013: M2-2 Release 200ms first-screen baseline"]` 用例，先在正常 `HeadlessHost` 会话中通过 `mock_acp_harness` 生成多轮主对话、多次子 Agent 委派（含嵌套二级子委派）与多轮子对话后执行五步停机；清零 `mock_acp_harness` 进程启动计数文件并重启全新 `HeadlessHost`（在 `HeadlessHost::start` 进程初始化完成且握手就绪后，排除宿主启动期耗时），在 `cargo build --release -p auriga-node --locked` 后执行 `cargo test --release -p auriga-node -- --ignored sess_013_ --test-threads=1 --nocapture`（将原始耗时采样存入 `testing/runs/m2-subagent-tree-pi-compat/`），由 `LocalOwner`（`ClientReadToken`）测量冷重启后**首次**（未预热缓存的）`SessionHistoryPage` + `SessionSubagentsList` 协议往返延迟，并查询 `HostStatus` 与启动计数文件，结束后停机清理临时目录。
- 预期结果：① `LocalAdmin` 与 `RemoteNotifier` 发起的 `SessionHistoryPage` / `SessionSubagentsList` 一律返回 `CommandOutcome::Err { category: ContractErrorCategory::Unauthorized, .. }`；未登记 `session_id`、空白子/父 ID 或 `TurnPageDirectionWire::Unknown` 返回 `InvalidRequest`；两类只读指令均走 `CommandDurability::Ephemeral`（零写 `control.db` `command_idempotency`），控制面 `FakeHarnessPort` 保持 `start_calls == 0 && resume_calls == 0`；`HostSnapshotRecoveryAdapter::unavailable()` 降级态返回 `InternalUnavailable`；② 跨重启命中本地有效快照时，`LocalOwner` 精确取回隔离分页的父/子历史条目与嵌套委派侧表（含正确 `has_history`），Release 模式下冷重启首次 `SessionHistoryPage` + `SessionSubagentsList` 协议往返延迟（不含 `HeadlessHost::start` 耗时）`<= 200 ms`，且同步确认 `HostStatus.active_sessions == 0`、`mock_acp_harness` 启动计数 `== 0`。

### SESS-014 分级阈值、禁用定时卸载和整树保护

- 用例级别：L3/L4/L5
- 操作步骤：对照运维基线检查默认策略。两种进程分别设定时阈值为 0，首轮后观察超过 300 毫秒。再缩至 120、180 毫秒，隔离构造运行、待审批、待答提问、排队输入各自阻止回收，包含子会话及不支持恢复的工具。保持超过 300 毫秒后逐一解除，等待满阈值。另在禁用定时时制造共享容量超限。
- 预期结果：默认独立 1800 秒、共享 7200 秒、容量 8。0 仅关闭对应定时卸载。根执行体串行复核时任一保护条件仍在就不回收，全部解除后按策略卸载，隔离组活跃数归零。无恢复能力不额外保活，回收不启动能力探测。

### SESS-015 缩时卸载、并发输入与干净水位续轮

- 用例级别：L4/L5/L6
- 操作步骤：宿主独立进程阈值缩至 150 毫秒，订阅并完成第 0 轮，记录原生 ID、进程号、代际 G 和末序号 N。等卸载后分两组先输入再按 G/N 订阅、先订阅再输入，分别让本次握手仅声明 resume、仅声明 load。另用屏障交错空闲检查、邮箱关闭、发言、取消、审批裁决及回合完成，对照驱动已收到发言后返回失败的情形。
- 预期结果：旧订阅结束，进程树退出，脏标清除，活跃数归零。仅订阅无进程增量。输入才按原 ID 恢复一次，干净无缺口时保持 G，从第 1 轮续写，无虚假重置或落后通知。新活动刷新空闲判据，旧实例不得关闭新实例。只有投递遇到执行体已关闭时才允许重新获取一次，已派发输入不重发。

### SESS-016 外部原生会话零落库浏览、零读池隔离预览、`Singleflight` 即用即关与 `external_session_prompt` 接管

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录装配真实 `HeadlessHost`（`SqliteControlStore` + `TranscriptStore` + `HostHarnessAdapter` + 支持计数/PID 记录且预置多会话、委派子会话及超 `260` 条历史 `session/update` 通知的 `mock_acp_harness` 与 `mock_codex_app_server`），确认源码已物理删除 `ShortTtlReadPool` / `external_read_warmer_ttl` / `read_pool.rs`，并建立 `LocalOwner`、`LocalAdmin` 与 `RemoteNotifier` 连接执行五组验证：① **越权拦截与零落库分页**：先以 `LocalAdmin` 与 `RemoteNotifier` 调用 `external_sessions_list` / `external_session_preview`；再以 `LocalOwner` 分页查询（含等效工作区路径与已登记回填 `registeredSessionId`），核查 `control.db` 与 `transcript.db` 行数零新增；② **标准 ACP 同键 `Singleflight` 去重与即用即关（零 45s 读池）**：对标准 ACP 同 `(canonical_workspace_path, harness_id)` 并发发起多次 `external_sessions_list` 与顺序发起列表/翻页/预览，核对子进程拉起计数以及每次调用返回后 OS 进程表 PID 立即退出归零（零后台读池常驻）；Codex 原生侧则复用节点级唯一共享守护执行轻量一元 `thread/list` / `thread/read`；③ **跨会话 `PreviewScopeTracker` 严格隔离与超 256 条通知不阻塞**：在标准 ACP `session/load` 期间混入前次会话事件、未声明外部 `session_id` 事件、空/空白 `session_id` 及伪造自环委派，以及合法已委派子会话消息；④ **不支持能力与错误传播**：切换至返回 `-32601` 或超时的模拟桩调用只读接口，核查返回错误及标准 ACP 进程即刻关闭退出；⑤ **写接管登记恢复与五步停机归零**：调用 `external_session_prompt`（覆盖首次自动登记与重复不同路径写法复用同一逻辑 `session_id` 并校验常规回合零覆写与仅同步观测态），最后执行 `HeadlessHost::shutdown()` 核查受管 PID 退出归零。
- 预期结果：① `LocalAdmin` 与 `RemoteNotifier` 返回 `Unauthorized`；`LocalOwner` 精确分页与回填 `registeredSessionId`，全程 `control.db` 与 `transcript.db` 保持零新增写入；② 宿主不维护任何 45 秒只读连接池——标准 ACP 同键并发经 `Singleflight` 仅拉起 `1` 次子进程且调用返回后子/孙进程立即退出归零，顺序调用各自拉起即用即关；Codex 原生只读复用唯一共享守护；③ `PreviewScopeTracker` 完整收齐超 260 条本会话与合法子会话历史并丢弃全部跨会话/空白/自环噪声；④ `-32601` 返回 `CapabilityUnsupported`、超时/错返回对应错误并彻底回收进程；⑤ `external_session_prompt` 精准自动登记或复用同一 `session_id`（`resume` 仅同步观测态不回环覆写），停机后进程归零。

### SESS-017 `external_session_prompt` 自动登记、复用同一逻辑 ID、`text: None` 仅恢复与空文本/越权拦截

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录装配真实 `HeadlessHost`（含 `SqliteControlStore` v4、`TranscriptStore` v2、`HostBlobLeaseAdapter` 与 `mock_acp_harness`）并接入 `LocalOwner`、`LocalAdmin` 与 `RemoteNotifier`：① 先以 `LocalAdmin`/`RemoteNotifier` 调用 `external_session_prompt` 验证权限边界；② 由 `LocalOwner` 传入 `text: Some("")`、`text: Some("   ")`（纯空白）以及 `text: None` 但非空 `attachment_blob_ids` 调用 `external_session_prompt`；③ 对未登记的外部原生会话 A（`(ws_a, "mock", "native-ext-1")`）发送 `external_session_prompt { text: None, attachment_blob_ids: [], .. }`（仅登记绑定与恢复确认）；④ 对未登记的外部原生会话 B（`(ws_b, "mock", "native-ext-2")`）先传越权/过期 `blob_id` 测失败不留孤儿记录，再发送携带已暂存合法 `attachment_blob_ids: [blob_ext_1]` 与非空 `text: Some("continue here")` 的 `external_session_prompt`；⑤ 随后以同一工作区 B 的不同原始路径格式（但经物理路径规范化后与 `ws_b` 一致）与 `"native-ext-2"` 再次调用 `external_session_prompt` 发送第二条非空提示词，并测试同 `(clientId, requestId)` 跨重启幂等重放，结束后停机清理进程树与临时目录。
- 预期结果：① `LocalAdmin`/`RemoteNotifier` 返回 `Unauthorized`；`text: Some("")`、`Some("   ")` 及 `text: None` 携带非空 `attachment_blob_ids` 均返回 `InvalidRequest`，零写入 `control.db` 且零拉起子进程；② `text: None` 自动在 `control.db` 登记工作区与会话并触发 `session/resume` 确认（`newly_registered == true`、`run_id == None`）；③ 首次对未登记会话 B 提交非法/越权 `Blob` 必须报错且回滚不留孤儿会话记录（`newly_registered` 不被污染）；携带合法 `blob_ext_1` 与非空 `text` 自动登记会话（`newly_registered == true`）、原子转正 `blob_ext_1` 并派发首轮运行（`run_id == Some(...)`）；④ 不同路径写法重复向 `(ws_b, "mock", "native-ext-2")` 发消息严格命中同一规范化工作区与会话，返回 `newly_registered == false` 并复用同一逻辑 `session_id`（触发部分唯一索引防重复建表），同键跨重启重放不重复派发执行。

### SESS-018 `session_list` / `session_archive` 零进程筛选与 `session_delete_hard` 在线通知、FIFO 排空清理闭环

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录装配真实 `HeadlessHost`（含 `SqliteControlStore` v4、`TranscriptStore` v2、`HostSnapshotWriteAdapter`、`HostBlobLeaseAdapter` 与 `mock_acp_harness`）：① 验证 `LocalAdmin`/`RemoteNotifier` 调用 `session_list`、`session_archive`、`session_delete_hard` 越权拦截；② 通过 `LocalOwner` 创建会话 A（产生足够体积多轮主/子时间线促使 `transcript.db` 页面增长、`session_subagents` 记录、已转正磁盘 `Blob` 与 `approval_audit` 最小审计，经 `wal_checkpoint(TRUNCATE)` 记录 `page_count_before`，并在硬删除前保留活跃进程、一条待决权限审批、排队输入以及紧随一批新写入流式帧触发竞态）与对照会话 B，先切换 `session_archive(A, true)` / `false` 验证 `session_list(includeArchived: false/true)` 筛选与零新进程拉起；③ 在同一 `LocalOwner` 连接上同时订阅会话 A 与会话 B 的 `CursorStream`，对会话 A 执行 `session_delete_hard`（分别测试 `mock_acp_harness` 支持 `session/delete` 与返回 `-32601` 两种模式），随后再次对已删除会话 A 发送非幂等 `session_delete_hard`（以及使用原 `requestId` 发送幂等重放），完成后核查两路订阅帧、`control.db`、`transcript.db`、`blobs/` 磁盘文件、`PRAGMA freelist_count` / `PRAGMA page_count` 与 OS 进程表，停机清理临时目录。
- 预期结果：① 越权端返回 `Unauthorized`；`session_archive` 零拉起进程，`session_list(false)` 隐藏已归档会话、`session_list(true)` 含 `archived == true` 返回全集；② 执行 `session_delete_hard(A)` 时，会话 A 的在线订阅立即收到 `ServerFrame::SubscriptionClosed { reason: SubscriptionCloseReason::SessionDeleted }` 而同一连接及对照会话 B 的订阅保持正常不断连；③ A 的在线 `SessionActor` 停用、待决审批自动 fail-close、受管 ACP 进程组 PID 退出归零；④ `HostSnapshotWriteAdapter` FIFO 队列先排空在途写帧后再原子删除 A 的 `transcript_events`、`transcript_sessions`、`session_subagents`、`active_dirty_sessions` 与磁盘 `blobs/` 并执行增量空间回收（零幽灵回写，`PRAGMA freelist_count == 0` 且 `PRAGMA page_count < page_count_before`，会话 B 全部数据完好）；⑤ `control.db` 删除 A 的 `sessions` 记录但完整保留 `approval_audit` 最小审计；⑥ 支持原生删除时返回 `nativeDeleteAttempted: true, nativeDeleteSucceeded: true`，原生返回 `-32601` 时返回 `nativeDeleteAttempted: true, nativeDeleteSucceeded: false` 而不阻断本地硬删除；重复非幂等硬删除返回 `InvalidRequest`（同键幂等重放返回原结果）。

### DAEM-012 Release 模式下多活跃主会话每会话额外宿主内存 ≤ 5 MB 与缩时空闲卸载基线实测

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：作为独立 `#[ignore = "DAEM-012: M2-3 Release per-session memory & idle reclaim baseline"]` Release 串行基准测试，按 `PV7` 执行 `cargo build --release -p auriga-node --locked`，随后在隔离临时 `--data-dir`、`--log-dir` 与工作区运行 `cargo test --release -p auriga-node --test m2_lifecycle_external_backup -- --ignored m2_3_baseline_ --test-threads=1 --nocapture`（将原始 RSS 采样与卸载耗时记录存入本地 `testing/runs/m2-lifecycle-external-backup/`）：① **阶段 A（每会话宿主内存增量基线）**：启动禁用自动卸载（`idle_reclaim_seconds = 0`）的隔离 `HeadlessHost`，先空载稳定 `2s` 通过 `auriga_platform::sample_process_metrics` 采集宿主基线 `rss_bytes`；随后顺序创建并运行至少 `5` 个独立活跃主会话（每会话订阅 `CursorStream` 并执行一轮真实 `mock_acp_harness` 对话保持 `SessionActor` 与受管进程活跃），稳定后连续采集宿主控制面进程 `rss_bytes` 中位数并计算单活跃会话平均内存增量，然后优雅停机释放实例；② **阶段 B（多会话缩时空闲卸载与无感唤醒）**：另行装配配置 `idle_reclaim_override = Some(Duration::from_millis(250))` 的隔离 `HeadlessHost`，创建并运行 `5` 个活跃主会话后静置等待全部会话完成空闲卸载，核查全部底层受管进程 PID 归零与 `HostStatus.active_sessions == 0`，随后逐一发送新提示词通过 `session/resume` 无感唤醒并经新 `Subscribe(resume_cursor)` 校验原代际与连续轮次 `turn_index = 1`，最后停机清理全部进程树与临时目录。
- 预期结果：① 阶段 A Release 模式下实测“每活跃主会话额外宿主内存增量均值”严格满足 `≤ 5 MB`（`<= 5 * 1024 * 1024` 字节）；② 阶段 B 缩时空闲卸载后全部受管进程退出归零，后续重发消息透明通过 `session/resume` 原代际续轮次无感恢复；③ 全部原始采样数据归档至 `testing/runs/m2-lifecycle-external-backup/` 且测试结束无进程或临时目录残留。

### SESS-020 排队提示词在取消、前序失败、派发失败与停机时的终态留痕及跨重启还原（无熔断假设）

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/node`（`cargo test -p auriga-node --locked`）与 `crates/node/tests/queued_prompt_lifecycle.rs`（真实 `HeadlessHost` + `SqliteControlStore` + `TranscriptStore` + `HostBlobLeaseAdapter` + `mock_acp_harness`）中执行六组验证：① **排队期零提前写时间线与 `session_cancel` 排空定序**：入队两段携带合法 `Blob` 的 `Q1`、`Q2`，核对等待期零插入时间线；发起 `session_cancel` 核对 `Q1`/`Q2` 终态留痕与后续新派发 `P3` 的 `turnIndex`；② **前序回合 `Failed`（含下行意外断开）排空**：注入前序失败核查 `Q1`/`Q2` 按 FIFO 落盘 `CancelledQueued`；③ **队首出队派发失败两分支排空**：构造（a）唤醒/驱动建连失败（`BeforeUserPrompt` 错误，不依赖已移除的熔断状态）与（b）`UserPrompt` 已发射后 `handle.prompt` 失败（`AfterUserPrompt` 错误），核对 `Q1`/`Q2` 与错误事件定序；④ **宿主确定性停机排空与跨重启真库还原**：活跃入队 `Q1`/`Q2` 后执行 `HeadlessHost::shutdown()`，重启后用 `SessionHistoryPage` 与只读查询 `transcript.db` 核验 `session_blob_refs` 与磁盘 `blobs/`；⑤ **`session_delete_hard` 队列静默清空与级联归零**：入队后直接硬删除，核对订阅关闭与库/盘归零；⑥ **依赖门禁核查**：运行 `workspace_dependency_rules --locked`。
- 预期结果：① 排队等待期零写时间线；取消后 `Q1`/`Q2` 严格按 FIFO 落盘为 `UserPrompt(promptStatus: CancelledQueued, isComplete: true)` 且占连续独立 `turnIndex`，`SessionsSummary.queuedInputs == 0`；② 前序 `Failed` 先落失败再将 `Q1`/`Q2` 落盘为 `CancelledQueued`；③ `BeforeUserPrompt` 失败将 `Q1` 与 `Q2` 全落为 `CancelledQueued` 再发失败事件；`AfterUserPrompt` 失败不将已发 `Q1` 标为取消，先落失败再将 `Q2` 落为 `CancelledQueued`；④ 停机后重启零进程还原全部 `CancelledQueued` 与 `session_blob_refs` 一一对应；⑤ 硬删除收到 `SessionDeleted` 且库/盘清理归零；⑥ 依赖门禁全绿。

### SESS-021 `Blob` 认领收口至 `SessionActor` 杜绝队满、唤醒失败与外部会话孤儿泄漏（无熔断假设）

- 用例级别：L3/L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/node` 与 `crates/node/tests/queued_prompt_lifecycle.rs` 中执行五组负向与边界验证：① **空提示词与驱动禁用/不可用拦截**：暂存有效临时 `Blob`（`blob_empty`、`blob_disabled`），分别在冷/热会话提交空/纯空白 `session_prompt` 以及向已禁用驱动（`enabled: false` 返回 `CapabilityUnsupported`）或建连报错的会话提交带 `blob_disabled` 的 `session_prompt`，只读检查 `transcript.db` `blobs` 与 `session_blob_refs`；② **共享队列已满拒收零认领**：占满队列后提交携带 `blob_full` 的 `session_prompt`，核对返回值、`is_ephemeral` 状态与 `blob_lease_release` 清理；③ **唤醒/`start_session`/`resume_session` 失败零认领**：构造冷会话 `start_session` 失败、空闲卸载恢复 `resume_session` 失败及外部会话 `external_session_prompt` 失败，核对 `Blob` 与 `control.db` 回滚；④ **正常入队出队不重复二次认领**：入队携带 `blob_ok` 并在前序回合结束后出队派发；⑤ **取消留痕与真库硬删除归零闭环**：验证断连不误删已转正 `blob_q1`、清理未转正 `blob_full`，最后 `session_delete_hard` 归零。
- 预期结果：① 空提示词（`InvalidRequest`）与驱动禁用/不可用拦截（`CapabilityUnsupported`）时 `claim_for_session` 调用次数为 `0`，临时 `Blob` 保持 `is_ephemeral = 1` 且 `session_blob_refs` 零新增；② 队满返 `InvalidRequest`，`blob_full` 零认领不泄漏；③ 唤醒或外部接管失败零认领且外部登记完整回滚；④ 入队认领 `1` 次、出队跳过二次认领并成功派发；⑤ 断连保留已转正附件、清未转正孤儿，硬删除后全部 `blobs` / `session_blob_refs` / 磁盘文件彻底归零。

### SESS-022 唯一根 `SessionActor` 超集写指令定序、`AccessScope` 权限矩阵、`activeTurnNotSteerable` 拒收不破流与控制面分层门禁

- 用例级别：L1/L3/L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/node`（`cargo test -p auriga-node --locked`）与 `crates/node/tests/codex_app_server_interop.rs`（`cargo test -p auriga-node --test codex_app_server_interop --locked`）中执行五组验证：① **控制面四层与工作区依赖门禁**：运行 `control_plane_internal_directories_enforce_one_way_layering` 与 `workspace_dependency_rules`，核查 控制面四层保持零 `auriga-transcript-store` / `auriga-harness-protocol` 依赖与四层单向依赖，且 `node_layer_rules` 验证远程传输的工作区导入限于 `auriga-protocol`；② **`AccessScope` 越权矩阵拦截**：通过共享 `ingress::serve_connection` 与 `TrustGate` 建立 `LocalOwner`、`RemoteClient`、`LocalAdmin`、`RemoteNotifier` 及 `AccessScope::Unknown` 连接，依次向后三者发起带 `effort` 的 `SessionPrompt` / `ExternalSessionPrompt`、`SessionSteer`、`SessionFork`、`SessionRevert` 与 `SessionReview`；③ **活跃 `SessionSteer` 并发直发定序、附件绑定 `grant.client_id()` 防盗认、`df-` 拦截与 `activeTurnNotSteerable` 拒收不破流**：配置可控阻塞 Mock `codex app-server`，由 `LocalOwner` 先对空闲会话发 `SessionSteer`（测无活跃回合拒收），再提交首轮 `SessionPrompt(effort: Some("high"))` 使回合保持运行且记录 `TurnStarted` 的原生 `turn_id = "turn-live-1"`；在活跃期间依次提交：（a）带越权、`RemoteClient` 尝试盗认 `LocalOwner` 暂存的临时 `blobId`、或 `df-*` 只读 Diff Blob ID 作为上行附件的 `SessionSteer` 与 `SessionPrompt`；（b）合法（含合法已暂存附件 `blob_steer_1`）的 `SessionSteer`，核对 `steer` 经并发连接直发而不被 `pump_loop` 阻塞、Mock 桩收到的 `turn/steer` 精准携带权威 `expectedTurnId == "turn-live-1"` 及流上追加的 `UserPrompt`（归属当前 `turn_index`）；（c）Mock 桩返回包含 `activeTurnNotSteerable` 错误的 `SessionSteer` 请求，随后放行当前活跃回合输出后续增量直至 `turn/completed`；④ **空闲 `SessionFork` 独立建链零污染源会话**：分别在忙碌/有排队状态下提交 `SessionFork` 验证拒绝，随后在空闲态由 `LocalOwner` / `RemoteClient` 提交 `SessionFork`，核对返回的 `forkedSessionId`、`control.db` 独立逻辑记录、`codex-thread:` 原生 ID 与初始代际，分别向源会话与派生会话继续发消息验证历史隔离；⑤ **空闲 `SessionReview` 全回合状态机纳管与取消**：分别在忙碌/排队态提交 `SessionReview` 验证拒绝，在空闲态提交 `SessionReview(BaseBranch { branch: "main" })` 验证发射合成 `UserPrompt`、标记脏标、纳入 `active_run_id` 与看门狗监控，并分别测试正常完成与在途 `SessionCancel` 中断后停机清理。
- 预期结果：① 分层与工作区 工作区单向依赖门禁全绿通过；② `LocalAdmin`、`RemoteNotifier` 与 `AccessScope::Unknown` 发起的任意超集写指令均在控制面 `ingress` 被拦截返回 `ContractErrorCategory::Unauthorized`，下行驱动调用计数严格为 `0`；`LocalOwner` 与 `RemoteClient` 正常放行；③ 无活跃回合时 `SessionSteer` 返回 `InvalidRequest`；携带越权、跨客户端盗认临时附件或 `df-*` 保留前缀的 `SessionSteer` / `SessionPrompt` 均被拒绝且不发往下行；合法 `SessionSteer` 绑定 `grant.client_id()` 原子转正附件、并发注入 `turn/steer` 不受 `pump_loop` 阻塞、发出同轮 `UserPrompt` 并携服务端权威 `expectedTurnId`；遇到 `activeTurnNotSteerable` 映射 `InvalidRequest` 仅向该命令报错，**绝不中断、重置或破坏当前 `active_run_id` 订阅流与看门狗，原活跃回合正常接收增量直至完成**；④ 忙碌态 `SessionFork` 被拒绝返回 `InvalidRequest`；空闲态 `SessionFork` 创建全新独立逻辑会话与独立初始代际，源会话原有时间线、代际与快照零污染；⑤ 忙碌态 `SessionReview` 被拒绝返回 `InvalidRequest`；空闲态 `SessionReview` 纳入常规回合状态机直至正常完成或取消并正确收口清理。

### SESS-023 `SessionRevert` 原生锚点映射、下行先成功再换代 `StreamReset`、冷恢复续接与工作区磁盘零修改

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir`、`--log-dir` 与真实 Git/临时工作区装配 `HeadlessHost`（`SqliteControlStore` + `TranscriptStore` v5 + `HostHarnessAdapter` + `CodexAppServerBackend` + Mock `codex app-server`）：① **多轮锚点积累与工作区本地文件布置**：由 `LocalOwner` 创建会话并订阅 `CursorStream`，连续完成 3 轮对话（`turnIndex = 0, 1, 2`，每轮由 Mock 桩返回唯一原生 `turn.id` 如 `"t-native-0"`, `"t-native-1"`, `"t-native-2"`），同时在工作区写入并修改真实磁盘文件（记录文件路径及字节级 SHA-256 校验和，如 `work.txt`、`new_file.txt`）；② **负向保护边界（忙碌、缺失锚点、下行 `-32601`/报错、本地快照失败均保持安全不伪造代际）**：分别构造：（a）第 3 轮仍在运行中或有排队输入/待决审批时发起 `session_revert`；（b）传入越界 `beforeTurnIndex = 99` 或缺失原生锚点的 `turn_index`；（c）令 Mock 桩对 `thread/revert` 返回 `-32601`（核对 Mock 未收到 `thread/rollback`）或一般执行失败；（d）令本地 `revert_session_turns` 返回失败且验证保留 `dirty`、拒绝伪造新代际；每次失败后查询 `SessionSummary.generation` 与 `SessionHistoryPage`；③ **热会话同连接回退、冷会话短连回退、换代清合帧器 `StreamReset` 与磁盘零修改**：在持常驻热句柄（`self.harness` 在线且记录 Mock PID）时发起 `session_revert { sessionId, beforeTurnIndex: 1 }`，核对回退指令在**同一热 PID 连接**发出；另构造已空闲卸载（冷会话，`self.harness == None`）与订阅端 `IndexedStreamCoalescer` 内预积压旧代际条目（且含前序异常曾置 `is_dirty = true`）场景，发起跨重启冷回退；检查响应字段、`StreamReset` 后零吐旧代际帧、`WatchUpdate` 中的 `SessionSummary.generation`、工作区磁盘文件 SHA-256 及 `SessionHistoryPage` 返回；④ **冷重启恢复与从新 `turnIndex = 1` 续聊**：执行 `HeadlessHost::shutdown()` 并重新拉起全新 `HeadlessHost`，确认未误判脏关闭并由 `LocalOwner` 先查 `SessionHistoryPage`，再发送新提示词（Mock 返回新原生 `"t-native-new-1"`）并观察流式输出与 `turnIndex`，最后停机清理。
- 预期结果：① 3 轮均在 `transcript.db` `session_turn_anchors` 准确记录 `(0->"t-native-0", 1->"t-native-1", 2->"t-native-2")`；② 忙碌态/越界/缺锚点返回 `InvalidRequest`，下行 `-32601` 返回 `CapabilityUnsupported`（且 `thread/rollback` 调用计数为 `0`），全部下行失败场景下会话原 `generation`、`replay_ring` 与 `transcript.db` 3 轮历史保持 100% 完整未改；本地快照失败时拒绝返回伪造新代际；③ 热会话在同一常驻进程 PID 上完成 `thread/revert`（零双进程并发冲突），冷会话正确走短连回退；合法回退返回 `SessionRevertedResult { sessionId, generation: new_gen, revertedToTurnIndex: 1, filesystemUnchanged: true }`（`new_gen != old_gen`），`IndexedStreamCoalescer` 与 `replay_ring` 同步清空，全部在线 `CursorStream` 订阅端立即收到 `ServerFrame::StreamReset { generation: new_gen }` 且其后**绝不吐出任何旧代际合帧**，工作区中 `work.txt` 与 `new_file.txt` 的存在性与 SHA-256 字节校验和 **100% 原样未改动**；④ `active_dirty_sessions` 脏标已清空、冷重启不被误判为脏会话且仅保留第 `0` 轮历史，续聊新回合精确从 `turnIndex = 1` 起始且零主键冲突，停机后全部受管进程归零。

### SESS-024 控制面 Diff 阈值裁剪（`16 KiB` / `64 KiB`）、`df-` 幂等外置、`auriga-blob://` 与远程网关鉴权读取及驱动无关性

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/node` 单测与 `crates/node` 集成测试（覆盖 Mock `CodexAppServerBackend` 真实经 `turn/diff/updated` + `item/fileChange/patchUpdated` 驱动，以及在控制面单测直接注入通用 `HarnessStreamEvent::FileDiff` 验证驱动无关性）中执行四组核验：① **单文件 `16 KiB` 与单帧 `64 KiB` 阈值 UTF-8 安全裁剪**：由下行驱动先后推送：（a）含 `< 16 KiB` 小补丁的文件（如 `1 KiB`）；（b）含超过 `16 KiB`（如 `32 KiB`，且恰好在 `16 KiB` 边界处放置 3/4 字节中文及 Emoji 字符）的大文件 Unified Diff；（c）同一帧内包含 `6` 个各 `12 KiB`（单文件均 `< 16 KiB` 但总和 `72 KiB > 64 KiB`）的补丁列表；检查控制面下发的 `ServerFrame::StreamDelta.fileDiff`（含 `preview.len()`、合法 UTF-8、`truncated`、`diffBlobId`、`totalRawBytes`）；② **同 `item_key` `Replace` 合并与内容哈希幂等去重**：对同一 `item_key` 连续推送多次结构化 Diff 更新（含重复完全相同大补丁与增量替换补丁），检查订阅端合并后的增量帧数量及 `blobs/` 下对应 `df-<sha256前32位hex>` 文件写盘情况；③ **本地 `auriga-blob://` 与远程 `/api/access/v1/blobs/<blob-id>` 鉴权读取与 `Range 206`**：分别通过本地 `blob_read::read_blob_range_from_dir`（桌面 `auriga-blob://` 底层入口）与启动配对远程网关 HTTPS `/api/access/v1/blobs/<df-blob-id>`（携带有效 `RemoteClient` 授权与 `Range: bytes=0-1023` 请求头，同时对照测试未授权匿名请求、`RemoteNotifier` 越权读取及对内部 `tz-*` Blob 的请求），核对返回状态码、MIME 类型及分片与全量内容拼接结果；④ **`SessionRevert` / `SessionDeleteHard` 回收校验**：对关联该 `df-` Blob 的轮次执行 `SessionRevert`（再对照测试 `SessionDeleteHard`），随后再次尝试读取该 `df-` Blob 并停机清理临时资源。
- 预期结果：① 控制流 `StreamDelta.fileDiff` 内每个文件 `preview.len() <= 16 * 1024`（在多字节字符边界安全截断无乱码/panic），且整帧全部 `preview` 字节合计严格 `<= 64 * 1024`；超限文件 `truncated == true` 且携带确定性 `df-<32 hex>` `diffBlobId`，该防膨胀逻辑在非 Codex 驱动注入通用 `HarnessStreamEvent::FileDiff` 时同样严格生效；② 同 `item_key` 通过 `DeltaMergeMode::Replace` 原位刷新而不倍增帧体积，完全相同 Diff 内容经 `df-<sha256前32位hex>` 幂等落盘去重；③ 本地 `auriga-blob://` 读取器与远程 `/api/access/v1/blobs/<df-blob-id>` 均放行合法授权的 `df-` 只读 Blob（返回 `"text/plain; charset=utf-8"`、完整原始 UTF-8 Unified Diff 及 `Range 206` 分片），未授权请求返回 `401`、`RemoteNotifier` 越权读取返回 `403` 且 `tz-*` 仍被严格拦截；④ `SessionRevert` 或 `SessionDeleteHard` 清理对应轮次/会话后，独占 `df-` Blob 从磁盘与索引删除（再次拉取返回未找到），停机后受管进程归零。

### SESS-025 `session_rename` 写权限矩阵、标题归一化脱敏、并发硬删除拦截、零进程执行与协议契约回归

- 用例级别：L1/L2/L3/L5
- 操作步骤：在仓库根目录与 `crates/node` 测试环境执行三组验证（原始日志记入 `testing/runs/control-session-rename-b01/`）：① **协议往返、脱敏调试与零前端改动核查**：运行 `cargo test -p auriga-protocol --locked`、在未设置 `AURIGA_UPDATE_TS_BINDINGS` 环境变量模式下运行 `cargo test -p auriga-protocol ts_bindings --locked`、运行 `cargo test -p auriga-node --test workspace_dependency_rules --locked`，并执行 `git diff --name-only` 核查零 `clients/*` 及零 `crates/protocol` 线格式改动；② **写权限矩阵与控制面分流回归**：在 `crates/node/src/tests.rs` 运行同步修订后的 `prot_030_031_032_c01_control_plane_stubs_durability_and_guards`，核对 `domain::ops::command_durability` 将 `CommandPayload::SessionRename` 与 `CommandPayload::SessionConfigUpdate` 归类为 `CommandDurability::Persistent`，分别以 `TrustGate` 授权的 `LocalOwner`、`RemoteClient`、`LocalAdmin` 与 `RemoteNotifier` 调用控制面 `session_rename`（含不存在 `session_id`）、`session_config_update` 及携带 `model`/`permissionMode` 的 `session_create`；③ **标题归一化、状态校验、并发硬删除拦截、脱敏与零进程调用**：针对 `domain::ops::normalize_session_title` 与 `ControlPlaneApp::session_rename`（经 `LocalOwner` 与 `RemoteClient`）构造测试覆盖：a) 对冷态未启动会话、活跃热态会话及 `archived == true` 已归档会话重命名（覆盖带首尾空白的多字节合法标题如 `"  中文标题_SENTINEL  "`、恰好 `MAX_SESSION_TITLE_CHARS`（`200`）个 4 字节 UTF-8 多字节字符（`800` 字节，小于 `MAX_SESSION_TITLE_BYTES = 1024`）边界标题、`title: None`、空串 `Some("")` 及纯空白 `Some("  \t\u{3000} ")`）；b) 非法输入与状态拒绝（空白 `session_id`、不存在 `session_id`、含 `\n`/`\r`/`\0`/`\x1b` 等控制字符标题、`201` 个字符多字节标题与超过 `MAX_SESSION_TITLE_BYTES`（`1024` 字节）的超长负载，以及通过 `SessionHub::begin_deleting_session` 持有目标会话硬删除守卫期间发起的并发 `session_rename`）；c) 记录探针 `HarnessPort::start_session` 与 `HarnessPort::resume_session` 调用次数，并检查全部失败 `CommandOutcome::Err.message` 与 `SessionRenameParams`/`SessionSummary` 的 `format!("{val:?}")` 输出，结束后清理测试状态。
- 预期结果：① `auriga-protocol` 契约往返（`session_rename` / `session_config_update` / `SessionCreateParams` / `SessionSummary` 按 `snake_case` `action` 与 `camelCase` 字段无损往返、省略新字段旧样本兼容解码）、`ts_bindings` 漂移检测与 `workspace_dependency_rules` 依赖门禁全部通过（退出码 `0`），且 `clients/*` 与 `crates/protocol` 线格式零改动；② `SessionRename` 归属 `CommandDurability::Persistent`；`LocalAdmin` 与 `RemoteNotifier` 调用 `session_rename`、`session_config_update` 或带新字段 `session_create` 一律返回 `ContractErrorCategory::Unauthorized`；`LocalOwner` 与 `RemoteClient` 调用未就绪 `session_config_update` 与带新字段 `session_create` 继续返回 `ContractErrorCategory::CapabilityUnsupported`，而调用 `session_rename` 进入真实控制面处理（不存在 `session_id` 返回 `InvalidRequest` 而非 `CapabilityUnsupported`）；③ 合法标题裁剪首尾空白后持久化并返回最新 `SessionSummary`（`200` 个多字节字符边界合法标题成功；`None`、空串与纯空白归一化为 `title: None`；已归档会话保持 `archived: true`）；空白/不存在/硬删除守卫中 `session_id`、控制字符标题、`201` 字符及超 `1024` 字节负载一律返回 `ContractErrorCategory::InvalidRequest` 且原会话标题保持不变；④ 全程 `HarnessPort::start_session` 与 `HarnessPort::resume_session` 调用次数严格为 `0`，所有错误消息与 `SessionRenameParams`/`SessionSummary` `Debug` 输出均不包含测试标题原文或工作区路径。

### SESS-026 `session_rename` 跨连接 `WatchTopic::SessionsSummary` 实时广播、持久幂等重放/跨重启与 SQLite 一致性校验

- 用例级别：L4/L5/L6
- 操作步骤：在独立测试目录与控制面运行时环境下执行端到端联调与存储对照（原始日志记入 `testing/runs/control-session-rename-b01/`）：① **跨连接实时广播验证**（`crates/node/src/tests/m2_tests/mod.rs`）：装配挂载可统计 `update_session_title` 写入次数之共享持久 `ControlStore` 的 `ControlPlaneApp`，通过 `ingress::open_in_process_channel` 与 `ingress::serve_connection` 建立已授权写连接（`LocalOwner`）与另一条已授权观察连接（`RemoteClient` 或独立 `LocalOwner`）并订阅 `WatchTopic::SessionsSummary`；接收初始 `WatchUpdate` 快照与 `revision` 后，由写连接先后对冷态未启动会话与活跃热态会话发送 `session_rename`（先重命名为自定义标题 `"项目进度_A"`，再传 `title: None` 清空恢复默认），并对 `archived == true` 已归档会话执行 `session_rename`，同步收集观察连接收到的全部 `ServerFrame::WatchUpdate`；② **持久幂等重放、跨重启重建与同键异参冲突**：记录首次合法 `session_rename`（`(client_id, request_id = "req-rename-b01")`）的 `CommandOutcome` 与写库计数；先在同实例以完全相同的 `(client_id, request_id, params)` 重放该请求；随后销毁原 `ControlPlaneApp` 与内存 `SessionHub`，基于同一持久化 `ControlStore` 数据重建新的 `ControlPlaneApp`（模拟宿主重启，在 `DEFAULT_PERSISTENT_IDEMPOTENCY_WINDOW_MS` 与 `DEFAULT_MAX_PERSISTENT_IDEMPOTENCY_PER_CLIENT` 持久窗口内）并重新经 `ingress` 建连，先以同 `(client_id, request_id, params)` 再次重放，再以同一 `request_id` 分别发送不同 `title`（含 `title: None` 与 `title: Some("  ")` 原始载荷差异）及不同 `session_id` 的异参请求；③ **真实 SQLite 持久化与双端单元测试全量核验**：在仓库根目录执行 `cargo test -p auriga-node --test storage_integration --locked`（覆盖 `SqliteControlStore::update_session_title` 与 `InMemoryControlStore::update_session_title` 一致性）及 `cargo test -p auriga-node --locked`，结束后关闭全部连接与任务并清理临时目录。
- 预期结果：① 观察订阅端对冷态与活跃未归档会话的每次合法重命名均实时收到 `revision` 严格递增的 `ServerFrame::WatchUpdate(WatchState::SessionsSummary(...))`，快照中目标会话 `title` 精确更新为 `Some("项目进度_A")` 并随后清空回 `None`；已归档会话重命名返回携带最新 `title` 且 `archived: true` 的 `SessionSummary`，同时不向默认仅订阅未归档列表的观察端推送冗余更新；② 同实例重放及跨重启重建新 `ControlPlaneApp` 后的同键同参重放均直接返回与首次一致的 `CommandOutcome::Ok(CommandResponse::SessionRename(SessionSummary))`，且 `ControlStore::update_session_title` 写入次数保持不再递增；同键异参请求（包括载荷不同之 `title: None` 与 `title: Some("  ")`）均确定性返回 `CommandOutcome::Err { category: ContractErrorCategory::InvalidRequest, .. }` 且既有会话标题不被覆写；③ `storage_integration` 与 `auriga-node` 全套测试全部通过（退出码 `0`），证实 `SqliteControlStore::update_session_title` 与 `InMemoryControlStore::update_session_title` 持久化与错误映射语义完全一致。

### SESS-027 并发双 Worktree 隔离创建、原生 Fork 挂载、冲突报错与失败补偿自动回滚

- 用例级别：L3/L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/node` 与 `crates/node`（`crates/node/tests/git_worktree_isolation.rs`）中依次开展四组验证：① **默认向后兼容占位与参数校验负向断言**：在 `crates/node` 使用默认 `AppConfig::new`（注入 `UnsupportedWorktreePort`）建立 `LocalOwner` 连接，发起 `session_create(useWorktree: Some(true))` 与 `session_fork(useWorktree: Some(true))` 验证兼容拦截；随后在注入有效 `WorktreePort` 的 `ControlPlaneApp` 上验证 `useWorktree: None` / `Some(false)` 但携带 `baseBranch` 或 `newBranch`、显式空/空白分支名（`baseBranch: Some("")`、`newBranch: Some("")`、`Some("   ")` 无论 `useWorktree` 是否为 `Some(true)`）、以及非法分支名（如 `"--upload-pack=evil"`）时的输入拒绝；② **并发双 Worktree 隔离创建与原生 Fork 挂载（真实 Git + 真实 `HeadlessHost`）**：在隔离临时目录用真实 `git init` 初始化含初始提交的主仓库 `main_repo`，配置共享 `HostWorktreeAdapter`（隔离 `<data_dir>/worktrees`）、`SqliteControlStore` v6、`TranscriptStore` 与真实 `HostHarnessAdapter`（搭配支持会话执行与原生 `thread/fork` 的测试驱动桩）启动 `HeadlessHost`，由 `LocalOwner` 并发发起两个创建请求：`S1`（`useWorktree: Some(true)`、显式合法 `baseBranch` 与 `newBranch = Some("feat/wt-alpha")`）与 `S2`（`useWorktree: Some(true)`、省略 `newBranch` 触发自动安全命名 `auriga/wt-...`），待就绪后再对具备空闲与原生线程的源会话发起启用 Worktree 的 `session_fork(useWorktree: Some(true), newBranch: Some("feat/wt-fork"))` 生成 `S3`；令 `S1`、`S2`、`S3` 各自向其所在工作区写入不同内容文件并查询各自工作区文件列表与 `main_repo` 真实 `git status --porcelain`；检查三者的 `SessionSummary`（`gitBranch`、`isWorktree`、`worktreePath`、`worktreeCleaned`）以及重启 `HeadlessHost` 后通过 `session_list` 与订阅快照重读的结果；③ **同分支冲突与非 Git 工作区错误**：在 `main_repo` 上再次以已被 `S1` 占用的 `"feat/wt-alpha"` 发起 `session_create(useWorktree: Some(true))`（同时测试在非 Git 普通目录发起 `session_create(useWorktree: Some(true))`），确认返回错误且未破坏 `S1` 已有目录；④ **创建/Fork 后续步骤失败补偿回滚（防孤儿残留）**：在 `crates/node` 构造两类失败场景——（a）`session_fork(useWorktree: Some(true))` 在 `WorktreePort::prepare_worktree` 成功建立磁盘 Worktree 之后注入 `HarnessPort::fork_thread` 返回内部错误；（b）`session_create(useWorktree: Some(true))` 在 `prepare_worktree` 成功后注入 `ControlStore::create_session` 或 `start_session` 失败——执行请求后检查 `WorktreePort::remove_worktree` 调用计数、受管 `<data_dir>/worktrees` 目录下磁盘残余目录与真实 `git worktree list --porcelain` 状态，最后停机清理全部进程树与临时目录。
- 预期结果：① 未注入 `WorktreePort` 时，`session_create`/`session_fork` 启用 Worktree 仍兼容返回 `ContractErrorCategory::CapabilityUnsupported`；`useWorktree != Some(true)` 却携带 `baseBranch`/`newBranch`、显式空/空白分支名（`Some("")`/`Some("   ")` 绝不静默回退为 `None`）或非法分支名一律返回 `ContractErrorCategory::InvalidRequest` 且零触发 `prepare_worktree`；② `S1`、`S2` 与 `S3` 各自绑定互相独立且不重叠的物理隔离 Worktree 目录，三者互相写文件完全隔离且主仓库 `main_repo` 保持干净（`git status --porcelain` 为空）；`S2` 自动生成符合白名单规则的 `auriga/wt-...` 分支名；三者 `SessionSummary` 准确回填 `gitBranch`、`isWorktree == true`、脱敏相对路径 `worktreePath`（`worktrees/<repo_hash>/<slug>-<branch_hash>`，`Debug` 不暴露完整物理前缀）及 `worktreeCleaned == false`，且跨 `HeadlessHost` 重启 `100%` 持久化保留；③ 同分支冲突与非 Git 目录创建均确定性返回 `ContractErrorCategory::InvalidRequest` 而不覆盖或损毁 `S1` 现有 Worktree；④ 无论 `fork_thread` 失败还是建会话落库/启动失败，控制面均在返回原错误前同步完成补偿回滚调用 `remove_worktree`，受管隔离目录与 `git worktree list` 均零孤儿 Worktree 残留。

### SESS-028 `cleanupWorktree: false` 防误删保护与 `cleanupWorktree: true` 句柄先排空清理闭环

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/node`（含未注入 `WorktreePort` 前置兼容单测）与 `crates/node`（隔离临时目录用真实 `git init` 建立主仓库 `main_repo` 与 `<data_dir>/worktrees`，启动完整 `HeadlessHost` 加载 `HostWorktreeAdapter`、`SqliteControlStore` v6、`TranscriptStore` 与 `HostHarnessAdapter` 同时注册 `mock_acp_harness`、`mock_codex_app_server` 及原生测试后端）中执行五组验证：① **入口 `C-01` 兼容守卫与构建双重句柄占用现场**：首先在默认 `UnsupportedWorktreePort` 环境下对普通会话与不存在会话发起 `session_archive(cleanupWorktree: true)` 与 `session_delete_hard(cleanupWorktree: true)` 验证兼容性优先返回；随后在启用 `HostWorktreeAdapter` 的 `HeadlessHost` 创建受管 Worktree 会话 `W1`（归档清理靶标）、`W2`（硬删除清理靶标，保留原生 `native_session_id` 绑定）以及普通非 Worktree 会话 `N1`（指向单独普通临时目录 `plain_ws`），对 `W1`、`W2` 运行一轮会话使 `SessionActor` 持有活跃受管进程组（子/孙进程 `cwd` 位于各 Worktree 目录），并同时通过 `external_sessions_list` / `external_session_preview` 在同一规范化 Worktree 路径上预热跨后端 `ExternalReadWarmer` / `CodexReadWarmer` 存活只读热进程（含构造尚在途的异步关闭/TTL reaper 任务窗口），记录全部活跃写进程与只读热进程 PID；② **`cleanupWorktree: false`、共享兄弟会话与非受管防误删负向保护**：依次执行：（a）对 `W1` 发起 `session_archive(archived: true, cleanupWorktree: false)`（并核查缺省不传行为）与非法组合 `session_archive(archived: false, cleanupWorktree: true)`；（b）从 `W1` 执行普通未开 Worktree 的 `session_fork(useWorktree: None)` 生成共享同一 `workspace_id` 的兄弟会话 `W1_sib`，随后在 `W1_sib` 仍存在时对 `W1` 分别尝试 `session_archive(archived: true, cleanupWorktree: true)` 与 `session_delete_hard(cleanupWorktree: true)`（验证同工作区存在共享兄弟会话时拒绝清理，随后先清理删除 `W1_sib` 后再继续）；（c）对普通非受管会话 `N1` 发起 `session_delete_hard(cleanupWorktree: true)`，核查磁盘目录、文件与 `git worktree list`；③ **清理窗口并发互斥守卫阻断测试**：在受控门闩使 `session_archive(archived: true, cleanupWorktree: true)` 或 `session_delete_hard(cleanupWorktree: true)` 处于排空/清理窗口期间（`WorkspaceCleaningGuard` 持锁），并发向同一 `canonical_ws` 发起会话恢复/新建（`session_prompt` / `get_or_recover_actor` / `session_create` / `session_fork`）与只读预热（`external_sessions_list` / `external_session_preview` / `external_session_prompt`），校验并发请求响应及排空后是否发生目录二次抢占；④ **归档路径先排空后清理（`cleanupWorktree: true`）**：在 `W1_active`（无共享兄弟会话）仍同时持有活跃 `SessionActor` 受管进程组、在途只读关闭任务与 `ExternalReadWarmer` 热进程期间，发起 `session_archive(W1_active, archived: true, cleanupWorktree: true)`，记录 `SessionActor` 停用回收完成时刻、`evict_read_warmers_for_workspace` 退出时刻与 `remove_worktree` 执行时刻，并再次对已标 `worktreeCleaned == true` 的 `W1_active` 重复清理验证幂等；⑤ **硬删除路径先排空后清理与失败中止不提前删库**：在控制面先注入 `remove_worktree` 占锁失败验证硬删除提前中止保留库记录等待重试；随后在真实 `HeadlessHost` 对 `W2`（无共享兄弟会话、持有活跃 `SessionActor` 进程组、排队/待决审批及跨后端热进程）发起 `session_delete_hard(W2, cleanupWorktree: true)`，核查 `delete_native_session`（在目录销毁前执行，含其后置再驱逐归还连接）、`shutdown_actors_for_workspace`、`evict_read_warmers_for_workspace` 与 `remove_git_worktree`（主仓库 `cwd` 移除 + `prune`）的执行时序、全部相关 PID 退出状态、在线 `CursorStream` 订阅端帧、`control.db`、`transcript.db`、`blobs/` 与 `git worktree list --porcelain`，结束后停机清理全部临时资源。
- 预期结果：① 未注入 `WorktreePort` 时，`cleanupWorktree: true` 优先兼容返回 `ContractErrorCategory::CapabilityUnsupported`（优于参数校验与查库报错）；② `cleanupWorktree: false`（含缺省值）下，`W1` 标记 `archived == true` 但磁盘目录、文件与 `git worktree list` `100%` 保留且 `worktreeCleaned == false`；`archived: false, cleanupWorktree: true` 返回 `InvalidRequest`；存在共享兄弟会话 `W1_sib` 时，清理工作树请求确定性返回 `ContractErrorCategory::InvalidRequest` 且 `100%` 保留磁盘 Worktree 目录与在用兄弟会话 `W1_sib`；普通非受管会话 `N1` 执行 `session_delete_hard(cleanupWorktree: true)` 后 `plain_ws` 与主仓库 `main_repo` `100%` 完好无损；③ 清理窗口期间 `WorkspaceCleaningGuard`（`cleaning_workspaces`）严格阻断针对同一 `canonical_ws` 的并发恢复、新建与外部只读预热（返回明确错误而不挂起，且排空后零重新拉起进程抢占待删目录）；④ 对 `W1_active` 归档清理与 `W2` 硬删除清理时，严格先停用并等待绑定该物理路径的全部 `SessionActor` 受管进程组（Windows Job Object / Unix `-pgid`）归零，再同步驱逐并等待全后端 `ExternalReadWarmer` / `CodexReadWarmer` 热进程及全部在途关闭/TTL 回收任务彻底退出（硬删除路径中 `delete_native_session` 在目录销毁前执行，其池化归还连接亦在下步驱逐排空），确认句柄完全释放后再以 `main_repo` 为 `cwd` 执行 `git worktree remove --force -- <wt>` 与 `git worktree prune`；⑤ Windows/macOS/Linux 上均零目录句柄锁死或共享违例报错，`W1_active` 与 `W2` 磁盘隔离目录彻底清除且 `git worktree list` 干净；`W1_active` 标记 `worktreeCleaned == true` 且重复清理幂等；`W2` 若 `remove_worktree` 失败则提前报错保留库记录等待重试，成功后在线订阅收到 `SubscriptionClosed(SessionDeleted)` 且 `control.db` `sessions` 行、`transcript.db` 与 `blobs/` 清零（保留 `approval_audit`），停机后 OS 进程表零残留受管进程。

### SESS-029 控制面 `session_config_update` 权限矩阵、能力与枚举校验、冷态零进程拦截及 `Persistent` 幂等去重

- 用例级别：L1/L3/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/node`（`cargo test -p auriga-node --locked`）执行四组控制面验证：① **四层单向架构门禁**：运行 `control_plane_internal_directories_enforce_one_way_layering` 与 `cargo test -p auriga-node --test workspace_dependency_rules --locked`，核查新增 `domain::session_config` 模块严格符合 `ingress -> app -> domain -> ports` 单向分层；② **`AccessScope` 权限矩阵**：通过 `ingress::serve_connection` 与 `TrustGate` 建立 `LocalOwner`、`RemoteClient`、`LocalAdmin`、`RemoteNotifier` 与 `AccessScope::Unknown` 连接，以后三者调用 `session_config_update` 并统计底层 `HarnessPort` 调用次数；③ **`domain::session_config` 与 `SessionActor` 入口及能力校验矩阵**：以 `LocalOwner`/`RemoteClient` 依次提交（a）空白 `session_id`、全空更新载荷（`model: None, permission_mode: None`）、空白 `model`/`permissionMode`、不存在或已归档（`archived: true`）会话；（b）向拥有 Codex 静态能力基线的**冷会话**提交越界 `model` 或越界 `permissionMode`（统计 `FakeHarnessPort::start_calls`）；（c）向未声明 `permissionModes` 的冷态标准 ACP 驱动（如 `pi`）提交 `permissionMode`（验证按需触发一次建连探测发现仍为空维度）；④ **`Persistent` 幂等去重与同键冲突**：先对同会话使用相同 `(client_id, request_id)` 重复发送两次合法 `session_config_update`（核对底层 `set_session_config` 调用次数与两次返回的 `SessionSummary`），再用同键异参重发一次，并对照另一授权 `client_id` 复用相同 `request_id`。
- 预期结果：① 分层与工作区依赖门禁全绿；② `LocalAdmin`、`RemoteNotifier` 与 `AccessScope::Unknown` 调用 `session_config_update` 一律被拦截返回 `ContractErrorCategory::Unauthorized`（`HarnessPort` 调用计数为 `0`）；③ 空白 `session_id`、全空载荷、空白字段、不存在或已归档会话一律返回 `InvalidRequest`；拥有已知枚举的冷会话越界传参直接在零子进程开销下（`start_calls == 0`）拦截返回 `InvalidRequest`；未知/空能力维度在探测后确认为空时精确返回 `CapabilityUnsupported`；④ 同键同参重放走 `CommandDurability::Persistent` 仅执行 `1` 次真实切换并返回一致 `SessionSummary`，同键异参返回 `InvalidRequest`，不同 `client_id` 同 `request_id` 互不串扰。

### SESS-030 活跃先下行透传再更新内存、驱动失败零脏写、冷/重连配置同步与 `WatchTopic::SessionsSummary` 实时广播

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/node` 与 `crates/node`（装配真实 `HeadlessHost` + `SqliteControlStore` + `TranscriptStore` + `HostHarnessAdapter` 对接 `mock_codex_app_server` 与模拟 `agy`/`pi` 的 `mock_acp_harness`）中执行四组端到端状态机验证：① **活跃会话驱动失败零脏写**：建立 `LocalOwner` 与 `RemoteClient` 连接并订阅 `WatchTopic::SessionsSummary`，启动活跃会话记录初始 `model` / `permissionMode` 与当前 `WatchUpdate` 修订号；在模拟下行返回失败（如 `-32601` 或协议错）时调用 `session_config_update`，随后立即查询 `session_list` 与观察订阅通道；② **活跃会话成功切换与实时广播**：配置健康模拟桩对活跃 `agy`（ACP）与 `codex`（App Server）会话切换合法 `model` 与 `permissionMode`，校验 `SessionActor` 串行定序返回的新 `SessionSummary`、`WatchTopic::SessionsSummary` 广播脉冲及修订号递增，并随后发起提示词回合检查下行入站参数；③ **冷会话设置、跨卸载保持、重连自动同步与同步失败回收**：在冷会话（及另测先运行一轮、配置缩时 `idle_reclaim_override` 等待受管进程退出卸载至 `active_sessions == 0` 后的已卸载会话）上校验通过并更新 `model` 与 `permissionMode`，核对冷态操作期间零拉起子进程且在空闲卸载至 `active_sessions == 0` 后、`SessionPrompt` 唤醒前查询 `session_list` / `SessionsSummary`（无运行态覆盖时回填 `capabilities` 默认值，有已选覆盖时验证 `SessionHub::session_configs` 跨卸载保持已选值）；随后提交 `SessionPrompt` 触发 `ensure_harness_ready()`（经 `start_session` / `resume_session` 返回携带不同 `opened.initial_model`/`initial_permission_mode` 的 `OpenedHarnessSession`）建连唤醒，核对建连后控制面自动向新句柄同步 `set_session_config` 且已选值不被 `opened.initial_*` 覆写；另测冷/重连唤醒建连后注入 `set_session_config` 同步失败的场景，核查刚拉起底层连接句柄的回收、`active_sessions` 状态与 `prompt` 是否被阻断；④ **未主动配置 ACP 会话仅返回只读 `opened.initial_*` 防误触发**：构造从未调用过 `session_config_update` 的标准 ACP 会话，令模拟桩在 `start_session` 及空闲卸载后的 `resume_session` 响应中返回只读 `opened.initial_model`/`initial_permission_mode` 且同时对 `session/set_mode` / `session/set_model` 返回 `-32601`，分别执行首轮与卸载唤醒后 `SessionPrompt`，记录下行 `set_session_config` / `session/set_mode` / `session/set_model` 调用情况，最后执行 `HeadlessHost::shutdown()` 清理。
- 预期结果：① 下行句柄失败时控制面原样向上报错，内存 `current_model`/`current_permission_mode` 与 `SessionSummary` 生效值 100% 保持原值零脏写，不发出错误配置广播；② 活跃切换仅在底层 `set_session_config` 成功后更新 `SessionActor` 运行态、`touch_activity()` 并立即触发 `WatchTopic::SessionsSummary` 广播（`revision` 严格递增且载荷包含最新 `model`/`permissionMode`/`capabilities`），后续回合准确携带新配置执行；③ 冷会话及空闲卸载至 `active_sessions == 0` 后的会话在 `SessionPrompt` 唤醒前查询 `session_list` / `SessionsSummary` 时，已选的 `model`/`permissionMode` MUST 仍由 `SessionHub::session_configs` 跨卸载保持（绝不回退默认值），且唤醒建连时 `opened.initial_model`/`initial_permission_mode` 绝不覆写已选值；建连就绪后控制面自动通过 `set_session_config` 同步已选配置并使本轮回合按新配置生效执行；当冷/重连唤醒建连后的自动 `set_session_config` 同步失败时，控制面 MUST 立即回收刚拉起的底层连接句柄（`active_sessions` 不留脏句柄）、向上返回错误，且绝不以未生效的默认高权限或旧模型继续执行本次提示词回合；④ 未主动调用过 `session_config_update` 的 ACP 会话在 `start_session` 与空闲卸载后 `resume_session` 仅返回只读 `opened.initial_*`（即使对端对 `session/set_mode`/`session/set_model` 返回 `-32601`）时，控制面 MUST 不得误触发 `set_session_config`（不发出任何 `session/set_mode`/`session/set_model` 请求）且 `SessionPrompt` 正常执行成功，停机后全部受管进程归零。

### SESS-031 权鉴校验、答案合法性约束、并发抢答互斥、持久幂等与历史还原

- 用例级别：L4/L5
- 操作步骤：在隔离 `--data-dir`、`--log-dir` 与临时工作区中运行 `crates/node` 单元测试（`cargo test -p auriga-node --locked`）及 `crates/node/tests/elicitation_barrier_e2e.rs`（基于 `SqliteControlStore`、`TranscriptStore` v5、`TrustGate` 与可控阻塞写回的 Mock 驱动）：① **写令牌鉴权矩阵**：经 `TrustGate` 建立 `LocalAdmin`、`RemoteNotifier`、`LocalOwner` 与 `RemoteClient` 四类连接，向存在待决提问与不存在会话/不存在 `elicitation_id` 的会话发送 `elicitation_respond`；② **答案合法性校验与不消费保留**：针对含 2 道子题（`q1` 单选、`q2` 多选）的待决卡片，先在 `allowCustomInput == false` 下依次提交：（a）带非空 `customNote`；（b）缺漏必答题 `q2`；（c）单选 `q1` 提交 `2` 个选项；（d）重复 `questionId`、未知 `questionId`、重复 `optionId` 或不在候选项中的 `optionId`；再在 `allowCustomInput == true` 下依次提交：纯空白 `customNote: Some("  \t ")` 且无选中项、超 `16_384` UTF-8 字节的 `customNote`、仅带有效非空 `customNote` 而无选中项的合法提交；③ **多端并发抢答互斥、`response_committed` 失败降级与 `Persistent` 幂等重放**：设置写回确认栅栏暂停驱动确认，并发由已授权 `LocalOwner`（`request_id = "req-win-1"`）与 `RemoteClient`（`request_id = "req-lose-1"`）对同一待决提问提交 `Submit`，放行后检查双方返回值、驱动收到的实际写回次数及广播的 `DeltaMergeMode::Replace` 终态 `TimelineDelta`（`item_key = "elicitation:<id>"`、`is_complete = true`）；随后以胜出者同一 `(clientId, requestId)` 先后重放同参请求与同键异参请求（含跨 `ControlPlaneApp` 重建重放验证）；另独立测试驱动 `response_committed == false` 时卡片终态降级与返回错误；④ **零 Schema 迁移持久化与 `session_history_page` 还原**：覆盖“同一 `transcript` 批合并窗口内先后收到 `Pending` 与 `Submitted`/`Cancelled` 的 `Replace` 增量”及“宿主重启冷打开历史会话”两条路径，查询 `session_history_page` 并校验 `transcript.db` Schema 版本，最后执行停机与临时目录清理。
- 预期结果：① `LocalAdmin` 与 `RemoteNotifier` 调用 `elicitation_respond` 一律被拦截返回 `ContractErrorCategory::Unauthorized`；`LocalOwner` 与 `RemoteClient` 对未知会话或未知 `elicitation_id` 返回 `InvalidRequest`；② 全部非法答案提交均返回 `ContractErrorCategory::InvalidRequest` 且**绝不消费**待决提问（卡片保持 `Pending`，随后同一 `elicitation_id` 的合法提交仍可成功；纯空白 `custom_note` 归一为 `None`；`> 16_384` UTF-8 字节被拒；`allowCustomInput == true` 时允许仅凭有效非空 `customNote` 合法提交）；③ 多端并发抢答仅胜出者成功并将卡片冻结为 `ElicitationCardStatus::Submitted`（含规范化 `submittedAnswer`），落败方确定性返回 `InvalidRequest` 且底层驱动 `stdin` 严格仅收到 **1 次**写回；胜出者同键同参重试通过 `Persistent` 幂等窗口直接重放原成功结果（不二次驱动裁决），同键异参返回 `InvalidRequest`；`response_committed == false` 时卡片降级冻结为 `Cancelled`（`submitted_answer = None`）并返回 `InvalidRequest`；④ `transcript.db` 维持 `CURRENT_TRANSCRIPT_SCHEMA_VERSION == 5` 零变更，`session_history_page` 在同批合并与跨重启冷读下均 100% 无损还原终态 `ElicitationCardPayload`（含全部子题、`allowCustomInput`、`subagentSessionId`、`status` 与 `submittedAnswer`）。

### SESS-032 全生命周期自动 `Cancelled` 失败关闭、`AttentionTracker` 联动与零文本泄漏

- 用例级别：L4/L5
- 操作步骤：在隔离 `--data-dir`、`--log-dir` 与临时工作区中运行 `crates/node` 与 `crates/node/tests/elicitation_barrier_e2e.rs`，开启完整 `tracing` 文本日志采集（落盘至隔离 `--log-dir`）与真实 `SqliteControlStore`（`control.db`），构造包含高区分度哨兵文本（`ELICIT_STEM_SENTINEL_901`、`ELICIT_PROMPT_SENTINEL_902`、`ELICIT_OPT_SENTINEL_903`、`ELICIT_NOTE_SENTINEL_904`）的多子题提问，执行六组核验：① **空闲回收守卫**：配置缩时会话空闲回收阈值，在存在待决提问期间核查 `SessionActor::is_idle_for_reclaim` 与后台空闲回收扫描行为，在提问裁决或取消后再观察回收放行；② **对端取消与用户 `session_cancel`**：在待决状态下分别触发对端 `ElicitationCancelled` 与客户端 `session_cancel`；③ **子代理单轮结束隔离清理**：在同一根会话同时存在根提问 `el-root` 与子会话 `"sub-1"` 提问 `el-sub1` 时，仅派发 `"sub-1"` 的 `SubagentTurnFinished`；④ **回合异常失败（原子清理零虚假 `Silent`）**：在存在待决提问时触发 `HarnessStreamEvent::Failed`，记录 `AttentionTracker` 通知序列与快照字段（`total_count`、`plaintext.session_ids`、`pending_approval_count`、`pending_approval_ids`）；⑤ **热删除与宿主五步停机**：分别在存在待决提问时调用 `session_delete_hard` 与 `HeadlessHost::shutdown()`，并在重启后查询未删除会话的 `session_history_page`；⑥ **零文本泄漏与结构/依赖门禁**：全量扫描捕获到的 `tracing` 日志、`auriga.log*`、`PendingElicitation` `Debug` 输出与 `control.db` 全表（含 `approval_audit`、`idempotency_records` 等）；运行 `cargo test -p auriga-node control_plane_internal_directories_enforce_one_way_layering --locked`、`cargo test -p auriga-node --test workspace_dependency_rules --locked`，并通过 `git diff --name-only` 检查变更边界，完成后停机清理临时目录。
- 预期结果：① 存在未决提问时 `is_idle_for_reclaim == false` 且会话不被误回收；提问终结后空闲回收守卫恢复正常；② 对端取消与 `session_cancel` 均自动将受影响待决提问冻结为 `Cancelled`（`is_complete = true`、`submitted_answer = None`）、清除待决槽位并同步消除 `AttentionTracker` 提醒（待决期间 `total_count` 与 `plaintext.session_ids` 计入提问，且 `pending_approval_count` 与 `pending_approval_ids` 全程不受污染）；③ `SubagentTurnFinished("sub-1")` 仅自动 `Cancelled` 关闭 `el-sub1`，根提问 `el-root` 维持 `Pending` 仍可正常提交作答；④ `HarnessStreamEvent::Failed` 在同一原子锁内清理待决提问并转换会话为失败态，**绝不发出多余虚假 `Silent` 提醒事件**；⑤ 热删除与五步停机均彻底清理未决提问，未删除会话在重启后经 `session_history_page` 精确还原为 `Cancelled` 终态；⑥ `tracing` 日志、`auriga.log*`、`PendingElicitation` `Debug` 与 `control.db` 所有持久化表行中上述四类敏感哨兵出现次数**严格为 `0`**；控制面四层单向依赖门禁与工作区依赖门禁全绿退出码为 `0`，保持零 `clients/*` 文件改动与零 `crates/protocol` 线格式改动。

### SESS-033 创建期与更新期权限矩阵、自定义模型无白名单阻断、默认项归一零覆写及冷态即时回显

- 用例级别：L1/L3/L5
- 操作步骤：在仓库根目录与 `crates/node` 中执行全矩阵验证（覆盖 `session_create` 与 `session_config_update`）：① **四层架构与工作区依赖门禁**：运行 `control_plane_internal_directories_enforce_one_way_layering --locked` 与 `workspace_dependency_rules --locked`；② **`SessionWriteToken` 权限矩阵**：建立 `LocalAdmin`、`RemoteNotifier`、`LocalOwner` 与 `RemoteClient` 连接，以前两者调用带初始配置的 `session_create` 与 `session_config_update`，统计 `HarnessPort`、`WorktreePort` 与 `ControlStore` 调用计数；③ **零子进程安全语法校验、自定义模型零白名单放行与三态能力边界**：在装配已知静态枚举驱动（且冷态 `models == []` 的 Codex 原生驱动）与未探测 `StandardAcp` 驱动（及无 `permissionModes` 的 `pi` 驱动）上，由 `LocalOwner`/`RemoteClient` 提交：（a）空白 `model`/`permissionMode`、含 `\0`/`\n`/控制字符 `model`、超 `256` 字符/`512` 字节 `model` 与已知越界 `permissionMode`（含一组附带 `use_worktree: Some(true)` 核验 `prepare_worktree == 0`）；（b）向明确无 `permissionModes` 驱动提交非空 `permissionMode`；（c）**任意合法自定义 `model`**（如 `"custom/my-model-2026"`，包含冷态空模型列表 `models: []` 与未探测 `StandardAcp` 驱动）；（d）**分别测试**：（1）向 `session_create` 传入恰好等于驱动当前观测默认项（如 `defaultModel` / `defaultPermissionMode`）的入参；（2）对已处于非默认配置的会话调用 `session_config_update` 显式切回驱动当前观测默认项；④ **冷态及卸载后 `SessionList` / `SessionsSummary` 即时回显与零隐式覆写**：在冷态与 `SessionActor` 卸载后查询 `session_list` / `SessionsSummary`，并核查 `session_create` 传入默认项时持久/内存覆写字段；⑤ **`Persistent` 幂等重放与同键异参冲突**：验证同键同参跨重启重放与同键异参冲突。
- 预期结果：① 分层与工作区单向依赖门禁全绿；② `LocalAdmin` 与 `RemoteNotifier` 一律返回 `Unauthorized`（零落库/零进程）；③ 非法控制字符/空白/超长 `model` 与越界 `permissionMode` 在零子进程下返回 `InvalidRequest`（`prepare_worktree == 0`），无权限维度返回 `CapabilityUnsupported`；**任意合法自定义 `model` 零本地静态白名单阻断并直接放行**；**`session_create` 传入值恰好等于驱动当前观测默认项时控制面 MUST 过滤归一为 `None`（零隐式覆写），而 `session_config_update` 允许用户从非默认档显式切回驱动默认档（不做归 `None` 过滤）并真实同步下发生效**；④ 冷态及卸载后摘要准确回显显式非默认配置（`session_create` 默认项归一后保持驱动观测默认值），`Persistent` 幂等重放与冲突拦截严格生效。

### SESS-034 D2/D3 首轮唤醒配置同步、`resume`/`load` 观测态隔离防回环、超集冷态唤醒与失败原子回收

- 用例级别：L4/L5
- 操作步骤：在 `crates/node` 与 `crates/node` 中装配可控 `FakeHarnessPort` / `HostHarnessAdapter`（搭配 `mock_codex_app_server` 与 `mock_acp_harness`）执行五组端到端状态机验证：① **创建定型、首轮唤醒单次同步与常规回合零覆写**：分别使用（a）未传覆写或传入默认项归一为 `None` 的会话；（b）显式指定非默认 `model` / `permissionMode` 的会话发起首轮 `session_prompt` 与第二轮常规 `session_prompt`，记录入站 `start_session`、`set_session_config`、`turn/start` 参数（其中令 `start_session` 返回与用户指定值不同的 `opened.initial_model` / `opened.initial_permission_mode` 验证已选不被覆写）；② **`resume` / `load` 反向刷新观测态绝不回环覆写**：在未主动覆写（或已完成前序回合）的会话上，通过 `thread/resume` / `session/load` 返回与控制面此前展示不同的 `observed_model` / `observed_permission_mode`，校验 `SessionSummary` 与 `SessionsSummary` 广播已同步更新观测展示，随后立刻发送新一轮常规 `session_prompt` 检查下行入站参数；③ **`session_config_update` 单维 Delta 透传、驱动失败零脏写与自定义模型放行**：切换合法自定义 `model` 后检查仅发送该修改维度的下行请求与摘要实时广播，并注入下行失败验证 `SessionSummary` 保持原值零脏写；④ **未探测 `StandardAcp` 能力复核拦截、失败原子回收与无死锁修复**：冷会话唤醒发现实际不支持或配置失败时立即 `await shutdown()` 回收句柄（`prompt_calls == 0`、零脏绑 `native_session_id`），随后经 `session_config_update` 修正恢复执行；⑤ **冷态超集指令按需刷新能力与越权拒绝**：在冷态未建连会话上由 `LocalOwner` 发起带 `effort` / `session_fork` / `session_review` 验证按需唤醒刷新 `HarnessCapabilities` 后再裁决（标准 ACP 精准返 `CapabilityUnsupported`），并核对 `LocalAdmin` / `RemoteNotifier` 越权返 `Unauthorized`。
- 预期结果：① 全默认/未选配置建连传 `None`/`null` 零覆写，显式非默认配置仅随建连/首轮同步透传一次，后续所有常规 `turn/start` 均保持零覆写；② `resume`/`load` 返回的底层配置仅刷新 `SessionSummary` 观测展示态，**绝不回写为 `pending_override_*`，次轮 `turn/start` 保持全 `null`/省略零回环**；③ 自定义模型切换按单维 Delta 下发并广播最新摘要，下行失败零脏写；④ 未探测标准 ACP 复核失败立即原子回收句柄不留半初始化连接且不阻断后续修正；⑤ 冷态超集指令按需刷新能力后精确裁决，越权统一返回 `Unauthorized`。

### SESS-035 分级温和保活（`1800s` / `7200s` + `LRU(8)`）、并发 Worktree 隔离、原生 Fork 与无读池先排空清理

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 Git 仓库与临时 `--data-dir`、`--log-dir` 中运行 `cargo test -p auriga-node --locked` 与 `cargo test -p auriga-node --test git_worktree_isolation --locked`：① **分级温和保活默认值、冷会话按需建连与零旧预热/零读池核验**：确认 `SessionResourcePolicy::default()` 为 `SessionProcess = 1800s`、`SharedServer = 7200s`、`LRU = 8`（且无任何 `180s` 预热短 TTL、`prewarm_session` 或 `evict_read_warmers_for_workspace` 残留）；缩时验证冷会话按需建连并在全空闲后按各自生命周期形态温和卸载（`SharedServer` 发 `thread/unsubscribe` 不杀共享守护，`SessionProcess` 退出）；② **并发双 Worktree 创建、原生 Fork 挂载与失败回滚**：在真实 Git 仓库并发创建两个独立 Worktree 会话及一次启用 Worktree 的 `session_fork`，测试同分支/空分支名拒收与 `fork_thread` 失败回滚，核对跨重启持久化与 `worktreePath` `Debug` 脱敏；③ **防误删保护与无读池先排空清理**：分别验证 `cleanupWorktree: false`、共享兄弟会话拦截及非受管会话保护；在无共享兄弟会话且活跃 `SessionActor` 占锁窗口内（覆盖 Standard ACP 与 Codex 共享守护）执行 `session_archive(cleanupWorktree: true)` 与 `session_delete_hard(cleanupWorktree: true)`，完成后清理全部受管进程与临时仓库。
- 预期结果：① 分级保活默认值精确为 `1800s` / `7200s` / `LRU(8)`，不存在任何预热短 TTL 或读池驱逐残留；② 并发 Worktree 与原生 Fork 各自绑定独立隔离目录（主仓库干净），持久化与 `Debug` 脱敏正常，失败补偿零孤儿目录；③ `cleanupWorktree: false`、共享兄弟会话（返 `InvalidRequest`）与非受管工作区完整保留目录；`cleanupWorktree: true` 在 `WorkspaceCleaningGuard` 保护下先排空等待 `SessionActor` 受管进程组（及 Codex `thread/unsubscribe` 与临时附件清理）后彻底删除 Worktree 目录（共享守护仍保持存活），Windows 与 Unix 均零占锁报错。

### SESS-036 共享热绑定容量与同宿主异构进程寿命

- 用例级别：L4/L5/L6
- 操作步骤：运行 `harness_governance_d1_d11_e2e` 的 `d4_d5_d7_` 和 SESS-063 至 SESS-067。保留一条待审批运行，依次完成 s1 至 s9。反复订阅冷 s1 和热 s3，分段退订、断连，另组令冷恢复失败。正常组暂停 s1 恢复应答再放行，继续健康兄弟会话并裁决审批。记录发布、绑定、注销次序与进程号。另组独立、共享、守护全空置阈值分别缩至 250、2500、350 毫秒，观察卸载、休眠、浏览和再输入。
- 预期结果：忙根与 s1 至 s7 正好满额，s8、s9 成功绑定后各仅注销 s1、s2 一次。浏览、建根、短租与恢复失败不改热序或占位，最后退订释放纯只读资源。s1 原线程恢复成功后才注销 s3，原代际续轮，忙根及兄弟路由仍可用，共享进程不变。无可淘汰项时保留工作，解除保护后复查。缩时组独立先退、共享仅注销目标、守护全空置满阈值才退，浏览不拉起进程。

### SESS-037 D8 活跃回合 10 分钟内存态静默软提示跨重订阅保活、中途恢复消退与 `transcript.db` 零落库

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/node` 单测与 `crates/node/tests/harness_governance_d1_d11_e2e.rs` 中装配真实 `HeadlessHost`（`SqliteControlStore` + `TranscriptStore` + `HostHarnessAdapter` + `mock_acp_harness` 双段门控剧本 `d8-mid-turn-resume-gate`），配置默认 `harness_turn_idle_timeout == 600s` 验证后缩时配置 `harness_turn_idle_timeout = Duration::from_millis(250)` 执行四组验证：① **触发静默软提示并校验 `transcript.db` / `control.db` 零落库**：创建会话并经客户端 A 订阅 `WatchTopic::SessionsSummary` 与 `CursorStream`，提交触发 `d8-mid-turn-resume-gate` 的提示词（先吐首段增量后阻塞等待门控 `emit-second-chunk`），静默等待超过 `250ms` 至收到 `WatchUpdate`；② **新连接 / 重连订阅 `SessionsSummary` 即刻观测保活**：在仍处于静默挂起状态时，接入第二条独立授权连接客户端 B 订阅 `WatchTopic::SessionsSummary`（并另测客户端 A 断开后重连订阅），检查首帧 `SessionsSummary` 中该会话的 `idleWarning` 与受管子进程 OS PID 存活状态；③ **中途恢复新流式输出立即消退且正常完结**：打开门控 `emit-second-chunk` 让同一运行中回合继续输出第二段增量并接着打开门控 `finish-turn` 完成回合，观测客户端 A/B 收到的 `SessionsSummary` 广播变化；④ **待决审批挂起与用户取消清零 & 持久化数据库扫雷**：另起会话在触发 `idleWarning` 后分别测试（a）进入待决审批挂起和（b）调用 `session_cancel`；停机后只读查验 `transcript.db`（`transcript_events`、`transcript_sessions`、`session_subagents`）与 `control.db` 全表，最后清理临时目录。
- 预期结果：① 默认 `harness_turn_idle_timeout == 600s`；缩时静默到期后在线客户端立即收到 `SessionSummary.idleWarning = Some(TurnIdleWarningPayload { idle_secs, triggered_at_ms })`，**底层受管子进程保持健康存活不被强杀**；② 新建连接客户端 B 与断连重连订阅 `WatchTopic::SessionsSummary` 均在首帧即时观测到相同的 `idleWarning: Some(...)` 内存态保活；③ 中途新流式增量到达瞬间、待决审批挂起瞬间以及 `session_cancel`/回合终结瞬间，`SessionSummary.idleWarning` 均立即清零为 `None` 并广播最新修订，回合完整收齐两段输出正常结束；④ `transcript.db` 与 `control.db` 全部持久化表中静默软提示记录数量严格等于 `0`。

### SESS-038 D9 `harness_reload_env` 与 `harness_config_remove` 真实控制面转发、环境刷新生效及远程端拒绝

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/node` 与 `crates/node/tests/harness_governance_d1_d11_e2e.rs` 中装配真实 `HeadlessHost`（注入支持动态变更返值的可控 `LoginEnvProvider` 桩，以及启用 Direct TLS 1.3 的多角色连接 `LocalOwner`、`LocalAdmin`、`RemoteClient`、`RemoteNotifier`）：① **四角色权限边界与 `Ephemeral` 幂等**：先分别以 `RemoteClient` 与 `RemoteNotifier` 调用 `harness_reload_env`（全量 `{}` 与指定 `"custom-acp"`）和 `harness_config_remove("custom-acp")`，检查返回值与 `control.db` `command_idempotency` 表；② **空白参数与内置受保护插件幂等保留**：以 `LocalOwner` / `LocalAdmin` 分别发送 `harness_reload_env { harness_id: Some("  ") }`、`harness_config_remove { harness_id: "  " }` 与 `harness_config_remove { harness_id: "codex" }`；③ **全量与指定 `harness_reload_env` 刷新子进程环境变量与白名单平滑换代**：先添加回显继承环境变量的声明式 ACP 并运行一条在途长会话 `s_inflight`，随后更新可控 `LoginEnvProvider` 注入新 `PATH` 条目与测试变量 `AURIGA_RELOAD_ENV_VER=v2`（同时含脱敏环境变量哨兵 `AURIGA_RELOAD_SECRET_SENTINEL`），由 `LocalOwner` / `LocalAdmin` 调用 `harness_reload_env({})`；核查返回 `HarnessReloadEnvResult { envRevision, pathEntriesCount, reloadedHarnessIds, reloadedAtMs }`（`envRevision` 递增），并验证旧代 `s_inflight` 不中断完结而新拉起会话子进程精确继承 `AURIGA_RELOAD_ENV_VER=v2`；④ **`harness_config_remove` 真实移除声明式集成与默认 `Noop` 端口兜底**：通过 `LocalOwner` 调用 `harness_config_remove("custom-acp")` 验证列表与 `harness-config.json` 移除且相关活跃会话优雅排空；另在未装配宿主驱动端口的默认 `ControlPlaneApp` 单测核验两指令兜底返回 `CapabilityUnsupported`，停机后扫描日志检索 `AURIGA_RELOAD_SECRET_SENTINEL`。
- 预期结果：① `RemoteClient` 与 `RemoteNotifier` 调用 `harness_reload_env` 与 `harness_config_remove` 一律返回 `ContractErrorCategory::Unauthorized`（不触发环境采集或配置修改）；② 空白 `harnessId` 返 `InvalidRequest`，对内置受保护插件 `"codex"` 返回 `Ok(HarnessConfigRemoveResult { harness_id: "codex", removed: false })` 并完整保留配置；③ `LocalOwner` 与 `LocalAdmin` 调用合法 `harness_reload_env` 真实重采登录环境、返回递增 `envRevision` 与受影响 `reloadedHarnessIds`，递增驱动世代使在途会话无损完成而新拉起子进程立即继承刷新后的 `PATH` 与 `AURIGA_RELOAD_ENV_VER=v2`；④ `harness_config_remove` 真实移除声明式集成（`removed: true`），默认未装配端口兜底返回 `CapabilityUnsupported`；日志零出现 `AURIGA_RELOAD_SECRET_SENTINEL`，停机后进程归零。

### SESS-039 URL 模式 `LocalOwnerOnly` 权鉴、宿主内存 URL 零落库与只读 `DiagnosticNotice` 全链路闭环

- 用例级别：L3/L4/L5
- 操作步骤：运行 `cargo test -p auriga-node --locked`、`cargo test -p auriga-transcript-store --locked` 与 `cargo test -p auriga-node --test elicitation_barrier_e2e --all-features --locked`：① 分别以 `RemoteClient`、`LocalAdmin`、`RemoteNotifier`、`LocalOwner` 对 `ElicitationMode::Url` 待决卡片调用 `elicitation_open_url` 与 `elicitation_respond`（覆盖未装配端口兜底与装配受控 `ExternalBrowserPort` 桩场景）；② 全量扫描宿主落盘文本日志、`Debug`、`control.db`、`transcript.db`（兼查 Schema 版本维持基线 v6）、远程流事件与历史分页输出检索 OAuth 私密查询哨兵；③ 触发未知反向请求与拦截危险 URL 检查在线 `TimelineDelta`、`AttentionTracker` 待处理计数及重启后 `session_history_page` 回读，并核对 Tauri `capabilities/main.json` 权限未放宽。
- 预期结果：① 非 `LocalOwner`（`RemoteClient`、`LocalAdmin`、`RemoteNotifier`）调用 `elicitation_open_url` 或 `mode: "url"` 裁决一律返 `Unauthorized` 且不消费未决卡片；未装配浏览器端口 `LocalOwner` 返 `CapabilityUnsupported`，装配端口下仅 `LocalOwner` 打开浏览器推 `browserOpened: true` 并完成或取消卡片；② OAuth 私密查询哨兵在日志、数据库、流广播与历史分页中出现次数严格等于 `0`；③ 两类只读 `DiagnosticNotice` 零污染 `AttentionTracker` 提醒数，于 `transcript.db` 基线 v6 跨重启无损还原，权限白名单未放宽。

### SESS-040 扩展会话与轮次选项的控制面安全/能力强校验、`Observed vs Override` 默认值剥离及零覆写闭环

- 用例级别：L2/L3/L5
- 操作步骤：在 `crates/node`（`cargo test -p auriga-node --locked`）与 `crates/node` 跨进程测试（真实 `HeadlessHost`、`SqliteControlStore` 与 `mock_acp_harness` / `mock_codex_app_server`）执行三组验证：① **物理上限、语法、保留键、作用域与能力强校验**：围绕 `domain::session_config` 与 `session_create` / `session_config_update` / `session_prompt` / `external_session_prompt` 测试——(a) 物理边界：`32` 条目合法边界与 `33` 条目超限（`SESSION_OPTIONS_MAX_ENTRIES = 32`）；键长 `1..=64` 字节边界与 `65` 字节（含多字节 UTF-8 边界）、空键、纯空白、含非法字符或首尾空白；值 `1..=512` 字节边界与 `513` 字节、纯空白与含控制字符（`\n`、`\r`、`\0`、`\x1b`）；(b) 保留键防冲突：分别传入 `"model"`、`"permissionMode"`、`"permission_mode"`、`"effort"` 碰撞；(c) 能力与作用域对齐：在携带声明式 `option_descriptors`（分别含 `Session`、`Turn`、`Unknown` 作用域与带候选 `choices` / 自由文本）及空 `option_descriptors` 的能力快照下，提交未声明键、作用域为 `Unknown` 的键、作用域错放（将 `Turn` 键放入 `sessionOptions` 或 `Session` 键放入 `turnOptions`）、候选项 `choices` 非空时的越界值，以及合法声明键值对（含合法首尾空白归一化与透传验证）；② **默认值剥离与常规回合/恢复零覆写**：在声明某 `Session` 选项 `defaultValue: Some("balanced")` 的可控 `FakeHarnessPort` 场景下，于 `session_create` 传入 `{ key: "balanced" }` 与不传该键两种建连，并执行连续多轮普通 `session_prompt`、缩时空闲卸载及 `resume_session` 恢复（核查 `SessionConfigSnapshot` 中 `pending_override_session_options` / `observed_session_options` / `effective_session_options` 状态迁移）；③ **跨进程真实驱动兜底拦截**：通过 `HeadlessHost` 向标准 ACP 与 Codex 会话提交非空 `sessionOptions` 或 `turnOptions`。
- 预期结果：① 超 `32` 项、键值字节超限、空/控制字符/非法键字符、四大保留键碰撞、错配作用域与候选项越界一律前置返回 `InvalidRequest`（绝不送入 `SessionActor` 或下行句柄）；未声明键与 `Unknown` 作用域键一律前置返回 `CapabilityUnsupported`；合法已声明扩展选项精确归一化并分别进入 `SessionOptionPatch.session_options` 与 `TurnPromptOptions.turn_options`；② `session_create` 传入等于 `defaultValue` 的扩展选项被剥离为空（零隐式覆写），常规建连、连续多轮提示与 `resume` 恢复全程维持未改扩展选项零下行下发与零回环；③ 跨进程真实 ACP 与 Codex 均严格拒收未声明扩展选项返回 `CapabilityUnsupported` 并保持原有正常会话不受污染。

### SESS-041 `SessionActor` 消费 `SessionConfigApplyError.applied_patch` 部分成功同步与 `SessionsSummary` 广播防撕裂

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/node`（可控 `FakeHarnessPort`）与 `crates/node` 跨进程集成测试（真实 `HeadlessHost` + `SqliteControlStore` + `mock_acp_harness` + 独立 `InProcessProtocolClient`）中执行：① 通过 `LocalOwner` 连接创建并唤醒一个支持多权限模式（如 `"default"` -> `"edit"`）与模型的活跃 ACP 会话（记录初始 `observed_model = "m-init"`、`observed_permission_mode = "default"`），并挂接第二条观察连接订阅 `WatchTopic::SessionsSummary`；② 发起单次 `CommandPayload::SessionConfigUpdate` 同时传入可成功的 `permissionMode: Some("edit")` 与会被底层 `mock_acp_harness` 拒绝失败的 `model: Some("rejected-model")`（或另测空 `applied_patch` 的全失败对照）；③ 在收到 `CommandOutcome::Err` 后，分别检视主连接与观察连接收到的实时 `SessionsSummary` 广播、调用 `session_list` 查询控制库持久化快照，并执行缩时空闲卸载或重启后再次执行 `resume` 与 `session_list`（核查后续回合不回环且状态始终与底层子进程真实状态一致），最后停机清理全部进程树与临时目录。
- 预期结果：① `session_config_update` 向调用方精确返回 `CommandOutcome::Err`（绝不将局部失败伪报为成功）；② 尽管整体命令返回错误，因 `SessionConfigApplyError.applied_patch` 准确携带 `permission_mode: Some("edit")`，`SessionActor` 立即将内存快照、控制面持久化记录与 `SessionsSummary` 实时广播同步推进为 `permissionMode: "edit"` 而 `model` 保持 `"m-init"`，消除控制面/前端与底层 ACP 进程的状态撕裂；③ 全失败（空 `applied_patch`）对照组保持原模型与原模式不变；重启或 `resume` 后 `session_list` 状态与底层真实状态保持一致且不触发额外覆写回环。

### SESS-042 一个根的快照读取不阻塞其他根

- 用例级别：L5
- 操作步骤：使 A、C 处于已登记且已卸载状态，B 已驻留并有驱动确认接收的在途回合。仅阻塞 A 的 `recovery_state`。确认 A 到达后，调用 B 的 `ensure_session_ready`、`subscribe_session` 和 `cancel_session`，同时恢复 C。记录各操作结果和驱动收到的取消目标，再放行 A。
- 预期结果：放行前 B 就绪、订阅建立、取消成功，驱动仅收到一次针对 B 当前运行的取消，C 完成独立读取并可用。此时 A 的读仍在途，未发布或计入活跃数。放行后 A 也恢复成功。仅能读取缓存摘要不能证明 B 可用。

### SESS-043 同根共用一次恢复，等待者可独立取消

- 用例级别：L5
- 操作步骤：暂停首个请求的控制记录读取，确认同根另两个就绪或订阅请求已登记。分别测试全部保留、取消首个后放行、取消所有请求并在旧读返回前重新请求。每次取消均等待对应任务退出。第三组先完成新轮，再返回旧数据。
- 预期结果：前两组每轮只读一份控制记录、一份快照并发布一次，保留的请求全部成功且指向同一实例。第三组最后一人离开即释放预留，新轮独立成功，旧轮零发布且不清除新实例。最终均无挂起等待者，活动实例仅一个。

### SESS-044 同轮共享控制库错误，快照不可用仍按原规则恢复

- 用例级别：L5
- 操作步骤：在同根多个请求加入后，分别让本轮控制记录读取返回不存在和存储不可用。恢复正常记录后立即重试。另用有效记录配合 `SnapshotRecoveryState::unavailable()`，并以带干净水位、仅锚点读取失败的会话作对照。
- 预期结果：两组控制库失败各只读取一次，所有当轮请求分别得到 `InvalidRequest` 和 `InternalUnavailable`，未发布执行体或摘要，重试可成功。快照不可用时分配新代际，从零水位开始。仅锚点读取失败时续接干净水位，未加载的原生锚点不可用于回退。

### SESS-045 新建与派生的目标根在初始化完成前不可用

- 用例级别：L5
- 操作步骤：分别暂停新建与派生目标的装配，在记录可读时查就绪、订阅和发输入。覆盖正常放行、取消、已有记录冲突及失效补偿。暂停补偿删除，分别保留或取消创建方并尝试同根恢复。另设容量 1，源已建连。暂停目标发布后的创建方收尾，令目标实际建连触发源淘汰并阻塞关闭回执。卸载并重建目标，订阅新实例，放行迟到收尾并发输入。另在装配期间归档显式模型目标并清理配置，解除归档后与未归档组对照首轮。
- 预期结果：装配及补偿中目标不可访问，无旁路发布、输入、摘要或活跃增量。成功仅发布一次，源记录保留。冲突不误删，失效仅补偿本次记录及工作树，取消不遗留预留，删除后无实例且就绪失败。仅发布目标不挤出源。迟到收尾仍返回首次发布的 ID 和代际，不删除目标记录或工作树。重建后的实例、代际及订阅有效，首次输入成功后仅新绑定占一份。归档组无旧模型缓存、展示或下发，摘要采用驱动默认值，未归档组保留选择。

### SESS-046 硬删和工作区清理结束后拒绝旧恢复

- 用例级别：L5
- 操作步骤：在目标快照读取已进入后，分别执行硬删和匹配规范路径的工作区清理，待守卫释放后才返回旧数据。清理另测路径尚未绑定时的两种顺序，先登记清理再发起恢复，或先暂停工作区记录读取再登记清理，均在路径返回前结束清理。清理期间并发恢复另一工作区的根。复跑 `sess_018` 在线硬删回归。
- 预期结果：命中删除或清理的旧请求均返回 `InvalidRequest`，旧结果不能发布、恢复实时摘要、触发驱动绑定或增加活跃数。另一工作区正常恢复。已在线会话硬删仍向订阅者发送 `Deleted` 终态。

### SESS-047 卸载重建隔离旧恢复、退出中的实例与归档前的覆写

- 用例级别：L5
- 操作步骤：暂停冷恢复，卸载并按不同干净水位订阅重建，返回旧读后发输入。另对有待刷数据的实例在标记退出与发送关闭之间取消卸载，再请求恢复，阻塞驱动关闭并检查读取和发布。容量 2 时让 A、B 实际建连，保持空闲 B 的订阅，暂停 A 的关闭，令 C 建连后才放行 A。另分别阻塞已读未归档记录的冷配置更新和已建连的模型设置成功应答，待归档清理登记后放行。解除归档、卸载重建并输入，同未归档对照比较配置调用。
- 预期结果：旧读返回 `InvalidRequest`，不能改新实例、摘要或订阅。只读重建不占热名额，输入后仅有新绑定，首事件和轮次接最新水位。取消后后继请求推进关闭且仅关闭一次，刷出并退出前同根无新读或发布。A 退出中已释放名额，B、C 各占一份，B 订阅仍能收帧。旧冷更新返回 `InvalidRequest`，热更新确实成功后仍清除旧覆写。恢复实收默认模型且不回发旧配置，未归档组只重放显式模型。

### SESS-048 停机唤醒等待者并排空正在退出的实例

- 用例级别：L5
- 操作步骤：让多个请求等待 A 的受阻快照读，B 已驻留，C 正处于卸载且驱动尚未关闭。调用 `shutdown_all`，确认已关闭准入后再请求恢复。记录 A 各请求返回与 C 退出、停机完成的顺序，放行 C，最后放行 A 的旧读取并再次请求恢复。
- 预期结果：A 的在途请求无需等待快照放行即收到 `InternalUnavailable`，停机开始后的恢复也收到同类错误。停机等待 B、C 排空退出，既有待决审批按原规则关闭。迟到读取和后续请求均不能发布，最终活跃数为零且无实时摘要或遗留等待者。

### SESS-049 干净水位续接、主子交错与首次有效裁决

- 用例级别：L5
- 操作步骤：预置无写入缺口的干净代际 G、非零末事件序号 N、下一轮索引 T 和原生轮次锚点。并发唤醒同根并订阅，发两个输入，保持首轮运行并交错注入主会话和子会话事件、子会话审批。先提交不存在的选项，再对同一审批并发提交两个有效裁决，驱动确认收妥。完成两轮，核对快照写入、驱动调用、审批卡与审计，并通过支持回退的驱动验证旧锚点映射。
- 预期结果：主动回退前始终沿用 G，写入端首个新事件为 N+1，后续按同一序列递增。第二个输入在第一轮完结后才派发，两轮索引依次为 T、T+1。旧锚点精确命中原生轮次。主子事件共用唯一根邮箱，审批无需另查子会话路由。无效选项不消费审批，随后仅一个有效裁决生效，另一个被拒绝，仅一次下行应答和一条最终审计，审批卡及审计的子会话 ID 一致。

### SESS-050 控制面准入、依赖和 Harness 实际线缆回归

- 用例级别：L3/L5/L6
- 操作步骤：核对控制面全套中的分层、信任、`sess_002`、`sess_003` 和审批用例。运行 `cargo test -p auriga-node --locked --test workspace_dependency_rules --test harness_governance_rules`。用 `cargo test -p auriga-node --locked --no-run --test mock_acp_harness --test mock_codex_app_server` 构建同提交协议替身，再运行 `cargo test -p auriga-node --locked --test harness_governance_d1_d11_e2e -- d1_plugin_routing d2_d3_ d4_d5_d7_ --test-threads=1` 与 `cargo test -p auriga-node --locked --test standard_acp_interop acp_resume_and_load_refresh_observed_without_loopback_override`。检查协议客户端经宿主、控制面和真实驱动发往子进程的启动实参与线缆 JSON。
- 预期结果：准入、依赖和治理检查通过，未授权请求不能进入会话邮箱。默认 Codex 仅带 `app-server --stdio`，声明式 ACP 逐项保留显式参数，无额外调优标志。常规 `thread/start`、`turn/start` 的未改项为 `null` 或省略，显式修改仅影响对应维度。`thread/resume` 后的观测值不会成为下轮覆写，ACP 的 `session/resume` 及降级到 `session/load` 两条路径均实际执行，观测值更新且后续不回发 `session/set_model` 或 `session/set_mode`。共享守护的淘汰与独立进程的卸载保持原有边界。

### SESS-051 首读和首帧发送之间的唯一一次更新

- 用例级别：L5
- 操作步骤：为已授权连接分别订阅 `HostStatus`、`PairedDevices`、`SessionsSummary`。在首次读到旧值但首帧尚未完成入队时暂停，分别改变一次可见宿主状态、设备清单或会话标题。确认变化已通知，再放行首帧。另在首次摘要读取尚未返回时注入一次变化。各组均禁止补写或额外唤醒。
- 预期结果：每组首帧修订号为 1。首帧仍为旧值时，无需下一次事件即收到修订号 2 的最新完整状态。首帧已含新值时不重复推送。旧实现可因错过唯一通知而失败。

### SESS-052 慢端追上最新状态，取消与撤销切断待发帧

- 用例级别：L5
- 操作步骤：两个连接各自订阅摘要，堵住其中一个的发送通道，连续改变状态，再恢复消费。独立分组在等待发送容量期间取消订阅或连接、撤销远端设备，再释放容量。对照 `sess_008_device_revocation_repairing_and_lagged_sweep_send_goodbye`。
- 预期结果：正常端独立前进，慢端可合并中间状态，恢复后最终内容一致。每个订阅从 1 开始，仅内容变化时逐次加 1。取消或失权后未入队的更新不得再入队，任务可退出，其他有效连接仍可用。

### SESS-053 多观察者共享基础查询及分主题计量

- 用例级别：L5
- 操作步骤：准备多工作区、同时间戳和已归档记录，分别计数 `list_sessions` 与 `list_workspaces`。并发发起多个同可见范围的摘要订阅和默认列表请求，再重复读取含归档列表。分别触发设备、网关和可见会话变化，按阶段核对主题唤醒、查询增量、帧数及完整 `WatchUpdate` 的 JSON 字节数。
- 预期结果：稳定版本内每种筛选各读两表一次，默认列表与摘要共享。设备、网关事件不唤醒摘要、不增加会话查询和摘要字节。会话变更后同筛选只补读一组，设备清单不受会话事件唤醒。各观察者仍收到自己的完整帧，记录非零字节及总量。排序为更新时间降序、同时间按 ID 升序，路径与工作区匹配，默认排除归档。

### SESS-054 内存与 SQLite 目录失效及读取失败恢复

- 用例级别：L5
- 操作步骤：对内存库和临时 SQLite 库依次登记工作区、创建、改名、绑定原生 ID、归档、清理工作树和硬删，核对写前后版本和读回值。在受控存储中另测读取中途版本改变、读表失败后恢复、无版本适配器，写后重新请求列表。
- 预期结果：影响目录的写入使旧版本失效，写后新读反映当前记录、顺序和筛选结果。并发跨版本读取不能作为新版复用。失败明确返回错误，恢复后重读成功，无版本时逐次查库。

### SESS-055 缓存命中时仍应用实时状态和连接授权

- 用例级别：L5
- 操作步骤：预热后保持目录版本不变，修改内存运行态或配置，比较列表和摘要。对照同驱动多会话的实时能力、保留能力及默认能力读取次数，核对驱动启动计数。由 `LocalAdmin` 和 `RemoteNotifier` 尝试读取列表、订阅摘要。结合现有 `sess_002`、`sess_009` 和 `sess_041` 回归。
- 预期结果：动态字段随当前状态更新，不重查两表。能力依实时、保留、驱动默认顺序生效，每次构建只对缺失的驱动各查一次默认值，查询和订阅启动驱动次数为零。越权命令与订阅均返回 `Unauthorized`，无会话数据。

### SESS-056 本机管道与加密 WebSocket 跨端核验

- 用例级别：L6
- 操作步骤：启动带真实 SQLite 的 `HeadlessHost`。本机经系统管道或套接字、已配对远端经验证宿主公钥的回环 WSS 完成 `Hello`，核对 `Welcome` 授权。用限内数据订阅摘要，由另一端更新会话，比较收到的状态与列表。断开观察端后重连重订，最后撤销远端设备并再次更新。
- 预期结果：实际通道收到可解码完整首帧和更新，订阅号正确，修订号从 1 递增，最新会话与授权列表一致。重订首帧修订号重新为 1，内容为最新状态。撤销后远端连接终止，无法获得撤销后的更新，本机仍可读取。样本帧不超过 256 KiB，不依赖截断或调高上限。

### SESS-057 相同能力清单下的创建与冷态更新

- 用例级别：L3/L4
- 操作步骤：让端口对同一份空权限清单分别声明待建连、已确认空和静态权威。改变驱动名称、轨道、审批与提问开关、模型及其默认值，重复提交 `" plan "`、空白模式、合法自定义模型、含控制字符的模型。另用已知 `[plan, edit]` 提交越界值。分别在创建和未唤醒会话的 `session_config_update` 中把合法模式与未声明的 `sessionOptions` 键一同提交，再单独更新合法模式，覆盖显式切回默认值。核对控制面校验与唤醒分支。
- 预期结果：创建均不启动驱动。待建连只登记裁剪后的模式，已确认空及静态空返回 `CapabilityUnsupported`，已知越界、空白模式及非法模型返回 `InvalidRequest`，合法自定义模型不受名单限制。未声明键两处都先返回 `CapabilityUnsupported`，不建工作树、不新增会话、不唤醒、不改原配置。冷态合法更新按当前范围复核，需建连时只打开一次并只应用一次，显式切回默认仍生效。控制面依据端口给出的权限来源裁决，名称、轨道、审批位及列表形状不决定发现阶段。

### SESS-058 仅在新建时返回候选的驱动应用已保存模式

- 用例级别：L5
- 操作步骤：在 `driver_model_permission_switch` 中用 `mock_acp_harness` 的 `agy` 配置，关闭握手候选，仅由 `session/new` 报告含 `plan` 和 `edit` 的枚举及当前值 `edit`。预置临时 `harness-config.json` 的 `defaultPermissionMode` 为 `plan`，连续两次 `harness_config_list`，由协议客户端把读取值显式传给 `session_create.permissionMode`。对照首次唤醒前后快照、`SessionsSummary` 和两轮普通提示的记录。分别用全新宿主重测保存值为 `edit` 和未传权限请求。
- 预期结果：两次查询共一次中立目录 `initialize`，审批可用而模式清单仍空，探针退出。创建成功，进程和请求计数不增加。唤醒后同一进程按顺序收到 `initialize`、`session/new`，仅非默认组在首个 `session/prompt` 前收到一次 `session/set_mode`，其 `sessionId` 对应本次新建，`modeId` 为 `plan`。另外两组模式设置为零，三组模型设置均为零。两轮提示均完成，摘要分别显示 `plan`、`edit`、`edit`，待下发权限清空。

### SESS-059 首次复核失败回收与同范围再次创建

- 用例级别：L4/L5
- 操作步骤：用独立动态端口及跨进程对端覆盖已登记 `plan` 后新建成功但本连接无模式、只有 `edit`、包含 `plan` 但设置返回 `-32601` 三组。通过首轮提示唤醒，比较失败前后的原生绑定、时间线、下行请求和句柄。前两组紧接着在同驱动、同世代、同规范路径的等效写法下用新请求标识重建，再对照不传模式的创建。回归 `sess_034` 的修正重试。
- 预期结果：三组依次返回 `CapabilityUnsupported`、`InvalidRequest`、`CapabilityUnsupported`。设置请求分别为零、零、一次，无提示下行。新句柄关闭，进程退出，保留已登记的逻辑会话，不绑定原生标识、不写失败回合。前两组再次创建在登记前直接返回各自原错误，新增会话和进程均为零。不带模式仍可创建，越界修正后可正常执行。

### SESS-060 缺少本连接快照时拒绝借用目录与历史

- 用例级别：L4
- 操作步骤：令动态端口的目录和历史连接都含目标模式，分别在创建时待建连、同范围已知支持两种条件下请求非默认模式。让可提前消费配置的启动替身记录实参，返回 `opened.session_capabilities = None`，即使 `initial_permission_mode` 恰好等于请求值。另测本次快照明确排除所选模式。对照仅实现原有能力查询、无打开快照的静态端口。
- 预期结果：动态请求不随启动参数提前生效。缺快照返回 `CapabilityUnsupported`，本次非空枚举越界返回 `InvalidRequest`。均关闭新句柄，不调用设置和提示，不产生原生绑定或失败回合。缺失快照也不形成已确认空结论。静态端口可按自身声明接受合法模式，启动已应用时零重复设置。

### SESS-061 工作区、新工作树与配置世代分别取证

- 用例级别：L4/L5
- 操作步骤：固定驱动和世代，在 A 成功新建并确认无模式，在 B 确认支持 `plan` 且默认 `edit`，再向两边请求 `plan`。另以 B 的默认项 `edit` 在首次使用的 C 请求，令 C 支持但默认不同。对照同路径不同驱动和从 A 创建的全新工作树。让中立探针、恢复或加载响应与工作区新建结果相反。用 `harness_reload_env` 或命令变更换代，测试旧代新建结果在新代记录相反结论后才返回。用分代缓存单测控制写入顺序，配合跨进程核对实际创建。
- 预期结果：A 前置拒绝，B 接受并在建连时复核，C 不会因目录默认值丢失请求，确认后下发一次。新驱动和新工作树不继承 A 的拒绝，按各自实际连接判定。探针、恢复、加载、失败建连都不能替换新建结论。换代后旧范围不再生效，旧代迟到结果不能覆盖新代，新代同范围后续请求按新结论裁决。无需追加工作区探针。

### SESS-062 双轨启动、恢复、取消和客户端契约回归

- 用例级别：L3/L5
- 操作步骤：运行 `driver_model_permission_switch` 的 `acp_057`、`acp_058`、`acp_061`，`agy_acp_guardrails` 的 `acp_031`，`harness_governance_d1_d11_e2e` 的 `d2_d3`，`standard_acp_interop` 的 `acp_resume_and_load` 和 `codex_app_server_interop` 的 `issue_426`。在探测挂起时取消宿主。核对契约库往返、TypeScript 与 JSON Schema 漂移检查，以及未修改配置的新建、常规两轮和恢复后首轮实收报文。
- 预期结果：探测单飞、停机取消回收、目录保留候选及本连接隔离分别成立。启动只含必要入口和用户参数，无额外模型、权限标志或环境覆写。默认 `session/new` 与 `thread/start` 仅带必要工作区等字段，常规 `session/prompt`、`turn/start` 未改模型、权限、推理强度及工作区省略或为 `null`。`session/resume`、`session/load`、`thread/resume` 的新观测值只更新展示，后续无配置回传、额外设置请求或历史回灌。线上 `HarnessCapabilities` 与生成契约不新增发现字段，旧样本仍可读取。

### SESS-063 满容量下浏览与首次输入分段计量

- 用例级别：L5
- 操作步骤：预置有原生 ID 的已卸载根 X，记录干净代际 G、末事件序号 N 和下一轮 T。同驱动依次建连并完成 A 至 H。重复订阅 X、查看 A、查摘要、回放和退订，另测断连。保留一个 X 订阅，在首次输入的恢复应答前暂停，放行并再发一轮。复跑 SESS-049 的主子交错与审批归属。
- 预期结果：每次浏览和离开均无原生调用，热序列保持 A 至 H，重复订阅共享同根。恢复未成功前无注销，成功后仅 A 关闭，X 仅一次原生恢复、仅占一份，复用不重建。原订阅从 G、N+1、T 续接，无虚假重置或滞后。下一轮为 T+1，主子定序和首次有效审批归属不变。

### SESS-064 只读订阅有界驻留与最后一个接收端退出

- 用例级别：L5
- 操作步骤：禁用定时卸载。单连接订阅 16 个不同冷根后再订第 17 个，退订后重试。两端共享同根，单独移出接收端并先后断开。分别制造恢复到挂接期间取消、回复被丢弃、游标落后无法挂接。用屏障交换最后退订与新订阅或首次输入的先后，另对照刚创建、已建连的根。
- 预期结果：超限明确拒绝且不新建执行体，释放后可订。任一有效接收端或在途挂接仍在时不能误收，最后离开或挂接失败后无需新命令即回收纯只读实例、摘要和等待者，反复操作回到基线。落后者收到 `StreamLagged`。并发新请求可在原实例执行或关闭后重建，无双实例或重复下发。退订不误卸载创建者或已建连根。

### SESS-065 安装失败、断线换代和退出按绑定归属释放

- 用例级别：L5
- 操作步骤：满额时分别注入新建或恢复失败、能力复核失败、配置同步失败和原生 ID 写入失败。对照已安装后驱动拒绝输入。分别以失败事件、事件流结束使绑定失效，同实例重连或卸载重建后再送达旧清理。对冷热根执行普通归档，另测关闭、硬删、工作树排空和停机。
- 预期结果：安装前失败保持原错误、原顺序和容量，已打开的失败句柄仅补偿一次，无静默新建或重发。安装后拒绝不重复派发，存活绑定仍计一份。失效释放原名额，重连仅一份且可续聊，旧清理不注销新路由。普通归档不建连，原绑定和订阅保留。其余退出后目标无残留绑定或独占任务，硬删保留在线删除通知，停机全部归零。

### SESS-066 受保护候选、并发超限和原生活动重排

- 用例级别：L5
- 操作步骤：分别让最早绑定受运行、排队输入、待审批或待提问保护，再触发超限。另使全部候选受保护，再解除保护且不新建。暂停候选确认，分别插入原生请求、回合事件、有效交互、换代或另一释放。并发安装两条新绑定，阻塞其中一次关闭，同时在另一驱动操作。
- 预期结果：逐项保护生效，仅按当前原生活动顺序回收最老可淘汰者。全部受保护时允许暂时超额，无轮询或强杀，条件解除即重新裁决。活动刷新但不重复计数，旧候选失效时重选，已不超限时不再注销。并发只回收实际超额份数，每份至多一次，慢关闭不阻塞健康根，驱动间额度和顺序独立。

### SESS-067 宿主分段实收报文与短期操作租约

- 用例级别：L5/L6
- 操作步骤：按 SESS-050 构建同提交替身并运行双驱动线缆回归。复用 SESS-036 两次淘汰后的满额守护，分段重订冷 s1、查看最早空闲 s3、退订或断连，最后再订 s1 并输入。通过同连接已处理请求、退订回执或连接退出隔开各段，逐段比对原生线程 ID、报文顺序和进程。另在短期操作与淘汰重叠时核对路由及租约，复跑 `daemon_op_lease_blocks_premature_drain_and_wakes_without_lost_wakeup`，续聊健康根。
- 预期结果：浏览各段均无新增原生请求。首次输入仅一次 `thread/resume` 指向 s1 原线程及工作目录，恢复成功后才仅向 s3 发一次只含 `threadId` 的 `thread/unsubscribe`。健康根复用原进程和路由，租约不改热序或额外触发注销，释放后可排空。默认 Codex 仅 `app-server --stdio`，ACP 仅入口和显式参数，无暗加环境。常规 `thread/start`、`session/new` 除建态工作目录外未改项省略或为 `null`。`turn/start`、`session/prompt` 不覆写未改的模型、权限、沙箱、推理强度和目录。`thread/resume`、`session/resume` 和 `session/load` 均实测，观测值不回传，无多余配置请求、历史回灌或额外重启。

### SESS-068 在线复用、未知证据与原驱动归属

- 用例级别：L5/L6
- 操作步骤：以无恢复能力的工具首次发送并在线续聊，间隔客户端掉线、退订及重订阅。对照普通归档前后的绑定。分别经定时卸载、主动释放原生资源、工具崩溃、宿主重启再直接输入或先读历史再输入。交叉使用旧端缺字段、冷态 false、异工作区过期缓存与本次相反握手，另设归属不明的原生 ID。
- 预期结果：无原生上下文才首次新建，在线复用同一句柄，客户端退出或普通归档不等同释放。两类进程浏览均无原生调用。旧字段缺失或占位不能判定已结束，执行按原驱动当前证据进入 SESS-069 或 SESS-070。归属不明先拒绝，不启动候选驱动。

### SESS-069 原生方法选择与恢复后零覆写

- 用例级别：L5/L6
- 操作步骤：同配置世代逐连接切换 ACP 仅 resume、仅 load、两者都有、均无及 v2 空 session 的协商样本。让优先方法成功、明确方法不支持、后备方法也不支持，另测仅有的方法不支持。Codex 走原线程恢复。让成功应答改变观测值，分未改配置和单项显式修改组续聊，核对启动实参、环境差异与完整线缆 JSON。
- 预期结果：仅调用已声明方法，双支持优先 resume，仅其明确不支持且声明 load 时再调用 load 一次。明确均无时零恢复调用，方法耗尽按 SESS-070 处理。Codex 仅走原 thread/resume。原 ID 与工作目录正确。公共 ACP 替身无参数，Codex 仅 `app-server --stdio`，无暗改环境。session/new、thread/start、session/resume、session/load、thread/resume、session/prompt 和 turn/start 除协议必需字段和显式差量外未改项省略或为 null。模型、权限、沙箱、推理强度等观测不回传，无额外设置请求、历史或摘要回灌。成功后仅发送本次输入一次。

### SESS-070 恢复失败分类、附件与主动重试

- 用例级别：L5/L6
- 操作步骤：普通发言、外部发言及仅恢复入口分别注入方法耗尽、超时、断连、鉴权、条款和额度错误。并发对照握手、更新排空、配置及阶段未知入口返回相同 CapabilityUnsupported，覆盖冷态能力刷新。错误携合成敏感标记。直接发言携临时附件，比较前后历史、水位、原 ID、脏标、附件归属、外部登记及线缆计数。首个失败回执后核对未主动请求时的调用计数，再于幂等窗口内以同键同载荷主动重试，对比确定性失败与 InternalUnavailable 的恢复次数。最后解除暂时故障，以新键主动重试。
- 预期结果：仅确证无可用恢复方法时返回 CapabilityUnsupported 和「当前工具不支持会话恢复，原会话已结束。请新建会话继续使用，历史记录仍可查看。」超时、断连保留实际类别并提示本次恢复失败可重试。HarnessAuthRequired、HarnessTosRestricted、HarnessQuotaExhausted 分别提示登录、服务限制、额度或速率限制。无关错误不宣告结束，无跨请求串话或敏感标记泄漏。失败不自动换方法、换轨、新建、发言或重试，旧历史可读，原 ID 和干净水位不变，不标脏、不认领附件、不写新轮次，外部新登记按原规则回滚。确定性失败在幂等窗口内同键同载荷复用回执，不重复执行。InternalUnavailable 不缓存，首个请求结束后用户以同键主动重试可再次尝试恢复，未收到新请求时零自动重试。解除故障后主动重试可恢复原会话。

### SESS-071 取消、迟到清理与已发送回合中断

- 用例级别：L5/L6
- 操作步骤：在候选打开和安装间触发受管取消或停机，交错旧绑定退出与同根重连。另组让对端收到输入后断流，保留排队输入，核对终态与兄弟路由。用脏水位重启并以旧游标重订，随后主动输入。
- 预期结果：未安装候选关闭，失败不挤占名额，旧清理只释放自身，新连接只占一位。关闭、硬删除及停机不遗留相关任务。已发回合报告中断，结果未知时不声称未发送，不自动重发，待排空输入按既有失败规则逐条终结。健康兄弟可继续使用。需换代时收到 StreamReset，无历史注入或重复派发。

### WGIT-007 首次归属证据与重启残留

- 用例级别：L5
- 操作步骤：在 workspace 测试中先确认派生目标不存在，在 worktree add 替身启动后用屏障让另一进程抢建同名无 .git 目录并写入哨兵，再让 add 非零退出。另用两个真实仓库及多个工作树逐项破坏目标 .git、管理目录回指、公共目录、仓库哈希布局或登记路径，交叉伪造指向另一仓库。令 list 失败、超限或给出不完整记录，模拟权限与 I/O 错误。重启后对同名残留重试，另在未完成绑定下移除夹具目标目录但保留 Git 登记，分别让登记可见或查询失败。
- 预期结果：add 返回结构化失败且抢建目录与哨兵原样保留，不得按创建前路径判断归属。仅控制面已标记清理完成可幂等。未完成绑定即使目录消失也不能在登记残存或无法查询时报告成功。其余缺证时均脱敏失败，无 remove、递归删除或 prune，无清理完成标记，哨兵和旁树登记不变。旧进程的证明不能跨次使用。

### WGIT-008 同次解绑与对象替换

- 用例级别：L5
- 操作步骤：在 workspace 测试用屏障停于首次完整验证后、重试间隙及残留删除前。分别模拟 Git 成功留残、占用导致部分解绑、只失指针、只失登记、复查失败、持续占用和非瞬时错误。用真实重命名替换目标或祖先为同名新目录、符号链接或 Windows 目录连接，另保留原对象作对照。按 PLAT-023 设置同仓已移走且未锁的失联旁树，保留真实 Git 目标 remove 成功对照，记录物理身份、重试时钟、删除与复查次序。解绑后调换父目录、目标或名称，尝试复用单次授权。在多个子项连续注入占用，并在删除返回后重建同名目标。
- 预期结果：仅同次原对象、祖先未变、指针确实消失且完整列举证实解绑才清残留，不跟随链接。同次授权只绑定原父目录、目标身份及名称，不能复用或清扫历史残留。平台只对身份复核通过的文件系统占用重试，跨子项与重试共享遍历和等待预算。workspace 复核 Git 证据，仅仍完整登记且瞬时占用才重试 Git，累计睡眠不超过 4 秒。部分完成或最终复核未证实目标缺失均不得报成功。非瞬时错误立即终止，耗尽、替换或无法证明均失败且不删替代对象、不 prune。成功后只非递归移除空父目录，真实 remove 后仅以 `prune --dry-run` 和完整列举复查。全程不得执行破坏性 prune，旁树登记与原内容摘要不变。

### WGIT-009 控制面绑定、排空和补偿

- 用例级别：L6
- 操作步骤：运行 `cargo test -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test git_worktree_isolation --locked` 和 `cargo test -p auriga-node --locked --lib worktree`。经真实节点与控制面同仓并发新建两个工作树会话并原生派生第三棵，分别写入哨兵，重启核对摘要。试空分支、冲突分支及无权操作。另在建树后令替身驱动 `fork_thread` 失败，分三组保留完整证明并允许真实 Git 移除、先移除指针、保留完整证明但让 Git 替身仅在 worktree remove 时持续受阻至预算耗尽或非零退出且不改磁盘。记录补偿调用、实际目标、返回给调用者的错误、登记及哨兵摘要。Red Check 将回收失败退化为仅返回原派生错误，确认补偿未完成断言失败，恢复后重测。归档和硬删分别组合非受管、cleanupWorktree 关闭、共享兄弟、在途卸载及并发接管。再对两个未清理绑定各删除夹具目录并保留真实 Git 登记，分别请求清理归档与清理硬删，重启后原样重试，覆盖无法查登记。对照控制面已确认清理成功的归档重试。
- 预期结果：三树独立，主仓干净，SessionSummary 的 gitBranch、isWorktree、worktreePath、worktreeCleaned 跨重启准确，Debug 路径脱敏。空名与冲突返回 InvalidRequest。fork_thread 失败后三组均自动发起仅针对本次新建树的补偿。仅证明充分且可移除的对照要求目录与登记零残留。缺证不执行移除，完整证明下受阻或非零失败必须观察到 remove 调用且有界结束。两类失败均保留目标与旁树内容及登记，调用者能区分补偿未完成与单纯派生失败，错误与日志不含路径、正文或 Git 诊断哨兵。无权拒绝，关闭清理或非受管保留，共享清理返回 InvalidRequest。互斥期间不能重建接管，绑定进程和卸载排空后才清理，归档成功才置 worktreeCleaned，硬删除按原合同完成。清理失败及跨重启缺目录但登记残存或不可查均报错，不标完成、不删除绑定或推进硬删，不自动重放不确定写入。仅已确认完成者幂等且不再发起删除。

### IMB-010 探测与真实管道断言

- 用例级别：L5
- 操作步骤：经生产启动器连接记录实际 argv、环境差异和 stdio 帧的受控子进程，并发探测、显式改单维、常规建会话、两轮、恢复和取消。让返回的观测配置与默认值不同，断言实际发出的 JSON。
- 预期结果：Codex 仅 app-server --stdio，initialize 后 initialized，按需 model/list。ACP 仅声明入口与显式 customArgs，探针只 initialize。无额外调优或暗改环境，剥离本机线索。冷启动无风暴，同键单飞缓存，跨节点隔离。thread/start、session/new 仅必需 cwd 与显式项，turn/start 和 session/prompt 未改 model、effort、cwd、sandboxPolicy、approvalPolicy 均省略或 null。thread/resume 用 threadId，session/resume 或仅不支持时 session/load 用 sessionId、绑定 cwd 与必需字段，恢复及下一轮无观测值回传或隐式 set_model、set_mode。

### IMB-011 真机协议与缓存隔离

- 用例级别：L6
- 操作步骤：按 testing/guides/harness-verification.md 分轨用已授权真实 Codex 和标准 ACP，经 Client、Node、驱动至原生 CLI 执行 IMB-010 同组线缆断言。对两个会话并发发起回合，取消其一，恢复另一个后继续输入。
- 预期结果：在实际进程参数和出站帧上逐项满足 IMB-010，默认和恢复后均零覆写，模型列表命中缓存不重复探测，原生上下文延续，无历史回灌、额外提示前缀、切轨或共享守护误杀。分列 resume 和 load 实测，无法观察的线路及展示历史专项实机仍独立记录。

### IMB-016 改名与配置串行执行

- 用例级别：L6
- 操作步骤：经双连接订阅 SessionsSummary，分别以 LocalOwner、授权 RemoteClient、LocalAdmin、RemoteNotifier 操作。试空白或不存在及删除中 ID、空白及缺省标题、控制字符、200 字符及超限、归档改名、空配置、归档配置、未知模型、能力缺失和越界模式。静默期并发同键改名，允许状态更新配置，模拟切换失败、重启重放。
- 预期结果：后两身份 Unauthorized，非法输入 InvalidRequest，不支持维度 CapabilityUnsupported。标题去首尾空白，空值清除，归档不变，改名不启动或恢复驱动。自定义合法模型可用，串行仅发显式维度，失败不脏写。每键写入或切换一次，重放只返 sessionId，订阅修订递增。提醒仅由实时事件清除，回执无摘要、提醒及载荷，错误、日志与 Debug 无标题路径。

### IMB-027 工作树归属及补偿

- 用例级别：L6
- 操作步骤：按 11e02c3b 的 harden-workspace-git 中 host-platform 与 session-execution 增量，在临时真实仓库和非仓库并发建两树、原生分叉、重启。测非法或冲突分支、失败补偿、共享绑定、仅布局、主仓、失联登记、未解绑消失、同次解绑残留、替换及预算耗尽，分别关闭和开启 cleanupWorktree。
- 预期结果：非法分支零进程，冲突明确，归属字段重启保留且脱敏。独立写入不污染主仓。关闭清理保留目录，共享拒绝。只有互斥下排空 Actor 和在途卸载、确认归属后才从主仓移除并核实解绑，完成标记幂等。补偿和残留仅处理同次可证明对象，缺证或失败脱敏报告，保留其他登记。

### CPN-001 节点两入口同源与生产依赖隔离

- 用例级别：L1/L3
- 操作步骤：运行 `cargo build --locked -p auriga-node --lib --bin auri`、`cargo test --locked -p auriga-node --test workspace_dependency_rules --test node_layer_rules`。对照 Cargo 元数据、锁文件、两入口实际装入的模块路径和 `cargo tree --locked -p auriga-node -e normal,features`。检查现行架构、长期套件和 CI 中的执行命令，运行 `npm run check:spec`。
- 预期结果：库与 CLI 编译同一份四层源码，旧控制面成员及依赖消失，现行命令能命中迁移后的测试。网关的生产工作区依赖闭包仅含协议，双库互不依赖且均不依赖 Node，Node 无直接生产 rusqlite 依赖，与 Client 在生产图互不可达。生产构建未启用测试导出。

### CPN-002 四层方向、端口与信任签发编译边界

- 用例级别：L1/L3
- 操作步骤：运行 CPN-001 的分层门禁和 `cargo test --locked -p auriga-node --doc`，核对真实两入口及违规样例。用合法 SDK 消费者和信任模块内部签发作正向对照，再编译模块外构造授权与令牌、复制令牌、普通消费者访问四层以及启用 `test-support` 后调用签发函数的反例，核查失败位置。
- 预期结果：合法路径通过。逆向导入、经别名或重导出绕过端口直达数据库或下行实现均触发门禁。仅 `domain::trust` 可签发 `ConnectionGrant` 与能力令牌，可见性不宽于 `pub(in crate::domain::trust)`。令牌不可 Clone 或 Copy。反例因目标权限或类型约束失败，旧包名无法解析不算有效反例。

### CPN-003 HPKE 摘要加密与测试解密隔离

- 用例级别：L1/L5
- 操作步骤：核对生产依赖和模块扫描结果，运行 `control_layers_enforce_direction_and_crypto_scope`、`trst_008` 及 `cargo test --locked -p auriga-node --test m5_remote_notifier_and_hpke`。对照其他层引用、生产解密与合法加密样例，用测试接收端解密委托设备的通知。
- 预期结果：Node 生产代码仅在 `domain::trust` 校验公钥、`domain::hpke_digest` 加密，违规样例被拒。解密辅助仅由测试编译。受托方收到可验证密文，外层无敏感正文，未受托方不收该摘要，通知角色无会话写权。

### CPN-004 三种控制通道均拒绝跳过首帧握手

- 用例级别：L5/L6
- 操作步骤：执行 `sess_003` 及 Node 通道集成测试。分别打开进程内、Owner IPC、WSS 原始控制连接，在自动握手之前直接发送合法格式的业务命令。每个通道另建新连接，发送合法 Hello 并读 Welcome 后再发权限内请求。以受控时钟验证 5 秒握手超时和主版本不兼容，核对远程声明与账本角色不符的拒绝路径。
- 预期结果：三种通道各自关闭非 Hello 连接，无 Welcome、业务执行或订阅注册。超时、版本不兼容与角色冒用均拒绝。合法连接各完成一次统一握手并可使用授权内能力，远程权限来自账本。

### CPN-005 撤权主动断连与失效授权复核

- 用例级别：L5/L6
- 操作步骤：运行 `m4_remote_gateway_and_tls` 中的 Owner IPC 与 WSS 联合订阅测试及信任回归。保持本机与已配对远程订阅在线，从本机撤销远程设备，不发送新远程请求即等待断连。通过本机再次修改订阅对象，尝试用已撤销设备重新握手。另在受控入口保留旧授权，推进认证代际后发起请求。
- 预期结果：撤权触发 Goodbye 并断开目标长订阅，无撤权后的新内容送达。旧授权复核失败且不触发下行业务，已撤销设备无法重连。本机仍收到更新。

### CPN-006 主子树审批竞争、取消与审计

- 用例级别：L5
- 操作步骤：运行迁移后的 `appr_001`、`appr_002`、`appr_004` 及补充竞争用例。在同一根会话下分别触发主会话和带子会话标识的审批，对每张卡让本机与远程客户端用不同请求 ID 并发提交有效裁决。核对驱动确认、卡片终态与审计。另起待批，在取消、驱动断开及宿主停机后检查迟到裁决。
- 预期结果：每个审批 ID 仅一次应用、一次驱动答复，审计终态与获胜决定一致，主子归属正确且事件由同一根顺序发布。其他请求不能再次生效。未决审批随取消或故障安全关闭，无迟到放行。

### CPN-007 根会话写权限、冷态能力与活跃回合定序

- 用例级别：L5/L6
- 操作步骤：按 SESS-022 执行迁入 Node 的入口及会话测试和 `cargo test --locked -p auriga-node --test codex_app_server_interop`。用 LocalOwner、RemoteClient、LocalAdmin、RemoteNotifier 分别调用带 effort 的 SessionPrompt 与 ExternalSessionPrompt、SessionSteer、SessionFork、SessionReview。冷态切换驱动握手能力后重试 effort、fork、review。无回合和活跃时分别插话，模拟服务先接收再返回 activeTurnNotSteerable 并继续原流。忙碌、有排队输入及空闲时分别派生和审查，核对源与派生快照，分别等待审查完成和在途取消。
- 预期结果：后两角色均获 Unauthorized，下行调用为零。前两角色按握手刷新后的能力裁决。无回合插话被拒，活跃插话直发且 expectedTurnId 等于权威原生回合 ID，拒收仅使该请求返回 InvalidRequest，原流持续至完成。忙碌或排队时不可派生或审查。空闲派生获得独立逻辑与原生会话、独立代际，源时间线与快照不变。审查进入常规回合与看门狗监管，完成和取消均回到空闲。

### IVL-001 控制连接并存与最后注销

- 用例级别：L5
- 操作步骤：通过普通入口和远程预认证入口分别核对授权复核、登记与对端收到 `Welcome` 的顺序。同一核验主体开两条连接，由一端上传，另一端分别认领、显式释放不同样本。另留未认领图，按两种顺序断开。分别在登记后令授权复核失败、欢迎帧发送失败，覆盖仍有同主体连接和只剩本条两种情况。以 HINTG-015 的宿主停机作对照。
  - 在远程授权复核完成与首帧发布之间设置屏障，分别并发撤销、重配对。控制两种先后，直接排空节点内部出站通道至结束，记录首帧、后续帧及注销次数，失效后用旧连接尝试发送命令。
  - **整合**　在 Windows 隔离根完整执行本例所有正反序列，逐项核对 Linux、macOS 目标编译和静态检查，在可执行的隔离客体另作补验。**发布**　在 Linux 和 macOS 原生环境各用独立根按相同顺序完整复验。
- 预期结果：每条连接只握手一次，登记与复核均在欢迎帧可见前完成。并存连接共享有效租约。计数从 2 到 1 不清理，从 1 到 0 才封存并清理本组一次，失败路径不遗留登记或重复注销。普通断开待清理返回后才结束读端。仅宿主停机允许先结束通道，原任务仍等清理及已获提交资格的事务收尾。
  - 成功接入的首帧为唯一的 `Welcome`。若先发出 `Goodbye`，其后不得再发 `Welcome`。失效原因与操作一致，每条已登记连接恰好注销一次，旧授权不再受理命令。
  - 各平台按实际命中、顺序与状态变化独立判断。整合不允许缺少可执行的竞争顺序或以串行代替重叠，客体和交叉检查不得代签原生发布结果。

### IVL-002 临时租约交接、连续重连和倒序清理

- 用例级别：L5
- 操作步骤：用独立执行线程和屏障控制最后注销与下一次同主体暂存。第一组先完成旧清理再暂存。第二组停在旧清理入队前，新连接先完成暂存并查实落盘。第三组让清理与暂存同时在途，分别阻塞先进入写线程的一方，确认另一方已提交给写队列再放行，交换先后。另连续两次归零重连，三批各留不同临时图，第三批另用第一批已主动释放的标识暂存新图，再倒序放行前两批清理。单独重放一次旧清理验证幂等。暂停期间查询登记、让另一主体建连，另测同毫秒操作。
  - **整合**　在 Windows 隔离根完整执行本例所有正反序列，逐项核对 Linux、macOS 目标编译和静态检查，在可执行的隔离客体另作补验。**发布**　在 Linux 和 macOS 原生环境各用独立根按相同顺序完整复验。
- 预期结果：新连接无需等旧通道结束。登记与其他主体建连不被旧清理阻塞。交叠组有两个调用同时在途及写线程串行处理的证据。逐次只回收该次封存的旧临时项，重复处理无新增删除，异主体和正式引用不变。最后一批能正常认领，余下临时项仅在其自身最后断开时回收。排空后无已回收对象的历史清单残留。
  - 各平台按实际命中、顺序与状态变化独立判断。整合不允许缺少可执行的竞争顺序或以串行代替重叠，客体和交叉检查不得代签原生发布结果。

### IVL-003 独立旁路的先行上传与迟到正文

- 用例级别：L5
- 操作步骤：沿 DESK-005、RMTG-004 分测本机旁路和远程 HTTPS。分别在无控制连接时合法上传、首条连接收到欢迎帧后立即上传，随后由同主体认领。在核权后读取正文前拦住旧上传，跨最后断开和重连后放行，另测新组先以相同标识上传不同正文。再在旧上传已进入写入时暂停，待重连后放行。远程另测提交前撤权、重配对与仅通知角色，本机核对无写权及自报其他归属。
  - 另设无同名项的排队组。待旧旁路读完正文、授权与前置检查均通过，将任务停在阻塞执行队列中、尚未送至单写线程时，允许本次旧组清理先执行并完整返回。核对同名行与文件均不存在后放行旧任务，等其返回并排空写线程，再让新组用同一标识暂存不同内容并认领。内存端口在实际写入前作同序对照。
  - 远程 HTTPS 另运行 `cargo test --locked -p auriga-node --all-features --test m4_remote_gateway_and_tls -- sideband::ivl_003_https_replace_same_device_authorization_before_body_commit --exact --test-threads=1`。在隔离测试身份实收 `100 Continue` 后、正文提交前做同设备重配对，保持同一宿主与网关。放行旧正文，新授权复用同一图片标识，继续两批认领、断开、重连和交付。
  - **整合**　在 Windows 隔离根完整执行本例所有正反序列，逐项核对 Linux、macOS 目标编译和静态检查，在可执行的隔离客体另作补验。**发布**　在 Linux 和 macOS 原生环境各用独立根按相同顺序完整复验。
- 预期结果：授权先于读取正文，上传归属取自核验主体。先传后连及欢迎后立即上传均可正常认领一次。读正文前已固定归属，迟到正文不能转入新组或覆盖同标识新内容。旧组在途写入若成功且未转正则由旧组回收。无权或失效授权不产生新租约或引用，过期租约不可认领，拒绝不泄漏内容。旧回执不改变后续有效暂存。
  - 清理先完成的排队组中，旧任务不得成功发布。放行后至新组写入前，旧行、文件及内存租约均不得出现。新组同标识暂存成功，认领和交付仅一次且内容为新图。另在新组先写的对照组核实旧任务不能覆盖新图。
  - 必须命中该例。旧授权被拒且无行、文件或引用，新授权可重新暂存、认领并且只交付一次。控制连接重新授权或仅撤销不能证明这一旁路顺序。
  - 各平台按实际命中、顺序与状态变化独立判断。整合不允许缺少可执行的竞争顺序或以串行代替重叠，客体和交叉检查不得代签原生发布结果。

### IVL-004 迟到释放、批量认领与已获提交资格的事务

- 用例级别：L5
- 操作步骤：对旧连接的释放、普通发言、排队输入、追加及外部接管，分别在异步任务已派发尚未执行、幂等检查、恢复或执行体等待时暂停。清理旧租约后，同主体以原标识合法暂存不同内容，再放行旧操作。另在原组内重复显式释放、用不同主体尝试释放与认领。将有效图与异组、过期或无效图混合提交。沿 DBND-007 在取得提交资格前撤回或超时，取得资格后另测断连、迟到提交成功和真实提交失败，保留已接纳队列项作对照。
  - 按 SESS-007 由受控协议对端在同一节点、同一有效授权主体下跨租约组复用 `(clientId, requestId)`。分别挂起已进入幂等处理的释放和带图发言，重连后提交同号同参，确认合并等待再放行。另在旧组成功释放 X 后重连，新组以 X 暂存新图，在原运行期缓存内重放原释放。对成功的普通发言、追加和外部接管按持久记录有效期重放。在途及已缓存两种情况下分别对照同号异参，再执行独立新操作。
  - **整合**　在 Windows 隔离根完整执行本例所有正反序列，逐项核对 Linux、macOS 目标编译和静态检查，在可执行的隔离客体另作补验。**发布**　在 Linux 和 macOS 原生环境各用独立根按相同顺序完整复验。
- 预期结果：旧操作只作用于原组，不能删除、覆盖或转正同标识新图。重复合法释放幂等，越权及正式引用释放被拒。非法批次无部分转正、消息、入队或实发，新图可由新组正常使用。最早到期点及原五秒撤回窗口不延长。已取得资格的事务等待原结果，成功只认领一次，失败整批回滚，不因应答迟到重投。已排队正式引用仍保留，出队不二次认领。按 IVW-013 核实受控驱动实收与缓存边界。
  - 租约分组不改变去重键。在途同参合并并取得原结果。释放仅复用有效运行期缓存，发言、追加和外部接管按原持久规则复用成功结果。跨组重放均无第二次释放、认领、入队或下行，新图 X 完整可用。同号异参返回 `InvalidRequest` 且无副作用。新操作用新号，前端不自动重发。
  - 各平台按实际命中、顺序与状态变化独立判断。整合不允许缺少可执行的竞争顺序或以串行代替重叠，客体和交叉检查不得代签原生发布结果。

### IVL-005 真实展示库重开与无标记临时项

- 用例级别：L5
- 操作步骤：保留合法旁路先传且未建连的临时图、已转正图、他人图和内部只读对象。排空写线程并关闭存储，重开同根。分组验证无进程内标记的旧行由原主体认领、释放、过期清理，另测越权、未清旧行碰撞、用无标记操作访问重开后新组。分别注入事务回滚和删除文件失败，解除故障后复查待回收及同标识重新登记的对象。
  - 重开后另留原主体未过期的无标记临时图 X。首组仅接入，不上传也不认领，最后断开后暂停其清理。第二组先暂存 Y，再分别尝试认领和释放 X，查验后才放行首组清理。另用独立样本按 IVL-002 再次归零重连，倒序放行第二组、首组清理。
  - **整合**　在 Windows 隔离根完整执行本例所有正反序列，逐项核对 Linux、macOS 目标编译和静态检查，在可执行的隔离客体另作补验。**发布**　在 Linux 和 macOS 原生环境各用独立根按相同顺序完整复验。
- 预期结果：重开仍按原归属、租期、临时态和引用判定，无标记不授予处理新组的权限。未合法释放前不覆盖，回滚不丢失原租约。成功释放、过期或转正后清除对应临时标记。待回收对象可重试，已有有效记录或引用的文件不被误删。正式引用、他人图及内部只读对象按原规则保留。协议、数据库结构、主体字段及日志不含租约组标识。
  - 首组即使没有上传也接手 X。其清理返回前，第二组不得认领或释放 X，操作后 X 仍为原临时项。首组清理后 X 行与文件均消失，仍在线的第二组 Y、他人图及正式引用不变。倒序组中 Y 由第二组清理，首组仅清 X，最新组仍可暂存、认领及正常释放未转正项。
  - 各平台按实际命中、顺序与状态变化独立判断。整合不允许缺少可执行的竞争顺序或以串行代替重叠，客体和交叉检查不得代签原生发布结果。
