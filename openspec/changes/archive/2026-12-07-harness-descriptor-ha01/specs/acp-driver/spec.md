## ADDED Requirements

### Requirement: 声明式 HarnessDescriptor 接线与无门控并发直通

宿主多驱动适配器 MUST 通过声明式描述符统一定义受管 Harness 的默认轨道（默认 `StandardAcp`）、原生生命周期模型（`SessionProcess` 或 `SharedServer`，默认 `SessionProcess`）与默认启动子命令；入口解析 MUST 按 `custom_program -> AURIGA_*_CMD -> PATH` 顺序执行，并在 Windows 下硬拦截 `.cmd`/`.bat` 批处理路径及防止 `PATH` 前置 `.cmd`/`.bat` 遮蔽 `.exe`；宿主 MUST 零本地并发进程数上限门控与闲置驱逐，仅原子持久化 `{ enabled, customProgram }` 并在禁用时返回 `CapabilityUnsupported`。

#### Scenario: 声明式描述符解析、Windows 批处理拦截与超原配额并发直通

- **WHEN** 依次验证以下行为：（1）检查 `codex`、`agy`、`pi`（100% 继承默认实现）及未特化外部驱动（如 `"mock"`）的描述符默认契约与 `custom_program > AURIGA_*_CMD > PATH` 解析优先级，以及在 Windows 下显式传入 `.cmd`/`.bat` 和构造 `PATH` 前置 `tool.cmd` + 同目录/后序 `tool.exe` 探测；（2）加载含历史并发上限字段的旧版 `harness-config.json` 后更新配置，并发拉起超过 `8` 个活跃根会话与超过 `3` 个 `agy` 活跃/待审批挂起根会话，再验证禁用开关 `enabled: false` 时
- **THEN** 场景（1）各描述符严格返回各自默认轨道、`NativeLifecycle` 与子命令，Windows `.cmd`/`.bat` 显式配置返回 `InvalidRequest` 且 `PATH` 探测跳过 `.cmd` 精准命中 `.exe`；场景（2）更新后的 `harness-config.json` 仅保留 `{ enabled, customProgram }`，超原配额的并发根会话全部直通放行（零门控阻断、零闲置驱逐），禁用开关精确返回 `CapabilityUnsupported`

### Requirement: 标准 ACP 外部只读 Singleflight 去重即用即关

标准 ACP 轨道的外部会话列举（`list_external_sessions`）与预览（`preview_external_session`）MUST 仅保留基于规范化工作区路径的同键并发 `Singleflight` 去重合并（Leader 失败或宿主停机取消时自动唤醒全部等待方）；每次只读 RPC 与事件排空完成后 MUST 立即优雅关闭下行连接并整树回收子进程，保持零后台常驻读池与双库零写入。

#### Scenario: 外部只读同键 Singleflight 去重、即用即关与停机归零

- **WHEN** 清零拉起计数后，针对标准 ACP 模拟桩同键并发发起 `5` 次 `external_sessions_list` 或 `external_session_preview`（包含等效工作区路径写法 `ws` 与 `ws/.`，以及 Leader 返回 `-32601`/RPC 错误或挂起时触发 `HeadlessHost::shutdown()`），并对照异键查询与超体积跨会话噪声预览、完成后核对 OS 进程表 PID、双库状态及源码树时
- **THEN** 同键并发请求严格仅拉起 `1` 次子进程且所有调用方获取一致结果（Leader 异常或停机取消时全部等待方即刻唤醒返回），查询完成后 OS 子进程立即退出归零、无常驻热读连接、`read_pool.rs` 物理不存在、`PreviewScopeTracker` 精确隔离噪声且控制帧 `< 256 KiB`、`transcript.db`/`control.db` 保持零写入

### Requirement: 下行风控与鉴权错误单次脱敏透传且零跨会话熔断锁死

当受管下行 Harness 返回 `401`/未认证、`403`/`Terms of Service`/`suspended` 受限或 `429`/配额与速率限制信号时，宿主适配器 MUST 仅在当次调用或回合中将其脱敏分类映射为 `HarnessAuthRequired`、`HarnessTosRestricted` 或 `HarnessQuotaExhausted` 向上报告并确保错误正文与日志零泄漏秘文；系统 MUST 严禁切入跨会话持久 `Open` 熔断锁死状态，绝不阻断后续新建、恢复或只读请求。

