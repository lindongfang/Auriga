## RENAMED Requirements

- FROM: `### Requirement: Codex 双轨静态选路优先级与零静默回退`
- TO: `### Requirement: DriverPluginRegistry 绝对二分选路与零暗中滑轨`

- FROM: `### Requirement: Codex 原生回合、无损中断保活、四态审批与子智能体委派树`
- TO: `### Requirement: Codex 原生回合、无损中断保活、动态审批盲透传与子智能体委派树`

## MODIFIED Requirements

### Requirement: 多协议传输底座与宿主多驱动静态选路隔离

下行驱动传输管道 MUST 仅按 `b'\n'`（剥离可选单个前导 `b'\r'`）切分 JSONL 字节帧并保持 `4 MiB` 分配前硬上限，严禁将 `U+2028` / `U+2029` 视作行边界；传输编码器 MUST 按协议方言显式开关空行容忍策略，标准 JSON-RPC 2.0 轨道 MUST 拒收空行并触发格式错误断连；驱动错误 MUST 提供协议中立的风控/鉴权分类提示。宿主适配器内置通用标准 ACP 默认引擎与 `DriverPluginRegistry` 逻辑插件注册中心，按「命中已注册原生插件 100% 走原生、未注册走通用标准 ACP」执行静态绝对二分选路，严禁运行期单次请求报错时静默跨轨回退，且 MUST 拒绝明显属于他轨格式的原生会话标识；停机时 MUST 排空多驱动后端资源。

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

### Requirement: 声明式 HarnessDescriptor 接线与无门控并发直通

宿主适配器 MUST 通过 `DriverPluginRegistry` 与声明式 `HarnessDescriptor` 统一管理原生插件（如 `codex`）与通用标准 ACP 集成：按 `custom_program -> AURIGA_*_CMD -> PATH` 解析入口并在 Windows 拦截 `.cmd`/`.bat`；全新冷启动仅自动接入本机已装项且不覆盖老用户存量配置；支持声明式 `displayName`、`customArgs`、`source` 透传、防注入及内置受保护项不可移除的 `harness_config_remove`；换代严格遵守白名单（仅路径/参数/停用/移除/重载 env 触发 `Draining`），且零并发门控。

#### Scenario: 声明式描述符解析、Windows 批处理拦截与超原配额并发直通

- **WHEN** 依次验证以下行为：（1）检查 `codex`（原生插件 `SharedServer`）、`agy`/`pi`（标准 ACP）描述符、`custom_program > AURIGA_*_CMD > PATH` 解析优先级及 Windows `.cmd`/`.bat` 拦截；（2）在全新空配置目录冷启动并注入仅含部分工具的 `LoginEnvProvider` `PATH` 快照，对照存在既有 `harness-config.json` 的老用户目录启动；（3）提交合法声明式 ACP（含 `displayName`、`customArgs`、`source: declarative_acp`）并验证子进程实收参数列表，同时测试非法 `harnessId`、含控制字符 `customArgs`、试图以 `declarative_acp` 覆写 `"codex"`、试图 `harness_config_remove("codex")` 与合法移除自定义声明式项；（4）加载含历史并发字段的旧版配置并仅修改 `displayName`/`defaultPermissionMode` 对比修改 `customProgram`/`customArgs` 时
- **THEN** 场景（1）各描述符严格返回各自默认轨道、`NativeLifecycle` 与最小子命令，Windows `.cmd`/`.bat` 拦截为 `InvalidRequest`；场景（2）冷启动仅自动接入本机 `PATH` 已装项且未装目录项留在 `availableCatalog`，老用户存量配置 100% 保留；场景（3）合法声明式集成精确无 Shell 透传 `customArgs`，全部越权/注入/覆盖内置项返回 `InvalidRequest`，`harness_config_remove` 对内置受保护插件返回 `removed: false` 且保留配置、对声明式项真实移除；场景（4）非白名单字段变更零换代、白名单字段变更触发平滑 `Draining` 换代，超原配额并发会话全部无门控直通放行

### Requirement: Codex 原生回合、无损中断保活、动态审批盲透传与子智能体委派树

原生 Codex 回合通过 `turn/start` 提交并受 `TurnIdleWatchdog` 监管（默认 `600` 秒静默仅发射内存软提示 `TurnIdleWarning` 而不强杀守护，新输出或挂起发射 `TurnIdleWarningCleared`）；本地 `cancel()` MUST 非阻塞投递 `turn/interrupt`，宽限期内未收敛时仅剥离故障路由并上报 `Failed`，绝不株连强杀同共享守护其他健康并发会话；反向审批 MUST 零丢项投影 `availableDecisions`（缺失兜底 4 项）并盲透传原始决策 JSON，响应撤回并投影子智能体树。

#### Scenario: turn/interrupt 保活复用、宽限期强杀、四态审批与子智能体多路路由

