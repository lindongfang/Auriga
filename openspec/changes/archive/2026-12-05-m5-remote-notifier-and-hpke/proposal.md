# Proposal: M5-1 外部推送中继作用域隔离、级联撤销与定长 HPKE 加密摘要流

## Why

独立外部移动端与推送中继接入自托管 Auriga 单节点时，移动端退入后台断开 `RemoteClient` WSS 后仍需获得无感锁屏唤醒或桌面抢批后的静默消角标通知，同时宿主必须保持零中心云外连、零平台推送令牌存储及零活跃节拍侧信道泄漏。为规避与在途 `#268`、`#269`、`#273`、`#274` 在桌面设置页及后续 JSON Schema 冻结上的写冲突，先行推进纯后端加密推送底座与 CLI 闭环（M5-1）。

## Success Criteria

- **SC1（零中心外连与零平台推送凭据落库）**：宿主保持零主动外连推送服务器、零存储 APNs/FCM 平台推送令牌；推送中继以标准外部客户端经 Direct TLS 1.3 + SPKI 固定 + ES256 JWS 连入 `/api/access/v1/ws` 获取 `AccessScope::RemoteNotifier`。
- **SC2（`RemoteNotifier` 编译期物理隔离与作用域过滤）**：`ConnectionGrant::RemoteNotifier` 仅允许订阅 `WatchTopic::AttentionDigest`，拒绝一切 `Command`、`CursorStream` 与 `/api/access/v1/blobs`；每个中继设备仅能观测显式委托至自身 `notifier_device_id` 的 `pushTargetId` 信封，严禁暴露全局设备列表或其他中继的目标信封。
- **SC3（随机不透明 `pushTargetId` 与同事务级联撤销）**：仅已配对 `RemoteClient` 可经 `push_target_register` / `push_target_unregister` 为**自身 `grant.device_id()`** 绑定独立 P-256 HPKE 通知公钥与所属 `notifier`；由密码学安全随机源（`getrandom`）生成独立于真实 `deviceId` 的随机 `pushTargetId`（严禁由 `deviceId` 哈希派生）；撤销/重配对移动客户端或撤销中继时，在 `control.db` 单事务内原子级联清理关联绑定并立即停发/踢断连接。
- **SC4（256B 定长填充 + RFC 9180 HPKE + 强绑定 AAD）**：`AttentionDigestPlaintext` 严禁包含提示词正文、工具名、参数、文件路径或 Diff；明文统一采用带长度前缀的 `256B` 定长填充（超限按确定性优先级裁剪明细列表并保留全部核心计数）；采用 RFC 9180 HPKE Base Mode（`DHKEM(P-256, HKDF-SHA256) + HKDF-SHA256 + ChaCha20Poly1305`）加密并绑定长度定界 `(nodeId, pushTargetId, revision, urgency)` AAD，阻断篡改 `urgency`、跨目标替换或跨版本重放。
- **SC5（状态差分驱动与静默抑制）**：`WatchTopic::AttentionDigest` 绝不随普通提示、流式增量或会话列表刷新广播帧；仅在新增待决审批或活跃任务异常中断时下发 `alert`，待决项减少或归零时下发 `silent`，其余一切活动静默抑制零网络帧。
- **SC6（双轨门禁与依赖边界合规）**：`auriga-remote-gateway` 工作区传递闭包保持仅依赖 `auriga-contract`；`auriga-contract` 保持零异步/零密码学/零系统调用；全仓六大目标零 `aws-lc-rs`、零 OpenSSL、零 `MPL-2.0` 运行时污染并通过 `cargo deny check --locked` 与三平台兼容设计。
- **SC7（非目标隔离）**：本切片不改动 `@auriga/desktop-workbench`、不引入 `schemars`、不交付模拟协议探针宿主（均留待 M5-2 在 `#269` Batch 2 与 `#273` 收口后推进），亦不改动 `crates/harness-driver` 与 `crates/transcript`。

## What Changes

- **协议契约与 TS 类型同步（`auriga-contract`、`@auriga/contract-client`）**：
  - 定义 `AttentionDigestPlaintext` 强类型明文载荷、向后兼容扩展 `AttentionDigestEnvelope.revision`（`#[serde(default)]`）、新增强类型持久指令 `push_target_register` / `push_target_unregister`（`PushTargetRegisterParams` 对 `hpke_public_key_b64` 强制脱敏 `Debug`）、新增可选脱敏字段至 `PairedDeviceSummary`，以及特征协商常量 `FEATURE_ATTENTION_DIGEST_HPKE_V1` / `FEATURE_PUSH_TARGET_BINDING_V1`。
  - 同步更新 `v1/wire_samples.json`、`contract.ts` 与前端双向类型断言测试。
