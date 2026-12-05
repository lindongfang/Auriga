# device-trust 长期验收套件

- 对应长期规格：openspec/specs/device-trust/spec.md
- Stable IDs: TRST-001, TRST-002, TRST-003, TRST-004, TRST-005, TRST-006
- Source definitions: openspec/changes/archive/2026-12-04-m4-keyvault-trust-and-pairing/tests.md, openspec/changes/archive/2026-12-05-m4-remote-gateway-and-tls/tests.md

## 共用执行条件与真实边界

- **隔离临时数据目录与独占控制面**：所有涉及 `auriga-platform::keyvault`、`SqliteControlStore`、`HeadlessHost` 及 `auri` CLI 的自动化用例均必须在各自独立创建的随机临时目录（`--data-dir`、`--log-dir`、独立临时工作区及派生的短路径 `LocalOwnerEndpoint`）中执行，严禁读写当前操作系统用户的真实密钥环、生产应用数据目录或真实 `control.db` / `transcript.db`。
- **软件隔离保护路径与硬件探针边界**：三平台常规 CI 与集成验收统一配置 `KeyVaultPolicy { prefer_hardware: false, .. }`（或 `HeadlessHostConfig.keyvault_prefer_hardware = false`）以确定性走隔离软件存储路径（Windows 按目录隔离 DPAPI、macOS 隔离命名空间 `0600` 文件、Linux 无 Shell `secret-tool` 测试桩或显式降级 `0600` 文件），避免污染本机 TPM / 真实钥匙串。
- **受管进程树清理与锁释放**：每条用例结束、超时或断言失败中止时，均须关闭活跃协议流与 `stdin` 写端、按五步停机或强杀回收全部测试拉起的 `HeadlessHost` / `auri` / 模拟 ACP 进程树，确认 `host.lock` 与短路径 Unix 套接字清理归零。
- **全链路脱敏与零外部端口边界**：测试注入的高辨识度敏感样本（PKCS#8 原始私钥字节、PEM 密文、`DeviceAssertion.compact_jws` 原文与环境变量凭据）在日志轮转文件 `auriga.log*`、`stderr`、`Debug`/`Display` 文本、`auri doctor --json` 与公开 `CommandOutcome::Err` 中出现次数必须严格为 `0`；未开启外部网关前 `auriga-remote-gateway` 保持 `LocalOnlyDisabled`，不得绑定任何外部 TCP/WSS 端口。详细执行日志保存于被 `.gitignore` 忽略的 `testing/runs/m4-keyvault-trust-and-pairing/`（本文档仅用反引号提及路径）。

## 需求关联

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/device-trust/spec.md | 持久化带签名信任账本与离线篡改检测 | 配对与撤销签名落库及重启跨进程恢复 | TRST-001 |
| openspec/specs/device-trust/spec.md | 持久化带签名信任账本与离线篡改检测 | 离线篡改信任账本记录启动作废并持续告警 | TRST-002 |
| openspec/specs/device-trust/spec.md | P-256 ES256 远程设备断言验签与防重放 | 合法 ES256 远程设备断言通过核验并按账本角色签发授权 | TRST-003 |
| openspec/specs/device-trust/spec.md | P-256 ES256 远程设备断言验签与防重放 | 拒绝签名篡改、算法降级、跨节点/跨指纹冒用、过期与重放断言 | TRST-003 |
| openspec/specs/device-trust/spec.md | 设备重配对、撤销主动断连与编译期能力隔离 | 重配对与撤销原子推进代际并触发活跃连接主动断开 | TRST-004 |
| openspec/specs/device-trust/spec.md | 设备重配对、撤销主动断连与编译期能力隔离 | 非本机管理权限拒绝调用设备管理与准入隔离保持 | TRST-004 |
| openspec/specs/device-trust/spec.md | 按接入作用域与活跃证书指纹校验远程断言及短期配对请求队列管理 | 严格隔离 ws 与 blob 作用域及绑定活跃 TLS 证书指纹 | TRST-005 |
| openspec/specs/device-trust/spec.md | 按接入作用域与活跃证书指纹校验远程断言及短期配对请求队列管理 | 短期配对窗口签发、有界队列入队与本机管理端审批裁决 | TRST-006 |

## Cases