#### Scenario: `401`/`403 ToS`/`429` 单次分类脱敏透传且不阻断后续新建、恢复与外部只读调用

- **WHEN** 下行标准 ACP 模拟桩依次在包含合成秘文哨兵的错误响应或瞬态退出 `stderr` 中触发 `401 Unauthorized`、`403 Terms of Service restricted` 与 `429 Quota exhausted`，随后立刻将模拟桩切回正常响应（全程不调用任何手动熔断重置）并针对同一 `harness_id` 发起新建会话、恢复会话与外部只读查询时
- **THEN** 当次调用/回合精确返回 `HarnessAuthRequired`、`HarnessTosRestricted` 或 `HarnessQuotaExhausted`；紧随其后的新建、恢复与只读请求全部直通放行拉起新子进程正常完成，配置与诊断视图恒维持 `circuitState: Closed`，且全部错误文本与日志中合成秘文出现次数严格为 `0`

### Requirement: Google Antigravity (`agy`) BYO-CLI 零凭证触碰、登录环境原样透传与完整子代理边界

宿主与下行 ACP 驱动对 Google Antigravity（`agy`）MUST 仅通过无 Shell 受管子进程拉起官方 CLI（默认参数 `["acp"]`），严禁读取/缓存 Antigravity 认证目录或执行多账号池化轮询；除底层受管进程原语统一剥离 Auriga 内部 IPC 线索外，宿主 MUST 原样透传宿主机 `LoginEnvSnapshot`，且不对合法拓扑内的跨子代理委派施加递归深度上限或速率限流拦截。

#### Scenario: `agy` 原样透传登录环境、剥离内部 IPC 线索、零凭证读取与无拦截完整子代理透传

- **WHEN** 配置 `agy` 受管命令（注入常规宿主机环境变量、内部 IPC 线索环境变量与隔离诱饵认证文件）并运行标准 ACP v2/v1 会话，期间连续触发递归深度大于 `3` 层（如 `4` 层）与 `10` 秒内超过 `16` 次（如 `20` 次）的嵌套及突发合法子代理委派与子审批，随后检查子进程继承环境与全部 `auriga.log*` 时
- **THEN** 下行仅剥离 `AURIGA_LOCAL_IPC_*` 等内部通道线索并原样透传其余 `LoginEnvSnapshot` 环境变量，严禁额外环境过滤或读取用户认证目录；v2/v1 完整 Agent Loop 与超原深度/速率阈值的合法子代理树及反向审批 100% 完整透传不误拦截、维持 `SessionActor` 有序，停机后进程树归零且日志零泄露秘文哨兵

## REMOVED Requirements

### Requirement: Google Antigravity (`agy`) BYO-CLI 零凭证触碰与完整 Agent Loop 边界

**Reason**: Issue `#340`（`HA-01`）移除了旧版特定于 `agy` 的子代理深度/速率限流与额外环境变量最小化过滤规则，改由支持声明式描述符与原样 `LoginEnvSnapshot` 透传的替换需求表达。

**Migration**: 由本增量新增需求 `Google Antigravity (\`agy\`) BYO-CLI 零凭证触碰、登录环境原样透传与完整子代理边界` 承接，并延续使用稳定测试用例 `ACP-031`。

### Requirement: 按 `harness_id` 的并发进程上限与只读 Singleflight 合并

**Reason**: Issue `#340`（`HA-01`）收口 Auriga 为纯粹 BYO-CLI 宿主编排层，清退越界的节点级并发进程槽位门控、`agy <= 3` 隐式上限、三级抢占驱逐与 `ExternalReadWarmer` 常驻读池。

**Migration**: 由本增量新增需求 `声明式 HarnessDescriptor 接线与无门控并发直通` 及 `标准 ACP 外部只读 Singleflight 去重即用即关` 承接；原废弃 `ACP-047`、`ACP-048` 从长期套件退役，核心回归收口于修订后的 `ACP-031`、`ACP-032` 与 `DAEM-033`。

### Requirement: `agy` 风控与鉴权快速熔断器

**Reason**: 二态持久 `Open` 熔断器会在单次瞬态错误后跨会话锁死整个 `harness_id` 并强制依赖手动重置；Issue `#340`（`HA-01`）将其清退为单次请求级风控分类透传。

**Migration**: 由本增量新增需求 `下行风控与鉴权错误单次脱敏透传且零跨会话熔断锁死` 与修订后的 `ACP-033` 承接。
