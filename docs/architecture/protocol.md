# 客户端协议

本文定义 Auriga 宿主与全部客户端（桌面工作台、`auri` CLI、协议测试客户端、外部移动端与推送中继）之间的公开协议：握手、统一帧层、三类响应式原语、大载荷旁路、零中心推送接口与演进规则。线上数据结构以 [crates/protocol](../../crates/protocol/Cargo.toml)（`auriga-protocol`）为唯一真源，TypeScript 类型由其自动生成；总体结构见 [总体系统架构](overview.md)，模块边界见 [后端模块职责](backend/overview.md)，安全边界见 [安全与威胁模型](security.md)。

## 1. 连接与握手

本机进程内通道、本机 Owner 通道（CLI 及附着模式桌面端）与远程 WSS 通道全部汇入 `auriga-node` 内部控制面 的 `ingress` 共享入口。外部独立项目（移动端 App、推送中继）与本仓库之间**仅通过公开版本化客户端协议通信**，不共享内部业务 Crate；桌面工作台连接远程节点时同样只使用这套公开协议，是仓库内第一个远程协议消费方（见 [ADR-0006](decisions.md)）。

配对提交响应的 `pollToken` 仅用于申请端轮询，调试输出隐藏其值。客户端首帧发送 `hello`。版本、客户端类型和可选能力位于 `hello` 对象内。远程设备签名断言 `deviceAssertion` 与该对象同级，本机连接传 `null`。宿主按平台凭据或信任账本授权，客户端自报的 `clientKind` 只用于交叉校验。网关使用信任闸门返回的角色核对握手，`Welcome.grantedScope` 由控制面的 `ConnectionGrant` 提供。

准入成功后，读取 `welcome` 帧内的 `welcome` 对象。以 `grantedScope` 和 `acceptedFeatures` 判断可用权限与能力。宿主的 `nodeId` 由节点身份公钥确定性派生，用于跨地址识别同一宿主、拦截本机自连回环，并与推送加密使用的节点标识一致。

