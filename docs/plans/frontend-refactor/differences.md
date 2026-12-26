# 前端重构产品差异

对照[工作台规格](../../../openspec/specs/desktop-workbench/spec.md)和[原型](../../prototypes/auriga_agent.html)，逐项在[功能对照表](mapping.md)关联取代规格与验收证据。

## 规格取代顺序

Vue 唯一生产入口和旧前端彻底清退是已确定的技术方向。以下追溯各阶段原约束与取代范围，按 [D-20](../frontend-integration-prep/decisions-needed.md#d-20-立即清退-solidjs) 在同一整合变更执行清退，现行行为见[桌面壳](../../../openspec/specs/desktop-shell/spec.md)和[工作台](../../../openspec/specs/desktop-workbench/spec.md)长期规格。

| 原阶段 | 当时约束 | 取代范围 |
|---|---|---|
| 工程基座编码前 | [桌面壳规格](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-shell/spec.md#L37)要求 SolidJS、旧三层依赖和框架规则，[DESK-006](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/testing/suites/desktop-shell/tests.md#L63)绑定旧控件 | [壳增量](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/specs/desktop-shell/spec.md)改为唯一 Vue 生产入口与隔离预览。采用新模块边界及模板检查，保持两包隔离、无障碍、内容安全和双内核验证 |
| 工作台骨架编码前 | [主题与布局](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L125)和[根入口](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L336)指定默认主题、三栏及旧视图栈 | 确认下表的默认外观、布局、窄窗和 Esc 次序，给出适用入口与断点两侧的行为用例。原型固定场景可以用于对照，不据此改生产默认值 |
| 会话闭环编码前 | [消息渲染](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L165)指定 SolidJS 节点，输入与预览用例依赖旧入口 | 在 Vue 范围改为受控结构渲染，保留不可信内容安全断言。同步单按钮、排队与停止的取代场景，确认纯附件接管规则 |
| 协作与设置编码前 | 审阅、子代理、设置、用量与本地偏好存在行为或数据差异 | 确认返回路径、权限、数据来源及不可用状态。需要新宿主接口或持久化能力时先定义相应契约、迁移与失败用例 |
| 正式切换前 | [工作台规格](../../../openspec/specs/desktop-workbench/spec.md)与旧预览、测试入口仍有绑定 | 确立 Vue 唯一生产入口，移除旧框架强制项及临时双入口约定，逐项迁移仍有效的检查与验收场景 |

## 已确认的输入方向

按[活跃回合的新增消息](../../architecture/backend/harness.md#活跃回合的新增消息)保留单一主按钮和平台排队，不迁移[旧输入区规格](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md#L327)中的转向按钮、快捷键或命令调用。

**取代范围**　[工作台增量](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/specs/desktop-workbench/spec.md)中的「Vue 普通会话输入、共享队列和停止」取代旧输入区的转向入口。按修订后的 WKBN-037 与 VPRM 系列用例核验，外部接管另按 VEXT 验证。

- 运行中有草稿时，主按钮和 Enter 均提交排队。已有 3 条待发消息时保留草稿、附件及引用，不再提交。运行中无草稿时主按钮仍可停止。即使旧节点报告 `supportsSteer: true`，也不出现转向入口，Ctrl/⌘+Enter 不派发消息。

## 源方案差异与本次取代范围

下表记录立项前差异。[整合决策](../frontend-integration-prep/decisions-needed.md)与[工作台增量](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/specs/desktop-workbench/spec.md)已确定 Vue 工作台的默认外观、五区、逐层返回、设置、单按钮和接管正文。历史用量不推算全局统计，窗口偏好按 [ADR-0047](../../architecture/decisions.md#adr-0047-桌面界面偏好由前端本地保存) 执行。原生产约束仅用于追溯。

| 主题 | 原规格或实现 | 原型目标与原始差异 |
|---|---|---|
| 默认外观 | 默认 Obsidian | 原型默认 Daylight，明确首次启动默认值及既有主题偏好的继承 |
| 布局 | 三栏，左右默认宽度 276 / 288 px，左栏 768 px 断点 | 五区，左右面板 264 / 340 px，左栏 809 px、协作区 1140 px 对接断点。明确窄窗抽屉互斥和尺寸恢复 |
| 审阅 | 文件与子代理使用独立弹窗，原始载荷使用抽屉 | 将审阅和原始载荷检查移入协作区并增加任务页，修订返回、Esc 和焦点验收 |
| Esc 调度 | 后进先出焦点栈 | 对照原型确认菜单、内部子状态、模态框、协作区返回、主视图、抽屉与行内编辑的优先级 |
| 设置 | 六标签 | 四组十二页，逐项区分本机界面偏好与业务配置，确认字段范围和权限。长期界面偏好归属已按[偏好归属](../../architecture/frontend/state.md#界面状态归属与偏好恢复)确定 |
| 全局用量 | 已有轮次采样与线程累计量 | 全局按时间、节点和供应商汇总需要核对协议覆盖、去重和完整性。不可将已加载历史推算为全量账本 |
| 外部预览纯附件接管 | `4477b1b0:clients/apps/desktop/src/workbench/composer/composer-model.ts` 第 586 行可生成最小附件说明 | [接管操作](../../../clients/apps/desktop/vue/actions/external.ts)发送时要求用户提供非空白正文，不能自动补文。仅登记传空正文和空附件。普通会话的纯图片与引用按其能力和授权处理 |

上表的差异保留立项时语境。Vue 工作台的启动目标、协作区尺寸和主题名称分别追溯到 D-07、D-08 和 D-10。对照[Vue 实现与验证入口](mapping.md#vue-实现与验证入口)核对代码和用例。正式切换按[清退验收](overview.md#旧前端清退验收)执行。任何额外宿主接口或新的产品行为仍须单独确认。