- **WHEN** 原生 Codex 会话在运行期间分别经历：（1）执行中途触发 `cancel()` 并在宽限期内收敛为 `interrupted`，随后同一会话提交第二轮提示词；（2）单会话挂起并忽略 `turn/interrupt` 直至跨越 `soft_cancel_grace_timeout`，同时同共享守护上存在另一并发健康活跃会话且后续继续创建新会话；（3）根线程与 `collabAgentToolCall` 派生的子线程并发推送增量与审批（覆盖新版带自定义规则对象 `availableDecisions` 盲透传、老版本缺失 `availableDecisions` 安全回退 4 项、对端 `serverRequest/resolved` 撤销、未绑定 `threadId` 越权审批与未实现 `ServerRequest`）；（4）审批期间触发 `approval_timeout: None` 挂起、`Some(duration)` 有限超时及 `600s` 静默软提示（无有效输出不杀守护）时
- **THEN** 场景（1）`cancel()` MUST 立即返回且第二轮继续复用同一存活共享守护进程组（同 PID）；场景（2）故障会话路由 MUST 被剥离并上报 `Failed`，同共享守护进程组保持健康存活（同 PID，绝不标 `Draining`），并发健康会话与后续新会话正常执行；场景（3）带 `availableDecisions` 时 MUST 零丢项投影并按原始决策 JSON 词法盲透传回写，缺失时回退标准 4 项 `accept`/`acceptForSession`/`decline`/`cancel`，未绑定来源直回 `cancel`、未知反向请求回 `-32601`；场景（4）静默超期仅发软提示绝不强杀共享守护，仅显式有限 `approval_timeout` 超时触发失败

### Requirement: Codex 原生附件安全透传（image Data URL 与受控临时 localImage）

原生 Codex 驱动下发附件前 MUST 履行 `root_session_id` + `session_blob_refs` 归属强校验并拦截 `tz-*`/`cm-*`/非法 ID；预算内合法光栅图 MUST 以 `image`（`data:` URL）下发，超出内联预算的光栅图 MUST 复制到宿主机数据目录隔离路径 `<data_dir>/runtime/codex-attachments/`（受 `host.lock` 独占保护，含受控回退）内带匹配安全扩展名的只读文件并以 `localImage { path }` 下发，在**回合终结后延迟 `30` 秒异步解只读清理**（支持测试缩时配置，绝不误删 `blobs/` 正本）；宿主冷启动持 `host.lock` 时 MUST 安全清扫本实例 `codex-attachments` 遗留孤儿残渣且不跨实例误删；合法 UTF-8 文本转 `text` 输入项；SVG/HTML/XML 等主动载荷 MUST 绝不被伪装图片，超限或不支持附件 MUST 拒绝且绝不中断健康会话。

#### Scenario: 小图 Data URL、大图受控临时 localImage 清理与主动载荷拦截

- **WHEN** 已授权原生 Codex 会话提交携带：（1）预算内小尺寸光栅图与合法 UTF-8 文本；（2）超出内联预算的大尺寸合法光栅图并在回合结束后等待延迟清理窗口（同时保留另一并发独立 `--data-dir` 实例下的活跃 `localImage` 临时副本，且在冷启动新实例前预置自身 `codex-attachments` 只读孤儿残渣）；（3）伪造扩展名的 SVG/HTML 主动载荷或跨会话/未转正/`cm-*`/`tz-*` 附件时
- **THEN** 场景（1）下发 `image` Data URL 与 `text` 项；场景（2）仅在 `<data_dir>/runtime/codex-attachments/` 生成只读副本并通过 `localImage` 下发、工作区与系统临时目录零污染、回合结束后延迟清理窗口外彻底删除（`blobs/` 正本完好），且实例启动清扫仅删除本实例孤儿绝不误删并发他实例活跃临时图；场景（3）在发往下行进程前被拒绝且活跃连接保持健康可用

### Requirement: DriverPluginRegistry 绝对二分选路与零暗中滑轨

宿主下行驱动选路 MUST 仅保留内置通用标准 ACP 默认引擎与 `DriverPluginRegistry` 逻辑插件注册中心：
1. 凡命中 `DriverPluginRegistry` 中已注册原生插件的 `harnessId`（如 `"codex"`），建连、回合与只读请求 MUST 100% 路由至对应原生插件（如 `codex app-server --stdio`）；原生二进制缺失、未就绪或运行期返回协议错误时，宿主 MUST 直接报错引导，严禁滑轨回退至通用标准 ACP；
2. 未命中原生插件的 `harnessId`（含 `pi`、`agy` 与声明式自定义集成）一律路由至通用标准 ACP 默认引擎；
3. 生产宿主 MUST 彻底清退 `DriverTrack::Auto`、`AURIGA_CODEX_DRIVER` 与 `AURIGA_CODEX_ACP_CMD` 环境变量逻辑；对 `codex-thread:` 与 `acp:` 跨轨会话标识的隔离拦截继续严格生效。

#### Scenario: Auto 默认优先原生、环境变量回退 ACP 与禁止运行期静默切轨

- **WHEN** 分别执行以下测试：（1）`harnessId == "codex"` 命中已注册原生插件（覆盖二进制存在、二进制缺失/禁用及注入已废弃环境变量 `AURIGA_CODEX_DRIVER=acp` / `AURIGA_CODEX_ACP_CMD`）；（2）未注册在原生插件表的自定义声明式 `harnessId`（如 `"custom-acp"`）；（3）`"codex"` 原生建连或 `thread/start` 返回协议错误；（4）向 `StandardAcp` 传入 `codex-thread:` ID 或向 `Native` 传入 `acp:` ID 时
- **THEN** 场景（1）100% 静态路由至 Codex 原生插件（缺失直接报错、废弃环境变量完全被忽略）；场景（2）全部路由至通用标准 ACP 默认引擎；场景（3）直接返回失败绝不滑轨切换；场景（4）前置拦截并返回 `CapabilityUnsupported`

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
