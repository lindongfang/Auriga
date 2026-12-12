# 可选驱动操作默认拒绝

## Why

只提供对话的驱动也必须重复实现恢复、列举、预览和删除。#521 要求这些操作可省略，并统一返回能力不支持。现有 Codex 归档回退还会将原生删除标记为成功，需要按硬删除协议中两个结果字段的含义分别报告。

## Success Criteria

- SC1：最小驱动和控制面端口替身可省略恢复、列举、预览和删除。这些入口返回 `CapabilityUnsupported`，即使调用携带有效会话 ID 或分页游标也不启动进程、不发送请求或构造成功结果。
- SC2：本地硬删除与尽力而为的原生删除分别报告。Codex 保留仅在方法不存在时的归档回退，归档成功时原生删除结果为 `false`，其余失败按原有路径处理。
- SC3：ACP 和 Codex 已实现的操作、能力声明和跨驱动隔离通过回归验证。新建、发送、取消和关闭仍由具体实现承担。暂不拆分驱动 trait。

## What Changes

- 统一 `HarnessDriverBackend` 和 `HarnessPort` 四个可选会话操作的缺省行为。
- 保留 Codex 归档降级动作，校正原生删除结果。延续现有线上字段及本地清理流程。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `acp-driver`：新增可选操作的默认拒绝契约，明确 Codex 原生删除和归档回退的结果。

## Impact

涉及宿主驱动 SPI、控制面端口、Codex 删除结果及相应验证入口。复用现有错误类别和布尔字段。主管进程的所有权、控制面授权、持久化和依赖边界沿用既有架构。

## Exploration

范围来自 [#521](https://github.com/lindongfang/Auriga/issues/521) 和 [#505](https://github.com/lindongfang/Auriga/issues/505)。对照现有硬删除规格及公开响应字段，`nativeDeleteSucceeded` 已定义为原生删除是否成功。Codex 回退归档的返回值与字段定义存在偏差，本次对齐该定义。沿用「原生会话」「归档」「硬删除」的现有术语及 ADR-0028、ADR-0029。
