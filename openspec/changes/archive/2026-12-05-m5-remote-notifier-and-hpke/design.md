# Design: M5-1 外部推送中继作用域隔离、级联撤销与定长 HPKE 加密摘要流

## Context

当前 `Auriga` 已在 `main` 完成 Milestone 4（M4-1/2/3）：`auriga-platform` 提供三平台 P-256 密钥保管；`auriga-control-plane` 已拥有 `TrustGate`、`ConnectionGrant::RemoteNotifier`（结构物理不含 `ClientReadToken`/`SessionWriteToken`/`LocalAdminToken`/`LocalOwnerToken`）以及 `AttentionDigestEnvelope` / `AttentionUrgency` 骨架；`auriga-host` 提供 `SqliteControlStore` v4 与 Direct TLS 1.3 `auriga-remote-gateway`。

然而，当前仍存在四处阻断外部推送中继对接的缺口：
1. `ControlPlaneApp::read_watch_snapshot` 对 `WatchTopic::AttentionDigest` 仍返回空 `Vec::new()`，且 `ingress::session::subscribe_watch` 未将其接入状态差分推送循环；
2. M4 阶段批准 `notifier` 时在 `app/mod.rs` 与 `device_cli.rs` 占位性使用 `SHA-256("push-target:" || device_id)` 派生 `paired_devices.push_target_id`，既与真实移动客户端（`RemoteClient`）解耦目标违背，也不满足随机不透明防关联要求；
3. 尚未建立移动客户端自助绑定独立 P-256 HPKE 通知公钥与所属 `notifier` 中继的持久化签名表（`push_targets`）、`control.db` v5 迁移以及撤销/重配对时的同事务级联擦除；
4. 尚未引入 RFC 9180 HPKE 加密、256B 定长填充及 `(nodeId, pushTargetId, revision, urgency)` AAD 绑定，亦未完成 `ADR-0007` 跨端升级策略复评。

动机与范围约束见 `proposal.md`；以下设计按工作包边界一次性冻结全部契约。

## Goals / Non-Goals

**Goals:**
- 交付生产级 `WatchTopic::AttentionDigest` 端到端加密流水线：状态差分聚合器 + `notifier_scope_id` 严格过滤 + 256B 定长填充 + RFC 9180 HPKE Base Mode + 长度定界 AAD；
- 落地 `push_target_register` / `push_target_unregister` 强类型指令、`AttentionDigestPlaintext` 与 `control.db` Schema v5 签名持久化及级联撤销；
- 保持 `auriga-remote-gateway` 仅依赖 `auriga-contract`、`auriga-control-plane` 内部四层单向依赖零违例、`auriga-contract` 零异步/密码学/系统调用，并通过 `cargo deny check --locked`。

**Non-Goals:**
- 不实现 `@auriga/desktop-workbench` 桌面 `notifier` 审批/管理 UI（留待 M5-2）；
- 不引入 `schemars` 与 JSON Schema 导出及协议探针宿主（留待 M5-2 待 `#269` Batch 2 与 `#273` 冻结契约后统一导出）；
- 不更改 `auriga-harness-driver` 与 `auriga-transcript`。

## Decisions

### 1. `ADR-0007` 跨端版本演进策略复评（顺延登记 `ADR-0024`）
- **决策**：维持 `PROTOCOL_VERSION == 1` 主版本严格相等校验 + `Hello.features` / `Welcome.acceptedFeatures` 显式能力协商 + 加法向后兼容演进 + 安全枚举失败关闭（`Unknown` 拒授权限）。暂不引入多主版本区间协商。
- **取舍依据**：外部移动端即使受应用商店审核滞后影响，同处于 `v1` 主协议期内均可通过 `features` 协商新能力（本切片新增常量 `FEATURE_ATTENTION_DIGEST_HPKE_V1 = "attention_digest_hpke_v1"` 与 `FEATURE_PUSH_TARGET_BINDING_V1 = "push_target_binding_v1"`，`ingress::session::negotiate_features` 对 `Hello.features` 与宿主支持能力求交集写入 `Welcome.acceptedFeatures`），新增响应/字段均带 `serde(default)` 或独立新指令，使旧端或新端互连在单主版本内平稳降级而不增加双主版本维护与版本降级攻击面。仅当未来确需破坏线上帧结构时才递增 `PROTOCOL_VERSION` 并以 `ProtocolIncompatible` 明确拒绝。

