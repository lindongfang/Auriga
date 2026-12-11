# 客户端协议

本文定义 Auriga 宿主与全部客户端（桌面工作台、`auri` CLI、协议测试客户端、外部移动端与推送中继）之间的公开协议：握手、统一帧层、三类响应式原语、大载荷旁路、零中心推送接口与演进规则。线上数据结构以 [crates/contract](../../crates/contract/Cargo.toml)（`auriga-contract`）为唯一真源，TypeScript 类型由其自动生成；总体结构见 [总体系统架构](overview.md)，模块边界见 [后端模块职责](modules.md)，安全边界见 [安全与威胁模型](security.md)。

## 1. 连接与握手

本机进程内通道、本机 Owner 通道（CLI 及附着模式桌面端）与远程 WSS 通道全部汇入 `auriga-control-plane` 的 `ingress` 共享入口。外部独立项目（移动端 App、推送中继）与本仓库之间**仅通过公开版本化客户端协议通信**，不共享内部业务 Crate；桌面工作台连接远程节点时同样只使用这套公开协议，是仓库内第一个远程协议消费方（见 [ADR-0006](decisions.md)）。

连接首帧通过 `Hello { protocolVersion, productVersion, clientKind, features }` 完成版本与可选能力协商，宿主准入后回送 `Welcome { nodeId, protocolVersion, productVersion, grantedScope, acceptedFeatures }`（其中 `nodeId` 由节点身份公钥确定性派生，供桌面多节点跨地址识别同一宿主、拦截本机自连回环，并与推送 HPKE AAD 中的 `nodeId` 统一真源）；远程连接另随首帧提交设备签名断言 `DeviceAssertion`，权限范围只以信任账本中的配对登记为准，`clientKind`（`LocalWorkbench` / `LocalAdminCli` / `RemoteSessionClient` / `RemoteNotifierRelay`，见 [ADR-0018](decisions.md)）为对端自报，仅作交叉校验。

线上 JSON 格式由 `auriga-contract` 单一真源（`serde`）定义，经 `ts-rs` 自动生成 TypeScript 类型（`cargo test` 逐字比对生成文件作为漂移门禁），并面向外部独立项目提供标准 JSON Schema 导出及仓库内本地模拟**协议探针宿主**用于跨仓 CI 兼容性回归。

## 2. 统一帧层

（决策背景见 [ADR-0011](decisions.md)。）

| 方向 | 帧 | 用途 |
|---|---|---|
| 客户端 → 宿主 | `Hello` | 首帧版本与能力握手（远程连接附带设备签名断言） |
| 客户端 → 宿主 | `Command { requestId, … }` | 强类型指令（见第 3 节） |
| 客户端 → 宿主 | `Subscribe { subscriptionId, target, resumeCursor? }` / `Unsubscribe { subscriptionId }` | 订阅与退订 `Watch` / `CursorStream` |
| 宿主 → 客户端 | `Welcome { nodeId, … }` | 握手确认、宿主权威标识与授予的权限范围 |
| 宿主 → 客户端 | `CommandResult { requestId, Ok \| Err { category } }` | 与请求一一对应的结果或公开错误分类 |
| 宿主 → 客户端 | `WatchUpdate` / `StreamDelta` | 状态快照与有序增量 |
| 宿主 → 客户端 | `StreamReset` / `StreamLagged` | 时间线换代重置；慢连接降级 |
| 宿主 → 客户端 | `SubscriptionClosed { subscriptionId, reason }` / `Goodbye { reason }` | 关闭单个订阅；带原因断开连接（如设备撤销、宿主停机） |

- 订阅标识由客户端在连接内生成，宿主按连接隔离，一条连接可复用多个订阅。
- 设备撤销或重新配对时，宿主经连接注册表主动向受影响连接发送 `Goodbye` 并关闭；每个请求前的授权复核保留为第二道防线。
- 帧采用 JSON 文本编码：进程内通道与本机 Owner 通道使用长度前缀分帧，WSS 使用消息边界，三者共用一套编解码。
- **上行防撑爆与死连接探测**：上行控制通道强制执行单帧最大字节硬上限（`256 KiB`，大体积附件一律改走第 3 节 `Blob` 上行旁路）、未完成握手超时（`5s`）与单连接最大并发订阅/在途命令上限；远程连接启用心跳保活，桌面端监听系统休眠唤醒与网络切换事件并在半开死连接时立即重连。

