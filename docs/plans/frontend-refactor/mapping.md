# SolidJS 到 Vue 工作台功能迁移对照表

本表跟踪[重构方案](overview.md)的迁移范围，不改变产品规则。功能链接指向[桌面长期规格](../../../openspec/specs/desktop-workbench/spec.md)中对应需求及其场景。编号来自[场景与用例映射](../../../testing/suites/desktop-workbench/tests.md#需求关联)，纯数字省略 `WKBN-` 前缀。测试链接是查找旧行为的起点，不能证明整行已覆盖。原实现名相对 `4477b1b0:clients/apps/desktop/src/`或[协议内核](../../../clients/packages/contract-client/src/)，目标功能路径省略 `features/`。

- **保留**指保留有效行为和经审查可复用的框架无关逻辑，验证新接线与原行为一致。所有旧框架实现最终均须退出。**重写**改变实现，保留原行为。**调整**涉及交互或规则变化。**废弃**只移除已明确取代的能力。
- **待验证**与**候选待验**表示对应场景尚未完成同版验收。**待确认**表示先解决[产品差异](differences.md)。**待同步规格**表示方向已确认，仍需同步 OpenSpec 和测试。表中路径为目标分工，当前候选代码另见[实现与验证入口](#候选实现与验证入口)。
- 迁移时按场景拆分结果，补记变更编号、新实现与测试链接、平台和证据。保留旧用例到替代场景可追溯。通过后将状态改为带证据链接的“已验证”，废弃项需有取代规格和入口、快捷键、命令均不可达的反例。未执行、失败和受阻单列，不能以旧入口通过代签。

## 整合时的适用范围

`d194c78e` 的 [37 项需求](../../../openspec/specs/desktop-workbench/spec.md)及其[原测试](../../../testing/suites/desktop-workbench/tests.md)用于追溯。以 `fc0232cf` 为 Vue 来源，[工作台增量](../../../openspec/changes/integrate-vue-workbench/specs/desktop-workbench/spec.md)及[壳增量](../../../openspec/changes/integrate-vue-workbench/specs/desktop-shell/spec.md)用于唯一生产入口及隔离预览。被取代的场景按 [D-20](../frontend-integration-prep/decisions-needed.md#d-20-立即清退-solidjs) 和本次增量执行。下表登记来源和去向，执行结果仅查[同版验收记录](../../../openspec/changes/integrate-vue-workbench/plan.md)。下文的旧路径与候选分层是迁移前对照。

### 原生产及候选对照

原 54 行映射中 40 行相同，12 行在源分支重新分配，2 行旧入口专属。保留全部 56 个原用例，包括源分支移除的 WKBN-038/039 和仅路径有差异的 WKBN-031/036/048。前缀代表所列 Vue 系列，个别编号表示专项。目录、颜色、渲染节点及快捷键以 Vue 增量为准。

| 原场景 | 原用例 | Vue 对照 | 处理 |
|---|---|---|---|
| 传输内核并发指令、退订清理、`StreamLagged` 恢复与多节点状态归并 | WKBN-001、WKBN-002 | CTI、VTLM | 保留 |
| 大输出按需加载、只读折叠、子会话展开、严格审批与恶意输出零执行 | WKBN-003、WKBN-004、WKBN-006 | VTOOL、VAGT、VGAT、VTLM | 保留 |
| 未派发已取消排队提示词保留原文与状态徽章安全渲染 | WKBN-018 | VCTX-004 | 保留 |
| 会话树零进程首屏、共享队列、临时附件租约释放与双内核焦点零丢失 | WKBN-038、WKBN-039 | VPRM、VSMS | 保留原映射并补候选专项 |
| 新建会话、冷会话切换、聚焦输入框与键入草稿全程零预热脉冲 | WKBN-036、WKBN-038、WKBN-039 | VPRM、VCFG | 保留原映射并补候选专项 |
| 外部原生会话分页列举、不支持降级提示、防 XSS 只读预览与登记切入主会话 | WKBN-038、WKBN-039 | VEXT | 保留原映射并补候选专项 |
| 宿主运维面板权限裁剪、脱敏诊断、一致性备份向导、停机确认与 `RawInspector` | WKBN-038、WKBN-039 | VSYS、VSTG | 保留原映射并补候选专项 |
| 关窗活跃确认弹窗、异常断连显式重连与双内核新面板防溢出零退化 | WKBN-038、WKBN-039 | VWIN | 保留原映射并补候选专项 |
| 多节点内核隔离调度、独立重连与错误分类上报 | WKBN-010 | VNOD、VPRD | 保留 |
| 默认直启本机与多节点分组侧栏在双内核下无溢出渲染 | WKBN-011、WKBN-038、WKBN-039 | VSBR、VPRD | 保留原映射并补候选专项 |
| 粘贴配对码验证指纹提交 2A 配对、状态轮询反馈与重连删除 | WKBN-012、WKBN-039 | VNOD | 保留原映射并补候选专项 |
| 宿主运维面板热启远程网关、签发配对码、核对指纹审批 2A 请求与撤销设备 | WKBN-038、WKBN-039 | VGWY | 保留原映射并补候选专项 |
| 本机与远程节点存储账单展示、软水位提示、二次确认瘦身及远程权限严格裁剪 | WKBN-038、WKBN-039 | VSYS | 保留原映射并补候选专项 |
| `local_owner` 审批 `notifier` 2A 请求、核查脱敏绑定摘要、按角色分级撤销及 `remote_client` 视图隔离 | WKBN-038、WKBN-039 | VGWY、VSYS | 保留原映射并补候选专项 |
| 三套主题切换、旧别名兼容映射、三平台安全区与受控单色图标零模糊渲染 | WKBN-019 | VAPP、VPRD | 候选按 D-10 验名称与检索 |
| 三栏拖拽钳位与双击复位、断点收起抽屉零溢出、LIFO 逐层剥离与外围守护挂接 | WKBN-020 | VPRD-002 | 三栏由五区取代，验证尺寸、逐层返回与真实桥 |
| 历史分页与实时流式增量全字段投影及嵌套孙会话待决门禁聚合冒泡 | WKBN-021 | CTI、VTLM、VAGT | 保留 |
| 活跃回合状态机闭环、筛选态防跳台、跨会话草稿与四类租约释放、零落库外部预览及确定性 Mock 契约覆盖 | WKBN-022、WKBN-040 | VPRM、VSBR、VEXT | 保留 |
| CRLF 归一化、流式未闭合代码块词法高亮与危险链接安全降级 | WKBN-023 | VTLM | 候选验受控 Vue 节点 |
| 4 档过程展示密度过滤与专注模式保底可见规则 | WKBN-023、WKBN-024 | VAPP、VTLM | 保留 |
| 多题左右翻页 `ElicitationCard` 推荐预选计数隔离、自由取消与终态锁定回显 | WKBN-023、WKBN-024 | VGAT | 保留 |
| 双形态 `ApprovalCard`、只读 `PlanChecklistCard`、`TurnFileChangesCard` 与气泡非对称操作 | WKBN-023、WKBN-024、WKBN-046 | VGAT、VCARD | 保留 |
| 顶栏工作区拓扑与密度切换、顶部唯一提醒条定位与冷历史滚动锚点保真 | WKBN-024、WKBN-046 | VCTX、VTLM、VGAT | 保留 |
| 右侧文件标签页筛选、截断提示、刷新与目录变更色点聚合 | WKBN-025、WKBN-026 | VFIL | 保留 |
| 单击文件行直达代码审阅窗与悬浮 `@` 一键加入输入框引用芯片 | WKBN-026 | VFIL、VREF | 保留 |
| 右侧子 Agent 标签页展示委派列表、状态圆点、驱动徽章与详情入口 | WKBN-025、WKBN-026 | VAGT | 保留 |
| 顶栏仅保留源码与 Split 双视图及变更导航、上下文折叠、换行、搜索与 `[`/`]` 切换 | WKBN-025、WKBN-026 | VFIL | 保留 |
| 实时工作区双源透明加载、并发竞态隔离、安全拦截与已删文件引导 | WKBN-025、WKBN-026 | VFIL | 保留 |
| 不可变轮次快照模式消费内联预览或 `diffBlobId` 并与实时工作区完全隔离 | WKBN-025、WKBN-027 | VFIL、VCARD | 保留 |
| 新版行号单击与 `Shift + 单击` 区间连选生成 `@relative/path:Lstart-Lend` 引用且禁止旧版坐标引用 | WKBN-025、WKBN-026 | VFIL、VREF | 保留 |
| 双栏子 Agent 弹窗外壳统一、复用 `TimelineView`、4 档密度切换与取消归属提示 | WKBN-027 | VAGT、VAPP | 保留 |
| 关联文件跳转代码审阅窗、「返回子 Agent」按钮与 `Esc` 往返栈及窄视口零溢出 | WKBN-027 | VAGT | 保留 |
| 三级导航树折叠、跨平台同名目录消歧、状态筛选、超 3 条折叠、断连探针与底部设置入口 | WKBN-028 | VSBR | 保留 |
| 零自动扫描、单驱动懒加载与不支持降级、零落库预览与双路径接管 | WKBN-029 | VEXT | 保留 |
| 上下文菜单、四类受控弹窗生命周期、Fork 降级护栏、默认不清理 Worktree 与 390×600 双内核零溢出 | WKBN-030、WKBN-041 | VSMS、VFRK | 保留 |
| 四级 `AccessScope` 裁剪、环境节点启停与失败关闭配对码擦除 | WKBN-031、WKBN-032、WKBN-035 | VSYS、VNOD | 保留 |
| 本机远程网关热启确认、配对码倒计时与 2A 最小权限角色降级及分级撤销 | WKBN-031、WKBN-033、WKBN-035、WKBN-039 | VGWY | 保留原映射并补候选专项 |
| 四要素极简驱动卡片、Windows 批处理拦截、只读安装指引与远程权限隐藏 | WKBN-031、WKBN-034、WKBN-038、WKBN-039、WKBN-042、WKBN-046 | VDRV | 保留原映射并补候选专项 |
| 诊断自检、多节点存储权限裁剪与物理绝对路径备份拦截 | WKBN-031、WKBN-034、WKBN-035 | VSYS | 保留 |
| `⌘K` 命令中心键盘导航、已归档会话筛选切换与工作区文件过滤直达 | WKBN-031、WKBN-032、WKBN-035 | VCMD | 保留 |
| 能力组合动态显隐、配置更新、任务进度条状态、零预热脉冲及归档离线保护 | WKBN-036、WKBN-046 | VPRM、VCFG、VCARD | 保留 |
| @文件过滤与手打提取、16 MiB 附件校验、纯芯片/纯图片发送、活跃回合排队转向与窄视口零溢出 | WKBN-037 | VPRM | 验证排队、停止、附件与无转向入口或派发 |
| 根入口三栏全模块跨屏串联闭环、桌面生命周期守护与双视口双内核零溢出 | WKBN-038、WKBN-039 | VPRD、VWIN | 在唯一 Vue 根验五区交互、真实桥与连续性 |
| 假预设清理、目录面包屑纯模型、Mock 权限校验与双内核本机/远程目录浏览交互 | WKBN-043 | VFLD | 保留 |
| 能力权威门控、四类目标受控弹窗与双内核全链路交互闭环 | WKBN-044 | VREV | 保留 |
| 新建文件夹纯模型校验、Mock 权限/冲突处理与双内核本机/远程创建交互闭环 | WKBN-045 | VFLD | 保留 |
| 本机 URL 网页授权确认交互、远程只读引导隔离与 DiagnosticNoticeCard 只读防 XSS 渲染 | WKBN-047 | VGAT | 保留 |
| 图像附件能力边界前端拦截、外部会话能力提示及全组件去 `"codex"` 特判验证 | WKBN-048、WKBN-049、WKBN-050 | VCFG、VPRM、VEXT | 保留 |
| 添加目录项与自定义接入 | WHS-001、WHS-003 | VDRV | 保留 |
| 相同轨道的不同来源与旧节点 | WHS-002、WHS-003 | VDRV | 保留 |
| 远端节点无配置入口 | WHS-004 | VDRV | 保留 |
| 新建与会话状态按已有证据说明有效期 | WKBN-051、WKBN-053 | VCTX | 保留 |
| 直接发送失败保留草稿并按本次结果提示 | WKBN-052、WKBN-053 | VCTX、VPRM | 保留 |
| 切换与重连隔离恢复反馈 | WKBN-052、WKBN-054 | VCTX、VNOD | 保留 |

### 原套件中未单列映射的七个定义

[原用例正文](../../../testing/suites/desktop-workbench/tests.md)有 56 个定义，原 54 行需求关联只显式引用其中 49 个。下表补充其余七个定义的追溯入口。原根入口联测集中在 WKBN-038、039。仍应逐项查旧定义及对应的新入口断言，不能由联测总数或文件名推定其余场景已通过。

| 原用例 | 切换前仍须核对的行为 | 候选用例 |
|---|---|---|
| WKBN-005 | 会话生命周期、权限、共享队列、临时图的回收和转正 | VSMS-001 至 006、VPRM-001、003 至 006、IVW-016 至 018 |
| WKBN-007 | 外部原生会话零写入浏览、能力不足、预览隔离和显式登记 | VEXT-001 至 003、VPRD-004 |
| WKBN-008 | 受限运维、脱敏诊断、备份、停机与只读原文查看 | VSYS-001 至 003、VWIN-003、VSTG-003、IVW-023 |
| WKBN-009 | 关窗取消和确认、异常断连、恢复、窄屏溢出与安全区 | VWIN-001、002、VPRD-002、003、IVS-010、011 |
| WKBN-013 | 网关开关、配对码、本人确认、权限和撤销 | VGWY-001 至 003、IVS-012 |
| WKBN-014 | 本机与远端账单、软水位、确认瘦身与权限限制 | VSYS-002、IVW-023 |
| WKBN-017 | 仅通知角色的提示、推送脱敏、分级撤销与远端隔离 | VGWY-002、003、VSYS-001、IVS-012 |

### 清退前的测试边界

按[第 6 批准备清单](../frontend-integration-prep/cutover-readiness.md)逐文件核对旧测试、共享断言、构建和扫描入口。清单记录待验映射，清退仍以行为、反例与同版证据为准。

- [时间线与恢复测试](../../../clients/tests/unit/contract-client-timeline-recovery.test.ts)前段以共享协议为主。末尾四例调用旧工作台状态，分别核对同名条目、主子游标、截断预览与换代。切换时保留共享断言，逐条核对 CTI、VTLM、IVW-008、009 的接线和反例，不能按文件整体删除。
- [协议传输](../../../clients/tests/unit/contract-client-transport.test.ts)、[历史协议样本](../../../clients/tests/unit/history-wire.test.ts)、[多节点](../../../clients/tests/unit/multinode-client.test.ts)和[时间线索引](../../../clients/tests/unit/timeline-index.test.ts)不依赖旧源码。两套构建顺序和反例见[产物隔离检查](../../../clients/tests/production-build.test.mjs)。正式切换后仍须检查实际模块图、懒加载块、预览隔离和唯一正式入口。
- [驱动凭据隔离检查](../../../crates/node/tests/agy_acp_guardrails.rs)显式要求旧入口存在。切换时把其中有效约束迁到实际生产目录，覆盖 Vue 单文件组件及共享模块。连同 [UI 缺陷模板](../../../.github/ISSUE_TEMPLATE/ai-ui-qa-bug.yml)和[扫描配置](../../../.gitleaks.toml)逐条核对历史引用。全历史仍有效的固定样本需保留原依据，不能扩大例外。

### Vue 源用例去向

按 `git show fc0232cf:testing/suites/desktop-workbench/tests.md` 的需求关联定位 30 个新增标题、87 个场景和 106 个新增本套件用例。另查该版本 `testing/suites/desktop-shell/tests.md` 中 VPRD-001、006、007。VPRD-001 由 IVS 核对单一 Vue 默认生产图与预览隔离。VPRD-006、007 只用于追溯源用例。保留适用的实机和同版制品条件，不用模拟桥代签。按 [D-19](../frontend-integration-prep/decisions-needed.md#d-19-仅交付-vue) 取消旧版迁移与回退，改验 IVS-016 首次使用和同版重开。DESK-006、022 和 Windows 交付增量不退役。增量内新增的回执、恢复、详情、节点与窗口边界按[本次独立用例](../../../openspec/changes/integrate-vue-workbench/tests.md)执行。

| 源需求 | 场景数 | 源编号 | 候选去向 |
|---|---:|---|---|
| 平台中立五区布局、窄视口自适应与逐层返回 | 1 | VPRD-002 | 按 D-08 更新协作区尺寸 |
| 时间线范围快照与增量订阅 | 3 | CTI-001、CTI-002、CTI-003、CTI-004、CTI-005、CTI-006 | 同名需求，适用于候选 |
| Vue 会话管理与历史快照 | 3 | VSMS-001、VSMS-002、VSMS-003、VSMS-006、VSMS-008、VSMS-004、VSMS-005、VSMS-007 | 按 D-04、D-07 与 P-02/03 适配 |
| Vue 的安全消息与实时跟随 | 4 | VTLM-001、VTLM-007、VTLM-002、VTLM-003、VTLM-008、VTLM-004、VTLM-005、VTLM-006、VTLM-009 | 同名需求，适用于候选 |
| Vue 普通会话输入、共享队列和停止 | 4 | VPRM-001、VPRM-005、VPRM-002、VPRM-003、VPRM-006、VPRM-004 | 同名需求，适用于候选 |
| Vue 的显式审批与回答 | 3 | VGAT-001、VGAT-002、VGAT-004、VGAT-003、VGAT-005、VGAT-006 | 同名需求，适用于候选 |
| Vue 会话模型与权限配置 | 3 | VCFG-001、VCFG-002、VCFG-003 | 同名需求，适用于候选 |
| Vue 五区布局与协作检查 | 3 | VSTG-001、VSTG-002、VSTG-003 | 同名需求，适用于候选 |
| Vue 协作区只读文件审阅 | 3 | VFIL-001、VFIL-002、VFIL-003 | 同名需求，适用于候选 |
| Vue 子代理历史与协作往返 | 3 | VAGT-001、VAGT-002、VAGT-003 | 按新协议正序读取 |
| Vue 外部会话浏览与接管 | 3 | VEXT-001、VEXT-002、VEXT-003 | 同名需求，适用于候选 |
| Vue 设置导航与系统运维 | 3 | VSYS-001、VSYS-002、VSYS-003 | 同名需求，适用于候选 |
| Vue 本机智能体驱动设置 | 3 | VDRV-001、VDRV-002、VDRV-003 | 同名需求，适用于候选 |
| Vue 本机网关和信任设备管理 | 3 | VGWY-001、VGWY-002、VGWY-003 | 按 P-01 核对回执与列表 |
| Vue 桌面远程连接管理 | 3 | VNOD-001、VNOD-002、VNOD-003 | 同名需求，适用于候选 |
| Vue 关窗和本机运维 | 3 | VWIN-001、VWIN-002、VWIN-003 | 同名需求，适用于候选 |
| Vue 窗口外观与过程密度 | 3 | VAPP-001、VAPP-002、VAPP-003 | 同名需求，适用于候选 |
| Vue 会话工作台命令中心 | 3 | VCMD-001、VCMD-002、VCMD-003 | 同名需求，适用于候选 |
| Vue 会话原生代码审查 | 3 | VREV-001、VREV-002、VREV-003 | 同名需求，适用于候选 |
| Vue 会话派生与受管工作树 | 3 | VFRK-001、VFRK-002、VFRK-003 | 同名需求，适用于候选 |
| Vue 节点会话侧栏导航 | 3 | VSBR-001、VSBR-002、VSBR-003 | 同名需求，适用于候选 |
| Vue 前端本机偏好恢复 | 2 | VPREF-001、VPREF-002 | 同名需求，适用于候选 |
| Vue 受控工作目录选择 | 3 | VFLD-001、VFLD-002、VFLD-003 | 同名需求，适用于候选 |
| Vue 消息复制与历史编辑 | 3 | VMSG-001、VMSG-002、VMSG-003 | 同名需求，适用于候选 |
| Vue 工作台通用设置与可用性 | 3 | VSET-001、VSET-002、VSET-003 | 同名需求，适用于候选 |
| Vue 会话上下文与未发送输入 | 4 | VCTX-001、VCTX-002、VCTX-003、VCTX-004 | 同名需求，适用于候选 |
| Vue 主会话用户消息的工作区引用 | 2 | VREF-001、VREF-002 | 同名需求，适用于候选 |
| Vue 主子时间线工具输出 | 2 | VTOOL-001、VTOOL-002 | 同名需求，适用于候选 |
| Vue 时间线与协作区卡片联动 | 3 | VCARD-001、VCARD-002、VCARD-003 | 同名需求，适用于候选 |
| Vue 五区生产工作台 | 2 | VPRD-003、VPRD-005、VPRD-006、VPRD-002、VPRD-004 | 唯一生产图和完整五区行为 |

## 候选实现与验证入口

下表补充 `integrate-vue-workbench` 的代码和检查入口，保留上文原始映射与下文旧回归入口。P 编号查[协议适配](../frontend-integration-prep/integration-plan.md)，D 编号查[整合决策](../frontend-integration-prep/decisions-needed.md)，IVW 与 IVS 查[本次验收用例](../../../openspec/changes/integrate-vue-workbench/tests.md)。P-01 至 P-07 还须按 IVW-004 同时核对[类型合同](../../../clients/tests/contract-types.test.ts)与两套入口的实际消费者。

| 对照范围 | 候选实现 | 可执行检查入口 | 关联用例 |
|---|---|---|---|
| D-20 唯一生产与预览隔离 | [桌面配置](../../../clients/apps/desktop/package.json)、[窗口装配](../../../clients/apps/desktop/vue/App.vue) | [源码边界](../../../clients/tests/vue-boundaries.test.mjs)、[构建输出](../../../clients/tests/production-build.test.mjs)、[预览](../../../clients/tests/e2e/vue-preview.spec.ts) | IVS-002 至 004，VPRD-001 |
| D-07 首次目标、手选与换连 | [目录模型](../../../clients/apps/desktop/vue/models/directory.ts)、[连接路由](../../../clients/apps/desktop/vue/backend/directory.ts) | [远程帧与退订](../../../clients/tests/unit/vue-directory-remote.test.ts)、[选点与断线](../../../clients/tests/e2e/vue-directory.spec.ts) | IVW-001、004，IVS-010、012 |
| P-01 配对回执与授权清单 | [网关接口](../../../clients/apps/desktop/vue/backend/api/gateway.ts)、[设备复核](../../../clients/apps/desktop/vue/actions/gateway.ts) | [回执错配](../../../clients/tests/unit/vue-gateway.test.ts)、[撤销推送](../../../clients/tests/e2e/vue-gateway.spec.ts) | IVW-002，VGWY |
| P-02、P-03 精简创建、改名和配置回执 | [会话操作](../../../clients/apps/desktop/vue/actions/management.ts)、[命令适配](../../../clients/apps/desktop/vue/backend/api/index.ts) | [会话](../../../clients/tests/unit/vue-management.test.ts)、[配置](../../../clients/tests/unit/vue-config.test.ts)、[派生](../../../clients/tests/unit/vue-fork.test.ts) | IVW-003、012，VSMS、VCFG、VFRK |
| P-04、D-12 结果未知与已认领附件 | [回合操作](../../../clients/apps/desktop/vue/actions/turn.ts)、[外部接管](../../../clients/apps/desktop/vue/actions/external.ts) | [未知回执](../../../clients/tests/unit/vue-receipts.test.ts)、[草稿](../../../clients/tests/e2e/vue-prompts.spec.ts)、[接管](../../../clients/tests/e2e/vue-external.spec.ts) | IVW-003、017、018，VPRM、VEXT |
| P-05 文件变更可用性与截断 | [清单与双源读取](../../../clients/apps/desktop/vue/features/stage/files.ts)、[文件浏览](../../../clients/apps/desktop/vue/features/stage/FileBrowser.vue) | [三态清单](../../../clients/tests/e2e/vue-workspace-lists.spec.ts)、[快照与实时审阅](../../../clients/tests/e2e/vue-files.spec.ts) | IVW-005、023，VFIL |
| P-06 结构化展示、原文与消息操作 | [详情读取](../../../clients/apps/desktop/vue/actions/history-detail.ts)、[字段展示](../../../clients/apps/desktop/vue/features/timeline/HistoryDetail.vue)、[回退重发](../../../clients/apps/desktop/vue/actions/revision.ts) | [分段与回看](../../../clients/tests/e2e/vue-history-detail.spec.ts)、[回填](../../../clients/tests/unit/vue-history-detail-refill.test.ts)、[编辑](../../../clients/tests/unit/vue-messages.test.ts) | IVW-006、007、010、011，VMSG、VCTX-004 |
| P-06、P-07 同键异锚与增量订阅 | [协议索引](../../../clients/packages/contract-client/src/timeline-index.ts)、[主阅读窗口](../../../clients/apps/desktop/vue/features/timeline/window.ts) | [索引对照](../../../clients/tests/unit/timeline-index.test.ts)、[投影负载](../../../clients/tests/bench-timeline.mjs) | CTI-001 至 006，VTLM |
| P-07 普通翻页、展开域补齐与共同边界 | [页链](../../../clients/apps/desktop/vue/actions/history-chain.ts)、[跟随](../../../clients/apps/desktop/vue/actions/streams.ts)、[协议恢复](../../../clients/packages/contract-client/src/recovery.ts) | [协议反例](../../../clients/tests/unit/contract-client-timeline-recovery.test.ts)、[主子页提交](../../../clients/tests/unit/vue-timeline.test.ts)、[子会话](../../../clients/tests/e2e/vue-agents.spec.ts) | IVW-008、009、011，VAGT |
| D-08 协作区与审阅的独立宽度 | [尺寸计算](../../../clients/apps/desktop/vue/shell/layout/sizing.ts)、[工作台](../../../clients/apps/desktop/vue/shell/SessionWorkspace.vue) | [边界值](../../../clients/tests/unit/vue-layout-width.test.ts)、[审阅默认 660 px、上限 700 px 与缩窗恢复](../../../clients/tests/e2e/vue-layout-width.spec.ts) | VPRD-002、VSTG-001 |
| D-09、D-10 语义样式、主题与旧名检索 | [主题变量](../../../clients/apps/desktop/vue/ui/theme.css)、[主题名和别名](../../../clients/apps/desktop/vue/models/appearance.ts)、[命令中心](../../../clients/apps/desktop/vue/shell/CommandCenter.vue) | [窗口与阅读宽度](../../../clients/tests/e2e/vue-appearance.spec.ts)、[新旧名称](../../../clients/tests/e2e/vue-commands.spec.ts)、[偏好](../../../clients/tests/e2e/vue-preferences.spec.ts) | IVW-020，VAPP、VCMD、VPREF |
| D-03 主子四档、流式与步骤耗时 | [密度规则](../../../clients/apps/desktop/code/density.ts)、[阅读器时钟](../../../clients/apps/desktop/vue/features/timeline/useStepDurations.ts) | [计时与销毁](../../../clients/tests/unit/vue-step-timing.test.ts)、[主视图](../../../clients/tests/e2e/vue-appearance.spec.ts)、[子视图](../../../clients/tests/e2e/vue-density-timing.spec.ts) | IVW-019，VAPP、VAGT |

这些入口用于复核，不能把脚本存在或模拟桥自测记作整行通过。性能按[测量边界](../../architecture/frontend/state.md#时间线性能与缓存边界)区分协议索引、双内核负载与回收（IVW-021、022）以及真实壳和节点（IVS-009）。真实桥、授权、驱动、安装维护和同版重开分别按适用用例核实。候选尚未完成同版实机和独立验收，旧入口与旧测试继续保留。

## 逐项核销

每行分别记录 Vue 验收与旧实现去向。末列初始为“待核对”，不表示已经完成迁移。一个旧模块承载多项能力时，先核齐所有调用方再删除。

- **新入口**。回归入口先指向旧测试。迁移后关联变更、新实现、新测试和实际结果。保留、重写与调整项通过后在状态列链接验收证据。废弃行为链接取代规格及不可达验证。
- **旧实现与测试**。在末列分别标明源码和测试的去向，可用“已移除”“已迁入”“保留共用”并链接提交或目标。只有独立协议内核、无框架纯逻辑与仍有效的测试可以保留共用。删除路径前把原始依据改为可追溯的历史引用，避免悬空链接。
- **切换**。新入口验收完成不能替代旧实现清退。按[清退验收](overview.md#旧前端清退验收)复查跨功能入口、依赖、产物和首次使用。

## 连接、窗口与导航

| 功能与规格 | 现有实现 | Vue 目标 | 策略 | 长期用例 | 回归入口 | 状态 | 旧实现与测试去向 |
|---|---|---|---|---|---|---|---|
| [协议定序、退订与恢复](../../../openspec/specs/desktop-workbench/spec.md#L9) | `FrameSessionTransport、recovery` | `contract-client` | 保留 | 001、002 | [contract-client-transport](../../../clients/tests/unit/contract-client-transport.test.ts) | 待验证 | 保留旧生产及回归 |
| [多节点连接与断线分类](../../../openspec/specs/desktop-workbench/spec.md#L69) | `MultiNodeSessionManager` | `backend/runtime` | 保留 | 010 | [multinode-client](../../../clients/tests/unit/multinode-client.test.ts) | 待验证 | 保留旧生产及回归 |
| [本机直启、多节点分组](../../../openspec/specs/desktop-workbench/spec.md#L78) | `DesktopWorkbenchApp` | `app、sidebar` | 重写 | 011、038、039 | [desktop-workbench](../../../clients/tests/e2e/desktop-workbench.spec.ts) | 待验证 | 保留旧生产及回归 |
| [根入口、长静默提示与旧预览隔离](../../../openspec/specs/desktop-workbench/spec.md#L334) | `DesktopWorkbenchApp` | `app、shell` | 调整 | 038、039 | [desktop-workbench](../../../clients/tests/e2e/desktop-workbench.spec.ts) | 候选待验 | 保留旧生产及回归 |
| [关窗守护、异常断连、显式重连](../../../openspec/specs/desktop-workbench/spec.md#L55) | `DesktopWorkbenchApp` | `app/runtime、shell` | 重写 | 038、039 | [desktop-workbench](../../../clients/tests/e2e/desktop-workbench.spec.ts) | 待验证 | 保留旧生产及回归 |
| [主题、安全区、图标与别名](../../../openspec/specs/desktop-workbench/spec.md#L123) | `styles` | `ui/styles、icons` | 重写 | 019 | [workbench-shell-foundation](../../../clients/tests/unit/workbench-shell-foundation.test.ts) | 待验证 | 保留旧生产及回归 |
| [三栏转五区、抽屉与焦点栈](../../../openspec/specs/desktop-workbench/spec.md#L132) | `WorkbenchShell、escape-stack` | `shell/layout、overlays` | 调整 | 020 | [workbench-shell](../../../clients/tests/e2e/workbench-shell.spec.ts) | 候选待验 | 保留旧生产及回归 |
| [会话树、目录置顶、筛选、归档与重连](../../../openspec/specs/desktop-workbench/spec.md#L254) | `WorkbenchSidebar` | `sidebar` | 重写 | 028 | [workbench-sidebar](../../../clients/tests/e2e/workbench-sidebar.spec.ts) | 待验证 | 保留旧生产及回归 |
| [活跃状态、防跳台、分键草稿与租约](../../../openspec/specs/desktop-workbench/spec.md#L150) | `workbench-store` | `models、actions` | 重写 | 022、040 | [workbench-store](../../../clients/tests/unit/workbench-store.test.ts) | 待验证 | 保留旧生产及回归 |
| [新建、重命名、派生、归档与删除](../../../openspec/specs/desktop-workbench/spec.md#L272) | `SessionContextMenu、NewSessionModal` | `session` | 重写 | 030、041 | [workbench-sidebar-modals](../../../clients/tests/unit/workbench-sidebar-modals.test.ts) | 待验证 | 保留旧生产及回归 |
| [本机及远程目录浏览](../../../openspec/specs/desktop-workbench/spec.md#L343) | `DirectoryBrowserModal` | `session` | 重写 | 043 | [desktop-workbench](../../../clients/tests/e2e/desktop-workbench.spec.ts) | 待验证 | 保留旧生产及回归 |
| [新建文件夹与嵌套焦点](../../../openspec/specs/desktop-workbench/spec.md#L361) | `DirectoryBrowserModal` | `session、shell/overlays` | 重写 | 045 | [desktop-workbench](../../../clients/tests/e2e/desktop-workbench.spec.ts) | 待验证 | 保留旧生产及回归 |

## 对话、输入与协议投影

| 功能与规格 | 现有实现 | Vue 目标 | 策略 | 长期用例 | 回归入口 | 状态 | 旧实现与测试去向 |
|---|---|---|---|---|---|---|---|
| [零预热、队列与输入焦点](../../../openspec/specs/desktop-workbench/spec.md#L32) | `DesktopWorkbenchApp、ComposerDock` | `conversation` | 重写 | 036、038、039 | [workbench-composer](../../../clients/tests/e2e/workbench-composer.spec.ts) | 待验证 | 保留旧生产及回归 |
| [能力选择、离线保护与零覆写](../../../openspec/specs/desktop-workbench/spec.md#L316) | `CapabilitySelectors、ComposerStatusStack` | `conversation/composer` | 重写 | 036、046 | [workbench-composer](../../../clients/tests/unit/workbench-composer.test.ts) | 待验证 | 保留旧生产及回归 |
| [文件引用、粘贴与附件释放](../../../openspec/specs/desktop-workbench/spec.md#L325) | `AtMentionPopover、ComposerChipsBar` | `conversation/composer` | 重写 | 037 | [workbench-composer](../../../clients/tests/e2e/workbench-composer.spec.ts) | 待验证 | 保留旧生产及回归 |
| [活跃回合单按钮排队与停止](../../../openspec/specs/desktop-workbench/spec.md#L325) | `ComposerActionGroup` | `conversation/composer` | 调整 | 037 | [workbench-composer](../../../clients/tests/e2e/workbench-composer.spec.ts) | 候选待验 | 保留旧生产及回归 |
| [转向按钮、快捷键与命令派发](../../../openspec/specs/desktop-workbench/spec.md#L325) | `ComposerActionGroup、composer-model` | `无` | 废弃 | 037 | [workbench-composer](../../../clients/tests/e2e/workbench-composer.spec.ts) | 候选待验 | 保留旧生产及回归 |
| [外部会话零落库预览与登记](../../../openspec/specs/desktop-workbench/spec.md#L46) | `DirectoryExternalSessions` | `sidebar、actions/session` | 重写 | 038、039 | [external-preview](../../../clients/tests/unit/external-preview.test.ts) | 待验证 | 保留旧生产及回归 |
| [单驱动懒加载与双路径接管](../../../openspec/specs/desktop-workbench/spec.md#L263) | `DirectoryExternalSessions` | `sidebar、actions/session` | 重写 | 029 | [workbench-sidebar](../../../clients/tests/e2e/workbench-sidebar.spec.ts) | 待验证 | 保留旧生产及回归 |
| [外部预览纯附件接管](../../../openspec/specs/desktop-workbench/spec.md#L263) | `composer-model` | `conversation/composer` | 调整 | 029 | [workbench-composer](../../../clients/tests/unit/workbench-composer.test.ts) | 候选待验 | 保留旧生产及回归 |
| [图像与外部会话能力隔离](../../../openspec/specs/desktop-workbench/spec.md#L379) | `composer-model、DirectoryExternalSessions` | `models/capabilities` | 重写 | 048、049、050 | [workbench-composer](../../../clients/tests/unit/workbench-composer.test.ts) | 待验证 | 保留旧生产及回归 |
| [原生结构化审查](../../../openspec/specs/desktop-workbench/spec.md#L352) | `SessionReviewModal` | `session、actions/turn` | 重写 | 044 | [workbench-session-review](../../../clients/tests/e2e/workbench-session-review.spec.ts) | 待验证 | 保留旧生产及回归 |
| [原生恢复提示、失败保稿与重连隔离](../../../openspec/specs/desktop-workbench/spec.md#L407) | `session-recovery` | `session、conversation` | 重写 | 051、052、053、054 | [workbench-session-recovery](../../../clients/tests/e2e/workbench-session-recovery.spec.ts) | 待验证 | 保留旧生产及回归 |
| [增量投影、主子关系与待决聚合](../../../openspec/specs/desktop-workbench/spec.md#L141) | `timeline.ts` | `contract-client、models/timeline` | 重写 | 021 | [contract-client-timeline-recovery](../../../clients/tests/unit/contract-client-timeline-recovery.test.ts) | 待验证 | 保留旧生产及回归 |
| [工具摘要、分页、审批与取消排队徽标](../../../openspec/specs/desktop-workbench/spec.md#L18) | `components/timeline` | `timeline` | 重写 | 003、004、006、018 | [timeline-cards-and-density](../../../clients/tests/unit/timeline-cards-and-density.test.ts) | 待验证 | 保留旧生产及回归 |
| [安全渲染、流式代码与表格](../../../openspec/specs/desktop-workbench/spec.md#L159) | `MarkdownContent` | `ui/content` | 重写 | 023 | [markdown-renderer](../../../clients/tests/unit/markdown-renderer.test.ts) | 待验证 | 保留旧生产及回归 |
| [四档密度、提问、审批与清单](../../../openspec/specs/desktop-workbench/spec.md#L169) | `TimelineView` | `timeline/cards` | 重写 | 023、024、046 | [conversation-timeline](../../../clients/tests/e2e/conversation-timeline.spec.ts) | 待验证 | 保留旧生产及回归 |
| [顶栏、待介入定位与历史锚点](../../../openspec/specs/desktop-workbench/spec.md#L188) | `ConversationCanvas、PendingAttentionBar` | `conversation` | 重写 | 024、046 | [conversation-canvas](../../../clients/tests/unit/conversation-canvas.test.ts) | 待验证 | 保留旧生产及回归 |
| [网页授权确认与未知请求只读提示](../../../openspec/specs/desktop-workbench/spec.md#L370) | `components/timeline` | `timeline/cards` | 重写 | 047 | [conversation-timeline](../../../clients/tests/e2e/conversation-timeline.spec.ts) | 待验证 | 保留旧生产及回归 |

## 协作区、设置与运维

| 功能与规格 | 现有实现 | Vue 目标 | 策略 | 长期用例 | 回归入口 | 状态 | 旧实现与测试去向 |
|---|---|---|---|---|---|---|---|
| [文件筛选、变更与子代理列表](../../../openspec/specs/desktop-workbench/spec.md#L197) | `InspectorPanel` | `stage/files、subagents` | 重写 | 025、026 | [workbench-inspector-model](../../../clients/tests/unit/workbench-inspector-model.test.ts) | 待验证 | 保留旧生产及回归 |
| [双源读取、快照隔离与分段解码](../../../openspec/specs/desktop-workbench/spec.md#L216) | `blob-text-loader、inspector-model` | `backend/transport、models/workspace` | 保留 | 025、026、027 | [workbench-blob-text-loader](../../../clients/tests/unit/workbench-blob-text-loader.test.ts) | 待验证 | 保留旧生产及回归 |
| [审阅入口、差异导航与选区引用](../../../openspec/specs/desktop-workbench/spec.md#L216) | `CodeReviewModal` | `stage/code-review` | 调整 | 025、026、027 | [workbench-inspector](../../../clients/tests/e2e/workbench-inspector.spec.ts) | 候选待验 | 保留旧生产及回归 |
| [子代理详情与返回](../../../openspec/specs/desktop-workbench/spec.md#L240) | `SubagentWorkbenchModal` | `stage/subagents` | 调整 | 027 | [workbench-inspector](../../../clients/tests/e2e/workbench-inspector.spec.ts) | 候选待验 | 保留旧生产及回归 |
| [原始载荷检查器](../../../openspec/specs/desktop-workbench/spec.md#L55) | `RawInspectorDrawer` | `stage/raw-inspector` | 调整 | 038、039 | [workbench-ops-inspector](../../../clients/tests/unit/workbench-ops-inspector.test.ts) | 候选待验 | 保留旧生产及回归 |
| [设置分组与权限导航](../../../openspec/specs/desktop-workbench/spec.md#L281) | `SettingsModal` | `settings` | 调整 | 031、032、033、035、039 | [workbench-settings-command](../../../clients/tests/e2e/workbench-settings-command.spec.ts) | 候选待验 | 保留旧生产及回归 |
| [配对、指纹核对、撤销与重连](../../../openspec/specs/desktop-workbench/spec.md#L87) | `PairingDrawer、EnvironmentsTab` | `settings/environment` | 重写 | 012、039 | [workbench-settings-command](../../../clients/tests/e2e/workbench-settings-command.spec.ts) | 待验证 | 保留旧生产及回归 |
| [网关开关、配对码、审批与设备撤销](../../../openspec/specs/desktop-workbench/spec.md#L96) | `LocalGatewaySection` | `settings/remote` | 重写 | 038、039 | [workbench-settings-command](../../../clients/tests/e2e/workbench-settings-command.spec.ts) | 待验证 | 保留旧生产及回归 |
| [仅通知角色、推送摘要与分级撤销](../../../openspec/specs/desktop-workbench/spec.md#L114) | `LocalGatewaySection、DesktopWorkbenchApp` | `settings/remote、shell` | 重写 | 038、039 | [workbench-settings-command](../../../clients/tests/unit/workbench-settings-command.test.ts) | 待验证 | 保留旧生产及回归 |
| [存储用量、水位与冷态瘦身](../../../openspec/specs/desktop-workbench/spec.md#L105) | `DiagnosticsTab、storage-helpers` | `settings/system` | 重写 | 038、039 | [storage-helpers](../../../clients/tests/unit/storage-helpers.test.ts) | 待验证 | 保留旧生产及回归 |
| [驱动路径、参数、安装指引与环境重载](../../../openspec/specs/desktop-workbench/spec.md#L293) | `HarnessesTab` | `settings/environment` | 重写 | 031、034、038、039、042、046 | [workbench-settings-command](../../../clients/tests/e2e/workbench-settings-command.spec.ts) | 待验证 | 保留旧生产及回归 |
| [集成来源、增删权限与远程隔离](../../../openspec/specs/desktop-workbench/spec.md#L388) | `HarnessesTab` | `settings/environment` | 重写 | WHS-001、WHS-002、WHS-003、WHS-004 | [workbench-settings-command](../../../clients/tests/unit/workbench-settings-command.test.ts) | 待验证 | 保留旧生产及回归 |
| [诊断、维护与备份路径](../../../openspec/specs/desktop-workbench/spec.md#L302) | `DiagnosticsTab` | `settings/system` | 重写 | 031、032、034、035 | [workbench-settings-command](../../../clients/tests/unit/workbench-settings-command.test.ts) | 待验证 | 保留旧生产及回归 |
| [命令中心、快捷键与跨区定位](../../../openspec/specs/desktop-workbench/spec.md#L302) | `CommandCenterModal` | `command-center、shell` | 重写 | 031、032、034、035 | [workbench-settings-command](../../../clients/tests/e2e/workbench-settings-command.spec.ts) | 待验证 | 保留旧生产及回归 |

## 跨功能检查与新增范围

- 除表中场景映射外，回查[原有用例](../../../testing/suites/desktop-workbench/tests.md#cases)中的 005（队列与租约）、007（外部预览）、008、009（运维与生命周期）、013、014、017（网关、存储与通知）。旧面板已清退的部分按现有入口核对有效行为，不恢复已删除的页面。
- 入口与预览逐一对照[冒烟测试](../../../clients/tests/e2e/desktop-smoke.spec.ts)、[安全检查](../../../clients/tests/security-boundaries.test.mjs)和[依赖检查](../../../clients/tests/workspace-boundaries.test.mjs)。另核对关窗、网络唤醒、角色降级和重连，不将模拟预览当成真实宿主证据。
- 阅读宽度、侧栏视图、各节点最近工作目录按[偏好恢复验收](overview.md#偏好恢复验收)验证。候选首次主题、设置页和权限按本次增量执行。
- 协作区任务页与全局用量单列为原型新增范围，暂无等价旧页面。按 VSTG-002、VCARD-001 核对[只读任务投影](../../../clients/apps/desktop/vue/features/stage/projection.ts)与[卡片联动](../../../clients/tests/e2e/vue-cards.spec.ts)。全局用量按 VSYS-001 核对不可用状态，不得用局部历史估算全局结果。
- 入口切换时分别附上双内核、三平台宿主、性能、安全、真实 Harness 和独立验收记录。核对首次使用、停机与同版重开，确保新版本仅含 Vue 入口，单窗口只运行一套订阅与关窗守护。
