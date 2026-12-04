# Design

## Context

当前工作区已完成 M1～M3 的本机控制面、展示快照与 Tauri v2 桌面工作台闭环（动机与成功判据见 `proposal.md`）。围绕身份与信任的既有工程现状如下：

1. `control.db` 结构版本 `v4` 已建有 `node_identity` 与 `paired_devices`（含 `public_key_b64`、`auth_generation`、`revoked`、`push_target_id`、`record_signature`），但目前由 `crates/host/src/backup.rs` 的 `node_key.anchor` 占位文件承接指纹，且 `paired_devices` 尚未接入 `TrustGate`；
2. `crates/control-plane/src/domain/trust.rs` 已建立 `TrustGate`、`ConnectionGrant`（`pub(in crate::domain::trust)` 不可伪造边界）、`DeviceSignatureVerifier` 端口与 `AuthInvalidationEvent` 撤销广播，但运行期仍注入失败关闭的 `RejectAllDeviceSignatures` 且账本仅驻留内存；
3. `crates/platform` 严格保持零工作区依赖与零 `tokio`/`rusqlite`/`tracing` 传递依赖（由 `workspace_dependency_rules.rs` 强制门禁），目前尚未包含密码学密钥保管原语；
4. `crates/contract` 已定义 `DeviceAssertion`、`PairedDeviceSummary`、`WatchTopic::PairedDevices`、`HostStatusSnapshot` 与 `HostDoctorSummary`，但缺少 `device_list` / `device_approve` / `device_revoke` 指令、密钥保护级别枚举以及 `DeviceAssertion` 调试脱敏；同时 `crates/control-plane/src/ingress/session.rs` 当前仅对 `HostStatus` 与 `SessionsSummary` 启动了 `Watch` 推送任务；
5. `crates/host/src/bin/auri.rs` 对 `device` / `remote` 仅保留 `UnimplementedSubcommand` 占位。

## Goals / Non-Goals

**Goals:**
- 在 `auriga-platform` 落地跨 Windows / macOS / Linux 三平台的节点身份与桌面设备 P-256 密钥保管、SPKI 公钥指纹、`nodeId` 确定性派生与 `zeroize` 内存清零，同时严守零异步运行时与零数据库传递依赖；
- 将 `TrustGate` 接入 `ControlStore` 持久化信任账本（`paired_devices`），落地带域分离前缀与长度定界的节点签名及启动验签/篡改告警，并消除并发落库与内存状态撕裂；
- 落地符合已确认 `1A` 方案的 `P256DeviceSignatureVerifier`（ES256 紧凑型 JWS + `nodeId`/SPKI 绑定 + ±60s 时间窗 + 有界 `(deviceId, jti)` 滑窗防重放）；
- 补齐 `auriga-contract` 与 `@auriga/contract-client` 的设备管理指令（请求/响应同判别名）、`WatchTopic::PairedDevices`、状态/诊断扩展与脱敏包装；
- 交付 `auri device`（`list` / `approve` / `revoke`，含真实交互式终端回显指纹输入 `"APPROVE"` 确认与离线/在线双路径）、接入真实密钥保管的 `HeadlessHost` / `auri doctor` / `auri backup restore` 与显式 Linux 降级授权契约；
- 维持 `auriga-remote-gateway` 处于 `LocalOnlyDisabled` 状态，且供应链 `cargo-deny` 零新增多版本冲突、零传染性许可。

**Non-Goals:**
- 不绑定任何外部 TCP/WSS 监听端口、不实现 `auriga-remote-gateway` TLS 监听器或 `/api/access/v1/blobs` HTTP 端点（留待 M4-2）；
- 不实现基于 `pairingToken` 的未认证在线配对提交端点（留待 M4-2，本变更仅实现 `2A` 方案中的本机指纹审批与离线/IPC 批准入口）；
- 不修改桌面壳 `desktop-shell` 多节点远程连接池、纯远程启动模式与 `@auriga/desktop-workbench` 多节点/设备管理界面（留待 M4-3）；
- 不修改 `auriga-transcript`、ACP Harness 驱动与 M4-3 尚未定案的桌面首次启动默认模式。

