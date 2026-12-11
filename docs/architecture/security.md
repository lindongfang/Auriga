# 安全与威胁模型

本文定义 Auriga 的信任边界、核心威胁路径、纵深防御措施及已知局限。总体结构见 [总体系统架构](overview.md)，模块隔离见 [后端模块职责](modules.md)，平台原语见 [三平台原语与宿主生命周期](platform.md)，公开协议见 [客户端协议](protocol.md)，桌面前端安全见 [前端模块与样式架构](frontend.md)；各项防御措施的分阶段落地节奏见 [演进路线图](../roadmap.md)。

## 1. 信任假设与资产保护目标

- **保护资产**：本机文件系统与命令执行权限（经严格权限审批门控）、节点身份私钥与桌面设备私钥、`control.db` 中的信任账本与审批裁决、会话提示词与工具输出等敏感正文。
- **核心信任假设**：
  1. **同用户进程不是操作系统硬隔离边界**：受管 Harness（Codex、Pi 等）以当前系统用户身份运行，具备读写用户目录与发起本机连接的系统权限；提示词注入可诱导 Harness 尝试越权操作。安全目标是**确保 Auriga 的任何正规入口都不会让受管 Harness 自我放行，且绕行篡改必须付出高昂成本并留下审计证据**。
  2. **网络路径不可信**：局域网、端口转发或 Tailscale / VPN 仅提供传输可达性，绝不替代 TLS SPKI 公钥指纹固定与应用层设备签名核验（[ADR-0009](decisions.md)）。
  3. **推送中继半可信**：外部推送中继（`RemoteNotifier`）可用于投递提醒，但不得获知任何会话内容、设备清单或未产生提醒时的用户活跃节拍。
  4. **Harness 输出完全不可信**：模型正文、工具参数与输出、文件路径、Diff 及未知 ACP 扩展字段一律视为潜在恶意输入。

## 2. 本机受管 Harness 自我授权防御（纵深防线）

针对“受管 Harness 在等待权限审批时尝试自行批准或接管控制权”的威胁，系统实施以下七道纵深防御（[ADR-0004](decisions.md)、[ADR-0005](decisions.md)，单独任何一项都不是充分条件）：

| 攻击路径 | 防御措施 |
|---|---|
| 调用 `auri` CLI 审批命令 | `auri` CLI 仅保留管理与应急职责，物理不含会话读写与权限审批命令；本机权限拆分为 `LocalOwner`（仅桌面工作台）与 `LocalAdmin`（CLI 等，物理不持有会话读写令牌） |
| 直接连接本机 Owner 通道冒充桌面发审批指令 | ① **拒绝受管进程树**：查询对端进程标识（Windows `GetNamedPipeClientProcessId` + `IsProcessInJob`、Linux `SO_PEERCRED`、macOS `LOCAL_PEERPID`），属于受管 Harness 进程树则直接拒绝；<br/>② **桌面程序核验**：经本机通道授予 `LocalOwner` 前核验对端可执行程序身份（安装映像路径与代码签名），未通过核验的同用户连接最多授予 `LocalAdmin` |
| 在伪终端调用 CLI 配对新设备、开启远程或恢复篡改备份 | CLI 高风险管理命令（设备配对审批、开启远程网关、恢复备份）强制要求交互式终端真人确认并回显设备指纹，非交互环境直接拒绝 |
| 窃取本机桌面设备私钥，连往远程节点审批（[ADR-0006](decisions.md)） | 节点身份密钥与桌面设备私钥优先存入系统安全硬件（Windows TPM / CNG、macOS Secure Enclave）并标记不可导出；无安全硬件环境显式降级并在界面持续标记 |
| 枚举本机通道地址 | 拉起 Harness 时执行显式 `stdio` 句柄白名单，并清除指向本机 Owner 通道的环境变量 |
| Windows 批处理 / 脚本注入或路径逃逸 | 严禁经 `cmd.exe` 或 PowerShell 拉起任何脚本；仅允许在无原生 `.exe`/`.com` 或显式指向 `.cmd` 时通过受限白名单静态解析器解析标准 npm `.cmd` shim（`<= 4 KiB`、拦截引号/尾点/NTFS ADS/控制字符/Shell 元字符/环境变量二次展开/UNC 前缀/危险 Node 标志、双端物理 `canonicalize` 强制校验 `.js`/`.mjs`/`.cjs` 入口位于受控包目录边界内），每次启动前重新静态解析并无 Shell 直启原生 `node.exe`，一切 `.bat`/`.ps1`/`#!/bin/sh` 及非标准 `.cmd` 一律 Fail-Close 拦截 |
| 直接篡改用户目录下的 `control.db` 注入受信任设备 | 宿主运行期独占打开 `control.db`；信任账本记录以节点密钥签名并在启动时验签，签名失效记录一律作废并向用户告警；跨机或原安全硬件私钥丢失后恢复备份时自动换新节点身份并清空旧远程配对表（[ADR-0016](decisions.md)） |
| 越权绕行后隐匿痕迹 | 每次审批裁决在 `control.db` 最小审计中记录来源（连接通道、本机对端程序或远程设备标识），不含敏感正文 |

