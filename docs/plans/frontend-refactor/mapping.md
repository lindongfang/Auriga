# SolidJS 到 Vue 工作台功能迁移对照表

> 本文记录切换前的计划和对照。当前入口、回归及回退依据见[前端架构](../../architecture/frontend/overview.md)、[回归对照](../../../testing/archive/desktop-before-vue/README.md)和[切换证据](../../../testing/evidence/vue-cutover.md)。

本表跟踪[重构方案](overview.md)的迁移范围，不改变产品规则。功能链接指向[桌面长期规格](../../../openspec/specs/desktop-workbench/spec.md)中对应需求及其场景。编号来自[场景与用例映射](../../../testing/suites/desktop-workbench/tests.md#需求关联)，纯数字省略 `WKBN-` 前缀。测试链接是查找旧行为的起点，不能证明整行已覆盖。现有实现名相对[桌面源码](https://github.com/lindongfang/Auriga/tree/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/)或[协议内核](../../../clients/packages/contract-client/src/)，目标功能路径省略 `features/`。

- **保留**指保留有效行为和经审查可复用的框架无关逻辑，验证新接线与原行为一致。所有旧框架实现最终均须退出。**重写**改变实现，保留原行为。**调整**涉及交互或规则变化。**废弃**只移除已明确取代的能力。
- **待验证**表示尚无 Vue 验收证据。**待确认**表示先解决[产品差异](differences.md)。**待同步规格**表示方向已确认，仍需同步 OpenSpec 和测试。表中路径为目标分工，不代表模块已存在。
- 迁移时按场景拆分结果，补记变更编号、新实现与测试链接、平台和证据。保留旧用例到替代场景可追溯。通过后将状态改为带证据链接的“已验证”，废弃项需有取代规格和入口、快捷键、命令均不可达的反例。未执行、失败和受阻单列，不能以旧入口通过代签。

## 逐项核销

`edit-vue-messages` 为 Vue 消息操作栏接入正文复制、时间和模型、受控编辑与确认重发。见[消息单测](../../../clients/tests/unit/vue-messages.test.ts)、[双内核用例](../../../clients/tests/e2e/vue-messages.spec.ts)和[验证边界](../../../testing/guides/vue-workbench.md#消息复制与编辑)。生产入口与真实驱动切换仍待验收。

`stream-vue-timeline` 将[纯解析与着色](../../../clients/apps/desktop-workbench/markdown)迁出旧组件，保留原导出。候选的[时间线视图](../../../clients/apps/desktop-workbench/vue/features/timeline)与[跟随逻辑](../../../clients/apps/desktop-workbench/vue/actions/streams.ts)复用协议索引和恢复状态机。见[定向单测](../../../clients/tests/unit/vue-timeline.test.ts)、[双内核测试](../../../clients/tests/e2e/vue-timeline.spec.ts)和[验证指南](../../../testing/guides/vue-workbench.md#消息跟随与恢复)。

`resolve-vue-gates` 为普通会话主时间线加入[审批与提问操作](../../../clients/apps/desktop-workbench/vue/actions/approval.ts)，包括冒泡来源、表单与本机网页授权。VGAT-001 至 006 对应[单元测试](../../../clients/tests/unit/vue-gates.test.ts)、[双内核测试](../../../clients/tests/e2e/vue-gates.spec.ts)和[验证说明](../../../testing/guides/vue-workbench.md#审批与提问)。完整过程密度、子会话展开与跳转、真实设备和驱动仍待核销。

`manage-vue-sessions` 通过[会话管理页](../../../clients/apps/desktop-workbench/vue/shell/SessionWorkspace.vue)和[操作层](../../../clients/apps/desktop-workbench/vue/actions/management.ts)覆盖普通目录新建、切换、重命名、归档、恢复、确认删除及主会话历史快照。见[单元验证](../../../clients/tests/unit/vue-management.test.ts)与[双内核验证](../../../clients/tests/e2e/vue-management.spec.ts)。最初仅使用测试替身。[Windows 实机](../../../testing/evidence/vue-cutover.md#Windows-文件引用审查与工作树)已补验新建、受管工作树、归档与恢复。

`connect-vue-workbench` 在[候选接线](../../../clients/apps/desktop-workbench/vue/backend/directory.ts)中接入本机和已有远程节点的只读摘要。见[连接测试](../../../clients/tests/unit/vue-directory.test.ts)、[候选双内核测试](../../../clients/tests/e2e/vue-directory.spec.ts)及[真实壳复核步骤](../../../testing/guides/vue-workbench.md#只读宿主候选)。只覆盖下表 010、011 的部分行为，配对和主动重连仍待核销。

每行分别记录 Vue 验收与旧实现去向。末列初始为“待核对”，不表示已经完成迁移。一个旧模块承载多项能力时，先核齐所有调用方再删除。

- **新入口**。回归入口先指向旧测试。迁移后关联变更、新实现、新测试和实际结果。保留、重写与调整项通过后在状态列链接验收证据。废弃行为链接取代规格及不可达验证。
- **旧实现与测试**。在末列分别标明源码和测试的去向，可用“已移除”“已迁入”“保留共用”并链接提交或目标。只有独立协议内核、无框架纯逻辑与仍有效的测试可以保留共用。删除路径前把原始依据改为可追溯的历史引用，避免悬空链接。
- **切换**。新入口验收完成不能替代旧实现清退。按[清退验收](overview.md#旧前端清退验收)复查跨功能入口、依赖、产物和版本回退。

## 预览覆盖

`style-vue-timeline` 在候选接入[窗口外观](../../../clients/apps/desktop-workbench/vue/features/settings/AppearancePanel.vue)与[主子会话密度](../../../clients/apps/desktop-workbench/vue/features/timeline/display.ts)。[VAPP-001 至 003](../../../testing/guides/vue-workbench.md#窗口外观与密度)覆盖窗口内三主题、三种阅读宽度和四档密度。阅读宽度按本机偏好恢复。

`preview-vue-workbench-shell` 已提供[五区示例](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/vue/shell/WorkbenchShell.vue)、[布局与焦点回归](../../../testing/archive/desktop-before-vue/e2e/vue-workbench.spec.ts)和[窗口绑定测试](../../../testing/archive/desktop-before-vue/unit/vue-window.test.ts)。仅覆盖模拟数据下的主题、布局、草稿隔离及资源释放。下表仍追踪正式入口，真实行为验收前不删除旧实现。

## 连接、窗口与导航

| 功能与规格 | 现有实现 | Vue 目标 | 策略 | 长期用例 | 回归入口 | 状态 | 旧实现与测试去向 |
|---|---|---|---|---|---|---|---|
| [协议定序、退订与恢复](../../../openspec/specs/desktop-workbench/spec.md#L9) | `FrameSessionTransport、recovery` | `contract-client` | 保留 | 001、002 | [contract-client-transport](../../../clients/tests/unit/contract-client-transport.test.ts) | [游标、重置与恢复](../../../clients/tests/unit/vue-timeline.test.ts) 合成验证 | 待核对真实断线重放 |
| [多节点连接与断线分类](../../../openspec/specs/desktop-workbench/spec.md#L69) | `MultiNodeSessionManager` | `backend/runtime` | 保留 | 010 | [multinode-client](../../../clients/tests/unit/multinode-client.test.ts) | [多节点与旧事件隔离](../../../clients/tests/unit/vue-directory.test.ts) 合成验证 | 待核对真实网络与 TLS 分类 |
| [本机直启、多节点分组](../../../openspec/specs/desktop-workbench/spec.md#L78) | `DesktopWorkbenchApp` | `app、sidebar` | 重写 | 011、038、039 | [desktop-workbench](../../../testing/archive/desktop-before-vue/e2e/desktop-workbench.spec.ts) | [本机与远端分组](../../../clients/tests/e2e/vue-directory.spec.ts) 合成验证 | 待核对三平台直启 |
| [根入口、长静默提示与旧预览隔离](../../../openspec/specs/desktop-workbench/spec.md#L334) | `DesktopWorkbenchApp` | `app、shell` | 调整 | 038、039 | [desktop-workbench](../../../testing/archive/desktop-before-vue/e2e/desktop-workbench.spec.ts) | [无桥不回退至预览](../../../clients/tests/e2e/vue-directory.spec.ts) 合成验证 | 待核对长静默提醒与生产切换 |
| [关窗守护、异常断连、显式重连](../../../openspec/specs/desktop-workbench/spec.md#L55) | `DesktopWorkbenchApp` | `app/runtime、shell` | 重写 | 038、039 | [desktop-workbench](../../../testing/archive/desktop-before-vue/e2e/desktop-workbench.spec.ts) | [VWIN-001 至 003](../../../clients/tests/e2e/vue-lifecycle.spec.ts)、[Windows 实机](../../../testing/evidence/vue-cutover.md#Windows-目录与窗口生命周期)已验证关窗、停机和重连 | 保留旧入口，待验证异常失联与其他平台 |
| [主题、安全区、图标与别名](../../../openspec/specs/desktop-workbench/spec.md#L123) | `styles` | `ui/styles、icons` | 重写 | 019 | [workbench-shell-foundation](../../../testing/archive/desktop-before-vue/unit/workbench-shell-foundation.test.ts) | [三主题与阅读宽度](../../../clients/tests/e2e/vue-appearance.spec.ts) 合成验证 | 待核对实机安全区与图标一致性 |
| [三栏转五区、抽屉与焦点栈](../../../openspec/specs/desktop-workbench/spec.md#L132) | `WorkbenchShell、escape-stack` | `shell/layout、overlays` | 调整 | 020 | [workbench-shell](../../../testing/archive/desktop-before-vue/e2e/workbench-shell.spec.ts) | [五区、抽屉与还焦](../../../clients/tests/e2e/vue-stage.spec.ts) 合成验证 | 待核对三平台窗口拖拽 |
| [会话树、目录置顶、筛选、归档与重连](../../../openspec/specs/desktop-workbench/spec.md#L254) | `WorkbenchSidebar` | `sidebar` | 重写 | 028 | [workbench-sidebar](../../../testing/archive/desktop-before-vue/e2e/workbench-sidebar.spec.ts)、[vue-sidebar](../../../clients/tests/e2e/vue-sidebar.spec.ts) | 候选已接入，待三平台实机 | 视图和目录状态限当前窗口，待回答只取有效投影，重连另验 |
| [活跃状态、防跳台、分键草稿与租约](../../../openspec/specs/desktop-workbench/spec.md#L150) | `workbench-store` | `models、actions` | 重写 | 022、040 | [workbench-store](../../../testing/archive/desktop-before-vue/unit/workbench-store.test.ts) | [分键草稿与附件](../../../clients/tests/unit/vue-prompts.test.ts) 合成验证 | 待核对真实租约到期与中断 |
| [新建、重命名、派生、归档与删除](../../../openspec/specs/desktop-workbench/spec.md#L272) | `SessionContextMenu、NewSessionModal` | `session` | 重写 | 030、041 | [workbench-sidebar-modals](../../../testing/archive/desktop-before-vue/unit/workbench-sidebar-modals.test.ts) | [VFRK-001 至 003](../../../testing/guides/vue-workbench.md#会话派生与工作树) 及[Windows 实机](../../../testing/evidence/vue-cutover.md#Windows-文件引用审查与工作树)工作树创建、保留和清理 | 保留旧入口，真实派生和彻底删除待验 |
| [本机及远程目录浏览](../../../openspec/specs/desktop-workbench/spec.md#L343) | `DirectoryBrowserModal` | `session` | 重写 | 043 | [desktop-workbench](../../../testing/archive/desktop-before-vue/e2e/desktop-workbench.spec.ts)、[vue-folders](../../../clients/tests/e2e/vue-folders.spec.ts) | [Windows 实机](../../../testing/evidence/vue-cutover.md#Windows-目录与窗口生命周期)已验证本机目录浏览和路径回填 | 保留旧入口，待远端及其他平台实测 |
| [新建文件夹与嵌套焦点](../../../openspec/specs/desktop-workbench/spec.md#L361) | `DirectoryBrowserModal` | `session、shell/overlays` | 重写 | 045 | [desktop-workbench](../../../testing/archive/desktop-before-vue/e2e/desktop-workbench.spec.ts)、[vue-folders](../../../clients/tests/e2e/vue-folders.spec.ts) | [Windows 实机](../../../testing/evidence/vue-cutover.md#Windows-目录与窗口生命周期)已验证本机重名拦截与单层创建 | 保留旧入口，嵌套还焦仅双内核验证 |

## 对话、输入与协议投影

Vue 候选已接入[运行配置](../../../clients/apps/desktop-workbench/vue/features/conversation/composer/RunOptions.vue)。新建与已有会话分别核对默认值、权限和推理强度，见[配置单测](../../../clients/tests/unit/vue-config.test.ts)、[双内核回归](../../../clients/tests/e2e/vue-config.spec.ts)和[验证说明](../../../testing/guides/vue-workbench.md#模型权限与推理强度)。模型服务可用性另验。

Vue 候选的普通会话已接入[输入坞](../../../clients/apps/desktop-workbench/vue/features/conversation/composer/ComposerDock.vue)和[发送操作](../../../clients/apps/desktop-workbench/vue/actions/turn.ts)。`send-vue-prompts` 在该入口以单按钮取代旧转向行为。VPRM-001 至 006 见[单元测试](../../../clients/tests/unit/vue-prompts.test.ts)、[双内核测试](../../../clients/tests/e2e/vue-prompts.spec.ts)与[验证说明](../../../testing/guides/vue-workbench.md#普通会话输入与发送)。生产入口、外部接管和实机验证单列。

`index-client-timeline` 提供[按键读取和增量订阅](../../../clients/packages/contract-client/src/timeline-index.ts)，[逐步回放对照](../../../clients/tests/unit/timeline-index.test.ts)与[压测](../../../clients/tests/bench-timeline.mjs)只覆盖纯协议层。真实宿主和视图订阅仍需独立接线验收。

| 功能与规格 | 现有实现 | Vue 目标 | 策略 | 长期用例 | 回归入口 | 状态 | 旧实现与测试去向 |
|---|---|---|---|---|---|---|---|
| [零预热、队列与输入焦点](../../../openspec/specs/desktop-workbench/spec.md#L32) | `DesktopWorkbenchApp、ComposerDock` | `conversation` | 重写 | 036、038、039 | [workbench-composer](../../../testing/archive/desktop-before-vue/e2e/workbench-composer.spec.ts) | [排队、停止与焦点](../../../clients/tests/e2e/vue-prompts.spec.ts) 合成验证 | 待核对系统输入法与真驱动零预热 |
| [能力选择、离线保护与零覆写](../../../openspec/specs/desktop-workbench/spec.md#L316) | `CapabilitySelectors、ComposerStatusStack` | `conversation/composer` | 重写 | 036、046 | [workbench-composer](../../../testing/archive/desktop-before-vue/unit/workbench-composer.test.ts) | [能力选择与默认值](../../../clients/tests/e2e/vue-config.spec.ts) 合成验证 | 待核对真实驱动参数与离线 |
| [文件引用、粘贴与附件释放](../../../openspec/specs/desktop-workbench/spec.md#L325) | `AtMentionPopover、ComposerChipsBar` | `conversation/composer` | 重写 | 037 | [workbench-composer](../../../testing/archive/desktop-before-vue/e2e/workbench-composer.spec.ts) | [文件与图片](../../../clients/tests/e2e/vue-prompts.spec.ts) 合成验证 | 待核对剪贴板及失联释放 |
| [活跃回合单按钮排队与停止](../../../openspec/specs/desktop-workbench/spec.md#L325) | `ComposerActionGroup` | `conversation/composer` | 调整 | 037、VPRM-005 | [vue-prompts](../../../clients/tests/e2e/vue-prompts.spec.ts) | 候选合成桥 | 待核对 |
| [转向按钮、快捷键与命令派发](../../../openspec/specs/desktop-workbench/spec.md#L325) | `ComposerActionGroup、composer-model` | `无` | 废弃 | 037、VPRM-005 | [vue-prompts](../../../clients/tests/e2e/vue-prompts.spec.ts) | Vue 不迁入 | 待核对 |
| [外部会话零落库预览与登记](../../../openspec/specs/desktop-workbench/spec.md#L46) | `DirectoryExternalSessions` | `sessions/ExternalBrowser、actions/external` | 重写 | 038、039 | [external-preview](../../../testing/archive/desktop-before-vue/unit/external-preview.test.ts) | [VEXT-001 至 003](../../../clients/tests/e2e/vue-external.spec.ts) | 实机待核对 |
| [单驱动懒加载与双路径接管](../../../openspec/specs/desktop-workbench/spec.md#L263) | `DirectoryExternalSessions` | `sidebar、actions/session` | 重写 | 029 | [workbench-sidebar](../../../testing/archive/desktop-before-vue/e2e/workbench-sidebar.spec.ts) | [懒加载、预览与接管](../../../clients/tests/e2e/vue-external.spec.ts) 合成验证 | 待核对真实原生会话接管 |
| [外部预览纯附件接管](../../../openspec/specs/desktop-workbench/spec.md#L263) | `composer-model` | `actions/external` | 调整 | 029 | [workbench-composer](../../../testing/archive/desktop-before-vue/unit/workbench-composer.test.ts) | [VEXT-003](../../../clients/tests/unit/vue-external.test.ts) | 实机待核对 |
| [图像与外部会话能力隔离](../../../openspec/specs/desktop-workbench/spec.md#L379) | `composer-model、DirectoryExternalSessions` | `models/capabilities` | 重写 | 048、049、050 | [workbench-composer](../../../testing/archive/desktop-before-vue/unit/workbench-composer.test.ts) | [附件与节点隔离](../../../clients/tests/unit/vue-external.test.ts) 合成验证 | 待核对多驱动实测 |
| [原生结构化审查](../../../openspec/specs/desktop-workbench/spec.md#L352) | `SessionReviewModal` | `session、actions/turn` | 重写 | 044 | [workbench-session-review](../../../testing/archive/desktop-before-vue/e2e/workbench-session-review.spec.ts) | [VREV-001 至 003](../../../testing/guides/vue-workbench.md#会话原生代码审查) 及[Windows 实机](../../../testing/evidence/vue-cutover.md#Windows-文件引用审查与工作树)真实 Codex 自定义审查 | 保留旧入口，其他目标的真实驱动验收待补 |
| [原生恢复提示、失败保稿与重连隔离](../../../openspec/specs/desktop-workbench/spec.md#L407) | `session-recovery` | `session、conversation` | 重写 | 051、052、053、054 | [workbench-session-recovery](../../../testing/archive/desktop-before-vue/e2e/workbench-session-recovery.spec.ts) | [失败保稿与切换](../../../clients/tests/unit/vue-prompts.test.ts) 合成验证 | [恢复声明与反馈](../../../clients/tests/e2e/vue-context.spec.ts) 合成验证，真实驱动待核对 |
| [增量投影、主子关系与待决聚合](../../../openspec/specs/desktop-workbench/spec.md#L141) | `timeline.ts` | `contract-client、models/timeline` | 重写 | 021 | [contract-client-timeline-recovery](../../../clients/tests/unit/contract-client-timeline-recovery.test.ts) | [增量索引与恢复](../../../clients/tests/unit/vue-timeline.test.ts) 合成验证 | 待核对大历史和跨节点压力 |
| [工具摘要、分页、审批与取消排队徽标](../../../openspec/specs/desktop-workbench/spec.md#L18) | `components/timeline` | `timeline` | 重写 | 003、004、006、018 | [timeline-cards-and-density](../../../testing/archive/desktop-before-vue/unit/timeline-cards-and-density.test.ts) | [取消徽标与消息操作](../../../clients/tests/e2e/vue-messages.spec.ts) 合成验证 | [工具摘要与分段](../../../clients/tests/e2e/vue-tools.spec.ts) 合成验证，审批另见 VGAT |
| [安全渲染、流式代码与表格](../../../openspec/specs/desktop-workbench/spec.md#L159) | `MarkdownContent` | `ui/content` | 重写 | 023 | [markdown-renderer](../../../clients/tests/unit/markdown-renderer.test.ts) | [安全 Markdown 与代码复制](../../../clients/tests/e2e/vue-timeline.spec.ts) 合成验证 | 待核对实机剪贴板 |
| [四档密度、提问、审批与清单](../../../openspec/specs/desktop-workbench/spec.md#L169) | `TimelineView` | `timeline/cards` | 重写 | 023、024、046 | [conversation-timeline](../../../testing/archive/desktop-before-vue/e2e/conversation-timeline.spec.ts) | [提问与审批](../../../clients/tests/e2e/vue-gates.spec.ts) 合成验证 | [清单进度、快照与委派跳转](../../../clients/tests/e2e/vue-cards.spec.ts) 合成验证，另见 VAPP、VSTG |
| [顶栏、待介入定位与历史锚点](../../../openspec/specs/desktop-workbench/spec.md#L188) | `ConversationCanvas、PendingAttentionBar` | `conversation` | 重写 | 024、046 | [conversation-canvas](../../../testing/archive/desktop-before-vue/unit/conversation-canvas.test.ts) | [锚点与待办定位](../../../clients/tests/e2e/vue-appearance.spec.ts) 合成验证 | [顶栏与静默](../../../clients/tests/e2e/vue-context.spec.ts) 合成验证 |
| [网页授权确认与未知请求只读提示](../../../openspec/specs/desktop-workbench/spec.md#L370) | `components/timeline` | `timeline/cards` | 重写 | 047 | [conversation-timeline](../../../testing/archive/desktop-before-vue/e2e/conversation-timeline.spec.ts) | [VGAT-006](../../../clients/tests/e2e/vue-gates.spec.ts) | 待核对 |

## 协作区、设置与运维

管理节点时复用[五区布局](../../../clients/apps/desktop-workbench/vue/shell/layout/WorkbenchLayout.vue)与[协作检查](../../../clients/apps/desktop-workbench/vue/features/stage/SessionStage.vue)。仅覆盖已载入主时间线的计划、变更预览、历史子代理索引及显式投影检查。只读文件审阅见下节，子会话历史与四档展示见[子代理验收](../../../testing/guides/vue-workbench.md#子代理历史)。见[单测](../../../clients/tests/unit/vue-stage.test.ts)与[双内核回归](../../../clients/tests/e2e/vue-stage.spec.ts)。

| 功能与规格 | 现有实现 | Vue 目标 | 策略 | 长期用例 | 回归入口 | 状态 | 旧实现与测试去向 |
|---|---|---|---|---|---|---|---|
| [文件筛选、变更与子代理列表](../../../openspec/specs/desktop-workbench/spec.md#L197) | `InspectorPanel` | `stage/files、subagents` | 重写 | 025、026 | [workbench-inspector-model](../../../testing/archive/desktop-before-vue/unit/workbench-inspector-model.test.ts) | [变更与子代理索引](../../../clients/tests/e2e/vue-stage.spec.ts) 合成验证 | 待核对文件筛选与子代理联动实机 |
| [双源读取、快照隔离与分段解码](../../../openspec/specs/desktop-workbench/spec.md#L216) | `blob-text-loader、inspector-model` | `backend/transport、models/workspace` | 保留 | 025、026、027 | [workbench-blob-text-loader](../../../testing/archive/desktop-before-vue/unit/workbench-blob-text-loader.test.ts) | [VFIL-001、002](../../../clients/tests/unit/vue-files.test.ts) | 待核对 |
| [审阅入口、差异导航与选区引用](../../../openspec/specs/desktop-workbench/spec.md#L216) | `CodeReviewModal` | `stage/code-review` | 调整 | 025、026、027 | [workbench-inspector](../../../testing/archive/desktop-before-vue/e2e/workbench-inspector.spec.ts) | [VFIL-002、003](../../../clients/tests/e2e/vue-files.spec.ts) | 待核对 |
| [子代理详情与返回](../../../openspec/specs/desktop-workbench/spec.md#L240) | `SubagentWorkbenchModal` | `stage/AgentBrowser` | 调整 | 027 | [workbench-inspector](../../../testing/archive/desktop-before-vue/e2e/workbench-inspector.spec.ts) | [VAGT-001 至 003](../../../clients/tests/e2e/vue-agents.spec.ts) | 真实驱动待核对 |
| [原始载荷检查器](../../../openspec/specs/desktop-workbench/spec.md#L55) | `RawInspectorDrawer` | `stage/raw-inspector` | 调整 | 038、039 | [workbench-ops-inspector](../../../testing/archive/desktop-before-vue/unit/workbench-ops-inspector.test.ts) | [VSTG-003](../../../clients/tests/e2e/vue-stage.spec.ts) | 待核对 |
| [设置分组与权限导航](../../../openspec/specs/desktop-workbench/spec.md#L281) | `SettingsModal` | `settings` | 调整 | 031、032、033、035、039 | [workbench-settings-command](../../../testing/archive/desktop-before-vue/e2e/workbench-settings-command.spec.ts) | [VSYS-001](../../../clients/tests/e2e/vue-system.spec.ts) | 待核对 |
| [配对、指纹核对、撤销与重连](../../../openspec/specs/desktop-workbench/spec.md#L87) | `PairingDrawer、EnvironmentsTab` | `settings/environment` | 重写 | 012、039 | [workbench-settings-command](../../../testing/archive/desktop-before-vue/e2e/workbench-settings-command.spec.ts) | [VNOD-001 至 003](../../../clients/tests/e2e/vue-nodes.spec.ts) | 待核对 |
| [网关开关、配对码、审批与设备撤销](../../../openspec/specs/desktop-workbench/spec.md#L96) | `LocalGatewaySection` | `settings/remote` | 重写 | 038、039 | [workbench-settings-command](../../../testing/archive/desktop-before-vue/e2e/workbench-settings-command.spec.ts) | [VGWY-001 至 003](../../../clients/tests/e2e/vue-gateway.spec.ts)、[Windows 回环开关及签发](../../../testing/evidence/vue-cutover.md#原生启动和回环网关) | 待跨设备审批和撤销实测 |
| [仅通知角色、推送摘要与分级撤销](../../../openspec/specs/desktop-workbench/spec.md#L114) | `LocalGatewaySection、DesktopWorkbenchApp` | `settings/remote、shell` | 重写 | 038、039 | [workbench-settings-command](../../../testing/archive/desktop-before-vue/unit/workbench-settings-command.test.ts) | [VGWY-002、003](../../../clients/tests/unit/vue-gateway.test.ts) | 待核对 |
| [存储用量、水位与冷态瘦身](../../../openspec/specs/desktop-workbench/spec.md#L105) | `DiagnosticsTab、storage-helpers` | `settings/system` | 重写 | 038、039 | [storage-helpers](../../../testing/archive/desktop-before-vue/unit/storage-helpers.test.ts) | [VSYS-002](../../../clients/tests/unit/vue-system.test.ts) | 待核对 |
| [驱动路径、参数、安装指引与环境重载](../../../openspec/specs/desktop-workbench/spec.md#L293) | `HarnessesTab` | `settings/environment` | 重写 | 031、034、038、039、042、046 | [workbench-settings-command](../../../testing/archive/desktop-before-vue/e2e/workbench-settings-command.spec.ts) | [VDRV-001 至 003](../../../clients/tests/e2e/vue-drivers.spec.ts) | 待核对 |
| [集成来源、增删权限与远程隔离](../../../openspec/specs/desktop-workbench/spec.md#L388) | `HarnessesTab` | `settings/environment` | 重写 | WHS-001、WHS-002、WHS-003、WHS-004 | [workbench-settings-command](../../../testing/archive/desktop-before-vue/unit/workbench-settings-command.test.ts) | [VDRV-001 至 003](../../../clients/tests/unit/vue-drivers.test.ts) | 待核对 |
| [诊断、维护与备份路径](../../../openspec/specs/desktop-workbench/spec.md#L302) | `DiagnosticsTab` | `settings/system` | 重写 | 031、032、034、035 | [workbench-settings-command](../../../testing/archive/desktop-before-vue/unit/workbench-settings-command.test.ts) | [VSYS-001 至 003](../../../clients/tests/e2e/vue-system.spec.ts) | 待核对 |
| [命令中心、快捷键与跨区定位](../../../openspec/specs/desktop-workbench/spec.md#L302) | `CommandCenterModal` | `command-center、shell` | 重写 | 031、032、034、035 | [workbench-settings-command](../../../testing/archive/desktop-before-vue/e2e/workbench-settings-command.spec.ts) | [VCMD-001 至 003](../../../testing/guides/vue-workbench.md#会话命令中心) 会话、文件、外观和设置 | 保留旧入口，派生见 VFRK-001，原生审查见 VREV-001 至 003 |

### Vue 文件审阅

[文件页](../../../clients/apps/desktop-workbench/vue/features/stage/FileBrowser.vue)与[代码审阅](../../../clients/apps/desktop-workbench/vue/features/stage/CodeReview.vue)支持实时与快照、源码与 Split、选区引用。两个入口复用[纯差异算法](../../../clients/apps/desktop-workbench/code/diff-engine.ts)。[单测](../../../clients/tests/unit/vue-files.test.ts)与[双内核检查](../../../clients/tests/e2e/vue-files.spec.ts)使用合成数据，三平台旁路实机另验。

## 候选与生产入口差距

2026-12-13 对照旧端与候选的 43 行迁移清单。各行记录已覆盖的局部场景和后续复核范围，不将测试文件存在视作功能等价。此次对照以 `1b9012a4` 为基线，包含 `complete-vue-settings` 的新增项。

- **接口覆盖**。从[客户端合同](../../../clients/packages/contract-client/src/generated/contract.ts)提取 46 个命令名，分别核对旧端源码（排除 mock 和 preview）与[候选桥](../../../clients/apps/desktop-workbench/vue/backend/)中的字符串引用。旧端命中 43 个，候选命中 42 个。仅旧端引用的 `session_steer` 已按[输入差异](differences.md)退出。两端均未直接引用 `device_approve`、`push_target_register`、`push_target_unregister`。命令名核对不能证明权限、数据、交互或实际派发等价。
- **会话上下文**。[VCTX-001 至 004](../../../clients/tests/e2e/vue-context.spec.ts)与[状态测试](../../../clients/tests/unit/vue-context.test.ts)覆盖[原生恢复](../../../openspec/specs/desktop-workbench/spec.md#L407)、静默提醒、顶栏详情与取消排队后的正文回填。
- **消息引用**。[前缀解析](../../../clients/apps/desktop-workbench/vue/shared/messageReferences.ts)与[实时定位回归](../../../clients/tests/e2e/vue-references.spec.ts)覆盖普通主会话用户消息、精确路径、行号与返回路径。[Windows 实机](../../../testing/evidence/vue-cutover.md#Windows-文件引用审查与工作树)已核对改动后的实时内容和行号，远端断连仍待实测。
- **设置**。[工作台页](../../../clients/apps/desktop-workbench/vue/features/settings/WorkbenchPanel.vue)已承接旧会话策略、快捷键及候选版本摘要。[VSET-001 至 003](../../../clients/tests/e2e/vue-settings.spec.ts)验证当前窗口内新建预选、面板切换与受限角色。桌面通知、免打扰、系统授权、防休眠尚无宿主控制接口，全局用量没有完整来源。网关的通知角色与推送绑定摘要不代表本机可弹出系统通知。
- **切换条件**。保留 SolidJS 生产入口与旧回归。[候选采样记录](../../../testing/evidence/vue-cutover.md)覆盖双内核合成负载、缓存回收与 Windows 兼容版本回退。[真实驱动复验](../../../testing/evidence/harness-verification.md#Vue-候选真实驱动复验)覆盖指定模型回复、重启恢复和停止。[真实交互验收](../../../testing/evidence/harness-verification.md#Vue-真实工具审批与附件)在 Windows 上验证了文件选择发送，以及同进程和跨宿主重启的命令审批。还需补三平台原生窗口完整验收、性能预算和发布安装包回退证据，再逐模块清退旧代码。

## 跨功能检查与新增范围

- 除表中场景映射外，回查[原有用例](../../../testing/suites/desktop-workbench/tests.md#cases)中的 005（队列与租约）、007（外部预览）、008、009（运维与生命周期）、013、014、017（网关、存储与通知）。旧面板已清退的部分按现有入口核对有效行为，不恢复已删除的页面。
- 入口与预览逐一对照[冒烟测试](../../../testing/archive/desktop-before-vue/e2e/desktop-smoke.spec.ts)、[安全检查](../../../clients/tests/security-boundaries.test.mjs)和[依赖检查](../../../clients/tests/workspace-boundaries.test.mjs)。另核对关窗、网络唤醒、角色降级和重连，不将模拟预览当成真实宿主证据。
- 2026-12-14 用户决定由前端管理偏好。按 [ADR-0042](../../architecture/decisions.md#adr-0042-桌面界面偏好由前端本地保存) 继承同源旧键，原生安装包跨版本恢复需单独验收。
- 阅读宽度、侧栏视图、本机最近工作目录（远端仅在当前连接内复用）按[偏好迁移验收](overview.md#偏好迁移验收)验证。[设置导航与系统运维](../../../testing/guides/vue-workbench.md#设置与系统运维)已在候选按四组十二页组织。保留原有字段、权限与数据来源。主题、密度和工作树预选仅限当前窗口。
- 已确认审阅、原始载荷和任务进入协作区，Esc 逐层返回并还焦。外部会话接管必须补充正文，普通会话仍允许纯附件。参见[外部会话验证说明](../../../testing/guides/vue-workbench.md#外部会话)。
- 协作区任务页沿用已载入的最新主会话清单，见[卡片与协作区验收](../../../testing/guides/vue-workbench.md#卡片与协作区)。全局用量缺少完整来源时标为不可用，不得用局部历史估算全局结果。
- 入口切换时分别附上双内核、三平台宿主、性能、安全、真实 Harness 和独立验收记录。核对已验证旧版本的回退路径，确保新版本仅含 Vue 入口，单窗口只运行一套订阅与关窗守护。
