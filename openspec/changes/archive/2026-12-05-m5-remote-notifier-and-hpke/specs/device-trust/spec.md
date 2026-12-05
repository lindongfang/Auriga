# Spec Delta

## ADDED Requirements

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
