# Spec Delta

## ADDED Requirements

### Requirement: 推送绑定脱敏展示、HPKE 日志脱敏与无头端到端加密提醒闭环

`auri device list`（含人类可读文本与 `--json` 输出）MUST 脱敏展示已配对客户端的推送绑定就绪状态及受管目标计数摘要，绝不暴露原始 HPKE 公钥或可关联真实设备身份的敏感路由细节；宿主结构化脱敏工具 `redact_sensitive_text` MUST 覆盖 `hpkePublicKeyB64` 等新增密钥/公钥键名模式；装配真实控制存储、签名信任账本、Direct TLS 1.3 远程网关与多客户端连接的无头宿主 MUST 端到端支持真实 `RemoteClient` 绑定登记、双 `RemoteNotifier` 作用域隔离接收、桌面工作台（`LocalOwner`）抢批引发 `alert -> silent` 状态跃迁、客户端/中继撤销即时停发断连及全目录日志脱敏零泄漏。

#### Scenario: `auri device list` 脱敏展示与无头多端 HPKE 摘要全链路验收

- **WHEN** 启动装配真实存储、密钥保管与 Direct TLS 1.3 远程网关的无头宿主，分别通过 `RemoteClient` 注册 HPKE 推送目标、由两台 `RemoteNotifier` 订阅 `WatchTopic::AttentionDigest`、经 `LocalOwner` 与 `RemoteClient` 触发待决审批并由桌面端抢批关闭、随后撤销设备与执行跨机恢复，并运行 `auri device list --json` 及扫描全目录轮转日志与诊断输出时
- **THEN** `auri device list` MUST 准确输出脱敏绑定标记与计数而不含原始 HPKE 公钥或敏感凭据；目标中继 MUST 收到 `alert` 与随后的 `silent` 定长 HPKE 密文并可由真实客户端私钥解密核验；非目标中继与无关流式增量期间零帧下发；全目录日志、诊断与错误输出 MUST 零泄漏 HPKE 公钥/私钥及提示词正文
