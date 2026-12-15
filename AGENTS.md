# AGENTS.md

本文件规定整个 **Auriga** 仓库的协作方式。项目现状、开发命令和环境要求见 [README.md](README.md)。

## 1. 回复与沟通

- 默认用通俗易懂的中文，先结论后理由。简单问题简答，复杂问题先给摘要，再按需展开。
- 首次出现的术语就地解释，不堆砌缩写。引用文档或代码时说明其对当前问题的实际影响。
- 分点说明取舍。不确定就说明，不能把猜测、建议或用户沉默写成已确认。简化表达时保留准确的协议、安全和技术语义。
- 汇报区分已完成、已验证和未验证。不能把计划、空骨架、检查启动或模拟结果当成已交付的产品能力。

## 2. 开始工作与设计依据

- 修改前检查 Git 状态、实际文件、相关代码和测试，识别并保护用户尚未提交的修改。
- 调查、排障、设计、编码、重构、性能优化、审查或维护项目文档时，必须使用 [docs-guide](.agents/skills/docs-guide/SKILL.md)，按[项目文档索引](docs/README.md)阅读相关正文，确认适用约束后再形成结论或实施。
- 产品行为查[长期规格](openspec/specs/)及适用的[活动变更](openspec/changes/)增量规格。架构取舍查[决策记录](docs/architecture/decisions.md)和对应专题。判断交付现状时核对当前分支的入口、构建配置和测试证据，不能仅凭索引、目标设计或 `v2` 存量能力推断。
- 用户已明确确认的任务要求优先。文档冲突时先查清适用范围和取代关系，无法判断时指出具体冲突。需调整产品行为、安全边界或数据权威时，说明影响并取得确认。已授权范围内的实现细节自主决定，不反复请求许可。
- 从 `v2` 或外部来源复用代码时，按 Windows、macOS 和 Linux 目标架构审查模块边界、事务归属、平台抽象、依赖、安全与测试。不得原样带入旧 Windows 单包耦合、异步查库路由竞态或内置同源网页假设。

### 按批推进重构

