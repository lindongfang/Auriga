# acp-driver Specification

## Purpose

定义 Auriga 下行标准 ACP（Agent Client Protocol，覆盖 v1 与 v2）驱动的对外可观察行为契约，涵盖受管 Harness 进程组拉起与回收、协议版本协商、有界 JSON-RPC 换行分帧防内存溢出、会话调度与反向权限审批透传、未知扩展字段与大数保真以及脱敏诊断。

## Requirements

### Requirement: 受管 Harness 进程组拉起与确定性回收

下行驱动 MUST 经跨平台无 Shell 进程原语拉起受管 Harness 子进程并强制剥离本机通道环境变量线索；在需要守护长生命周期进程时 SHALL 通过常驻监督线程拉起以确保父死信号语义有效；在关闭连接或终止运行时，驱动 SHALL 关闭输入管道并按先优雅退出、超时后整树强杀回收的顺序确保不遗留孤儿进程。

#### Scenario: 正常关闭与异常挂起进程树回收

- **WHEN** 下行驱动分别在“子进程可响应输入关闭优雅退出”与“子进程忽略退出信号并派生孙进程挂起”两种场景下执行连接关闭时
- **THEN** 优雅退出场景 SHALL 在关闭标准输入后回收进程且不遗留工作线程；挂起场景 SHALL 在超时后确定性终止主进程及全部子孙进程，进程表中无存活孤儿残留

### Requirement: ACP 版本协商与有界换行 JSON-RPC 分帧

下行驱动在建立会话前 MUST 发起标准 ACP 初始化握手，优先请求已支持的最高协议主版本（v2）并在对端仅支持 v1 时回退协商。驱动 MUST 使用对应版本的标准字段发送实现信息，并按已协商版本读取实现信息、能力和会话参数。驱动 MUST 无损保留对端实现信息与原始能力声明，包括 v2 的 `info` / `capabilities` 和 v1 的 `agentInfo` / `agentCapabilities`，供只读能力观测。控制流基于按行分隔的 UTF-8 JSON-RPC 消息收发，读取侧在逐块累积时 MUST 强制执行单行字节硬上限（`4 MiB`），超限行 MUST 在分配整行存储前截断拒绝并返回明确帧超限错误。

#### Scenario: 最高共同协议版本协商与不兼容拒连

- **WHEN** 对端 Harness 分别响应“支持 v2 并附带实现信息”、“降级支持 v1 并附带能力声明”以及“返回不兼容协议版本”时
- **THEN** 驱动 SHALL 分别协商定版为 v2（无损保留实现信息）、自动回退至 v1（无损保留原始能力声明），并在协议不兼容时拒绝建连并立即回收子进程。v2 初始化 MUST 使用 `info`。v1 的 `session/new` 与 `session/load` 请求 MUST 包含 `mcpServers`，无服务器时发送空数组

#### Scenario: 单行超上限报文拦截防 OOM

- **WHEN** 受管 Harness 向标准输出连续发送超过单行字节硬上限（`4 MiB`）且尚未出现换行符的数据流时
- **THEN** 读取侧 MUST 立即中止读取并报错关闭连接，禁止继续无界增长内存缓冲区

### Requirement: 多协议传输底座与宿主多驱动静态选路隔离

下行驱动传输管道 MUST 仅按 `b'\n'`（剥离可选单个前导 `b'\r'`）切分 JSONL 字节帧并保持 `4 MiB` 分配前硬上限，严禁将 `U+2028` / `U+2029` 视作行边界；传输编码器 MUST 按协议方言显式开关空行容忍策略，标准 JSON-RPC 2.0 轨道 MUST 拒收空行并触发格式错误断连；驱动错误 MUST 提供协议中立的风控/鉴权分类提示。宿主通过 `auriga-harness-runtime` 装配运行库内置的通用标准 ACP 默认引擎与 `DriverPluginRegistry` 逻辑插件注册中心，按「命中已注册原生插件 100% 走原生、未注册走通用标准 ACP」执行静态绝对二分选路，严禁运行期单次请求报错时静默跨轨回退，且 MUST 拒绝明显属于他轨格式的原生会话标识；停机时 MUST 排空多驱动后端资源。

#### Scenario: 严格 LF 分帧、方言空行开关、跨轨会话隔离与风控分类

- **WHEN** 下行标准 JSON-RPC 2.0 管道分别收到包含 `U+2028`/`U+2029` 字符的合法 JSON 行、连续空行心跳以及协议层受限错误；或调用方在命中原生插件后建连失败或向标准 ACP 轨道传入明确属于他轨前缀的原生会话标识时
- **THEN** 严格 `\n` 分帧 MUST 将含 `U+2028`/`U+2029` 的行保持完整而不提前截断，标准 JSON-RPC 2.0 空行 MUST 触发 `InvalidPayload` 断连（开启空行容忍的方言则安全跳过），错误分类提示 MUST 准确保留风控或鉴权语义，且宿主 MUST 严禁运行期静默跨轨回退并在传入跨轨会话标识时返回 `CapabilityUnsupported`

### Requirement: 会话调度、反向权限审批透传与未知能力报错

下行驱动 SHALL 支持标准 ACP 会话创建、恢复、加载、提示词提交、取消及超时控制，在同一连接无损透传主/子原生 `sessionId` 更新与反向权限审批并精准回送裁决；对不支持能力或未声明委托 MUST 返回明确错误且不中断会话。控制与 v2 插入确认维持短请求超时（默认 `30` 秒），回合等待与前台排空统一由支持三元组超时的独立流式看门狗托管（空闲静默默认 `10` 分钟 / `600` 秒，超期仅发射纯内存态软提示 `TurnIdleWarning` 并撤防而不自动强杀健康 ACP 子进程；新流式增量或进入审批/提问挂起时发射 `TurnIdleWarningCleared`；审批超时默认 `None` 挂起并在归零后重起算，设 `Some(duration)` 时按有限审批超时触发失败）；本地软取消 MUST 非阻塞立即返回并由后台泵在宽限期届满后异步强杀僵死进程组。

#### Scenario: 完整会话生命周期与反向权限审批透传

- **WHEN** 调用方创建会话、提交提示词并在执行期间收到 Harness 发出的主会话或子会话原生 `sessionId` 的流式通知及反向权限审批请求后回送授权选项或触发取消时
- **THEN** 驱动 SHALL 按序交付全部带原始 `sessionId` 的流式事件、将原始权限选项列表透传给回调并回传选定裁决，且取消操作 SHALL 在规定超时内中断执行或显式返回取消终态
- **AND** 宿主在建连后 MUST 绑定原生根会话，紧随会话建立响应的审批请求也按来源 `sessionId` 判定归属。单会话模式仅接受匹配原生根会话的审批。主子会话树还接受来自已验证且已发布委派的子会话审批。来源未绑定到根会话或此类子会话时，宿主 MUST 按原请求 ID 回复 `cancelled` 且不创建审批卡。宿主只有在下行回复提交后才确认客户端裁决生效，审计最终裁决 MUST 与回复提交结果一致
- **AND** 对于 ACP v2 `subagent_update`，宿主 MUST 用通知外层 `sessionId` 绑定已知父会话，用更新内层非空 `sessionId` 绑定子会话。后续状态更新不得改变已绑定的父会话。子回合终态 MUST 保持子会话作用域，且同一终态的重复通知不得结束根回合或重复结束子回合。
- **AND** 当本地调用取消请求时，`cancel()` MUST 仅推送软中断帧并立即返回而不阻塞等待宽限期；若受管子进程在宽限期届满后仍未收敛终态，后台会话泵 MUST 异步强杀整棵受管进程组并以失败/通道关闭收口会话（不留存失效句柄）。

#### Scenario: 未知或不支持能力的明确报错与超时收口

- **WHEN** 对端 Harness 返回方法未找到或未声明支持恢复加载能力，或在指定超时窗口内未响应初始化与会话请求时
- **THEN** 驱动 MUST 分别返回明确的能力不支持错误与超时错误，且不得将不支持的能力伪装为成功或默认放行权限

#### Scenario: ACP v2 插入确认与前台回合终态顺序独立

- **WHEN** v2 Harness 在提示词确认之前或之后发送同一会话的前台工作状态迁移、文本增量与终态时
- **THEN** 宿主 SHALL 保持模型与用户消息归属，按到达顺序交付模型增量。成功提交后仅在同一会话从有效前台活动回到 `idle` 时结束回合一次，初始或重复 `idle` 不产生回合终态。协议错误、连接关闭或等待超时必须有明确结果
- **AND** 当前已有自主前台活动时，宿主 MUST 延后下一提示词的下行提交，并继续处理本机对旧活动的审批和取消

#### Scenario: 回合流式看门狗活跃重置、在途审批免计时挂起与未绑定噪声隔离

- **WHEN** 长回合或人工审批过程持续时间超过短请求超时窗口，且期间分别出现以下情形：（1）ACP v1 或 v2 持续产出归属根会话或已登记子会话的流式更新；（2）主会话或已委派子会话存在待决反向权限审批挂起等待人工裁决或对端取消（含配置 `approval_timeout: None` 挂起与 `Some(duration)` 有限超时）；（3）仅收到未绑定外部会话的无效更新而无有效流式进展且配置静默窗口到期，随后中途恢复新流式输出或结束回合时
- **THEN** 持续收到有效归属更新期间回合看门狗 MUST 不断重置并完成执行；存在合法待决审批且 `approval_timeout` 为 `None` 时看门狗 MUST 挂起并在归零后按完整空闲窗口重起算，配置为 `Some(duration)` 且超期时 MUST 触发 `FatalApprovalTimeout` 失败，未绑定来源被拒审批不得挂起看门狗；默认 `600` 秒无有效进展且无合法挂起审批到期时 MUST 仅发射 `TurnIdleWarning` 内存软提示并保持子进程健康存活（绝不自动强杀），中途恢复新输出或挂起时 MUST 立即发射 `TurnIdleWarningCleared`（仅 v2 插入确认超过短请求超时仍按超时错误收口）

