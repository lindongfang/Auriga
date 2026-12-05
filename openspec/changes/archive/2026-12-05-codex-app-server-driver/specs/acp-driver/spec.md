# acp-driver Delta Specification

## ADDED Requirements

### Requirement: Codex App Server 原生协议驱动与无帧头 JSONL 分帧握手

下行驱动 MUST 经无 Shell 受管进程原语直连原生 `codex app-server`（`stdio` v2 Thread/Turn），在保持 `4 MiB` 分配前硬上限与严格 `b'\n'` 切分前提下允许入站帧省略 `"jsonrpc"`（若存在则 MUST 为 `"2.0"`）、出站帧省略 `"jsonrpc"` 并跳过纯空白心跳；建连 MUST 先完成 `initialize` 再立即发送无 `id` `initialized` 通知（失败则整树回收）；反序列化 MUST 兜底未知字段/枚举与大数，`-32601` 精确映射 `CapabilityUnsupported`，其余错误保留风控提示并严禁泄漏敏感正文。

#### Scenario: 无帧头 JSONL、双阶段握手与未知扩展/枚举前向容错

- **WHEN** 下行连接分别面对：（1）合规的原生 `codex app-server` 服务端在 `initialize` 后要求收到无 `id` `initialized` 通知才放行 `thread/start`，且期间发送省略 `"jsonrpc"` 字段的帧、空行心跳、含 `U+2028`/`U+2029` 的合法文本以及超出 `4 MiB` 的超长行；（2）未完成握手即关闭或拒绝的服务端；（3）在回合通知与 `ThreadItem` 中附带未知实验通知方法、未知 `ThreadItem` 类型、未知 `CodexTurnStatus` / `CollabAgentStatus` / `CollabAgentTool` 枚举值、多层未知扩展字段及超 53 位大整数字面量的服务端；以及（4）返回 `-32601`、鉴权/限流/配额/策略错误或含敏感路径与密钥哨兵 `stderr` 的服务端时
- **THEN** 合规连接 MUST 严格按 `initialize` -> `initialized` 顺序完成握手且不因省略 `"jsonrpc"`、空行或 `U+2028`/`U+2029` 断连，超长行 MUST 在分配整行前拦截拒绝并返回 `LineTooLarge`；握手失败 MUST 立即彻底回收受管进程组；未知通知、未知 `ThreadItem`、未知枚举与扩展字段及大整数词法 MUST 被安全兜底或保留而绝不导致断连；`-32601` MUST 映射为 `CapabilityUnsupported`，其余错误保留风控提示且输出严格脱敏

### Requirement: Codex 原生线程生命周期、无重放同步预览与降级删除

原生 Codex 驱动暴露给控制面的原生会话标识 MUST 幂等冠以保留前缀 `codex-thread:`，发往下行前剥离还原 `threadId`；`start_session` 与 `resume_session` 分别映射 `thread/start` 与 `thread/resume` 并在读线程收到 `thread.id` 当场原子绑定根路由；外部列举与预览 MUST 分别对接 `thread/list` 与一元 `thread/read(includeTurns: true)`（严禁流式重放）并复用短 TTL 只读池，在新建/恢复/删除及宿主停机时驱逐与排空；删除 MUST 优先调用 `thread/delete`，仅当返回 `-32601` 时降级调用 `thread/archive`。

#### Scenario: 原生会话创建/恢复、无重放预览与 delete 优先降级 archive

- **WHEN** 宿主针对 `"codex"` 原生轨道依次执行外部会话分页列举、`thread/read(includeTurns: true)` 同步预览、新建与恢复线程（均以 `codex-thread:` 前缀返回与传入，且 `thread/start` 响应同批紧跟反向审批），以及在“支持 `thread/delete`”、“仅支持 `thread/archive`（`thread/delete` 返回 `-32601`）”、“两者均返回 `-32601`”和“返回非 `-32601` 错误”四种服务端下调用 `delete_native_session` 时
- **THEN** 分页列举与同步预览 MUST 在只读池复用下零流式重放返回结构化摘要与条目，并在建连/恢复/删除/配置变更及宿主停机时准确驱逐与归零只读连接；`OnResponseSync` MUST 在读线程原子绑定根路由；删除操作 MUST 优先调 `thread/delete`，仅在 `-32601` 时降级 `thread/archive`，均不支持返回 `CapabilityUnsupported`，非 `-32601` 错误直接向上传播

### Requirement: Codex 原生回合、无损中断保活、四态审批与子智能体委派树

原生 Codex 回合通过 `turn/start` 提交并受三元组 `TurnIdleWatchdog` 保护（仅归属根或已发布子 `threadId` 事件重置看门狗，未绑定噪声忽略）；本地 `cancel()` MUST 非阻塞投递 `turn/interrupt` 并立即返回，宽限期内收敛 `interrupted` 则保持进程组与缓存复用，超期由后台泵强杀并以失败收口；`commandExecution`/`fileChange` 反向审批映射为四态决策，履行发布栅栏与 `response_committed` 两阶段提交并响应 `serverRequest/resolved` 撤回；解析 `collabAgentToolCall` 投影子智能体树，子终态不结束根回合。