### 2. RFC 9180 HPKE 密码学套件、依赖选型与 256B 定长填充规范
- **依赖准入**：选用纯 Rust 已审计 RustCrypto / `hpke = "0.15.2"`（`default-features = false`，仅开启 `alloc`、`getrandom`、`nistp`、`chacha`）。仅由 `auriga-control-plane` 作为生产依赖直接引入（及 `auriga-host` 仅作为 `dev-dependencies` 用于接收端解密验真测试）。若在 `cargo tree --duplicates` 中发现 `hpke 0.15.2` 的 `nistp`/`hkdfsha2` 间接引入 `sha2@0.11`/`digest@0.11`/`block-buffer@0.12`/`cpufeatures@0.3`/`crypto-common@0.2` 等既有 `deny.toml` 已豁免代次，复用现有 `[bans.skip]`；若出现新的未登记良性构建/算法多版本，严格核实零 `aws-lc-rs`、零 OpenSSL、零 `MPL-2.0` 后按 `docs/dependencies.md` 规范审慎处理。
- **套件固定**：
  - KEM：`DHKEM(P-256, HKDF-SHA256)`（`hpke::kem::DhP256HkdfSha256`）
  - KDF：`HKDF-SHA256`（`hpke::kdf::HkdfSha256`）
  - AEAD：`ChaCha20Poly1305`（`hpke::aead::ChaCha20Poly1305`）
  - 模式：HPKE Base Mode（`OpModeS::Base`），`info = b"auriga-attention-digest-hpke-v1"`。
  - **为什么选 P-256 KEM**：与工作区既有三平台 P-256 设备密钥保管体系同源，未来移动端可直接将通知密钥保管于 iOS Secure Enclave / Android Keystore（或独立 P-256 键对），无需额外跨曲线密钥体系；公钥为标准 Base64 编码的 65 字节 SEC1 未压缩 P-256 点（`0x04 || X(32B) || Y(32B)`）。`decode_and_validate_p256_hpke_public_key_b64` 必须先硬校验 `bytes.len() == 65 && bytes[0] == 0x04`（防止 `p256` 接受 33 字节压缩点），再依次通过 `p256::PublicKey::from_sec1_bytes` 与 `DhP256HkdfSha256::PublicKey::from_bytes` 校验。
- **256B 定长填充与确定性超长裁剪（`ATTENTION_DIGEST_PADDED_BYTES = 256`）**：
  - 填充明文结构固定为 `[u16_be(json_len) | json_bytes[..json_len] | 0x00 * (254 - json_len)]`，总长度恒为 `256` 字节（`json_len` 范围 `1..=254`）。
  - 构造明文时若 `serde_json::to_vec(&plaintext)` 超过 `254` 字节，按确定性优先级循环缩减列表长度：依次弹出 `session_ids` 末尾元素，若仍超限再弹出 `pending_approval_ids` 末尾元素（核心字段 `schemaVersion`、`pendingApprovalCount`、`failedRunCount`、`generatedAtMs` 完整保留），直至 `<= 254` 字节；若单个结构极端异常仍超 `254` 字节则清空列表确保稳定封装。
  - 临时明文与 256B 填充缓冲使用 `zeroize::Zeroizing` 包装，作用域结束即自动擦除内存。
- **长度定界 AAD 与固定输出密文尺寸**：
  - AAD 格式：`"auriga-attention-digest-aad-v1\0" || len32_be(node_id) || len32_be(push_target_id) || revision.to_be_bytes() || len32_be(urgency_wire)`，其中 `urgency_wire` 为 `"alert"` 或 `"silent"`（`AttentionUrgency::Unknown` 拒绝加密并返回 `InvalidRequest`）。
  - 经 HPKE Base 加密后输出 `enc (65B) || ciphertext (256B + 16B Poly1305 tag = 272B)` = 恒定 **`337` 字节**，以 `URL_SAFE_NO_PAD` Base64 编码为恒定 **`450` 字符**写入 `AttentionDigestEnvelope.ciphertext`。