## Decisions

### 1. 三平台密钥保管架构与 `auriga-platform` 隔离契约（`WP1`）

在 `crates/platform/src/keyvault.rs` 新增同步阻塞密钥保管子模块（向 `lib.rs` 导出 `pub mod keyvault`），保持零 `tokio` / `rusqlite` / `tracing` 依赖：

- **核心类型与用途隔离**：
  - `KeyPurpose`：`NodeIdentity`（宿主节点身份密钥）、`DesktopDevice`（M4-3 桌面设备密钥共用同一保管原语）。
  - `KeyProtectionLevel`：`HardwareNonExportable`（TPM / Secure Enclave）、`OsProtectedUserStore`（DPAPI / 系统钥匙串 / Secret Service）、`DegradedKeyFile`（Linux 显式降级 `0600` 文件与独立隔离测试文件保护级别统一命名）。
  - `KeyVaultPolicy`：含 `data_dir: PathBuf`、`allow_linux_keyfile_fallback: bool`（默认 `false`）、`prefer_hardware: bool`（默认 `true`，测试可显式禁用硬件探针以固定走隔离软件保护路径避免污染本机 TPM/钥匙串）、`isolated_namespace: Option<String>`、`secret_tool_override: Option<PathBuf>`（测试/受控路径可注入无 Shell `secret-tool` 模拟桩，生产默认 `None` 仅走标准绝对路径白名单）。
  - `StoredKeyMetadata`：`purpose`、`spki_der: Vec<u8>`、`spki_b64: String`、`fingerprint_sha256: String`（64 位小写 hex）、`derived_node_id: String`、`protection_level: KeyProtectionLevel`。
  - `PlatformSigningKey`：仅暴露 `metadata()`、`sign_es256(&[u8]) -> Result<[u8; 64], PlatformError>`、`sign_jws_es256(...)` 与脱敏 `Debug`（严禁导出原始私钥字节到日志或错误）；内部软件私钥缓冲一律包裹 `zeroize::Zeroizing<Vec<u8>>`。
- **Linux 显式降级授权权威接口（无 Secret Service 环境与 CI 统一契约）**：
  - 未配置桌面 Secret Service 时，系统默认拒绝启动或加载密钥；仅当满足以下任一**显式授权**时允许开启 `allow_linux_keyfile_fallback = true`（严格要求目标文件非符号链接、属主匹配且权限位 `0600`）：
    1. 数据目录配置文件 `<data_dir>/auriga.toml`（带 `schema_version = 1`，遵循 ADR-0014；采用零新增第三方依赖的轻量严格键值读取，不引入额外 `toml` 依赖）显式设置 `[security]\nallow_linux_keyfile_fallback = true`；
    2. 显式命令行开关 `--allow-linux-keyfile-fallback`（用于 `auri daemon start`、`auri device`、`auri doctor`、`auri backup restore` 与 `auri-desktop`）；
    3. 显式环境变量 `AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK=1`（仅精确识别 `"1"` 或 `"true"`，其余或未设置一律等同 `false`）。
  - 优先顺序：CLI 显式参数 > 环境变量 > `<data_dir>/auriga.toml` > 默认 `false`。无活跃 Secret Service 的 Linux CI（`.github/workflows/ci.yml` 中的 `ubuntu-latest` 桌面冒烟与既有集成测试夹具）须显式设置 `AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK=1` 或传参以维持可测性，同时保留独立负向用例在未授权时验证默认拒启。