- 按本批目标、调用路径和退出条件选读相关章节。后端从[总计划](docs/plans/backend-refactor/overview.md#实施路线)定位，驱动改造再查[联合方案](docs/plans/backend-refactor/harness-protocol-runtime.md#2-实施顺序)。需要追溯决策、核实覆盖范围或复用用例时，按路径查[相关归档](docs/plans/backend-refactor/overview.md#关联归档与验证范围)。
- 先记录可复现基线。已有实现满足要求时复用，仅需复核的模块先验证。有改动时一并处理接口、直接消费者和回归用例，明确回退范围。不顺带重构无关模块，不为后续插件预建抽象、公共接口或兼容层。
- 范围外的问题记录后继续本批工作。影响正确性、安全或既定门禁时，暂停受影响的步骤，继续可独立推进的工作。不得跳过门禁或把未验证项记为通过。

## 3. 实现与安全

### 工程与运行形态

- 按[后端模块职责与依赖方向](docs/architecture/backend/overview.md#41-模块职责与依赖方向)和[工作区依赖门禁](crates/node/tests/workspace_dependency_rules.rs)检查生产依赖。后端包放在 `crates/<短名>`，桌面原生壳放在 `clients/apps/desktop/src-tauri/`。Rust 包名使用 `auriga-*`，前端包名使用 `@auriga/*`。
- `node` 提供独立运行的后台节点 `auri`，不依赖图形界面。`client` 是调用方使用的接入库，和 `node` 在生产依赖图中互不可达。桌面通过 Client 访问节点，常规构建不链接 Node。仅显式启用 `in-process` 时可嵌入节点，附着失败不得自动切换。
- 按[交付与运行形态](docs/architecture/backend/platform.md#交付与运行形态)处理启动和退出。Windows 桌面安装包应同时交付 `auri.exe` 与 `auri-desktop.exe`，两者分进程运行。桌面优先附着同一用户、同一数据目录的节点，仅在节点未运行时启动它。退出桌面不停止节点和后台任务。
- Rust 实现遵守[后端编码规范](docs/architecture/backend/coding.md)。跨平台系统调用、任务取消和资源回收遵守[平台与生命周期](docs/architecture/backend/platform.md)。`workspace` 负责限定范围内的路径、文件和 Git 操作，业务授权由 Node 裁决。

### 节点准入与数据归属

- 遵守[节点分层门禁](crates/node/tests/node_layer_rules.rs)和[安全与威胁模型](docs/architecture/security.md)。传输层不裁决权限，`transport::remote` 在工作区内仅可导入 `auriga-protocol`。进程内、本机和远程的每条控制连接都经 [Node 统一入口](docs/architecture/backend/overview.md#46-统一节点服务) `ingress` 处理一次首帧 `Hello`，重连重新准入。HTTPS 附件逐请求鉴权，配对遵守配对窗口和校验规则。
- 只有 `domain::trust` 可签发能力令牌和连接授权 `ConnectionGrant`，不得放宽 `pub(in crate::domain::trust)` 的可见范围或绕过 `TrustGate`。远程权限只取自信任账本。每棵主子会话树由唯一的 `SessionActor` 串行定序与裁决。
- 遵守[双库存储边界](docs/architecture/backend/overview.md#双库存储边界)。`control-store` 和 `transcript-store` 分别独占控制库与展示库的连接、写线程和事务。Node 通过端口协调跨库操作与失败补偿，不直接操作数据库。两库只驻留所属节点，客户端不在本地持久化远程会话。

### Harness 与插件

- 按[驱动接入与状态归属](docs/architecture/backend/overview.md#驱动接入与状态归属)分工。`harness-api` 定义最小会话契约、标准可选能力和受控选项。驱动差异优先通过能力声明和选项表达。`harness-protocol` 负责原生协议连接、编解码和连接内路由。`harness-runtime` 负责驱动注册、选路、操作适配、有效能力和实例生命周期。Node 负责装配和业务裁决。
- 遵守 [Harness 管控原则](docs/architecture/backend/harness.md)和[静态门禁](crates/node/tests/harness_governance_rules.rs)。保持原生执行流程和用户正文，不静默注入内容或用展示历史代替原生恢复。禁止私加非入口启动参数或暗改环境。不得读取、缓存或修改厂商凭据。
- 物理分离观测值、显式覆写和展示值。建会话只绑定 `cwd` 和用户显式选择的非默认初始配置。运行期只修改用户指定的维度，常规回合未覆写项传 `null` 或省略，已覆写项按原生协议处理。
- `resume` 或 `load` 请求不带历史覆写，返回的配置只更新观测值。恢复后仅按[驱动契约](openspec/specs/acp-driver/spec.md#L493)补回已丢失且仍有效的显式会话设置。本次修改或重置优先，不重发原生已保存的值或单轮设置。
- 能力与模型按需无副作用探测，合并并发请求并缓存结果。禁止批量预热、伪造模型名单或失败后暗换驱动。浏览已纳管历史不唤醒驱动。长静默仅发内存提示，不强杀健康进程。分别验证独立会话进程和共享守护进程的资源归属，取消单个会话不得影响其他会话。
- 按[插件接入分工](docs/architecture/backend/overview.md#43-后端扩展边界)选择驱动接口、宿主管理的业务扩展、独立客户端或工作台输入扩展。同一提供者的不同能力分别登记、授权和启停。注册或订阅不授予第三方代码执行、业务写入或数据外发权限。
- `extension` 的[只读订阅](openspec/specs/read-only-extensions/spec.md)仅接入随程序构建的可信扩展，默认禁用且无授权。由本机所有者按扩展和事件类别授权，入队与交付前均须校验。
- 按[插件的缓存影响判定](docs/architecture/backend/harness.md#插件的缓存影响判定)，在相同会话状态和配置下，对照用户从常规入口执行同一任务时的输入、请求和进程行为。用户选定的可见内容、授权任务所需的启动本身不能证明缓存失效。重点检查额外覆写、重复注入、无关探测、进程重启和热绑定顺序变化。另行核对用户意图和授权范围。

### 协议与桌面

- 修改[客户端协议](docs/architecture/protocol.md#5-演进规则)时以 `auriga-protocol` 为准，同步生成 TypeScript 类型和 JSON Schema，核对兼容样本及直接消费者。重连只恢复同节点仍获授权的订阅，按已应用游标续接，不自动重发结果未知的命令。
- 对接原生驱动时保留 ACP 语义和结构化内容，原样传递原生审批选项、未知扩展字段和大整数。未知或不支持的能力按协议明确处理，不静默丢弃、降为文本或虚报支持。按[驱动能力的前后端分工](docs/architecture/backend/harness.md#驱动能力的前后端分工)核对能力来源及节点、驱动、会话隔离，前端禁止按厂商或模型特判。
- 当前桌面入口使用 SolidJS 和严格模式 TypeScript，按[前端重构方案](docs/plans/frontend-refactor/overview.md)维护兼容性。后端改动按需联调协议、桌面壳和工作台。Vue 3 迁移按[前端架构](docs/architecture/frontend/overview.md)和[编码规范](docs/architecture/frontend/coding.md)单独推进。
- 遵守[设计系统](docs/architecture/frontend/design-system.md)的跨桌面 WebView 样式约束。严禁使用 `innerHTML` 渲染不可信内容。Tauri 保持严格的内容安全策略（CSP）和最小窗口能力白名单。

### 敏感数据与依赖

- 按[运行与质量基线](docs/architecture/operations.md)脱敏。密钥、凭据和敏感正文不得泄漏到日志、错误、通知摘要或测试快照。禁止自研密码学原语，仅使用[依赖准入与许可证边界](docs/architecture/dependencies.md)允许的已审计实现。
- 新增依赖前检查必要性、维护状态、许可证、三平台支持和安全风险，更新锁文件。准入规则或特殊限制变化时同步维护依赖文档。
- 未经明确授权，不删除用户实际数据库、原生会话、密钥、本机配置或被忽略的私人文件。已有技能与工具资源（`.agents/`）不作无关修改。

## 4. 流程与文档维护

- 编码前补齐设计与验收依据。新的架构级决策先登记到[决策记录](docs/architecture/decisions.md)。行为、接口或依赖变化时同步维护权威文档和验证资产，其他位置链接引用，避免在 README、本文件和代码注释中重复定义产品规则。
- OpenSpec 变更流程以 [openspec/config.yaml](openspec/config.yaml) 为唯一依据，模板见 [schemas](openspec/schemas/)，角色职责见 [role](openspec/role/)。重构计划不能替代变更审批。执行 OpenSpec 技能时，仓库规定的门禁停手、编码前门禁、集成交付门禁和归档四步优先于技能默认提示。严禁直接运行 `openspec archive`。
- 修复缺陷时说明触发条件和根因，优先补充能复现原问题的回归测试或静态检查。涉及长期约束时更新对应规范。无法自动验证时，记录原因、可复核的验证步骤和剩余风险。

## 5. 验证与交付

- 开发时依据 [README](README.md#快速开始) 和[项目脚本](package.json)优先运行受影响路径的定向检查，确认目标用例实际执行。跨模块改动补测直接消费者。
- 集成交付时按[变更流程](openspec/config.yaml)和本批验收计划完成规定检查。产品实现的验证覆盖真实编译、三平台测试、协议契约和 Chromium、WebKit 双内核桌面前端检查。定向测试或静态检查不能代替完整验收。
- 涉及运行形态时分别验证独立节点、客户端和桌面。`npm run check:rust` 和 `npm run build:rust` 都先构建前端。无头节点单独运行 `cargo build --locked -p auriga-node --bin auri`。客户端独立性按 README 运行[工作区外消费者检查](testing/ci/client-consumers.mjs)。浏览器测试与工作区联编不能代替原生附着和实际安装包验收。
- 工具调用与后台等待保持克制。同一查询意图在未产生新信息时不重复调用超过两次。长耗时任务一次等待至合理上限或等待异步通知，禁止用短超时循环轮询空转。
- 安全、供应链、真实 Harness 和独立验收分别记录证据。未执行或环境受限时如实说明，不能用自测代签独立审查。
- 验收依赖外部数据时按[外部数据复用规则](docs/architecture/operations.md#4-验收中的外部数据复用)优先核验已有输入，协调获取和重试。独立执行检查，区分数据获取失败与产品检查失败。保留明确要求的在线、实机和发布验证。
- 完成后检查实际差异及格式，不混入临时文件或无关修改。交付说明包含改动、验证范围和实质性限制。
- 用户明确授权实施某变更且工作区无无关未提交修改时，允许在该本地功能分支按 OpenSpec 门禁节点创建常规提交。其他情况未获要求不提交。任何时候未获明确要求不推送、变基、改写历史、修改文件执行位、触碰用户无关修改或发布。
- 获准推送时只更新指定的远程功能分支。阶段性保存可以单独推送，无需创建 Pull Request（PR）。用户要求创建 PR 时默认使用草稿。按[变更流程](openspec/config.yaml)完成适用门禁后，方可申请正式合入。禁止直接推送 `main` 或绕过分支保护。