### 3. 冻结公开协议 DTO（`crates/contract/src/lib.rs`）

1. **特性协商常量**：
   - `pub const FEATURE_ATTENTION_DIGEST_HPKE_V1: &str = "attention_digest_hpke_v1";`
   - `pub const FEATURE_PUSH_TARGET_BINDING_V1: &str = "push_target_binding_v1";`
2. **扩展 `AttentionDigestEnvelope`**：
   - 增加 `#[serde(default)] pub revision: u64`（缺省为 `0`，保证既有 `v1` 样本与客户端解析完全向后兼容）。
3. **新增 `AttentionDigestPlaintext`**：
   ```rust
   #[serde(rename_all = "camelCase")]
   pub struct AttentionDigestPlaintext {
       pub schema_version: u8, // 固定为 1
       pub pending_approval_count: u32,
       pub failed_run_count: u32,
       #[serde(default, skip_serializing_if = "Vec::is_empty")]
       pub pending_approval_ids: Vec<String>,
       #[serde(default, skip_serializing_if = "Vec::is_empty")]
       pub session_ids: Vec<String>,
       pub generated_at_ms: i64,
   }
   ```
   字段严格限定为计数、不透明短标识与毫秒时间戳，物理排除任何提示词、工具名、参数、路径或 Diff。
4. **新增 `CommandPayload` / `CommandResponse` 变体与持久级别**：
   - `PushTargetRegister(PushTargetRegisterParams)` → `PushTargetRegister(PushTargetRegisteredResult)`
     - `PushTargetRegisterParams { pub notifier_device_id: String, pub hpke_public_key_b64: String }`：自定义 `impl fmt::Debug` 将 `hpke_public_key_b64` 打印为 `"[REDACTED]"`；不含 `client_device_id` 字段，杜绝伪造他人设备绑定。
     - `PushTargetRegisteredResult { pub push_target_id: String, pub notifier_device_id: String, pub updated_at_ms: i64 }`
   - `PushTargetUnregister(EmptyCommandParams)` → `PushTargetUnregister(PushTargetUnregisteredResult)`
     - `PushTargetUnregisteredResult { pub removed: bool, pub push_target_id: Option<String> }`
   - 在 `domain::ops::command_durability` 中，两者均归属 **`CommandDurability::Persistent`**，确保同 `(clientId, requestId)` 网络重传时幂等重放先前返回的 `pushTargetId` 而不重新签发。
5. **扩展 `PairedDeviceSummary`（全可选、`skip_serializing_if = "Option::is_none"`）**：
   - `pub push_target_configured: Option<bool>`（对 `client` 设备标识是否已绑定推送目标）
   - `pub push_binding_notifier_id: Option<String>`（对 `client` 设备标识当前委托的中继 `deviceId`）
   - `pub bound_push_target_count: Option<u32>`（对 `notifier` 设备统计当前绑定到此中继的客户端数量）
   - **隐私底线**：`PairedDeviceSummary` 绝不携带 `hpke_public_key_b64` 与具体 `push_target_id`。

### 4. `control.db` Schema v5、签名 `push_targets` 表与同事务级联清理

1. **Schema 迁移（`crates/host/src/control_store.rs` & `InMemoryControlStore`）**：
   - `CURRENT_CONTROL_SCHEMA_VERSION` 由 `4` 升至 `5`；`InMemoryControlStore::new()` 默认版本号同步升级至 `5`；`init_v5_schema` 与 `cstr_007_rollback_and_newer_version` 等新建库及失败迁移测试用例同步对齐为 `v5`。
   - `MIGRATION_V4_TO_V5_SQL`：
     ```sql
     CREATE TABLE IF NOT EXISTS push_targets (
       client_device_id    TEXT PRIMARY KEY,
       notifier_device_id  TEXT NOT NULL,
       push_target_id      TEXT NOT NULL UNIQUE,
       hpke_public_key_b64 TEXT NOT NULL,
       auth_generation     INTEGER NOT NULL,
       record_signature    TEXT NOT NULL,
       updated_at_ms       INTEGER NOT NULL
     );
     CREATE INDEX IF NOT EXISTS idx_push_targets_notifier
       ON push_targets (notifier_device_id);
     ```
   - 新建库初始化 SQL 同步创建 `push_targets` 并设置 `PRAGMA user_version = 5`。
