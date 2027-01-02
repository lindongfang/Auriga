# 架构决策

重要设计决策按 `<id>-<slug>.md` 命名，状态使用 `Draft`、`Approved`、`Superseded` 或 `Deprecated`。

跨模块改动、公共接口、状态流和高风险路径必须记录设计边界、兼容性、权限、安全、性能和回滚方式。

## 决策索引

| ID | 文档 | 状态 | 摘要 |
| --- | --- | --- | --- |
| 001 | [Auriga 技术选型](001-auriga-technology-selection.md) | Draft | 裁剪后的 Rust 节点、SQLite 单写入者、HTTP 命令 + WebSocket 事件流双凭证认证、共享双驱动与三环开放插件选型 |
| 002 | [Auriga 流程编排架构决策](002-workflow-orchestration.md) | Superseded | 原中央控制面方案，已被 003 取代 |
| 003 | [节点自包含运行时决策](003-node-owned-orchestration.md) | Draft | 节点自包含托管三阶段统一模型（直聊、群聊与流程均归属目标节点）与数据所有权红线 |
| 004 | [架构裁剪与模块边界决策](004-architecture-pruning-and-boundaries.md) | Partially Superseded | 三环开放能力、HTTP+WS 混合架构、零正文复制与 1 源码 2 产物继续生效；Crate 划分与节点内部分层已由 005 替代 |
| 005 | [统一插件 SPI、对等内置插件与节点四层底架决策](005-plugin-spi-and-node-kernel.md) | Approved | 7 后端 Rust crate + 1 桌面壳、4 纯净前端 npm Workspaces、`auriga-plugin-spi` 零 `tokio` 消灭双写、内置插件物理平权与节点四层底架 |
| 006 | [直聊回合与原生审批的归属](006-direct-session-lifecycle.md) | Draft | 活动回合、原生审批防重、超时与观察者释放 |
| 007 | [直聊活动与后台任务](007-direct-session-activity.md) | Draft | 主回合结果与四态、子任务请求归属、断线与原生写入保护 |
