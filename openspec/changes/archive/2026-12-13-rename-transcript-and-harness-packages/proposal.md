# Proposal

## Why

完成 [阶段 1](../../../../docs/plans/backend-refactor/overview.md) 剩余两次更名，明确本地展示快照存储与下行协议边界，为以后的实现提取保留可比较基线。

## Success Criteria

用户要求「继续，完成后续迁移」。本变更按计划独立验证两个包，先历史库后下行协议。

- SC1 在七包图中将 transcript 切换为 transcript-store。宿主仍是直接消费者，历史、附件、数据库版本和位置不变。
- SC2 独立切换 harness-driver 为 harness-protocol，工作区传递依赖仅 platform，原生协议行为、客户端身份、参数、恢复和取消语义不变。
- SC3 两次更名各有独立构建与测试证据，修正护栏和文档，保持公共协议、网关和双库隔离。

## What Changes

- **BREAKING** Rust 使用者按两个新包名调整清单、路径和导入，无兼容别名。
- 不移动运行库实现，不新增 SDK、权限、下行命令、配置或持久字段。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `session-transcript` 两项已有存储需求的实现包名。
- `acp-driver` Codex 原生超集协议需求的实现包名。

## Impact

工作区、Cargo.lock、宿主和测试、当前设计及验收入口。沿用现行平台与协议边界，不引入新依赖。

## Exploration

依据 ADR-0038 和术语表区分展示快照、原生会话与驱动。授权限于既定迁移范围，后续涉及产品选择的阶段另行处理。
