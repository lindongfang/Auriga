# device-trust Specification

## Purpose

定义 Auriga 远程设备信任账本的持久化防篡改签名校验、基于 P-256 ES256 的远程设备断言认证与防重放、本机配对审批与撤销主动踢出，以及相关编译期能力隔离与脱敏行为契约。

## Requirements

### Requirement: 持久化带签名信任账本与离线篡改检测

控制面信任账本 MUST 持久化保存已配对设备记录，且每次配对登记、重配对与撤销操作均 MUST 使用当前节点身份密钥对包含节点标识、设备标识、角色、公钥、认证代际、撤销标志及可选推送标识在内的长度定界规范化载荷签署密码学签名；宿主启动加载账本时 MUST 使用当前节点公钥逐条验签，任何签名缺失、格式非法或验签失败的记录 MUST 被拒绝载入可信设备集合并在宿主状态与诊断中持续上报篡改告警计数。

#### Scenario: 配对与撤销签名落库及重启跨进程恢复

- **WHEN** 本机管理授权批准新设备配对并执行一次设备撤销，随后重启宿主进程从持久化存储重新加载信任账本时
- **THEN** 配对与撤销变更均 MUST 在重启后完整保留且全部合法记录通过节点公钥验签；已配对有效设备恢复原角色与认证代际，已撤销设备保持撤销状态且无法通过远程准入

#### Scenario: 离线篡改信任账本记录启动作废并持续告警

- **WHEN** 宿主离线状态下外部篡改持久化信任账本中某条设备记录的角色、公钥、撤销标志或签名（或清空签名字段），随后重新启动宿主加载账本时
- **THEN** 被篡改记录 MUST 被拒绝载入可信设备集合、以该设备发起的远程认证 MUST 失败，且宿主实时状态与诊断摘要 MUST 上报非零篡改记录计数（不静默清除原记录取证状态）

### Requirement: P-256 ES256 远程设备断言验签与防重放

控制面远程准入使用的设备签名核验器 MUST 强制核验基于 P-256 椭圆曲线的 ES256 紧凑型 JWS 断言：仅接受明确声明 `ES256` 算法的签名，核验断言签发者与设备标识一致、受众与宿主权威节点标识一致、目标证书公钥指纹绑定一致（当接入上下文提供预期证书指纹时）、签发与过期时间处于允许时钟偏差与有效期窗口内、唯一令牌标识在有界滑窗内未曾重放，以及原始 64 字节签名通过对应登记设备 P-256 公钥校验。

#### Scenario: 合法 ES256 远程设备断言通过核验并按账本角色签发授权

- **WHEN** 已配对且未撤销的远程客户端或推送中继提交签名有效、算法为 `ES256`、绑定当前节点标识与目标证书指纹、在有效时间窗内且携带全新唯一令牌标识的设备断言，并搭配一致的 `Hello` 客户端形态时
- **THEN** 信任闸门 MUST 核验通过并严格依据账本登记角色授予 `RemoteClient` 或 `RemoteNotifier` 权限范围（绝不授予 `LocalOwner` 或 `LocalAdmin`）

#### Scenario: 拒绝签名篡改、算法降级、跨节点/跨指纹冒用、过期与重放断言

- **WHEN** 远程准入收到签名字节被篡改、头算法为 `none` 或非 `ES256`、受众节点标识或证书指纹不匹配、超出允许时间窗口或有效期过长、重复提交同一 `(deviceId, jti)` 防重放标识、自报客户端形态与账本登记角色冲突，或针对未知/已撤销设备的断言时
- **THEN** 信任闸门 MUST 一律拒绝准入并返回未授权错误，绝不签发任何能力令牌或连接授权

### Requirement: 设备重配对、撤销主动断连与编译期能力隔离

仅本机管理授权（`LocalOwner` 或 `LocalAdmin`）有权执行设备列表查询、配对批准与设备撤销；重配对同一设备或撤销设备 MUST 先在持久化控制存储原子提交并推进认证代际，再更新内存账本并广播授权失效事件以主动向持有旧代际的活跃连接下发 `Goodbye` 断开；能力令牌、连接授权与信任账本变更均 MUST 继续受编译器可见性隔离保护，严禁绕过信任闸门签发授权。

#### Scenario: 重配对与撤销原子推进代际并触发活跃连接主动断开

- **WHEN** 已配对设备存在活跃连接授权期间，本机管理授权对该设备执行重配对或撤销操作时
- **THEN** 持久化存储与内存账本 MUST 推进认证代际，授权失效广播 MUST 触发对应连接收到包含 `RepairingInvalidated` 或 `DeviceRevoked` 原因的 `Goodbye` 通知，且后续携带旧授权的请求在复核时立即被拒绝

#### Scenario: 非本机管理权限拒绝调用设备管理与准入隔离保持

- **WHEN** `RemoteClient` 或 `RemoteNotifier` 等非本机管理权限尝试调用设备列表、批准或撤销指令时
- **THEN** 控制面 MUST 一律以未授权错误拒绝执行且不修改信任账本；外部或控制面非信任子模块尝试直接构造能力令牌或连接授权在编译期 MUST 保持失败