#### Scenario: 含 Unicode 转义与非字符串干扰字段的子会话委派热路径保真

- **WHEN** 下行流式更新高频推送包含大体积 ANSI `\u001b`（或非 ASCII Unicode）转义的常规更新，以及穿插推送含 JSON 转义/Unicode 转义字符串、`null`、重复键（含 Unicode 转义覆写键）或非字符串干扰字段的标准 v2 `subagent_update` 与传统 `subagent_delegated` 委派通知时
- **THEN** 宿主字节预筛 MUST 对不含 `"subagent_"` 且不含非 ESC 的 ASCII 十六进制转义（`\u00XX`）的常规大体积 ANSI 更新直接短路跳过 JSON 解析，同时对含明文 `"subagent_"` 或潜在 ASCII Unicode 转义（含转义重复键与嵌套键）的载荷降级进入 last-wins 借用解析器无损识别全部有效子会话委派与路由，并保持不伪造无有效子身份的畸形委派

### Requirement: 外部标准 ACP 服务端无版本绑定兼容边界

下行驱动对 Pi 等任意外部 Harness 均 MUST 统一通过显式配置的原生可执行入口以标准 ACP stdio 接入，严禁绑定或锁定特定 Pi 版本号、严禁将 Pi RPC 或终端文本输出当作 ACP、亦严禁经隐式 Shell 包装兜底；若对端输出非 ACP 格式内容导致初始化失败，驱动 MUST 立即拒绝建连并确定性回收受管进程树；当对端在标准会话中反向发起未在客户端能力中声明的委托方法（如文件读写或终端执行）时，驱动 MUST 严格回送标准方法未找到错误并保持既有会话通信继续运行。

#### Scenario: Pi 外部标准 ACP 接入与非 ACP 拒绝回收

- **WHEN** 分别接入提供合规 v1 ACP 握手并反向尝试未声明委托调用的模拟 Pi ACP 服务端，以及返回非 ACP 文本或 RPC 响应的异常进程时
- **THEN** 合规接入 SHALL 对未声明委托返回标准方法未找到错误且正常完成本轮对话流式输出，不要求任何版本号白名单；非 ACP 输出进程 SHALL 在建连阶段立即被拒连且受管进程组彻底回收无残留

### Requirement: 原始扩展保真、大数不失真与诊断脱敏

下行驱动反序列化与转发标准 ACP 载荷时 MUST 无损保留未知扩展字段与超过 53 位精度的大整数字面量词法；驱动产出的任何公开错误、标准错误诊断摘录与调试输出 MUST 严禁泄漏提示词正文、工具参数内容或环境密钥，且与上行客户端协议契约保持零直接依赖耦合。

#### Scenario: 未知扩展字段与大整数原样透传及错误脱敏

- **WHEN** ACP 消息携带未知扩展属性与超过 `2^53 - 1` 的精确大整数字面量，且随后触发协议错误或 stderr 异常输出时
- **THEN** 下行驱动向上层交付的载荷 MUST 原样保留未知扩展键值与大整数原始词法，且错误显示字符串与诊断输出长度受控且不含提示词正文或敏感凭据

### Requirement: 标准 ACP 原生会话列举与原生删除方法

下行 ACP 驱动 MUST 支持标准 `session/list`（含分页游标 `cursor` 与 `nextCursor` 及每项原生会话的 `sessionId`、`cwd`、`title`、`updatedAt`）与 `session/delete` 方法的发送与无损扩展编解码；反序列化时 MUST 无损保留未知扩展字段与大整数原始词法，并在对端 Harness 返回方法不存在（`-32601`）时精确映射并返回能力不支持错误而不静默忽略。

#### Scenario: 标准 `session/list`、`session/delete` 扩展保真与 `-32601` 能力不支持透传

- **WHEN** 向下行标准 ACP 子进程发送 `session/list` 分页请求与 `session/delete` 请求，并在“对端返回带未知扩展字段成功结果”和“对端返回 JSON-RPC `-32601` 方法未找到”两种情况下校验响应时
- **THEN** 成功响应 MUST 无损保留所有会话字段与未知扩展键值；当对端返回 `-32601` 时，驱动 MUST 明确返回 `CapabilityUnsupported` 错误而不得伪造成功结果

### Requirement: 已转正附件块按对端能力分级下行透传与单帧防爆

下行适配器发送包含已转正附件标识列表的提示词时，MUST 通过内部 `root_session_id` 结合 `session_blob_refs` 与存储元数据强校验目标附件归属当前根会话且为未压缩非临时 `attachment` 类别，随后在不阻塞会话泵的前提下按对端能力、单请求总内联字节预算（`2 MiB`）与单行安全上限分级组装标准 ACP `image`、内嵌文本 `resource` 或 `resource_link` 块；严禁静默丢弃附件、跨会话越权读取、伪造主动载荷 MIME 或透传 `cm-*`/`tz-*` 内部存储前缀，违规或超限 MUST 拒绝下发且不中断健康会话连接。

#### Scenario: 按对端能力与 2 MiB 阈值分级透传图像、文本与资源链接并守住 4 MiB 单帧上限

- **WHEN** 已授权客户端提交携带已转正附件的提示词，分别对接：（1）声明支持 `image` 与 `embeddedContext` 的 Harness 提交总内联体积 `<= 2 MiB` 合法光栅图（PNG/JPEG/GIF/WebP）与合法 UTF-8 文本附件；（2）提交 `> 2 MiB` 大附件、多附件累计超过内联预算或普通二进制文件而对端支持 `resourceLink`；（3）工作区与持久化存储位于包含空格/Unicode 及 Windows 盘符或 UNC 路径的目录时
- **THEN** 场景（1）MUST 按对应标准 ACP `image`（Base64 + 魔数 MIME）与 `resource`（URI + `text/plain; charset=utf-8` + 正文）内容块下发；场景（2）MUST 自动降级为标准 `resource_link`（含合法 `file://` URI、安全 MIME、`name` 与 `size`）；场景（3）产出的 `file://` URI MUST 符合跨平台规范且全部出站单行 JSON-RPC 帧均严格小于 `4 MiB` 硬上限

#### Scenario: 能力不支持、伪造主动载荷与非法或缺失附件的明确拒绝

- **WHEN** 提交的提示词分别携带：（1）伪造扩展名但魔数为 SVG/HTML/XML 的主动文本载荷（对接仅声明 `image` 或同时支持 `embeddedContext` 的不同能力组合）；（2）超出 `resourceLink` 与内联能力声明的不支持组合；（3）跨会话其他会话的合法附件标识、内联媒体 `cm-*`、压缩帧 `tz-*`、未转正临时 Blob、路径穿越、不存在的附件标识或使整帧即使全部降级为 `resource_link` 仍超出单行安全上限的批量附件时
- **THEN** 主动载荷 MUST 绝不被伪装为图像 MIME 走 `image` 块下发；能力不支持时 MUST 返回 `CapabilityUnsupported`；跨会话越权、内部存储前缀、临时或超限附件 MUST 在写入下行连接前被拒绝返回 `InvalidRequest`；上述任一拒绝均不得污染日志敏感正文，亦不得销毁原本健康的活跃会话连接

### Requirement: 声明式 HarnessDescriptor 接线与无门控并发直通

宿主适配器 MUST 通过 `DriverPluginRegistry` 与声明式 `HarnessDescriptor` 统一管理原生插件（如 `codex`）与通用标准 ACP 集成：按 `custom_program -> AURIGA_*_CMD -> PATH` 解析入口并在 Windows 拦截 `.cmd`/`.bat`；全新冷启动仅自动接入本机已装项且不覆盖老用户存量配置；支持声明式 `displayName`、`customArgs`、`source` 透传、防注入及内置受保护项不可移除的 `harness_config_remove`；换代严格遵守白名单（仅路径/参数/停用/移除/重载 env 触发 `Draining`），且零并发门控。

#### Scenario: 声明式描述符解析、Windows 批处理拦截与超原配额并发直通

- **WHEN** 依次验证以下行为：（1）检查 `codex`（原生插件 `SharedServer`）、`agy`/`pi`（标准 ACP）描述符、`custom_program > AURIGA_*_CMD > PATH` 解析优先级及 Windows `.cmd`/`.bat` 拦截；（2）在全新空配置目录冷启动并注入仅含部分工具的 `LoginEnvProvider` `PATH` 快照，对照存在既有 `harness-config.json` 的老用户目录启动；（3）提交合法声明式 ACP（含 `displayName`、`customArgs`、`source: declarative_acp`）并验证子进程实收参数列表，同时测试非法 `harnessId`、含控制字符 `customArgs`、试图以 `declarative_acp` 覆写 `"codex"`、试图 `harness_config_remove("codex")` 与合法移除自定义声明式项；（4）加载含历史并发字段的旧版配置并仅修改 `displayName`/`defaultPermissionMode` 对比修改 `customProgram`/`customArgs` 时
- **THEN** 场景（1）各描述符严格返回各自默认轨道、`NativeLifecycle` 与最小子命令，Windows `.cmd`/`.bat` 拦截为 `InvalidRequest`；场景（2）冷启动仅自动接入本机 `PATH` 已装项且未装目录项留在 `availableCatalog`，老用户存量配置 100% 保留；场景（3）合法声明式集成精确无 Shell 透传 `customArgs`，全部越权/注入/覆盖内置项返回 `InvalidRequest`，`harness_config_remove` 对内置受保护插件返回 `removed: false` 且保留配置、对声明式项真实移除；场景（4）非白名单字段变更零换代、白名单字段变更触发平滑 `Draining` 换代，超原配额并发会话全部无门控直通放行

### Requirement: 标准 ACP 外部只读 Singleflight 去重即用即关

标准 ACP 轨道的外部会话列举（`list_external_sessions`）与预览（`preview_external_session`）MUST 仅保留基于规范化工作区路径的同键并发 `Singleflight` 去重合并（Leader 失败或宿主停机取消时自动唤醒全部等待方）；每次只读 RPC 与事件排空完成后 MUST 立即优雅关闭下行连接并整树回收子进程，保持零后台常驻读池与双库零写入。