- **各平台实现与安全防线**：
  - **Windows**（`windows-sys` 新增 `Win32_Security_Cryptography`）：
    1. 当 `prefer_hardware = true` 且 `isolated_namespace` 为 `None` 时，优先通过 CNG `NCryptOpenStorageProvider(MS_PLATFORM_CRYPTO_PROVIDER)` + `NCryptCreatePersistedKey(BCRYPT_ECDSA_P256_ALGORITHM)`（键名 `auriga-<purpose>-<sha256(canon_data_dir)[0..16]>`，不设导出策略）创建/打开硬件不可导出密钥并支持 `NCryptSignHash` 签名与显式销毁；若平台无 TPM 或 `prefer_hardware = false`，则进入 DPAPI 隔离路径。
    2. DPAPI 路径将 PKCS#8 P-256 私钥经 `CryptProtectData`（强制传入 `CRYPTPROTECT_UI_FORBIDDEN`，**严禁** `CRYPTPROTECT_LOCAL_MACHINE`，附带绑定 `data_dir` 与 `purpose` 的熵标识 `auriga-v1:<purpose>:<dir_hash>`）加密后以原子写落盘至 `<data_dir>/keys/<purpose>.dpapi`；加载时使用 `CryptUnprotectData` 解密并拷贝至 `Zeroizing<Vec<u8>>`，**随后必须先对系统分配的 `DATA_BLOB.pbData` 切片执行 `zeroize` 内存清零，再调用 `LocalFree`**（`Win32_Foundation` 已启用），保护级别上报 `OsProtectedUserStore`。
  - **macOS**：
    1. 生产路径（`prefer_hardware = true` 且 `isolated_namespace` 为 `None`）：经 `Security.framework` / `CoreFoundation` 原生 FFI（按 `unsafe_op_in_unsafe_fn = "deny"` 封装 RAII `CFTypeRef` 守卫）操作 Keychain：优先尝试 Secure Enclave（`kSecAttrTokenIDSecureEnclave`，`kSecAttrAccessControl` + 不可导出，上报 `HardwareNonExportable`）；当无商业签名或无物理 Secure Enclave 硬件时回退至标准用户登录钥匙串（`OsProtectedUserStore`）。
    2. 测试与隔离路径（`prefer_hardware = false` 或 `isolated_namespace = Some(...)`）：为确保无头 CI（无交互解锁的默认登录钥匙串）与本地并行测试绝不读写用户真实 Keychain，固定将 PKCS#8 私钥存储于 `<data_dir>/keys/<purpose>.pkcs8.key`（创建时严格以 `OpenOptionsExt::mode(0o600)` + `O_NOFOLLOW` 原子创建并校验非符号链接、属主匹配与 `mode & 0o077 == 0`），并按 `DegradedKeyFile` 精确上报保护级别（物理 Secure Enclave / Keychain 原生路径作为受环境条件约束的硬件/真机探针）。
  - **Linux**：
    1. 默认路径：不引入 `tokio` / `dbus` 异步运行时，当 `secret_tool_override` 存在或标准目录白名单探测到 `secret-tool` 可执行绝对路径且 `DBUS_SESSION_BUS_ADDRESS`（或显式测试桩策略）有效时，经 `process::ManagedProcessRegistry` 无 Shell 直接拉起 `secret-tool`，**向 `stdin` 写入密钥后立即 `drop(stdin)` 关闭写端投递 `EOF` 防止死锁挂起**，读回 `stdout` 时直接写入 `Zeroizing` 缓冲，设 3 秒有界超时并在超时时按受管进程组回收，保护级别上报 `OsProtectedUserStore`；
    2. 无可用桌面 Secret Service 且未通过上述三种显式授权开启降级时，**必须立即拒绝启动并返回明确 `PlatformError`**；
    3. 显式授权降级（`allow_linux_keyfile_fallback == true`）时，操作 `<data_dir>/keys/<purpose>.pkcs8.key`：创建新文件时使用 `OpenOptionsExt::mode(0o600)` + `O_NOFOLLOW` 原子创建写入；打开已有文件时先以 `O_NOFOLLOW`（拒绝符号链接）打开文件描述符再执行 `fstat` 核验 `!file_type.is_symlink()`、`st_uid == geteuid()` 且 `st_mode & 0o077 == 0`（宽松权限如 `0644` 或非当前属主一律立即拒绝）；成功后持续上报 `DegradedKeyFile`。
- **公用接口与轮转/重置**：
  - 提供 `load_or_init_node_key(policy)`、`load_node_key_if_exists(policy)` 与 `rotate_node_key(policy)`（先生成并验证新密钥写盘/入库再原子替换旧槽位，失败不破坏原密钥），直接服务宿主冷启动与 `auri backup restore`。