#### Scenario: turn/interrupt 保活复用、宽限期强杀、四态审批与子智能体多路路由

- **WHEN** 原生 Codex 会话在运行期间分别经历：（1）执行中途触发 `cancel()` 并在宽限期内收敛为 `interrupted`，随后同一会话提交第二轮提示词；（2）挂起且对端忽略 `turn/interrupt` 直至宽限期超时；（3）根线程与 `collabAgentToolCall` 派生的子线程并发推送增量与 `commandExecution`/`fileChange` 审批（含 `accept`/`acceptForSession`/`decline`/`cancel` 决策、对端 `serverRequest/resolved` 撤销、未绑定 `threadId` 越权审批与未实现 `ServerRequest`）；（4）审批期间触发 `approval_timeout: None` 挂起与 `Some(duration)` 有限超时时
- **THEN** 场景（1）`cancel()` MUST 立即返回且第二轮继续复用同一存活进程组（同 PID）完成输出；场景（2）后台泵 MUST 在宽限期后强杀进程组并以 `Failed` 事件收口；场景（3）仅根与已发布子线程审批进入控制面并经 `response_committed` 回送精确决策（未绑定来源直回 `cancel`、未知反向请求回 `-32601`），子线程终态仅幂等发出 `SubagentTurnFinished` 而不结束根回合；场景（4）看门狗行为与三元组配置严格一致

### Requirement: Codex 原生附件安全透传（image Data URL 与受控临时 localImage）

原生 Codex 驱动下发附件前 MUST 履行 `root_session_id` + `session_blob_refs` 归属强校验并拦截 `tz-*`/`cm-*`/非法 ID；预算内合法光栅图 MUST 以 `image`（`data:` URL）下发，超出内联预算的光栅图 MUST 复制到会话独占受控临时目录内带匹配安全扩展名的只读文件并以 `localImage { path }` 下发，且在会话关闭与句柄 `Drop` 时确定性清除；合法 UTF-8 文本在预算内转 `text` 输入项；SVG/HTML/XML 等主动载荷 MUST 绝不被伪装图片，超限或不支持附件 MUST 拒绝且绝不中断健康会话。

#### Scenario: 小图 Data URL、大图受控临时 localImage 清理与主动载荷拦截

- **WHEN** 已授权原生 Codex 会话提交携带：（1）预算内小尺寸光栅图与合法 UTF-8 文本；（2）超出内联预算的大尺寸合法光栅图并在回合结束后正常停机或异常 `Drop`；（3）伪造扩展名的 SVG/HTML 主动载荷或跨会话/未转正/`cm-*`/`tz-*` 附件时
- **THEN** 场景（1）下发 `image` Data URL 与 `text` 项；场景（2）仅在系统临时目录下的受控会话子目录生成带匹配图片扩展名的只读副本并通过 `localImage` 下发，用户工作区零污染，停机或 `Drop` 后临时文件与目录均被彻底清除；场景（3）在发往下行进程前被拒绝且活跃连接保持健康可用

### Requirement: Codex 双轨静态选路优先级与零静默回退

在宿主 `DriverTrack::Auto` 策略下，对 `"codex"` 的驱动轨道选择 MUST 在建连或只读请求前静态完成：
1. 若显式配置了 `AURIGA_CODEX_DRIVER=acp`、显式指定了 `DriverTrack::StandardAcp`，或仅显式注册了 `"codex"` 的标准 ACP 命令而未配置原生命令，则静态选定 `StandardAcp` 轨道；
2. 否则，当显式配置了 `"codex"` 原生命令（如 `AURIGA_CODEX_APP_SERVER_CMD`）或在生效登录环境 `PATH` 中静态探测到 `codex` 可执行文件时，静态选定 `Native`（`codex app-server`）轨道；
3. 一旦静态选定轨道，运行期任何握手、RPC 或回合错误均 MUST 直接向上报告，严禁静默切换至另一轨道重试；对显式 `codex-thread:` 与 `acp:` 跨轨会话标识的隔离拦截继续严格生效。

#### Scenario: Auto 默认优先原生、环境变量回退 ACP 与禁止运行期静默切轨

- **WHEN** 分别在以下配置组合下针对 `"codex"` 调用会话操作：（1）`Auto` 且登录环境 `PATH` 可见 `codex` 可执行文件（或配置了 `AURIGA_CODEX_APP_SERVER_CMD`）且未显式强制 ACP；（2）显式设置 `AURIGA_CODEX_DRIVER=acp` 或仅注入 ACP 测试命令；（3）`Auto` 选定原生轨道后该原生进程返回协议错误或退出；（4）向 `StandardAcp` 传入 `codex-thread:` ID 或向 `Native` 传入 `acp:` ID 时
- **THEN** 场景（1）静态路由至原生 `codex app-server`；场景（2）静态路由至 `StandardAcp`；场景（3）直接返回失败而不回退至 `codex-acp`；场景（4）前置拦截并返回 `CapabilityUnsupported`