#### Scenario: 外部只读同键 Singleflight 去重、即用即关与停机归零

- **WHEN** 清零拉起计数后，针对标准 ACP 模拟桩同键并发发起 `5` 次 `external_sessions_list` 或 `external_session_preview`（包含等效工作区路径写法 `ws` 与 `ws/.`，以及 Leader 返回 `-32601`/RPC 错误或挂起时触发 `HeadlessHost::shutdown()`），并对照异键查询与超体积跨会话噪声预览、完成后核对 OS 进程表 PID、双库状态及源码树时
- **THEN** 同键并发请求严格仅拉起 `1` 次子进程且所有调用方获取一致结果（Leader 异常或停机取消时全部等待方即刻唤醒返回），查询完成后 OS 子进程立即退出归零、无常驻热读连接、`read_pool.rs` 物理不存在、`PreviewScopeTracker` 精确隔离噪声且控制帧 `< 256 KiB`、`transcript.db`/`control.db` 保持零写入

### Requirement: 下行风控与鉴权错误单次脱敏透传且零跨会话熔断锁死

当受管下行 Harness 返回 `401`/未认证、`403`/`Terms of Service`/`suspended` 受限或 `429`/配额与速率限制信号时，宿主适配器 MUST 仅在当次调用或回合中将其脱敏分类映射为 `HarnessAuthRequired`、`HarnessTosRestricted` 或 `HarnessQuotaExhausted` 向上报告并确保错误正文与日志零泄漏秘文；系统 MUST 严禁切入跨会话持久 `Open` 熔断锁死状态，绝不阻断后续新建、恢复或只读请求。

#### Scenario: `401`/`403 ToS`/`429` 单次分类脱敏透传且不阻断后续新建、恢复与外部只读调用

- **WHEN** 下行标准 ACP 模拟桩依次在包含合成秘文哨兵的错误响应或瞬态退出 `stderr` 中触发 `401 Unauthorized`、`403 Terms of Service restricted` 与 `429 Quota exhausted`，随后立刻将模拟桩切回正常响应并针对同一 `harness_id` 发起新建会话、恢复会话与外部只读查询时
- **THEN** 当次调用/回合精确返回 `HarnessAuthRequired`、`HarnessTosRestricted` 或 `HarnessQuotaExhausted`；紧随其后的新建、恢复与只读请求全部直通放行拉起新子进程正常完成，且全部错误文本与日志中合成秘文出现次数严格为 `0`

### Requirement: Google Antigravity (`agy`) BYO-CLI 零凭证触碰、登录环境原样透传与完整子代理边界

宿主与下行 ACP 驱动对 Google Antigravity（`agy`）MUST 仅通过无 Shell 受管子进程拉起官方 CLI（默认参数 `["acp"]`），严禁读取/缓存 Antigravity 认证目录或执行多账号池化轮询；除底层受管进程原语统一剥离 Auriga 内部 IPC 线索外，宿主 MUST 原样透传宿主机 `LoginEnvSnapshot`，且不对合法拓扑内的跨子代理委派施加递归深度上限或速率限流拦截。

#### Scenario: `agy` 原样透传登录环境、剥离内部 IPC 线索、零凭证读取与无拦截完整子代理透传

- **WHEN** 配置 `agy` 受管命令（注入常规宿主机环境变量、内部 IPC 线索环境变量与隔离诱饵认证文件）并运行标准 ACP v2/v1 会话，期间连续触发递归深度大于 `3` 层（如 `4` 层）与 `10` 秒内超过 `16` 次（如 `20` 次）的嵌套及突发合法子代理委派与子审批，随后检查子进程继承环境与全部 `auriga.log*` 时
- **THEN** 下行仅剥离 `AURIGA_LOCAL_IPC_*` 等内部通道线索并原样透传其余 `LoginEnvSnapshot` 环境变量，严禁额外环境过滤或读取用户认证目录；v2/v1 完整 Agent Loop 与超原深度/速率阈值的合法子代理树及反向审批 100% 完整透传不误拦截、维持 `SessionActor` 有序，停机后进程树归零且日志零泄露秘文哨兵

### Requirement: Codex App Server 原生协议驱动与无帧头 JSONL 分帧握手

下行驱动 MUST 经无 Shell 受管进程原语直连原生 `codex app-server`（`stdio` v2 Thread/Turn），在保持 `4 MiB` 分配前硬上限与严格 `b'\n'` 切分前提下允许入站帧省略 `"jsonrpc"`（若存在则 MUST 为 `"2.0"`）、出站帧省略 `"jsonrpc"` 并跳过纯空白心跳；建连 MUST 先完成 `initialize` 再立即发送无 `id` `initialized` 通知（失败则整树回收）；反序列化 MUST 兜底未知字段/枚举与大数，`-32601` 精确映射 `CapabilityUnsupported`，其余错误保留风控提示并严禁泄漏敏感正文。

#### Scenario: 无帧头 JSONL、双阶段握手与未知扩展/枚举前向容错

- **WHEN** 下行连接分别面对：（1）合规的原生 `codex app-server` 服务端在 `initialize` 后要求收到无 `id` `initialized` 通知才放行 `thread/start`，且期间发送省略 `"jsonrpc"` 字段的帧、空行心跳、含 `U+2028`/`U+2029` 的合法文本以及超出 `4 MiB` 的超长行；（2）未完成握手即关闭或拒绝的服务端；（3）在回合通知与 `ThreadItem` 附带未知实验通知方法、未知 `ThreadItem` 类型、未知 `CodexTurnStatus` / `CollabAgentStatus` / `CollabAgentTool` 枚举值、多层未知扩展字段及超 53 位大整数字面量的服务端；以及（4）返回 `-32601`、鉴权/限流/配额/策略错误或含敏感路径与密钥哨兵 `stderr` 的服务端时
- **THEN** 合规连接 MUST 严格按 `initialize` -> `initialized` 顺序完成握手且不因省略 `"jsonrpc"`、空行或 `U+2028`/`U+2029` 断连，超长行 MUST 在分配整行前拦截拒绝并返回 `LineTooLarge`；握手失败 MUST 立即彻底回收受管进程组；未知通知、未知 `ThreadItem`、未知枚举与扩展字段及大整数词法 MUST 被安全兜底或保留而绝不导致断连；`-32601` MUST 映射为 `CapabilityUnsupported`，其余错误保留风控提示且输出严格脱敏

### Requirement: Codex 原生线程生命周期、无重放同步预览与降级删除

原生 Codex 驱动暴露给控制面的原生会话标识 MUST 幂等冠以 `codex-thread:` 前缀并在下行前还原 `threadId`；`start_session`/`resume_session` 分别映射 `thread/start`/`thread/resume` 并原子绑定根路由；外部列举、无重放同步预览（`thread/list`、`thread/read(includeTurns: true)`）、删除、派生、回退与模型列举均 MUST 直接复用节点级唯一共享守护执行一元 RPC（零 `CodexReadWarmer` 读池及零残留读池 TTL 兼容接口）。会话停机卸载时 MUST 先注销本地路由再发送有界超时 `thread/unsubscribe`（`-32601`/断连忽略）并清理临时目录，绝不关闭共享守护；删除 MUST 优先调 `thread/delete`，仅 `-32601` 时降级 `thread/archive`。仅 `thread/delete` 成功时 MUST 报告原生删除成功，本地硬删除结果独立报告。

#### Scenario: 原生会话创建/恢复、无重放预览与 delete 优先降级 archive

- **WHEN** 宿主针对 `"codex"` 原生轨道依次执行外部会话分页列举、`thread/read(includeTurns: true)` 同步预览、新建与恢复线程（均以 `codex-thread:` 前缀返回与传入，且 `thread/start` 响应同批紧跟反向审批）、会话句柄卸载（`shutdown()`），以及在“支持 `thread/delete`”、“仅支持 `thread/archive`（`thread/delete` 返回 `-32601`）”、“两者均返回 `-32601`”和“返回非 `-32601` 错误”四种服务端下调用 `delete_native_session` 时
- **THEN** 分页列举、同步预览、删除与新建/恢复线程 MUST 复用节点级共享守护连接，零流式事件重放且仅完成单次共享 `initialize` 握手；`OnResponseSync` MUST 在读线程原子绑定根路由；会话句柄停机时 MUST 先注销本地路由再发送有界超时 `thread/unsubscribe` 且保持共享守护进程持续存活；删除操作 MUST 优先调 `thread/delete`，仅在 `-32601` 时降级 `thread/archive`，归档成功 MUST 将原生删除结果记为 `false`，均不支持返回 `CapabilityUnsupported`，非 `-32601` 错误直接向上传播

### Requirement: Codex 原生回合、无损中断保活、动态审批盲透传与子智能体委派树

原生 Codex 回合通过 `turn/start` 提交并受 `TurnIdleWatchdog` 监管（默认 `600` 秒静默仅发射内存软提示 `TurnIdleWarning` 而不强杀守护，新输出或挂起发射 `TurnIdleWarningCleared`）；本地 `cancel()` MUST 非阻塞投递 `turn/interrupt`，宽限期内未收敛时仅剥离故障路由并上报 `Failed`，绝不株连强杀同共享守护其他健康并发会话；反向审批 MUST 零丢项投影 `availableDecisions`（缺失兜底 4 项）并盲透传原始决策 JSON，响应撤回并投影子智能体树。

#### Scenario: turn/interrupt 保活复用、宽限期强杀、四态审批与子智能体多路路由

