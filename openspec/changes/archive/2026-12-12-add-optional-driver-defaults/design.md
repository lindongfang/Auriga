# Design

## Context

见 [提案](proposal.md)。宿主 `HarnessDriverBackend` 已为派生、回退提供显式拒绝，控制面 `HarnessPort` 已为列举、预览和删除提供相同的错误默认值。已有 ACP 和 Codex 后端都显式实现本次涉及的四个操作。

## Goals / Non-Goals

仅支持对话的实现可省略四个可选操作。保持新建会话与会话句柄的发送、取消和关闭职责。沿用进程所有权、停机顺序、能力发现和现有 trait 划分。

## Decisions

### 可选操作与关闭职责

直接在宿主 SPI 中为 `resume_session`、`list_external_sessions`、`preview_external_session`、`delete_native_session` 提供返回 `Err(CapabilityUnsupported)` 的默认 future。控制面端口为 `resume_session` 提供相同缺省行为，其余三个采用已有默认实现。默认方法不调用适配器、探针、启动接口或其他 driver 方法。实现了具体操作的驱动继续消费原参数。能力标志保持由既有显式声明或 ACP 握手发现提供，禁止用冷态目录缓存拦截需要真实协商的调用。

`start_session` 及 `HarnessSessionHandle::{prompt,cancel,shutdown}` 保持必实现。无后端级共享资源的实现可沿用 `HarnessDriverBackend::shutdown` 的空操作，拥有共享资源的后端负责确定性关闭。保持适配器的后端去重、前缀校验、单飞选路和控制面的 `SessionActor` 恢复错误传播。外部会话首次接管失败仍由控制面回滚本地登记。

### 删除结果

两层接口中 `Ok(true)` 仅表示原生删除成功。使用 `Ok(false)` 表示已完成下行处理但没有确认原生删除，`Err` 表示能力缺失或运行失败。Codex 调用 `thread/delete` 成功返回 `Ok(true)`，只有方法不存在时向原 `threadId` 发送 `thread/archive`，归档成功返回 `Ok(false)`，归档和删除的其他失败继续传播。标准 ACP 保留 `session/delete` 的可选确认字段语义。控制面仍独立完成本地清理，将原生请求委派情况与原生删除结果分别写入既有字段。`nativeDeleteAttempted` 记录已委派给下行接口的尝试，即使所选驱动默认拒绝。

## Risks / Trade-offs

- [将默认拒绝误做成前置能力门禁] → 固定路由不改，验证已实现 ACP 协议的能力发现和原生支持矩阵。
- [归档成功被读为彻底删除] → 在下行实收报文、适配器结果和硬删除响应三处核对同一次归档回退。

## 出站启动参数与线缆 JSON 对照表

按 [Harness 管控原则](../../../../docs/architecture/backend/harness.md)，观测态来自驱动回报，覆写态来自显式选择。缺省拒绝没有下行交互。已实现的会话与删除操作沿用下表的既有请求。

| 路径 | 出站参数或 JSON | 观测与覆写核对 |
| --- | --- | --- |
| 四个缺省操作 | 无启动参数、无 JSON | 保持输入约束，直接返回错误 |
| ACP 新建及常规回合 | 配置的最小入口参数，`session/new` 含原工作区，`session/prompt` 含标准提示内容 | 未选择的模型或模式不发配置 RPC |
| ACP 恢复后下一轮 | 按协商使用 `session/resume` 或 `session/load`，保留 `sessionId`、工作区及标准字段 | 回包只记观测值，后续 `session/prompt` 不发生配置回灌 |
| Codex 新建、恢复和常规回合 | 默认 `app-server --stdio`，`thread/start`、`thread/resume`、`turn/start` 保留必要工作区、线程及提示内容 | 未改模型、权限和推理强度省略或 `null`，恢复回包不转成覆写 |
| Codex 删除及归档 | 首发 `thread/delete`，仅收到 `-32601` 时对同一 `threadId` 发 `thread/archive` | 沿用已选守护，不增加能力探测或变更环境 |