### 2. 权威 `nodeId` 派生与 SPKI 编码规范（`WP1` / `WP4`）

- **曲线与编码**：统一选用 NIST P-256（`secp256r1`）；公钥对外传输、数据库落库及 CLI 展示统一使用标准 ASN.1 SubjectPublicKeyInfo（SPKI）DER 字节流，文本编码采用标准 Base64（无填充换行，`base64::engine::general_purpose::STANDARD`）。
- **指纹与权威 `nodeId`**：
  - `identity_fingerprint`：`SHA-256(spki_der)` 的 64 位小写十六进制字符串；CLI 展示指纹摘要时格式化为易核对的分组摘要（同时支持完整校验）。
  - 权威 `nodeId`：`format!("node_{}", &identity_fingerprint[..32])`（确定性、与主机名或 IP 解耦，供多地址去重与 JWS `aud` 绑定）。
  - `HeadlessHostConfig` 新增 `keyvault_prefer_hardware: bool`（生产默认 `true`，测试隔离设为 `false`）、`allow_linux_keyfile_fallback: bool`（按优先级解析配置/环境变量/CLI 参数，默认 `false`）及 `keyvault_isolated_namespace: Option<String>`；未显式覆写测试 `node_id` 时使用密钥派生权威 `nodeId`。

### 3. 持久化信任账本签名格式、跨层签名端口与并发定序（`WP3` / `WP4`）

- **控制面节点身份与签名窄端口（严守零依赖 `auriga-platform` 边界）**：
  - 在 `crates/control-plane/src/app/mod.rs`（或 `ports/trust_signer.rs`）定义纯同步签名与状态窄端口：
    ```rust
    pub trait NodeKeySigner: Send + Sync {
        fn node_id(&self) -> &str;
        fn identity_fingerprint(&self) -> &str;
        fn spki_der(&self) -> &[u8];
        fn protection_level(&self) -> KeyProtectionLevel;
        fn sign_es256(&self, payload: &[u8]) -> Result<[u8; 64], ContractErrorCategory>;
    }
    ```
  - 宿主通过 `AppConfig::node_key_signer: Arc<dyn NodeKeySigner>` 注入基于 `PlatformSigningKey` 的适配器（控制面单元测试使用纯内存 P-256 签名桩）；`HostStatusSnapshot` 与 `HostDoctorSummary` 从该端口直接读取 `identity_fingerprint`、`key_protection` 与 `TrustGate::tampered_record_count()`。
- **定界规范化签名输入（杜绝拼接歧义）**：
  每次配对、重配对与撤销生成 `record_signature`（Base64 标准编码 64 字节 ES256 `r || s` 签名）时，统一由 `auriga_control_plane::domain::trust::encode_trust_record_sign_payload` 构造带域分离前缀与 `u32` 大端长度前缀的二进制载荷后交由 `NodeKeySigner::sign_es256` 签署：
  ```
  payload = b"auriga-trust-record-v1\0"
         || len32be(node_id)          || node_id.as_bytes()
         || len32be(device_id)        || device_id.as_bytes()
         || len32be(role)             || role.as_bytes()            // "client" | "notifier"
         || len32be(public_key_b64)   || public_key_b64.as_bytes()
         || auth_generation.to_be_bytes()                           // u64 (8 bytes)
         || [u8::from(revoked)]                                     // 1 byte
         || opt_len32be(push_target_id)                             // 0xffffffff if None, else len32be + bytes
  ```
- **启动逐条验签与防静默吞错**：
  - `TrustGate` 启动加载 `ControlStore::list_paired_device_records()` 时，使用当前节点 SPKI DER 公钥逐条校验 `record_signature`、合法 `role` 与非空合法 P-256 SPKI `public_key_b64`；
  - 验签失败、`record_signature` 为 `None` 或关键字段损坏的记录：**绝不载入运行期 `devices` 内存映射表**，写入一条 `WARN` 脱敏审计日志（仅含记录索引/状态分类与非敏感哈希，绝不含公钥或签名原文），并递增 `tampered_record_count`；
  - 账本在库中保持原样（不自动删除或覆盖被篡改行以便取证），且 `tampered_record_count` 持续反映在 `HostStatusSnapshot::trust_tampered_count`、`HostDoctorSummary::trust_tampered_count` 与 `DeviceListResult::tampered_record_count` 中；仅当管理员在本机重新签署批准后才可重新建立合法记录（被重批的合法设备替换掉同 `device_id` 原篡改计数，重新加载后计数更新）。