## 3. 三类响应式原语与大载荷旁路

在通过首帧 **`Hello` 版本与能力握手**后，共享入口统一承载 **3 类标准响应式原语 + 1 条受鉴权大载荷旁路流**：

1. **`Command<Req, Res>`（两级有界幂等强类型指令，共 46 类）**：统一承载对等会话指令与本机宿主管控指令，按 **`(clientId, requestId)` 复合作用域**执行幂等去重并比对请求参数摘要（同键异参返回 `InvalidRequest` 冲突）；指令为强类型判别联合，幂等记录的持久级别由宿主按指令类型静态确定，客户端不在线上声明（见 [ADR-0008](decisions.md)、[ADR-0026](decisions.md)）。为消除 SQLite 单写锁争用实行两级存储：涉及 `control.db` 持久状态或向 Harness 派发外部副作用的指令，与业务变更在**同一个 `control.db` 事务**内原子写入幂等记录并按滑动窗口（如 24 小时或单客户端有界条数）静默清理；权威仅在运行期内存且重启归零的瞬态协调指令（如临时上传槽位释放、只读查询、`host_list_directories` / `host_create_directory` 受控目录操作、本机所有者专属的 `elicitation_open_url` 以及本机 `harness_config_remove` / `harness_reload_env`），在内存有界环形表（Bounded LRU）内去重，不触碰 `control.db` 写锁。宿主管控指令（含 `harness_config_update`、`harness_config_remove` 与 `harness_reload_env`）强制校验本机管理凭证（`LocalOwner` 与 `LocalAdmin` 均持有，`RemoteClient` 与 `RemoteNotifier` 一律拒绝）；外部网页授权拉起指令 `elicitation_open_url` 及针对 `ElicitationMode::Url` 的 `elicitation_respond` 裁决更进一步严格限定仅对 `LocalOwner`（`owner_token`）开放，`RemoteClient` / `LocalAdmin` / `RemoteNotifier` 一律返回 `Unauthorized`，且完整授权 URL 仅驻留宿主内存、线缆与落库仅流转脱敏源站/主机展示元数据（`ElicitationUrlAuthWire`）；会话写入、受控目录浏览/单层创建与权限审批只对持有 `SessionWriteToken` 的 `LocalOwner` 与 `RemoteClient` 开放（免顶号直连唯一 `SessionActor` 串行排队、审批先到唯一裁决，见 [ADR-0017](decisions.md)），`LocalAdmin` 一律拒绝；所有命令在 `RemoteNotifier` 范围下全部拒绝。针对原生与声明式配置：`session_create`、`harness_config_list` 与 `host_doctor` 零子进程返回驱动声明的 `HarnessCapabilities`（其中 `harness_config_list` 对 `RemoteClient` 开放只读查询但强制脱敏抹除宿主机本地物理路径与参数明细：`customProgram` / `detectedProgram` 恒为 `null` 且 `customArgs` 恒为空数组 `[]`）；持 `SessionWriteToken` 时支持可选 `session_create.{model, permissionMode}`（遵守 Observed/Override 分离与默认项归一 `None` 零覆写，对 `model` 仅做基础安全语法校验且零本地模型白名单拦截）、`session_prompt.effort`、`session_steer`（活跃回合内并发直发，空闲拒绝）、`session_fork`（派生独立逻辑与原生线程）、`session_revert`（仅按轮次索引前序裁剪对话历史与锚点，严格保证工作区磁盘零改写 `filesystemUnchanged: true` 且 `-32601` 禁止降级回写盘面）与 `session_review`（内联审查回合）。
2. **`Watch<State>`（状态快照覆盖流）**：承载可信设备清单、待审批配对请求（仅本机 `LocalOwner` / `LocalAdmin` 范围开放）、工作区/配置目录、会话列表及运行状态摘要（含仅驻留内存态、绝不落 `transcript.db` 的活跃回合长静默软提示 `SessionSummary.idleWarning`），以及面向 `RemoteNotifier` 按中继作用域过滤、定长填充且 HPKE 端到端加密的 **`AttentionDigest`**（含外层 `urgency` 投递提示）。订阅即获最新完整状态，中间旧态自动覆盖。
3. **`CursorStream<Delta>`（带游标续接、跨交错帧索引合并与有界降级的有序增量流）**：专用于对话时间线、`ElicitationCard`（含 `form` 多子题与 `url` 网页授权安全确认卡）、`DiagnosticNotice` 只读诊断提示（覆盖未知反向请求 `-32601` 与拦截危险授权 URL，不触发 `AttentionDigest` 门禁计数）、结构化文件变更预览（`FileDiff`）、Token 与缓存用量遥测（`TurnUsage`）以及子 Agent 步骤流（`RemoteNotifier` 无权订阅），支持携带 `(generation, lastEventSeq)` 水位续接与换代重置通知。所有连接统一采用自适应背压：无积压时直推；出现积压时，单连接待发缓冲通过“有序队列 + `anchorSeq` 槽位索引”**跨主子交错帧 O(1) 原位合并**仍在待发窗口内的同一锚点增量（文本流执行 **`Append` 拼接**，工具/运行状态/`FileDiff`/`TurnUsage` 执行 **`Replace` 覆盖**；窗口内出现过 `Replace` 的合并帧保持 `Replace` 下发，避免客户端把完整状态再次追加；并将合并槽位移至待发队尾、更新为最新 `eventSeq` 以严格保持线上序号单调递增，线上 `eventSeq` 因此**不保证连续**）。时间线换代或执行 `session_revert` 时丢弃旧代待发帧并向调用方返回显式换代重置信号，由流层先下发重置通知。单流待发缓冲设置字节硬上限（如 `4 MiB`）：仅当已有积压且总量触顶时判定为慢连接（空闲连接上的单个超限帧照常下发，超大载荷应由上游改走 `Blob` 旁路），立即清空该连接积压缓冲并下发 `StreamLagged { generation, watermark }` 控制帧引导客户端分页补齐重续，绝不反压阻塞 `SessionActor` 或无限膨胀内存。
4. **双向受鉴权大体积 `Blob` 旁路流**：图片附件、大型工具输出与长文件 Diff 绝不塞入控制流 JSON 帧，仅在指令与时间线中传递元数据与摘要引用：
   - **下行只读流（含 `df-` 只读 Diff Blob 旁路）**：`FileDiff` 控制流预览在控制面执行 UTF-8 字符边界安全裁剪，单文件内联预览上限 `16 KiB`、单帧累计预览上限 `64 KiB`；超出内联上限时，控制面将完整 Unified Diff 写入共享只读内容寻址 `df-<sha256前32位hex>` Blob（`transcript.db` 中 `storage_kind = 'diff'`，受 `attachment` 校验护栏硬拦截，严禁客户端将其作为 `session_prompt` / `session_steer` 附件引用）。桌面端通过 `HostPlatformPort` 构造平台匹配的 `auriga-blob` URL 流式读取（宿主处理器强制精确校验主窗口 `Origin`，固定返回 `Cache-Control: no-store`、`X-Content-Type-Options: nosniff`、`Cross-Origin-Resource-Policy: same-site`，非安全位图一律降级为 `text/plain` 或 `application/octet-stream`；本机附着模式走宿主本地 `blobs/` 文件 `Range` 直读或独立短连接，远程节点 `Blob` 由桌面 Rust 侧经 `/blobs` 流式 `Range` 透传代理并在断连或撤销时清理临时缓冲）；外部原生客户端在 `GET /api/access/v1/blobs/<blob-id>`（支持 HTTP `Range`）请求头携带现有设备 JWS 签名认证头流式拉取（随设备撤销即时失效）。
   - **上行临时附件旁路**：客户端向会话发送截图或大附件（含桌面发往远程无头服务器）时，先经独立旁路流（远程走设备 JWS 鉴权的 `POST /api/access/v1/blobs`，本机走专用旁路）流式写入目标节点本地 `blobs/` 目录并校验单附件字节上限，换取带租约的临时 `blobId`，随后在 `Prompt` 指令中仅携带引用；未在租约期内被指令正式引用的临时上传按 TTL 或连接断开静默清理，重复显式释放保持有界幂等。