### Requirement: 按接入作用域与活跃证书指纹校验远程断言及短期配对请求队列管理

控制面设备签名核验器与信任闸门 MUST 支持在运行期按接入上下文动态指定预期证书公钥指纹（兼容自签名与自定义 TLS 证书切换）及接入作用域（`ws` 仅限控制流握手，`blob` 仅限大载荷旁路请求），作用域或活跃证书指纹不匹配时 MUST 拒绝授权；控制面同时 MUST 维护内存有界短期配对码与待审配对请求队列，支持常量时间校验短期配对令牌、按容量与提交频率上限防刷、以及仅由本机管理权限列表查询和裁决批准或拒绝（批准时原子写入带节点签名持久化信任账本并推送设备列表更新）。

#### Scenario: 严格隔离 ws 与 blob 作用域及绑定活跃 TLS 证书指纹

- **WHEN** 已配对 `RemoteClient` 设备分别签发绑定当前活跃 TLS 证书指纹的 `scope = "ws"` 与 `scope = "blob"` 断言，交叉用于发起 WSS 控制通道握手与访问 `/api/access/v1/blobs`，以及切换自定义 TLS 证书后仍使用旧证书指纹断言发起接入时
- **THEN** 仅作用域与当前活跃证书指纹同时匹配的请求 MUST 获准；跨作用域混用或绑定旧证书指纹的断言 MUST 被信任闸门拒绝并返回未授权错误

#### Scenario: 短期配对窗口签发、有界队列入队与本机管理端审批裁决

- **WHEN** 本机管理授权签发有效配对窗口码，外部节点经常量时间校验提交合法配对请求并随后尝试提交超出队列容量上限的请求，再由本机管理授权列出待审请求并分别执行批准与拒绝裁决，而远程客户端尝试查询或裁决待审队列时
- **THEN** 超出队列容量上限的后续提交 MUST 被限流拒绝；本机批准后待审状态变为已批准、设备原子写入带签名信任账本且通过 `PairedDevices` 推送可见；本机拒绝后状态变为已拒绝且设备仍无任何接入权限；远程客户端调用待审查询或裁决指令 MUST 一律返回未授权错误

### Requirement: 移动客户端自助推送绑定、随机路由与同事务级联撤销

仅已配对且未撤销的远程会话客户端（`AccessScope::RemoteClient`）有权调用 `push_target_register` 与 `push_target_unregister`，控制面 MUST 强制绑定授权自身 `deviceId` 并校验合法未压缩 P-256 HPKE 公钥与有效 `RemoteNotifier` 中继；每次登记 MUST 使用密码学安全随机源生成独立于真实 `deviceId` 的随机不透明 `pushTargetId` 并连同节点签名落库；启动加载时 MUST 逐条验签且核对关联客户端与中继仍有效，异常或孤立无效记录 MUST 拒绝加载并累加篡改计数；撤销或重配对客户端或撤销中继时 MUST 同事务级联清理绑定、停止推送并踢断受影响中继连接。

#### Scenario: 移动客户端自属绑定、随机路由非确定性与篡改检测及级联撤销

- **WHEN** 已配对 `RemoteClient` 为合法 `RemoteNotifier` 中继登记与重复覆盖登记 HPKE 公钥（同时测试非 `RemoteClient` 调用、指向未配对/已撤销/非 `notifier` 设备、及非法公钥格式），随后模拟离线篡改 `push_targets` 签名或制造 `auth_generation`/撤销状态不一致的孤儿行并重启校验，并在运行期分别撤销移动客户端、将中继重配对为客户端以及撤销中继设备时
- **THEN** 合法绑定 MUST 返回随机不透明 `pushTargetId` 且两次绑定结果互不相同；越权或非法参数 MUST 被拒绝且零写入；离线篡改或孤儿记录重启 MUST 被拒绝载入并上报篡改计数；客户端撤销、角色切换重配对与中继撤销后对应推送目标绑定 MUST 同事务擦除且受影响中继连接收到 `Goodbye` 断开

### Requirement: 中继作用域隔离与状态差分静默抑制

`RemoteNotifier` 连接授权 MUST 保持编译期零会话读写能力并仅能订阅 `WatchTopic::AttentionDigest`，所接收信封列表 MUST 严格过滤为仅含委托给自身 `notifier_scope_id` 的有效 `pushTargetId`；控制面差分聚合器仅在新增待决审批或会话异常中断终态时触发 `alert` 信封、在待决或异常项减少或归零时触发 `silent` 信封，并在普通提示、流式增量、列表刷新或无绑定目标时严格静默抑制不下发任何帧。

#### Scenario: 双中继作用域隔离、状态差分静默抑制与异常消角标

- **WHEN** 宿主同时连接分别绑定不同移动客户端的两个 `RemoteNotifier` 中继，先后经历无关注事件（普通提示与流式输出）、新增待决审批、会话运行异常失败、会话硬删除或抢先批准使待决逐级减少直至归零时
- **THEN** 无关注事件与无绑定目标时 MUST 下发零帧 `AttentionDigest`；新增待决审批与异常失败（即使同时伴随原审批关闭）MUST 仅向归属中继下发 `alert` 加密信封而不发生虚假消角标闪烁，减少或归零时下发 `silent` 消角标信封