- **WHEN** 原生 Codex 会话在运行期间分别经历：（1）执行中途触发 `cancel()` 并在宽限期内收敛为 `interrupted`，随后同一会话提交第二轮提示词；（2）单会话挂起并忽略 `turn/interrupt` 直至跨越 `soft_cancel_grace_timeout`，同时同共享守护上存在另一并发健康活跃会话且后续继续创建新会话；（3）根线程与 `collabAgentToolCall` 派生的子线程并发推送增量与审批（覆盖新版带自定义规则对象 `availableDecisions` 盲透传、老版本缺失 `availableDecisions` 安全回退 4 项、对端 `serverRequest/resolved` 撤销、未绑定 `threadId` 越权审批与未实现 `ServerRequest`）；（4）审批期间触发 `approval_timeout: None` 挂起、`Some(duration)` 有限超时及 `600s` 静默软提示（无有效输出不杀守护）时
- **THEN** 场景（1）`cancel()` MUST 立即返回且第二轮继续复用同一存活共享守护进程组（同 PID）；场景（2）故障会话路由 MUST 被剥离并上报 `Failed`，同共享守护进程组保持健康存活（同 PID，绝不标 `Draining`），并发健康会话与后续新会话正常执行；场景（3）带 `availableDecisions` 时 MUST 零丢项投影并按原始决策 JSON 词法盲透传回写，缺失时回退标准 4 项 `accept`/`acceptForSession`/`decline`/`cancel`，未绑定来源直回 `cancel`、未知反向请求回 `-32601`；场景（4）静默超期仅发软提示绝不强杀共享守护，仅显式有限 `approval_timeout` 超时触发失败

### Requirement: Codex 原生附件安全透传（image Data URL 与受控临时 localImage）

原生 Codex 驱动 MUST 校验 `root_session_id` 与 `session_blob_refs` 附件归属并拒绝内部或非法 ID、超限和不支持的附件。预算内光栅图以 `image` Data URL 下发，超出内联预算的光栅图以带安全扩展名的独立 `localImage { path }` 副本下发，写入及交付后均保持宿主启动普通用户私有读写（Unix 为 `0600`），不得将副本回写正本或跨交付复用，合法 UTF-8 文本转 `text`，主动载荷不得伪装为图片。暂存目录为受 `host.lock` 保护的 `runtime/staged-attachments/codex/`，支持受控回退。正常或取消终态后 MUST 按回合独立保留副本 30 秒（测试可缩时）再异步清理。停机或下行断连 MUST 收束会话清理任务，有界处理占用的文件。启动 MUST 持锁清扫本实例受控及旧版暂存目录中的孤儿。所有清理 MUST 保留原文件、永久 Blob 和其他实例的副本。

#### Scenario: 小图 Data URL、大图受控临时 localImage 清理与主动载荷拦截

- **WHEN** 已授权原生 Codex 会话提交携带（1）预算内小尺寸光栅图与合法 UTF-8 文本，（2）超出内联预算的大尺寸合法光栅图，或（3）伪造扩展名的 SVG 或 HTML 主动载荷、跨会话、未转正、`cm-*` 或 `tz-*` 附件的回合
- **THEN** 场景（1）下发 `image` Data URL 与 `text` 项。场景（2）可读写副本位于 `<data_dir>/runtime/staged-attachments/codex/`，经 `localImage` 下发，改写副本不影响原件、永久 Blob、其他回合或下一次交付，工作区和系统临时目录不产生副本。场景（3）的合法 UTF-8 主动文本仅可作为 `text` 下发，越权或非法附件在出站前拒绝，活跃连接保持健康

#### Scenario: 正常终态、取消与连续回合的副本隔离

- **WHEN** 连续运行两个带暂存附件的回合，分别收到正常与取消终态，第一回合的追加输入回执可能迟到或超时，旧回合终态也可能重复到达
- **THEN** 各回合副本 MUST 在自身宽限期内可用，到期后清理，重复处理已删除的副本安全。回执迟到或超时的副本仍按预期回合归属处理，旧终态不会开启下一回合的宽限计时

#### Scenario: 会话退出、有界回收与宿主持锁启动清扫

- **WHEN** 正在等待清理时遇会话停机或下行断连，部分暂存文件暂时或持续被占用，随后宿主持锁冷启动且另一实例仍有活跃附件
- **THEN** 退出 MUST 取消等待、等候已开始的清理并回收本会话目录。短暂占用解除后完成回收，持续占用的有界重试结束后留给启动清扫。启动仅处理本实例受控目录下的孤儿，原文件、永久 Blob 和其他实例的活跃副本保留

### Requirement: DriverPluginRegistry 绝对二分选路与零暗中滑轨

宿主下行驱动选路 MUST 由 `auriga-harness-runtime` 统一管理，仅保留内置通用标准 ACP 默认引擎与 `DriverPluginRegistry` 逻辑插件注册中心：
1. 凡命中 `DriverPluginRegistry` 中已注册原生插件的 `harnessId`（如 `"codex"`），建连、回合与只读请求 MUST 100% 路由至对应原生插件（如 `codex app-server --stdio`）；原生二进制缺失、未就绪或运行期返回协议错误时，宿主 MUST 直接报错引导，严禁滑轨回退至通用标准 ACP；
2. 未命中原生插件的 `harnessId`（含 `pi`、`agy` 与声明式自定义集成）一律路由至通用标准 ACP 默认引擎；
3. 生产宿主 MUST 彻底清退 `DriverTrack::Auto`、`AURIGA_CODEX_DRIVER` 与 `AURIGA_CODEX_ACP_CMD` 环境变量逻辑；对 `codex-thread:` 与 `acp:` 跨轨会话标识的隔离拦截继续严格生效。

#### Scenario: Auto 默认优先原生、环境变量回退 ACP 与禁止运行期静默切轨

- **WHEN** 分别执行以下测试：（1）`harnessId == "codex"` 命中已注册原生插件（覆盖二进制存在、二进制缺失/禁用及注入已废弃环境变量 `AURIGA_CODEX_DRIVER=acp` / `AURIGA_CODEX_ACP_CMD`）；（2）未注册在原生插件表的自定义声明式 `harnessId`（如 `"custom-acp"`）；（3）`"codex"` 原生建连或 `thread/start` 返回协议错误；（4）向 `StandardAcp` 传入 `codex-thread:` ID 或向 `Native` 传入 `acp:` ID 时
- **THEN** 场景（1）100% 静态路由至 Codex 原生插件（缺失直接报错、废弃环境变量完全被忽略）；场景（2）全部路由至通用标准 ACP 默认引擎；场景（3）直接返回失败绝不滑轨切换；场景（4）前置拦截并返回 `CapabilityUnsupported`

### Requirement: Codex App Server 原生超集协议指令与遥测通知解析

`auriga-harness-protocol` 中的 `codex_app_server` 引擎 MUST 支持在 `turn/start` 携带可选 `effort`、发起 `turn/steer`（强制携带活跃 `expectedTurnId`）、`thread/fork`、`thread/revert`（传递 `{ threadId, beforeTurnId }`，遇 `-32601` MUST 精准返回 `CapabilityUnsupported` 而不猜测退回参数不兼容的旧 `thread/rollback`）与 `review/start`（`delivery: "inline"` 及四类目标），并防御性解析服务端推送的 `turn/diff/updated`、`item/fileChange/patchUpdated`、`thread/tokenUsage/updated` 与 `thread/reverted` 通知；全部新增模型 MUST 对未知扩展与新增字段保持前向容错且对敏感路径、Diff 内容与提示词正文的错误/日志输出持续脱敏。

#### Scenario: 原生超集 RPC 线格式往返、`-32601` 精确映射与遥测通知容错脱敏

- **WHEN** 在 `codex_app_server` 协议与跨进程驱动测试中分别校验 `turn/start(effort)`、`turn/steer(expectedTurnId)`、`thread/fork`、`thread/revert(beforeTurnId)`、`review/start` 的线格式往返、`-32601` 错误返回、含未知额外字段的 `turn/diff/updated` / `item/fileChange/patchUpdated` / `thread/tokenUsage/updated`（含大数/未知字段）解析及含合成路径与代码 Diff 哨兵的协议错误格式化时
- **THEN** 出站 JSONL MUST 省略 `"jsonrpc"` 且字段名与实机 `codex app-server` v2 Schema 精确一致；`thread/revert` 返回 `-32601` MUST 映射为 `DriverError::CapabilityUnsupported`（绝不错误调用 `thread/rollback`）；未知变体或未知字段 MUST 不导致断流，且错误日志与 `Display`/`Debug` 输出 MUST 零泄漏补丁文本与文件路径

### Requirement: 双轨静态能力矩阵、严格不虚报不静默丢弃与 `DriverRegistry` 接入范式

`HostHarnessAdapter`、`AcpBackend` 与 `CodexAppServerBackend` MUST 按静态选定轨道（通用标准 ACP 默认引擎 vs `DriverPluginRegistry` 已注册原生插件）精确返回各自真实的 `HarnessCapabilities`（标准 ACP 轨如实声明不支持原生 `effort`/`steer`/`fork`/`revert`/`review`/结构化 `FileDiff`/`TurnUsage`，Codex 原生轨按实测能力声明支持并开放可配置 `supportedEfforts`）；当请求携带当前生效轨道不支持的 `effort` 或超集操作时，驱动层 MUST 显式返回 `CapabilityUnsupported` 并严禁静默丢弃参数或跨轨切换；同时仓库架构文档 MUST 沉淀标准化的「通用 ACP 默认引擎 + `DriverPluginRegistry` 插件扩展」接入范式，供后续原生方言驱动低成本复用。

#### Scenario: 能力声明诚实性、不支持能力显式拒绝与双轨选路能力一致

- **WHEN** 分别查询未注册原生插件的标准 ACP 驱动与已注册原生 Codex 插件的 `HarnessCapabilities`，并向不支持 `effort`、`steer`、`fork`、`revert` 或 `review` 的标准 ACP 驱动提交对应超集请求时
- **THEN** 标准 ACP 轨 MUST 如实上报不支持原生超集且调用超集能力 MUST 立即返回 `CapabilityUnsupported`（不得静默丢弃 `effort` 或伪装成功）；Codex 原生插件诊断与运行时配置视图 MUST 精确呈现其原生 `DriverTrack::Native` 能力矩阵（不依赖任何已废弃的 `AURIGA_CODEX_DRIVER`/`AURIGA_CODEX_ACP_CMD` 开关）