契约生成方式和兼容性验证见[演进规则](#5-演进规则)。

## 2. 统一帧层

[ADR-0011](decisions.md#adr-0011-统一线上帧层与连接生命周期) 说明设计取舍。下表按 [Rust 契约](../../crates/protocol/src/frames.rs)列出帧和用途。线上 JSON 以 `type` 区分帧，取值用蛇形命名，字段用小驼峰命名。完整结构与可空性查[生成的 JSON Schema](../../schemas/protocol/v1/auriga-protocol.v1.schema.json)。

| 方向 | 契约变体 | JSON `type` | 用途 |
|---|---|---|---|
| 上行 | `Hello` | `hello` | 首帧提交握手声明和适用的设备断言 |
| 上行 | `Command` | `command` | 发送带 `requestId` 的强类型命令 |
| 上行 | `Subscribe` | `subscribe` | 用 `subscriptionId` 订阅 `target`。只有 `target.kind = "cursor_stream"` 使用 `target.resumeCursor`，`watch` 仅指定主题 |
| 上行 | `Unsubscribe` | `unsubscribe` | 退订指定的 `subscriptionId` |
| 下行 | `Welcome` | `welcome` | 返回握手结果、节点身份、权限与协商能力 |
| 下行 | `CommandResult` | `command_result` | 按 `requestId` 关联结果，按 `outcome.status` 区分成功和失败 |
| 下行 | `WatchUpdate` | `watch_update` | 按修订号接收最新状态快照 |
| 下行 | `StreamDelta` | `stream_delta` | `frame` 承载带定序信息的时间线增量 |
| 下行 | `StreamReset` | `stream_reset` | 通知时间线切换到新的 `generation` |
| 下行 | `StreamLagged` | `stream_lagged` | `notice` 提供恢复所需的代际与事件水位 |
| 下行 | `SubscriptionRejected` | `subscription_rejected` | 拒绝本次订阅请求，返回 `category` 和脱敏的 `message` |
| 下行 | `SubscriptionClosed` | `subscription_closed` | 按 `reason` 结束指定订阅 |
| 下行 | `Goodbye` | `goodbye` | 告知整条连接的断开原因 |

[订阅拒绝](../../openspec/specs/client-protocol/spec.md#L26)只使本次请求失败。客户端按订阅标识处理错误，权限不足或达到并发上限时先解决原因再重试。单个订阅关闭时释放该订阅，两种情况都保留同一连接上的其他订阅。收到 `goodbye` 或底层连接断开时，整条连接上的订阅都失效。

- 订阅标识由客户端在连接内生成，宿主按连接隔离，一条连接可复用多个订阅。
- 设备撤销或重新配对时，宿主经连接注册表主动向受影响连接发送 `Goodbye` 并关闭；每个请求前的授权复核保留为第二道防线。
- 帧采用 JSON 文本编码：进程内通道与本机 Owner 通道使用长度前缀分帧，WSS 使用消息边界，三者共用一套编解码。
- **上行防撑爆与死连接探测**：上行控制通道强制执行单帧最大字节硬上限（`256 KiB`，大体积附件一律改走第 3 节 `Blob` 上行旁路）、未完成握手超时（`5s`）与单连接最大并发订阅/在途命令上限；远程连接启用心跳保活，桌面端监听系统休眠唤醒与网络切换事件并在半开死连接时立即重连。

### 典型交互

以下分别展示三条上行帧，示例版本、标识和游标仅用于说明结构。

1. **本机握手**。等待 `welcome` 并核对节点与授权，再发送业务请求。

```json
{"type":"hello","hello":{"protocolVersion":1,"productVersion":"1.0.0","clientKind":"local_workbench","features":[]},"deviceAssertion":null}
```

2. **查询宿主状态**。匹配 `command_result.requestId` 为 `req-1` 的结果。若 `outcome.status` 为 `ok`，读取 `outcome.response`。若为 `err`，按 `outcome.category` 处理并用 `outcome.message` 展示说明。

```json
{"type":"command","requestId":"req-1","command":{"action":"host_status","payload":{}}}
```

3. **续接时间线**。客户端已应用该流同代的第 42 号事件，重新订阅后按 `subscriptionId` 接收增量、重置或滞后通知。首次订阅没有游标时传 `null`。实际代际令牌从宿主取得。

```json
{"type":"subscribe","subscriptionId":"sub-2","target":{"kind":"cursor_stream","streamId":"sess-1","resumeCursor":{"generation":"tg1_0000000000000001_0000000000000002","lastEventSeq":42}}}
```

## 3. 三类响应式原语与大载荷旁路

在通过首帧 **`Hello` 版本与能力握手**后，共享入口统一承载 **3 类标准响应式原语 + 1 条受鉴权大载荷旁路流**：

### 只读扩展管理

协议 v1 在 `Hello.features` 与 `Welcome.acceptedFeatures` 协商 `read_only_extensions_v1`。只有本机所有者可以发送 `read_only_extension`。请求中的 `nodeId` 必须匹配所连接节点，`extensionId` 指定随程序构建的扩展。`operation` 可取 `status`、`enable`、`disable`、`grant`、`revoke`。后两种操作要求 `kind` 是声明订阅的 `turn_completed`、`turn_failed` 或 `approval_pending`，其他操作省略或传空。未知操作与事件解码为 `Unknown`，重新编码为 `unknown`。状态响应保留列表中已知事件及未知项的位置。完成协商和所有者鉴权后，控制面在幂等查询前以 `InvalidRequest` 拒绝未知操作或携带未知事件的请求，不改变授权、投递或成功记录。共享 TypeScript 客户端的 `FrameSessionTransport` 在请求与响应匹配后复制状态，把 `subscriptions` 和 `grants` 中的未来字符串逐项转成 `unknown`。非数组或含非字符串的列表仅使本次请求以 `protocol_incompatible` 失败。直接使用 `JSON.parse` 的其他客户端需自行处理未知值。启用后仍需逐类授权，停用清空授权。状态查询使用运行期去重，变更与成功幂等记录同事务持久化。重试返回原操作结果，需要当前状态时使用新的请求标识查询。

### Command 请求与响应

- **幂等**。按 `(clientId, requestId)` 去重并比对参数摘要，同键异参返回 `InvalidRequest`。持久命令与瞬态命令共用请求键，任一窗口内的有效键都会阻止异参执行。沿用 `clientId` 的客户端在重启后须避免新命令与旧请求冲突。桌面为每个新操作或查询生成独立的安全随机请求号，只有明确重传同节点同主体的原请求才复用原号。是否持久化由宿主按命令类型决定，客户端不声明。幂等保留有界，不能假设任意时间后重复请求仍可去重。
- **有效期**。持久状态变更与驱动外部副作用使用持久幂等记录。只读查询、临时上传槽位释放、`host_list_directories`、`host_create_directory`、`elicitation_open_url`、`harness_config_remove` 和 `harness_reload_env` 等使用运行期去重，重启后失效。内部事务见 [Node 内部控制面](backend/overview.md#25-node-内部控制面)。

| 请求 | 调用边界 |
|---|---|
| 宿主管控与 `harness_config_update` | 校验 `LocalOwner` 或 `LocalAdmin` 的本机管理凭证。远程角色无权调用 |
| `elicitation_open_url`、URL 模式的 `elicitation_respond` | 仅 `LocalOwner` 凭 `owner_token` 调用。其他角色返回 `Unauthorized`。完整 URL 只在宿主内存中使用，传输与落盘仅含脱敏来源 |
| 会话写入、受控目录浏览与创建、权限审批 | 仅持有 `SessionWriteToken` 的 `LocalOwner` 或 `RemoteClient`。根会话串行处理，审批先到者唯一生效 |
| `harness_config_list` | 对 `RemoteClient`，`customProgram` 和 `detectedProgram` 恒为 `null`，`customArgs` 恒为空数组 |
| `RemoteNotifier` | 拒绝全部命令，只开放授权范围内的[摘要订阅](#4-零中心依赖推送接口) |

命令清单以 [CommandPayload](../../crates/protocol/src/commands.rs) 为准。`session_create` 成功只返回 `sessionId` 和 `generation`，`session_rename` 与 `session_config_update` 只返回 `sessionId`。当前标题、配置、能力和静默提醒从 `SessionsSummary` 或 `session_list` 获取，迟到确认不得覆盖新状态。设备批准和配对批准中的设备仅返回 `deviceId`、实际授予的 `role` 和 `authGeneration`。`receipt_unavailable` 表示原结果无法安全重放，应提示核实，禁止自动重发。`harness_config_list` 和 `host_doctor` 可在不启动驱动进程时返回声明能力。`model`、`permissionMode` 和单轮 `effort` 遵循[显式覆写边界](backend/harness.md)。模型只作基础安全语法校验，不按本地名单拦截。现行 `session_steer`、隔离派生 `session_fork`、原生回退 `session_revert` 和结构化审查 `session_review` 遵循[会话执行规格](../../openspec/specs/session-execution/spec.md)。回退不修改工作区磁盘，保持 `filesystemUnchanged: true`，收到 `-32601` 禁止降级写盘。

### Watch 状态订阅

订阅后立即取得完整状态，后续快照覆盖中间旧态。可信设备与待审批配对请求仅向本机 `LocalOwner` 或 `LocalAdmin` 开放。工作区、配置目录与会话摘要按授权范围返回。`SessionSummary.idleWarning` 只反映内存状态。`RemoteNotifier` 仅可订阅按中继作用域过滤、定长填充并加密的 `AttentionDigest`，外层提供 `urgency`。

### CursorStream 增量、定序与续接

时间线传输结构化消息、表单与 URL 授权卡片、文件差异、用量和子代理步骤。`RemoteNotifier` 无权订阅。未知反向请求（`-32601`）或危险授权 URL 产生的只读 `DiagnosticNotice` 不计入待处理摘要。

1. 客户端以 `(generation, lastEventSeq)` 续接。无积压时直推；有积压时可合并同一 `anchorSeq` 的待发增量，合并项移到队尾并采用最新 `eventSeq`。线上序号单调递增，允许跳号。
2. 文本 `Append` 拼接，工具、运行状态、`FileDiff` 和 `TurnUsage` 通过 `Replace` 覆盖。合并窗口内出现过替换，结果仍以 `Replace` 发送，客户端不得重复追加。
3. 换代或执行 `session_revert` 后丢弃旧代待发帧，先发送重置通知。客户端不得跨代比较裸序号。
4. 单流待发缓冲有字节上限。已有积压且总量触顶时清空积压，发送 `stream_lagged`，随后以 `reason: "lagged"` 关闭该订阅。空闲时单个超限下行帧仍可发送，慢连接不得阻塞会话执行体。

#### 客户端恢复

- **断线**。按断开原因判断能否重连。授权被撤销时先恢复授权。新连接重新握手并核对节点身份，重新订阅所需的 Watch 获取快照。仅对同一节点、同一流使用最后已应用的游标。结果未知的命令按幂等规则核对，避免盲目重复提交。
- **换代**。收到 `stream_reset` 时清除旧代游标、待合并增量和过期请求结果，按新代际重建投影并处理后续增量。重置本身不关闭订阅。代际令牌只比较相等性，不能按大小排序。
- **订阅标识预算**。受理订阅前，按原标识、最长代际令牌及最大安全事件序号检查 `stream_lagged` 的实际 JSON 编码，包括标识中的转义。完整通知最多 256 KiB。不能容纳时，不登记该订阅，使用原标识返回 `subscription_rejected` 和 `invalid_request`。若拒绝帧也过长，先省去拒绝说明的内容。连空说明也放不下时，以同标识的 `subscription_closed` 和 `stream_ended` 结束等待。不得截短标识或断开其他订阅。
- **单订阅整帧限制**。待发缓冲预算限制积压的载荷字节数。实时、回放和合并后的每条 `stream_delta` 在投递前另按最终 JSON 的 UTF-8 字节数核验，包含订阅标识、转义和所有元数据。等于 256 KiB 可发送。超出时禁止下发或裁剪，仅向该订阅发送携带相应代际和目标事件序号的 `stream_lagged`，随后发送原因是 `lagged` 的 `subscription_closed`，同连接其他订阅及命令继续。恢复不能再次提交已受理的输入。
- **积压降级**。停止应用旧订阅的增量。用 `notice.generation` 和 `notice.watermarkEventSeq` 作为补齐目标，通过 `session_history_page` 分页回查，核对持久化水位及历史页与本地记录的衔接。按时间顺序合并后，用恢复出的游标重新订阅。通知水位不等于已应用序号，不能直接拿来跳过缺失内容。
- **补齐中断**。分页期间若代际变化，丢弃旧代补齐结果并按新代际恢复。若 `hasWriteGap` 表示存在写入缺口，或分页结束仍无法衔接，保留缺口提示，不能宣称历史已完整恢复。参考[客户端恢复逻辑](../../clients/packages/contract-client/src/recovery.ts)与[恢复用例](../../clients/tests/unit/contract-client-timeline-recovery.test.ts)。

### 超大回合续读与恢复

历史契约由 Rust 导出为 JSON Schema 和 TypeScript，请求与响应各 48 种。旧样本可解码，缺少恢复证据时不得推断已恢复。参见[固定历史边界和详情读取](#固定历史边界和详情读取)。

- **分页**　`session_history_page` 默认 10 轮，钳制至 1–50 轮。每页最多 1000 项，解压 1 MiB，含转义和响应封装的 JSON 不超过 256 KiB。轮内仅返回 nextContinuation，续读时将其作为 continuation 传回，不得混用 cursorTurn。只有轮次完整才能使用 nextCursorTurn。firstTurn、lastTurn 和相应的 firstTurnComplete、lastTurnComplete 描述已返回的片段。
- **恢复**　首次请求携 recoveryAfterSeq、targetSeq、expandedScopes。响应中 generation、persistedWatermarkSeq、hasWriteGap、boundarySeq 分别表示代际、持久水位、写缺口和本次读取的共同边界。requiredScopes 按 subagentSessionId 列出各域的闭区间 requiredFromTurn 至 requiredThroughTurn，空域两者均为 null。子域首读携 recoveryId。位置仅在原连接和快照有效时可用。
- **详情**　`history_detail` 携 sessionId、generation、可选 subagentSessionId、itemKey、details 中的 field 与 revision、原始字节 offset。只允许 message、reasoning、tool_input、tool_output、diff_text。返回 dataBase64、status 和可选 nextOffset，末段省略下一偏移。每段原文至多 64 KiB，解压上限 128 KiB。客户端按实际 nextOffset 续读，不能用固定页长推算。新保存的工具正文、工具输入、工具输出和未知消息正文以各自的完整原文字节数为准。展示窗口的裁剪或折叠不代表原文丢失。写入缺口、读取失败与受限媒体不可由预览补齐。完整正文生成预览时，message 和 reasoning 引用的 rawBytes 表示预览前原文的 UTF-8 字节数。行内正文按实际字节数计，外置正文取外置记录的原长，不能以是否存在 payloadRawBytes 判断行内正文长度。当前字段修订为十进制 anchorSeq、eventSeq、compactedAtMs（未精简取 0）以短横线连接。收到同锚点追加时保留预览并使用新事件修订从零重读，收到完整替换时取消旧正文引用。宿主校验修订与当前记录一致，修订不授予访问权限。完整补丁 diffBlobId、媒体和附件仍走授权旁路，逐段复核权限和引用。
- **错误**　权限失效统一 unauthorized。位置错配与最小项仍超限分别用 invalid_request 的固定消息 history_position_invalid、history_limit。快照丢失或修订变化用 internal_unavailable 的 history_restart_required，客户端丢弃旧位置重读。
- **续读位置**　服务端返回不透明的续读位置，绑定节点、根会话、主会话或指定子 Agent、代际、方向、读取边界和轮内位置。每次读取重新校验授权及作用域。位置失效或不匹配时明确拒绝，禁止静默改读首页。回退换代后丢弃旧位置和在途旧页，按新代际重建。
- **一致读取**　主会话默认从最新轮向前翻，子 Agent 默认从首轮向后翻，页内均按时间正序。一次补齐固定读取边界，并发追加和原位替换不得使条目跨页遗漏或重复应用。边界之后的更新由后续增量衔接。无法维持该边界时明确要求重新读取。
- **首次补页等待**　目标代际的展示历史尚未提交时，宿主在一次恢复请求内异步退避，不持有读事务等待，亦不阻塞会话调度。当前等待上限为 3 秒。超时返回 `internal_unavailable` 和固定消息 `history_wait_timeout`，客户端保留已应用位置、提示未恢复并停止自动重试。遇写缺口立即停止补齐。连接或代际改变后丢弃旧页。只有同代目标已覆盖、必要主子页完整且应用成功，才可从共同边界续订。
- **三种进度**　持久化水位表示服务端已保存的进度，续读位置表示下一段从哪里取，客户端已应用进度表示已合并到本地的范围。仅凭水位达标、某条记录与本地重叠或事件序号相邻，均不能证明所需页面已读完。子 Agent 页的水位不得推进主会话订阅游标。
- **完成条件**　对主会话和需要恢复的已展开子 Agent 分别核验。只有补齐目标范围内的必要页面均已应用、与本地记录衔接且无已知缺口，才可声明该范围完整。无须读取目标范围以外的旧页或展开详情。达到页数预算时保留续读位置并标记未完成。存在写入缺口或读尽仍无法衔接时明确提示缺口。重新订阅不得越过尚未应用的更新。

### 大载荷旁路

图片、大型工具输出和长差异使用独立、受鉴权的 Blob 流。控制帧仅携带预览与引用。

- **差异预览**。`FileDiff` 在 UTF-8 字符边界裁剪，单文件最多 `16 KiB`，每帧累计最多 `64 KiB`。完整差异通过只读 `df-<sha256前32位hex>` 引用获取。不得将其作为 `session_prompt` 或 `session_steer` 附件。
- **读取**。外部原生客户端以设备 JWS 签名头请求 `GET /api/access/v1/blobs/<blob-id>`，支持 HTTP `Range`，撤销设备立即失效。桌面通过宿主适配器构造 `auriga-blob` URL，本机走受控读取，远程由 Rust 侧代理，断连或撤销时清理临时缓冲。响应策略见[资源隔离](security.md#4-桌面-webview-与敏感数据防泄漏)。
- **附件限制与租约**。客户端、节点、网关和存储共用[旁路默认值](../../crates/protocol/src/sideband.rs) 16 MiB，恰好达到上限可通过大小检查。存储实例的 `max_ephemeral_blob_bytes` 可独立调整，提高它不会放宽入口限制。本机旁路元数据省略 `ttlSeconds` 时取 600 秒，显式值由节点限制在 1 至 3600 秒。远程 HTTP 上传由节点另行设置十分钟租约。
- **上行临时附件旁路**：客户端向会话发送截图或大附件（含桌面发往远程无头服务器）时，先经独立旁路流（远程走设备 JWS 鉴权的 `POST /api/access/v1/blobs`，本机走专用旁路）流式写入目标节点本地 `blobs/` 目录并校验单附件字节上限，换取带租约的临时 `blobId`，随后在 `Prompt` 指令中仅携带引用；未在租约期内被指令正式引用的临时上传按 TTL 或连接断开静默清理，重复显式释放保持有界幂等。

## 4. 零中心依赖推送接口

中继作用域隔离 + HPKE 定长填充加密 + 投递紧急度：

- 宿主保持“不主动外连中心服务器、不存储 APNs/FCM 平台推送令牌”；
- 外部推送中继通过标准设备配对流程（声明客户端类型为 `notifier`，经本机 Owner 指纹审批）获取受限范围 **`AccessScope::RemoteNotifier`**，`ConnectionGrant` 在编译期枚举结构上物理不含会话读令牌，仅允许订阅 **`Watch<AttentionDigest>`**；
- 移动客户端经 `push_target_register` 指令自主登记 65 字节未压缩 P-256 SEC1 公钥、绑定目标活跃 `notifier` 设备，并由宿主签发独立于真实 `deviceId` 的 OS CSPRNG 不透明路由标识 `pushTargetId`（`pt_<32hex>`），`push_target_unregister`、设备撤销或 `notifier` 跨角色失效时于同一 `control.db` 事务内双向级联擦除通知公钥并停发摘要；
- 宿主按 `attention_digest_hpke_v1` 与 `push_target_binding_v1` 能力标记（经首帧 `Hello.features` / `Welcome.acceptedFeatures` 协商）为每个 `RemoteNotifier` 仅过滤并投递显式委托给它的目标条目信封 `{ pushTargetId, notificationId, revision, urgency: "alert" | "silent", ciphertext }`：外层仅暴露不透明路由标识、去重标识、单调递增修订号 `revision` 与投递紧急度（新增待批或异常中断标 `alert` 响铃弹窗，待批/异常全部解决需撤回先前未读提醒时标 `silent` 静默消角标，未有提醒变动或未曾提醒时静默抑制不下发网络帧）；
- 内层摘要（仅含 `pendingApprovalCount`、`failedRunCount`、截取边界内的不透明待批与失败会话标识，**严禁含提示词、参数、路径或正文**）统一采用 `[u16_be | UTF-8 JSON | 0x00*]` 填充至固定 `256 B` 明文块并启用 `Zeroizing` 清零，经标准 **HPKE Base 模式（RFC 9180：`DHKEM(P-256, HKDF-SHA256)` + `HKDF-SHA256` + `ChaCha20Poly1305`）** 加密为定长 `337 B` 密文（Base64url 固定 `450` 字符），并将定界长度前缀编码 `"auriga-attention-digest-aad-v1\0" || len32_be(nodeId) || len32_be(pushTargetId) || revision_be64 || len32_be(urgency)` 绑定为关联认证数据（AAD）防止中继篡改紧急度或跨节点/跨目标重放。客户端点开提醒后，必须经正常 `RemoteClient` 协议连接宿主获取权威状态方可执行审批。

## 5. 演进规则

兼容性决策见 [ADR-0007 与 ADR-0024](decisions.md)。`auriga-protocol` 通过 `serde` 定义线上格式，测试时用 `ts-rs` 生成并逐字比对 [TypeScript 类型](../../clients/packages/contract-client/src/generated/contract.ts)。开放枚举由[契约导出器](../../crates/protocol/src/ts_bindings.rs)合并已知成员与 Rust 序列化的兜底值，引用这些类型时应保留命名引用，避免内联丢失兜底。外部项目可使用本地 `auri probe` 模拟宿主验证协议兼容性。

- 第一个正式版本发布前，协议可以自由修改，`PROTOCOL_VERSION` 保持 1。
- 发布后只做加法：新增字段可选且有默认值；不删除、不改名、不改类型、不改含义；新消息类型与新能力经 `features` 协商，对方未声明支持就不发送。
- 接收方忽略未知字段；线上枚举为未知值提供兜底分支，安全相关枚举一律失败关闭。
- 当前 `PROTOCOL_VERSION = 1`，主版本严格相等，附加能力通过 `features` 协商。破坏兼容时提升主版本，旧端收到明确的 `ProtocolIncompatible`。
- CI 维护各版本典型线上消息样本，每次修改协议都校验新代码仍能解析旧消息。
- 面向外部移动端与中继客户端，仓库单一真源 `auriga-protocol` 同步导出并逐字门禁校验 Draft 2020-12 标准 JSON Schema：[auriga-protocol.v1.schema.json](../../schemas/protocol/v1/auriga-protocol.v1.schema.json) 与生成说明 [README](../../schemas/protocol/v1/README.md)（见 [ADR-0025](decisions.md)）。

### 工作区文件列表可用性

`workspace_files_list` 的 `changesAvailable` 为可选布尔值。成功获取完整 Git 状态时为 true，非仓库、状态读取失败或输出损坏时为 false，旧消息缺省时为未知。该字段显式传入 null 或其他非布尔值时拒绝解码，其他允许 null 的字段保持原约定。仅 true 且未截断的空变更集表示查询范围内无变化。行数统计单独失败时保留变更类型。不可用时仍可读取授权范围内的普通文件，仅变更列表为空。完整响应连同请求标识和外层信封严格小于 256 KiB，优先保留变更条目。协议编码器提供含帧头的线长测量，控制面按业务优先级增量裁剪后再次核验完整帧。

## Rust 客户端控制通道

仅开启 `auriga-client` 的 `remote` 特性即可使用 [remote::access](../../crates/client/src/remote/access.rs)，无需本机平台密钥库。用 `parse_pairing_code` 读取地址和公钥指纹，调用 `ParsedPairingCode::submit` 提交客户端申请。每次 `poll_pairing` 只查询一次，调用方保管轮询令牌，沿用同一节点地址和指纹，决定何时再次查询。令牌不得交给前端或写入日志。

每次请求使用 `assertion` 构造新的设备断言。应用保管私钥，签名回调只接收待签字节并返回 64 字节 ES256 签名。控制握手选择 `Scope::Ws`，附件请求选择 `Scope::Blob`。单次附件响应上限由 [sideband::MAX_BLOB_RESPONSE_BYTES](../../crates/protocol/src/sideband.rs) 统一定义，本机只读、节点读取与远程下载共用。使用 `BlobAccess::download` 检查 HTTP 状态后读取正文和区间信息，`BlobAccess::stage` 成功时返回已核对标识与长度的租约信息和本地摘要。节点访问操作在收到成功响应头后最多等待 10 秒读完正文。非成功状态不返回错误正文，416 保留区间信息。提交、查询和暂存的 HTTP 拒绝通过 `AccessError::Http` 返回。调用方不得将迟到结果用于新连接，不自动重发。

`remote::connect` 完成握手。独立使用时将结果传给 `Client::from`，由 Client 匹配请求和订阅。桌面通过 `into_parts` 取走握手结果及 `RemoteConnection` 交给连接泵，不重复握手。原名 `Socket` 作为别名保留。直接调用底层网络库的消费者应改用连接的 `send`、`receive` 和 `close`。固定证书的 TLS 建连函数仅供内部使用。独立连接在接收期间应答心跳，空闲时无后台任务。

桌面 Rust 调用方须等待 `send_frame` 或 `send_frame_for_generation` 完成。连接泵通过 `NodeCommandControl::send` 在入队前校验帧，写完才通知成功，命令执行结果由服务端回执另行确认。排队失败或超限时明确未发送，写入中断时结果未知。

命令提交返回 `Denied`、`Duplicate`、`BudgetExceeded` 或 `NotSent` 时本次操作未发送。写入中断返回 `WriteInterrupted`，已发送后等待期间的 `Closed`、`Protocol` 或 `Goodbye` 不说明命令是否已执行。不要自动重发。取消读写会释放该连接，`cancel_wait` 只移除本地等待。穷举匹配错误的调用方需处理新增分支。

独立客户端可在首次操作前用 `set_identifier_budget` 设置 `IdentifierBudget`。通过 `identifier_usage` 查看已用条数与 UTF-8 文本字节数。请求和订阅分别判重并合并计量。未设上限时已用编号会随连接存续积累。配置上限后恰好达到上限仍可用，超过任一上限时拒绝新增，仍可接收、取消等待或退订。完成和退订不会释放编号。需要换连接时先核实未确认命令，再按新连接预算恢复获准订阅。预算不足时整批拒绝恢复。

### 固定历史边界和详情读取

会话历史命令先检查当前读权限。活动恢复组在同一连接上固定根、代际和 SQLite 只读边界。每连接保留两组，每节点十六组，最长三十秒。结束时释放读事务，断开、超时与 WAL 压力使位置失效。主历史从新向旧查找复合位置，子历史从旧向新，返回页内均为正序。续读优先使用 nextContinuation。轮次不完整时不能用 nextCursorTurn 跳过其余条目。

页面按实际编码大小和千项上限取较小值，长文本只传预览及字段修订。history_detail 按字节偏移返回最多 64 KiB 数据，整段拼接后再解码 UTF-8。原始附件和媒体不走此接口。位置无效、失效需重读和超限分别使用 history_position_invalid、history_restart_required、history_limit。完成后的瞬态幂等窗口不保存历史正文。

详情逐段在读取和交付前核对当前授权、作用域、字段修订、位置、内容与有效引用。同根同代无缺口时，其他锚点推进持久水位不打断仍有效的详情。水位倒退、缺口状态变化、带缺口的水位推进或无法确认目标时要求重读。稳定缺口下可读的段标为 WriteGap。历史分页仍遵守原固定边界。