- **并发防撕裂与写入顺序**：
  - `ControlPlaneApp` 内增设专用异步互斥锁 `trust_write_lock: tokio::sync::Mutex<()>`，对所有 `device_approve` 与 `device_revoke` 执行严格串行化的“持久化提交（写线程内同步生成匹配 `next_auth_generation` 的签名）→ 更新 `TrustGate` 内存映射 → 广播 `AuthInvalidationEvent` → 递增 `WatchTopic::PairedDevices` 修订”；
  - 纵深兜底：`TrustGate` 新增 `apply_persisted_device_record(&self, record: &PairedDeviceRecord)` 方法并在 `RwLock` 写锁内强制核验 `record.auth_generation > existing.auth_generation`（对已知条目单调高水位守卫），绝不允许较旧代际覆盖新代际或已撤销态。

### 4. 远程设备 ES256 JWS 断言与防重放规范（`WP3` — 1A 定案）

- **紧凑型 JWS 线格式**：`DeviceAssertion.compact_jws` 为三段 Base64URL 无填充（`URL_SAFE_NO_PAD`）串 `<header>.<payload>.<signature>`，前置硬长度截断（`<= 8 KiB`，防止恶意超长解码缓冲）：
  - `Header`（JSON）：`{ "alg": "ES256", "typ": "auriga-device+jwt" }`（严格要求 `alg == "ES256"` 且仅接受指定 `typ` 或缺省，严禁 `"none"`、`HS256`、`RS256` 等）；
  - `Payload`（JSON）：
    - `iss`: string — 设备标识（必须精确等于 `DeviceAssertion.device_id`）；
    - `aud`: string — 目标节点权威 `nodeId`（必须精确等于本宿主 `expected_node_id`）；
    - `spki`: string — **唯一锁定为 64 位小写十六进制 SHA-256 指纹**（与 `identity_fingerprint` 同一规范；由 `P256DeviceSignatureVerifier` 持有期望指纹，接入上下文绑定远端 TLS 证书或默认宿主身份指纹）；
    - `iat`: i64（Unix 秒）与 `exp`: i64（Unix 秒）— 强制使用 `checked_sub` / `checked_add`（拒绝 `i64::MIN`/`i64::MAX` 溢出输入并返回 `Unauthorized`）校验：`exp > iat`、`exp.checked_sub(iat).is_some_and(|d| d <= 120)`，且当前系统时间 `now` 落在 `[iat.saturating_sub(60), exp.saturating_add(60)]` 内（先判定 `checked_sub` 合法区间边界再比对，杜绝溢出）；
    - `jti`: string — 唯一防重放标识（长度 `16..=64`，仅限 ASCII 可见非空白安全字符）；
    - `scope`: `"ws" | "blob"`。
  - `Signature`：64 字节固定长 ECDSA P-256 原始 `r || s` 签名字节（Base64URL 无填充），验签针对 `<header_b64>.<payload_b64>` ASCII 字节流。
- **有界 `(deviceId, jti)` 滑窗防重放缓存**：
  - `P256DeviceSignatureVerifier` 内部维护受 `Mutex` 短临界区保护的有界防重放缓存（硬容量上限 `16384` 条；插入前优先淘汰已过期项，仍满时按最旧过期/FIFO 驱逐）；
  - **严格后置写入**：仅在 `Header`、`iss`、`aud`、`spki`、时间窗、以及 `p256::ecdsa::VerifyingKey` ES256 验签**全部通过之后**，才检查并写入 `(device_id, jti)` 防重放表，防止未认证垃圾请求污染或挤爆合法设备滑窗。

### 5. `auriga-contract` 契约增量与 `@auriga/contract-client` 同步（`WP2`）

