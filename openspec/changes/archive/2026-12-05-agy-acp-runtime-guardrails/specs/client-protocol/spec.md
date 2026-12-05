## ADDED Requirements

### Requirement: Harness 运行时健康、风控熔断契约与本机管理指令

共享通信协议 MUST 新增风控与熔断公开错误分类、带 `Unknown` 安全兜底的前向兼容熔断状态/原因/部署建议枚举，以及 Harness 诊断明细与运行时配置模型；`HostDoctorSummary` MUST 向后兼容扩展可选 `harnesses` 诊断明细列表；协议指令联合 MUST 新增仅限本机管理授权的 `harness_config_list`、`harness_config_update`、`harness_circuit_reset` 三条强类型指令及响应，并同步导出至 TypeScript 契约与客户端强类型传输映射。

#### Scenario: 风控枚举前向兼容、旧版 `HostDoctorSummary` 兼容与指令授权裁剪

- **WHEN** 分别编解码 `harness_config_list`、`harness_config_update`、`harness_circuit_reset` 指令、含 `harnesses`（`HarnessDoctorEntry`）的新版 `HostDoctorSummary`、省略 `harnesses` 的旧版样本及含未知枚举字符串的样本（覆盖 `ContractErrorCategory` 风控分类、`HarnessCircuitStateWire`、`HarnessCircuitReasonWire`、`HarnessDeploymentAdvisoryWire`），并以 `RemoteClient` 调用管理指令时
- **THEN** 全部新指令与状态枚举 MUST 按 `snake_case` / `camelCase` 规则无损往返且未知枚举退化为 `Unknown`；旧版样本 MUST 正常反序列化为空列表；`RemoteClient` 越权调用 MUST 被控制面返回 `Unauthorized` 拒绝，且生成的 `contract.ts` 与 Rust 真源逐字一致
