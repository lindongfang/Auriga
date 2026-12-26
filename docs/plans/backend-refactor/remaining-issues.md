# 后端重构遗留问题与环境验证

2026-12-16，适用版本和批次结论见[整合候选基线](integration-baseline.md)。下列 `BR` 编号只用于跨批索引。每项链接回原变更，`plan.md` 的问题表、角色、逐例成绩及所引 `testing/runs/<变更名>/` 证据保留原权威。复验先更新原记录，再更新索引，不在此签字。没有独立定级的事项写作“未定级”。P1 表示相关场景优先处理，P2 表示可随对应专项处理，P3 表示观察或另议。建议顺序不改变正式严重程度或门禁。

**整合**指启动 Vue 基座、受控接线及相应功能联调，**发布**指本轮整套交付。写明“局部”时，其他整合可继续。“无单列门禁”仅说明未另设独立发布条件，受影响的原验收仍须满足。原始问题中八项为 major 且 open，合并索引到 BR-03 至 BR-07，见 [HINTG 问题表](../../../openspec/changes/verify-driver-integration-boundaries/plan.md#findings)和 [NPKG 问题表](../../../openspec/changes/package-windows-node-desktop/plan.md#findings)。相同现象合并跟踪，无法证明同源的阶段保留不同验收判据。

## 一致性与附件

### BR-01

**认领成功后执行登记失败**　批 5、6，Node 与展示库。未定级，P1。整合局部受限，发布无单列门禁，建议在附件失败恢复设计前决策。

- 既有会话直接发言或已登记外部会话使用两图，认领已提交后使执行登记失败。零实发、零消息，重开仍保留两条正式引用，原主体释放及换号复用均被拒。首次外部登记由原补偿清理，已接纳队列出队失败另有取消记录。见 [DBND-007 两版观察](../../../openspec/changes/align-driver-binding-capabilities/plan.md#L422)及[第 6 批对照](../../../openspec/changes/verify-driver-integration-boundaries/plan.md#L198)。
- 认领和执行登记分属不同提交点。此限制与已关闭的超时后迟到转正不同。**需决策**的是有证据确认零交付时，是否允许对本次独占认领作受控补偿。现阶段保持正式引用保护。后续方案须在直发、队列、首次和已有外部会话、重复请求及中断重开中逐项核对行、实物、引用、消息、取消和交付次数。不得误删共享或已提交内容，不以缺回执推定可重发。

### BR-02

**旧连接清理与同主体重连重叠**　批 5～7，本机通道与临时租约。原专项未定级，P1。Vue 整合已复现并获准单独修复，切换以 [VI-015 与 EX-04](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#risks) 的独立验收为准。

- 原重构基线下，最后一条普通连接断开后，不等旧通道终止即用同主体重连、暂存和认领。已有证据确认等待通道结束后能重新准入，停机场景有独立收尾顺序。并发组没有记录谁先完成，不能判定新图会丢失或竞态已消除。见[普通断连记录](../../../openspec/changes/verify-driver-integration-boundaries/plan.md#L432)、[补证](../../../openspec/changes/verify-driver-integration-boundaries/plan.md#linux-合成客体)及[双注册设计](../../../openspec/changes/verify-independent-extension-lifecycles/design.md)。
- 整合分支的 DREG-005 证实旧清理会误删同主体后续暂存的行和文件。用户的追加授权取代先前的另案处理决定。修复按[临时附件交接](../../architecture/backend/overview.md#附件读取与暂存)隔离延迟上传、释放、认领和归零清理。复核 [IVW-018](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/tests.md#ivw-018-br-02-同主体连接清理的三种顺序) 与 IVL-001 至 005 的先后、真实交叠、倒序清理、异主体和正式引用。复核前保留阻断，不变更原专项结论。

## 启动与运行资源

### BR-03

**首次节点初始化超时**　批 6、8，Platform 与 Node。HINTG-Q01、NPKG-Q05 均 major / open。整合否，发布是。P1，硬件与启动性能专项。

- 保持默认硬件保护，独占 Release 对五个新根从创建前计到管理握手并实收匹配状态。第 6 批 4/5 超限，身份阶段平均 434.365 / 530.786 ms，约 81.8%。第 8 批 R1e 原例和普通节点首次各 3/5 超过 500 ms。普通节点首次、同根含历史冷启、已有节点管理查询中位分别为 520.455、71.810、15.635 ms。见[分段归因](../../../openspec/changes/verify-driver-integration-boundaries/plan.md#分别核对三种启动条件)及[独占计时](../../../openspec/changes/package-windows-node-desktop/plan.md#独占计时)。
- 当前主要成本在首次身份固化与校验，硬件和系统差异待核。优先跨设备同策略对照，只优化可证明重复的等待。DAEM-006、HINTG-015、NPKG-002 按原入口五轮每轮 ≤500 ms，并满足原停机、资源和回收标准。分列三组，不以中位值替代逐轮阈值，不延后安全初始化或改变就绪点。

### BR-04

**首次普通窗口可操作时间偶发超限**　批 8，桌面壳与 WebView。NPKG-Q06 major / open。整合否，发布是。P1，桌面启动专项。

- [R1c](../../../openspec/changes/package-windows-node-desktop/plan.md#复现性能与环境) 第五个新根 4149 ms 才可用，[R1e](../../../openspec/changes/package-windows-node-desktop/plan.md#独占计时) 未重现，首次、同根冷启、已有节点到“新建”可用中位 1339、657、511 ms。DESK-003 首屏和总时长中位 1066.9589、1152.9957 ms，热握手 5.7853 ms，原例通过。握手、页面可操作和打开弹窗是三个读数。
- 根因未定，观察同一时钟下节点、WebView、窗口与控件阶段，不归咎于某一前端框架。按 [NPKG-007](../../../openspec/changes/package-windows-node-desktop/tests.md#npkg-007-普通原生窗口冷启动与重开) 核冷启可交互 ≤1.5 秒、活节点附着 ≤300 ms，保留 DESK-003 各中位判据。原异常由提出者复核，不用一次正常结果覆盖。

### BR-05

**长数据根与工作目录兼容**　批 5～8，双库、Platform 和工作进程。DAEM-005-R1-WIN-LONG、HINTG-Q03、DREG-013、NPKG-Q01，两个 Q 项均 major / open。整合局部受限，发布是。P1，Windows 路径专项。

- 原 238 字节展示库写前日志、264/282 字节控制库入口曾失败。第 8 批已修正两库入口，237/238 字节及分离工作目录的对照通过。相同纯英文长目录仍在启动阶段失败，工作目录单独对照的系统码为 267。相同字节数的不同 Unicode 长度表现不同。见[第 5 批](../../../openspec/changes/align-driver-binding-capabilities/plan.md#第-8-批对照复核2026-12-16)、[第 7 批](../../../openspec/changes/verify-independent-extension-lifecycles/plan.md#第-8-批对照复核2026-12-16)和[第 8 批原条件](../../../openspec/changes/package-windows-node-desktop/plan.md#L200)。
- 区分已修的开库路径与仍待核实的进程创建限制，不能用后置对照为原 Debug 失败断定唯一原因。按原根长对照字节数和 UTF-16 单元，同根与分离根分别核对启动、双库及写前日志、实际提交、强杀后重开、脏标、代际及释放。不得用截短、别名或更改原生工作目录冒充修复。当前前端整合按 [D-21](../frontend-integration-prep/decisions-needed.md#d-21-npkg-q01-按-windows-系统限制处理) 处理 NPKG-Q01 系统拒绝，不再要求后端代码修复。历史判词保留，数据根附着按 D-16 判定。另核 [Windows 路径专项交接](../frontend-integration-prep/backend-blockers.md#windows-长路径)中的 VI-046 受控探测目录及 [VI-056 默认 WebView 配置目录](../frontend-integration-prep/backend-blockers.md#默认-webview-配置目录的长数据根反例)。两版长数据根的窗口异常须独立定位，更换测试配置目录不代表默认窗口可用。

### BR-06

**Windows 线程身份与句柄波动**　批 6、8，宿主生命周期和平台。HINTG-Q02 major / open，HINTG-006 failed。整合否，发布是。P1，资源与长稳专项。

- 两实例反复启停九轮，第三轮预热末为基线。原独立组中段句柄 144→145，末轮出现新无名线程。仅操作公开内存样本的 Windows 系统保护接口对照也出现 91→93→91 和约 150 秒的新身份，标准库空闲组稳定。不能解释原样本所有差异，尚无持续泄漏或系统负全责的证据。见[原轮复验](../../../openspec/changes/verify-driver-integration-boundaries/plan.md#L410)及[分项对照](../../../openspec/changes/verify-driver-integration-boundaries/plan.md#hintg-006-windows-分项对照)。
- 后续按身份、创建时间、类别和阶段归因，单独跟踪曾额外出现的运行时线程。原用例须精确命中，九轮排空并重获锁，六条共享线程身份稳定。后六轮全进程相对预热末轮不得有新增身份或句柄增加，保留反例，不扣除推测的系统开销。

## 安全与平台环境

### BR-07

**全历史敏感信息扫描命中**　批 6～8，供应链。HINTG-Q04、NPKG-Q02 均 major / open，关联 HINTG-020、DREG-014、NPKG-006。整合否，发布是。P1，安全专项。

- 使用仓库原规则及全遮蔽输出扫描完整可达历史，13 个旧提交共 20 条，退出 1。受测版相对 `08422674` 的增量无新增。已按脱敏定位元数据核对为既有记录，未判断内容有效性。依赖检查补验有效，不能抵消扫描失败。见[第 6 批联网补证](../../../openspec/changes/verify-driver-integration-boundaries/plan.md#独立联网补验)及[第 8 批工程记录](../../../openspec/changes/package-windows-node-desktop/plan.md#受测输入及工程验收)。
- 限获授权的安全负责人按定位元数据分类与处置。按原策略完整历史和增量分别复核，保留安全结论和独立签字。不得输出命中值、放宽规则、跳过提交或自行重写历史。

### BR-08

**Linux WebKit 显示初始化失败**　批 8，桌面渲染。未定级，仿真失败，原生 `not-run`。整合局部受限，发布须通过原生门禁。P1，Linux 桌面专项。

- 同一发行组合在 QEMU、Debian 13、Xvfb 中创建节点、两库与窗口，但无首次就绪。与独立 MiniBrowser 静态页共同报 `EGL_BAD_PARAMETER`，对照网页进程崩溃。补齐语言环境及 Mesa 相关组件仍复现。见[构建、脚本、退出码及两份摘要](../../../openspec/changes/package-windows-node-desktop/plan.md#linux-发行构建与桌面渲染初查)。
- 已定位共用显示初始化环节，WebKit、驱动与仿真因素未分离，未独立证明产品故障。后续只在真实受支持系统先核静态页与同版桌面，再核应用特有路径。按 NPKG-006～008 取首屏、交互、重连和任务连续证据。不得关闭隔离保护或改变产品启动逻辑来满足仿真。

### BR-09

**Linux、macOS 原生矩阵缺失**　批 1～8，全模块。环境阻塞，未另定级。含 HDBG-010、CDRT-009、DCR-IQA-01、NDC-R1-ENV-01、DBND 5.1、HINTG-019、DREG-013/014、NPKG-001～008。整合不阻止通用接线，发布是。P1，三平台验收。

- 缺相应受测提交的原生进程、权限、驱动、依赖与桌面证据。交叉编译、客体和浏览器的覆盖各有限制。见[逐批表](integration-baseline.md#第-0-至-8-批)及[环境清单](#环境验证清单)。
- 客体历史保留。ACP-051 缺 Git，TRNS-019 缺源码，补齐后均以同程序定向通过。TRNS-018 原程序在 Linux 无法对交叉构建嵌入的 Windows 路径取两级父目录，另编同源对照通过，原失败保留。见[驱动对照](../../../openspec/changes/package-windows-node-desktop/plan.md#跨批-linux-补充对照)及[展示库定位](../../../openspec/changes/verify-independent-extension-lifecycles/plan.md#linux-客体并行回归补证2026-12-16)。后续按原生路径编译、实际命中原例和平台全部必验项，保留每个平台版本、失败、忽略和独立结论。

### BR-10

**不同系统属主的真实权限边界**　批 6、7，Platform 受控目录与驱动暂存。HINTG-007/008 未执行完，关联 DREG-013，未另定级。整合否，发布是。P1，权限验收。

- Windows 只有当前属主和受控对照。Linux 内存客体有两名普通用户交换角色，拒绝可能发生于私有父目录。见[原用例](../../../openspec/changes/verify-driver-integration-boundaries/tests.md#hintg-007-中立目录的启动前复核与真实属主)与[客体补证](../../../openspec/changes/verify-driver-integration-boundaries/plan.md#linux-合成客体)。
- 使用获准的两个不同普通系统用户，在隔离目录交换角色。核实目录创建、污染、替换、受控工作目录、跨用户列举及读写、延迟回收和取消。要求错误时零误启动或误交付，副本与原件分开，未误清其他回合及其他用户数据。

## 真实驱动、授权与安装

### BR-11

**两次真实 Codex 历史错误缺因果证据**　批 6，Harness 实机。HAPI-011 历史失败，HINTG-017 `not-run`，未另定级。整合否，发布是。P1，先于 BR-12。

- 两次均到达错误终态。首次清理前断言失败，是否残留未知。第二次只归为 `unclassified`，已确认清理该探针的测试会话。缺逐次提交、工具版本、末次确认、具体错误、映射和进程退出信息，不能判断账号、网络、厂商或产品责任。见[历史核对](../../../openspec/changes/verify-driver-integration-boundaries/plan.md#L268)。
- 仅以获准的原始脱敏材料逐次还原阶段、原因、退出及清理结果。满足 [HINTG-017](../../../openspec/changes/verify-driver-integration-boundaries/tests.md#hintg-017-hapi-011-两次历史错误分别归因) 的独立因果复核后再进入实机矩阵。缺材料持续保留，不靠新请求、个人目录或后续成功替代。

### BR-12

**真实双轨及多节点矩阵**　批 1～7，驱动、Node 与客户端。HINTG-018、HAPI-011、ACP-107、IMB-011 本轮实机未执行，未另定级。整合局部限真实会话验收，发布是。P1，授权实机专项。

- 缺 BR-11 的历史归因与另行授权的隔离测试账号、厂商程序和模型条件。合成进程实收不代表真实缓存命中。见[原矩阵](../../../openspec/changes/verify-driver-integration-boundaries/tests.md#hintg-018-真实-acp-与-codex-的独立实机矩阵)及[实机指南](../../../testing/guides/harness-verification.md)。
- 按原平台和入口分别验证标准 ACP、Codex 的按需探测、握手、两节点同名驱动、两会话两轮输入、原生恢复、权限、定向取消、卸载与回收。核实未改项零覆写、无额外探测及兄弟会话不受影响。每例实命中且有脱敏证据和独立结论。

### BR-13

**旧库与备份恢复的真人确认**　批 7，控制库与 CLI。DREG-011 `not-run`，关联 DREG-014，未另定级。整合否，发布是。P1，数据恢复专项。

- 四种历史布局、12 组合成确认、回滚与非交互拒绝有证。仍缺同身份、跨身份、缺少测试密钥三种真实终端成功分支。见[原恢复要求](../../../openspec/changes/verify-independent-extension-lifecycles/tests.md#L101)与[独立复验](../../../openspec/changes/verify-independent-extension-lifecycles/plan.md#L267)。
- 仅用隔离合成备份和已停机、锁释放的测试根，由操作者核对实际恢复模式并本人确认。按每类核对退出、重开身份、历史回执、授权清理及不可证明主体的防重边界，失败原库不变。不以脚本代输。

### BR-14

**干净无头环境**　批 8，独立 Node。NPKG-001 `not-run`，002 部分证据，未另定级。整合否，发布是。P1，无头部署验收。

- 普通节点依赖闭包与独立构建已查。未在没有开发工具、桌面或图形服务的干净目标环境完成仅部署节点的全流程。见[原要求](../../../openspec/changes/package-windows-node-desktop/tests.md#npkg-001-独立发行构建与生产依赖)及[逐项结论](../../../openspec/changes/package-windows-node-desktop/plan.md#逐项验收)。
- 使用同版普通发行节点，核对运行依赖、版本与摘要，实测远程默认关闭、启动、同根互斥、异根隔离、管理握手、状态、停机及重启。分别满足 BR-03 的时限及 BR-15 的授权实连，不能用测试特性或开发目录补依赖。

### BR-15

**普通发行节点真人授权与远端接续**　批 8，Client、Node 与桌面。NPKG-002/007 失败中的缺项及 003/004 `not-run`，未另定级。整合局部限普通远端全链，发布是。P1，远端联调。

- 已有独立客户端构建、本机管理、受控远端、撤权和附件分段对照。缺普通程序从远程默认关闭到真人启用、审批、实连及共享实时订阅的完整链。见[原指南](../../../testing/guides/windows-node-desktop.md#2-独立客户端与本人授权)和[验收状态](../../../openspec/changes/package-windows-node-desktop/plan.md#逐项验收)。
- 在隔离用户和新根内使用同版工作区外客户端及受控驱动。两端真实终端由本人核对模式、指纹和权限并审批。逐项验证握手、会话、附件、实时进度、重连、旧游标、撤权与关闭远程后本机任务连续。禁止预写信任、扩大权限或用合成批准代签。

### BR-16

**Windows 实装与维护全生命周期**　批 8，当前用户 MSI、桌面和后台节点。NPKG-010～013 `not-run`，关联 DREG-014，未另定级。整合局部限安装态，发布是。P1，隔离机安装专项。

- 两组构建、提取回读、维护互斥和故障模型已有证据。缺可还原且未预装程序的 Windows x64 隔离机，未在安装服务中验证事务。见[安装验收指南](../../../testing/guides/windows-node-desktop.md#4-隔离机新装和实际入口)与[第 8 批任务](../../../openspec/changes/package-windows-node-desktop/tasks.md)。
- 按原包和专用故障包分别验证首次安装、快捷方式与实际同目录程序、授权、活跃重开、维护拒绝、事务期间启动拒绝、移除旧版前后两种中断、回滚接手、清理失败与恢复、正常升级、卸载和重装。核实无混版、无强停活跃任务、数据和身份保留。要求四例逐项独立通过。

## 其他待核事项与范围边界

### BR-17

**跨资源异常补偿的覆盖边界**　批 0、5～8，Node、工作空间和双库。部分有证，其余待核，未定级。整合局部限异常恢复承诺，发布按原相关必验项执行。P1，数据一致性专项。

- [总计划故障场景](overview.md#跨资源故障验证)涉及多个独立提交点。已有[工作树补偿](../../../crates/node/tests/git_worktree_isolation.rs)、[回执及已交付后补写](../../../openspec/changes/verify-independent-extension-lifecycles/tests.md#dreg-010-回执写入故障与主体连续性)、[展示写入隔离](../../../openspec/changes/package-windows-node-desktop/tests.md#npkg-005-双库独占恢复与故障隔离)和 BR-01 的对照。不能由单库回滚或进程正常关闭推断全部强制中断点均已通过。
- 后续先映射原有实证，仅补空白。分别核实历史已删而控制删除失败、原生会话已建而绑定未提交、输入已受理而结果未提交、审批已答复而审计失败、原生删除后本地清理中断。用隔离数据重开并以原请求号核对。要求缺口可辨、未知不重发、已交付不重裁、只清理有归属的资源，其他会话与共享附件不受影响。当前未将未取到逐点证据推断为已发生数据损坏。

### BR-18

**宿主配置文件故障与并发顺序**　批 0、3、5～7，配置存储及实例。部分有证，未定级。整合不阻止现有接口，发布按原相关必验项执行。P2，设置联调时核对。

- 会话配置回执已有 DCR 验收。宿主文件写入、保存后应用、实例启动是不同阶段。已有[原子写及旧配置两序](../../../crates/node/src/harness_guardrails.rs)和 [DAEM-040](../../../crates/node/tests/harness_governance_d1_d11_e2e.rs) 的失败启动与在途回合用例。未从本轮逐例记录确认[总计划](overview.md#接口隔离与配置验收)每种文件错误和较早通知迟到的组合，未确认新增缺陷。
- 先对照已有测试，缺口再分别按写入或替换失败、文件缺失、不可读、损坏、两请求逆序完成核实。保存、应用和启动结果须分列，原文件不被错误覆盖，旧回合用原快照，新实例按已生效配置，迟到结果不得回退新状态。不要由前端自行回滚文件。

### BR-19

**驱动公共接口范围**　批 5、6，`harness-api`。后续评估，未定级。整合否，发布无单列门禁。P3，本轮结束后单立评估。

- [会话句柄](../../../crates/harness-api/src/session.rs)新增带默认实现的当前绑定能力查询。[旧调用者及反例](../../../openspec/changes/verify-driver-integration-boundaries/plan.md#wp1-生产入口与旧路径)已验。公开契约可能随新工厂增加而膨胀，尚无本轮不兼容结论。
- 下次拟加公开方法、重导出或暴露内部能力时，先核消费者、兼容义务、最小特性和替代方案。验证旧消费者、正反编译及依赖方向后再决定是否收敛。本轮保留公开兼容面。

### BR-20

**中断现场与旧进程取证**　批 4～8，测试与平台。既有证据限制，未定级。整合否，发布无单列门禁，BR-06 仍独立阻断。P2，下次相同场景取证时处理。

- [SESS-016 早期观察](../../../openspec/changes/centralize-native-driver-codecs/plan.md#L179)仅有进程号，第 5 批 DBND-011 已核创建身份。[第 8 批 R1c](../../../openspec/changes/package-windows-node-desktop/plan.md#L394) 首次收尾还有四个未记录身份的作业成员，无法追溯归属或退出。后续原轮窗口及停机修复有证，Q04 已关闭，不追认旧样本或断言现在仍有残留。
- 自动审批拒绝了第 6、7 批涉及测试目录的合并递归清理命令，另因可能涉及网络安全风险中断第 7 批附加 Debug 单独诊断。见[资源对照](../../../openspec/changes/verify-driver-integration-boundaries/plan.md#L477)和[路径对照](../../../openspec/changes/verify-independent-extension-lifecycles/plan.md#L288)。未重试该清理，保留合成目录和副本。原完整链与单独 Release 证据分开。后续按本轮可证明归属的作业、映像、创建时间与退出记录核实，记录清理前后差异。无归属的旧现场保持未知。

### BR-21

**冻结的真实展示验证**　跨批关联，展示库及 Harness。TRNS-038、TSREF-006 `not-run`，未另定级。整合否，发布依原专项，无本轮新增门禁。P2，待原专项解冻及授权。

- [原提案](../../../openspec/changes/verify-transcript-real-environment/proposal.md)要求真实工作集与厂商程序，两者均不能以合成数据替代。该变更 `x-deferred: true`，未加入本轮八批。
- 后续按原样本与阈值核物理写量、首屏、内存、真实两轨常规回合、原生恢复与浏览。确认上下文及缓存配置未变。不得以本轮受控样本抵销。

### BR-22

**构建提示**　批 4、8，契约导出、网页构建和 Linux 交叉链接。未定级，观察项。整合否，发布无单列门禁。P3，相应工具链变更时评估。

- [既有构建](../../../openspec/changes/centralize-native-driver-codecs/plan.md#L225)、[第 8 批联编](../../../openspec/changes/package-windows-node-desktop/plan.md#L397)和[Linux 交叉构建](../../../openspec/changes/package-windows-node-desktop/plan.md#linux-发行构建与桌面渲染初查)保留类型导出属性、前端包体积及链接器选项弃用提示。相关构建完成，未证实协议漂移或与启动超时存在因果关系。
- 后续在相同构建入口检查生成物、依赖和分包大小，按工具链支持范围处理。验收以契约无漂移、生产构建和原功能检查通过为准，不为消除提示而改协议或放松性能门槛。

## 环境验证清单

下表是执行索引。已通过部分与原始逐项状态查[批次总表](integration-baseline.md#第-0-至-8-批)。每批从原受测版本和固定输入复现。若随后有产品修复，应锁定新的干净提交，补足同版直接影响与回归证据，按原角色规则复核。两平台一栏指 **Linux 和 macOS 各自** 的原生执行，均为 `not-run`，不可将次数合并为覆盖率。

| 批次与原用例 | 两平台各自的原生范围 | Windows 或其他剩余条件 | 仍未勾选 |
|---|---|---|---|
| [1 HDBG](../../../openspec/changes/redact-harness-debug-output/tests.md) | 001～010，默认、全特性、实收和诊断 | 在线依赖已按原版补齐，010 跨平台结论仍缺 | [5.1](../../../openspec/changes/redact-harness-debug-output/tasks.md) |
| [2 CDRT](../../../openspec/changes/confirm-codex-delegation-routes/tests.md) | 001～009，共享路由、审批、注销与迟到 | 009 保留跨平台条件 | [5.1](../../../openspec/changes/confirm-codex-delegation-routes/tasks.md) |
| [3 DCR](../../../openspec/changes/validate-driver-config-receipts/tests.md) | 001～010，原 PV1～PV5 | DCR-IQA-01，保留 Windows 补验 | [5.1](../../../openspec/changes/validate-driver-config-receipts/tasks.md) |
| [4 NDC](../../../openspec/changes/centralize-native-driver-codecs/tests.md) | 001～015，原 PV1～PV5 | NDC-R1-ENV-01，保留 Windows 补验 | [6.1](../../../openspec/changes/centralize-native-driver-codecs/tasks.md) |
| [5 DBND](../../../openspec/changes/align-driver-binding-capabilities/tests.md) | 001～012，原 PV1～PV5 | 12 例已过。BR-01、05 与历史观察另列 | [5.1](../../../openspec/changes/align-driver-binding-capabilities/tasks.md) |
| [6 HINTG](../../../openspec/changes/verify-driver-integration-boundaries/tests.md) | 001～020，按各例平台条件 | 006/015/019/020 修复复验，007/008 两名普通属主，017 历史材料，018 真实双轨 | [4.1](../../../openspec/changes/verify-driver-integration-boundaries/tasks.md) |
| [7 DREG](../../../openspec/changes/verify-independent-extension-lifecycles/tests.md) | 001～014，含真实恢复与直接消费者 | 011 三种真人确认，013 同根恢复与异属主，014 全历史、平台及实装等总门禁 | [5.1](../../../openspec/changes/verify-independent-extension-lifecycles/tasks.md) |
| [8 NPKG](../../../openspec/changes/package-windows-node-desktop/tests.md) | 001～008，无头、远端与真实图形会话 | 001 干净机，002～004 本人授权和实际接入，002/005/006/007 对应失败，007 另缺实时远程订阅。009 已回读，010～013 仅 Windows 隔离实装 | [4.1～4.5](../../../openspec/changes/package-windows-node-desktop/tasks.md) |

正式放行仍需同版工程门禁、原用例全部必验结果、供应链及全历史检查、问题逐项复核、独立验收与规定的代码检视结论。归档遵守[变更流程](../../../openspec/config.yaml)。本表不解除任何门禁，不把本次交接作为新一轮授权。