在 `crates/contract/src/lib.rs` 执行纯加法扩展（全部新字段带 `#[serde(default)]` 以保持 `v1` 既有样本 100% 兼容）：

- **脱敏 `DeviceAssertion`**：手动实现 `fmt::Debug`（输出 `device_id` 与 `compact_jws: "[REDACTED]"`），并确保错误文本与日志脱敏器同样不暴露 `compact_jws` 与私钥串。
- **新增契约枚举 `KeyProtectionLevel`**（在 `auriga-host` 中将 `auriga_platform::keyvault::KeyProtectionLevel` 的三项一一映射至本枚举，保留 `Unknown` 仅用于线上反序列化前向兜底）：
  ```rust
  #[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
  #[cfg_attr(test, derive(ts_rs::TS))]
  #[serde(rename_all = "snake_case")]
  pub enum KeyProtectionLevel {
      HardwareNonExportable,
      OsProtectedUserStore,
      DegradedKeyFile,
      #[default]
      #[serde(other)]
      Unknown,
  }
  ```
- **新增 3 个强类型指令与响应（请求与响应严格同名以对齐 `CommandResponseByAction` 与 `transport.ts` 校验！）**：
  - `CommandPayload::DeviceList(EmptyCommandParams)` ↔ `CommandResponse::DeviceList(DeviceListResult { devices: Vec<PairedDeviceSummary>, tampered_record_count: u32 })`
  - `CommandPayload::DeviceApprove(DeviceApproveParams { device_id: String, role: RemotePeerRole, public_key_b64: String })` ↔ `CommandResponse::DeviceApprove(PairedDeviceSummary)`
  - `CommandPayload::DeviceRevoke(DeviceRevokeParams { device_id: String })` ↔ `CommandResponse::DeviceRevoke(DeviceRevokeResult { device_id: String, revoked: bool, auth_generation: Option<u64> })`
  - 在 `PairedDeviceSummary` 新增向后兼容可选字段：`#[serde(default, skip_serializing_if = "Option::is_none")] pub public_key_fingerprint: Option<String>`。
- **向后兼容扩展诊断与状态结构**：
  - `HostStatusSnapshot` 新增：`#[serde(default, skip_serializing_if = "Option::is_none")] pub identity_fingerprint: Option<String>`、`#[serde(default)] pub key_protection: KeyProtectionLevel`、`#[serde(default)] pub trust_tampered_count: u32`；
  - `HostDoctorSummary` 新增：`#[serde(default)] pub key_protection: KeyProtectionLevel`、`#[serde(default)] pub key_degraded: bool`、`#[serde(default, skip_serializing_if = "Option::is_none")] pub identity_fingerprint: Option<String>`、`#[serde(default)] pub trust_tampered_count: u32`。
- **幂等、权限与 `Watch` 推送**：
  - 三类 `device_*` 指令均要求 `grant.admin_token()`（`LocalOwner` / `LocalAdmin` 允许，`RemoteClient` / `RemoteNotifier` 返回 `Unauthorized`）；`device_approve` 与 `device_revoke` 为 `CommandDurability::Persistent`，`device_list` 为 `CommandDurability::Ephemeral`；
  - `WatchTopic::PairedDevices` 仅允许 `LocalOwner` 与 `LocalAdmin` 订阅；在 `crates/control-plane/src/ingress/session.rs` 将 `WatchTopic::PairedDevices` 纳入 `run_watch_subscription_task` 状态流推送，确保批准与撤销实时向订阅者推送最新设备列表。
- **前端同步**：在 `WP2` 运行 `AURIGA_UPDATE_TS_BINDINGS=1 cargo test -p auriga-contract` 更新 `clients/packages/contract-client/src/generated/contract.ts`，并同步检查更新 `clients/packages/contract-client/src/index.ts` 与 `clients/tests/contract-types.test.ts` 的正反类型断言（含 `// @ts-expect-error`）。

### 6. `ControlStore`、`auri device` CLI 与 `auri backup restore` 衔接（`WP3` / `WP4`）

