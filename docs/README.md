# Auriga 文档索引

## 文档体系与权威来源

先按任务选择阅读入口，再按[文件职责](#文件职责)判断修改位置。本页逐项登记本目录下的架构文档、阶段性方案和原型，其他资料按入口导航。

- **产品行为**以[长期规格](../openspec/specs/)和适用的[活动变更](../openspec/changes/)为准。先确认变更范围和取代关系。
- **技术设计**查对应架构专题，决策记录用于追溯取舍。确认当前是否已实现，还需核对实际入口、代码和测试。
- **阶段性方案与原型**用于协调实施和对照设计。工作台仅用 Vue，区分正式构建与独立只读预览。

## 按任务阅读

选择与任务匹配的行，形成结论或实施前必须阅读“优先阅读”中适用于当前端和场景的正文。遇到“何时扩读”中的情况，再查对应专题。任务跨越多个模块时，沿实际调用路径补读相关章节。

### 通用架构

| 任务 | 优先阅读 | 何时扩读 |
|---|---|---|
| 调查实现或排查故障 | 受影响的[架构专题](#文件职责)、相关[产品规格](../openspec/specs/)和实际调用路径 | 涉及运行环境查[诊断](architecture/operations.md#23-诊断)，确认回归范围查[长期用例](../testing/suites/) |
| 理解系统、调整架构 | [总体架构](architecture/overview.md)与受影响专题 | 涉及架构取舍或旧决策修订时查[决策速查表](architecture/decisions.md#决策速查)并核对原文 |
| 划分 Desktop、Client、Node | [三个模块的职责](architecture/overview.md#三个模块的职责)、[客户端访问边界](architecture/backend/overview.md#客户端访问边界)与[统一节点服务](architecture/backend/overview.md#46-统一节点服务) | 迁移查[Desktop 工程迁移](plans/frontend-refactor/overview.md#desktop-工程迁移)、[整合顺序与验收](plans/backend-refactor/overview.md#三个模块的整合顺序)及[隔离目标](architecture/security.md#节点合包后的隔离目标) |
| 新增或调整技术选型 | [决策记录](architecture/decisions.md)与对应的[后端架构](architecture/backend/overview.md)或[前端架构](architecture/frontend/overview.md) | 引入或替换依赖时查[依赖准入](architecture/dependencies.md) |
| 辨析领域概念 | [术语表](architecture/glossary.md) | 涉及对象归属时查[数据权威边界](architecture/overview.md#3-核心领域对象与数据权威边界) |
| 新增或调整依赖 | [依赖准入](architecture/dependencies.md)与对应包清单 | 节点整合查[模块准入](architecture/dependencies.md#节点整合后的模块准入)与[客户端解耦验收](plans/backend-refactor/overview.md#客户端解耦验收) |
| 修改客户端通信 | [客户端协议](architecture/protocol.md)与[契约源码](../crates/protocol/) | 变更线上行为时核对[通信规格](../openspec/specs/client-protocol/spec.md)与各端用例 |
| 调整权限或信任边界 | [安全模型](architecture/security.md) | 设备授权查[信任规格](../openspec/specs/device-trust/spec.md)，调用权限查[协议](architecture/protocol.md) |

### 后端开发

| 任务 | 优先阅读 | 何时扩读 |
|---|---|---|
| 调整存储职责 | [双库存储边界](architecture/backend/overview.md#双库存储边界)与 [ADR-0043](architecture/decisions.md#adr-0043-控制库与展示库独立存储边界) | 调整节点适配器查[存储边界验收](plans/backend-refactor/overview.md#存储边界验收) |
| 推进后端重构 | [模块职责与依赖方向](architecture/backend/overview.md#41-模块职责与依赖方向)、[实施路线](plans/backend-refactor/overview.md#实施路线)与[逐模块重构清单](plans/backend-refactor/overview.md#逐模块重构清单)中本批涉及的部分 | 转入 Vue 联调先读[整合基线](plans/backend-refactor/integration-baseline.md)与[遗留问题](plans/backend-refactor/remaining-issues.md)。驱动改造查[首批交付](plans/backend-refactor/overview.md#首批交付)和[联合方案](plans/backend-refactor/harness-protocol-runtime.md#2-实施顺序)，插件联调查[接入验证](plans/backend-refactor/overview.md#插件接入验证)，复用历史用例查[关联归档](plans/backend-refactor/overview.md#关联归档与验证范围) |
| 设计插件或确定接入模块 | [四种接入方式](architecture/backend/overview.md#43-后端扩展边界)与[九类插件的职责分工](architecture/backend/overview.md#九类插件的职责分工) | 取舍见 [ADR-0045](architecture/decisions.md#adr-0045-插件接入与模块职责)。事件授权查[只读扩展规格](../openspec/specs/read-only-extensions/spec.md)，影响输入或驱动时查[缓存判据](architecture/backend/harness.md#插件的缓存影响判定) |
| 开发后端功能 | [模块职责与依赖方向](architecture/backend/overview.md)与[后端编码规范](architecture/backend/coding.md) | 持久化时核对写入方与事务边界，涉及系统调用查[平台封装](architecture/backend/platform.md)，接入驱动查[驱动管控](architecture/backend/harness.md) |
| 修改异步任务与资源管理 | [资源释放](architecture/backend/coding.md#所有权与资源释放)、[异步与并发](architecture/backend/coding.md#异步与并发)和[任务所有权与停机顺序](architecture/backend/platform.md#3-异步运行时任务所有权与确定性停机) | 跨模块移交资源时查[模块职责](architecture/backend/overview.md) |
| 修改数据库或存储 | [数据归属](architecture/overview.md#3-核心领域对象与数据权威边界)与[模块职责](architecture/backend/overview.md) | 多节点读写查[节点间的数据边界](architecture/overview.md#节点间的数据边界)，结构升级查[迁移规则](architecture/operations.md#1-数据结构迁移)，按库核对[控制面存储](../openspec/specs/control-store/spec.md)或[展示快照](../openspec/specs/session-transcript/spec.md) |
| 追踪跨模块调用 | [核心业务执行流程](architecture/backend/overview.md#3-核心业务执行流程)与对应实现 | 核对[连接授权](architecture/backend/overview.md#31-建立连接与授权)、[消息定序](architecture/backend/overview.md#33-发送消息与增量发布)或[审批裁决](architecture/backend/overview.md#34-权限审批与唯一裁决)时查对应规格 |
| 调整会话生命周期 | [创建会话](architecture/backend/overview.md#32-创建会话)、[取消与卸载](architecture/backend/overview.md#36-取消卸载与宿主停机)与[会话执行规格](../openspec/specs/session-execution/spec.md) | 续聊查[恢复流程](architecture/backend/overview.md#35-历史读取与原生恢复)与[生命周期对照](architecture/backend/harness.md#三驱动生命周期与资源归属)，进程回收查[平台生命周期](architecture/backend/platform.md) |
| 新增驱动或修改能力入口 | [驱动能力分工](architecture/backend/harness.md#驱动能力的前后端分工)与[驱动运行库的职责边界](architecture/backend/overview.md#驱动运行库的职责边界) | 涉及建连、消息分流或审批通信查[原生协议客户端的职责边界](architecture/backend/overview.md#原生协议客户端的职责边界)，进程复用查[生命周期对照](architecture/backend/harness.md#三驱动生命周期与资源归属)，核对[驱动规格](../openspec/specs/acp-driver/spec.md)，接入后查[一致性测试](../testing/guides/driver-conformance.md) |
| 调整安装交付、进程启停或桌面附着 | [交付与运行形态](architecture/backend/platform.md#交付与运行形态)与[运行形态验收](plans/backend-refactor/overview.md#运行形态验收) | 进程和文件操作查[启动监督](architecture/backend/platform.md#启动监督与实例责任)与[受控目录](architecture/backend/platform.md#受控目录和暂存)，涉及对端身份、凭据或隔离时查[安全模型](architecture/security.md) |

### 前端开发

| 任务 | 优先阅读 | 何时扩读 |
|---|---|---|
| 开发 Vue 功能模块 | [模块依赖方向](architecture/frontend/overview.md#21-依赖方向)与[编码规范](architecture/frontend/coding.md) | 共享数据查[状态归属](architecture/frontend/state.md#状态归属与更新路径)，新增界面查[设计系统](architecture/frontend/design-system.md)，调用宿主查[通信入口](architecture/frontend/overview.md#25-后端通信统一入口) |
| 开发通用组件、调整样式与键盘交互 | [设计系统](architecture/frontend/design-system.md)与[组件编码规范](architecture/frontend/coding.md#组件与组合式函数) | 提取公共组件查[组件归属与复用](architecture/frontend/overview.md#32-组件归属与复用)，跨区域焦点查[浮层调度](architecture/frontend/overview.md#33-浮层与焦点调度) |
| 调查会话切换异常 | [工作台规格](../openspec/specs/desktop-workbench/spec.md)与[会话切换](architecture/frontend/state.md#会话-a-输出时切到-b) | 旧请求覆盖新视图查[过期结果处理](architecture/frontend/state.md#异步并发与过期结果处理)，事件缺失查[增量续接](architecture/protocol.md#cursorstream-增量定序与续接) |
| 状态管理、异步并发与会话切换 | [状态归属与更新路径](architecture/frontend/state.md#状态归属与更新路径)与[异步处理](architecture/frontend/state.md#异步并发与过期结果处理) | 跨模块写入查[模型读写权限](architecture/frontend/overview.md#23-模型读写权限)与[写入规范](architecture/frontend/coding.md#状态与写入)，局部刷新查[订阅粒度](architecture/frontend/state.md#vue-响应式与订阅粒度)，换代或跳号查[增量续接](architecture/protocol.md#cursorstream-增量定序与续接) |

### 测试与专项工作

| 任务 | 优先阅读 | 何时扩读 |
|---|---|---|
| 定位性能瓶颈或优化性能 | [性能基线](architecture/operations.md#3-性能与资源质量基线)与受影响的[架构专题](#文件职责) | 采集运行证据查[诊断](architecture/operations.md#23-诊断)，Vue 工作台查[性能验收场景](../testing/guides/vue-workbench.md#性能验收场景) |
| 设计回归测试或执行验收 | 对应[产品规格](../openspec/specs/)与[长期用例](../testing/suites/) | 按环境选择[实机验收](../testing/guides/harness-verification.md)、[Vue 验证](../testing/guides/vue-workbench.md)或[视觉验收](../testing/ai-qa/README.md) |
| 验收依赖外部数据或遇到网络故障 | [外部数据复用](architecture/operations.md#4-验收中的外部数据复用) | [供应链检查](architecture/dependencies.md#供应链检查的数据要求)与[验收工具](../testing/README.md#自动化检查) |
| 维护 Vue 构建与检查 | [两包边界与目录](architecture/frontend/overview.md#2-两包边界与目录)及[本地运行](../testing/guides/vue-workbench.md#本地运行) | 接入工具链时核对[工程门禁](architecture/frontend/coding.md#工程门禁与反例)与[构建隔离](../testing/guides/vue-workbench.md#生产与预览构建隔离) |
| 推进 Vue 工作台重构 | [专项方案](plans/frontend-refactor/overview.md)与[功能对照](plans/frontend-refactor/mapping.md) | 原型与现行入口不同，先核对[产品差异](plans/frontend-refactor/differences.md)和[工作台规格](../openspec/specs/desktop-workbench/spec.md) |
| 切换生产入口与清退旧前端 | [切换准备](plans/frontend-integration-prep/cutover-readiness.md)、[清退验收](plans/frontend-refactor/overview.md#旧前端清退验收)与[逐项核销](plans/frontend-refactor/mapping.md#逐项核销) | 按[整合验收](plans/frontend-integration-prep/integration-plan.md#前端整合验收)和[发布验收](plans/product-release-acceptance/overview.md)分开核对，正式切换查[清退与首次使用](../testing/guides/vue-workbench.md#旧前端清退与首次使用) |

## 文件职责

同一主题涉及多份文档时，按职责分别维护。架构总览说明系统结构与模块边界，专题文档说明具体机制，编码规范约束实现方式，架构决策记录选择理由与取舍。同一事实只在一处定义，其他文档链接引用。

### 公共架构

| 文件 | 维护内容 | 边界 |
|---|---|---|
| [总体架构](architecture/overview.md) | 系统定位、架构原则、整体技术架构、运行拓扑、核心领域对象与数据权威归属 | 各端内部设计归对应架构专题，选择理由归架构决策 |
| [架构决策](architecture/decisions.md) | 决策速查、选择理由、取舍、影响与取代范围 | 实施进度归具体变更，验收结论查测试证据 |
| [领域术语](architecture/glossary.md) | 会话、驱动、配置、时间线、授权与存储中的易混淆概念 | 行为规则归产品规格 |
| [依赖准入](architecture/dependencies.md) | 许可证、使用范围与特性限制 | 版本与完整清单查工程配置 |
| [客户端协议](architecture/protocol.md) | 握手、消息帧、幂等与错误语义、定序续接、大载荷传输、推送与兼容性 | 数据结构查契约源码 |
| [安全模型](architecture/security.md) | 信任边界、威胁、防御和已知局限 | 平台调用和编码手段归各端专题 |
| [运行与质量基线](architecture/operations.md) | 数据迁移、运行配置与环境变量、日志脱敏、诊断排障、资源与性能目标 | 复测步骤与结果归测试资产 |

### 后端架构

| 文件 | 维护内容 | 边界 |
|---|---|---|
| [后端架构](architecture/backend/overview.md) | Rust 工作区划分、模块职责、跨模块执行流程、内部分层、依赖方向、数据读写与事务一致性边界 | 重构查[目标模块与扩展边界](architecture/backend/overview.md#4-分层复用与扩展边界)，平台差异与生命周期归平台专题，实现约束归后端编码规范 |
| [后端编码](architecture/backend/coding.md) | Rust 模块与类型设计、错误处理、资源所有权、异步并发、安全编码与测试 | 各模块权限和事务边界归后端架构，停机顺序归平台专题 |
| [平台与生命周期](architecture/backend/platform.md) | 系统原语、节点与桌面交付、运行形态、桌面接入、进程组、任务所有权、停机与网关启停 | 驱动原生行为归 Harness 专题 |
| [Harness 管控](architecture/backend/harness.md) | 驱动接入、双生命周期与资源归属、原生流程和缓存保护、显式覆写、能力探测与前后端分工 | 界面交互按对应规格验收 |

### 前端架构

| 文件 | 维护内容 | 边界 |
|---|---|---|
| [前端架构](architecture/frontend/overview.md) | Vue 选型、包与模块划分、依赖方向、应用装配、组件归属、工作台布局、导航与焦点调度、跨模块通信、后端通信与宿主安全边界 | 状态更新归状态管理，视觉与交互规范归设计系统，迁移安排归专项方案 |
| [状态管理与数据流](architecture/frontend/state.md) | Pinia 与独立高频模型的分工、状态归属、数据流与更新路径、异步并发、错误恢复、缓存、订阅粒度、偏好恢复与资源生命周期 | 模块依赖归前端架构，实现约束归前端编码规范，偏好验证归专项方案 |
| [前端编码](architecture/frontend/coding.md) | 命名、类型、组件接口与组合式函数、响应式、异步清理、安全编码与工程检查 | 视觉参数归设计系统 |
| [设计系统](architecture/frontend/design-system.md) | 样式框架、设计变量与主题、组件体系与变体、排版间距、图标动效、交互状态、无障碍与平台适配 | 组件归属归前端架构，组件接口约束归前端编码规范，业务行为归产品规格 |

### 阶段性方案与原型

| 文件 | 负责内容与维护时机 |
|---|---|
| [待规划事项](plans/backlog.md) | 未排期事项及约束，进入具体变更后更新去向 |
| [Idea 模式与多会话协同探索](plans/idea-mode-exploration.md) | 面向「灵感池 + TodoList + 独立主会话协同推进」的痛点分析、市场调研、已确认方向与待决边界（前置探索，不代表已交付） |
| [产品核心竞争力与体验对标分析](plans/product-competitiveness.md) | 面向“底线层不输原生 + 超越层结构性壁垒”的竞争策略、驱动分层矩阵、Codex 三大底线源码级核查缺口、演进优先级与竞争红线（策略分析，不代表规划项已交付） |
| [上游跟踪](plans/upstream-tracking.md) | 外部协作、核实时间、影响和跟进状态 |
| [Pi RPC 评估](plans/pi-rpc-assessment.md) | 原生 RPC 与现有 ACP 的对照评估、证据局限、暂缓原因及复评条件 |
| [后端模块重构计划](plans/backend-refactor/overview.md) | 12 个 Rust 包的改动与验收、实施顺序、关联归档、插件接入、交付形态及跨资源故障验证 |
| [后端整合候选基线](plans/backend-refactor/integration-baseline.md) | 第 0 至 8 批的实施、验证、受测版本、Vue 接入条件及限制 |
| [后端遗留问题与环境验证](plans/backend-refactor/remaining-issues.md) | 跨批问题编号、影响、原始证据、建议处理阶段和环境缺口，问题签字保留在原活动变更 |
| [harness-protocol 与 harness-runtime 联合调整方案](plans/backend-refactor/harness-protocol-runtime.md) | 平台资源复核、原生路由归属、消息保真、运行库执行契约及跨模块验收 |
| [前端重构方案](plans/frontend-refactor/overview.md) | 框架实验与原型映射、复用边界、生产与预览目录、实施顺序、偏好恢复、唯一入口切换与旧前端清退条件 |
| [功能对照表](plans/frontend-refactor/mapping.md) | 按场景关联原实现、Vue 实现、迁移策略、长期用例与回归入口，跟踪迁移状态、验收证据及旧实现与测试去向 |
| [产品差异](plans/frontend-refactor/differences.md) | 区分已确认方向与待决问题，按实施阶段跟踪规格冲突与取代顺序 |
| [产品发布验收](plans/product-release-acceptance/overview.md) | 发布条件、原始场景与[遗留事项清单](plans/product-release-acceptance/ledger.md)，承接本次整合受环境、授权限制的分项和有据的历史治理 |
| [前后端整合与切换](plans/frontend-integration-prep/integration-plan.md) | [D-01 至 D-20 决策](plans/frontend-integration-prep/decisions-needed.md)、七批顺序、协议差异、后端改动举证与首次使用。复验查[后端专项交接](plans/frontend-integration-prep/backend-blockers.md)。整合结论查[WP7 签收](../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#wp7-同轮终判-016f8341)和[归档任务](../openspec/changes/archive/2026-12-26-integrate-vue-workbench/tasks.md) |
| [工作台原型](prototypes/auriga_agent.html) | 随产品迭代的视觉与交互参考，不能证明功能已经交付 |
| [工作台画布原型](prototypes/README.md) | 27 帧 `html-canvas` 评审定稿说明与复现入口（由 [generate-canvas.mjs](prototypes/generate-canvas.mjs) 派生至 `prototypes/canvas/`），仅供视觉与交互对照，不能证明功能已经交付 |

## 其他依据

- 项目现状与命令查[根目录说明](../README.md)，Agent 工作约束查 [AGENTS.md](../AGENTS.md)。
- 按[变更流程](../openspec/config.yaml)和[产物模板](../openspec/schemas/spec-driven/templates/)推进变更、取代与归档。分工与交接见[开发者](../openspec/role/coder.md)、[测试者](../openspec/role/tester.md)和[审查者](../openspec/role/reviewer.md)。
- 按任务选择验收用例、复测指南和证据存放位置，见[测试与验收导航](../testing/README.md)。

新增、移动、改名或删除收录的文件，以及职责或阅读路径变化时，同步更新本页。普通正文修改、追加单条决策或测试用例无需更新。