### Requirement: 分轨道权威模型与权限模式能力上报

下行驱动 MUST 按真实探测与握手结果权威填充 `HarnessCapabilities`，严禁硬编码静态假模型名单、CLI 权限标志或触碰认证目录。Codex 原生插件冷态未拉取或 `-32601` 时 `models` MUST 保持 `[]`，仅只读解析受控 `config.toml` 作为观测默认基线（不反写覆写）；标准 ACP 对端未显式声明默认项时 `defaultModel` / `defaultPermissionMode` MUST 保持 `None`（绝不拿列表首项兜底），合法不在列 `defaultModel` 自动补入列表。

#### Scenario: Codex 原生轨、Antigravity 与 Pi 标准 ACP 轨权威能力精确匹配

- **WHEN** 分别查询并建连以下三类受管 Harness：（1）Codex 原生插件（覆盖未建连冷态、受控本机 `config.toml` 只读解析、`model/list` 返回 `-32601` 与正常返回、合法独立 `defaultModel`）；（2）在握手或会话响应声明 `modes` 与 `models` 的标准 ACP 服务端（分别测试显式声明默认项与未声明默认项）；（3）未声明 `modes` 与推理强度枚举的模拟 Pi 标准 ACP 服务端
- **THEN** Codex 原生插件冷态或 `-32601` 时 `models` MUST 为 `[]`（无静态假模型名单），上报三档原生 `permissionModes` 与受控 `config.toml` 观测默认值（不反写覆写）；标准 ACP 轨未声明默认项时 `defaultModel` / `defaultPermissionMode` MUST 保持 `None`（不拿第 1 项顶替），合法不在列 `defaultModel` 自动补入 `models`；Pi 轨 MUST 上报 `permissionModes == []` 与 `defaultPermissionMode == None`；全程零 API Key 读取或认证目录触碰

### Requirement: 会话级模型与权限模式运行期下行透传与状态生效

宿主与驱动 MUST 物理分离观测态（Observed）与显式覆写态（Override）以保护 Prompt Cache：新建仅透传非默认显式项（等于默认项传 `None`）；常规 `turn/start` MUST 对未改维度保持 `null`/省略且绝不隐式覆写 `approvalPolicy`；`resume`/`load` 观测结果仅刷新展示态，严禁回环覆写；`session_config_update` 支持任意合法自定义模型名（零白名单阻断）并按单维 Delta 下发。

#### Scenario: ACP `session/set_mode` 透传、`-32601` 拒绝与 Codex `turn/start` 策略生效

- **WHEN** 在活跃与恢复会话中依次执行：（1）使用空模型冷态与显式/默认参数创建 Codex 会话并执行常规回合 1；（2）调用 `session_config_update` 传入合法自定义模型名与权限档位并执行回合 2，随后检验标准 ACP `-32601` 拒绝分支；（3）通过 `thread/resume` 模拟底层返回与此前不同的 `model`/`sandbox`/`approvalPolicy` 观测值，然后执行常规回合 3 时
- **THEN** 场景（1）新建仅一次透传显式非默认配置（全默认时传 `null`），常规回合 1 `turn/start` 未改维度全为 `null`/省略且绝不隐式覆写 `approvalPolicy`；场景（2）合法自定义模型名无本地白名单拦截直接生效，仅改动维度按 Delta 透传且不重传未改维度（标准 ACP 遇 `-32601` 返回 `CapabilityUnsupported`）；场景（3）`resume` 观测值仅同步至展示摘要，次轮 `turn/start` 保持全 `null`/省略绝不回环覆写

### Requirement: 双轨结构化提问反向请求拦截、子会话透传与看门狗人工挂起协同

下行驱动引擎与宿主适配器 MUST 在标准 ACP 会话拦截 `elicitation/create`（配置处理器时于 `initialize` 声明表单能力），在 Codex 原生会话拦截 `item/tool/requestUserInput`，归一化为 `1..N` 子题与 `allowCustomInput`，透传根或经发布栅栏确认的子会话标识，并计入人工交互挂起计数暂停 `TurnIdleWatchdog`；未归属、非表单 `mode` 或短连接请求 MUST 立即拒绝且不计入看门狗；对端取消、断连或停机 MUST 立即清理并失败关闭；所有相关结构体 `Debug` MUST 脱敏隐匿题干、选项与回答正文。

#### Scenario: ACP 与 Codex 双轨反向提问归一化、子会话归属及两阶段响应回写

- **WHEN** 受管 ACP 子进程发起 `elicitation/create`（覆盖标准 `requestedSchema` 单选/多选/布尔/自由文本与多题 `questions` 扩展）或受管 Codex 子进程发起 `item/tool/requestUserInput`（含根线程与已发布子线程 `threadId`），上层回送提交裁决或取消裁决时
- **THEN** 驱动与宿主适配器 MUST 将合法请求归一化为带唯一 ID 与 `1..N` 子题结构的 `HarnessElicitationRequest`（子线程请求须等待发布栅栏并携带 `Some(subagent_session_id)`），在将编码后的 `{ "action": "accept", "content": ... }` / `{ "action": "cancel" }` 或 `{ "answers": ... }` 写入子进程 `stdin` 队列后回传 `response_committed == true`；非法参数、非表单 `mode` 或未知来源请求 MUST 立即拒绝且不递增在途计数；各结构体 `Debug` MUST 不包含题干、选项文本或自由补充正文

#### Scenario: 在途提问暂停看门狗防误杀、对端取消与停机自动清理

- **WHEN** 会话存在合法在途提问且等待用户作答时长超过 `turn_idle_timeout`，随后用户提交回答使驱动继续产生审批与输出；或者在作答前对端发送 `$/cancel_request` / `serverRequest/resolved`、连接断开或触发宿主停机时
- **THEN** 挂起期内 `TurnIdleWatchdog` MUST 不误杀进程，且提交回答后在途计数归零并按完整 `turn_idle_timeout` 重新起算以放行后续审批与回复；对端取消、连接断开或停机 MUST 立即递减在途计数、触发 `ElicitationCancelled` 或以取消裁决退出且不残留挂起任务或子进程

### Requirement: 双轨单向只读任务规划清单（`PlanChecklist`）映射与脱敏保真

下行驱动（标准 ACP 轨道与原生 Codex App Server 轨道）及宿主适配器 MUST 解析单向只读任务规划清单更新通知（标准 ACP `sessionUpdate: "plan" | "plan_update"` 与 Codex 原生 `turn/plan/updated`），在丢弃未绑定外部线程或空无效来源的前提下，按当前活跃作用域与回合以稳定条目键和覆盖合并语义投射为单条 `TimelineItemKind::PlanChecklist` 增量，严禁暴露反向修改接口；对于不含结构化条目的纯文本旧版 ACP 计划块 MUST 安全回退为思考过程条目以保持向后兼容，且全链路协议结构体 `Debug` 与运行日志 MUST 严禁泄漏计划标题或条目正文原文。

#### Scenario: 双轨计划通知解析、外部噪声隔离、回合原位覆盖与全链路脱敏

- **WHEN** 分别通过：（1）标准 ACP 下行流推送 `sessionUpdate: "plan"`（含 `entries` 数组与 `title`）及后续 `sessionUpdate: "plan_update"`（含嵌套 `plan` 对象、空数组清空与未知未来状态字符串），以及无结构化条目的纯文本 `"plan"` 通知（对比带 Markdown `- [ ]`/`- [x]` 勾选列表的纯文本）；（2）原生 Codex App Server 下行流推送携带 `explanation` 与 `plan`（覆盖 `pending`、`inProgress`、`completed` 与未知未来状态字符串）的根线程及已发布子线程 `turn/plan/updated` 通知，同时注入未绑定外部 `threadId` 的伪造 `turn/plan/updated` 噪声与包含敏感标题/步骤哨兵文本的载荷；（3）在同一活跃回合内连续发出两次计划进度更新并在下一回合发出新的计划更新，经 `SessionActor` 串行定序转发至实时流时
- **THEN** 标准 ACP 结构化清单与 Codex `turn/plan/updated` 均 MUST 映射为统一的 `PlanChecklistPayload`（未知条目状态前向映射为 `Unknown`）；标准 ACP 无条目纯文本非 checklist 载荷 MUST 回退保留为 `ReasoningBlock`，而有效 Markdown checklist 文本可解析为 `PlanChecklist`；未绑定外部 `threadId` 通知 MUST 被直接丢弃而不产生任何时间线或重设看门狗；同一回合内的多次计划更新经 `SessionActor` 定序后 MUST 复用相同稳定条目键（根会话 `t{turn_index}:plan`、子会话 `sub:{sub}:t{sub_turn}:plan`）与相同 `anchor_seq` 且 `DeltaMergeMode::Replace` 原位覆盖（跨回合生成新 `anchor_seq`），`is_complete` MUST 在条目非空且全部为 `completed` 时置为 `true` 否则为 `false`；全链路 `Debug` 输出与日志诊断 MUST 零泄漏标题与步骤文本原文

### Requirement: Codex 节点级单进程共享守护、中立空目录隔离、双代平滑换血与崩溃自愈

Codex 原生后端 MUST 按需懒启动全节点唯一常驻守护进程组，仅传最小参数 `["app-server", "--stdio"]`（禁私加调优参数）并绑定中立空目录；仅配置命中白名单（`customProgram`/`customArgs`/停用或移除/重载 env）才触发 `Draining` 平滑换代；空闲崩溃保持静默并透明 `thread/resume` 恢复；支持可配置全路由空置自动休眠（默认 `1800s`，`0` 关闭）及停机确定性回收。

#### Scenario: 跨多工作区并发单 PID 共享守护、Singleflight 懒启动、中立空目录与默认卸载延迟参数

