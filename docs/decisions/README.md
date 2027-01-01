# 架构决策

重要设计决策按 `<id>-<slug>.md` 命名，状态使用 `Draft`、`Approved`、`Superseded` 或 `Deprecated`。

跨模块改动、公共接口、状态流和高风险路径必须记录设计边界、兼容性、权限、安全、性能和回滚方式。

## 决策索引

| ID | 文档 | 状态 | 摘要 |
| --- | --- | --- | --- |
| 001 | [Auriga 技术选型](001-auriga-technology-selection.md) | Draft | 裁剪后的 Rust 节点、SQLite 单写入者、HTTP 命令 + WebSocket 事件流双凭证认证、共享双驱动与三环开放插件选型 |
| 002 | [Auriga 流程编排架构决策](002-workflow-orchestration.md) | Superseded | 原中央控制面方案，已被 003 取代 |
| 003 | [节点自包含运行时决策](003-node-owned-orchestration.md) | Draft | 节点自包含托管三阶段统一模型（直聊、群聊与流程均归属目标节点）与数据所有权红线 |
| 004 | [架构裁剪与模块边界决策](004-architecture-pruning-and-boundaries.md) | Draft | 4 个 Rust crate、`node::gateway` 内部入口、三环开放能力模型、HTTP+WS 混合架构、零正文复制与 1 源码 2 产物 |
