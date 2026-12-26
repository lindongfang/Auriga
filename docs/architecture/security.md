# 安全与威胁模型

本文定义 Auriga 的信任边界、核心威胁路径、纵深防御措施及已知局限。总体结构见 [总体系统架构](overview.md)，模块隔离见 [后端模块职责](backend/overview.md)，平台原语见 [三平台原语与宿主生命周期](backend/platform.md)，公开协议见 [客户端协议](protocol.md)，桌面前端安全见 [前端模块与样式架构](frontend/overview.md)。

## 1. 信任假设与资产保护目标

- **保护资产**：本机文件系统与命令执行权限（经严格权限审批门控）、节点身份私钥与桌面设备私钥、`control.db` 中的信任账本与审批裁决、会话提示词与工具输出等敏感正文。
- **核心信任假设**：
  1. **同用户进程不是操作系统硬隔离边界**：受管 Harness（Codex、Pi 等）以当前系统用户身份运行，具备读写用户目录与发起本机连接的系统权限；提示词注入可诱导 Harness 尝试越权操作。安全目标是**确保 Auriga 的任何正规入口都不会让受管 Harness 自我放行，且绕行篡改必须付出高昂成本并留下审计证据**。
  2. **网络路径不可信**：局域网、端口转发或 Tailscale / VPN 仅提供传输可达性，绝不替代 TLS SPKI 公钥指纹固定与应用层设备签名核验（[ADR-0009](decisions.md)）。
  3. **推送中继半可信**：外部推送中继（`RemoteNotifier`）可用于投递提醒，但不得获知任何会话内容、设备清单或未产生提醒时的用户活跃节拍。
  4. **Harness 输出完全不可信**：模型正文、工具参数与输出、文件路径、Diff 及未知 ACP 扩展字段一律视为潜在恶意输入。

## 2. 本机受管 Harness 自我授权防御（纵深防线）

针对“受管 Harness 在等待权限审批时尝试自行批准或接管控制权”的威胁，系统实施以下纵深防御（[ADR-0004](decisions.md)、[ADR-0005](decisions.md)，单独任何一项都不是充分条件）：