## 3. 远程准入、编译期能力隔离与中继隐私

- **编译期防伪造能力令牌与连接授权**：`ClientReadToken`、`SessionWriteToken`、`LocalOwnerToken`、`LocalAdminToken`、`NotifierWatchToken` 与 `ConnectionGrant` 仅能由 `auriga-control-plane` 的 `domain::trust` 内部签发（`pub(in crate::domain::trust)` 且令牌禁止 `Clone` / `Copy`，由 `compile_fail` 测试与内部目录单向导入门禁守护，见 [ADR-0018](decisions.md)）。
- **信任账本唯一准入与主动踢出**：`TrustGate` 是唯一准入入口，远程权限范围完全取决于配对登记角色，`Hello.clientKind` 仅作交叉校验（[ADR-0001](decisions.md)）；线上未知枚举值对安全相关分支一律失败关闭（[ADR-0007](decisions.md)）。设备撤销或重新配对推进认证代际，经连接注册表主动下发 `Goodbye` 断开长订阅，并以每请求 `is_grant_current` 复核兜底（[ADR-0011](decisions.md)）。
- **上行协议资源耗尽防护**：控制通道强制执行单帧字节硬上限（阻断超长帧头诱导 OOM）、未完成握手超时（阻断慢速占坑）与单连接并发订阅/在途命令上限（[ADR-0011](decisions.md)）。
- **远程网关依赖图物理隔离**：`auriga-remote-gateway` 在 Cargo 依赖图上仅允许依赖 `auriga-contract`（由 `cargo metadata` 门禁守护），物理无法触碰控制面令牌或数据库句柄。
- **推送中继隔离与侧信道消除**：`ConnectionGrant::RemoteNotifier` 结构上不含会话读令牌，仅能订阅自身管辖作用域内的 `pushTargetId` 信封；内层摘要不含任何正文，定长填充并使用绑定 `(nodeId, pushTargetId, revision, urgency)` AAD 的 RFC 9180 HPKE 端到端加密；无需提醒时静默抑制不下发网络帧。

## 4. 桌面 WebView 与敏感数据防泄漏

- **WebView 强隔离**：严禁使用 `innerHTML` 渲染任何不可信内容（源码扫描与 ESLint 双重阻断）；严格 CSP 禁止外部脚本与外部 `connect-src`（远程节点连接一律由 Tauri Rust 侧发起）；`auriga-blob` 强制精确校验主窗口 `Origin` 并固定返回 `nosniff` 等安全头，非安全位图一律降级为纯文本或二进制流（详见 [前端模块与样式架构](frontend.md)）。
- **全链路脱敏与运行时附件隔离**：私钥、签名断言、能力令牌与配对码使用脱敏包装类型，默认日志、公开错误、审计记录与测试快照严禁包含提示词、工具参数/输出或文件路径；远程查询 `harness_config_list` 强制抹除宿主机本地物理路径与 `customArgs`（`Debug` 仅记 `custom_args_len`）；Codex 大图 `localImage` 临时只读副本隔离于受 `host.lock` 独占保护的 `<data_dir>/runtime/codex-attachments/` 并按回合延迟 `30s` 清理，宿主启动持锁清扫孤儿残渣且严禁跟随符号链接（详见 [运行与质量基线](operations.md)）。

## 5. 已知局限与可选加固边界

1. **同用户恶意程序边界**：基于 PID 的进程树核对在 Unix 上存在极端竞态或脱离进程组的可能；Unix 文件锁为建议性锁；桌面未启用代码签名前，同用户进程理论上可替换或调试桌面二进制。本模型防范顺手越权与提示词注入诱导的越权，不宣称抵御专门针对 Auriga 宿主的同用户恶意软件。
2. **无安全硬件降级**：Linux 无桌面密钥环而显式启用 `0600` 密钥文件降级，或设备缺乏 TPM / Secure Enclave 时，密钥防导出与账本离线防篡改能力将退化为操作系统文件权限保护。
3. **可选内核级沙箱边界**：将受管 Harness 置于独立系统用户或操作系统沙箱（Windows AppContainer、macOS Seatbelt、Linux bubblewrap / userns）可建立内核级硬隔离，但会改变工作区文件读写授权体验，作为可选加固方向保留。
