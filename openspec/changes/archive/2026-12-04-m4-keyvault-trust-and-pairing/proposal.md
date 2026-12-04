# Proposal

## Why

Milestone 3 交付后，Auriga 远程准入仍保持 `RejectAllDeviceSignatures` 失败关闭，节点身份仅靠 `node_key.anchor` 文件锚点占位、信任账本尚未持久化到 `control.db` 且缺少 `p256` 设备签名验签与 `auri device` 管理命令。现在推进 Milestone 4 第一个纵向切片，建立跨三平台的节点/设备密钥保管、带签名的持久化信任账本、`p256` ES256 设备断言验签与设备配对治理基座，为后续 M4-2 远程 TLS/WSS 网关与 M4-3 桌面多节点接入扫清身份与信任前置。

## Success Criteria

- **SC1（三平台密钥保管、指纹派生与内存清零）**：在 `auriga-platform` 落地节点与设备 P-256 密钥保管原语：Windows 优先探测 CNG TPM 不可导出密钥并支持当前用户 DPAPI（`CRYPTPROTECT_UI_FORBIDDEN`，按 `--data-dir` 隔离存储）回退；macOS 优先 Keychain / Secure Enclave 不可导出并支持标准 Keychain（含测试隔离）回退；Linux 通过无 Shell 绝对路径探测 `secret-tool`（经 `stdin` 传密）接入 Secret Service，无桌面密钥环时**默认拒绝启动**，仅显式启用严格属主/非符号链接/`0600` 密钥文件时降级放行并持续上报降级标记。基于 P-256 SPKI DER 公钥确定性派生权威 `nodeId` 与 SHA-256 指纹，私钥缓存经 `zeroize` 自动清零。
- **SC2（带签名持久化信任账本与离线篡改防护）**：`control.db` 持久化信任账本（`paired_devices`）与 `TrustGate` 打通；每次配对、重配对与撤销均同事务落库并使用节点密钥对带域分离前缀与大端长度定界的规范化载荷签署 ES256 `record_signature`；宿主启动加载时逐行验签，签名失效或缺失的记录一律作废拒绝载入可信表，并累加篡改计数在状态与诊断中持续告警（不静默吞错、不毁灭证据）。
- **SC3（P-256 ES256 远程断言验签与零网络暴露保持）**：`P256DeviceSignatureVerifier` 落地并接入 `TrustGate`，按已定案的 `1A` 方案核验紧凑型 ES256 JWS（强制 `alg == "ES256"`、`iss == deviceId`、`aud == expectedNodeId`、目标证书 SPKI 绑定、±60s 时间窗与服务端有界 `(deviceId, jti)` 滑窗防重放）；保持 `pub(in crate::domain::trust)` 全部编译期防伪造边界，且本变更仍不绑定任何外部网络端口。
- **SC4（协议契约扩展与前端内核同步）**：`auriga-contract` 新增 `device_list`、`device_approve`、`device_revoke` 三类强类型宿主管控指令与 `WatchTopic::PairedDevices` 状态快照，扩展 `HostStatusSnapshot` 与 `HostDoctorSummary` 携带密钥保护级别、节点指纹与信任账本篡改计数（全部向后兼容缺省反序列化），为 `DeviceAssertion` 实施脱敏 `Debug` 包装，同步更新 `contract.ts` 与 `@auriga/contract-client` 强类型映射及样本回归测试。
- **SC5（`auri device` 管理命令、强制终端确认与撤销主动断连）**：交付 `auri device list [--json] | approve | revoke`；`auri device approve` 强制要求真实交互式终端（`stdin.is_terminal()`）回显设备公钥 SHA-256 指纹并要求人工精确确认（物理不提供 `--yes`/`--force` 跳过参数，非交互直接拒绝）；设备重配对或撤销在原子落库后推进认证代际并经 `AuthInvalidationEvent` 主动向活跃连接下发 `Goodbye` 断连。
- **SC6（备份恢复衔接、诊断观测与全链路脱敏）**：`auri backup restore` 使用真实节点密钥保管指纹替代占位 `node_key.anchor` 判定同机（保留原 `nodeId` 与有效 `paired_devices`）或跨机/丢密钥（生成全新节点密钥与 `nodeId` 并清空旧 `paired_devices`）；`auri doctor` 汇总密钥保护级别、降级标记与篡改告警；轮转日志、错误与诊断输出严禁出现私钥、签名断言原文或正文字段。
- **SC7（供应链与工作区依赖隔离）**：仅引入符合 `docs/dependencies.md` 与 `deny.toml` 宽松开源许可的密码学与编码依赖，零新增多版本冲突、零传染性许可、`auriga-platform` 保持零 `tokio`/`rusqlite`/`tracing` 传递依赖、`auriga-remote-gateway` 传递闭包仍严格仅含 `auriga-contract`。

## What Changes