### TRST-001 持久化带签名信任账本、定界防注入签名及重启跨进程恢复

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir` 与 `--log-dir` 中启动装配真实节点密钥保管（`keyvault_prefer_hardware = false`）、`SqliteControlStore`、`TrustGate` 与 `P256DeviceSignatureVerifier` 的无头宿主（或宿主集成测试夹具）：① 经 `LocalAdmin` / `LocalOwner` 通道依次批准设备 `dev-client-1`（`RemotePeerRole::Client`，合法 P-256 SPKI Base64 公钥 K1）配对、对 `dev-client-1` 以新公钥 K2 执行重配对、批准设备 `dev-notifier-1`（`RemotePeerRole::Notifier`）与设备 `dev-revoked-1`（`RemotePeerRole::Client`）并随后撤销 `dev-revoked-1`；② 直接只读检查 `control.db` `paired_devices` 表与签名载荷构造单测：验证记录已落盘非空 Base64 64 字节 `record_signature`，并额外构造跨字段拼接等价边界（如 `device_id = "a|client"` 与 `role = "b"` 对比相邻字段偏移拼装）核验域分离前缀 `auriga-trust-record-v1\0` 与 `u32` 大端长度定界输入无法互换验签通过；③ 模拟持久化写入失败（注入只读或故障存储桩）尝试批准配对，核验内存账本与代际状态；④ 优雅停机宿主并跨进程重启重新加载同一 `--data-dir` 下的 `control.db` 与节点公钥，查询设备列表并分别用 `dev-client-1`（K2 签名，同时用旧 K1 签名对照）、`dev-notifier-1` 与 `dev-revoked-1` 发起 `admit_remote`，结束后清理进程与临时目录。
- 预期结果：① 每次配对、重配对与撤销均先在 `control.db` 原子落库带合法 `record_signature` 的记录再更新内存态；持久化失败时内存账本保持回滚不变，未发生半更新状态；② 长度定界防注入测试确认拼接偏移样本绝对无法通过验签；③ 跨进程重启后全部合法记录通过节点公钥逐条验签恢复，`dev-client-1` 保持重配对后的 K2、`auth_generation == 2` 与 `RemoteClient` 准入资格（旧 K1 签名被拒），`dev-notifier-1` 保持 `RemoteNotifier` 角色，`dev-revoked-1` 保持 `revoked == true` 且远程准入返回 `Unauthorized`，账本篡改计数保持 `0`。

### TRST-002 离线篡改信任账本记录启动作废、取证留存与状态持续告警

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir` 与 `--log-dir` 中初始化节点密钥并批准 4 台测试设备（`dev-valid` 保持未改动；`dev-tamper-revoked` 先批准再撤销至 `revoked = 1`；另外 3 台分别通过独立 SQLite 连接离线篡改）：① 修改 `dev-tamper-role` 的 `role`（如 `"client"` 改为 `"notifier"`，或改为非法角色字符串）；② 修改 `dev-tamper-pubkey` 的 `public_key_b64`（替换为攻击者公钥或非法格式）以及将已撤销 `dev-tamper-revoked` 的 `revoked = 1` 离线改为 `0`（或篡改 `auth_generation`）；③ 清空 `dev-missing-sig` 的 `record_signature` 为 `NULL` 或翻转 1 比特签名载荷。随后启动无头宿主加载 `control.db` 信任账本：① 对上述设备分别发起 `admit_remote` 认证；② 通过 `LocalOwner` / `LocalAdmin` 查询 `HostStatusSnapshot`、`HostDoctorSummary` 与 `CommandPayload::DeviceList`；③ 直接检查 `control.db` 中被篡改行是否被静默物理删除或覆盖，检索日志文件与 `stderr` 中的 `WARN` 审计记录（确认不含公钥或签名原文）；④ 由管理员在本机执行 `device_approve` 重新核准或清理被篡改设备后再重启宿主验证告警清除，最后停机清理临时目录。
- 预期结果：① `dev-valid` 正常加载并可通过 `admit_remote`；② `dev-tamper-role`、`dev-tamper-pubkey`、`dev-tamper-revoked` 与 `dev-missing-sig` 全部在启动逐条验签阶段作废并拒绝载入 `TrustGate` 可信表，四者发起远程认证一律失败返回 `Unauthorized`；③ `control.db` 中原始篡改记录保持原样留存用于取证（不静默销毁证据），且日志记录脱敏 `WARN` 告警（零出现 Base64 公钥或签名字符串）；④ `HostStatusSnapshot.trust_tampered_count`、`HostDoctorSummary.trust_tampered_count` 与 `DeviceListResult.tampered_record_count` 均持续准确上报非零篡改计数 `>= 4`；管理员在本机重新签署批准后重启宿主，告警计数归零且新签名记录恢复生效。

### TRST-003 P-256 ES256 远程设备断言正向核验、角色绑定与高安全负向矩阵

