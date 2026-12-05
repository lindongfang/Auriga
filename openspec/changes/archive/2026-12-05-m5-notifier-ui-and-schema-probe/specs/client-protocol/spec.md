## ADDED Requirements

### Requirement: 公开协议版本化 JSON Schema 单一真源导出与防漂移门禁

`auriga-contract` MUST 作为唯一真源在测试与导出阶段生成覆盖公开客户端共享协议全部顶层入口类型（`ClientFrame`、`ServerFrame`、`CommandPayload`、`CommandResponse`、`WatchState`、`AttentionDigestPlaintext`、`ContractErrorCategory` 及关联传输结构）的版本化 JSON Schema 资产至 `schemas/protocol/v1/auriga-protocol.v1.schema.json`，并配套发布多语言移动端/推送中继接入对接说明；Schema 生成逻辑及元数据注解库（`schemars`）MUST 严格限定在开发测试期启用，绝不引入 `auriga-contract` 生产运行时依赖；契约自动化测试 MUST 在未显式设置更新环境变量的默认模式下执行 Rust 真源输出与仓储 Schema 文件的逐字零漂移校验，同时核验 `v1` 线上典型消息样本相对导出 Schema 的结构覆盖一致性。

#### Scenario: 公开协议 JSON Schema 导出逐字一致、样本兼容校验及生产零新依赖

- **WHEN** 在默认校验模式下运行 `crates/contract` 单元测试与跨仓库依赖规则检查（未设置 `AURIGA_UPDATE_JSON_SCHEMA`），并校验 `schemas/protocol/v1/auriga-protocol.v1.schema.json` 中的 `$defs`、所有顶层帧变体及 `AttentionDigestPlaintext` 定义与 `crates/contract/tests/fixtures/v1/wire_samples.json` 样本结构及 `crates/contract/Cargo.toml` 依赖清单时
- **THEN** 测试从当前 `auriga-contract` 类型实时渲染的规范 JSON Schema 文本 MUST 与仓内已提交的 `schemas/protocol/v1/auriga-protocol.v1.schema.json` 逐字完全一致；Schema MUST 完整覆盖全部 34 类强类型指令、全部 `ServerFrame` / `WatchState` 与 `AttentionDigestPlaintext` 结构且正确兼容 `v1` 线上 JSON 样本；`auriga-contract` 生产 `[dependencies]` MUST 保持零新增外部运行时依赖，全工作区依赖图与许可证策略 MUST 通过合规校验