## 4. 零中心依赖推送接口

中继作用域隔离 + HPKE 定长填充加密 + 投递紧急度：

- 宿主保持“不主动外连中心服务器、不存储 APNs/FCM 平台推送令牌”；
- 外部推送中继通过标准设备配对流程（声明客户端类型为 `notifier`，经本机 Owner 指纹审批）获取受限范围 **`AccessScope::RemoteNotifier`**，`ConnectionGrant` 在编译期枚举结构上物理不含会话读令牌，仅允许订阅 **`Watch<AttentionDigest>`**；
- 移动客户端经 `push_target_register` 指令自主登记 65 字节未压缩 P-256 SEC1 公钥、绑定目标活跃 `notifier` 设备，并由宿主签发独立于真实 `deviceId` 的 OS CSPRNG 不透明路由标识 `pushTargetId`（`pt_<32hex>`），`push_target_unregister`、设备撤销或 `notifier` 跨角色失效时于同一 `control.db` 事务内双向级联擦除通知公钥并停发摘要；
- 宿主按 `attention_digest_hpke_v1` 与 `push_target_binding_v1` 能力标记（经首帧 `Hello.features` / `Welcome.acceptedFeatures` 协商）为每个 `RemoteNotifier` 仅过滤并投递显式委托给它的目标条目信封 `{ pushTargetId, notificationId, revision, urgency: "alert" | "silent", ciphertext }`：外层仅暴露不透明路由标识、去重标识、单调递增修订号 `revision` 与投递紧急度（新增待批或异常中断标 `alert` 响铃弹窗，待批/异常全部解决需撤回先前未读提醒时标 `silent` 静默消角标，未有提醒变动或未曾提醒时静默抑制不下发网络帧）；
- 内层摘要（仅含 `pendingApprovalCount`、`failedRunCount`、截取边界内的不透明待批与失败会话标识，**严禁含提示词、参数、路径或正文**）统一采用 `[u16_be | UTF-8 JSON | 0x00*]` 填充至固定 `256 B` 明文块并启用 `Zeroizing` 清零，经标准 **HPKE Base 模式（RFC 9180：`DHKEM(P-256, HKDF-SHA256)` + `HKDF-SHA256` + `ChaCha20Poly1305`）** 加密为定长 `337 B` 密文（Base64url 固定 `450` 字符），并将定界长度前缀编码 `"auriga-attention-digest-aad-v1\0" || len32_be(nodeId) || len32_be(pushTargetId) || revision_be64 || len32_be(urgency)` 绑定为关联认证数据（AAD）防止中继篡改紧急度或跨节点/跨目标重放。客户端点开提醒后，必须经正常 `RemoteClient` 协议连接宿主获取权威状态方可执行审批。

