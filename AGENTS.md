# AGENTS.md

本文件适用于整个 **Auriga**（CLI 命令：`auri`）仓库，规定编码 Agent 的工作方式。项目介绍、当前工作区状态和开发命令见 [README.md](README.md)；产品行为和技术决策以对应设计、规格为准，本文件不重复定义。

## 1. 回复与沟通

- 默认用通俗易懂的中文，先结论后理由；简单问题简答，复杂问题先给摘要，再按需展开。
- 首次出现的术语就地解释，不堆砌缩写。引用文档或代码时说明其对当前问题的实际影响。
- 分点说明并明确取舍。不确定就说明，不能把猜测、建议或用户沉默写成已确认。
- 表达可以简化，协议、安全和技术语义不能失真。
- 汇报区分已完成、已验证和未验证，不把计划、空骨架、检查启动或模拟结果当成已交付的产品能力。

## 2. 开始工作与设计依据

- 修改前检查 Git 状态、实际文件、相关代码和测试，识别并保护用户尚未提交的修改。
- 架构与设计权威按专题查阅：[Auriga 总体系统架构](docs/architecture/overview.md)（及其导航的 [后端模块职责](docs/architecture/modules.md)、[Harness 管控原则](docs/architecture/harness.md)、[前端模块与样式架构](docs/architecture/frontend.md)、[平台与生命周期](docs/architecture/platform.md)、[客户端协议](docs/architecture/protocol.md)、[安全与威胁模型](docs/architecture/security.md)、[运行与质量基线](docs/architecture/operations.md)、[架构决策记录](docs/architecture/decisions.md)（新的架构级决策先在此登记））、[技术选型与依赖合规](docs/dependencies.md)、[演进路线图](docs/roadmap.md) 与 [领域术语表](docs/glossary.md)。已在新架构闭环落地的产品规则以 `openspec/specs/` 长期规格（随变更归档建立）及活动变更的增量规格为唯一权威，不能假设规划设计或 `v2` 存量能力已在 `main` 完成迁移。
- 用户已明确确认的任务要求优先。文档之间出现冲突时，先查明各自负责的范围和明确的取代关系；无法判断时指出具体冲突，不自行混合两种语义。
- 产品行为、安全边界或数据权威需要改变时，明确说明影响并请求确认。已获授权范围内的实现细节自主决定，不反复请求许可。
- 从 `v2` 分支或外部来源迁入/复用代码时，必须按当前跨平台（Windows / macOS / Linux）目标架构审查模块边界、事务归属、平台抽象、依赖、安全与测试，不得将旧 Windows 单包强耦合、异步查库路由竞态或内置同源网页假设原样带入。

## 3. 实现与安全