- 用例级别：L2/L3/L5
- 操作步骤：在 `crates/control-plane` 单元测试与宿主集成测试中为 `TrustGate` 装配真实 `P256DeviceSignatureVerifier`（绑定权威 `expected_node_id` 与目标 SPKI 64 位小写十六进制 SHA-256 指纹），并在持久化账本登记 `dev-client`（`Client`）与 `dev-notifier`（`Notifier`）：① **正向核验**：使用各自设备 P-256 私钥签发满足 `1A` 规范的紧凑型 JWS（`Header: {"alg":"ES256","typ":"auriga-device+jwt"}`，`Payload` 含 `iss == device_id`、`aud == expected_node_id`、`spki == expected_spki_hex`、`iat` 与 `exp` 满足 `exp > iat && exp - iat <= 120` 且在当前系统时间 ±60s 内、16–64 字节唯一 `jti`、`scope` 为 `"ws"` 或 `"blob"`，64 字节原始 `r || s` Base64URL 签名），搭配一致的 `HelloFrame`（`ClientKind::RemoteSessionClient` / `ClientKind::RemoteNotifierRelay`）提交 `TrustGate::admit_remote`，并对照 `RejectAllDeviceSignatures` 默认拒绝行为；② **安全负向矩阵**：逐一构造并提交以下恶意/无效断言：签名字节翻转 1 比特、JWS 超过 `8 KiB` 长度上限、头 `alg` 为 `"none"` 或 `"HS256"` / `"RS256"`、`iss` 与 `DeviceAssertion.device_id` 不一致、`aud` 为另一节点 `nodeId`、`spki` 指向错误证书指纹、`exp <= iat`、`exp - iat == 121`、`iat` 或 `exp` 为极端边界 `i64::MIN`/`i64::MAX`（防整数溢出 panic）、`iat` 超前或 `exp` 过期超出 ±60s 时钟偏差、未知设备或已撤销设备 `dev-revoked`、合法已配对设备提交的 `Hello.clientKind` 与账本角色冲突（如 `Client` 自报 `ClientKind::RemoteNotifierRelay` 或 `ClientKind::Unknown`）、以及在有效断言通过后再重复提交同一 `(device_id, jti)` 防重放断言；③ **防污染与滑窗上限校验**：先对某全新合法 `jti_poison` 发送签名篡改包失败，再立即以合法私钥签发携带同一 `jti_poison` 的有效断言验证未被垃圾请求污染淘汰；另写入超过防重放缓存硬容量上限的合法断言，确认过期项优先清理且有界容量稳定不 OOM；④ 格式化打印 `format!("{assertion:?}")` 与所有拒绝日志/错误输出检查脱敏，结束后清理测试资源。
- 预期结果：① 正向场景下 `P256DeviceSignatureVerifier` 精确验签通过，`TrustGate::admit_remote` 严格按账本登记角色授予 `AccessScope::RemoteClient` 或 `AccessScope::RemoteNotifier`（`owner_token()` 与 `admin_token()` 恒为 `None`，绝不升级为 `LocalOwner` / `LocalAdmin`），`RejectAllDeviceSignatures` 仍全量拒入；② 全部 12 类负向场景均返回 `Err(ContractErrorCategory::Unauthorized)`（零能力令牌签发），`jti_poison` 在合法签名时仍能成功通过一次并随后重放被拒；③ 滑窗防重放缓存严守容量上限不无限增长；④ `DeviceAssertion` 的 `Debug` 字符串、错误返回与日志中完全不出现 `compact_jws` 原文。

### TRST-004 设备重配对/撤销并发竞态、认证代际推进主动 `Goodbye` 断连与编译期隔离门禁