## 5. 演进规则

（决策背景见 [ADR-0007](decisions.md) 与复评结论 `ADR-0024`。）

- 第一个正式版本发布前，协议可以自由修改，`PROTOCOL_VERSION` 保持 1。
- 发布后只做加法：新增字段可选且有默认值；不删除、不改名、不改类型、不改含义；新消息类型与新能力经 `features` 协商，对方未声明支持就不发送。
- 接收方忽略未知字段；线上枚举为未知值提供兜底分支，安全相关枚举一律失败关闭。
- 主版本保持严格相等（Milestone 5 复评已确认维持 `PROTOCOL_VERSION = 1` 严格相等与 `features` 协商，暂不引入多主版本区间协商），确需破坏兼容时提升主版本，旧端收到明确的 `ProtocolIncompatible`。
- CI 维护各版本典型线上消息样本，每次修改协议都校验新代码仍能解析旧消息。
- 面向外部移动端与中继客户端，仓库单一真源 `auriga-contract` 同步导出并逐字门禁校验 Draft 2020-12 标准 JSON Schema：[auriga-protocol.v1.schema.json](../../schemas/protocol/v1/auriga-protocol.v1.schema.json) 与生成说明 [README](../../schemas/protocol/v1/README.md)（见 [ADR-0025](decisions.md)）。