- **控制面持久化与信任级联（`auriga-control-plane`、`auriga-host`）**：
  - 引入已审计 RustCrypto 标准 `hpke`（纯 `nistp` + `chacha` + `getrandom` + `alloc` 最小特性），在 `domain/hpke_digest.rs` 与 `domain/attention.rs` 落地定长填充、AAD 绑定加密与差分状态机。
  - 升级 `control.db` 至 `PRAGMA user_version = 5`，新增带节点密钥签名保护的 `push_targets` 表，落实随机不透明 `pushTargetId` 签发、启动验签告警、客户端/中继级联撤销与跨机恢复清空，并在 `InMemoryControlStore` 保持事务一致。
  - 废除 M4 阶段对 `notifier` 设备的 SHA-256 确定性 `pushTargetId` 占位派生（改由客户端绑定按 `getrandom` 随机生成）。
- **订阅分发与 CLI/脱敏闭环（`auriga-control-plane`、`auriga-host`）**：
  - 在 `ingress/session.rs` 为 `WatchTopic::AttentionDigest` 拆分专属 `AttentionBroadcaster` 订阅循环，严格按 `notifier_scope_id` 过滤信封并实现无变更/无目标静默抑制。
  - 完善 `auri device list` 对推送绑定状态的脱敏展示，并在 `logging.rs` 增补 HPKE 字段脱敏规则。

## Capabilities

### New Capabilities

无

### Modified Capabilities

- `client-protocol`: 新增 `AttentionDigestPlaintext`、`push_target_register` / `push_target_unregister` 指令、`AttentionDigestEnvelope.revision`、`PairedDeviceSummary` 可选脱敏绑定字段与特性协商常量
- `control-store`: 升级 `control.db` 至 Schema v5，新增带节点签名的 `push_targets` 表、同事务级联清理及跨机身份轮转同步清空
- `device-trust`: 落地移动客户端自助 HPKE 公钥与 `notifier` 委托登记/注销、随机不透明 `pushTargetId`、启动验签与级联撤销、`notifier_scope_id` 隔离差分聚合及 256B 定长 HPKE + AAD 加密流
- `host-daemon`: 完善 `auri device list` 脱敏绑定展示、`logging.rs` HPKE 字段脱敏与无头全链路加密摘要流验收门禁

## Impact

- **受影响 Crate / 包**：`Cargo.toml`、`Cargo.lock`、`deny.toml`、`crates/contract`、`crates/control-plane`、`crates/host`、`clients/packages/contract-client`、`clients/tests`、`docs/`、`README.md`。
- **与在途变更关系**：与 `#274`（`crates/harness-driver`、`crates/host/src/harness_adapter`）写范围完全正交，通过独立 Worktree 与独立 `CARGO_TARGET_DIR` 并行推进；先于 M5-2 合入 `main`。

## Exploration

- **用户已确认基线**：用户明确指示按 Issue `#275` 的拆分与顺序推进 Milestone 5（先 M5-1 后 M5-2）。
- **`ADR-0007` 复评结论（顺延登记 `ADR-0024`）**：评估外部移动端应用商店审核滞后场景下“主版本严格相等 + `Hello.features` 能力协商”与“多主版本区间协商”后，确认继续维持 `PROTOCOL_VERSION = 1` 主版本严格相等 + 加法演进 + 安全枚举失败关闭 + 显式 `features` 协商（本切片接入 `attention_digest_hpke_v1` 与 `push_target_binding_v1`），避免多主版本状态机分裂与降级攻击面。
- **术语表核对（`docs/glossary.md`）**：已定义 **待关注事项摘要（AttentionDigest）** 与 **能力凭证令牌（CapabilityToken）**，与本切片语义完全一致，无需重复造词。
- **M4 存量占位排查**：核对 `crates/control-plane/src/app/mod.rs`、`crates/host/src/device_cli.rs` 与 `crates/host/src/control_store.rs` 发现 M4 阶段曾将 `paired_devices.push_target_id` 设为由 `device_id` SHA-256 派生的 `pt_<24hex>` 占位值；M5-1 将在新建/重批准 `notifier` 时停止生成该派生值（设为 `None`），改为客户端绑定表 `push_targets` 中基于 `getrandom` 的随机 `pt_<32hex>`，并保留旧有已落库 `v4` 记录在 `verify_trust_record_signature` 中的签名兼容性。