- 编码前补齐任务所需的设计与验收依据；产品规则放在对应设计或规格中，不在 README、本文件和代码注释中维护重复的权威定义。
- 严格遵守 [workspace_dependency_rules.rs](crates/host/tests/workspace_dependency_rules.rs) 守护的工作区单向依赖门禁与 [后端模块职责](docs/architecture/modules.md) 的模块/存储隔离边界（目录保持 `crates/<短名>`、包名统一冠以 `auriga-*` 前缀，前端包名统一为 `@auriga/*`，见 [ADR-0018](docs/architecture/decisions.md)；双轨数据库物理分置且仅驻留宿主本地、远程端零会话落库、`auriga-remote-gateway` 传递闭包仅依赖 `auriga-contract`、三平台系统调用与下行驱动隔离按路线图收口，禁止新增反向或跨层耦合）。
- 严格维护控制面准入与会话串行安全边界（详见 [安全与威胁模型](docs/architecture/security.md) 与 [客户端协议](docs/architecture/protocol.md)）：所有客户端通道统一经 `auriga-control-plane` 的 `ingress` 入口完成首帧 `Hello` 握手；能力令牌与连接授权（`ConnectionGrant`）严格限定仅由 `domain::trust` 子模块签发（`pub(in crate::domain::trust)`，不得绕过 `TrustGate`、缩小编译期防伪造边界或违反内部单向目录门禁），远程权限范围只取自信任账本登记而不取自客户端自报；主子会话树共享唯一 `SessionActor` 串行定序与裁决。
- 严格遵守 [Harness 管控原则](docs/architecture/harness.md)（[ADR-0028](docs/architecture/decisions.md)）的六大核心理念、五条 Vibe Coding 防跑偏原则与 [harness_governance_rules.rs](crates/host/tests/harness_governance_rules.rs) 守护的 CI 静态硬护栏：零干预原生流程、保护 Harness 与模型 Prompt Cache、物理分离观测态（Observed）与显式覆写态（Override）确保常规建会话与 `turn/start` 零覆写（未改项一律 `null`/省略，恢复不回环）、严禁私加非入口 CLI 参数或暗改环境、能力与模型列表坚持按需无副作用单飞前置探测并缓存（零冷启动拉起风暴、严禁静态假模型名单与暗中滑轨）、长静默只发内存态软提示不强杀且共享守护取消不株连。
- 新增驱动或修改能力入口时，按[驱动能力的前后端分工](docs/architecture/harness.md#驱动能力的前后端分工)检查能力来源和跨节点、跨会话隔离，禁止在前端按厂商或模型特判功能支持。
- 保留标准 ACP 规定的语义、结构化内容和必要原始扩展字段。未知或不支持的能力按协议明确处理，不能静默丢弃、降为文本或虚报支持。
- Rust 正常运行路径不用 `unwrap`/`expect` 或无说明的 `panic`；库边界使用有语义的错误类型。
- 异步任务和外部进程必须有所有者、取消路径和确定性关闭顺序；外部子进程严禁经 Shell 字符串拼接拉起，必须按 [平台与生命周期](docs/architecture/platform.md) 绑定并回收受管进程组。
- 桌面前端遵守 [前端模块与样式架构](docs/architecture/frontend.md)：采用严格模式 TypeScript 与 SolidJS（引入视图运行时同步启用 `eslint-plugin-solid`），遵守跨桌面 WebView 样式防线；严禁使用 `innerHTML` 渲染任何不可信内容，Tauri 桌面壳保持严格 CSP 与最小窗口 Capabilities 白名单。
- 密钥、凭据和敏感正文不得泄漏到日志、错误、通知摘要或测试快照（脱敏要求见 [运行与质量基线](docs/architecture/operations.md)）；严禁自研密码学原语，仅使用 [技术选型与依赖合规](docs/dependencies.md) 准入的已审计实现。
- 新增依赖前检查必要性、维护状态、许可证、三平台支持和安全风险，同步维护 [技术选型与依赖合规](docs/dependencies.md) 并纳入锁文件。
- 不删除用户实际数据库、原生会话、密钥、本机配置或被忽略的私人文件，除非任务明确授权。已有技能与工具资源（`.agents/`）不作无关修改。

## 4. 流程与文档维护

- 踩坑观察池和晋升规则以 [docs/governance/pitfalls.md](docs/governance/pitfalls.md) 为准；强制硬规则及审查要求以 [docs/governance/hard-rules.md](docs/governance/hard-rules.md) 为准。
- OpenSpec 变更流程唯一来源为 [openspec/config.yaml](openspec/config.yaml)，产物结构和模板在 `openspec/schemas/`，角色职责在 `openspec/role/`。不在本文件复制流程细则。执行 OpenSpec 技能时，`openspec/config.yaml` 中的门禁停手、编码前门禁与归档四步为本仓强制规则（优先级高于 `.agents/skills/` 中的默认可选提示），严禁直接裸跑 `openspec archive` CLI 命令。
- 新产品规格、术语（维护于 [docs/glossary.md](docs/glossary.md)）、架构决策（维护于 [docs/architecture/decisions.md](docs/architecture/decisions.md)）及验收用例按当前方案建立；仅在需要时创建，不预填尚未确认的能力。
- 修改行为、接口或依赖时，同步维护负责该内容的设计、规格和验证资产。重叠内容保留一个权威定义，其他位置链接引用。
- 项目定位、可用能力、开始方式或主要目录变化时更新 README；Agent 工作方式变化时更新本文件。
- 工具链、依赖、提交词表和持续集成配置以各自机器配置为准，不在文档中复制另一份版本号或词表。

## 5. 验证与交付

- 检查命令从 README 和项目实际配置确定；按改动范围运行适用检查，并准确说明覆盖范围。
- 工具调用与后台等待保持克制：同一查询意图在未产生新信息时不重复调用超过两次；长耗时任务一次等待至合理上限或等待异步通知，禁止用短超时循环轮询空转。
- 引入产品实现时，同步建立真实编译、三平台测试、协议合同和跨内核（Chromium + WebKit）桌面前端检查。静态检查通过不能代替产品功能验收。
- 安全、供应链、真实 Harness 和独立验收分别记录证据；未执行或环境受限时如实说明，不能用自测代签独立审查。
- 完成后检查实际差异及格式，不混入临时文件或无关修改。交付说明包含改动、验证和实质性限制。
- 用户明确授权实施某变更且工作区无无关未提交修改时，允许在该本地功能分支按 OpenSpec 门禁节点创建常规 commit；其他情况未获要求不提交，任何时候未获明确要求不推送、变基/改写历史、修改文件执行位、触碰用户无关修改或发布。
- 获准推送时一律推送功能分支并创建 Pull Request，待 CI 通过后再合入；不直接推送 `main`，也不借助账号权限绕过分支保护规则。
