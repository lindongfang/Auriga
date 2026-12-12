# Proposal

## Why

会话建连、配置裁决和持久绑定共用一个长流程，启动已应用与后置应用很难独立验证。前置权限发现工作 #512 已合入，可以沿用其能力来源边界完成这次重构。

## Success Criteria

用户要求「拉取最新代码后，推进issue 522」。以 [#522](https://github.com/lindongfang/Auriga/issues/522) 为验收依据。

- SC1 覆盖新建、恢复、显式配置各自可达的启动已应用、后置应用、局部成功、校验拒绝及绑定失败。失败时回收本次打开的句柄，绑定失败时无成功挂载或发布。
- SC2 常规回合和恢复不回环观测默认值。仅重放驱动要求保留且用户明确修改的维度。局部成功按 `applied_patch` 和本次会话的持久语义同步。
- SC3 按调用次数与 Watch 顺序验收。由唯一 `SessionActor` 串行处理绑定和状态发布，沿用驱动端口、静态选路和公开协议。

## What Changes

- 将覆写合并、启动配置选择和建连后复核从 Actor 的异步流程提取为纯计算。
- 将连接后配置、持久绑定、句柄交接和状态发布安排为可分别验证的步骤，确定失败集中回收。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

无。沿用 `session-execution` 和 `acp-driver` 的能力边界，采用 `skip_specs: true`。

## Impact

涉及 `crates/control-plane/src/domain/session_hub.rs`、`session_config.rs` 和对应测试。继续使用既有控制存储、驱动端口和客户端契约。

## Exploration

以 `51928363` 的 #512 为基线，保留仅握手、工作区已确认和当前会话已确认的区别。对照 [Harness 管控原则](../../../../docs/architecture/backend/harness.md) 与 [术语表](../../../../docs/architecture/glossary.md)，沿用观测态、覆写态和根会话 Actor，所需取舍均在本变更内部。