### Requirement: 256B 定长填充 RFC 9180 HPKE 加密与 AAD 防篡改

每条 `AttentionDigestEnvelope` 的内层明文 MUST 填充至固定 `256` 字节并使用 RFC 9180 HPKE Base Mode（`DHKEM(P-256, HKDF-SHA256)` + `HKDF-SHA256` + `ChaCha20Poly1305`）端到端加密，关联认证数据（AAD）MUST 绑定长度定界的 `(nodeId, pushTargetId, revision, urgency)` 元组，确保输出密文长度恒定且任何对 `urgency`、`revision`、`pushTargetId` 或 `nodeId` 的篡改均导致接收端解密失败。

#### Scenario: 256B 定长填充、真实 HPKE 解密验真与 AAD 防篡改防重放

- **WHEN** 对不同长度明文（含触发列表裁剪的超限摘要）执行 256B 定长填充与 RFC 9180 HPKE Base 加密，并在合法接收端使用正常密文及篡改外层 `urgency`、`revision`、跨目标 `pushTargetId` 或跨节点 `nodeId` 后执行解密校验时
- **THEN** 所有外层密文长度 MUST 严格恒定且合法接收端无损解密并验证内层明文零敏感正文；任何 `urgency`、`revision`、`pushTargetId` 或 `nodeId` 篡改均 MUST 导致 HPKE AEAD 解密认证失败

### Requirement: 2A 待审配对请求最小权限单向角色降级与越权提级拦截

本机管理授权（`LocalOwner` 或 `LocalAdmin`）裁决在线 2A 待审配对请求时，控制面 MUST 支持在批准场景下依据可选 `grantedRole` 执行单向最小权限降级（仅允许保持原角色或将 `Client` 降级为 `Notifier`），并 MUST 将实际生效角色同步写入签名信任账本、`TrustGate`、`PairedDevices` 推送、`approvedDevice.role` 与远端 `poll_pairing` 结果；任何 `Notifier` 越权提级、`Unknown` 角色或拒绝时携带 `grantedRole` MUST 返回 `InvalidRequest` 并保留原待审记录；`auri device approve --request-id <ID>` MUST 支持可选 `--role` 且保持交互终端确认与敏感信息脱敏。

#### Scenario: 默认原角色与 Client 向 Notifier 单向最小权限降级批准落库及握手范围锁定

- **WHEN** 本机管理授权针对申请角色为 `Client` 的在线待审配对请求分别以 `grantedRole = None`、`grantedRole = Some(Client)` 及 `grantedRole = Some(Notifier)` 执行批准裁决，随后对端轮询 `poll_pairing` 并使用对应 P-256 设备私钥签发 ES256 断言通过 Direct TLS 1.3 WSS 发起远程握手及会话读写指令时
- **THEN** `grantedRole = None` 与 `Some(Client)` MUST 按原角色 `Client` 签名落库；`Client -> Notifier` 降级批准 MUST 将实际授予的 `Notifier` 角色经节点密钥签名写入持久化 `paired_devices` 表并在 `approvedDevice.role` 回显 `Notifier`、触发 `WatchTopic::PairedDevices` 广播更新、以及使对端 `poll_pairing` 返回 `status = Approved` 与 `role = Notifier`；该降级设备跨重启恢复后与在线连接时自报 `RemoteSessionClient` MUST 被拒，以 `RemoteNotifierRelay` 握手获得的 `WelcomeFrame.grantedScope` MUST 严格锁定为 `RemoteNotifier`，且调用任何会话读写指令 MUST 一律返回 `Unauthorized`

#### Scenario: 拦截 Notifier 向 Client 越权提级、Unknown 与拒绝附带非法角色及 CLI 交互降级红线

- **WHEN** 本机管理授权针对申请角色为 `Notifier` 的待审请求传入 `grantedRole = Some(Client)`、针对任意请求传入 `grantedRole = Some(Unknown)`、在 `approve = false` 拒绝裁决时携带非空 `grantedRole`、非本机管理权限（`RemoteClient` / `RemoteNotifier`）尝试调用 `pairing_request_decide`，或经由 `auri device approve --request-id <ID> [--role <client|notifier>]` 发起在线审批（涵盖非交互式终端、非法 `--role` 参数、越权提级尝试与真实交互式终端精确输入 `APPROVE`）时
- **THEN** `Notifier -> Client` 越权提级、`Unknown` 角色及 `approve = false` 附带非空 `grantedRole` MUST 一律失败关闭并返回 `InvalidRequest`，持久化与内存信任账本保持零改动且合法待审请求仍保留于待审队列中可被后续正常裁决；非本机管理权限调用 MUST 返回 `Unauthorized`；CLI 在线降级模式 MUST 拒绝非交互终端、拒绝非法 `--role` 或越权提级，并在终端清晰回显申请角色与实际授予角色后经人工精确键入 `APPROVE` 完成降级授权；全部日志与公开错误文本 MUST 零泄露 `pairingToken`、`pollToken` 或紧凑 JWS