- 用例级别：L3/L5
- 操作步骤：在隔离临时 `--data-dir` 中装配含 `ControlPlaneApp`、`ConnectionRegistry`、`SqliteControlStore` 与 `TrustGate` 的完整运行态（并开启多客户端接入）：① 远程设备 `dev-race` 通过合法 ES256 断言建立两条活跃会话订阅连接（分别记为 `conn_a` 持 `auth_generation = 1`），同时由一个 `LocalOwner` 通道订阅 `WatchTopic::PairedDevices` 并记录初始快照修订；② 并发/先后触发两条冲突管理指令与边界：先对 `dev-race` 执行同设备重配对（`DeviceApprove` 更换公钥 K2），观察 `conn_a` 通道事件流、`WatchTopic::PairedDevices` 推送修订及后续以 `conn_a` 旧授权发起的 `SessionPrompt`/`SessionCreate`；再用新代际重连建立 `conn_b`（`auth_generation = 2`），随后并发拉起两个任务同时对 `dev-race` 执行 `device_approve`（K3）与 `device_revoke`（验证单事务序列化不会导致内存代际与库内 `record_signature` 错位）；③ 分别通过已授权的 `RemoteClient` 与 `RemoteNotifier` 通道发起 `device_list`、`device_approve`、`device_revoke` 指令及 `Subscribe(WatchTopic::PairedDevices)` 请求；④ 在仓库根目录执行 `cargo test --workspace --doc --locked`，验证 `crates/control-plane/src/domain/trust.rs` 中所有防伪造令牌与不可绕过 `TrustGate` 的 `compile_fail` doctest，停机清理临时目录。
- 预期结果：① 重配对后 `conn_a` 实时收到包含 `DisconnectReason::RepairingInvalidated` 的 `ServerFrame::Goodbye` 并关闭连接，撤销后 `conn_b` 实时收到包含 `DisconnectReason::DeviceRevoked` 的 `ServerFrame::Goodbye` 并关闭连接；旧授权在 `TrustGate::is_grant_current` 复核阶段立即被拒；② 每次成功变更后 `WatchTopic::PairedDevices` 均向 `LocalOwner` 推送递增修订的最新设备列表快照；③ 并发审批与撤销同一设备后，重启再次加载 `control.db` 全部记录 `record_signature` 仍与最终落库 `auth_generation` 100% 匹配通过验签，无代际错位或 TOCTOU 撕裂；④ `RemoteClient` 与 `RemoteNotifier` 调用三类 `device_*` 指令一律返回 `CommandOutcome::Err { category: Unauthorized, .. }`，订阅 `PairedDevices` 返回 `SubscriptionRejected(Unauthorized)`，账本零改动；⑤ 全部 `compile_fail` doctest 通过，证实 `pub(in crate::domain::trust)` 编译期边界无任何退化。

### TRST-005 严格隔离 `ws` 与 `blob` 作用域及动态绑定活跃 TLS 证书 SPKI 指纹核验

- 用例级别：L2/L3（Windows/macOS/Linux）
- 操作步骤：在 `crates/control-plane` 单元测试（`crates/control-plane/src/domain/trust.rs`）中为 `TrustGate` 装配真实 `P256DeviceSignatureVerifier`（初始节点指纹 `SPKI_SELF`）与受信任设备 `dev-client`（`RemotePeerRole::Client`）及 `dev-notifier`（`RemotePeerRole::Notifier`）：① **作用域严格隔离**：使用 `dev-client` 私钥分别签发匹配 `SPKI_SELF` 的 `scope = "ws"` 断言 `jws_ws` 与 `scope = "blob"` 断言 `jws_blob`（不同 `jti`），依次调用 `TrustGate::admit_remote_with_context(..., SPKI_SELF, "ws")`（分别传入 `jws_ws` 与交叉传入 `jws_blob`）以及 `TrustGate::authorize_remote_blob_access(..., SPKI_SELF)`（分别传入 `jws_blob` 与交叉传入 `jws_ws`），同时测试 `dev-notifier` 签发 `jws_notifier_blob` 调用 `authorize_remote_blob_access` 后检查返回的 `ConnectionGrant` 是否持有 `read_token()`/`write_token()`；② **自定义 TLS 证书动态 SPKI 切换绑定**：模拟宿主机热切换至自定义 TLS 证书（新叶证书指纹 `SPKI_CUSTOM != SPKI_SELF`），分别以绑定旧 `SPKI_SELF` 的断言与绑定新 `SPKI_CUSTOM` 的断言调用 `admit_remote_with_context(..., SPKI_CUSTOM, "ws")` 与 `authorize_remote_blob_access(..., SPKI_CUSTOM)`；③ **错域/错指纹不污染 `(device_id, jti)` 滑窗校验**：先将有效 `jws_ws` 误发往 `"blob"` 上下文（确认被拒后），立即再将该同一 `jws_ws` 发往正确的 `"ws"` 上下文（`SPKI_SELF`）检验首次放行与随后再次重放时的拦截，同时确认错误输出零泄漏 `compact_jws`。
- 预期结果：① `admit_remote_with_context(..., "ws")` 仅允许 `scope == "ws"` 断言通过、`scope == "blob"` 立即返回 `Err(ContractErrorCategory::Unauthorized)`；`authorize_remote_blob_access` 仅允许 `scope == "blob"` 断言通过、`scope == "ws"` 立即返回 `Err(ContractErrorCategory::Unauthorized)`；`dev-notifier` 虽通过签名校验但返回的 `ConnectionGrant` 严格为 `AccessScope::RemoteNotifier`（`read_token()` 与 `write_token()` 均为 `None`）；② 当传入 `SPKI_CUSTOM` 时，旧 `SPKI_SELF` 断言立即被拒绝（`Unauthorized`），无需重新构造 `TrustGate` 即可使 `SPKI_CUSTOM` 断言获准；③ 因 `scope` 或 `spki` 不匹配被拒的失败断言**不得**写入 `(device_id, jti)` 防重放滑窗，故 `jws_ws` 随后提交至正确 `"ws"` 上下文 MUST 仍能成功通过一次，再次重放同一 `(device_id, jti)` 则被防重放滑窗拒绝；全部 `Debug` 与错误消息零出现 `compact_jws` 原文。