2. **节点签名与防篡改加载（`domain/trust.rs`）**：
   - 签名域分离载荷：`b"auriga-push-target-record-v1\0" || len32(node_id) || len32(client_device_id) || len32(notifier_device_id) || len32(push_target_id) || len32(hpke_public_key_b64) || auth_generation.to_be_bytes()`，由 `NodeKeySigner::sign_es256` 签署；启动及离线列表加载时以当前节点公钥逐条验签。
   - **严格统一异常与孤儿判定口径**：由于正常撤销、重配对与身份轮转均在单事务内级联删除 `push_targets`，库中合法状态绝不应存在孤儿或不匹配记录。凡 `push_targets` 存在以下任一情况——签名缺失/非法/验签失败、字段或 HPKE 公钥非法、`auth_generation` 与对应 `paired_devices` 不一致、或所属 `client` / `notifier` 设备不存在、角色不符或已标 `revoked`——启动加载与 `device_cli` 离线巡检一律拒绝加载入有效内存表，原样保留数据库行供审计取证，并**统一计入 `tampered_record_count`**。
3. **随机不透明 `pushTargetId` 与取消占位派生**：
   - `generate_random_push_target_id()`：使用 `getrandom::fill(&mut buf)` 读取 16 字节 OS CSPRNG 随机数并编码为 `pt_<32 位小写十六进制>`；重复注册同 `client_device_id` 时重新生成全新随机 `pushTargetId`（避免路由标识长期固化）。
   - `app/mod.rs` 与 `device_cli.rs` 批准 `notifier` 时 `paired_devices.push_target_id` 改为 `None`，移除 `derive_notifier_push_target_id`；保留 `verify_trust_record_signature` 对旧有 `v4` 记录非空 `push_target_id` 的向后兼容验证。
4. **并发写锁串联、事务内校验与同事务级联清理**：
   - **并发防复活锁（`ControlPlaneApp`）**：`ControlPlaneApp::push_target_register` 与 `ControlPlaneApp::push_target_unregister` 必须获取 **`self.trust_write_lock.lock().await`** 串行执行；持锁后、提交写库前必须复核 `self.trust.is_grant_current(grant)` 并检查目标 `notifier` 有效；
   - **存储事务内双重守卫（`ControlStore::upsert_push_target_record`）**：在 `SqliteControlStore` 与 `InMemoryControlStore` 同一独占写入事务内校验：① `client_device_id` 在 `paired_devices` 中存在、角色为 `"client"`、`revoked == 0` 且 `auth_generation == write.auth_generation`；② `notifier_device_id` 在 `paired_devices` 中存在、角色为 `"notifier"` 且 `revoked == 0`；否则立即回滚/返回错误，彻底杜绝并发撤销与绑定交错导致已撤销设备绑定复活；
   - **同事务级联擦除**：
     - `exec_approve_or_repair_device_record`：若重配对后 `write.role == "notifier"`，仅保留指向该中继的绑定（`notifier_device_id = ?1`），但同事务仍执行 `DELETE FROM push_targets WHERE client_device_id = ?1`（确保该设备若曾作为 `client` 绑定过推送目标则立即擦除，防止产生孤儿记录与误报篡改）；若 `write.role != "notifier"`（如 `client` 重配对推进 `auth_generation`，或原 `notifier` 跨角色重配对转为 `client`），同事务执行 `DELETE FROM push_targets WHERE client_device_id = ?1 OR notifier_device_id = ?1`；
     - `exec_revoke_paired_device_record` → 同事务执行 `DELETE FROM push_targets WHERE client_device_id = ?1 OR notifier_device_id = ?1`；
     - `exec_rotate_node_identity_and_clear_paired_devices` → 同事务执行 `DELETE FROM push_targets`；
     - `TrustGate` 在内存操作（`revoke_device`、`apply_persisted_device_record`）及 `InMemoryControlStore` 保持 100% 同步清理。
