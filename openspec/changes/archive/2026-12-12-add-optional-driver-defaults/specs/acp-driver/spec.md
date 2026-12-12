## ADDED Requirements

### Requirement: 可选会话操作的默认拒绝

未实现会话恢复、外部会话列举、外部会话预览或原生删除的驱动及控制面调度端口 MUST 对相应操作返回 `CapabilityUnsupported`，且不启动进程、不发送下行消息。驱动能力声明 MUST 如实反映已支持的操作。

#### Scenario: 缺省可选操作明确拒绝

- **WHEN** 只支持基本对话的驱动或端口收到未实现的恢复、带分页游标的列举、预览或原生删除请求
- **THEN** 相应入口 MUST 返回 `CapabilityUnsupported`，禁止改做新建会话、丢弃请求约束后继续执行、返回空结果或报告删除成功

#### Scenario: 既有驱动继续按声明处理会话操作

- **WHEN** 选中标准 ACP 或 Codex 原生轨道并调用其已实现的会话操作，或某个实例未协商到该操作的能力
- **THEN** 宿主 MUST 保持现有轨道、原生会话归属和请求参数，按已选驱动的具体契约执行或返回错误，禁止切换轨道或将未知能力当作成功

## MODIFIED Requirements

### Requirement: Codex 原生线程生命周期、无重放同步预览与降级删除

原生 Codex 驱动暴露给控制面的原生会话标识 MUST 幂等冠以 `codex-thread:` 前缀并在下行前还原 `threadId`；`start_session`/`resume_session` 分别映射 `thread/start`/`thread/resume` 并原子绑定根路由；外部列举、无重放同步预览（`thread/list`、`thread/read(includeTurns: true)`）、删除、派生、回退与模型列举均 MUST 直接复用节点级唯一共享守护执行一元 RPC（零 `CodexReadWarmer` 读池及零残留读池 TTL 兼容接口）。会话停机卸载时 MUST 先注销本地路由再发送有界超时 `thread/unsubscribe`（`-32601`/断连忽略）并清理临时目录，绝不关闭共享守护；删除 MUST 优先调 `thread/delete`，仅 `-32601` 时降级 `thread/archive`。仅 `thread/delete` 成功时 MUST 报告原生删除成功，本地硬删除结果独立报告。

#### Scenario: 原生会话创建/恢复、无重放预览与 delete 优先降级 archive

- **WHEN** 宿主针对 `"codex"` 原生轨道依次执行外部会话分页列举、`thread/read(includeTurns: true)` 同步预览、新建与恢复线程（均以 `codex-thread:` 前缀返回与传入，且 `thread/start` 响应同批紧跟反向审批）、会话句柄卸载（`shutdown()`），以及在“支持 `thread/delete`”、“仅支持 `thread/archive`（`thread/delete` 返回 `-32601`）”、“两者均返回 `-32601`”和“返回非 `-32601` 错误”四种服务端下调用 `delete_native_session` 时
- **THEN** 分页列举、同步预览、删除与新建/恢复线程 MUST 复用节点级共享守护连接，零流式事件重放且仅完成单次共享 `initialize` 握手；`OnResponseSync` MUST 在读线程原子绑定根路由；会话句柄停机时 MUST 先注销本地路由再发送有界超时 `thread/unsubscribe` 且保持共享守护进程持续存活；删除操作 MUST 优先调 `thread/delete`，仅在 `-32601` 时降级 `thread/archive`，归档成功 MUST 将原生删除结果记为 `false`，均不支持返回 `CapabilityUnsupported`，非 `-32601` 错误直接向上传播
