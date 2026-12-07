## MODIFIED Requirements

### Requirement: 下行风控与鉴权错误单次脱敏透传且零跨会话熔断锁死

当受管下行 Harness 返回 `401`/未认证、`403`/`Terms of Service`/`suspended` 受限或 `429`/配额与速率限制信号时，宿主适配器 MUST 仅在当次调用或回合中将其脱敏分类映射为 `HarnessAuthRequired`、`HarnessTosRestricted` 或 `HarnessQuotaExhausted` 向上报告并确保错误正文与日志零泄漏秘文；系统 MUST 严禁切入跨会话持久 `Open` 熔断锁死状态，绝不阻断后续新建、恢复或只读请求。

#### Scenario: `401`/`403 ToS`/`429` 单次分类脱敏透传且不阻断后续新建、恢复与外部只读调用

- **WHEN** 下行标准 ACP 模拟桩依次在包含合成秘文哨兵的错误响应或瞬态退出 `stderr` 中触发 `401 Unauthorized`、`403 Terms of Service restricted` 与 `429 Quota exhausted`，随后立刻将模拟桩切回正常响应并针对同一 `harness_id` 发起新建会话、恢复会话与外部只读查询时
- **THEN** 当次调用/回合精确返回 `HarnessAuthRequired`、`HarnessTosRestricted` 或 `HarnessQuotaExhausted`；紧随其后的新建、恢复与只读请求全部直通放行拉起新子进程正常完成，且全部错误文本与日志中合成秘文出现次数严格为 `0`

### Requirement: Codex 原生线程生命周期、无重放同步预览与降级删除

原生 Codex 驱动暴露给控制面的原生会话标识 MUST 幂等冠以 `codex-thread:` 前缀并在下行前还原 `threadId`；`start_session`/`resume_session` 分别映射 `thread/start`/`thread/resume` 并原子绑定根路由；外部列举、无重放同步预览（`thread/list`、`thread/read(includeTurns: true)`）、删除、派生、回退与模型列举均 MUST 直接复用节点级唯一共享守护执行一元 RPC（零 `CodexReadWarmer` 读池及零残留读池 TTL 兼容接口）。会话停机卸载时 MUST 先注销本地路由再发送有界超时 `thread/unsubscribe`（`-32601`/断连忽略）并清理临时目录，绝不关闭共享守护；删除 MUST 优先调 `thread/delete`，仅 `-32601` 时降级 `thread/archive`。

#### Scenario: 原生会话创建/恢复、无重放预览与 delete 优先降级 archive

- **WHEN** 宿主针对 `"codex"` 原生轨道依次执行外部会话分页列举、`thread/read(includeTurns: true)` 同步预览、新建与恢复线程（均以 `codex-thread:` 前缀返回与传入，且 `thread/start` 响应同批紧跟反向审批）、会话句柄卸载（`shutdown()`），以及在“支持 `thread/delete`”、“仅支持 `thread/archive`（`thread/delete` 返回 `-32601`）”、“两者均返回 `-32601`”和“返回非 `-32601` 错误”四种服务端下调用 `delete_native_session` 时
- **THEN** 分页列举、同步预览、删除与新建/恢复线程 MUST 复用节点级共享守护连接，零流式事件重放且仅完成单次共享 `initialize` 握手；`OnResponseSync` MUST 在读线程原子绑定根路由；会话句柄停机时 MUST 先注销本地路由再发送有界超时 `thread/unsubscribe` 且保持共享守护进程持续存活；删除操作 MUST 优先调 `thread/delete`，仅在 `-32601` 时降级 `thread/archive`，均不支持返回 `CapabilityUnsupported`，非 `-32601` 错误直接向上传播