- 新增 `device-trust` 长期能力规格，定义带签名持久化信任账本、离线篡改作废告警、`p256` ES256 断言验签与防重放、设备管理准入隔离及撤销/重配对主动 `Goodbye` 断连。
- 扩展 `host-platform`：新增三平台节点与设备 P-256 密钥保管、基于 SPKI 公钥确定性派生 `nodeId` 与 SHA-256 指纹、Linux 无密钥环默认拒启与显式 `0600` 文件降级严格校验及 `zeroize` 内存清零。
- 扩展 `client-protocol`：新增 `device_list`、`device_approve`、`device_revoke` 指令与 `WatchTopic::PairedDevices` 快照、密钥保护级别安全枚举（含 `Unknown` 兜底）、`HostStatusSnapshot` / `HostDoctorSummary` 可选兼容诊断字段、`DeviceAssertion` 脱敏包装，并同步导出 TypeScript 契约。
- 扩展 `control-store`：在 `ControlStore` 与 `InMemoryControlStore` / `SqliteControlStore` 补齐 `paired_devices` 事务读写、递增代际重配对、撤销与签名载荷存取接口。
- 扩展 `host-daemon`：交付 `auri device list | approve | revoke` CLI、将 `HeadlessHost` 接入真实节点密钥保管与 `P256DeviceSignatureVerifier`、扩展 `auri doctor` 密钥/篡改诊断并衔接 `auri backup restore` 同机/跨机身份密钥语义。
- 本变更仍维持 `auriga-remote-gateway` 处于 `LocalOnlyDisabled` 状态，不开启任何外部网络端口（在线 TLS/WSS/配对提交端点留待 M4-2，桌面多节点 UI 与纯远程模式留待 M4-3）。

## Capabilities

### New Capabilities

- `device-trust`: 持久化带签名信任账本、`p256` ES256 远程设备断言验签与防重放、设备配对审批/重配对/撤销主动断连及离线篡改告警能力。

### Modified Capabilities

- `host-platform`: 新增三平台节点与设备 P-256 密钥保管原语、密钥保护级别判定、确定性指纹/`nodeId` 派生与 Linux 显式 `0600` 降级保护。
- `client-protocol`: 新增设备管理强类型指令、`WatchTopic::PairedDevices` 快照、密钥保护与账本告警状态扩展及脱敏断言模型。
- `control-store`: 新增信任账本（`paired_devices`）持久事务读写、重配对/撤销与签名字段存取端口。
- `host-daemon`: 新增 `auri device` 管理命令行（含强交互终端指纹确认）、真实密钥保管接入、`auri doctor` 密钥/篡改诊断及 `auri backup restore` 密钥保管衔接。

## Impact

- **Rust 工作区**：修改 `Cargo.toml`、`Cargo.lock`（按需对齐 `deny.toml`）、`crates/platform`、`crates/contract`、`crates/control-plane`、`crates/host`；`auriga-remote-gateway` 保持不变以维持最小暴露面与零新增传递依赖。
- **前端工作区**：重新生成 `clients/packages/contract-client/src/generated/contract.ts`，同步更新 `clients/packages/contract-client/src/index.ts` 与 `transport.ts` 中的命令和 `Watch` 主题类型映射测试。
- **文档与规范**：本变更实施收尾阶段将在 `docs/architecture/decisions.md` 登记 ADR-0020（远程认证 ES256 JWS 与配对交互机制）并同步更新 `docs/dependencies.md` 与 `docs/roadmap.md`；归档时合并更新 `openspec/specs/` 与 `testing/suites/`。
- **跨里程碑依赖**：M4-1 为 M4-2（`m4-remote-gateway-and-tls`）提供节点身份密钥、可验签信任账本与 ES256 JWS 验签器；为 M4-3（`m4-desktop-multinode-and-remote-mode`）提供桌面设备密钥保管与控制面设备管理契约。

## Exploration

- **用户已确认前置方案**：
  - **1A（远程首帧 `Hello` 认证机制）**：采纳单程 SPKI + `nodeId` 绑定 + 短期时间窗（±60s）+ 有界 `(deviceId, jti)` 滑窗防重放 ES256 JWS，与未来 `/api/access/v1/blobs` 共用同一认证与验签机制。
  - **2A（远程设备配对交互流程）**：整体采纳短期一次性 `pairingToken` 在线提交待审 + 本机指纹确认（兼顾离线命令应急兜底）。本变更（M4-1）先落地离线/本机端信任账本、`p256` 验签、设备管理指令与 `auri device` 强制交互审批（零网络暴露面）；在线配对提交端点随 M4-2 远程网关一并落地。
  - **OpenSpec 创建节奏**：先创建并推进第一个活跃变更 `m4-keyvault-trust-and-pairing`（M4-1），不预建冻结变更。
- **未决项隔离**：桌面工作台首次启动默认模式（混合 vs 首次引导二选一）属于 M4-3 范围，本变更不预先定案或假定。
- **术语表复核**：核对 `docs/glossary.md`（`SessionActor`、`TimelineEventStamp`、`transcript.db`、`CapabilityToken`、`Command / Watch / CursorStream`、`Hot-Swappable Remote Gateway`、`AttentionDigest`），核心概念均与本变更一致，无需新增或修改既有术语定义。
- **ADR 计划**：待本变更实施落地阶段（`WP5`）在 `docs/architecture/decisions.md` 正式登记 `ADR-0020`，固化已确认的 `1A`（ES256 JWS 远程认证）与 `2A`（短期配对窗口 + 本机指纹确认）架构决策。