### TRST-006 控制面 2A 短期配对窗口签发、常量时间防刷有界待审队列与本机管理端审批裁决

- 用例级别：L3/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/control-plane` 与 `ControlPlaneApp`（配合 `SqliteControlStore`、`TrustGate` 及默认配置 `min_pairing_ttl_seconds = 30`）中执行以下测试：① **权限隔离、网关门控与 TTL 边界校验**：分别通过已授权 `RemoteClient`、`RemoteNotifier`、`LocalAdmin` 与 `LocalOwner` 的 `ConnectionGrant` 调用 `issue_pairing_code`、`pairing_requests_list` 与 `pairing_request_decide`；验证网关未启用时 `issue_pairing_code` 返回 `InvalidRequest`，启用后在默认下限 `30` 下传入 `ttl_seconds = 0`、`ttl_seconds = 29` 与 `ttl_seconds = 601` 验证精确返回 `InvalidRequest` 拒绝（同时另测测试配置 `min_pairing_ttl_seconds = 1` 下 `ttl = 1` 通过）；② **常量时间核验与有界排队/限流**：开启窗口后提交合法配对请求生成 `requestId` 与 `pollToken`，验证常量时间比较 `ct_eq` 对不等长、首字节不同与末字节不同的错误 `pairingToken` 一律返回 `false`；持续入队 `8` 条 `Pending` 待审请求（`MAX_PENDING_PAIRING_REQUESTS = 8`）后尝试提交第 `9` 条（并测试过期请求先行惰性淘汰后恢复入队，以及同设备重复提交不刷爆队列），另测试同一分钟内超过提交速率上限的请求；③ **本机审批无死锁原子落库与轮询缓存独立验证**：订阅 `WatchTopic::PairedDevices` 后，经 `LocalOwner`/`LocalAdmin` 调用 `pairing_request_decide(..., approve: true)` 批准目标请求（同时另测落库失败时原 `Pending` 状态保持不变不丢失）与 `pairing_request_decide(..., approve: false)` 拒绝另一请求，验证释出名额后仍可继续接纳新 `Pending` 请求不被历史轮询记录挤占；检查 `control.db` `paired_devices` 行与 `record_signature`、信任账本状态、`WatchTopic::PairedDevices` 推送修订及远端轮询终态；停机重开 `SqliteControlStore` 验证批准设备可经 `TrustGate` 验签入网，被拒绝设备仍零权限。
- 预期结果：① `RemoteClient` 与 `RemoteNotifier` 调用 `issue_pairing_code`、`pairing_requests_list` 与 `pairing_request_decide` 一律返回 `Err(ContractErrorCategory::Unauthorized)`；仅 `LocalOwner` / `LocalAdmin` 可操作，未开远程网关及 `ttl_seconds` 超出 `[min_pairing_ttl_seconds, 600]` 范围一律返回 `Err(ContractErrorCategory::InvalidRequest)`；② `Pending` 队列满 `8` 条及触发滑窗速率上限均拒绝并返回限流错误（对应 HTTP `429`），过期项或已裁决项离队后可重新入队，非法/错误 `pairingToken` 经常量时间核对拒绝；③ 本机批准在 `trust_write_lock` 内无死锁原子写入带节点签名 `paired_devices` 记录（写失败保持原 `Pending` 不丢单）、同步激活 `TrustGate` 内存条目、递增 `WatchTopic::PairedDevices` 快照并更新独立轮询态为 `Approved`（跨重启仍持久有效）；拒绝裁决将轮询态置为 `Rejected` 且不写入 `paired_devices`，待审列表绝不暴露 `poll_token` 或 `pairing_token`。
