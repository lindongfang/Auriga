## ADDED Requirements

### Requirement: 2A 待审配对请求最小权限单向角色降级与越权提级拦截

本机管理授权（`LocalOwner` 或 `LocalAdmin`）裁决在线 2A 待审配对请求时，控制面 MUST 支持在批准场景下依据可选 `grantedRole` 执行单向最小权限降级（仅允许保持原角色或将 `Client` 降级为 `Notifier`），并 MUST 同步更新签名信任账本、`TrustGate`、`PairedDevices` 推送、`approvedDevice.role` 与远端 `poll_pairing` 结果；任何 `Notifier` 越权提级、`Unknown` 角色或拒绝时携带 `grantedRole` MUST 返回 `InvalidRequest` 并保留原待审记录；`auri device approve --request-id <ID>` MUST 支持可选 `--role` 且保持交互终端确认与敏感信息脱敏。

#### Scenario: 默认原角色与 Client 向 Notifier 单向最小权限降级批准落库及握手范围锁定

- **WHEN** 本机管理授权针对申请角色为 `Client` 的在线待审配对请求分别以 `grantedRole = None`、`grantedRole = Some(Client)` 及 `grantedRole = Some(Notifier)` 执行批准裁决，随后对端轮询 `poll_pairing` 并使用对应 P-256 设备私钥签发 ES256 断言通过 Direct TLS 1.3 WSS 发起远程握手及会话读写指令时
- **THEN** `grantedRole = None` 与 `Some(Client)` MUST 按原角色 `Client` 签名落库；`Client -> Notifier` 降级批准 MUST 将实际授予的 `Notifier` 角色经节点密钥签名写入持久化 `paired_devices` 表并在 `approvedDevice.role` 回显 `Notifier`、触发 `WatchTopic::PairedDevices` 广播更新、以及使对端 `poll_pairing` 返回 `status = Approved` 与 `role = Notifier`；该降级设备跨重启恢复后与在线连接时自报 `RemoteSessionClient` MUST 被拒，以 `RemoteNotifierRelay` 握手获得的 `WelcomeFrame.grantedScope` MUST 严格锁定为 `RemoteNotifier`，且调用任何会话读写指令 MUST 一律返回 `Unauthorized`

#### Scenario: 拦截 Notifier 向 Client 越权提级、Unknown 与拒绝附带非法角色及 CLI 交互降级红线

- **WHEN** 本机管理授权针对申请角色为 `Notifier` 的待审请求传入 `grantedRole = Some(Client)`、针对任意请求传入 `grantedRole = Some(Unknown)`、在 `approve = false` 拒绝裁决时携带非空 `grantedRole`、非本机管理权限（`RemoteClient` / `RemoteNotifier`）尝试调用 `pairing_request_decide`，或经由 `auri device approve --request-id <ID> [--role <client|notifier>]` 发起在线审批（涵盖非交互式终端、非法 `--role` 参数、越权提级尝试与真实交互式终端精确输入 `APPROVE`）时
- **THEN** `Notifier -> Client` 越权提级、`Unknown` 角色及 `approve = false` 附带非空 `grantedRole` MUST 一律失败关闭并返回 `InvalidRequest`，持久化与内存信任账本保持零改动且合法待审请求仍保留于待审队列中可被后续正常裁决；非本机管理权限调用 MUST 返回 `Unauthorized`；CLI 在线降级模式 MUST 拒绝非交互终端、拒绝非法 `--role` 或越权提级，并在终端清晰回显申请角色与实际授予角色后经人工精确键入 `APPROVE` 完成降级授权；全部日志与公开错误文本 MUST 零泄露 `pairingToken`、`pollToken` 或紧凑 JWS