| 攻击路径 | 防御措施 |
|---|---|
| 调用 `auri` CLI 审批命令 | `auri` CLI 仅保留管理与应急职责，物理不含会话读写与权限审批命令；本机权限拆分为 `LocalOwner`（仅桌面工作台）与 `LocalAdmin`（CLI 等，物理不持有会话读写令牌） |
| 直接连接本机 Owner 通道冒充桌面发审批指令 | 通过[系统原语](backend/platform.md#1-三平台系统原语矩阵)核实对端身份并拒绝受管 Harness 进程树。授予 `LocalOwner` 前核验桌面程序的安装映像路径与代码签名，未通过核验的同用户连接最多授予 `LocalAdmin` |
| 在伪终端调用 CLI 配对新设备、开启远程或恢复篡改备份 | CLI 高风险管理命令（设备配对审批、开启远程网关、恢复备份）强制要求交互式终端真人确认并回显设备指纹，非交互环境直接拒绝 |
| 窃取本机桌面设备私钥，连往远程节点审批（[ADR-0006](decisions.md)） | 节点身份密钥与桌面设备私钥优先存入系统安全硬件（Windows TPM / CNG、macOS Secure Enclave）并标记不可导出；无安全硬件环境显式降级并在界面持续标记 |
| 枚举本机通道地址 | 拉起 Harness 时执行显式 `stdio` 句柄白名单，并清除指向本机 Owner 通道的环境变量 |
| Windows 批处理、脚本注入或路径逃逸 | 禁止经 Shell 启动脚本。仅允许按[平台解析约束](backend/platform.md#1-三平台系统原语矩阵)在每次启动前静态核验标准 npm `.cmd` 入口，验证通过后直启原生 `node.exe`。非标准入口或越界路径一律拒绝 |
| 直接篡改用户目录下的 `control.db` 注入受信任设备 | 宿主运行期独占打开 `control.db`；信任账本记录以节点密钥签名并在启动时验签，签名失效记录一律作废并向用户告警；跨机或原安全硬件私钥丢失后恢复备份时自动换新节点身份并清空旧远程配对表（[ADR-0016](decisions.md)） |
| 越权绕行后隐匿痕迹 | 每次审批裁决在 `control.db` 最小审计中记录来源（连接通道、本机对端程序或远程设备标识），不含敏感正文 |

## 3. 远程准入、编译期能力隔离与中继隐私

持久命令在查重前检查当前连接和命令权限。远端主体以信任账本的设备标识、角色及公钥摘要绑定，公钥摘要与参数摘要分开比较，不参与唯一键。重配后仅同主体且当前仍有权限时可获得旧结果。在途等待者和待补写审批适用同样限制。

- **编译期防伪造能力令牌与连接授权**：`ClientReadToken`、`SessionWriteToken`、`LocalOwnerToken`、`LocalAdminToken`、`NotifierWatchToken` 与 `ConnectionGrant` 仅能由 `auriga-node` 内部控制面 的 `domain::trust` 内部签发（`pub(in crate::domain::trust)` 且令牌禁止 `Clone` / `Copy`，由 `compile_fail` 测试与内部目录单向导入门禁守护，见 [ADR-0018](decisions.md)）。
- **信任账本唯一准入与主动踢出**：`TrustGate` 是唯一准入入口，远程权限范围完全取决于配对登记角色，`Hello.clientKind` 仅作交叉校验（[ADR-0001](decisions.md)）；线上未知枚举值对安全相关分支一律失败关闭（[ADR-0007](decisions.md)）。设备撤销或重新配对推进认证代际，经连接注册表主动下发 `Goodbye` 断开长订阅，并以每请求 `is_grant_current` 复核兜底（[ADR-0011](decisions.md)）。
- **上行协议资源耗尽防护**：控制通道强制执行单帧字节硬上限（阻断超长帧头诱导 OOM）、未完成握手超时（阻断慢速占坑）与单连接并发订阅/在途命令上限（[ADR-0011](decisions.md)）。
- **远程传输隔离**。Node 内部 `transport::remote` 仅导入工作区协议包，通过窄接口转交准入、附件和配对，不能持有完整应用、令牌构造器或数据库。分层检查覆盖两入口和生产特性树。
- **推送中继隔离与侧信道消除**：`ConnectionGrant::RemoteNotifier` 结构上不含会话读令牌，仅能订阅自身管辖作用域内的 `pushTargetId` 信封；内层摘要不含任何正文，定长填充并使用绑定 `(nodeId, pushTargetId, revision, urgency)` AAD 的 RFC 9180 HPKE 端到端加密；无需提醒时静默抑制不下发网络帧。

## 4. 桌面 WebView 与敏感数据防泄漏

- **WebView 隔离**。不可信内容使用[受控渲染](frontend/coding.md#内容安全)。严格 CSP 禁止外部脚本、内联脚本、动态求值和外部 `connect-src`，禁止主窗口导航到外部地址。仅向本地主窗口开放明确授权的通信与管控命令，不开放通用文件或 Shell 权限。远程连接由桌面 Rust 侧建立。
- **资源隔离**。`auriga-blob` 精确校验主窗口 `Origin`，固定返回 `Cache-Control: no-store`、`X-Content-Type-Options: nosniff` 和 `Cross-Origin-Resource-Policy: same-site`。非安全位图降级为 `text/plain` 或 `application/octet-stream`，阻断 SVG 和 HTML 执行。
- **系统剪贴板**　按 [ADR-0049](decisions.md#adr-0049-windows-主窗口剪贴板只写权限) 仅允许 Windows 前台主窗口响应用户显式复制。前台状态本身不能证明用户意图。浏览、恢复、订阅和后台事件不得触发写入。禁止通过本命令读取旧内容、向节点转发或把原文写入日志。
- **全链路脱敏与运行时附件隔离**：私钥、签名断言、能力令牌与配对码使用脱敏包装类型，默认日志、公开错误、审计记录与测试快照严禁包含提示词、工具参数/输出或文件路径；远程查询 `harness_config_list` 强制抹除宿主机本地物理路径与 `customArgs`（`Debug` 仅记 `custom_args_len`）；Codex 大图 `localImage` 的独立临时副本在写入和交付后均由启动 Auriga 的本机用户私有读写，Unix 模式为 `0600`，驱动修改不回写正本。副本受 `host.lock` 隔离，宿主启动持锁清扫孤儿且严禁跟随符号链接（见[运行时附件](backend/overview.md#运行时附件)与[日志脱敏](operations.md#22-脱敏)）。

## 5. 已知局限与可选加固边界

1. **同用户恶意程序边界**：基于 PID 的进程树核对在 Unix 上存在极端竞态或脱离进程组的可能；Unix 文件锁为建议性锁；桌面未启用代码签名前，同用户进程理论上可替换或调试桌面二进制。本模型防范顺手越权与提示词注入诱导的越权，不宣称抵御专门针对 Auriga 宿主的同用户恶意软件。
2. **无安全硬件降级**：Linux 无桌面密钥环而显式启用 `0600` 密钥文件降级，或设备缺乏 TPM / Secure Enclave 时，密钥防导出与账本离线防篡改能力将退化为操作系统文件权限保护。
3. **可选内核级沙箱边界**：将受管 Harness 置于独立系统用户或操作系统沙箱（Windows AppContainer、macOS Seatbelt、Linux bubblewrap / userns）可建立内核级硬隔离，但会改变工作区文件读写授权体验，作为可选加固方向保留。

## 节点合包后的隔离目标

[分层检查](../../crates/node/tests/node_layer_rules.rs) 从节点库和命令两入口的模块声明追踪源码，检查 Rust 路径、导入与重导出原目标、生产依赖及授权构造器。仅显式 `cfg(test)` 单测模块等排除在生产扫描之外，`test-support` 仍受检查。运行 `cargo test --locked -p auriga-node --test node_layer_rules --test workspace_dependency_rules` 并运行 `cargo test --locked -p auriga-node --features test-support --doc` 检查文档编译反例。

语法树不能证明宏展开后的路径、类型推断、跨模块间接别名、动态回调或包装函数传递的实际能力。独立组件保留包级编译隔离，合入部分结合接口审查。[摘要解密辅助](../../crates/node/tests/support/digest_receiver.rs)仅在单测和集成测试中编译。生产代码只保留推送公钥校验及摘要加密。证书和私钥由宿主适配器打开，传输仅接收读取器。

[节点合包](decisions.md#adr-0042-统一节点服务与入站传输)改变了编译期依赖检查的粒度。按[整合顺序](../plans/backend-refactor/overview.md#三个模块的整合顺序)逐项验证替代检查。以[模块准入表](dependencies.md#节点整合后的模块准入)确定生产依赖的可用位置，测试特性单独核对。

- 远程传输只取得受限的身份签名、控制通道、附件与配对接口。不得取得完整应用、信任闸门、平台密钥、数据库、驱动或任意文件访问能力。
- 仅 `domain::trust` 签发连接授权与能力令牌，构造器可见性保持 `pub(in crate::domain::trust)` 或更窄。不得通过重导出、别名或回调向传输层暴露内部对象。
- 按[依赖准入](dependencies.md)，Node 仅可在测试中直接依赖 `rusqlite`。两个存储包不得直接或间接依赖对方或 Node。包级检查无法限制 Node 内部调用，因此还须验证业务层只经端口读写，传输层无法取得存储实现。具体存储接口仅供装配、适配与受限维护入口使用，禁止重导出底层数据库连接。
