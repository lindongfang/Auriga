# 将控制面分层合入 Node

## Why

Node 已建立模块门禁，现可将控制面迁入宿主并保留签发与业务隔离。

## Success Criteria

> 继续推进第 4 步，将控制面分层合入 Node，按计划完成编码和验证，推进到集成交付门禁，暂不考虑前端，不推送。

- SC1 四层迁入 Node，移除旧成员和依赖，库与 CLI 同源，网关与双库仍独立。
- SC2 三种控制通道统一握手且拒绝绕过，撤权断连，主子会话并发审批仅一次生效。
- SC3 保持签发可见性、四层方向和端口隔离，限制 hpke 生产用途，解密仅测试，更新门禁、编译反例、套件路径和文档。

## What Changes

- **BREAKING** 移除内部 auriga-control-plane 包，控制面进入节点私有模块，外部 SDK 保持受限。
- 不改变业务、线缆、下行驱动、存储和权限。暂不合入网关、不改前端。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `session-execution`：唯一根 SessionActor 定序要求的归属随包迁移，行为保持。

## Impact

Rust 工作区、节点、后端集成测试、长期用例执行路径和架构文档。三种控制通道与双库契约保持。

## Exploration

按[迁移计划](../../../../docs/plans/backend-refactor/overview.md)第 4 步及 ADR-0042、0043 执行。已复核[术语表](../../../../docs/architecture/glossary.md)，沿用现有裁决。