5. **编译期作用域隔离（`domain/trust.rs`）**：
   - 仅保留 `TrustGate::list_push_targets_for_notifier(&self, token: &NotifierWatchToken) -> Vec<VerifiedPushTarget>`（以及单目标定位辅助 `find_push_target_for_notifier(&self, token: &NotifierWatchToken, push_target_id: &str)`）访问指定 `notifier_scope_id` 的目标列表；`NotifierWatchToken` 继续仅在 `domain::trust` 内签发且不可复制。

### 5. 待关注差分聚合与专属订阅投递循环（`domain/attention.rs` + `ingress/session.rs`）

1. **状态聚合器（`AttentionTracker`）**：
   - 在内部短临界区 `Mutex` 内维护：
     - `pending_approvals: BTreeMap<(String, String), ()>`（按 `(session_id, approval_id)` 去重）
     - `failed_sessions: BTreeSet<String>`（触发异常中断或启动/执行 `Failed` 的 `session_id`）
   - 状态变更方法均在单一短临界区 `Mutex` 内完成状态更新、构造不可变 `AttentionTransition { kind, urgency, plaintext, target_filter }` 并同步非阻塞调用 `let _ = broadcast_tx.send(...)`（`tokio::sync::broadcast::Sender::send` 仅内存环形写而不 `.await`，可确保并发线程间广播与 `subscribe_with_snapshot()` 严格全序且首帧零重复）：
     - `record_pending_approval(session_id, approval_id)` → 新增项时发布 `AttentionUrgency::Alert`；
     - `resolve_pending_approval(session_id, approval_id)` → 移除既有项时发布 `AttentionUrgency::Silent`；
     - `transition_session_failed(session_id)` → **单一原子锁操作**：在同一临界区内清除该 `session_id` 全部待决审批并将 `session_id` 加入 `failed_sessions`，仅发布**唯一一次 `AttentionUrgency::Alert`**（彻底避免先撤批发 `Silent` 再标失败发 `Alert` 的虚假消角标闪烁）；
     - `clear_session_attention(session_id)` → 单一原子锁操作清除该 `session_id` 全部待决审批及 `failed_sessions` 标记（若至少移除一项则发布一次 `AttentionUrgency::Silent`），供 `handle_delete_shutdown`、`session_delete_hard`（含冷会话直接删库路径）与 `session_archive(true)` 使用；
     - `clear_session_failed(session_id)` → 会话再次发提示或恢复运行时移除失败标记，若实际移除则发布 `AttentionUrgency::Silent`；
     - `notify_target_registered(notifier_device_id, push_target_id)` → 若当前活跃待关注总数 `> 0`，发布带 `target_filter: Some((notifier_device_id, push_target_id))` 的定向 `Alert` 事件（仅匹配对应中继及其新注册 `pushTargetId`，绝不触发其他中继或同中继已存在的旧目标重复发帧）。
   - 为每个 `push_target_id` 维护单调递增 `revision: u64`（从 `1` 起算），即使目标解绑重绑产生新 `push_target_id`，新 `push_target_id` 的 `(nodeId, pushTargetId, revision, urgency)` 也保证唯一。
2. **与 `SessionHub` / `ControlPlaneApp` 联动边界**：
   - `SessionHub` 持有 `Arc<AttentionTracker>`：
     - `SessionActor` 创建待决审批时调 `record_pending_approval`；
     - 审批裁决/取消/单个 `PermissionCancelled` 时调 `resolve_pending_approval`；
     - `HarnessStreamEvent::Failed` 及管道异常断开兜底分支统一调 `transition_session_failed`（替代先调 `fail_close_pending_approvals` 再单独置失败的旧两步）；
     - 正常结束或会话取消仅调 `fail_close_pending_approvals` 清除审批；
     - `handle_delete_shutdown`、冷会话 `ControlPlaneApp::session_delete_hard` 与 `session_archive(true)` 调 `clear_session_attention`；
     - 提交新提示词或外部恢复时调 `clear_session_failed`。
   - `SessionHub::notify_watch_updated()`（服务 `SessionsSummary`/`HostStatus`/`PairedDevices`）与普通文本增量 **绝不** 触发 `AttentionTracker` 广播。