- **对象安全的 `ControlStore` 持久化信任账本端口扩展**：
  - 定义 `pub type TrustRecordSignFn = Box<dyn FnOnce(u64) -> Result<String, ControlStoreError> + Send>;` 以保持 `dyn ControlStore` 对象安全性（同时注意：`sign_fn` 必须仅捕获内存中可快速执行/已完成预检的签名句柄，不得在写线程内部回调 `ControlStore` 自身或阻塞用户交互）：
    - `approve_or_repair_device_record(&self, write: PairedDeviceWrite, sign_fn: TrustRecordSignFn) -> Result<PairedDeviceRecord, ControlStoreError>`（在单写线程/互斥锁事务内读取旧 `auth_generation`，确定 `next_auth_generation = prev + 1` 并复位 `revoked = false`，调用 `sign_fn(next_auth_generation)` 生成绑定精确代际的 `record_signature` 后同事务写入落盘）；
    - `revoke_paired_device_record(&self, device_id: &str, updated_at_ms: i64, sign_fn: TrustRecordSignFn) -> Result<Option<PairedDeviceRecord>, ControlStoreError>`（存在且未撤销时推进 `auth_generation + 1`、置 `revoked = true` 并调用 `sign_fn(next_gen)` 签署新签名写入；已撤销或不存在返回 `Ok(None)`）。
- **`auri device` CLI 设计（`crates/host/src/bin/auri.rs` + `crates/host/src/device_cli.rs`）**：
  - 子命令：
    - `auri device list [--data-dir <DIR>] [--allow-linux-keyfile-fallback] [--json]`
    - `auri device approve --device-id <ID> --role <client|notifier> --pubkey-b64 <B64> [--data-dir <DIR>] [--allow-linux-keyfile-fallback] [--json]`
    - `auri device revoke --device-id <ID> [--data-dir <DIR>] [--allow-linux-keyfile-fallback] [--json]`
  - 在线 vs 离线双路径（提供可注入 `KeyVaultPolicy`、`is_terminal: bool`、`BufRead`、`Write` 的 `approve_device_with_policy_and_terminal` 及离线持锁入口供测试精确验证）：
    1. 尝试探测本机 Owner 通道：若守护进程存活，通过 `LocalAdmin` 执行 `CommandPayload::DeviceList / DeviceApprove / DeviceRevoke`（保证运行中 `TrustGate`、`WatchTopic::PairedDevices` 与活跃连接 `Goodbye` 实时生效）；
    2. 若守护进程未运行，通过 `DirectoryLock::try_acquire` 抢占 `host.lock` 互斥锁，加载真实节点密钥（按传入 `KeyVaultPolicy`）与 `SqliteControlStore` 执行离线账本操作并优雅关闭写线程与释放锁。
  - **强交互终端防绕过**：
    - `auri device approve` 在发送请求前即解析并校验 `pubkey_b64` 为合法 P-256 SPKI 公钥并计算 SHA-256 指纹；严格检查 `stdin.is_terminal()`（物理禁止 `--yes`/`--force`/`--non-interactive` 参数），终端明确回显设备 ID、角色与公钥指纹后要求人工精确键入 `APPROVE` 后方可执行批准。
- **`auri backup restore`、`validate_backup_output_path` 与 `auri doctor` 衔接**：
  - `crates/host/src/backup.rs` 保留原签名兼容性同时新增带策略入口 `restore_backup_with_policy_and_terminal(..., keyvault_policy: &KeyVaultPolicy, ...)`，`create_online_backup` / `create_offline_backup` 优先读取平台节点密钥指纹（替代 `node_key.anchor` 占位生成），`validate_backup_output_path` 将 `keys` 目录及内部受保护密钥文件纳入防覆盖白名单；
  - 同机恢复：目标数据目录经 `load_node_key_if_exists(keyvault_policy)` 读到的公钥指纹与 `Manifest.identity_fingerprint` 精确匹配时，保留原节点密钥、`nodeId` 与 `paired_devices`；
  - 跨机或原密钥丢失：目标数据目录无节点密钥或指纹不匹配时，调用 `rotate_node_key(keyvault_policy)` 生成全新 P-256 节点密钥对（新 `nodeId` 与新指纹），并在隔离恢复库单事务内调用 `rotate_node_identity_and_clear_paired_devices` 清空全部旧 `paired_devices`（`WP4` 同步更新 `backup.rs` 单测与 `m2_lifecycle_external_backup` 至真实密钥接口）。
  - `auri doctor`（及 `HeadlessHost` 异步 `doctor_probe`）读取节点密钥元数据和启动账本验签计数，准确上报 `keyring_available`、`key_protection`、`key_degraded`、`identity_fingerprint` 与 `trust_tampered_count`。