- **WHEN** 宿主从零进程状态同时对 `>= 3` 个不同工作区或 Git Worktree 并发发起 `start_session`、外部只读查询及多轮提示词（含审批、提问与子智能体），采集受管 `codex app-server` 的 OS PID、启动参数与 `cwd` 时
- **THEN** 并发首次建连 MUST 被 `Singleflight` 合并为唯一 1 次 `initialize` 握手且底层始终保持严格唯一的 1 个 OS PID；守护进程 `cwd` MUST 为宿主机中立空目录而非任何业务工作区路径，默认参数 MUST 严格为 `["app-server", "--stdio"]`（**绝不注入 `-c thread_unload_delay_secs=5`**，用户显式 `-c` 原样透传）；多工作区全部会话事件、审批、提问与子智能体增量 MUST 零串台各自正常完成

#### Scenario: Worktree 归档与硬删除经 thread/unsubscribe 释放句柄且共享守护保持存活

- **WHEN** 在独立 Git Worktree 上运行原生 Codex 会话后，共享守护进程同时承载其他健康工作区会话或继续保持常驻，分别对该 Worktree 会话执行空闲卸载、`session_archive(cleanup_worktree: true)` 与 `session_delete_hard(cleanup_worktree: true)` 时
- **THEN** 会话停机路径 MUST 先注销本地路由并向共享守护发送有界 `thread/unsubscribe { threadId }`，同时保持共享守护进程继续存活（同 PID 未退出）；目标 Git Worktree 目录 MUST 在 Windows 与 Unix 下均结合平台层短重试无句柄占用冲突被立即彻底清除且其他工作区会话不受影响

#### Scenario: 配置变更双代平滑换血、空闲崩溃无感恢复与停机归零

- **WHEN** 共享守护处于稳定运行态时依次发生：（1）旧代共享守护上有在途活跃回合期间先修改 `defaultPermissionMode`/`displayName`（非白名单），再通过 `update_harness_config` 修改 `customProgram`/`customArgs`（白名单）或 `harness_reload_env` 引发世代递增，新会话随即创建并完成交互，随后旧代在途回合结束且会话关闭；（2）存在处于空闲阅读态的活跃 Codex 会话期间，底层共享守护进程意外崩溃退出，随后用户再次向该空闲会话发送新提示词；（3）最后触发 `HeadlessHost::shutdown()` 时
- **THEN** 场景（1）非白名单变更 MUST 保持同 PID 零重启；白名单变更后旧代在途回合 MUST 保持不中断并在其全部路由归零后自动销毁旧 PID，新会话 MUST 立即切入新拉起的新代 PID；场景（2）共享守护崩溃时该空闲会话 MUST 不发出错误流帧保持无感静默，并在下次发送提示词时自动拉起新共享守护进程并通过 `thread/resume` 透明恢复完成新回合；场景（3）宿主机停机 Step 3 返回后全部活跃与 `Draining` 代受管子孙进程 MUST 100% 退出归零

#### Scenario: 全路由空置长周期自动休眠回收、活动重置计时、到期竞态零报错与按需透明重拉起

- **WHEN** 配置缩时全空置休眠阈值后对共享 Codex 守护依次执行：（1）并发运行多工作区会话并仅卸载其中部分会话，验证仍在途活跃路由期间越过阈值守护仍保持同 PID 存活；（2）全部会话卸载归零后在空置阈值半程发起一次一元 RPC（如 `external_sessions_list`）验证重置空置计时，随后静默等待超过完整空置阈值；（3）在受管进程休眠退出归零后再次向已登记的历史 Codex 会话发送新提示词；（4）在空置到期临界点多轮并发涌入 `start_session`、`resume_session` 与 `list_external_sessions`；（5）将自动休眠阈值设为 `0` 或 `None` 后全部会话卸载归零并等待超过原短阈值再执行 `HeadlessHost::shutdown()` 时
- **THEN** 场景（1）与（2）有活跃路由或半程一元 RPC 介入期间原共享 PID MUST 保持存活无中断，全部路由与在途 RPC 持续归零满阈值后原共享 PID MUST 自动切入 `Draining` 并在 OS 进程表退出归零（零孤儿残留）；场景（3）后续历史会话消息 MUST 透明拉起全新共享守护 PID 并通过 `thread/resume` 正常完成新回合输出；场景（4）到期临界点并发请求 MUST 100% 成功完成、零请求因实例切出或关闭报错；场景（5）关闭自动休眠时全路由归零后守护进程 MUST 持续常驻直至 `HeadlessHost::shutdown()` 确定性回收归零

### Requirement: Codex 能力探测的共享守护空置回收

仅按需查询 Codex 能力时，宿主 MUST 合并同代并发探测，不创建原生线程或宿主会话。探测占用的共享守护 MUST 遵守全路由空置和停机回收规则。

#### Scenario: 仅探测且始终没有会话

- **WHEN** 同代并发列出就绪的 Codex 配置，探测持续超过空置阈值，随后成功并命中缓存
- **THEN** 宿主 MUST 只启动一个守护并执行一次探测，在途期间保持存活，最后操作结束后持续空置满阈值自动回收整棵进程树，无需停机或会话卸载

#### Scenario: 到期前活动与停机

- **WHEN** 探测后在到期前有新的下行请求或会话路由，或关闭自动休眠后执行宿主停机
- **THEN** 守护 MUST 保持同一进程服务在途请求和活跃路由，重新空置后按完整阈值计时，禁用休眠时持续驻留，停机时无论有无在途探测均回收进程树

#### Scenario: 健康连接上的探测失败、超时或取消

- **WHEN** 能力探测收到错误、等待响应超时或调用方在请求发出后取消
- **THEN** 宿主 MUST 释放此次操作占用，不能因此重复启动守护或中断其他活跃路由，启用休眠时持续空置满阈值后回收进程树

### Requirement: 标准 ACP 按需单飞前置能力探测缓存与零落盘护栏

在列表刷新（`harness_config_list`）时，宿主 MUST 仅对已启用且就绪、当前世代未探测且不在冷却窗内的标准 ACP 驱动执行 `Singleflight` 合并的短超时（`min(request_timeout, 5s)`）`initialize` 探测，提取能力写入世代缓存后立即回收进程树；探针 `cwd` MUST 绑定受控中立空目录（`<data_dir>/runtime/acp-probe-cwd`）且严禁调用 `session/new`；失败或超时 MUST 进入默认 `30s` 世代冷却，白名单变更或 `harness_reload_env` SHALL 立即失效缓存与冷却，停机 MUST 即时中止回收。仅 `session/new` 返回候选集的驱动在底层建连时 MUST 同步观测能力并零覆写，且同世代空 `initialize` MUST NOT 降级覆盖既有非空能力。

#### Scenario: 按需单飞前置探测、受控中立空目录、失败冷却与白名单世代失效

- **WHEN** 依次执行以下验证：（1）在零历史会话状态下并发发起多次 `harness_config_list` 查询已就绪的标准 ACP 驱动（分别测试 `initialize` 声明候选集与慢握手场景），并校验子进程 `cwd`、线上 RPC 方法及 OS 受管进程残留；（2）在缓存命中状态下再次刷新以及仅修改 `displayName` 后刷新；（3）分别让标准 ACP 驱动在 `initialize` 阶段返回握手错误或超过探测超时窗口，随后在冷却期内重复刷新，再等待缩时冷却过期并修改 `customArgs` 或执行 `harness_reload_env` 后刷新；（4）在慢握手探测进行中触发 `HeadlessHost::shutdown()`；以及（5）基于探测出的默认值以 `None` 或传入相同默认值创建会话并发送首轮 `session/prompt` 时
- **THEN** 场景（1）并发请求 MUST 合并为严格 `1` 次 `initialize` 握手（零 `session/new`），探针 `cwd` MUST 为 `<data_dir>/runtime/acp-probe-cwd` 且探测结束后 OS 进程表受管 PID 归零，真实 `models` 与 `permissionModes` 立即返回；场景（2）命中缓存与非白名单变更 MUST 保持 `0` 新增子进程拉起；场景（3）失败与超时后在冷却期内重复刷新 MUST 保持 `0` 新增拉起，冷却过期或白名单换代（`customArgs` / `harness_reload_env`）后立即失效并重新探测最新能力；场景（4）停机取消 MUST 立即中断探测并回收全部受管进程；场景（5）常规建会话与首轮 `session/prompt` 线缆报文 MUST 保持 `0` 次 `session/set_model` 与 `0` 次 `session/set_mode`

#### Scenario: 仅在 `session/new` 返回候选集的 ACP 驱动 0 Token 建连同步与非降级缓存保护

- **WHEN** 针对 `initialize` 不声明 `models`/`modes`、仅在 `session/new` 扩展字段返回候选集与默认项的标准 ACP 驱动依次执行：（1）首次调用两次 `harness_config_list`；（2）订阅 `SessionsSummary` 后执行 `session_create`（零子进程）并通过 `session_resume` 仅建立底层会话（不发送任何 `session/prompt`）；（3）不修改配置直接发送首轮 `session/prompt`，以及另建会话在首轮发送前显式执行 `session_config_update` 切换后发送首轮消息；以及（4）在同世代下对已发现非空能力的该驱动调用仅返回空 `initialize` 的 `probe_single_acp_handshake_for_doctor` 后再次查询 `harness_config_list` 时
- **THEN** 场景（1）第 1 次 `harness_config_list` 仅发起 `1` 次 `initialize` 握手且零 `session/new`，第 2 次命中缓存零拉起；场景（2）在 `0` 轮 `session/prompt`（0 模型 Token 消耗）下 `SessionsSummary` Watch MUST 立即同步非空 `capabilities` 与只读观测态 `model` / `permissionMode`；场景（3）未改配置的首轮 `session/prompt` MUST 保持零 `session/set_model`/`session/set_mode` 覆写，显式 `session_config_update` 后仅下发用户显式改动项；场景（4）同世代空 `initialize` 探针 MUST NOT 降级清除已由 `session/new` 发现的真实 `models` 与 `permissionModes`

### Requirement: 标准 ACP URL 模式网页授权协商校验与双轨未知反向请求观察上报

