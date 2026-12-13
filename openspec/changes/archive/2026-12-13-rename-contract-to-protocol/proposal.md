# Proposal

## Why

按 ADR-0038 先明确客户端公共协议包的名字，为后续拆分下行原生协议和客户端传输提供稳定的依赖入口。

## Success Criteria

用户要求「现在按照backend-refactor/overview\.md文档，推进后端重构吧」。

- SC1 工作区仍为七包，仅将 Rust 公共协议包、目录和导入统一迁至 auriga-protocol、crates/protocol 和 auriga_protocol。默认和全特性下网关的工作区传递依赖仅为协议包。
- SC2 v1 线上帧样本、JSON Schema 与 TypeScript 类型不变，生成器默认校验通过，生产依赖仍限 serde 和 serde_json。
- SC3 当前构建、测试、规格和操作说明使用新入口。保留历史证据，不迁移历史库、驱动、桌面或任何存储格式。

## What Changes

- **BREAKING** Rust 使用者同步改 Cargo 包名与导入，移除旧入口。
- 更新依赖门禁、导出说明和测试路径。保留客户端 npm 包名和协议版本。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `client-protocol` 更新三项既有要求中的 Rust 真源名称与样本位置。

## Impact

影响协议包及四个直接使用方、锁文件、工具与验收资产。网络握手、授权、会话和数据库行为保持不变。

## Exploration

按 [迁移计划](../../../../docs/plans/backend-refactor/overview.md) 首批顺序执行。已核对术语表和后端架构第 4 节，客户端协议与 Harness 下行协议分属不同边界。沿用 ADR-0038，无新增待决产品语义。
