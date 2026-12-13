# Proposal

## Why

[后端迁移计划](../../../../docs/plans/backend-refactor/overview.md)阶段 4 先独立验证驱动开发接口。现有接口直接引用宿主、控制面端口和客户端协议类型，无法独立编写驱动。

## Success Criteria

用户要求「按计划继续推进到阶段 7，待决产品语义另行确认」。本次为阶段 4 的十包检查点。

- SC1 独立 Cargo 项目仅依赖 auriga-harness-api 即可声明并构造驱动，创建会话、发出结构化事件、答复交互、确认提交、取消和关闭。
- SC2 接口隔离只读观测和显式覆写，保留原生选项原文与提交结果。可选操作默认拒绝。附件按调用方提供的受限读取能力访问，显式约束大小。
- SC3 十包依赖检查，API 无工作区依赖，不引入下行协议实现、数据库或客户端契约。宿主共用轨道和生命周期定义。当前真实驱动行为与注册位置不变。

## What Changes

引入独立 Rust 接口和最小驱动示例。原生注册、驱动执行、实例与附件实现的迁移另行实施。

## Capabilities

### New Capabilities

无新增终端能力。

### Modified Capabilities

无。现行 acp-driver 和 session-execution 规格不变。

## Impact

工作区、宿主类型引用、依赖检查与文档。无新增第三方包、客户端命令、启动参数或持久格式。

## Exploration

已核对 ADR-0038 和驱动管控。沿用现有事件与交互语义，独立模型不取得业务裁决权。
