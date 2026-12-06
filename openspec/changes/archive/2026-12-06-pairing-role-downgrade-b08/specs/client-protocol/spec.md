## MODIFIED Requirements

### Requirement: Git Worktree 隔离生命周期字段与 2A 配对最小权限降级契约

共享通信协议 MUST 为 `SessionCreateParams` / `SessionForkParams` 扩展可选 Worktree 参数、为 `SessionSummary` 扩展 Worktree 状态与脱敏 `worktreePath`、为 `SessionArchiveParams` / `SessionDeleteHardParams` 扩展默认 `false` 的 `cleanupWorktree`，并为 `PairingRequestDecideParams` 扩展可选 `grantedRole`；控制面 MUST 对未实现 Worktree 返回 `CapabilityUnsupported`，对 `Some(RemotePeerRole::Unknown)` 及拒绝配对附带 `grantedRole` 在入口前置返回 `InvalidRequest`，且契约须同步导出至 TS、JSON Schema 与 `v1` 样本。

#### Scenario: Worktree 与 `grantedRole` 向后兼容、失败关闭及跨端 TS/Schema 零漂移

- **WHEN** 编解码携带与省略 Worktree 生命周期字段（`useWorktree`、`baseBranch`、`newBranch`、`gitBranch`、`isWorktree`、`worktreePath`、`worktreeCleaned`、`cleanupWorktree`）的会话载荷、携带或省略 `grantedRole`（含未知角色字符串）的 `PairingRequestDecideParams`，执行控制面入口前置失败关闭与未实现 Worktree 保护校验，并运行无更新环境变量的 `ts_bindings`、`json_schema`（`41` 个闭合 `CommandPayload` 变体）、`v1/wire_samples.json` 全量样本校验及前端 `contract-types.test.ts` 正负向断言时
- **THEN** 省略新增字段的旧版载荷 MUST 正常解码（`cleanupWorktree == false`、`isWorktree == false`、`worktreeCleaned == false`、`grantedRole == None`），未知 `grantedRole` 字符串 MUST 解析为 `Some(RemotePeerRole::Unknown)` 且 `SessionSummary` `Debug` MUST 隐匿 `worktreePath`；控制面对 `pairing_request_decide` 携带 `Some(RemotePeerRole::Unknown)` 或在 `approve == false` 时携带非空 `grantedRole` MUST 在入口前置返回 `InvalidRequest`，对其余未实现 Worktree 请求 MUST 返回 `CapabilityUnsupported`；`contract.ts` 与 `auriga-protocol.v1.schema.json` MUST 与 Rust 真源逐字一致且前端正负向类型断言零错误通过