### 7. 供应链与依赖版本对齐（`WP1` / `WP3` / `WP4`）

- 根 `Cargo.toml` 新增 `[workspace.dependencies]`：
  - `p256 = { version = "0.14", default-features = false, features = ["ecdsa", "pkcs8", "std"] }`（`Apache-2.0 OR MIT`；实查其传递图使用 `const-oid 0.10` / `sha2 0.11` / `digest 0.11` / `crypto-common 0.2` / `hybrid-array 0.4` / `getrandom 0.4`，与 `Cargo.lock` 既有 `tauri-utils` 锁定的新代次精确复用，**零新增 `deny.toml` 多版本冲突**）；
  - `zeroize = { version = "1.9", default-features = false, features = ["alloc"] }`（`Apache-2.0 OR MIT`，当前 `Cargo.lock` 无旧版本）；
  - `base64 = { version = "0.23.1", default-features = false, features = ["std"] }`（`MIT OR Apache-2.0`，与 `Cargo.lock` 已有 `0.23.1` 精确一致）；
  - `windows-sys` 最小补充 `"Win32_Security_Cryptography"`。
- `crates/platform` 引入 `p256`、`zeroize`、`base64`、`sha2`（保持零 `tokio` / `rusqlite` / `tracing`）；`crates/control-plane` 引入 `p256`、`base64`；`crates/host` 引入 `p256`、`zeroize`、`base64`（随工作包顺序同步更新 `Cargo.lock`）；`crates/remote-gateway` 零改动。

## Risks / Trade-offs

- **Windows / macOS / Linux Runner 缺乏物理安全硬件或桌面密钥环**：GitHub Actions Runner 无法覆盖物理 TPM 2.0、macOS Secure Enclave 或图形化 Secret Service。→ **缓解**：软件隔离路径（DPAPI、macOS 隔离 `0600` 文件、Linux 无 Shell `secret-tool` 模拟桩与 `0600` 文件）纳入默认三平台 CI；在无活跃 Secret Service 的 `ubuntu-latest` CI 显式注入 `AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK=1` 以验证无头功能与桌面冒烟，同时保留独立负向用例强制校验未授权时默认拒启；物理硬件探针设为 `#[ignore]` 并在无硬件时按规程记 `not-run`。
- **Linux 无头服务器默认拒启可能影响首次运维**：无桌面密钥环的纯无头服务器直接启动 `auri daemon start` 会被安全策略默认拒绝。→ **缓解**：在报错信息与 `auri doctor` 中给出明确的降级授权指引（通过 `<data_dir>/auriga.toml`、`AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK=1` 或 `--allow-linux-keyfile-fallback` 显式授权，并校验严格 `0600`/属主/非软链）。
- **时钟偏差导致合法设备 JWS 认证失败**：`1A` 单程 JWS 依赖 ±60s 时钟同步窗口。→ **缓解**：在 `P256DeviceSignatureVerifier` 严防整数溢出并返回脱敏 `Unauthorized` 错误与时间窗口拒绝日志（不含原文），在文档说明开启 NTP 校时。

## Migration Plan

- 当前仍处于正式 `v1` 发布前阶段（遵循 ADR-0007 与 ADR-0014），`control.db` 结构版本保持 `v4`（`node_identity` 与 `paired_devices` 列结构在 M2-3 已就位，无需升级至 `v5`）；
- 若本地开发目录遗留 M2-3 旧的无签名 `paired_devices` 记录或仅存在占位 `node_key.anchor`：宿主启动严格对缺失/无效 `record_signature` 记录拒载告警，用户可通过 `auri device approve` 在交互式终端重新配对登记获得带真实节点签名的记录。