3. **`ingress/session.rs` 专属 `AttentionDigest` 订阅任务与统一入口**：
   - **原子首帧与订阅防竞态**：`AttentionTracker::subscribe_with_snapshot()` 在内部同一短锁内依次调用 `broadcast_tx.subscribe()` 并读取当前不可变快照 `(total_count, plaintext)`，返回 `(AttentionSnapshot, broadcast::Receiver<AttentionTransition>)`。`ControlPlaneApp` 对 `WatchTopic::AttentionDigest` 统一委托该逻辑（`read_watch_snapshot` 若被直接调用亦从同一快照计算，不保留假空快照分支）。
   - **首帧发送**：若快照 `total_count > 0` 且 `TrustGate::list_push_targets_for_notifier(notifier_token)` 非空，首帧 `WatchUpdate` 下发用 `Alert` 加密的信封列表并置 `has_active_badge = true`；否则首帧下发 `Vec::new()` 并置 `has_active_badge = false`。
   - **后续事件循环（仅监听专属广播，不订阅 `subscribe_watch_revisions()`）**：
     - 收到 `AttentionTransition` 后：
       - 若含 `target_filter: Some((target_notifier_id, target_push_id))`：若当前连接 `notifier_scope_id() != target_notifier_id` 则**直接跳过**；否则仅对匹配的 `target_push_id` 加密下发一条信封并置 `has_active_badge = true`；
       - 若为常规全量跃迁（`target_filter == None`）：遍历本 `notifier_token` 绑定目标；若为空则**直接跳过（零帧）**；否则加密下发并按结果更新状态——**仅当发送的是 `total == 0` 的归零 `Silent` 时才将 `has_active_badge` 置为 `false`；任何 `Alert` 或非零计数刷新（`total > 0`）均维持 `has_active_badge = true`**；
     - 若发生 `broadcast::RecvError::Lagged(_)`，从 `AttentionTracker::current_snapshot()` 重新评估：
       - 若 `total > 0` 且本中继有绑定目标：补发一次 `Alert` 并置 `has_active_badge = true`；
       - 若 `total == 0` 且 `has_active_badge == true` 且本中继有绑定目标：补发一次归零 `Silent` 并置 `has_active_badge = false`；
       - 其余情形零帧跳过。

## Risks / Trade-offs

- **`hpke 0.15.2` 间接多版本触发 `cargo deny`**：`nistp`/`hkdfsha2` 可能激活与工作区既有 `sha2@0.10.9`、`digest@0.10.7`、`block-buffer@0.10.4`、`cpufeatures@0.2.17`、`crypto-common@0.1.7` 等并行的 `0.11`/`0.12`/`0.3`/`0.2` 代次（均已在 `deny.toml` `[bans.skip]` 登记），另需在 WP1 实跑 `cargo tree --workspace --duplicates --locked` 与 `cargo deny check --locked` 核验新增 `chacha20poly1305` / `aead` / `hkdf` 是否引入未豁免代次。
- **`control.db` 升 v5 与移除占位 `push_target_id` 对存量测试的影响**：`control_store.rs`、`m2_tests.rs`、`m4_trust_tests.rs`、`m2_lifecycle_external_backup.rs`、`m4_keyvault_trust_and_pairing.rs` 及 `device_cli.rs` 已全部纳入对应工作包写范围同步适配。
- **并发 `SessionActor` 状态变更与订阅者滞后顺序**：`AttentionTracker` 在短临界区互斥锁内原子更新状态、递增修订号、构造不可变快照并同步非阻塞发送广播；`subscribe_with_snapshot()` 在同一短锁内原子采样与订阅，杜绝漏跃迁、首帧重复或乱序。

## Migration Plan

1. **数据库在线备份与只前进迁移**：已存在 `control.db`（`v1`~`v4`）在首次以新版本启动时自动触发 `rusqlite::backup::Backup` 生成备份副本至 `backups/`，随后在单事务内执行至 `v5` 的全部迁移步骤并推进 `PRAGMA user_version = 5`；旧版程序尝试打开 `v5` 数据库时因高版本保护零字节拒启。
2. **协议线上兼容**：旧版仅支持 `v1` 基础能力的 `RemoteClient` 不声明 `push_target_binding_v1` 不影响常规会话操作；旧版已配对 `v4` 设备记录保持 `verify_trust_record_signature` 原样兼容，仅需移动客户端发起一次 `push_target_register` 即可启用随机路由与 HPKE 推送。