标准 ACP 仅在会话连接 `initialize` 声明 `{"elicitation":{"form":{},"url":{}}}`（冷探测零声明）；`mode: "url"` MUST 校验白名单（仅 `https://` 与 loopback `http://`），合法上报道出 `HarnessElicitationUrlAuth` 等待确认回写，非法立即回写 `{"action":"cancel"}` 并触发 `BlockedExternalUrlAuth`；ACP 与 Codex 未知反向请求 MUST 保持 `-32601` 不阻塞并触发脱敏 `UnsupportedReverseRequest` 观察。

#### Scenario: 标准 ACP url 模式网页授权能力协商、严格 URL 白名单校验与危险协议失败关闭

- **WHEN** 对比无交互路由的标准 ACP 冷探测 `initialize` 与带 `elicitation_router` 会话建连的 `initialize` 请求载荷，并在会话回合内依次下发合法 `https://` / loopback `http://localhost` 与非法 `javascript:` / 非 loopback `http://` / 含 `@` userinfo 的 `elicitation/create { mode: "url" }`，对合法请求分别提交网页授权完成确认与取消时
- **THEN** 会话建连 `initialize` MUST 声明 `{"elicitation":{"form":{},"url":{}}}`（冷探测保持无 `elicitation.url`）；合法 `mode: "url"` 请求 MUST 归一化为 `HarnessElicitationRequest`（含 `mode: Url` 与脱敏摘要字段）且确认/取消后向子进程写入 `{"action":"accept"}` / `{"action":"cancel"}`；全部非法 URL MUST 被失败关闭立即回复 `{"action":"cancel"}`（零递增待决计数）并同步触发携带安全分类摘要的 `BlockedExternalUrlAuth` 观察事件，完整敏感 URL 零出现在任何 `Debug` 或日志中

#### Scenario: 标准 ACP 与 Codex App Server（单会话与 Mux）未知反向请求 `-32601` 不阻塞并触发脱敏诊断观察

- **WHEN** 标准 ACP 子进程与 Codex App Server 子进程（分别覆盖单会话与多工作区 `Mux` 并发共享守护）在会话回合中发出未识别的 JSON-RPC 反向请求方法（含控制字符或敏感参数载荷）时
- **THEN** 双方驱动 MUST 不阻塞该连接或其余并发 `Mux` 槽位，持续立即向子进程回复 JSON-RPC `-32601 Method not found` 并完成同一回合与后续输出；同时 MUST 清洗方法名控制字符、丢弃未知请求原始载荷并触发仅包含所属会话路由与清洗后方法名的 `UnsupportedReverseRequest` 观察回调（`Mux` 多槽位零串台）

### Requirement: 实时连接健康度下沉、ACP 握手能力矩针对齐、部分成功回报、常驻并发拉起池与声明式内置单一列表收敛

下行驱动与宿主适配层 MUST 履行五项契约：废弃 `HarnessPort` 错位 `connection_health` 并下沉至 `HarnessSessionHandle::connection_health` 直查通道与进程存活态；`AcpBackend` 按实测握手对齐 6 项能力边界位（含 `sessionCapabilities.list` 与 `promptCapabilities.image`）且同 Codex 均拒收未声明扩展选项；`set_session_config` 局部失败 via `SessionConfigApplyError.applied_patch` 如实回传已生效切片；`auriga-proc-spawner` 升级为 4 条永不回收常驻并发池；`descriptor.rs` 收敛为单一声明列表推导。

#### Scenario: 实时断连健康度观测、ACP 握手画像与部分成功回传、并发进程拉起池及内置描述符单一真源检验

- **WHEN** 在集成与单元测试中验证：（1）使活跃的 ACP 会话子进程与 Codex 共享守护/单连接通道意外退出或停机，查询对应 `HarnessSessionHandle::connection_health()`；（2）分别针对仅声明 `promptCapabilities.image == false` 且无 `list` 的标准 ACP 桩、完整声明 `image: true` + `session.list` + `loadSession` 的 ACP 桩及原生 Codex 后端执行探测与握手（覆盖冷态及建连态），并测试 ACP `set_mode` 成功而后续 `set_model` 失败与透传未声明 `session_options`/`turn_options`；（3）并发向 `auriga-proc-spawner` 提交多路包含阻塞等待/真实短生命周期子进程的启动请求，检查并发非阻塞完成与进程存活；以及（4）核验 `BUILTIN_DECLARATIVE_DESCRIPTORS` 对全部内置声明式 ID（`pi`/`agy`）与未知自定义 ID 的分派一致性时
- **THEN** 场景（1）活跃健壮连接返回 `Ready` 且子进程退出或传输断开后即时返回 `Disconnected`；场景（2）冷态标准 ACP 全边界位保持 `false`、握手后 `supports_image_attachments` 精确跟随 `promptCapabilities.image`、`supports_external_sessions` 跟随 `session.list`（同时 ACP v2 `"session": {}` 仍维持 `!supports_load_session`）、Codex 对齐真实真值，ACP 半成功配置失败时 `SessionConfigApplyError.applied_patch.permission_mode` 准确携出已生效模式且未声明扩展选项一律返回 `CapabilityUnsupported`；场景（3）并发拉起不再受单线程排队阻塞且常驻池线程不退场；场景（4）`descriptor.rs` 双函数通过单一列表推导完全一致

### Requirement: 标准 ACP 目录发现与当前连接能力隔离

标准 ACP 的共享目录 MUST 在同一配置世代保留空响应遗漏的模型和权限候选及配套默认项，六项布尔能力按最近接受的握手更新。新建和成功恢复的会话 MUST 只依据本次握手及本次原生会话响应报告能力、候选和初始默认值，不得借用目录或其他连接的发现值。只读观测 MUST NOT 成为显式覆写。

#### Scenario: 同世代异构工作区新建、并发与恢复

- **WHEN** 同一集成在同一配置世代分别按 A→B、B→A 及并发顺序连接两个工作区，A 支持图片和原生恢复，B 明确不支持且声明不同或未声明默认值，随后尝试图片发送、卸载与原生恢复，并在新握手中改变可用能力时
- **THEN** 各已建连会话摘要、可执行操作和下行报文 MUST 与各自协商一致，缺省项不得取自其他工作区，恢复成功后按新连接更新，缺少恢复能力时明确拒绝；空握手不得抹除已有目录候选，仅查目录零 `session/new`，未改配置的首轮及恢复后首轮零配置下发

### Requirement: 驱动目录标识与原生会话前缀唯一归属

宿主 MUST 在发布驱动目录前校验原生主 ID、显式别名和内置标准 ACP 的 ID 互不冲突。每个已声明的原生会话前缀 MUST 只属于一个插件，只有该插件的显式别名可以共用它。标识和前缀去除首尾空白后按大小写敏感的完整值比较。任一生产注册入口遇到非法声明或冲突 MUST 返回可区分的确定错误，保留原目录、路由与生命周期行为，禁止隐式覆盖、静默跳过或借测试替换入口绕行。

#### Scenario: 主 ID 与内置目录冲突阻止发布

- **WHEN** 主 ID 或内置标准 ACP 的 ID 为空白、插件主 ID 与其目录声明不一致、重复登记主 ID（含同一实例重登）、内置标准 ACP 重名，或按任一顺序装配同名的内置标准 ACP 和原生插件时
- **THEN** 宿主拒绝该声明，同类冲突在正反顺序下返回相同错误类别。整批装配失败时不发布部分目录、不启动插件、不将失败的原生项转交标准 ACP，向有效目录追加失败时原条目仍可用

#### Scenario: 显式别名只能指向已登记的主插件

- **WHEN** 为已登记主插件增加未占用的非空别名，或尝试使用空白别名、未知主插件、别名链、已占用的主 ID、别名或内置标准 ACP 名称，以及在别名登记后用主 ID 或内置标准 ACP 抢占同名条目时
- **THEN** 合法别名与主 ID 路由至同一插件，沿用其原生前缀。非法绑定或抢占被拒绝，重复绑定原目标也不能覆盖，原有映射保持不变

#### Scenario: 保留前缀与不同插件的同前缀声明被拒绝

- **WHEN** 插件显式声明空白前缀、与标准 ACP 或仍处于保留状态的前缀相同，或两个独立插件按任一顺序声明同一前缀时
- **THEN** 宿主区分空白、保留与所有者冲突。即使两个插件共享后端也拒绝后一个声明，首个插件保留唯一归属，被拒 ID 和未生效的前缀均不产生新占用。未声明前缀的插件可正常注册

#### Scenario: 合法嵌套前缀保持最长匹配与跨轨隔离

- **WHEN** 按任一顺序登记长短嵌套的合法原生前缀，再以主 ID、别名、其他原生插件或标准 ACP 请求带有这些前缀的会话，或传入没有已知前缀的裸会话 ID 时
- **THEN** 命中最长前缀的原生插件及其别名可以接收该请求，其他插件和标准 ACP 在转发前返回 `CapabilityUnsupported`。标准 ACP 的自有标识仍与原生轨道隔离，裸 ID 仍交目标驱动校验

#### Scenario: 共享后端的生命周期操作按实例去重

- **WHEN** 同一插件具有多个显式别名，另有不同前缀的独立插件共享其后端，并存在独立后端时
- **THEN** 各插件的启动与选项钩子在每次通知中各执行一次，同一次取消或停机中各后端实例只收到一次相应操作。失败的注册不增加任何钩子、取消或排空调用

### Requirement: Codex 子线程未知反向请求的诊断归属

Codex 未知反向请求的只读诊断 MUST 仅归属请求来源。已登记子线程的诊断 MUST 沿用委派、审批和提问使用的同一原始子线程标识，不得附加根会话原生标识的 `codex-thread:` 前缀。

#### Scenario: 两个子线程与根线程交错发送未知请求

