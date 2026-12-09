# Auriga Shared Protocol JSON Schema (v1)

本目录保存由单一真源 [auriga-contract](../../../crates/contract/src/lib.rs) 自动生成的公开通信协议 JSON Schema（Draft 2020-12）。

## 权威与生成方式

- **单一真源**：Rust 共享契约库 `crates/contract/src/lib.rs`（`PROTOCOL_VERSION = 1`）。严禁手工编辑生成产物，所有协议演化均须先修改 `auriga-contract`。
- **Schema 文件**：[auriga-protocol.v1.schema.json](auriga-protocol.v1.schema.json)
- **重新生成**：在仓库根目录执行：

```bash
AURIGA_UPDATE_JSON_SCHEMA=1 cargo test -p auriga-contract --locked
```

- **漂移门禁**：默认执行 `cargo test -p auriga-contract --locked` 会验证该文件与 `auriga-contract` 的逐字节一致，并使用内置 JSON Schema 校验器验证 [wire_samples.json](../../../crates/contract/tests/fixtures/v1/wire_samples.json) 与负向畸形样例。

## 类型约定

- **闭合指令与帧联合**：`ClientFrame`、`ServerFrame`、`CommandPayload`（45 个指令 `action`）及 `CommandResponse` 为闭合判别联合，未知变体将被拒绝。
- **开放前向兼容枚举**：`AccessScope`、`ClientKind`、`RemotePeerRole`、`ContractErrorCategory`、`TimelineItemKind`、`UserPromptStatus`、`PlanChecklistItemStatus`、`ElicitationCardStatus`、`WorkspaceFileChangeKind`、`WatchTopic`、`DriverTrackWire`、`HarnessIntegrationSource`、`FileDiffChangeKind` 等 25 个开放枚举在 Schema 中表达为既包含已知值清单、亦接受未来字符串变体的 `anyOf`，与在线 `#[serde(other)]` 前向兼容语义一致。
- **不透明代际令牌**：`TimelineGeneration` 在线序列化为 `tg1_<16hex>_<16hex>` 格式的不透明字符串，客户端仅做等值比较。
- **可选能力协商与加密提醒摘要规范**：
  - `FEATURE_ATTENTION_DIGEST_HPKE_V1`（`"attention_digest_hpke_v1"`）：启用针对 `RemoteNotifier` 的 `AttentionDigestEnvelope` 定长 **`256B`** 明文填充与 RFC 9180 HPKE 加密提醒摘要流（基础套件为 `DHKEM(P-256, HKDF-SHA256)` + `HKDF-SHA256` + `ChaCha20Poly1305`），其中 AAD 规范化拼装为定界长度前缀编码 `"auriga-attention-digest-aad-v1\0" || len32_be(nodeId) || len32_be(pushTargetId) || revision_be64 || len32_be(urgency)`。
  - `FEATURE_PUSH_TARGET_BINDING_V1`（`"push_target_binding_v1"`）：允许已配对 `RemoteClient` 通过 `push_target_register` / `push_target_unregister` 绑定并管理通知公钥与中继委托关系。
