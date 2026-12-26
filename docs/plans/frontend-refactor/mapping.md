# SolidJS 到 Vue 工作台功能迁移对照表

本表跟踪[重构方案](overview.md)的迁移范围。原需求出自[桌面长期规格](../../../openspec/specs/desktop-workbench/spec.md)，原编号来自[场景与用例映射](../../../testing/suites/desktop-workbench/tests.md#需求关联)，纯数字省略 `WKBN-` 前缀。原实现名相对 `4477b1b0:clients/apps/desktop/src/` 或[协议内核](../../../clients/packages/contract-client/src/)。现行测试链接用于定位有效断言，不代表该行已通过。

- **保留**指保留有效行为和经审查可复用的框架无关逻辑，验证新接线与原行为一致。旧框架实现已清退。**重写**改变实现，保留原行为。**调整**涉及交互或规则变化。**废弃**只移除已明确取代的能力。
- **待验证**表示对应场景尚未完成同版验收。当前代码和测试定位见[实现与验证入口](#vue-实现与验证入口)，产品差异及适用范围见[规格取代顺序](differences.md#规格取代顺序)。
- 迁移时按场景拆分结果，补记变更编号、新实现与测试链接、平台和证据。保留旧用例到替代场景可追溯。通过后将状态改为带证据链接的“已验证”，废弃项需有取代规格和入口、快捷键、命令均不可达的反例。未执行、失败和受阻单列，不能以旧入口通过代签。

## 整合时的适用范围

`d194c78e` 的 [37 项需求](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md)及其[原测试](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/testing/suites/desktop-workbench/tests.md)用于追溯。以 `fc0232cf` 为 Vue 来源，[工作台增量](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/specs/desktop-workbench/spec.md)及[壳增量](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/specs/desktop-shell/spec.md)用于唯一生产入口及隔离预览。被取代的场景按 [D-20](../frontend-integration-prep/decisions-needed.md#d-20-立即清退-solidjs) 和本次增量执行。下表登记来源和去向，执行结果仅查[同版验收记录](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md)。原场景标题保留迁移前的技术名称，按[长期规格](../../../openspec/specs/desktop-workbench/spec.md)核验用户可观察的行为。下方状态列保留迁移时的逐项进度，最终判定见[WP7 签收](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#wp7-同轮终判-016f8341)。

### 原生产及候选对照

原 54 行映射中 40 行相同，12 行在源分支重新分配，2 行旧入口专属。保留全部 56 个原用例，包括源分支移除的 WKBN-038/039 和仅路径有差异的 WKBN-031/036/048。前缀代表所列 Vue 系列，个别编号表示专项。目录、颜色、渲染节点及快捷键以 Vue 增量为准。

| 原场景 | 原用例 | Vue 对照 | 处理 |
|---|---|---|---|
| 传输内核并发指令、退订清理、`StreamLagged` 恢复与多节点状态归并 | WKBN-001、WKBN-002 | CTI、VTLM | 保留 |
| 大输出按需加载、只读折叠、子会话展开、严格审批与恶意输出零执行 | WKBN-003、WKBN-004、WKBN-006 | VTOOL、VAGT、VGAT、VTLM | 保留 |
| 未派发已取消排队提示词保留原文与状态徽章安全渲染 | WKBN-018 | VCTX-004 | 保留 |
| 会话树零进程首屏、共享队列、临时附件租约释放与双内核焦点零丢失 | WKBN-038、WKBN-039 | VPRM、VSMS | 保留原映射并补 Vue 专项 |
| 新建会话、冷会话切换、聚焦输入框与键入草稿全程零预热脉冲 | WKBN-036、WKBN-038、WKBN-039 | VPRM、VCFG | 保留原映射并补 Vue 专项 |
| 外部原生会话分页列举、不支持降级提示、防 XSS 只读预览与登记切入主会话 | WKBN-038、WKBN-039 | VEXT | 保留原映射并补 Vue 专项 |
| 宿主运维面板权限裁剪、脱敏诊断、一致性备份向导、停机确认与 `RawInspector` | WKBN-038、WKBN-039 | VSYS、VSTG | 保留原映射并补 Vue 专项 |
| 关窗活跃确认弹窗、异常断连显式重连与双内核新面板防溢出零退化 | WKBN-038、WKBN-039 | VWIN | 保留原映射并补 Vue 专项 |
| 多节点内核隔离调度、独立重连与错误分类上报 | WKBN-010 | VNOD、VPRD | 保留 |
| 默认直启本机与多节点分组侧栏在双内核下无溢出渲染 | WKBN-011、WKBN-038、WKBN-039 | VSBR、VPRD | 保留原映射并补 Vue 专项 |
| 粘贴配对码验证指纹提交 2A 配对、状态轮询反馈与重连删除 | WKBN-012、WKBN-039 | VNOD | 保留原映射并补 Vue 专项 |
| 宿主运维面板热启远程网关、签发配对码、核对指纹审批 2A 请求与撤销设备 | WKBN-038、WKBN-039 | VGWY | 保留原映射并补 Vue 专项 |
| 本机与远程节点存储账单展示、软水位提示、二次确认瘦身及远程权限严格裁剪 | WKBN-038、WKBN-039 | VSYS | 保留原映射并补 Vue 专项 |
| `local_owner` 审批 `notifier` 2A 请求、核查脱敏绑定摘要、按角色分级撤销及 `remote_client` 视图隔离 | WKBN-038、WKBN-039 | VGWY、VSYS | 保留原映射并补 Vue 专项 |
| 三套主题切换、旧别名兼容映射、三平台安全区与受控单色图标零模糊渲染 | WKBN-019 | VAPP、VPRD | 按 D-10 验名称与检索 |
| 三栏拖拽钳位与双击复位、断点收起抽屉零溢出、LIFO 逐层剥离与外围守护挂接 | WKBN-020 | VPRD-002 | 三栏由五区取代，验证尺寸、逐层返回与真实桥 |
| 历史分页与实时流式增量全字段投影及嵌套孙会话待决门禁聚合冒泡 | WKBN-021 | CTI、VTLM、VAGT | 保留 |
| 活跃回合状态机闭环、筛选态防跳台、跨会话草稿与四类租约释放、零落库外部预览及确定性 Mock 契约覆盖 | WKBN-022、WKBN-040 | VPRM、VSBR、VEXT | 保留 |
| CRLF 归一化、流式未闭合代码块词法高亮与危险链接安全降级 | WKBN-023 | VTLM | 验受控 Vue 节点 |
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
| 本机远程网关热启确认、配对码倒计时与 2A 最小权限角色降级及分级撤销 | WKBN-031、WKBN-033、WKBN-035、WKBN-039 | VGWY | 保留原映射并补 Vue 专项 |
| 四要素极简驱动卡片、Windows 批处理拦截、只读安装指引与远程权限隐藏 | WKBN-031、WKBN-034、WKBN-038、WKBN-039、WKBN-042、WKBN-046 | VDRV | 保留原映射并补 Vue 专项 |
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

| 原用例 | 整合验收须核对的行为 | Vue 用例 |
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

- [时间线与恢复测试](../../../clients/tests/unit/contract-client-timeline-recovery.test.ts)保留协议用例，IMB-QA-02、IMB-QA-03、IMB-TECH-02 和 IMB-QA-04 改用[共享索引](../../../clients/packages/contract-client/src/timeline-index.ts)，分别核对同名条目、主子游标、截断预览与换代。另核 CTI、VTLM、IVW-008、009 的接线和反例。
- [协议传输](../../../clients/tests/unit/contract-client-transport.test.ts)、[历史协议样本](../../../clients/tests/unit/history-wire.test.ts)、[多节点](../../../clients/tests/unit/multinode-client.test.ts)和[时间线索引](../../../clients/tests/unit/timeline-index.test.ts)不依赖旧源码。生产与预览的正反构建顺序和反例见[产物隔离检查](../../../clients/tests/production-build.test.mjs)。核对实际模块图、懒加载块、预览隔离和唯一正式入口。
- [驱动凭据隔离检查](../../../crates/node/tests/agy_acp_guardrails.rs)按实际生产目录覆盖 Vue 入口、单文件组件、共享模块和原生代码。检查缺失入口、组件漏扫和命中禁止项的反例。连同 [UI 缺陷模板](../../../.github/ISSUE_TEMPLATE/ai-ui-qa-bug.yml)和[扫描配置](../../../.gitleaks.toml)逐条核对历史引用。全历史仍有效的固定样本需保留原依据，不能扩大例外。

### Vue 源用例去向

按 `git show fc0232cf:testing/suites/desktop-workbench/tests.md` 的需求关联定位 30 个新增标题、87 个场景和 106 个新增本套件用例。另查该版本 `testing/suites/desktop-shell/tests.md` 中 VPRD-001、006、007。VPRD-001 由 IVS 核对单一 Vue 默认生产图与预览隔离。VPRD-006、007 只用于追溯源用例。保留适用的实机和同版制品条件，不用模拟桥代签。按 [D-19](../frontend-integration-prep/decisions-needed.md#d-19-仅交付-vue) 取消旧版迁移与回退，改验 IVS-016 首次使用和同版重开。DESK-006、022 和 Windows 交付增量不退役。增量内新增的回执、恢复、详情、节点与窗口边界按[本次独立用例](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/tests.md)执行。

| 源需求 | 场景数 | 源编号 | Vue 生产去向 |
|---|---:|---|---|
| 平台中立五区布局、窄视口自适应与逐层返回 | 1 | VPRD-002 | 按 D-08 更新协作区尺寸 |
| 时间线范围快照与增量订阅 | 3 | CTI-001、CTI-002、CTI-003、CTI-004、CTI-005、CTI-006 | 同名需求，适用于正式入口 |
| Vue 会话管理与历史快照 | 3 | VSMS-001、VSMS-002、VSMS-003、VSMS-006、VSMS-008、VSMS-004、VSMS-005、VSMS-007 | 按 D-04、D-07 与 P-02/03 适配 |
| Vue 的安全消息与实时跟随 | 4 | VTLM-001、VTLM-007、VTLM-002、VTLM-003、VTLM-008、VTLM-004、VTLM-005、VTLM-006、VTLM-009 | 同名需求，适用于正式入口 |
| Vue 普通会话输入、共享队列和停止 | 4 | VPRM-001、VPRM-005、VPRM-002、VPRM-003、VPRM-006、VPRM-004 | 同名需求，适用于正式入口 |
| Vue 的显式审批与回答 | 3 | VGAT-001、VGAT-002、VGAT-004、VGAT-003、VGAT-005、VGAT-006 | 同名需求，适用于正式入口 |
| Vue 会话模型与权限配置 | 3 | VCFG-001、VCFG-002、VCFG-003 | 同名需求，适用于正式入口 |
| Vue 五区布局与协作检查 | 3 | VSTG-001、VSTG-002、VSTG-003 | 同名需求，适用于正式入口 |
| Vue 协作区只读文件审阅 | 3 | VFIL-001、VFIL-002、VFIL-003 | 同名需求，适用于正式入口 |
| Vue 子代理历史与协作往返 | 3 | VAGT-001、VAGT-002、VAGT-003 | 按新协议正序读取 |
| Vue 外部会话浏览与接管 | 3 | VEXT-001、VEXT-002、VEXT-003 | 同名需求，适用于正式入口 |
| Vue 设置导航与系统运维 | 3 | VSYS-001、VSYS-002、VSYS-003 | 同名需求，适用于正式入口 |
| Vue 本机智能体驱动设置 | 3 | VDRV-001、VDRV-002、VDRV-003 | 同名需求，适用于正式入口 |
| Vue 本机网关和信任设备管理 | 3 | VGWY-001、VGWY-002、VGWY-003 | 按 P-01 核对回执与列表 |
| Vue 桌面远程连接管理 | 3 | VNOD-001、VNOD-002、VNOD-003 | 同名需求，适用于正式入口 |
| Vue 关窗和本机运维 | 3 | VWIN-001、VWIN-002、VWIN-003 | 同名需求，适用于正式入口 |
| Vue 窗口外观与过程密度 | 3 | VAPP-001、VAPP-002、VAPP-003 | 同名需求，适用于正式入口 |
| Vue 会话工作台命令中心 | 3 | VCMD-001、VCMD-002、VCMD-003 | 同名需求，适用于正式入口 |
| Vue 会话原生代码审查 | 3 | VREV-001、VREV-002、VREV-003 | 同名需求，适用于正式入口 |
| Vue 会话派生与受管工作树 | 3 | VFRK-001、VFRK-002、VFRK-003 | 同名需求，适用于正式入口 |
| Vue 节点会话侧栏导航 | 3 | VSBR-001、VSBR-002、VSBR-003 | 同名需求，适用于正式入口 |
| Vue 前端本机偏好恢复 | 2 | VPREF-001、VPREF-002 | 同名需求，适用于正式入口 |
| Vue 受控工作目录选择 | 3 | VFLD-001、VFLD-002、VFLD-003 | 同名需求，适用于正式入口 |
| Vue 消息复制与历史编辑 | 3 | VMSG-001、VMSG-002、VMSG-003 | 同名需求，适用于正式入口 |
| Vue 工作台通用设置与可用性 | 3 | VSET-001、VSET-002、VSET-003 | 同名需求，适用于正式入口 |
| Vue 会话上下文与未发送输入 | 4 | VCTX-001、VCTX-002、VCTX-003、VCTX-004 | 同名需求，适用于正式入口 |
| Vue 主会话用户消息的工作区引用 | 2 | VREF-001、VREF-002 | 同名需求，适用于正式入口 |
| Vue 主子时间线工具输出 | 2 | VTOOL-001、VTOOL-002 | 同名需求，适用于正式入口 |
| Vue 时间线与协作区卡片联动 | 3 | VCARD-001、VCARD-002、VCARD-003 | 同名需求，适用于正式入口 |
| Vue 五区生产工作台 | 2 | VPRD-003、VPRD-005、VPRD-006、VPRD-002、VPRD-004 | 唯一生产图和完整五区行为 |

## Vue 实现与验证入口

下表补充 `integrate-vue-workbench` 的代码和检查入口，保留上文原始映射与下文逐项追溯。P 编号查[协议适配](../frontend-integration-prep/integration-plan.md)，D 编号查[整合决策](../frontend-integration-prep/decisions-needed.md)，IVW 与 IVS 查[本次验收用例](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/tests.md)。P-01 至 P-07 还须按 IVW-004 同时核对[类型合同](../../../clients/tests/contract-types.test.ts)与生产和预览的实际消费者。

| 对照范围 | Vue 与共享实现 | 可执行检查入口 | 关联用例 |
|---|---|---|---|
| D-20 唯一生产与预览隔离 | [桌面构建配置](../../../clients/apps/desktop/vite.config.ts)、[窗口装配](../../../clients/apps/desktop/vue/App.vue) | [源码边界](../../../clients/tests/vue-boundaries.test.mjs)、[构建输出](../../../clients/tests/production-build.test.mjs)、[生产](../../../clients/tests/e2e/vue-production.spec.ts)、[预览](../../../clients/tests/e2e/vue-preview.spec.ts)、[默认包](../../../testing/ci/windows/workbench.test.mjs) | IVS-002 至 005、013，VPRD-001、DESK-006 |
| D-07 首次目标、手选与换连 | [目录模型](../../../clients/apps/desktop/vue/models/directory.ts)、[连接路由](../../../clients/apps/desktop/vue/backend/directory.ts) | [远程帧与退订](../../../clients/tests/unit/vue-directory-remote.test.ts)、[选点与断线](../../../clients/tests/e2e/vue-directory.spec.ts) | IVW-001、004，IVS-010、012 |
| P-01 配对回执与授权清单 | [网关接口](../../../clients/apps/desktop/vue/backend/api/gateway.ts)、[设备复核](../../../clients/apps/desktop/vue/actions/gateway.ts) | [回执错配](../../../clients/tests/unit/vue-gateway.test.ts)、[撤销推送](../../../clients/tests/e2e/vue-gateway.spec.ts) | IVW-002，VGWY |
| P-02、P-03 精简创建、改名和配置回执 | [会话操作](../../../clients/apps/desktop/vue/actions/management.ts)、[命令适配](../../../clients/apps/desktop/vue/backend/api/index.ts) | [会话](../../../clients/tests/unit/vue-management.test.ts)、[配置](../../../clients/tests/unit/vue-config.test.ts)、[派生](../../../clients/tests/unit/vue-fork.test.ts) | IVW-003、012，VSMS、VCFG、VFRK |
| P-04、D-12 结果未知与已认领附件 | [回合操作](../../../clients/apps/desktop/vue/actions/turn.ts)、[外部接管](../../../clients/apps/desktop/vue/actions/external.ts) | [未知回执](../../../clients/tests/unit/vue-receipts.test.ts)、[草稿](../../../clients/tests/e2e/vue-prompts.spec.ts)、[接管](../../../clients/tests/e2e/vue-external.spec.ts) | IVW-003、017、018，VPRM、VEXT |
| P-05 文件变更可用性与截断 | [清单与双源读取](../../../clients/apps/desktop/vue/features/stage/files.ts)、[文件浏览](../../../clients/apps/desktop/vue/features/stage/FileBrowser.vue) | [三态清单](../../../clients/tests/e2e/vue-workspace-lists.spec.ts)、[快照与实时审阅](../../../clients/tests/e2e/vue-files.spec.ts) | IVW-005、023，VFIL |
| P-06 结构化展示、原文与消息操作 | [详情读取](../../../clients/apps/desktop/vue/actions/history-detail.ts)、[字段展示](../../../clients/apps/desktop/vue/features/timeline/HistoryDetail.vue)、[回退重发](../../../clients/apps/desktop/vue/actions/revision.ts) | [分段与回看](../../../clients/tests/e2e/vue-history-detail.spec.ts)、[回填](../../../clients/tests/unit/vue-history-detail-refill.test.ts)、[编辑](../../../clients/tests/unit/vue-messages.test.ts) | IVW-006、007、010、011，VMSG、VCTX-004 |
| P-06、P-07 同键异锚与增量订阅 | [协议索引](../../../clients/packages/contract-client/src/timeline-index.ts)、[主阅读窗口](../../../clients/apps/desktop/vue/features/timeline/window.ts) | [索引对照](../../../clients/tests/unit/timeline-index.test.ts)、[投影负载](../../../clients/tests/bench-timeline.mjs) | CTI-001 至 006，VTLM |
| P-07 普通翻页、展开域补齐与共同边界 | [页链](../../../clients/apps/desktop/vue/actions/history-chain.ts)、[跟随](../../../clients/apps/desktop/vue/actions/streams.ts)、[协议恢复](../../../clients/packages/contract-client/src/recovery.ts) | [协议反例](../../../clients/tests/unit/contract-client-timeline-recovery.test.ts)、[主子页提交](../../../clients/tests/unit/vue-timeline.test.ts)、[子会话](../../../clients/tests/e2e/vue-agents.spec.ts) | IVW-008、009、011，VAGT |
| D-08 协作区与审阅的独立宽度 | [尺寸计算](../../../clients/apps/desktop/vue/shell/layout/sizing.ts)、[工作台](../../../clients/apps/desktop/vue/shell/SessionWorkspace.vue) | [边界值](../../../clients/tests/unit/vue-layout-width.test.ts)、[三栏分别复位、审阅默认 660 px、上限 700 px 与缩窗恢复](../../../clients/tests/e2e/vue-layout-width.spec.ts) | WKBN-020、VPRD-002、VSTG-001 |
| D-09、D-10 语义样式、主题与旧名检索 | [主题变量](../../../clients/apps/desktop/vue/ui/theme.css)、[主题名和别名](../../../clients/apps/desktop/vue/models/appearance.ts)、[命令中心](../../../clients/apps/desktop/vue/shell/CommandCenter.vue) | [窗口与阅读宽度](../../../clients/tests/e2e/vue-appearance.spec.ts)、[新旧名称](../../../clients/tests/e2e/vue-commands.spec.ts)、[偏好](../../../clients/tests/e2e/vue-preferences.spec.ts) | IVW-020，VAPP、VCMD、VPREF |
| D-03 主子四档、流式与步骤耗时 | [密度规则](../../../clients/apps/desktop/code/density.ts)、[阅读器时钟](../../../clients/apps/desktop/vue/features/timeline/useStepDurations.ts) | [计时与销毁](../../../clients/tests/unit/vue-step-timing.test.ts)、[主视图](../../../clients/tests/e2e/vue-appearance.spec.ts)、[子视图](../../../clients/tests/e2e/vue-density-timing.spec.ts) | IVW-019，VAPP、VAGT |

这些入口用于复核，不能把脚本存在或模拟桥自测记作整行通过。性能按[测量边界](../../architecture/frontend/state.md#时间线性能与缓存边界)区分协议索引、双内核负载与回收（IVW-021、022）以及真实壳和节点（IVS-009）。真实桥、授权、驱动、安装维护和同版重开分别按适用用例核实。D-20 允许清退先行，[后端专项](../frontend-integration-prep/backend-blockers.md)按 D-17、D-18 验证回放和详情。NPKG-Q01 按 D-21 核拒绝提示与保稿。

## 逐项核销

下表按用户行为列出 Vue 或共享实现、回归入口和旧文件去向。每行的“待验证”表示同版独立验收尚未完成。原测试可用 `git show <提交>:<路径>` 追溯，不再构建旧前端。

- **功能验证**　保留、重写与调整项按原编号和本次增量逐项复验。废弃行为需有取代依据及入口、快捷键、命令均不可达的反例。对照[执行记录](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md)核实受测提交、平台、结果和证据，不能由相邻通过项推定。
- **移除检查**　按[清退验收](overview.md#旧前端清退验收)复查入口、依赖、产物和首次使用。旧实现与专属检查的移除不改变原版实测结果，保留共享内核、可复用的纯逻辑和有效断言。

## 连接、窗口与导航

| 原功能与规格 | 原实现 | Vue 与共享实现 | 策略 | 长期用例 | 回归入口 | 状态 | 旧实现与测试去向 |
|---|---|---|---|---|---|---|---|
| [协议定序、退订与恢复](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L9) | `FrameSessionTransport、recovery` | [transport.ts](../../../clients/packages/contract-client/src/transport.ts)、[recovery.ts](../../../clients/packages/contract-client/src/recovery.ts) | 保留 | 001、002 | [contract-client-transport.test.ts](../../../clients/tests/unit/contract-client-transport.test.ts) | 待验证 | 保留共享传输与回归 |
| [多节点连接与断线分类](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L69) | `MultiNodeSessionManager` | [multinode.ts](../../../clients/packages/contract-client/src/multinode.ts)、[directory.ts](../../../clients/apps/desktop/vue/backend/directory.ts) | 保留 | 010 | [multinode-client.test.ts](../../../clients/tests/unit/multinode-client.test.ts)、[vue-directory.spec.ts](../../../clients/tests/e2e/vue-directory.spec.ts) | 待验证 | 保留共享协调器与回归，Vue 接线 |
| [本机直启、多节点分组](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L78) | `DesktopWorkbenchApp` | [App.vue](../../../clients/apps/desktop/vue/App.vue)、[SessionWorkspace.vue](../../../clients/apps/desktop/vue/shell/SessionWorkspace.vue) | 重写 | 011、038、039 | [vue-directory.spec.ts](../../../clients/tests/e2e/vue-directory.spec.ts)、[vue-sidebar.spec.ts](../../../clients/tests/e2e/vue-sidebar.spec.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/e2e/desktop-workbench.spec.ts` |
| [根入口、长静默提示与旧预览隔离](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L334) | `DesktopWorkbenchApp` | [main.ts](../../../clients/apps/desktop/vue/main.ts)、[App.vue](../../../clients/apps/desktop/vue/App.vue) | 调整 | 038、039 | [vue-production.spec.ts](../../../clients/tests/e2e/vue-production.spec.ts)、[vue-context.spec.ts](../../../clients/tests/e2e/vue-context.spec.ts)、[vue-directory.spec.ts](../../../clients/tests/e2e/vue-directory.spec.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/e2e/desktop-workbench.spec.ts` |
| [关窗守护、异常断连、显式重连](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L55) | `DesktopWorkbenchApp` | [lifecycle.ts](../../../clients/apps/desktop/vue/app/runtime/lifecycle.ts)、[nodes.ts](../../../clients/apps/desktop/vue/actions/nodes.ts) | 重写 | 038、039 | [vue-lifecycle.spec.ts](../../../clients/tests/e2e/vue-lifecycle.spec.ts)、[vue-nodes.spec.ts](../../../clients/tests/e2e/vue-nodes.spec.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/e2e/desktop-workbench.spec.ts` |
| [主题、安全区、图标与别名](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L123) | `styles` | [theme.css](../../../clients/apps/desktop/vue/ui/theme.css)、[WorkbenchIcon.vue](../../../clients/apps/desktop/vue/ui/WorkbenchIcon.vue) | 重写 | 019 | [vue-production.spec.ts](../../../clients/tests/e2e/vue-production.spec.ts)、[vue-appearance.spec.ts](../../../clients/tests/e2e/vue-appearance.spec.ts)、[vue-commands.spec.ts](../../../clients/tests/e2e/vue-commands.spec.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/unit/workbench-shell-foundation.test.ts` |
| [三栏转五区、抽屉与焦点栈](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L132) | `WorkbenchShell、escape-stack` | [WorkbenchLayout.vue](../../../clients/apps/desktop/vue/shell/layout/WorkbenchLayout.vue)、[PanelDivider.vue](../../../clients/apps/desktop/vue/shell/layout/PanelDivider.vue) | 调整 | 020 | [vue-layout-width.spec.ts](../../../clients/tests/e2e/vue-layout-width.spec.ts)、[vue-layout-regressions.spec.ts](../../../clients/tests/e2e/vue-layout-regressions.spec.ts)、[vue-stage.spec.ts](../../../clients/tests/e2e/vue-stage.spec.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/e2e/workbench-shell.spec.ts` |
| [会话树、目录置顶、筛选、归档与重连](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L254) | `WorkbenchSidebar` | [sidebar.ts](../../../clients/apps/desktop/vue/shell/sidebar.ts)、[sidebar.ts](../../../clients/apps/desktop/vue/models/sidebar.ts) | 重写 | 028 | [vue-sidebar.spec.ts](../../../clients/tests/e2e/vue-sidebar.spec.ts)、[vue-nodes.spec.ts](../../../clients/tests/e2e/vue-nodes.spec.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/e2e/workbench-sidebar.spec.ts` |
| [活跃状态、防跳台、分键草稿与租约](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L150) | `workbench-store` | [draft.ts](../../../clients/apps/desktop/vue/models/draft.ts)、[turn.ts](../../../clients/apps/desktop/vue/actions/turn.ts) | 重写 | 022、040 | [vue-session-recovery.spec.ts](../../../clients/tests/e2e/vue-session-recovery.spec.ts)、[vue-sidebar.spec.ts](../../../clients/tests/e2e/vue-sidebar.spec.ts)、[vue-attachments.test.ts](../../../clients/tests/unit/vue-attachments.test.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/unit/workbench-store.test.ts` |
| [新建、重命名、派生、归档与删除](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L272) | `SessionContextMenu、NewSessionModal` | [SessionEditor.vue](../../../clients/apps/desktop/vue/features/sessions/SessionEditor.vue)、[management.ts](../../../clients/apps/desktop/vue/actions/management.ts) | 重写 | 030、041 | [vue-management.spec.ts](../../../clients/tests/e2e/vue-management.spec.ts)、[vue-fork.spec.ts](../../../clients/tests/e2e/vue-fork.spec.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/unit/workbench-sidebar-modals.test.ts` |
| [本机及远程目录浏览](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L343) | `DirectoryBrowserModal` | [FolderPicker.vue](../../../clients/apps/desktop/vue/features/sessions/FolderPicker.vue) | 重写 | 043 | [vue-folders.spec.ts](../../../clients/tests/e2e/vue-folders.spec.ts)、[vue-folders.test.ts](../../../clients/tests/unit/vue-folders.test.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/e2e/desktop-workbench.spec.ts` |
| [新建文件夹与嵌套焦点](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L361) | `DirectoryBrowserModal` | [FolderPicker.vue](../../../clients/apps/desktop/vue/features/sessions/FolderPicker.vue)、[FocusLoop.vue](../../../clients/apps/desktop/vue/ui/FocusLoop.vue) | 重写 | 045 | [vue-folders.spec.ts](../../../clients/tests/e2e/vue-folders.spec.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/e2e/desktop-workbench.spec.ts` |

## 对话、输入与协议投影

| 原功能与规格 | 原实现 | Vue 与共享实现 | 策略 | 长期用例 | 回归入口 | 状态 | 旧实现与测试去向 |
|---|---|---|---|---|---|---|---|
| [零预热、队列与输入焦点](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L32) | `DesktopWorkbenchApp、ComposerDock` | [ComposerDock.vue](../../../clients/apps/desktop/vue/features/conversation/composer/ComposerDock.vue)、[turn.ts](../../../clients/apps/desktop/vue/actions/turn.ts) | 重写 | 036、038、039 | [vue-prompts.spec.ts](../../../clients/tests/e2e/vue-prompts.spec.ts)、[vue-input-boundary.spec.ts](../../../clients/tests/e2e/vue-input-boundary.spec.ts)、[vue-dreg.spec.ts](../../../clients/tests/e2e/vue-dreg.spec.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/e2e/workbench-composer.spec.ts` |
| [能力选择、离线保护与零覆写](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L316) | `CapabilitySelectors、ComposerStatusStack` | [RunOptions.vue](../../../clients/apps/desktop/vue/features/conversation/composer/RunOptions.vue)、[turn.ts](../../../clients/apps/desktop/vue/actions/turn.ts) | 重写 | 036、046 | [vue-config.spec.ts](../../../clients/tests/e2e/vue-config.spec.ts)、[vue-native-options.spec.ts](../../../clients/tests/e2e/vue-native-options.spec.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/unit/workbench-composer.test.ts` |
| [文件引用、粘贴与附件释放](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L325) | `AtMentionPopover、ComposerChipsBar` | [AttachmentPreview.vue](../../../clients/apps/desktop/vue/features/conversation/composer/AttachmentPreview.vue)、[references.ts](../../../clients/apps/desktop/vue/shared/references.ts) | 重写 | 037 | [vue-references.spec.ts](../../../clients/tests/e2e/vue-references.spec.ts)、[vue-prompts.spec.ts](../../../clients/tests/e2e/vue-prompts.spec.ts)、[vue-attachments.test.ts](../../../clients/tests/unit/vue-attachments.test.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/e2e/workbench-composer.spec.ts` |
| [活跃回合单按钮排队与停止](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L325) | `ComposerActionGroup` | [ComposerDock.vue](../../../clients/apps/desktop/vue/features/conversation/composer/ComposerDock.vue)、[turn.ts](../../../clients/apps/desktop/vue/actions/turn.ts) | 调整 | 037 | [vue-prompts.spec.ts](../../../clients/tests/e2e/vue-prompts.spec.ts)、[vue-input-boundary.spec.ts](../../../clients/tests/e2e/vue-input-boundary.spec.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/e2e/workbench-composer.spec.ts` |
| [转向按钮、快捷键与命令派发](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L325) | `ComposerActionGroup、composer-model` | [ComposerDock.vue](../../../clients/apps/desktop/vue/features/conversation/composer/ComposerDock.vue) | 废弃 | 037 | [vue-input-boundary.spec.ts](../../../clients/tests/e2e/vue-input-boundary.spec.ts) | 待验证 | 转向入口、快捷键与派发移除，保留禁止派发断言。原测试 `4477b1b0:clients/tests/e2e/workbench-composer.spec.ts` |
| [外部会话零落库预览与登记](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L46) | `DirectoryExternalSessions` | [ExternalBrowser.vue](../../../clients/apps/desktop/vue/features/sessions/ExternalBrowser.vue)、[external.ts](../../../clients/apps/desktop/vue/actions/external.ts) | 重写 | 038、039 | [vue-external.spec.ts](../../../clients/tests/e2e/vue-external.spec.ts)、[vue-external.test.ts](../../../clients/tests/unit/vue-external.test.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/unit/external-preview.test.ts` |
| [单驱动懒加载与双路径接管](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L263) | `DirectoryExternalSessions` | [ExternalBrowser.vue](../../../clients/apps/desktop/vue/features/sessions/ExternalBrowser.vue)、[external.ts](../../../clients/apps/desktop/vue/actions/external.ts) | 重写 | 029 | [vue-external.spec.ts](../../../clients/tests/e2e/vue-external.spec.ts)、[vue-native-options.spec.ts](../../../clients/tests/e2e/vue-native-options.spec.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/e2e/workbench-sidebar.spec.ts` |
| [外部预览纯附件接管](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L263) | `composer-model` | [external.ts](../../../clients/apps/desktop/vue/actions/external.ts) | 调整 | 029 | [vue-external.spec.ts](../../../clients/tests/e2e/vue-external.spec.ts)、[vue-external.test.ts](../../../clients/tests/unit/vue-external.test.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/unit/workbench-composer.test.ts` |
| [图像与外部会话能力隔离](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L379) | `composer-model、DirectoryExternalSessions` | [draft.ts](../../../clients/apps/desktop/vue/models/draft.ts)、[external.ts](../../../clients/apps/desktop/vue/actions/external.ts) | 重写 | 048、049、050 | [vue-prompts.spec.ts](../../../clients/tests/e2e/vue-prompts.spec.ts)、[vue-external.spec.ts](../../../clients/tests/e2e/vue-external.spec.ts)、[vue-attachments.test.ts](../../../clients/tests/unit/vue-attachments.test.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/unit/workbench-composer.test.ts` |
| [原生结构化审查](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L352) | `SessionReviewModal` | [ReviewDialog.vue](../../../clients/apps/desktop/vue/features/conversation/ReviewDialog.vue)、[native-review.ts](../../../clients/apps/desktop/vue/shared/native-review.ts) | 重写 | 044 | [vue-review.spec.ts](../../../clients/tests/e2e/vue-review.spec.ts)、[vue-review.test.ts](../../../clients/tests/unit/vue-review.test.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/e2e/workbench-session-review.spec.ts` |
| [原生恢复提示、失败保稿与重连隔离](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L407) | `session-recovery` | [SessionContext.vue](../../../clients/apps/desktop/vue/features/sessions/SessionContext.vue)、[streams.ts](../../../clients/apps/desktop/vue/actions/streams.ts) | 重写 | 051、052、053、054 | [vue-session-recovery.spec.ts](../../../clients/tests/e2e/vue-session-recovery.spec.ts)、[vue-context.spec.ts](../../../clients/tests/e2e/vue-context.spec.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/e2e/workbench-session-recovery.spec.ts` |
| [增量投影、主子关系与待决聚合](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L141) | `timeline.ts` | [timeline-index.ts](../../../clients/packages/contract-client/src/timeline-index.ts)、[timeline.ts](../../../clients/apps/desktop/vue/models/timeline.ts) | 重写 | 021 | [contract-client-timeline-recovery.test.ts](../../../clients/tests/unit/contract-client-timeline-recovery.test.ts)、[timeline-index.test.ts](../../../clients/tests/unit/timeline-index.test.ts)、[vue-timeline.test.ts](../../../clients/tests/unit/vue-timeline.test.ts) | 待验证 | 保留共享投影和协议用例，主子域断言转入共享索引 |
| [工具摘要、分页、审批与取消排队徽标](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L18) | `components/timeline` | [ToolCard.vue](../../../clients/apps/desktop/vue/features/timeline/ToolCard.vue)、[GateCard.vue](../../../clients/apps/desktop/vue/features/timeline/GateCard.vue) | 重写 | 003、004、006、018 | [vue-tools.spec.ts](../../../clients/tests/e2e/vue-tools.spec.ts)、[vue-gates.spec.ts](../../../clients/tests/e2e/vue-gates.spec.ts)、[vue-context.spec.ts](../../../clients/tests/e2e/vue-context.spec.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/unit/timeline-cards-and-density.test.ts` |
| [安全渲染、流式代码与表格](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L159) | `MarkdownContent` | [MarkdownText.vue](../../../clients/apps/desktop/vue/ui/MarkdownText.vue)、[CodeFence.vue](../../../clients/apps/desktop/vue/ui/CodeFence.vue) | 重写 | 023 | [vue-timeline.spec.ts](../../../clients/tests/e2e/vue-timeline.spec.ts)、[vue-table.spec.ts](../../../clients/tests/e2e/vue-table.spec.ts)、[vue-markdown-renderer.test.ts](../../../clients/tests/unit/vue-markdown-renderer.test.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/unit/markdown-renderer.test.ts` |
| [四档密度、提问、审批与清单](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L169) | `TimelineView` | [appearance.ts](../../../clients/apps/desktop/vue/models/appearance.ts)、[QuestionForm.vue](../../../clients/apps/desktop/vue/features/timeline/QuestionForm.vue) | 重写 | 023、024、046 | [vue-appearance.spec.ts](../../../clients/tests/e2e/vue-appearance.spec.ts)、[vue-gates.spec.ts](../../../clients/tests/e2e/vue-gates.spec.ts)、[vue-cards.spec.ts](../../../clients/tests/e2e/vue-cards.spec.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/e2e/conversation-timeline.spec.ts` |
| [顶栏、待介入定位与历史锚点](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L188) | `ConversationCanvas、PendingAttentionBar` | [SessionWorkspace.vue](../../../clients/apps/desktop/vue/shell/SessionWorkspace.vue)、[TimelineReader.vue](../../../clients/apps/desktop/vue/features/timeline/TimelineReader.vue) | 重写 | 024、046 | [vue-context.spec.ts](../../../clients/tests/e2e/vue-context.spec.ts)、[vue-appearance.spec.ts](../../../clients/tests/e2e/vue-appearance.spec.ts)、[vue-timeline.spec.ts](../../../clients/tests/e2e/vue-timeline.spec.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/unit/conversation-canvas.test.ts` |
| [网页授权确认与未知请求只读提示](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L370) | `components/timeline` | [GateCard.vue](../../../clients/apps/desktop/vue/features/timeline/GateCard.vue)、[approval.ts](../../../clients/apps/desktop/vue/actions/approval.ts) | 重写 | 047 | [vue-gates.spec.ts](../../../clients/tests/e2e/vue-gates.spec.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/e2e/conversation-timeline.spec.ts` |

## 协作区、设置与运维

| 原功能与规格 | 原实现 | Vue 与共享实现 | 策略 | 长期用例 | 回归入口 | 状态 | 旧实现与测试去向 |
|---|---|---|---|---|---|---|---|
| [文件筛选、变更与子代理列表](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L197) | `InspectorPanel` | [FileBrowser.vue](../../../clients/apps/desktop/vue/features/stage/FileBrowser.vue)、[AgentBrowser.vue](../../../clients/apps/desktop/vue/features/stage/AgentBrowser.vue) | 重写 | 025、026 | [vue-workspace-lists.spec.ts](../../../clients/tests/e2e/vue-workspace-lists.spec.ts)、[vue-agents.spec.ts](../../../clients/tests/e2e/vue-agents.spec.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/unit/workbench-inspector-model.test.ts` |
| [双源读取、快照隔离与分段解码](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L216) | `blob-text-loader、inspector-model` | [blob.ts](../../../clients/apps/desktop/vue/backend/blob.ts)、[files.ts](../../../clients/apps/desktop/vue/features/stage/files.ts) | 保留 | 025、026、027 | [vue-files.spec.ts](../../../clients/tests/e2e/vue-files.spec.ts)、[vue-files.test.ts](../../../clients/tests/unit/vue-files.test.ts)、[vue-workspace-lists.spec.ts](../../../clients/tests/e2e/vue-workspace-lists.spec.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/unit/workbench-blob-text-loader.test.ts` |
| [审阅入口、差异导航与选区引用](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L216) | `CodeReviewModal` | [CodeReview.vue](../../../clients/apps/desktop/vue/features/stage/CodeReview.vue) | 调整 | 025、026、027 | [vue-files.spec.ts](../../../clients/tests/e2e/vue-files.spec.ts)、[vue-references.spec.ts](../../../clients/tests/e2e/vue-references.spec.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/e2e/workbench-inspector.spec.ts` |
| [子代理详情与返回](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L240) | `SubagentWorkbenchModal` | [AgentBrowser.vue](../../../clients/apps/desktop/vue/features/stage/AgentBrowser.vue)、[ChildTimeline.vue](../../../clients/apps/desktop/vue/features/timeline/ChildTimeline.vue) | 调整 | 027 | [vue-agents.spec.ts](../../../clients/tests/e2e/vue-agents.spec.ts)、[vue-cards.spec.ts](../../../clients/tests/e2e/vue-cards.spec.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/e2e/workbench-inspector.spec.ts` |
| [原始载荷检查器](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L55) | `RawInspectorDrawer` | [SessionStage.vue](../../../clients/apps/desktop/vue/features/stage/SessionStage.vue) | 调整 | 038、039 | [vue-stage.spec.ts](../../../clients/tests/e2e/vue-stage.spec.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/unit/workbench-ops-inspector.test.ts` |
| [设置分组与权限导航](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L281) | `SettingsModal` | [SettingsCenter.vue](../../../clients/apps/desktop/vue/features/settings/SettingsCenter.vue)、[settings.ts](../../../clients/apps/desktop/vue/shared/settings.ts) | 调整 | 031、032、033、035、039 | [vue-settings.spec.ts](../../../clients/tests/e2e/vue-settings.spec.ts)、[vue-system.spec.ts](../../../clients/tests/e2e/vue-system.spec.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/e2e/workbench-settings-command.spec.ts` |
| [配对、指纹核对、撤销与重连](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L87) | `PairingDrawer、EnvironmentsTab` | [NodesPanel.vue](../../../clients/apps/desktop/vue/features/settings/NodesPanel.vue)、[nodes.ts](../../../clients/apps/desktop/vue/actions/nodes.ts) | 重写 | 012、039 | [vue-nodes.spec.ts](../../../clients/tests/e2e/vue-nodes.spec.ts)、[vue-nodes.test.ts](../../../clients/tests/unit/vue-nodes.test.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/e2e/workbench-settings-command.spec.ts` |
| [网关开关、配对码、审批与设备撤销](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L96) | `LocalGatewaySection` | [GatewayPanel.vue](../../../clients/apps/desktop/vue/features/settings/GatewayPanel.vue)、[gateway.ts](../../../clients/apps/desktop/vue/actions/gateway.ts) | 重写 | 038、039 | [vue-gateway.spec.ts](../../../clients/tests/e2e/vue-gateway.spec.ts)、[vue-gateway.test.ts](../../../clients/tests/unit/vue-gateway.test.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/e2e/workbench-settings-command.spec.ts` |
| [仅通知角色、推送摘要与分级撤销](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L114) | `LocalGatewaySection、DesktopWorkbenchApp` | [GatewayPanel.vue](../../../clients/apps/desktop/vue/features/settings/GatewayPanel.vue)、[gateway.ts](../../../clients/apps/desktop/vue/actions/gateway.ts) | 重写 | 038、039 | [vue-gateway.spec.ts](../../../clients/tests/e2e/vue-gateway.spec.ts)、[vue-system.spec.ts](../../../clients/tests/e2e/vue-system.spec.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/unit/workbench-settings-command.test.ts` |
| [存储用量、水位与冷态瘦身](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L105) | `DiagnosticsTab、storage-helpers` | [SettingsCenter.vue](../../../clients/apps/desktop/vue/features/settings/SettingsCenter.vue)、[system.ts](../../../clients/apps/desktop/vue/actions/system.ts) | 重写 | 038、039 | [vue-system.spec.ts](../../../clients/tests/e2e/vue-system.spec.ts)、[vue-system.test.ts](../../../clients/tests/unit/vue-system.test.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/unit/storage-helpers.test.ts` |
| [驱动路径、参数、安装指引与环境重载](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L293) | `HarnessesTab` | [DriversPanel.vue](../../../clients/apps/desktop/vue/features/settings/DriversPanel.vue)、[drivers.ts](../../../clients/apps/desktop/vue/actions/drivers.ts) | 重写 | 031、034、038、039、042、046 | [vue-drivers.spec.ts](../../../clients/tests/e2e/vue-drivers.spec.ts)、[vue-drivers.test.ts](../../../clients/tests/unit/vue-drivers.test.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/e2e/workbench-settings-command.spec.ts` |
| [集成来源、增删权限与远程隔离](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L388) | `HarnessesTab` | [DriversPanel.vue](../../../clients/apps/desktop/vue/features/settings/DriversPanel.vue)、[drivers.ts](../../../clients/apps/desktop/vue/actions/drivers.ts) | 重写 | WHS-001、WHS-002、WHS-003、WHS-004 | [vue-drivers.spec.ts](../../../clients/tests/e2e/vue-drivers.spec.ts)、[vue-drivers.test.ts](../../../clients/tests/unit/vue-drivers.test.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/unit/workbench-settings-command.test.ts` |
| [诊断、维护与备份路径](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L302) | `DiagnosticsTab` | [SettingsCenter.vue](../../../clients/apps/desktop/vue/features/settings/SettingsCenter.vue)、[system.ts](../../../clients/apps/desktop/vue/actions/system.ts) | 重写 | 031、032、034、035 | [vue-system.spec.ts](../../../clients/tests/e2e/vue-system.spec.ts)、[vue-system.test.ts](../../../clients/tests/unit/vue-system.test.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/unit/workbench-settings-command.test.ts` |
| [命令中心、快捷键与跨区定位](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L302) | `CommandCenterModal` | [CommandCenter.vue](../../../clients/apps/desktop/vue/shell/CommandCenter.vue)、[commands.ts](../../../clients/apps/desktop/vue/shared/commands.ts) | 重写 | 031、032、034、035 | [vue-commands.spec.ts](../../../clients/tests/e2e/vue-commands.spec.ts)、[vue-commands.test.ts](../../../clients/tests/unit/vue-commands.test.ts) | 待验证 | 旧实现与专属测试移除，改验 Vue。原测试 `4477b1b0:clients/tests/e2e/workbench-settings-command.spec.ts` |

## 跨功能检查与新增范围

- 除表中场景映射外，回查[原有用例](../../../testing/suites/desktop-workbench/tests.md#cases)中的 005（队列与租约）、007（外部预览）、008、009（运维与生命周期）、013、014、017（网关、存储与通知）。旧面板已清退的部分按现有入口核对有效行为，不恢复已删除的页面。
- 入口与预览逐一对照[生产根](../../../clients/tests/e2e/vue-production.spec.ts)、[无桥与旧参数](../../../clients/tests/e2e/vue-directory.spec.ts)、[只读预览](../../../clients/tests/e2e/vue-preview.spec.ts)、[安全检查](../../../clients/tests/security-boundaries.test.mjs)和[依赖检查](../../../clients/tests/workspace-boundaries.test.mjs)。另核对关窗、网络唤醒、角色降级和重连，不将模拟预览当成真实宿主证据。
- 阅读宽度、侧栏视图、本机最近工作目录按[偏好恢复验收](overview.md#偏好恢复验收)验证。首次主题、设置页和权限按本次增量执行。
- 协作区任务页与全局用量单列为原型新增范围，暂无等价旧页面。按 VSTG-002、VCARD-001 核对[只读任务投影](../../../clients/apps/desktop/vue/features/stage/projection.ts)与[卡片联动](../../../clients/tests/e2e/vue-cards.spec.ts)。按 VSYS-001、VSET-003 核对全局用量。没有完整数据源时不显示占位或统计入口，不请求或用局部历史估算全局用量。
- 入口切换时分别附上双内核、三平台宿主、性能、安全、真实 Harness 和独立验收记录。核对首次使用、停机与同版重开，确保新版本仅含 Vue 入口，单窗口只运行一套订阅与关窗守护。