- **WHEN** 同一 Codex 会话树的两个子线程交错发出未知请求，其中一个子线程还发出审批和提问，根线程与未登记线程也分别发送未知请求时
- **THEN** 每条子线程诊断 MUST 与对应委派的子标识一致，审批和提问使用同一子标识。根线程诊断 MUST 不带子标识，未登记线程的请求 MUST 不在本会话产生诊断或交互。根会话的原生标识及其恢复语义保持不变。

#### Scenario: 委派已登记但尚未发布时收到未知请求

- **WHEN** 合法委派已登记，委派事件尚未发布，子线程就发来带敏感参数的未知反向请求时
- **THEN** 该请求 MUST 仍按原请求标识回复 `-32601`，只读诊断无需等待委派发布即可按原始子标识上报。诊断 MUST 仅透传清洗后的方法名和所属路由，不得泄漏请求参数、额外产生审批或提问、自动允许请求或提前放行待发布的交互。

### Requirement: 审批和提问的提交回执与取消补偿

标准 ACP 与 Codex 的每条已投递审批或提问 MUST 与自己的提交结果一一对应。控制面统一裁决，驱动确认对应原生回复进入发送队列才算提交。宿主 MUST 保留原生决策原文与既有脱敏边界。

#### Scenario: 已提交的响应不产生补偿

- **WHEN** 已投递请求的回复成功提交，包括显式取消的回复或提交后立即停机
- **THEN** 控制面 MUST 收到该请求的成功回执，且不得收到对应的补偿取消事件

#### Scenario: 未提交的响应只撤销对应请求一次

- **WHEN** 请求已投递，驱动报告未提交或回执通道关闭，包括对端撤销、断连或裁决回调被中断
- **THEN** 宿主 MUST 先回传失败结果，再向仍可接收的控制面按原请求标识补发一次且仅一次对应的审批或提问取消事件，暂时背压不得造成漏发或阻塞回执

#### Scenario: 子代理即时请求与发布取消竞态

- **WHEN** 已登记的子代理在委派事件发布前立即发出审批或提问，随后委派发布、等待超时或取消
- **THEN** 宿主 MUST 仅在委派发布后向原子代理投递一次有效请求。取消先到、发布失败或无法投递时不得产生孤立请求或补偿，不得转投根或其他子代理

#### Scenario: 停机排空和待决计时恢复

- **WHEN** 请求在等待发布、投递、裁决、回执或补偿时遇到对端取消、通道关闭或宿主停机
- **THEN** 受影响的任务 MUST 能结束，待决计数归零后存活回合的静默计时 MUST 恢复完整窗口。停机时即使接收端已关闭或停止消费满队列也必须完成清理，不得影响其他会话

### Requirement: 可选会话操作的默认拒绝

未实现会话恢复、外部会话列举、外部会话预览或原生删除的驱动及控制面调度端口 MUST 对相应操作返回 `CapabilityUnsupported`，且不启动进程、不发送下行消息。驱动能力声明 MUST 如实反映已支持的操作。

#### Scenario: 缺省可选操作明确拒绝

- **WHEN** 只支持基本对话的驱动或端口收到未实现的恢复、带分页游标的列举、预览或原生删除请求
- **THEN** 相应入口 MUST 返回 `CapabilityUnsupported`，禁止改做新建会话、丢弃请求约束后继续执行、返回空结果或报告删除成功

#### Scenario: 既有驱动继续按声明处理会话操作

- **WHEN** 选中标准 ACP 或 Codex 原生轨道并调用其已实现的会话操作，或某个实例未协商到该操作的能力
- **THEN** 宿主 MUST 保持现有轨道、原生会话归属和请求参数，按已选驱动的具体契约执行或返回错误，禁止切换轨道或将未知能力当作成功

### Requirement: Harness 轨道与集成来源独立解析

宿主 MUST 以同一静态解析结果提供有效描述符、实际协议轨道和集成来源。集成来源 MUST 由宿主目录归属决定，移除权限 MUST 根据可信来源判定。实际协议轨道 MUST 与选定后端一致。

#### Scenario: 目录诊断探测和会话操作采用一致驱动

- **WHEN** 查询目录、运行配置或诊断，执行能力探测、新建、恢复及外部只读请求
- **THEN** Codex MUST 使用原生轨，Pi、agy 和自定义项 MUST 使用通用标准 ACP，内置项和自定义项 MUST 使用各自有效描述符及其合法配置，常规启动和恢复继续遵守原有下行入口与覆写规则

#### Scenario: 本机集成配置按可信来源保护

- **WHEN** 加载带有旧版或缺失来源字段的配置，查询清单，或本机管理员发出添加、更新及移除请求，或远端尝试修改配置
- **THEN** 内置项 MUST 报告 `builtin_plugin` 和 `removable: false`，自定义项 MUST 报告 `declarative_acp` 和 `removable: true`；篡改来源以覆盖内置项或伪装自定义项 MUST 返回 `InvalidRequest`，内置移除 MUST 返回 `removed: false`，自定义移除 MUST 生效，远端写配置 MUST 被拒绝且远端视图维持脱敏；旧客户端对内置 ACP 项提交的纯目录默认添加 MUST 归一化为内置集成并保留同名现有配置

#### Scenario: 目录不可读或驱动轨道冲突时失败关闭

- **WHEN** 驱动目录或命令注册表不可读，描述符与后端轨道冲突，或原生驱动缺失及启动失败
- **THEN** 装配或支持错误响应的调用 MUST 显式返回对应错误，并对原生故障保持通用 ACP 派发次数为零。已接管的后端 MUST 仍可在宿主停机时回收

### Requirement: 标准 ACP v1 会话模式独立观测

驱动与宿主 MUST 按本连接建立会话的响应独立记录模式候选及当前值，保留原始扩展。模式观测 MUST NOT 直接授予权限、声明可写或生成覆写。

#### Scenario: 模式来源与冲突

- **WHEN** v1 新建、加载或恢复返回配置选项或旧模式
- **THEN** 优先采用首个可识别的 mode 类 select 行，按平铺或分组顺序以 value 去重，当前值仅取本行有效成员。无有效行时回退本次 modes，不并集、不跨源补当前值
- **AND** 未知类型与分类保留原文，不能用名称猜测模式或取首项作为当前值

#### Scenario: 连接隔离与设置边界

- **WHEN** 握手、建立会话、换连接恢复或执行常规回合
- **THEN** 握手不得为发现而建会话。缺失信息保持未发现，不能沿用前连接或由此认定不支持。明确的方法不支持仅约束对应操作
- **AND** 观测不得触发设置，不得把配置选项送入权限候选或旧设置方法，只有显式选择且已确认支持时才可下发对应方法

### Requirement: 独立驱动的声明与执行一致

宿主 MUST 兼容未提供声明的旧驱动。采用声明的驱动仅可执行已声明且具备对应入口的可选操作，查询不得触发实例构造、进程启动、探测或恢复。

#### Scenario: 新旧声明与按需确认
- **WHEN** 同一驱动分别缺省声明、声明空集、声明固定或协商支持末尾分叉
- **THEN** 宿主 MUST 分别沿用旧能力判断、直接拒绝、免额外探测执行或在有源标识且准入通过的显式请求下按需确认。有效否定结论禁止重复唤醒，过期观测不得跨节点、工作区、世代、连接或会话生效

#### Scenario: 独立操作的调用边界
- **WHEN** 请求末尾分叉、分页列举、预览或原生删除
- **THEN** 宿主 MUST 分项校验并仅向当前绑定调用一次，保留目标目录、游标、预览边界以及已删除、仅归档和未删除的区别。缺失入口或原生明确否定时停止发布对应支持并返回 CapabilityUnsupported，临时准入失败不改变能力

### Requirement: 独立驱动报告配置消费范围

宿主 MUST 区分本次交付的显式配置、延迟项和只读观测。

#### Scenario: 直接打开和经宿主建会话
- **WHEN** 两条路径交付空补丁或非空显式补丁
- **THEN** 调用方 MUST 获得实际消费结果，全部生效时不重复设置，全部延迟时仅更新剩余显式项一次，空补丁成功不清除主动暂存项。失败或无法确认非空消费时明确报错，不猜测或重试

#### Scenario: 恢复及同维度修改
- **WHEN** 恢复原生会话并收到新的修改或重置
- **THEN** 恢复请求 MUST 不携带历史覆写，之后仅维持契约要求且已丢失的显式会话项，本次意图优先。原生已保存项、观测、展示默认值和单轮设置不得自动下发

### Requirement: 独立驱动的资源与内容隔离

驱动 MUST 遵循会话资源所有权且保留结构化内容语义。

#### Scenario: 取消与释放
- **WHEN** 目标回合取消、长时间静默、健康未报告或句柄释放
- **THEN** 宿主 MUST 限定取消目标，静默仅软提示，未知健康不触发重启，释放时回收独占资源或仅解绑共享路由，其他会话继续运行

#### Scenario: 结构化内容与敏感信息
- **WHEN** 传递内容、交互选项、配置和受限附件
- **THEN** 驱动 MUST 保留顺序、空白、原生选项、必要扩展和大整数原文，分别确认答复送达与提交。拒绝未声明选项和越界读取，禁止原文自动外发或进入展示库，调试输出不得暴露正文、配置值、路径或授权链接

### Requirement: 外部 Rust 驱动的源码迁移基准

独立驱动公开源码的兼容性 SHALL 以 #582 为迁移点。其前后的两份冻结示例均须按对应的接口验证。迁移只涉及增量事件新增的后台标记与可选展示事实，不能借此改变未声明能力时的调用行为、原生报文、配置或缓存。

#### Scenario: 迁移前后编译与运行时兼容

- **WHEN** 外部驱动按各自源码基准构造并完整匹配增量事件，再执行对话、取消和清理
- **THEN** 迁移前示例 MUST 在迁移前接口上原样工作，迁移后示例 MUST 在迁移点及后续兼容接口上原样工作。迁移前源码跨过迁移点时须明确处理两个新增字段，历史上仅缺这两个字段的编译错误不构成新的不兼容。未提供声明的旧驱动仍须沿用原能力判断。
