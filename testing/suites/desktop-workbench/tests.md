# desktop-workbench 长期验收套件

- 对应长期规格：openspec/specs/desktop-workbench/spec.md
- Stable IDs: WKBN-001, WKBN-002, WKBN-003, WKBN-004, WKBN-005, WKBN-006, WKBN-007, WKBN-008, WKBN-009, WKBN-010, WKBN-011, WKBN-012, WKBN-013, WKBN-014, WKBN-017, WKBN-018, WKBN-019, WKBN-020, WKBN-021, WKBN-022, WKBN-023, WKBN-024, WKBN-025, WKBN-026, WKBN-027, WKBN-028, WKBN-029, WKBN-030, WKBN-031, WKBN-032, WKBN-033, WKBN-034, WKBN-035, WKBN-036, WKBN-037, WKBN-038, WKBN-039, WKBN-040, WKBN-041, WKBN-042, WKBN-043, WKBN-044, WKBN-045, WKBN-046, WKBN-047, WKBN-048, WKBN-049, WKBN-050, WHS-001, WHS-002, WHS-003, WHS-004, WKBN-051, WKBN-052, WKBN-053, WKBN-054, VWSH-001, VWSH-002, VWSH-003, VWSH-004, VWSH-005, VWSH-006, CTI-001, CTI-002, CTI-003, CTI-004, CTI-005, CTI-006, VCON-001, VCON-002, VCON-003, VCON-004, VCON-005, VCON-006, VCON-007, VCON-008, VSMS-001, VSMS-002, VSMS-003, VSMS-004, VSMS-005, VSMS-006, VSMS-007, VSMS-008, VTLM-001, VTLM-002, VTLM-003, VTLM-004, VTLM-005, VTLM-006, VTLM-007, VTLM-008, VTLM-009, VPRM-001, VPRM-002, VPRM-003, VPRM-004, VPRM-005, VPRM-006, VGAT-001, VGAT-002, VGAT-003, VGAT-004, VGAT-005, VGAT-006, VCFG-001, VCFG-002, VCFG-003, VSTG-001, VSTG-002, VSTG-003, VFIL-001, VFIL-002, VFIL-003, VAGT-001, VAGT-002, VAGT-003, VEXT-001, VEXT-002, VEXT-003, VSYS-001, VSYS-002, VSYS-003, VDRV-001, VDRV-002, VDRV-003, VGWY-001, VGWY-002, VGWY-003, VNOD-001, VNOD-002, VNOD-003, VWIN-001, VWIN-002, VWIN-003, VAPP-001, VAPP-002, VAPP-003, VCMD-001, VCMD-002, VCMD-003, VREV-001, VREV-002, VREV-003, VFRK-001, VFRK-002, VFRK-003, VSBR-001, VSBR-002, VSBR-003, VFLD-001, VFLD-002, VFLD-003, VMSG-001, VMSG-002, VMSG-003, VSET-001, VSET-002, VSET-003, VCTX-001, VCTX-002, VCTX-003, VCTX-004, VREF-001, VREF-002, VTOOL-001, VTOOL-002, VCARD-001, VCARD-002, VCARD-003, VPREF-001, VPREF-002
- Source definitions: openspec/changes/archive/2026-12-04-m3-client-kernel-and-workbench/tests.md, openspec/changes/archive/2026-12-04-m3-workbench-ops-and-verification/tests.md, openspec/changes/archive/2026-12-05-m4-desktop-multinode-and-remote-mode/tests.md, openspec/changes/archive/2026-12-05-m5-notifier-ui-and-schema-probe/tests.md, openspec/changes/archive/2026-12-05-transcript-tiered-compaction-and-storage-ops/tests.md, openspec/changes/archive/2026-12-06-fix-queued-prompt-lifecycle/tests.md, openspec/changes/archive/2026-12-06-workbench-composer-f05/tests.md, openspec/changes/archive/2026-12-06-workbench-inspector-f06/tests.md, openspec/changes/archive/2026-12-06-workbench-integration-i01/tests.md, openspec/changes/archive/2026-12-06-workbench-settings-command-f07/tests.md, openspec/changes/archive/2026-12-06-workbench-shell-f01/tests.md, openspec/changes/archive/2026-12-06-workbench-sidebar-f03/tests.md, openspec/changes/archive/2026-12-06-workbench-store-f02/tests.md, openspec/changes/archive/2026-12-06-workbench-timeline-f04/tests.md, openspec/changes/archive/2026-12-07-contract-cleanup-cln01/tests.md, openspec/changes/archive/2026-12-07-workbench-simplify-fe01/tests.md, openspec/changes/archive/2026-12-08-host-create-directory-388/tests.md, openspec/changes/archive/2026-12-08-host-list-directories-356/tests.md, openspec/changes/archive/2026-12-08-workbench-session-review-352/tests.md, openspec/changes/archive/2026-12-09-desktop-direct-local-startup-387/tests.md, openspec/changes/archive/2026-12-10-p3-qa1-harness-alignment-428/tests.md, openspec/changes/archive/2026-12-11-acp-url-elicitation-reverse-notice-420/tests.md, openspec/changes/archive/2026-12-12-align-harness-settings-source/tests.md, openspec/changes/archive/2026-12-12-harness-capabilities-session-options-498/tests.md, openspec/changes/archive/2026-12-12-workbench-session-recovery/tests.md, openspec/changes/archive/2026-12-13-adopt-vue-external/tests.md, openspec/changes/archive/2026-12-13-browse-vue-folders/tests.md, openspec/changes/archive/2026-12-13-complete-vue-settings/tests.md, openspec/changes/archive/2026-12-13-configure-vue-drivers/tests.md, openspec/changes/archive/2026-12-13-configure-vue-sessions/tests.md, openspec/changes/archive/2026-12-13-connect-vue-cards/tests.md, openspec/changes/archive/2026-12-13-connect-vue-nodes/tests.md, openspec/changes/archive/2026-12-13-connect-vue-workbench/tests.md, openspec/changes/archive/2026-12-13-edit-vue-messages/tests.md, openspec/changes/archive/2026-12-13-fork-vue-sessions/tests.md, openspec/changes/archive/2026-12-13-guard-vue-window/tests.md, openspec/changes/archive/2026-12-13-index-client-timeline/tests.md, openspec/changes/archive/2026-12-13-integrate-vue-stage/tests.md, openspec/changes/archive/2026-12-13-link-vue-references/tests.md, openspec/changes/archive/2026-12-13-load-vue-tools/tests.md, openspec/changes/archive/2026-12-13-manage-vue-gateway/tests.md, openspec/changes/archive/2026-12-13-manage-vue-sessions/tests.md, openspec/changes/archive/2026-12-13-manage-vue-system/tests.md, openspec/changes/archive/2026-12-13-navigate-vue-commands/tests.md, openspec/changes/archive/2026-12-13-organize-vue-sidebar/tests.md, openspec/changes/archive/2026-12-13-preview-vue-workbench-shell/tests.md, openspec/changes/archive/2026-12-13-resolve-vue-gates/tests.md, openspec/changes/archive/2026-12-13-restore-vue-context/tests.md, openspec/changes/archive/2026-12-13-review-vue-agents/tests.md, openspec/changes/archive/2026-12-13-review-vue-files/tests.md, openspec/changes/archive/2026-12-13-send-vue-prompts/tests.md, openspec/changes/archive/2026-12-13-start-vue-review/tests.md, openspec/changes/archive/2026-12-13-stream-vue-timeline/tests.md, openspec/changes/archive/2026-12-13-style-vue-timeline/tests.md, openspec/changes/archive/2026-12-14-store-vue-local-preferences/tests.md, openspec/changes/archive/2026-12-14-tighten-vue-recent-folders/tests.md

## 共用执行条件与真实边界

- **纯协议内核与双内核前端测试边界**：
  - `@auriga/contract-client` 单元测试与 `@auriga/desktop-workbench` 组件/工作台纯 `.ts` 模型单测在 Vitest `environment: "node"` 下执行（`contract-client` 严格锁定 `"lib": ["ES2023"]`、`exactOptionalPropertyTypes: true` 与零浏览器 DOM / 零 `@tauri-apps/*` 耦合）；
  - `@auriga/desktop-workbench` `.tsx` 组件与工作台真实 DOM 渲染及交互回归在本地 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核下运行，由受控内存 Mock 传输层与可注入 `HostPlatformPort` / `DesktopBridgePort`（将大载荷 `Range` 读取映射至同源 HTTP 桩 `/__mock_blobs/<blobId>?nodeId=<nodeId>` 交 `page.route` 返回 `206`，浏览器侧 `loadBlobText` 通过原生 `fetch` + `response.arrayBuffer()` + `AbortSignal` 分片拼接解码）驱动确定性状态；同时在 `clients/` 下运行全量静态门禁（`tsc`、`eslint-plugin-solid`、`workspace-boundaries.test.mjs`、`security-boundaries.test.mjs`，核验 4 个旧面板物理清退零死引用）及 `/?smoke=1` 与 6 套独立预览路由回归（原旧工作台 `/` E2E 映射由 `WKBN-038`/`WKBN-039` 接替）。
- **物理设备与三平台真机真实边界**：当前仅拥有 Windows 物理设备，Windows 本地负责完整桌面前端双内核（`chromium` + `webkit`）及 Rust 本机校验，Linux（`ubuntu-latest` 配合 `xvfb-run`）与 macOS（`macos-latest`）编译、无头/桌面特征分离测试与双内核 CI 门禁依赖 GitHub Actions 三平台矩阵执行；Linux/macOS 真机桌面视觉外观与商用代码签名在缺乏物理设备或签名凭据时于 `plan.md` 如实记为 `not-run`，严禁降级为 `LX` 或凭推断代签。
- **产物存储边界**：原始测试运行日志、耗时采样与双内核失败截图统一保存于被 `.gitignore` 忽略的 `testing/runs/m3-client-kernel-and-workbench/`、`testing/runs/m3-workbench-ops-and-verification/`、`testing/runs/m4-desktop-multinode-and-remote-mode/`、`testing/runs/workbench-integration-i01/` 与 `testing/runs/workbench-simplify-fe01/` 目录（本文档仅以行内反引号文本提及，禁止写入 Markdown 超链接或执行结果）。

- **WKBN-051 至 WKBN-054** 使用独立端口、临时数据和合成消息。L5 用受控回执驱动工作台逻辑。L6 沿用 `clients/tests/e2e/desktop-workbench.spec.ts` 的正式根入口 `/` 与模拟宿主，在 Chromium、WebKit 各跑 1280×800、390×600 两种视口。每组重置模拟状态，记录发往宿主的命令、目标、次数和页面异常，结束时关闭浏览器上下文与本次启动的服务。真实验证浏览器交互与前端命令边界，未覆盖真实宿主回收、工具恢复或网络故障。缺项记 `not-run`，日志存 `testing/runs/workbench-session-recovery/`。

- Vue 独立预览使用本次构建的合成数据与独立浏览器上下文。平台参数仅验证样式，未运行的原生及真实链路单列。详见 [Vue 验证指南](../../guides/vue-workbench.md)。

- CTI 系列在 Node 中使用合成输入，逐步与原投影全字段比对。过期请求单独断言，性能计时排除全量比对。

- VCON 系列在干净提交上运行 npm run check:web，按[候选验证指南](../../guides/vue-workbench.md#只读宿主候选)隔离真实壳。单测使用可延迟的注入桥和合成数据，仅允许启动、枚举、会话摘要订退订及未归档列表读取。

- VSMS 系列按[候选验证指南](../../guides/vue-workbench.md#只读宿主候选)运行。单测与双内核使用外部注入桥和合成数据，检查目标、载荷与次数。写入仅由替身截获，实机仅用独立空宿主验证入口。

- VTLM 系列按[消息跟随与恢复](../../guides/vue-workbench.md#消息跟随与恢复)运行。用合成数据、外部注入桥与剪贴板替身，在 Chromium、WebKit 分别检查 1280×800、390×600 的展示和浏览器错误。

- VPRM 系列按[普通会话输入与发送](../../guides/vue-workbench.md#普通会话输入与发送)运行。用合成数据、外部注入桥与合成附件，在 Chromium、WebKit 分别检查 1280×800、390×600 的展示和浏览器错误。

- VGAT 系列按[审批与提问](../../guides/vue-workbench.md#审批与提问)运行。用合成数据、外部注入桥和合成待决卡片，在 Chromium、WebKit 分别检查 1280×800、390×600 的展示和浏览器错误。

## 需求关联

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/desktop-workbench/spec.md | 纯协议响应式传输内核与流恢复状态机 | 传输内核并发指令、退订清理、`StreamLagged` 恢复与多节点状态归并 | WKBN-001、WKBN-002 |
| openspec/specs/desktop-workbench/spec.md | 受控安全时间线原语与子会话及严格审批渲染 | 大输出按需加载、只读折叠、子会话展开、严格审批与恶意输出零执行 | WKBN-003、WKBN-004、WKBN-006 |
| openspec/specs/desktop-workbench/spec.md | 受控安全时间线原语与子会话及严格审批渲染 | 未派发已取消排队提示词保留原文与状态徽章安全渲染 | WKBN-018 |
| openspec/specs/desktop-workbench/spec.md | 多栏桌面工作台零预热会话管理、共享队列输入与高频零失焦 | 会话树零进程首屏、共享队列、临时附件租约释放与双内核焦点零丢失 | WKBN-038、WKBN-039 |
| openspec/specs/desktop-workbench/spec.md | 多栏桌面工作台零预热会话管理、共享队列输入与高频零失焦 | 新建会话、冷会话切换、聚焦输入框与键入草稿全程零预热脉冲 | WKBN-036、WKBN-038、WKBN-039 |
| openspec/specs/desktop-workbench/spec.md | 外部原生会话零落库浏览、只读预览与一键登记恢复 | 外部原生会话分页列举、不支持降级提示、防 XSS 只读预览与登记切入主会话 | WKBN-038、WKBN-039 |
| openspec/specs/desktop-workbench/spec.md | 权限裁剪的宿主运维、脱敏诊断、一致性备份、原始载荷检查器与生命周期提醒 | 宿主运维面板权限裁剪、脱敏诊断、一致性备份向导、停机确认与 `RawInspector` | WKBN-038、WKBN-039 |
| openspec/specs/desktop-workbench/spec.md | 权限裁剪的宿主运维、脱敏诊断、一致性备份、原始载荷检查器与生命周期提醒 | 关窗活跃确认弹窗、异常断连显式重连与双内核新面板防溢出零退化 | WKBN-038、WKBN-039 |
| openspec/specs/desktop-workbench/spec.md | 纯协议多节点连接内核、状态按节点隔离与断线分类提示 | 多节点内核隔离调度、独立重连与错误分类上报 | WKBN-010 |
| openspec/specs/desktop-workbench/spec.md | 本机默认直启与多节点分组会话工作台 | 默认直启本机与多节点分组侧栏在双内核下无溢出渲染 | WKBN-011、WKBN-038、WKBN-039 |
| openspec/specs/desktop-workbench/spec.md | 桌面端发起远程配对连接与断开重连及权限范围视图裁剪 | 粘贴配对码验证指纹提交 2A 配对、状态轮询反馈与重连删除 | WKBN-012、WKBN-039 |
| openspec/specs/desktop-workbench/spec.md | 本机宿主远程网关热开关、配对码签发、2A 待审审批与已配对设备撤销界面 | 宿主运维面板热启远程网关、签发配对码、核对指纹审批 2A 请求与撤销设备 | WKBN-038、WKBN-039 |
| openspec/specs/desktop-workbench/spec.md | 多节点存储拆解账单、软水位提醒与权限裁剪的一键冷态瘦身界面 | 本机与远程节点存储账单展示、软水位提示、二次确认瘦身及远程权限严格裁剪 | WKBN-038、WKBN-039 |
| openspec/specs/desktop-workbench/spec.md | 桌面工作台 `RemoteNotifier` 2A 审批角色警示、推送绑定脱敏摘要与分级撤销治理界面 | `local_owner` 审批 `notifier` 2A 请求、核查脱敏绑定摘要、按角色分级撤销及 `remote_client` 视图隔离 | WKBN-038、WKBN-039 |
| openspec/specs/desktop-workbench/spec.md | 三主题语义设计令牌、分模块样式隔离与受控单色矢量图标体系 | 三套主题切换、旧别名兼容映射、三平台安全区与受控单色图标零模糊渲染 | WKBN-019 |
| openspec/specs/desktop-workbench/spec.md | 平台中立可拖拽三栏插槽壳层、窄视口抽屉自适应与全局 LIFO Escape 焦点栈 | 三栏拖拽钳位与双击复位、断点收起抽屉零溢出、LIFO 逐层剥离与外围守护挂接 | WKBN-020 |
| openspec/specs/desktop-workbench/spec.md | 全字段时间线结构化投影与主子会话树待决门禁聚合 | 历史分页与实时流式增量全字段投影及嵌套孙会话待决门禁聚合冒泡 | WKBN-021 |
| openspec/specs/desktop-workbench/spec.md | 多节点工作台活跃回合状态机、防跳台守卫、复合键草稿租约隔离与零落库外部预览槽位 | 活跃回合状态机闭环、筛选态防跳台、跨会话草稿与四类租约释放、零落库外部预览及确定性 Mock 契约覆盖 | WKBN-022、WKBN-040 |
| openspec/specs/desktop-workbench/spec.md | 零 innerHTML 块级 Markdown 与流式词法着色渲染器 | CRLF 归一化、流式未闭合代码块词法高亮与危险链接安全降级 | WKBN-023 |
| openspec/specs/desktop-workbench/spec.md | 主子共用结构化时间线、4 档过程展示密度与提问审批清单变更卡片套件 | 4 档过程展示密度过滤与专注模式保底可见规则 | WKBN-023、WKBN-024 |
| openspec/specs/desktop-workbench/spec.md | 主子共用结构化时间线、4 档过程展示密度与提问审批清单变更卡片套件 | 多题左右翻页 `ElicitationCard` 推荐预选计数隔离、自由取消与终态锁定回显 | WKBN-023、WKBN-024 |
| openspec/specs/desktop-workbench/spec.md | 主子共用结构化时间线、4 档过程展示密度与提问审批清单变更卡片套件 | 双形态 `ApprovalCard`、只读 `PlanChecklistCard`、`TurnFileChangesCard` 与气泡非对称操作 | WKBN-023、WKBN-024、WKBN-046 |
| openspec/specs/desktop-workbench/spec.md | 会话顶栏工作区拓扑胶囊、顶部唯一待介入聚合提醒条与冷历史锚点分页画布 | 顶栏工作区拓扑与密度切换、顶部唯一提醒条定位与冷历史滚动锚点保真 | WKBN-024、WKBN-046 |
| openspec/specs/desktop-workbench/spec.md | 右侧工作区文件与子 Agent 检视面板 | 右侧文件标签页筛选、截断提示、刷新与目录变更色点聚合 | WKBN-025、WKBN-026 |
| openspec/specs/desktop-workbench/spec.md | 右侧工作区文件与子 Agent 检视面板 | 单击文件行直达代码审阅窗与悬浮 `@` 一键加入输入框引用芯片 | WKBN-026 |
| openspec/specs/desktop-workbench/spec.md | 右侧工作区文件与子 Agent 检视面板 | 右侧子 Agent 标签页展示委派列表、状态圆点、驱动徽章与详情入口 | WKBN-025、WKBN-026 |
| openspec/specs/desktop-workbench/spec.md | 双栏只读源码与 Split Diff 代码审阅工作台及双源加载 | 顶栏仅保留源码与 Split 双视图及变更导航、上下文折叠、换行、搜索与 `[`/`]` 切换 | WKBN-025、WKBN-026 |
| openspec/specs/desktop-workbench/spec.md | 双栏只读源码与 Split Diff 代码审阅工作台及双源加载 | 实时工作区双源透明加载、并发竞态隔离、安全拦截与已删文件引导 | WKBN-025、WKBN-026 |
| openspec/specs/desktop-workbench/spec.md | 双栏只读源码与 Split Diff 代码审阅工作台及双源加载 | 不可变轮次快照模式消费内联预览或 `diffBlobId` 并与实时工作区完全隔离 | WKBN-025、WKBN-027 |
| openspec/specs/desktop-workbench/spec.md | 双栏只读源码与 Split Diff 代码审阅工作台及双源加载 | 新版行号单击与 `Shift + 单击` 区间连选生成 `@relative/path:Lstart-Lend` 引用且禁止旧版坐标引用 | WKBN-025、WKBN-026 |
| openspec/specs/desktop-workbench/spec.md | 双栏子 Agent 协同审阅弹窗与 Esc 往返焦点栈 | 双栏子 Agent 弹窗外壳统一、复用 `TimelineView`、4 档密度切换与取消归属提示 | WKBN-027 |
| openspec/specs/desktop-workbench/spec.md | 双栏子 Agent 协同审阅弹窗与 Esc 往返焦点栈 | 关联文件跳转代码审阅窗、「返回子 Agent」按钮与 `Esc` 往返栈及窄视口零溢出 | WKBN-027 |
| openspec/specs/desktop-workbench/spec.md | 左侧「节点-目录-会话」三级可折叠导航树、筛选与断连重连 | 三级导航树折叠、跨平台同名目录消歧、状态筛选、超 3 条折叠、断连探针与底部设置入口 | WKBN-028 |
| openspec/specs/desktop-workbench/spec.md | 防脉冲单驱动外部原生会话按需懒加载与零落库双路径接管 | 零自动扫描、单驱动懒加载与不支持降级、零落库预览与双路径接管 | WKBN-029 |
| openspec/specs/desktop-workbench/spec.md | 会话上下文菜单与四类受控生命周期弹窗（重命名/新建/Fork/归档硬删除） | 上下文菜单、四类受控弹窗生命周期、Fork 降级护栏、默认不清理 Worktree 与 390×600 双内核零溢出 | WKBN-030、WKBN-041 |
| openspec/specs/desktop-workbench/spec.md | 双栏弹窗式设置中心、环境节点运维、失败关闭配对与本机 2A 角色降级治理 | 四级 `AccessScope` 裁剪、环境节点启停与失败关闭配对码擦除 | WKBN-031、WKBN-032、WKBN-035 |
| openspec/specs/desktop-workbench/spec.md | 双栏弹窗式设置中心、环境节点运维、失败关闭配对与本机 2A 角色降级治理 | 本机远程网关热启确认、配对码倒计时与 2A 最小权限角色降级及分级撤销 | WKBN-031、WKBN-033、WKBN-035、WKBN-039 |
| openspec/specs/desktop-workbench/spec.md | 极简本地 Harness 四要素配置、只读安装指引与自定义路径防注入 | 四要素极简驱动卡片、Windows 批处理拦截、只读安装指引与远程权限隐藏 | WKBN-031、WKBN-034、WKBN-038、WKBN-039、WKBN-042、WKBN-046 |
| openspec/specs/desktop-workbench/spec.md | 维护诊断三卡片、物理绝对路径备份校验与全局命令中心导航 | 诊断自检、多节点存储权限裁剪与物理绝对路径备份拦截 | WKBN-031、WKBN-034、WKBN-035 |
| openspec/specs/desktop-workbench/spec.md | 维护诊断三卡片、物理绝对路径备份校验与全局命令中心导航 | `⌘K` 命令中心键盘导航、已归档会话筛选切换与工作区文件过滤直达 | WKBN-031、WKBN-032、WKBN-035 |
| openspec/specs/desktop-workbench/spec.md | 能力驱动的悬浮弹性输入坞、零预热状态栈与归档离线保护 | 能力组合动态显隐、配置更新、任务进度条状态、零预热脉冲及归档离线保护 | WKBN-036、WKBN-046 |
| openspec/specs/desktop-workbench/spec.md | 单一事实源 @ 文件引用浮层、附件租约与活跃回合排队转向操控 | @文件过滤与手打提取、16 MiB 附件校验、纯芯片/纯图片发送、活跃回合排队转向与窄视口零溢出 | WKBN-037 |
| openspec/specs/desktop-workbench/spec.md | 三栏 IDE 桌面工作台根入口总装配与旧面板物理清退 | 根入口三栏全模块跨屏串联闭环、桌面生命周期守护与双视口双内核零溢出 | WKBN-038、WKBN-039 |
| openspec/specs/desktop-workbench/spec.md | 本机与远程节点统一受控目录浏览弹窗与假预设清理 | 假预设清理、目录面包屑纯模型、Mock 权限校验与双内核本机/远程目录浏览交互 | WKBN-043 |
| openspec/specs/desktop-workbench/spec.md | Codex 超集原生内联代码审查（session_review）受控交互入口 | 能力权威门控、四类目标受控弹窗与双内核全链路交互闭环 | WKBN-044 |
| openspec/specs/desktop-workbench/spec.md | 目录浏览弹窗统一「新建文件夹」交互、前端预校验与嵌套焦点栈保护 | 新建文件夹纯模型校验、Mock 权限/冲突处理与双内核本机/远程创建交互闭环 | WKBN-045 |
| openspec/specs/desktop-workbench/spec.md | 桌面工作台 URL 模式网页授权安全确认卡与未知反向请求只读诊断提示卡 | 本机 URL 网页授权确认交互、远程只读引导隔离与 DiagnosticNoticeCard 只读防 XSS 渲染 | WKBN-047 |
| openspec/specs/desktop-workbench/spec.md | 桌面工作台接入图像/外部会话能力边界并清除非图标领域硬编码 `"codex"` 特判 | 图像附件能力边界前端拦截、外部会话能力提示及全组件去 `"codex"` 特判验证 | WKBN-048、WKBN-049、WKBN-050 |
| openspec/specs/desktop-workbench/spec.md | Harness 设置按宿主来源、参数与移除权限分别呈现 | 添加目录项与自定义接入 | WHS-001、WHS-003 |
| openspec/specs/desktop-workbench/spec.md | Harness 设置按宿主来源、参数与移除权限分别呈现 | 相同轨道的不同来源与旧节点 | WHS-002、WHS-003 |
| openspec/specs/desktop-workbench/spec.md | Harness 设置按宿主来源、参数与移除权限分别呈现 | 远端节点无配置入口 | WHS-004 |
| openspec/specs/desktop-workbench/spec.md | 原生恢复风险提示与原会话输入保护 | 新建与会话状态按已有证据说明有效期 | WKBN-051、WKBN-053 |
| openspec/specs/desktop-workbench/spec.md | 原生恢复风险提示与原会话输入保护 | 直接发送失败保留草稿并按本次结果提示 | WKBN-052、WKBN-053 |
| openspec/specs/desktop-workbench/spec.md | 原生恢复风险提示与原会话输入保护 | 切换与重连隔离恢复反馈 | WKBN-052、WKBN-054 |
| openspec/specs/desktop-workbench/spec.md | 独立 Vue 五区工作台预览 | 三主题与五区响应式布局 | VWSH-001、VWSH-006 |
| openspec/specs/desktop-workbench/spec.md | 独立 Vue 五区工作台预览 | 调宽与逐层返回 | VWSH-002、VWSH-003 |
| openspec/specs/desktop-workbench/spec.md | 独立 Vue 五区工作台预览 | 示例会话与窗口资源隔离 | VWSH-004、VWSH-005、VWSH-006 |
| openspec/specs/desktop-workbench/spec.md | 时间线范围快照与增量订阅 | 历史与有序增量衔接 | CTI-001、CTI-002、CTI-003 |
| openspec/specs/desktop-workbench/spec.md | 时间线范围快照与增量订阅 | 订阅衔接与释放 | CTI-003、CTI-004 |
| openspec/specs/desktop-workbench/spec.md | 时间线范围快照与增量订阅 | 大历史下的流式更新 | CTI-005、CTI-006 |
| openspec/specs/desktop-workbench/spec.md | Vue 只读宿主候选与会话摘要 | 独立构建与本机接入 | VCON-001、VCON-002、VCON-007、VCON-008 |
| openspec/specs/desktop-workbench/spec.md | Vue 只读宿主候选与会话摘要 | 节点授权与摘要刷新 | VCON-003、VCON-004、VCON-007、VCON-008 |
| openspec/specs/desktop-workbench/spec.md | Vue 只读宿主候选与会话摘要 | 重连隔离与销毁 | VCON-005、VCON-006、VCON-007 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选会话管理与历史快照 | 授权管理与危险操作确认 | VSMS-001、VSMS-002、VSMS-003、VSMS-006、VSMS-008 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选会话管理与历史快照 | 历史与更早轮次 | VSMS-004、VSMS-005、VSMS-007 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选会话管理与历史快照 | 断开与过期操作 | VSMS-001、VSMS-003、VSMS-005、VSMS-006、VSMS-007 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选的安全消息与实时跟随 | 安全富文本与过程记录 | VTLM-001、VTLM-007 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选的安全消息与实时跟随 | 跟随与隔离 | VTLM-002、VTLM-003、VTLM-008 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选的安全消息与实时跟随 | 滞后和换代 | VTLM-004、VTLM-005 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选的安全消息与实时跟随 | 长历史和流式更新 | VTLM-001、VTLM-006、VTLM-009 |
| openspec/specs/desktop-workbench/spec.md | Vue 普通会话输入、共享队列和停止 | 单按钮与零预热 | VPRM-001、VPRM-005 |
| openspec/specs/desktop-workbench/spec.md | Vue 普通会话输入、共享队列和停止 | 引用与临时附件 | VPRM-002、VPRM-003、VPRM-006 |
| openspec/specs/desktop-workbench/spec.md | Vue 普通会话输入、共享队列和停止 | 草稿隔离与结果核对 | VPRM-003、VPRM-004、VPRM-005、VPRM-006 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选的显式审批与回答 | 精确审批与防重复 | VGAT-001、VGAT-002、VGAT-004 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选的显式审批与回答 | 多题提交和回看 | VGAT-001、VGAT-002、VGAT-003、VGAT-005 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选的显式审批与回答 | 本机授权与只读诊断 | VGAT-001、VGAT-002、VGAT-006 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选会话模型与权限配置 | 新建会话选择 | VCFG-001 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选会话模型与权限配置 | 已有会话运行配置 | VCFG-002 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选会话模型与权限配置 | 发送时指定推理强度 | VCFG-003 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选五区布局与协作检查 | 布局与会话导航 | VSTG-001 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选五区布局与协作检查 | 任务、文件变更和子代理 | VSTG-002 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选五区布局与协作检查 | 显式检查与返回 | VSTG-003 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选协作区只读文件审阅 | 工作区清单和双源加载 | VFIL-001 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选协作区只读文件审阅 | 快照与差异导航 | VFIL-002 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选协作区只读文件审阅 | 新版行号引用和返回 | VFIL-003 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选子代理历史与协作往返 | 子历史分页与归属 | VAGT-001 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选子代理历史与协作往返 | 子代理查看与消息密度 | VAGT-002 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选子代理历史与协作往返 | 子代理与关联文件返回 | VAGT-003 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选外部会话浏览与接管 | 按目录和驱动分页浏览 | VEXT-001 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选外部会话浏览与接管 | 只读预览与隔离 | VEXT-002 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选外部会话浏览与接管 | 登记与发送接管 | VEXT-003 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选设置导航与系统运维 | 设置分组和权限裁剪 | VSYS-001 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选设置导航与系统运维 | 存储账单与瘦身 | VSYS-002 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选设置导航与系统运维 | 诊断和备份 | VSYS-003 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选本机智能体驱动设置 | 按权限展示集成与目录 | VDRV-001 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选本机智能体驱动设置 | 目录添加、自定义和编辑 | VDRV-002 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选本机智能体驱动设置 | 移除与环境重载 | VDRV-003 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选本机网关和信任设备管理 | 确认网关和签发短期配对码 | VGWY-001 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选本机网关和信任设备管理 | 审批与单向降级 | VGWY-002 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选本机网关和信任设备管理 | 设备推送与撤销 | VGWY-003 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选桌面远程连接管理 | 粘贴与核对 | VNOD-001 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选桌面远程连接管理 | 待审跟进与批准 | VNOD-002 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选桌面远程连接管理 | 连接操作与恢复 | VNOD-003 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选关窗和本机运维 | 活跃关窗 | VWIN-001 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选关窗和本机运维 | 本机失联恢复 | VWIN-002 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选关窗和本机运维 | 显式停机 | VWIN-003 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选窗口外观与过程密度 | 窗口主题一致 | VAPP-001 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选窗口外观与过程密度 | 阅读列宽与响应式恢复 | VAPP-002 |
| openspec/specs/desktop-workbench/spec.md | Vue 候选窗口外观与过程密度 | 主子会话四档密度 | VAPP-003 |
| openspec/specs/desktop-workbench/spec.md | Vue 会话工作台命令中心 | 键盘导航与逐层还焦 | VCMD-001 |
| openspec/specs/desktop-workbench/spec.md | Vue 会话工作台命令中心 | 当前节点会话检索与切换 | VCMD-002 |
| openspec/specs/desktop-workbench/spec.md | Vue 会话工作台命令中心 | 工作区与窗口操作直达 | VCMD-003 |
| openspec/specs/desktop-workbench/spec.md | Vue 会话原生代码审查 | 能力和忙闲门控 | VREV-001 |
| openspec/specs/desktop-workbench/spec.md | Vue 会话原生代码审查 | 四类目标与键盘返回 | VREV-002 |
| openspec/specs/desktop-workbench/spec.md | Vue 会话原生代码审查 | 原会话跟随与结果隔离 | VREV-003 |
| openspec/specs/desktop-workbench/spec.md | Vue 会话派生与受管工作树 | 派生路径与回执归属 | VFRK-001 |
| openspec/specs/desktop-workbench/spec.md | Vue 会话派生与受管工作树 | 独立分支与新建目录 | VFRK-002 |
| openspec/specs/desktop-workbench/spec.md | Vue 会话派生与受管工作树 | 归档和删除工作树的选择 | VFRK-003 |
| openspec/specs/desktop-workbench/spec.md | Vue 节点会话侧栏导航 | 目录树、置顶与搜索 | VSBR-001 |
| openspec/specs/desktop-workbench/spec.md | Vue 节点会话侧栏导航 | 状态筛选与会话稳定 | VSBR-002 |
| openspec/specs/desktop-workbench/spec.md | Vue 节点会话侧栏导航 | 视图与节点隔离 | VSBR-003 |
| openspec/specs/desktop-workbench/spec.md | Vue 前端本机偏好恢复 | 兼容旧值与存储失败 | VPREF-001 |
| openspec/specs/desktop-workbench/spec.md | Vue 前端本机偏好恢复 | 按节点选择最近目录 | VPREF-002 |
| openspec/specs/desktop-workbench/spec.md | Vue 受控工作目录选择 | 跨平台导航与选择 | VFLD-001 |
| openspec/specs/desktop-workbench/spec.md | Vue 受控工作目录选择 | 创建与错误恢复 | VFLD-002 |
| openspec/specs/desktop-workbench/spec.md | Vue 受控工作目录选择 | 嵌套焦点与节点隔离 | VFLD-003 |
| openspec/specs/desktop-workbench/spec.md | Vue 消息复制与历史编辑 | 正文复制与消息信息 | VMSG-001 |
| openspec/specs/desktop-workbench/spec.md | Vue 消息复制与历史编辑 | 编辑权限和二次确认 | VMSG-002 |
| openspec/specs/desktop-workbench/spec.md | Vue 消息复制与历史编辑 | 回退换代与重新发送 | VMSG-003 |
| openspec/specs/desktop-workbench/spec.md | Vue 工作台通用设置与可用性 | 工作树偏好与表单隔离 | VSET-001 |
| openspec/specs/desktop-workbench/spec.md | Vue 工作台通用设置与可用性 | 快捷键与面板切换 | VSET-002 |
| openspec/specs/desktop-workbench/spec.md | Vue 工作台通用设置与可用性 | 功能可用性与版本摘要 | VSET-003 |
| openspec/specs/desktop-workbench/spec.md | Vue 会话上下文与未发送输入 | 原生恢复与风险 | VCTX-001 |
| openspec/specs/desktop-workbench/spec.md | Vue 会话上下文与未发送输入 | 静默提醒 | VCTX-002 |
| openspec/specs/desktop-workbench/spec.md | Vue 会话上下文与未发送输入 | 顶栏工作区 | VCTX-003 |
| openspec/specs/desktop-workbench/spec.md | Vue 会话上下文与未发送输入 | 未发送消息 | VCTX-004 |
| openspec/specs/desktop-workbench/spec.md | Vue 主会话用户消息的工作区引用 | 安全识别前置文件引用 | VREF-001 |
| openspec/specs/desktop-workbench/spec.md | Vue 主会话用户消息的工作区引用 | 显式定位实时工作区 | VREF-002 |
| openspec/specs/desktop-workbench/spec.md | Vue 主子时间线工具输出 | 工具摘要和内联原文 | VTOOL-001 |
| openspec/specs/desktop-workbench/spec.md | Vue 主子时间线工具输出 | 显式分段与归属隔离 | VTOOL-002 |
| openspec/specs/desktop-workbench/spec.md | Vue 时间线与协作区卡片联动 | 任务进度 | VCARD-001 |
| openspec/specs/desktop-workbench/spec.md | Vue 时间线与协作区卡片联动 | 文件变更定位 | VCARD-002 |
| openspec/specs/desktop-workbench/spec.md | Vue 时间线与协作区卡片联动 | 子代理待办与跳转 | VCARD-003 |

## Cases

### WKBN-001 `@auriga/contract-client` `FrameSessionTransport` 纯协议状态机与并发控制

- 用例级别：L2/L4
- 操作步骤：在 `clients/` 下通过 Vitest（`environment: "node"`，校验 `packages/contract-client/tsconfig.json` 锁定 `"lib": ["ES2023"]` 且零 DOM 与零 `@tauri-apps/*` 依赖）运行 `FrameSessionTransport` 单元测试：`npm --prefix clients run test:unit`：① **标准首帧握手与预握手复用**：分别以普通 `RawFrameChannel` 和带 `preAuthorizedWelcome` 的 `RawFrameChannel` 驱动 `FrameSessionTransport`，并发发起两次 `handshake()` 调用，并测试未握手前调用 `sendCommand` 与收到非 `Welcome`/`Goodbye` 首帧的情形；② **并发乱序 `Command` 与错误映射**：在 `ready` 态同时发出 3 个不同 `requestId` 的 `sendCommand` 并让模拟通道按逆序回传 `CommandResult`（含成功载荷与各 `ContractErrorCategory` 失败结果），另测同一 `requestId` 尚在途时重复并发提交，以及响应 `action` 不匹配的异常帧；③ **`Watch` 订阅、修订过滤与幂等退订**：调用 `subscribeWatch` 接收乱序/重复 `revision` 的 `WatchUpdate`（如先收 `revision: 5` 再收 `revision: 4` 与 `5`），以及收到 `SubscriptionRejected`、`SubscriptionClosed`；随后对同一取消函数连续调用 3 次，再于连接断开后调用取消函数；④ **被动断连与 `Goodbye` 清理**：在仍有 2 个在途 `Command` 和 2 个活跃订阅时分别注入 `ServerFrame::Goodbye` 和底层通道 `onDisconnect` 事件。
- 预期结果：① 普通通道仅发送一次 `ClientFrame::Hello`、并发 `handshake()` 合流返回同一 `WelcomeFrame`，预握手通道零发送 `ClientFrame::Hello` 直接进入 `ready`；非 `ready` 态调用 `sendCommand` 或首帧失败时按约定错误拒绝；② 乱序 `CommandResult` 精确按 `requestId` 匹配兑现各自 Promise，失败结果映射为携带 `category` 与脱敏 `message` 的 `ContractCommandError`，相同 `requestId` 在途并发冲突被明确拦截，响应 `action` 错配拒绝；③ `Watch` 仅递送单调递增 `revision` 状态，旧修订被静默忽略；`SubscriptionRejected` / `SubscriptionClosed` 清理内部映射并精准回调 `onError` / `onClose`；重复退订仅向通道发送一次 `ClientFrame::Unsubscribe`，断连后退订安全空转；④ 收到 `Goodbye` 或 `onDisconnect` 时状态不可逆转置为 `disconnected`，全部在途 `Command` 被立即 reject，活跃订阅收到关闭通知且断连监听器触发。

### WKBN-002 `CursorStream` 恢复协调器、多节点隔离与纯逻辑时间线归并投影

- 用例级别：L2/L4
- 操作步骤：在 `clients/` 下通过 Vitest Node 单测（`npm --prefix clients run test:unit`）驱动 `createStreamWithRecovery`、`MultiNodeSessionStore` 与纯逻辑时间线投影引擎：① **`CursorStream` 游标续接与 `StreamReset` 换代**：输入首个代际 `generation: "gen-1"`、`eventSeq: 1..3` 的 `StreamDelta`，注入重复 `eventSeq: 2` 回放验证幂等过滤，随后下发 `StreamReset { newGeneration: "gen-2" }` 并核查本地投影与游标重置及重建回调；② **跨多轮 `StreamLagged` 恢复协调器闭环**：在已应用 `localAppliedSeq = 5` 且同时存在 1 个已展开子会话 `subagent-1` 时注入 `StreamLagged { generation: "gen-1", watermarkEventSeq: 12 }`，构造两页倒序历史——第 1 页（最新轮）返回 `eventSeq: 11..15`、全局 `persistedWatermarkSeq: 15`（已 `>= 12`）与 `nextCursorTurn: 1`，第 2 页返回 `eventSeq: 6..10` 与 `nextCursorTurn: null`；验证恢复器先幂等退订旧流，再跨两页拉全（不因第 1 页全局水位已满足而漏掉 `6..10`）并同步刷新已展开 `subagent-1` 的子侧表/子分页，最后以新水位重续订阅；另测遇到 `hasWriteGap: true` 时有界收敛不死循环；③ **多节点 `(nodeId, sessionId)` 状态隔离**：在同一 `MultiNodeSessionStore` 实例内对相同 `sessionId: "sess-1"` 分别绑定 `nodeId: "node-a"` 与 `nodeId: "node-b"` 写入不同文本、不同 `generation` 与游标，读取并验证互不污染；④ **时间线归并、快照覆盖防回退、子水位隔离与只读折叠**：向同一会话交错发送主会话（`subagentSessionId: null`）与子会话（`subagent-1`、`subagent-2`）的增量（含 `Append` 拼接保留元数据、`Replace` 覆盖载荷、`anchorSeq` 乱序补位），再分别传入：`mergeMode: "append"` 但携带完整合并正文的 `TimelineHistoryItem`（`eventSeq: 10`）与先收实时 `eventSeq: 12` 后才到达的旧历史快照 `eventSeq: 11`，以及含全局更高 `persistedWatermarkSeq: 99` 的子会话分页结果；同时输入连续 3 条只读工具、单条只读工具、被写/终端工具隔断的只读工具、`> 24` 行或 `> 2000` 字符大输出含 `auriga-blob://localhost/<blobId>` 引用与 standard unified diff 文本。
- 预期结果：① 重复 `eventSeq` 被准确忽略，`StreamReset` 清空过期投影与游标并触发首屏重建；② `StreamLagged` 恢复严格执行“退订旧流 → 多页倒序拉取直到 `minPageEventSeq <= localAppliedSeq + 1` 或无更多页（`hasWriteGap` 时有界收敛）→ 刷新已展开子会话 → 以新水位重续订阅”，跨轮次区间 `6..=15` 完整补齐且不死循环；③ `node-a::sess-1` 与 `node-b::sess-1` 状态与游标完全隔离；④ `applyHistoryPage` 始终按条目 `eventSeq` 单调执行整体快照替换（绝不因 `mergeMode == "append"` 重复拼接），旧历史快照（`11 < 12`）不覆盖已应用的最新实时正文，子会话分页 `persistedWatermarkSeq` 绝不误推进主会话 `lastEventSeq`；`anchorSeq` 乱序条目稳定插回原位，主子作用域严格隔离；`buildRenderBlocks` 仅将相邻 `>= 2` 条只读工具折叠为 `readonly_tool_group`，正确解析 Diff 结构化行并提取合法 `auriga-blob` 标识与截断摘要。

### WKBN-003 受控安全时间线原语与子会话委派卡片渲染与按需分页

- 用例级别：L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在 `clients/` 下通过 Vitest 纯 `.ts` 模型单测（验证 Diff 解析、大输出截断、危险 URL 协议过滤）及 Playwright `chromium` + `webkit` 双内核端到端渲染测试（`npm --prefix clients run test:unit && npm --prefix clients run test:e2e`），在渲染出的时间线视图中注入以下受控样例并交互验证：① **消息与思考折叠块**：渲染含多段落与 `<pre><code>` 的 `MessageCard`，以及流式/完成态 `ReasoningBlock`，点击切换思考块展开与折叠；② **大输出工具卡预览与可注入 `Range` 分片加载**：渲染 1 个内存中超长输出工具卡（`> 24` 行）和 1 个绑定合法 `blobId` 的大输出工具卡（在双内核测试下经 `HostPlatformPort` 测试桩映射至同源 `/__mock_blobs/<blobId>` 并由 Playwright `page.route` 截获校验 `Range` 头并返回 `206 Partial Content` 分片，同时在纯 TS 单测验证 `buildPlatformBlobUrl` 的三平台 `auriga-blob` URL 拼装），验证默认封顶高度截断摘要，分别点击“展开完整输出 / 加载全文”并校验发出的 HTTP `Range` 请求头及渲染全文（对超大 Blob 校验限长提示不卡死）；③ **连续只读探索工具折叠组与边界**：渲染一组连续 3 条只读工具（`read_file`、`grep`、`list_files`）、一组单条只读工具（`read_file`）及含 `bash`/写入工具隔断的序列，点击折叠摘要组头展开逐条检查内部 `ToolCallCard`；④ **结构化 Diff 行渲染**：在 `DiffView` 中渲染含 hunk 头、新增行、删除行与上下文行的改动，核对行号与语义样式标记且零 HTML 拼串；⑤ **父步骤内子 Agent 委派正序分页与嵌套展示**：渲染挂载在父工具/委派步骤上的 `SubagentDelegationCard`，点击展开触发 `session_history_page`（`direction: "forward_from_first"`）加载第一页子会话步骤，点击“加载更多”按正序追加第二页，并验证嵌套子委派卡片可继续在子面板内递归展开。
- 预期结果：① 消息代码块与思考折叠块结构化渲染、交互状态切换准确；② 大输出默认受限预览不撑爆视口，内存长输出可原地展开全文，关联 `blobId` 点击后通过注入的 `loadBlobRange` 端口发起带 `Range` 头的分片请求按需加载完整文本（三平台 `buildPlatformBlobUrl` 格式单测同步通过）；③ 仅连续 `>= 2` 条只读探索工具自动归组默认折叠并支持展开逐条查看，单条与被非只读工具隔断的条目独立显示不误折叠；④ Diff 视图按结构化行节点精确呈现增删行与行号；⑤ 子会话委派卡严格在父步骤内按正序分页加载且顺序不错乱，“加载更多”正常追加且支持嵌套子委派递归展开。

### WKBN-004 严格权限审批卡多选项裁决、防重提交与主/子会话状态同步

- 用例级别：L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在 `clients/` 下运行 Vitest 审批纯状态逻辑单测（验证 `PermissionOptionWire` 映射与提交态防重转移）及 Playwright `chromium` + `webkit` 双内核组件/工作台渲染测试（`npm --prefix clients run test:unit && npm --prefix clients run test:e2e`）：① **原样多选项渲染与非布尔约束**：分别渲染包含 4 个不同 `kind` 的 `PermissionOptionWire` 选项（如 `allow_once`、`allow_always`、`reject_once`、`reject_always`）的主会话审批卡，以及仅含 2 个特定业务语义选项的审批卡，核查按钮数量、文本（`label ?? optionId`）、`kind` 标签、显式“取消”按钮，并断言卡片内不存在复选框/开关式布尔压扁控件（`<input type="checkbox">` / `role="switch"` 计数为 0）；② **选中裁决、防重禁用与取消裁决**：在模拟传输层设置可控制的延迟响应，点击第 2 个选项按钮提交裁决，在承诺兑现前再次连续点击其他选项与取消按钮核对提交计数器；对另一张待决审批卡点击“取消”按钮验证提交 `cancelled` 裁决；③ **子 Agent 审批标识与跨流终态同步**：渲染带有 `subagentSessionId` 的子会话待决审批卡，验证归属标注可见；随后不经本地按钮点击、直接从模拟控制面下发 `MergeMode::Replace` 终态更新（模拟同节点其他连接或后台已裁决），以及在运行取消时下发自动失败关闭更新。
- 预期结果：① 审批卡原样逐个渲染控制面下发的全部候选 `PermissionOptionWire` 与 `kind`，绝不压扁为布尔开关；② 点击选项后精确提交对应 `optionId`，点击取消精确提交取消裁决，提交进行中所有按钮立即进入 `disabled` 防重态且二次点击不发送重复命令；③ 子会话审批清晰标注归属 `subagentSessionId`，远端/后台下发 `approved`（含 `selectedOptionId`）或 `cancelled` 终态更新后主/子会话卡片均即时同步冻结为已裁决终态。

### WKBN-005 多栏桌面工作台会话生命周期、权限裁剪、共享队列与临时附件租约释放

- 用例级别：L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在 `clients/` 下运行工作台 Store 单元测试与 Playwright `chromium` + `webkit` 双内核端到端回归（`npm --prefix clients run test:unit && npm --prefix clients run test:e2e`），使用高保真内存模拟传输驱动校验完整工作台闭环：① **实时摘要订阅与 `grantedScope` 入口裁剪**：启动工作台完成握手并订阅 `WatchTopic::SessionsSummary` 与 `WatchTopic::HostStatus`；分别在 `grantedScope = "local_owner"`、`"local_admin"` 与 `"remote_notifier"` 模式下加载，检查侧栏新建入口、底部输入区与待决审批交互按钮的显隐与只读提示；② **新建会话与零原生 `<select>` 验证**：在 `local_owner` 模式下打开新建会话表单，输入工作区路径并使用 `@kobalte/core` `SelectField` 选择目标 Harness ID 提交创建，断言全局 `<select>` 计数为 0、发出 `session_create` 且新会话自动选中订阅；③ **点击既有会话零进程首屏与向上倒序分页**：在侧栏点击含 2 页历史记录与子 Agent 侧表的既有会话，检查模拟传输层发出的指令序列，随后在时间线顶部点击“加载更早轮次”；④ **归档筛选与 `@kobalte/core` 二次确认硬删除**：点击归档会话、切换“显示已归档”筛选器触发 `session_list({ includeArchived: true })`；对目标会话点击“彻底删除”，在弹出的 `@kobalte/core` `ConfirmDialog` 中先点击取消验证列表未删，再重新触发并点击确认，核查 `session_delete_hard` 调用与本地选中/列表移除；⑤ **运行中免顶号入队、取消与附件旁路租约释放**：向活跃会话发送首条提示词使状态进入 `isRunning === true`，继续在输入框键入第 2 条提示词并提交，检查排队计数角标递增与 `session_prompt` 调用；选择本地临时文件触发 `DesktopBridgePort.stageEphemeralBlob` 挂载待发芯片后点击芯片移除按钮，核查立即调用 `blob_lease_release` 释放对应 `blobId`；再重新挂载新附件并发送入队后点击“取消运行”验证 `session_cancel` 调用及运行/队列状态收敛。
- 预期结果：① `SessionsSummary` 增量实时刷新侧栏会话状态；`local_admin` / `remote_notifier` 下隐藏所有会话写/审批与输入入口并显示明确只读提示，`local_owner` 正常开放；② 新建会话全流程零原生 `<select>` 且创建后自动切换激活并订阅 `CursorStream`；③ 点击既有历史会话仅调用 `session_history_page`（`backward_from_latest`）与 `session_subagents_list` 完成零进程首屏与尾页订阅续接，顶部“加载更早轮次”按锚点顺序正确合并更早历史；④ 归档切换与筛选准确，硬删除受 `@kobalte/core` 二次确认保护，确认后立即清理界面并释放本地状态；⑤ 运行中提示词免顶号顺利入队且排队计数准确递增，移除未发临时附件即时触发 `blob_lease_release` 清理租约，`session_cancel` 正确下发取消当前运行。

### WKBN-006 双内核安全防 XSS、高频流式输入零失焦、五道样式防线与既有冒烟零退化

- 用例级别：L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在仓库根目录与 `clients/` 下执行全量前端静态门禁、双内核 Playwright 安全/样式/聚焦测试及 Rust 全量联动构建检查（`npm run check:web && npm run check:rust`）：① **静态分层与安全红线校验**：执行 `npm --prefix clients run check:static`（含 `tsc --build`、`tsc --noEmit`、`eslint .` 启用 `eslint-plugin-solid`、以及 `workspace-boundaries.test.mjs` 和 `security-boundaries.test.mjs`），核查 `@auriga/contract-client` 零 DOM 与零 `@tauri-apps/*`、两包边界完整、`desktop-workbench` 严格遵守 `styles → components → workbench` 单向导入且全源码零 `innerHTML` / 危险注入接口 / 原生 `<select>`；② **Playwright 双内核恶意 XSS 载荷零执行校验**：在 `chromium`（Blink）与 `webkit`（WebKit）下于工作台根路径 `/` 向活跃时间线与会话标题/工具输出/Diff/审批卡注入组合恶意载荷（`<script>window.__aurigaXss=1</script>`、`<img src=x onerror="window.__aurigaXss=2">`、`<svg><script>window.__aurigaXss=3</script></svg>`、Markdown `[evil](javascript:window.__aurigaXss=4)` 与 `data:text/html,<script>window.__aurigaXss=5</script>`），校验全局标志位 `window.__aurigaXss` 为 `undefined`、DOM 中无可执行 `<script>` 或危险 `javascript:`/`data:` `href` 属性且危险链接已降级为不可点击纯文本；③ **高频流式增量期间输入焦点零丢失**：启动持续高频流式 `Append` / `Replace` `StreamDelta` 注入（覆盖主时间线滚动更新与数字徽标跳变），同时在底部工作台输入框连续键入完整校验字符串，读取并断言每次键入与流式刷新后的 `document.activeElement` 与输入框实际 `value`；④ **三平台安全区与 `.scroll-region` 防溢出及 `/?smoke=1` 既有冒烟零退化**：在 `/` 窄视口（`390×600`）与标准多栏视口下切换 `<html data-platform="tauri-windows">`、`tauri-macos`、`tauri-linux` 验证 `--safe-*` 语义变量生效；向时间线与侧栏 `.scroll-region` 注入超宽不可换行长字符串与超长代码块，测量页面根节点及外层工作台容器的 `scrollWidth <= clientWidth`、`scrollHeight <= clientHeight`；同时运行面向 `/?smoke=1` 的既有 `clients/tests/e2e/desktop-smoke.spec.ts` 全部断言，确认正式 `/` 工作台页面零冒烟测试按钮污染且 `desktop-smoke.spec.ts` 保持全绿，全程采集 `console.error` 与 `pageerror`。
- 预期结果：① 全量 `check:static` 零违规通过，`@auriga/contract-client` 保持纯 ES2023 运行时，`desktop-workbench` 严格遵循单向分层与零 `innerHTML`/零原生 `<select>`；② `chromium` 与 `webkit` 双内核下所有 XSS 载荷均以受控纯文本安全呈现，`window.__aurigaXss` 未被定义且零可执行危险协议链接；③ 高频流式 `Append`/`Replace` 更新期间输入框 `document.activeElement` 全程保持不变、键入字符零丢失；④ 三平台安全区计算正确，窄视口与多栏下 `.scroll-region` 受限容器无任何水平/垂直溢出，正式 `/` 页面零测试污染且 `/?smoke=1` 既有 `desktop-smoke.spec.ts` 回归全绿，全程零 `console.error` 与零 `pageerror`。

### WKBN-007 外部原生会话零落库浏览、不支持降级、防 XSS 只读预览与一键登记恢复

- 用例级别：L2/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在 `clients/` 下运行 Vitest Node 单测（`npm --prefix clients run test:unit`）及 Playwright `chromium` + `webkit` 双内核测试（`npm --prefix clients run test:e2e`）：① **权限门控与零原生 `<select>` 筛查**：分别以具备会话读权限（`local_owner` / `remote_client`）和无会话读权限（`local_admin` / `remote_notifier`）加载工作台，检查“外部原生会话”导航入口显隐；在可用模式下切入该面板，核对全局原生 `<select>` 计数为 `0`，使用 `@kobalte/core` `SelectField` 选择目标 Harness ID 并输入或一键填入常用工作区路径；② **游标分页与已登记标识**：点击查询触发 `external_sessions_list` 加载第 1 页（核对已登记条目显示 `registeredSessionId` 徽标），随后点击“加载下一页”校验追加第 2 页且游标更新正确；③ **`CapabilityUnsupported` 优雅降级**：切换至不支持 `session/list` 的 Harness（模拟控制面返回 `CapabilityUnsupported`），校验工作台展示可读降级说明而面板/切页与其余功能维持可用；④ **零落库与防 XSS 只读预览**：点击内含 `<script>window.__aurigaXss=11</script>`、`<img src=x onerror="window.__aurigaXss=12">` 与 `[evil](javascript:window.__aurigaXss=13)` 恶意载荷的外部会话条目执行 `external_session_preview`，检验 `ExternalPreviewList` 渲染纯文本、全局 `window.__aurigaXss` 为 `undefined`、危险链接或 `<script>`/`<img>` 计数为 `0`，且核对主会话侧栏列表在此浏览/预览过程中零新增条目；⑤ **一键登记或首条续聊切入主会话**：在具备写权限下分别点击“登记并打开”及输入首条提示词提交继续，校验发出 `external_session_prompt`、自动切换至“对话工作台”视图并激活对应 `sessionId` 的 `CursorStream` 订阅；同时验证只读/无写权限状态下不暴露可写登记按钮。
- 预期结果：① 无会话读权限范围隐藏外部原生会话入口，可用时全局零原生 `<select>`；② 分页列表准确追加下一页并清晰区分已登记与未登记会话；③ `CapabilityUnsupported` 展示友好提示且零未捕获异常；④ 恶意预览载荷以纯文本安全显示且零脚本执行，登记前主会话列表与本地对话库零新增条目；⑤ 登记或提交首条消息后精确触发 `external_session_prompt` 并无缝切回主会话订阅实时流。

### WKBN-008 宿主运维面板权限裁剪、脱敏诊断、一致性备份向导、停机确认与 `RawInspector`

- 用例级别：L2/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在 `clients/` 下通过 Vitest Node 单测验证 `ops-helpers.ts`、`inspector-helpers.ts`、`workbench-store.ts` 纯逻辑（含 `canReadSessions`/`canWriteSessions`/`canManageHost`、`WorkspacePreset` 持久化注入与无 `localStorage` 降级、`formatDoctorReportText`/`validateDoctorRedaction`、`validateBackupOutputPath`/`buildTerminalRestoreCommand`、`formatTimelineItemRawJson`），再通过 Playwright `chromium` + `webkit` 双内核验证完整交互：① **四类 `grantedScope` 权限矩阵与 `local_admin` 直通**：分别以 `local_owner`、`local_admin`、`remote_client` 与 `remote_notifier` 加载工作台——校验 `remote_client` 与 `remote_notifier` 完全隐藏“宿主运维”导航及全部管理按钮且不发送管理指令；校验 `local_admin` 下工作台跳过 `session_list`/`sessions_summary` 订阅（不弹会话无权报错阻塞界面）并直接呈现运维视图与实时 `HostStatusSnapshot`；② **常用工作区 & Harness 预设增删与回填**：在运维面板新增及删除常用预设，随后点击应用验证回填至新建会话表单与外部原生会话筛选路径；③ **`host_doctor` 脱敏诊断与 `host_backup_create` 一致性备份向导**：点击运行环境诊断核对回显 `os`、`arch`、`dataDirOk`、`pathEntriesCount`、`keyringAvailable`（无敏感凭据键）；分别输入空/非法路径验证前置校验拦截，再输入合法路径执行备份验证精确展示 `outputPath`、`nodeId`、`identityFingerprint`、`controlSchemaVersion`、`controlDbSha256`、`byteLen` 与高亮只读终端命令 `auri backup restore --input <PATH>`（界面零提供直接覆盖恢复按钮）；④ **`host_shutdown` 二次确认与 `RawInspector` 防 XSS**：点击“停止后台宿主”唤起 `@kobalte/core` `ConfirmDialog`（先点击取消确认未发出 `host_shutdown`，再重新打开并点击确认验证发出 `host_shutdown`）；在时间线含恶意文本的条目上点击“原始载荷”打开 `RawInspectorDrawer`，校验 `<pre><code>` 纯文本完整输出规范化 JSON、零脚本执行，并验证点击关闭按钮与按 `Escape` 均能正常收起抽屉。
- 预期结果：① Vitest Node 单测全绿通过所有权限矩阵、预设管理、诊断脱敏校验、备份路径/指令构造与 JSON 序列化边界；② `remote_client` 与 `remote_notifier` 严禁暴露宿主运维入口，`local_admin` 正常直通运维视图不受会话权限阻塞；③ 常用预设可持久/回填，脱敏诊断与备份指纹/路径及终端恢复指引完整回显；④ 停机命令受二次确认弹窗保护，`RawInspector` 纯文本安全展示全量字段且零 XSS、键盘 `Escape` 交互正常。

### WKBN-009 关窗活跃确认弹窗、异常断连显式重连、双内核新面板防溢出与全回归零退化

- 用例级别：L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在 `clients/` 下运行 Vitest Node 断连重连状态机单测（`npm --prefix clients run test:unit`）、全量前端静态门禁（`npm --prefix clients run check:static`）及 Playwright `chromium`（Blink）+ `webkit`（WebKit）双内核测试（`npm --prefix clients run test:e2e`，通过 `MockHostTestHandle` 冻结测试桩驱动）：① **关窗活跃拦截弹窗交互闭环**：经 `triggerCloseGuardWarning({ activeRuns: 1, pendingApprovals: 1, shouldWarn: true })` 触发 `auriga://close-guard-active` 唤起 `@kobalte/core` 关窗确认弹窗，核对活跃计数文案后先点击“取消”确认弹窗关闭且 `getConfirmCloseWindowCalls() === 0`；再次触发关窗事件并点击“仍要关闭”验证触发一次 `DesktopBridgePort.confirmCloseWindow()`（`getConfirmCloseWindowCalls() === 1`）；② **异常断连与显式重连（含失败保持断开可重试与成功恢复重建）**：经 `triggerHostDisconnect` 注入 `auriga://host-disconnected` 事件验证顶部徽标切换为断连态并显示显式“重新连接宿主”横幅；先经 `setNextReconnectOutcome({ ok: false, message: ... })` 模拟 `host.lock` 占位错误并点击重连，核对横幅保留断开状态、展示可读错误信息且解除按钮防重锁允许重试；随后切回成功结果再次点击“重新连接宿主”，验证前端严格先清理旧 `CursorStream` 与旧传输实例、触发一次 `reconnectHost()` 并保留原 `selectedSessionId` 以新 `DesktopBootstrapState` 完成 `FrameSessionTransport` 重建（非 Tauri 模式经 `MockHostTestHandle.createTransport()` 复用同一Mock 状态与计数而不覆写 `window.__aurigaMockHost`，零重复发送 `Hello`）、按权限重建 `Watch` 订阅与恢复当前已选会话流，顶部状态恢复已连接；③ **双内核窄视口防溢出、安全区与无报错校验**：在 `390×600` 窄视口与 `1280×800` 标准视口下分别切入外部原生会话面板（含超宽不可换行路径）、宿主运维面板（含超长备份路径/SHA-256 指纹）与打开 `RawInspectorDrawer`（含超长连续 JSON 串），切换三平台 `data-platform` 并测量根文档 `document.documentElement` 与外层壳 `[data-testid="desktop-shell"]` 满足 `scrollWidth <= clientWidth`、`scrollHeight <= clientHeight`（且内部 `.scroll-region` 保持 `scrollWidth <= clientWidth` 零水平外溢），确认无原生 `<select>`、无 `innerHTML`、无 `console.error` 与 `pageerror`；④ **静态门禁与既有回归零退化**：运行 `npm --prefix clients run check:static`（含 `tsc`、`eslint-plugin-solid`、`workspace-boundaries.test.mjs`、`security-boundaries.test.mjs`）以及 Playwright 中的 `/?smoke=1` `desktop-smoke.spec.ts` 与 `/` 既有 `WKBN-003`~`WKBN-006`（含 `/?scope=local_admin` 校验 `[data-testid="readonly-scope-notice"]` 可见）。
- 预期结果：① 关窗确认弹窗准确响应取消保活与确认放行；② 异常断连后失败重连不丢失断连提示并可重试，成功重连后旧订阅/传输彻底清理且新状态与流订阅完全恢复；③ 双内核窄视口与多栏下根文档、外层壳与全部受限面板均无未约束溢出，三平台安全区生效且全程零控制台报错或脚本异常；④ 全量静态门禁、`/?smoke=1` 与既有 `/` 核心回归保持全绿零退化。

### WKBN-010 `@auriga/contract-client` `MultiNodeSessionManager` 并发隔离、独立重连与零 DOM/Tauri 边界

- 用例级别：L1/L2/L4
- 操作步骤：在 `clients/` 下运行 Vitest Node 单测与静态边界测试（`npm --prefix clients run build && npm --prefix clients run check:static && npm --prefix clients run test:unit`）：① **三节点并发调度与 `(nodeId, sessionId)` 严格隔离**：在 `environment: "node"` 于 `clients/tests/unit/multinode-client.test.ts` 驱动 `MultiNodeSessionManager` 同时挂载 `"local"`、`remote-a`、`remote-b` 三个模拟 `RawFrameChannel` 节点，向三节点同一逻辑名称 `"sess-shared"` 交错发指令（含乱序响应）与订阅 `CursorStream`；② **单节点断连重连与错误分类相互绝缘**：对 `remote-a` 注入 2 个在途请求后触发 `network_unreachable` 断线并恢复重连；向 `remote-b` 分别注入 `tls_spki_mismatch` 与 `auth_rejected`（`DeviceRevoked`）；期间持续向 `"local"` 节点推送高频 `StreamDelta` 增量帧；③ **零 DOM 与零 `@tauri-apps/*` 静态守卫**：运行 `npm --prefix clients run check:static` 核实 `packages/contract-client/tsconfig.json` 保持 `"lib": ["ES2023"]` 与严格模式，且 `security-boundaries.test.mjs` / `workspace-boundaries.test.mjs` / ESLint 校验 `multinode.ts` 零 DOM 与零 Tauri 绑定。
- 预期结果：① `"local"`、`remote-a`、`remote-b` 即使复用同名会话也维持各自独立状态、游标与响应映射；② `remote-a` 断线仅拒斥其自身 2 个在途请求并在重连后恢复；`remote-b` 错误精确归类而绝不波及 `"local"` 与 `remote-a`；`"local"` 实时流全程零掉帧与零中断；③ `@auriga/contract-client` 纯 Node 与零 DOM/Tauri 静态门禁全绿。

### WKBN-011 本机默认直启工作台、多节点分组侧栏、跨节点 `auriga-blob` 兼容与双内核零回归

- 用例级别：L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在 Vitest Store 单测（`workbench-multinode.test.ts`）及 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核（`npm --prefix clients run check`）下验证：① **默认直启主工作台与废弃引导彻底清除**：初始化桌面工作台（不带任何已移除的引导参数），校验直接连接本机宿主并进入三栏主工作台视图，核查 DOM 中零出现 `startup-mode-dialog`、`startup-choose-remote-only-btn`、`remote-only-empty-view` 与 `enable-local-host-btn`，同时验证 `DesktopBridgePort` 与 `WorkbenchStoreState` 已移除 `startupMode`、`selectStartupMode` 与 `enableLocalHost`；② **多节点分组侧栏、跨节点 `auriga-blob` 透传与权限裁剪**：同时挂载 1 个本机节点（`local_owner`）与 2 台远程节点（在线 `remote_client` 与 `remote_notifier`/断连节点），验证分组侧栏按节点清晰分组展示在线状态与会话列表并各自切换新建；触发跨节点 `loadBlobRange` 验证非 Tauri 测试请求发送 `/__mock_blobs/<blobId>?nodeId=<nodeId>`；验证远程节点视图下设置中心本机运维入口完全隐藏、`remote_notifier` 隐藏会话写入口；③ **双内核防溢出、零原语违规与全面回归**：在 `390×600` 窄视口与 `1280×800` 视口注入超长节点名/标题，检验 `chromium` 与 `webkit` 下无水平/垂直溢出、零原生 `<select>`、零 `innerHTML`、零控制台报错，并复跑既有 `/?smoke=1` 与 `WKBN-003`~`WKBN-009`。
- 预期结果：① 工作台冷启动即直接进入「本机 + 远程多节点」主界面，全量 DOM 与类型接口零残留首次引导弹窗、纯远程空态或切回本机入口，且不误触发本机断连错误横幅；② 多节点分组侧栏、`(nodeId, sessionId)` 切换、`/__mock_blobs/<id>?nodeId=` 参数透传及四级权限裁剪均严格生效；③ `chromium` 与 `webkit` 双内核窄/宽视口零溢出、零 `<select>`、零 `innerHTML`、零 `console.error`/`pageerror`，`/?smoke=1` 与既有 `WKBN-003`~`WKBN-009` 全绿零回归。

### WKBN-012 工作台添加与配对远程节点向导、2A 轮询反馈、节点操作与双内核无溢出

- 用例级别：L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在 Playwright `chromium` 与 `webkit` 双内核（含 `390×600` 窄视口与 `1280×800` 视口）及 Vitest 下驱动「添加远程节点」向导与探活交互：① **无效输入前端立即拦截**：分别粘贴空串、非 `auriga-pair:v1:` 前缀、畸形 Base64、明文 `http://`、`ws://` URL 与非 64 位 hex `spkiSha256`，核验前端报错阻断且 `submitPairing` 调用次数保持 `0`；② **有效配对码指纹展示、脱敏与 2A 轮询**：先后粘贴合法 `https://` 与 `wss://` 配对码，确认面板回显目标地址、`nodeId` 与 4 字符分组 SPKI 指纹并扫描弹窗全部 DOM 文本及属性确认零出现 `pairingToken`/`auriga-pair:v1:` 原文；提交后轮询观测 `pending` → `approved` 自动出现在左侧在线分组，并另测 `rejected` 与 `expired` 错误反馈；③ **断连分类、重连移除与高并发系统事件节流断言**：分别注入 `network_unreachable`、`tls_spki_mismatch`、`auth_rejected`、`self_loopback` 核对区分文案，测试手动断开/重连/移除节点，并在 `300ms` 内连续派发 `5` 次 `window` `online` + `focus` + `visibilitychange` 事件，断言测试桩 `probeRemoteConnections` 被节流钳制仅触发 `=== 1` 次；④ 测量双内核窄视口零溢出与零报错。
- 预期结果：① 非法前缀/`http://`/`ws://`/非 64-hex SPKI 均在前端零发请求拦截；② `https://` 与 `wss://` 有效配对码均精准展示目标地址与分段 SPKI 且 DOM 零泄漏 `pairingToken`；2A 轮询状态流转准确；③ 四类断连提示明确区分，连续多事件派发严格节流至 `1` 次探测调用，节点操作无误；④ 双内核零 `<select>`、零 `innerHTML`、零溢出与零控制台报错。

### WKBN-013 `HostOpsPanel` 本机远程网关热开关、配对码签发、2A 审批与设备撤销界面

- 用例级别：L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在 Playwright `chromium` 与 `webkit` 双内核（含 `390×600` 窄视口与 `1280×800` 视口）及 Vitest 单元测试下验证宿主远程运维 UI：① **权限隐藏对照**：以 `grantedScope = "remote_client"`（及 `"remote_notifier"`）加载，确认彻底隐藏整个 `HostOpsPanel` 及全部远程开关、配对码、2A 审批与设备撤销按钮；② **热开关默认地址 `127.0.0.1:0` 与自定义证书预检弹窗**：以 `local_owner`（对照 `local_admin`）进入运维面板远程区，留空监听地址以自签名点击「开启远程网关」确认弹窗回显默认 `127.0.0.1:0`、`SelfSignedSpkiPinned` 与 `hostStatus.identityFingerprint` 分组 SPKI；再填写自定义监听地址与模拟 PEM 路径，验证通过 `inspectTlsCert` 预检返回真实叶证书 SPKI 指纹后再弹出 `ConfirmDialog`（先点取消零发送 `remote_enable`，再确认后发送 `remote_enable` 并显示 `listenAddr` 与「关闭远程网关」）；点击关闭验证 `remote_disable`；③ **短期配对码生成与安全复制**：输入可选通告地址（校验页面存在无中继、需自行保障网络可达性的提示文案）与 TTL（测 `<30` / `>600` 前端与校验拦截），生成后观测倒计时、调用受控剪贴板复制并核验不显示永久私钥；④ **2A 轮询队列真实契约审批/拒绝**：通过 `pairing_requests_list` 轮询获取真实字段（`requestId`、`deviceId`、`role`、4 字符分组 `publicKeyFingerprint`、`createdAtMs`、`expiresAtMs`，无虚构设备名），经 `ConfirmDialog` 批准第一条触发 `pairing_request_decide(Approve)`，拒绝第二条触发 `Reject`；⑤ **已配对设备清单与二次确认撤销**：合并 `WatchTopic::PairedDevices` 与 `device_list`（展示 `deviceId`、`role`、`revoked`、`authGeneration`、`publicKeyFingerprint`、`tamperedRecordCount`），点击撤销先测弹窗取消再确认触发 `device_revoke` 并核验列表刷新为 `revoked: true`；全程检验零 `<select>`、零 `innerHTML`、窄视口无溢出与零报错。
- 预期结果：① `remote_client`/`remote_notifier` 下远程运维彻底不可见；② 开启默认回退 `127.0.0.1:0`，自签名与自定义 PEM 均经受控 `ConfirmDialog` 展示真实监听地址、模式与叶证书 SPKI 指纹后才执行；③ 短期配对码显示倒计时与无中继提示、边界拦截有效且可复制；④ 2A 队列字段完全对齐 `auriga-protocol`，审批与拒绝即时更新列表；⑤ 设备撤销经二次确认生效；双内核零原生 `<select>`、零 `innerHTML`、窄/宽视口零溢出及零 `console.error`/`pageerror`。

### WKBN-014 本机与远程节点存储账单展示、软水位提示、二次确认瘦身及远程权限严格裁剪

- 用例级别：L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在 `clients/` 下先运行纯逻辑单元测试与全量静态门禁（`npm --prefix clients run check:static && npm --prefix clients run test:unit`，验证 `storage-helpers.ts` 的 `formatBytes`、`formatBpsPercent`、`summarizeSoftWarnings`、未知 `StorageSoftWarningKind::Unknown` 兜底展示与路径脱敏辅助），再通过 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核在 `900×700` 窄视口及 `1280×800` 标准视口下验证完整工作台多节点存储交互（同时保持既有 `desktop-smoke.spec.ts` 与既有面板零退化）：① **本机 `local_owner` 存储账单、软水位横幅与二次确认瘦身**：在 `HostOpsPanel` 下确认渲染 `NodeStoragePanel`，校验展示 `aurigaManagedTotalBytes`、卷可用空间、`control.db`、`transcript.db` 有效数据页与 Freelist 空闲页、WAL 体积、子代理万分比占比、`blobs/` 四分类占用的数值、本机原生参考目录 `displayPath` 与 `[data-testid="storage-soft-warning-banner"]` / `[data-testid="node-storage-warning-pill"]` 软水位提醒；点击 `[data-testid="storage-compact-btn"]` 弹出 `@kobalte/core` `[data-testid="storage-compact-confirm-dialog"]`（核对确认文案明确告知仅折叠已归档会话与已完结子代理过程输出并永久保留全部主对话与图像附件），先点击取消核对未派发 `storage_compact_cold`；再次打开并点击确认，验证发出 `storage_compact_cold`、页面展示释放字节与折叠条数反馈并自动触发 `storage_stats` 刷新账单；② **`remote_client` 远程节点脱敏账单与严苛权限裁剪**：切换至 `grantedScope === "remote_client"` 的已配对远程节点，点击节点存储视图入口加载 `<NodeStoragePanel />`，校验脱敏账单正确呈现且原生目录 `displayPath === null` 处仅显示脱敏占位说明（DOM 全文严禁包含宿主机本地绝对路径如 `C:\Users\...` 或 `/home/...`），完成一次二次确认瘦身交互；**同时严格断言**在 `remote_client` 节点下 DOM 中 `HostOpsPanel` 容器及全部本机专属运维入口（远程网关开关、配对码签发、待审配对审批、设备列表/撤销、一致性备份、宿主停机按钮）元素计数严格等于 `0`；③ **`remote_notifier` 不可见存储视图**：切换至 `grantedScope === "remote_notifier"` 的远程节点，断言工作台不渲染存储入口与 `NodeStoragePanel` 内容，且传输层未对该节点发出 `storage_stats` 或 `storage_compact_cold`；④ **跨内核零原语违规与无溢出守卫**：在双内核各视口下统计全局原生 `<select>` 计数、检测零 `innerHTML` 违规、测量 `document.documentElement` 与 `[data-testid="desktop-shell"]` 满足 `scrollWidth <= clientWidth`、`scrollHeight <= clientHeight` 零双轴溢出，且存储面板所在内部 `.scroll-region` 与卡片容器满足 `scrollWidth <= clientWidth`（零水平溢出、无截断遮挡），并全程采集 `console.error` 与 `pageerror`。
- 预期结果：① `storage-helpers.ts` 单元测试与 `check:static`（含 `tsc`、`eslint-plugin-solid`、`workspace-boundaries.test.mjs`、`security-boundaries.test.mjs`）全绿通过；② 本机 `local_owner` 与 `remote_client` 均可准确呈现存储账单拆解与纯提示性软水位横幅/徽标，取消确认弹窗零发送指令，确认瘦身后即时派发 `storage_compact_cold` 并刷新账单与释放摘要；③ `remote_client` 下脱敏路径严禁泄露宿主机本地绝对路径，且 `HostOpsPanel` 及全部本机专属管理按钮计数严格为 `0`；`remote_notifier` 彻底隐藏存储视图且零发送存储指令；④ `chromium` 与 `webkit` 双内核窄/宽视口下全程无水平或垂直未约束溢出、全局零原生 `<select>`、零 `innerHTML`、零 `console.error` 与零 `pageerror`。

### WKBN-017 `HostOpsPanel` `RemoteNotifier` 2A 角色审批警示、推送绑定脱敏摘要、分级撤销及 `remote_client` 视图隔离

- 用例级别：L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在 `clients/` 下依次执行静态检查、Vitest 单元测试与 Playwright `chromium`（Blink）+ `webkit`（WebKit）双内核回归（`npm --prefix clients run check:static && npm --prefix clients run test:unit && npm --prefix clients run test:e2e`，含既有 `desktop-smoke.spec.ts` 与 `desktop-workbench.spec.ts` 零退化检查，结果摘要记录于 `testing/runs/m5-notifier-ui-and-schema-probe/`）：① **纯逻辑辅助 Vitest 单元测试（`pairing-helpers.ts`）**：校验 `summarizePairedDevicesRoles`（统计总数、`clientCount`、`notifierCount`、`activeNotifierCount`）、`formatPairingRoleLabel`（`notifier` / `client` / `unknown`）、`describePairingApproveConfirm`（突出 `notifier` 仅 `RemoteNotifier` 只读加密摘要订阅权且无会话读写及命令权）、`formatDevicePushBindingBadge`（区分 `notifier` 的 `boundPushTargetCount` 与 `client` 的 `pushTargetConfigured` / `pushBindingNotifierId`，且不接受或拼接原始 HPKE 公钥与 `pt_*`）及 `describeDeviceRevokeConfirm`（区分 `notifier` 踢断中继并级联擦除绑定推送目标 vs `client` 清除自身 HPKE 公钥与绑定）；② **`local_owner`（对照 `local_admin`）2A 待审角色警示与指纹弹窗审批**：在 `chromium` 与 `webkit` 下以 `local_owner` 进入 `HostOpsPanel`，通过 `mock-transport.ts` 模拟传输/后端账本测试钩子注入同时含 `notifier` 与 `client` 的待审 2A 请求与已配对设备（`PairedDeviceSummary` 仅含脱敏字段 `pushTargetConfigured`、`pushBindingNotifierId`、`boundPushTargetCount`，同时在 `mock-transport.ts` 测试后端侧额外持有原始 HPKE 公钥与 `pt_0123456789abcdef0123456789abcdef` 哨兵值以便断言前端零拼接、零泄露），核对 `remote-pending-requests-section` 中 `[data-testid="pending-role-badge-${req.requestId}"]` 准确区分 `notifier` 与 `client` 且对 `notifier` 展示受限只读中继作用域警示；点击批准 `notifier` 请求打开 `pairing-approve-confirm-dialog`，核对弹窗突出显示 `notifier` 受限角色提示与 64 位分段公钥指纹，先点取消再确认批准；③ **已配对设备脱敏摘要、`paired_devices` 实时更新与分级撤销弹窗**：检查 `[data-testid="remote-devices-role-counts"]` 角色分布统计与每行 `[data-testid="device-push-binding-badge-${dev.deviceId}"]` 的中继受管计数及客户端绑定就绪状态；通过模拟传输下发 `WatchTopic::PairedDevices` 实时更新，验证计数与徽标即时同步刷新；全量检索页面与弹窗全部 DOM 文本及属性，核验零出现 `mock-transport.ts` 测试后端持有的原始 HPKE 公钥或 `pt_<32hex>` 哨兵串；分别点击 `client` 与 `notifier` 的撤销按钮核对 `device-revoke-confirm-dialog` 分级影响文案（先点取消验证列表保留，再确认撤销 `notifier` 验证发出 `device_revoke` 并联动刷新状态）；④ **`remote_client`（及 `remote_notifier`）视图隔离与双内核窄视口防溢出**：切换至 `remote_client` 与 `remote_notifier` 节点，断言 `[data-testid="host-ops-panel"]`、`remote-pending-requests-section`、`remote-paired-devices-section` 与所有远程治理控件元素计数严格为 `0`；在 `1280×800` 与 `390×600` 窄视口下校验 `document.documentElement` 与 `[data-testid="desktop-shell"]` 满足 `scrollWidth <= clientWidth`、`scrollHeight <= clientHeight`（内部 `.scroll-region` 零水平溢出）、全局原生 `<select>` 数为 `0`、全源码零 `innerHTML` 违规且全程零 `console.error` 与零 `pageerror`。
- 预期结果：① `check:static`（含 `tsc`、`eslint-plugin-solid`、`workspace-boundaries.test.mjs`、`security-boundaries.test.mjs`）与 `pairing-helpers.ts` 全部 Vitest 单元测试 100% 通过；② `local_owner` 待审队列与 `pairing-approve-confirm-dialog` 明确区分 `notifier` 与 `client` 角色并突出展示 `notifier` 受限只读中继提示与分段 64 位公钥指纹；③ 已配对设备准确展示 `boundPushTargetCount` 与 `pushTargetConfigured`/`pushBindingNotifierId` 脱敏摘要且随 `paired_devices` 实时更新，DOM 全文与属性中原始 HPKE 公钥和完整 `pt_*` 出现次数严格为 `0`，撤销弹窗精确区分 `notifier`（踢断并级联擦除）与 `client`（清除公钥与绑定）；④ `remote_client` 与 `remote_notifier` 视图下远程治理卡片与控件计数严格为 `0`；Playwright `chromium` 与 `webkit` 在 `1280×800` 与 `390×600` 窄视口下均零水平/垂直溢出、全局原生 `<select>` 数为 `0`、零 `innerHTML` 违规、零 `console.error`/`pageerror`，且既有 `desktop-smoke.spec.ts` 与工作台回归全绿零退化。

### WKBN-018 `@auriga/contract-client` 投影透传与双内核 `MessageCard` 取消排队状态徽章安全渲染及全回归

- 用例级别：L2/L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在 `clients/` 下依次执行全量前端静态门禁（`npm --prefix clients run check:static`）、Vitest Node 单测（`npm --prefix clients run test:unit`）与 Playwright `chromium`（Blink）+ `webkit`（WebKit）双内核 E2E 回归（`npm --prefix clients run test:e2e`）：① **`@auriga/contract-client` 投影器与 `mock-transport` 单测**：在 `clients/tests/unit/contract-client-timeline-recovery.test.ts` 与相关 Vitest 单测中，验证 `historyItemToProjected` 与 `mergeDeltaIntoList` 对 `promptStatus: "cancelled_queued"`、省略/`null` 默认值、`mergeMode === "replace"` 覆盖更新与 `"append"` 保留更新、以及 `anchorSeq` 顺序排列的精确透传；验证 `mock-transport.ts` 在 `session_cancel` 时对缓冲排队提示词补发 `UserPrompt`（`promptStatus: "cancelled_queued"`, `isComplete: true`）并清零 `queuedInputs`；② **实时入队后点击「取消运行」渲染状态徽章**：在 Playwright `chromium` 与 `webkit` 双内核（`1280×800` 标准视口与 `390×600` 窄视口）下以 `local_owner` 启动运行中会话，向队列输入并提交含完整原文的排队提示词（核对排队角标递增），随即点击「取消运行」；检查该未派发条目对应的 `MessageCard` 外层 `<article>` `data-prompt-status="cancelled_queued"` 与 `tl-card-cancelled-queued` 类、头部 `[data-testid="timeline-prompt-status-..."]`（`.tl-status-cancelled-queued`）徽章文本（`已取消（未派发）`）及正文完整未改写原文本（含普通已派发 `UserPrompt` 对照卡不显示该徽章）；③ **历史回放含恶意 XSS 载荷原文零执行**：注入并切换回放携带 `promptStatus: "cancelled_queued"` 且正文包含 `<script>window.__aurigaXss=91</script>`、`<img src=x onerror="window.__aurigaXss=92">` 与 `[evil](javascript:window.__aurigaXss=93)` 的历史条目，校验状态徽章、原始纯文本展示、全局 `window.__aurigaXss === undefined` 与零可执行危险链接；④ **双内核防溢出、静态安全红线与既有工作台回归**：在双内核各视口下检测 `document.documentElement` 与 `[data-testid="desktop-shell"]` 满足 `scrollWidth <= clientWidth`、`scrollHeight <= clientHeight`（内部 `.scroll-region` 零水平外溢）、全源码零 `innerHTML`、全局原生 `<select>` 数为 `0`，全程无 `console.error` 与 `pageerror`，并同步复跑 `/?smoke=1` `desktop-smoke.spec.ts` 与 `WKBN-003`~`WKBN-006`。
- 预期结果：① `check:static`（含 `tsc`、`eslint-plugin-solid`、`workspace-boundaries.test.mjs`、`security-boundaries.test.mjs`）与 Vitest Node 投影器/`mock-transport` 单测 100% 通过；② 运行中入队后取消时，未派发提示词精确呈现为带有 `data-prompt-status="cancelled_queued"` 与头部「已取消（未派发）」徽章的 `MessageCard` 且原文完整无改写，正常已派发提示词不误显示该徽章；③ 含恶意脚本与危险链接的已取消排队历史条目以受控纯文本完整保留原文，`window.__aurigaXss` 始终保持 `undefined`，零脚本执行；④ `chromium` 与 `webkit` 双内核标准/窄视口均零双轴溢出、零原生 `<select>`、零 `innerHTML`、零 `console.error`/`pageerror`，且 `desktop-smoke.spec.ts` 与 `WKBN-003`~`WKBN-006` 回归全绿。

### WKBN-019 三主题设计令牌、分模块样式隔离、三平台安全区与受控单色矢量图标体系校验

- 用例级别：L1/L2/L3/L5（Windows 本地静态扫描 + Node 单测 + Playwright 双内核）
- 操作步骤：在仓库根目录与 `clients/` 下依次执行：① **静态类型安全边界与文件扫描断言**（`npm --prefix clients run check:static && npm --prefix clients run test:unit`）：`check:static` 验证 TS 严格编译、`eslint-plugin-solid`、工作区边界及 `security-boundaries.test.mjs`（零 `innerHTML`、零原生 `<select>`、`styles -> components -> workbench` 单向导入）；`workbench-shell-foundation.test.ts` 通过 `node:fs` 读取 `src/styles/*.css`、`src/app.tsx`、`src/components/ui/*`、`src/workbench/layout/*` 与 `tsconfig.json`，直接扫描并断言 `src/styles/` 包含全部 7 个分模块 CSS 且于 `src/app.tsx` 顺序导入、全量 CSS 去掉注释后零 `backdrop-filter`、`components/ui/` 零外部 `http://` / `https://` CDN 引用、`tsconfig.json` 不含 `.tsx` 编译污染、F-01 新增源码零 `<select` 与 `innerHTML`；② **主题映射与图标定义纯模型单测**（`npm --prefix clients run test:unit`）：验证 `normalizeThemeScheme` 对 `"obsidian"`/`"slate"`/`"daylight"`、旧版 `"dark" -> "obsidian"`、`"light" -> "daylight"` 及非法空值的归一化结果；校验 `ICON_NAMES.length >= 35`（含 `auriga-brand`、`driver-codex`、`driver-agy`、`driver-pi` 且所有图元非空）与 `resolveDriverIconName` 解析逻辑；③ **双内核主题、三平台安全区、受控图标与无模糊遮罩 DOM 验证**（`npm --prefix clients run test:e2e`）：在 Playwright `chromium` 与 `webkit` 访问 `/?shell-preview=1`，依次切换 `obsidian`、`slate`、`daylight` 核对 `<html data-theme>` 及 `--bg-canvas` / `--accent` 计算值；通过 `PlatformSelect` 依次切换 `macOS`（`tauri-macos`）、`Windows`（`tauri-windows`）与 `Linux`（`tauri-linux`），读取 `getComputedStyle(document.documentElement)` 的 `--safe-top` / `--safe-left` / `--safe-right`（`28px/72px/0px` vs `0px/0px/138px` vs `0px/0px/0px`）、顶栏 `.aw-topbar` 计算 `padding` 及快捷键文本（`⌘K`/`⌘J` vs `Ctrl+K`/`Ctrl+J`）；核查无边框拖拽属性 `data-tauri-drag-region`、驱动图标及默认装饰图标属性 `aria-hidden="true"`（无 `role="img"`），以及显式传入 `label` 的 `<Icon>` 切换为 `role="img"` + `aria-label` 且无 `aria-hidden`；打开模态层读取遮罩计算样式验证 `backdropFilter === "none"` 且背景实色半透明非空。
- 预期结果：① `check:static` 与文件扫描单测 100% 通过，零 `innerHTML`、零原生 `<select>`、零 `backdrop-filter`、零外部图标 CDN、单向导入与 7 个样式文件拆分严格成立；② `normalizeThemeScheme`、`isDarkThemeScheme`、`formatShortcutHint` 与全部图标定义断言全绿；③ `chromium` 与 `webkit` 双内核下三套主题色阶切换准确，Windows / macOS / Linux 三平台安全区计算样式、顶栏 `padding` 与快捷键提示一致生效，受控 SVG 图标默认 `aria-hidden="true"` 且带 `label` 时准确暴露无障碍角色与标签，模态遮罩 `backdropFilter === "none"` 且全程零 `console.error` 与 `pageerror`。

### WKBN-020 三栏可拖拽插槽壳层、窄视口抽屉零溢出、全局 LIFO Escape 焦点栈与外围守护挂接

- 用例级别：L2/L3/L5（Windows 本地 Node 单测 + Playwright 双内核及全回归）
- 操作步骤：在仓库根目录与 `clients/` 下依次执行：① **纯逻辑模型单测与事件传播 Spy 校验**（`npm --prefix clients run test:unit`）：验证 `clampLeftSidebarWidth`（默认 `276`、钳位 `240..=360`、非有限数回退）、`clampRightPanelWidth`（默认 `288`、钳位 `240..=640`）、`computeDragWidth` 方向增量、`classifyViewportMode` 与 `reconcilePaneVisibilityOnResize`（`<1140` 收起右栏、`<768` 左栏收起抽屉）；驱动 `createEscapeStack` 按倒序压入 `inline_edit` / `modal` / `modal_substate` / `floating_menu` 后连续 `dispatch()`，测试同层 LIFO、同 `id` 置顶刷新、`ESCAPE_PASS_THROUGH` 显式透传与返回 `false` 的 setter 简写不误透传；使用 Spy 验证 `handleKeyDown` 命中栈项时精确调用 `preventDefault()`、`stopPropagation()` 与 `stopImmediatePropagation()`（各 `1` 次），在 IME 组词期均调用 `0` 次，在栈空且焦点位于 `TEXTAREA` 时仅调用 `blur()` 而不触发栈外冒泡层的后台取消回调；② **1280×800 拖拽调宽、双击复位与双视口零溢出**（`npm --prefix clients run test:e2e`，访问 `/?shell-preview=1`）：在 `chromium` 与 `webkit` 下验证左栏初始 `276px`、右栏初始 `288px`；拖拽左分隔条至超上限与超下限确认分别钳位在 `360px` / `240px` 并双击复位至 `276px`；拖拽右分隔条左移加宽并双击复位至 `288px`；切至 `1000×800` 验证右栏自动收起，切至 `390×600` 验证左栏转为默认收起浮层抽屉、顶栏右栏开关隐藏，点击展开抽屉确认遮罩 `backdropFilter === "none"` 后按 `Escape` 收起抽屉；在 `1280×800` 与 `390×600` 注入超宽不可换行文本后断言 `documentElement` 与 `[data-testid="workbench-shell"]` 满足 `scrollWidth <= clientWidth`、`scrollHeight <= clientHeight`；③ **四级 LIFO `Escape`、Kobalte 下拉不截胡与捕获阶段防抢跑叠加态实测**：在运行态徽标激活时同时打开 4 层叠加态并聚焦输入框，连续按 `Escape` 观测 `floating_menu -> modal_substate -> modal -> inline_edit -> input blur` 顺序且后台运行态徽标保持活跃；打开 `RawInspectorDrawer` 的同时叠加 `floating_menu` 浮层，首次按 `Escape` 验证仅关闭浮层而 `raw-inspector-drawer` 保持可见，再次 `Escape` 才关闭 `RawInspectorDrawer`；在打开模态框或窄视口左栏抽屉的同时点击展开 `@kobalte/core` `PlatformSelect` 下拉，按 `1` 次 `Escape` 验证仅关闭下拉弹出层而底层模态/抽屉仍保持可见；④ **外围守护挂接、`RemoteNotifier` 分流与无引导预览验证**（`npm run check:spec && npm run check:web`）：触发 `CloseGuard`（验证按钮取消与确认回调及 `busy: true` 时 `Escape` 不可关闭且屏蔽 `Ctrl+K`），验证壳层及预览页零渲染 `startup-mode-dialog`；切换 `remote_notifier` 受限视图验证三栏、`rawInspector` 与顶栏左/右开关均隐藏且零溢出，并复跑既有 `/?smoke=1` 与 `/` 全套回归。
- 预期结果：① 纯逻辑宽度钳位、断点转换、四级 LIFO（含 `ESCAPE_PASS_THROUGH` 防误透传）、事件传播阻断 Spy 与防误杀测试 100% 通过；② `chromium` 与 `webkit` 双内核下左右分隔条拖拽钳位、双击复位、`<1140` / `<768` 断点响应式与双视口超宽注入零溢出全部成立；③ 四级 `Escape` 严格单步逐层剥离且栈空仅失焦不误停运行回合，叠加 `RawInspectorDrawer + floating_menu` 时捕获阶段阻断冒泡抢跑有效，打开 `@kobalte/core` 下拉框按 `Escape` 优先关闭下拉而不误关底层模态/抽屉；④ `CloseGuard`（含 `busy` 保护）、`RemoteNotifier`（屏蔽三栏与 `rawInspector`）及既有 `/?smoke=1` 和 `/` 全量回归保持全绿，零 `startup-mode-dialog`，全程零原生 `<select>`、零 `innerHTML`、零 `console.error` 与 `pageerror`。

### WKBN-021 `@auriga/contract-client` 全字段结构化投影、空值保护与主子会话树待决门禁聚合冒泡

- 用例级别：L2/L4
- 操作步骤：在独立工作树下执行 `npm --prefix clients run check:static` 与 `npm --prefix clients run test:unit`（聚焦 `clients/tests/unit/contract-client-timeline-recovery.test.ts`、`clients/tests/unit/timeline-helpers.test.ts` 与 `clients/tests/unit/workbench-ops-inspector.test.ts`）：① **纯环境与全字段手写字面量编译边界**：核查 `packages/contract-client/tsconfig.json` 锁定 `"lib": ["ES2023"]`、`exactOptionalPropertyTypes: true` 且 `src/timeline.ts` 零 DOM / 零 `@tauri-apps/*` 导入；验证 `WorkbenchShellPreview.tsx` 及测试夹具补齐 `fileDiff`、`turnUsage`、`compactedAtMs`、`payloadRawBytes`、`planChecklist`、`elicitationCard` 后全量 `check:static` 零报错；② **历史分页与实时 `append` / `replace` 投影及显式 `null` 保护**：在 `contract-client-timeline-recovery.test.ts` 中通过 `applyHistoryPage` 注入包含 `fileDiff`、`turnUsage`、`compactedAtMs`、`payloadRawBytes`、`planChecklist` 与 `elicitationCard` 的历史条目（同时验证字段缺省回落为 `null`），再通过 `applyStreamDelta` 执行 `append` 与 `replace` 新增及原位更新，随后对同一条目下发携带显式 `null` 结构化字段的后续增量帧并核对已有非空载荷、`compactedAtMs` 与 `payloadRawBytes` 保留状态；③ **多层主子/孙会话树待决门禁聚合、终态退场与环引用防御**：构造包含根会话（`mainItems`）、一级子会话（`sub-1`）与二级嵌套孙会话（`sub-1-1`）的多层委派树（分别通过 `subagentIndex` 与 `subagent_delegation` 卡片构建父子边），在根、子、孙三层交错注入 `pending` 态 `approval_card` 与 `elicitation_card`（含跨作用域重复 `approvalId`/`elicitationId` 不同 `lastItemEventSeq` 条目及同序号更深层条目），调用 `collectSessionTreePendingGates(state)` 校验去重结果、排序规则（`depth` 升序、`anchorSeq` 升序、`itemKey` 字典序）及 `pendingApprovalCountBySubagent` / `pendingElicitationCountBySubagent` 向祖先路径冒泡总和；随后注入较晚事件序号的 `approved`、`submitted` 与 `cancelled` 终态增量再次聚合；最后人为构造包含自环边（`parentSessionId === subagentSessionId`）及 `sub-a -> sub-b -> sub-a` 异常环状父子索引的数据输入并调用 `collectSessionTreePendingGates`。
- 预期结果：① `check:static` 全部通过，`@auriga/contract-client` 保持严格纯 `ES2023` 零浏览器/宿主依赖且 `ProjectedTimelineItem` 手写字面量全仓类型兼容；② 历史分页回读与实时 `append` / `replace` 增量精确透传全部六个新增结构化字段，后续增量中显式 `null` 字段绝不覆盖清空已有的非空结构化载荷，且 `compactedAtMs` 与 `payloadRawBytes` 原样保留；③ `collectSessionTreePendingGates` 按 `lastItemEventSeq` 最新态完成全树去重并准确输出根/子/孙三层活跃 `pending` 审批与提问列表，孙会话待决计数正确向直接父子会话与各级祖先累加冒泡；收到 `approved` / `submitted` / `cancelled` 终态后立即从待决列表移出并清零祖先冒泡计数；存在异常环状父子索引时函数有界终止返回而不抛出栈溢出或陷入无限循环。

### WKBN-022 多节点工作台状态机、防跳台守卫、复合键草稿与四类租约释放、零落库外部预览及确定性 Mock 契约全回归

- 用例级别：L2/L5（Windows 本地 Node 单测 + Playwright 双内核全回归）
- 操作步骤：在独立工作树下执行 `npm --prefix clients run check:static`、`npm --prefix clients run test:unit`（覆盖 `clients/tests/unit/workbench-store.test.ts`）与 `npm run check:web`（含 `vite build` 及 Playwright `chromium` + `webkit` 双内核全套端到端测试 `desktop-smoke.spec.ts`、`desktop-workbench.spec.ts` 与 `workbench-shell.spec.ts`）：① **活跃回合状态机闭环**：在 `workbench-store.test.ts` 中构造同一会话依次经历：存在待决 `elicitation_card`（`question`）→ 工具/正文流式输出或子代理运行中（`running`）→ 出现待决 `approval_card`（`approval`，含主/子/孙树待决审批或时间线未加载时回退 `summary.pendingApprovals`）→ 全部门禁裁决且主/子时间线与子代理收敛完结（`done`，对照空时间线为 `idle`），逐阶段调用 `hasLiveRunningWork`、`isThreadBlockedOnUser`、`isThreadActiveTurn` 与 `computeThreadLifecycleStatus`；② **筛选态解耦与防跳台守卫**：设置 `sidebarStatusFilter` 为 `"blocked"`（或 `"running"`）并锁定当前打开会话，通过 `canKeepActiveThreadPinned(summary, sessionNodeId, nodeConnected, statusFilter, nodeScope)` 验证按会话所属 `sessionNodeId` 核对 `nodeScope`（涵盖 `nodeScope === "all"` 与指定节点匹配/不匹配场景），并核对在该会话依次由 `approval` 变为 `running` 再收敛为 `done`（不满足 `"blocked"`/`"running"` 条件）后画布是否仍保持固定；对照验证仅在通过 `applySidebarFilter` 主动点击其他筛选胶囊、或所属节点断线/移除、或 `sessionNodeId` 不符合 `nodeScope`、或归档态与 `"archived"` 筛选不一致时才重选会话；③ **复合键草稿/引用芯片/附件隔离与四类 `blob_lease_release` 异常处理**：通过 `makeSessionKey` 与 `makeExternalPreviewKey` 分别在同节点多会话（`local::s1`、`local::s2`）、跨节点会话（`remote-a::s1`）及外部预览会话间写入独立草稿文本、`@` 工作区相对路径引用芯片与 `pendingAttachments`（同步校验向下兼容镜像 `state.pendingAttachments`），来回切换后在 `local::s1` 执行发送；注入测试 Spy `releaseBlobLease` 并依次触发四类清理：① 移除单个未发附件（`"remove_attachment"`）；② 调用 `removeSessionLocally` 硬删除会话（`"session_delete_hard"`）；③ 调用 `disconnectRemoteNode` 与 `removeRemoteNode`（`"remote_node_disconnect"` / `"remote_node_remove"`，清扫该节点常规与外部预览作用域并同步置空归属该节点的 `externalPreviewThread`）；④ 离开未接管外部预览会话（`"leave_external_preview"`）；在其中第 1 个 `blobId` 释放回调分别构造同步 `throw` 与异步 `Promise.reject`，核对其余 `blobId` 释放及本地字典清理是否继续执行；④ **零落库外部预览槽位生命周期**：调用 `openExternalPreviewThread` 打开未登记外部原生历史会话，校验 `state.externalPreviewThread` 内容及 `state.sessions`、`nodesById[*].sessions`、`timelinesByKey` 均未写入该会话；分别测试切回常规会话/切节点/`disconnectRemoteNode` & `removeRemoteNode`/`clearExternalPreviewThread` 销毁清理，以及调用 `adoptExternalPreviewThread(registeredSessionId)` 将 `ext::...` 非空草稿/引用/附件迁入目标会话键后删除 `ext::...` 僵尸键并接管转正切入目标已登记会话；⑤ **确定性 `mock-transport.ts` 权限矩阵、新契约与双内核全回归**：严格按权限矩阵在本机与远程节点通道（`handleRemoteNodeFrame`）分别验证：① **会话与工作区新契约**（本机 `local_owner` 与远程 `remote_client` 通道通过；`local_admin` 与 `remote_notifier` 返回 `unauthorized`，同步验证 `handleRemoteNodeFrame` 对 `remote_notifier` 调用 `session_history_page` 与 `session_subagents_list` 返回 `unauthorized`）：调用并断言 `session_rename`、`session_config_update`（核对 `codex`/`agy`/`pi` 差异化 `models` 与 `permissionModes`）、Worktree 创建/Fork/归档清理与硬删除清理（`useWorktree`、`cleanupWorktree`）、`elicitation_respond`（提交与取消）、`workspace_files_list` 与 `workspace_read_file`（内联 `<= 131072` 字节；单文件 `<= 524288` 字节且 `includeBase: true` 下 `content + baseContent` 合计 UTF-8 字节超出 `131072` 时同时置空 `content` 与 `baseContent` 并通过 `contentBlobId` / `baseContentBlobId` 走 Blob 旁路读取；二进制文件返回 `isBinary: true` 与 `content: null`；`> 524288` 字节超限返回成功响应 `WorkspaceReadFileResult` 携带 `exceedsSizeLimit: true`、`isBinary: false`、`content: null`、`contentBlobId: null`、`baseContent: null`、`baseContentBlobId: null` 与 `byteLen`；含 `../` 或绝对路径穿越返回 `ContractCommandError` 且 `category: "invalid_request"`）；② **本机管理新契约**（仅本机 `local_owner` / `local_admin` 通道允许；远程 `remote_client` 含 `handleRemoteNodeFrame` 与 `remote_notifier` 一律返回 `unauthorized`）：调用并断言 `pairing_request_decide`（角色降级许可与越权角色提级拒绝）与 `host_concurrency_update`（`1..=16` 边界与越界拒绝）；③ 验证 `subagentSessionId` 修正（`alpha-appr-sub` / `appr-sub-2` 归属 `sub1Page0` 且外层 `subagentSessionId: "sub-sec-1"`，新增孙会话 `nested-appr-grandchild` / `appr-grandchild-1` 归属 `nestedSubPage0` 且 `parentSessionId: "sub-sec-1"`，`session_subagents_list` 按 `parentSessionId` 过滤，`approval_decide` 与 `resolveApprovalRemotely` 回写对应子/孙历史页终态）；运行双内核回归确认 `WKBN-004` 先点击 `subagent-toggle-sub-sec-1` 展开后断言 `approval-subagent-appr-sub-2` 通过，且 `/?smoke=1`、`/?shell-preview=1` 与 `/` 全部既有用例全绿；核查 `git status` / `git diff` 确认零修改 `crates/*` 与旧 `DesktopWorkbenchApp.tsx`。
- 预期结果：① 会话状态严格遵循 `question -> running -> approval -> done` 收敛闭环，全部完结后 `hasLiveRunningWork` 返回 `false` 且状态准确回落 `"done"`（空会话为 `"idle"`）；② `canKeepActiveThreadPinned` 准确按会话所属 `sessionNodeId` 校验 `nodeScope` 并在「待介入 / 运行中」筛选下操作当前会话卡片时始终返回 `true` 杜绝画布跳台，仅用户主动调用 `applySidebarFilter` 切换筛选或节点/归档/`nodeScope` 约束失效时才变更选中会话；③ 同节点、跨节点及外部预览会话的草稿文本、`@` 引用芯片与 `pendingAttachments` 完全隔离零串台（`state.pendingAttachments` 同步镜像兼容旧入口），发送仅消费当前会话；全部四类清理均按所属 `nodeId` 遍历待发 `blobId` 准确触发对应 `reason` 的 `releaseBlobLease`，单个释放同步或异步异常被孤立捕获而不阻断后续释放与状态清理，且节点断连/移除同步置空归属该节点的 `externalPreviewThread`；④ `externalPreviewThread` 零写入已登记会话列表与主时间线字典，离开即销毁并释放未发租约，调用 `adoptExternalPreviewThread` 将 `ext::...` 非空草稿迁入目标会话键并清除 `ext::...` 僵尸键、平滑转正切入目标会话而不误发租约释放；⑤ 本机与远程节点通道全部 `C-01` / `C-02` 新契约响应按两套权限矩阵严格放行/拦截（含 `remote_notifier` 在 `handleRemoteNodeFrame` 调用 `session_history_page`/`session_subagents_list` 返回 `unauthorized`、远程节点调用管理指令返回 `unauthorized`、`workspace_read_file` 的 `128 KiB` 双源 `includeBase` Blob 旁路、`> 524288` 超限返回 `exceedsSizeLimit: true` 成功响应与路径穿越返回 `invalid_request` 错误、角色提级拒绝、Worktree 生命周期及子/孙会话审批外层 `subagentSessionId` 归属）确定性通过，Vitest 全量单测、`check:static`、`vite build` 与 Playwright `chromium` + `webkit` 双内核全套既有回归（含修订后 `WKBN-004`）保持全绿零报错零退化，且物理修改边界严格零溢出。

### WKBN-023 零 innerHTML Markdown 词法高亮、4 档密度过滤、多题提问卡状态机与画布锚点单测及静态分层门禁

- 用例级别：L5
- 操作步骤：在独立工作树执行 `npm --prefix clients run check:static` 与 `npm --prefix clients run test:unit`，重点覆盖 `tests/security-boundaries.test.mjs`、`tests/workspace-boundaries.test.mjs`、`clients/tests/unit/markdown-renderer.test.ts`、`clients/tests/unit/timeline-cards-and-density.test.ts`、`clients/tests/unit/conversation-canvas.test.ts` 及全部既有单元测试：① **静态安全与单向分层门禁**：运行 `npm --prefix clients run check:static`（含 `tsc --build`、双 `tsc --noEmit`、`eslint .` 启用 `eslint-plugin-solid`、`security-boundaries.test.mjs` 与 `workspace-boundaries.test.mjs`），核对 `src/components/markdown/` 与 `src/components/timeline/` 绝对零 `innerHTML` 注入、零原生 `<select>`、零 `props` 解构，且绝对未反向 `import` 任何 `src/workbench/*` 模块；② **零 `innerHTML` Markdown 解析与 4 语言族词法着色单测（`markdown-renderer.test.ts`）**：向 `parseMarkdownDocument` 输入包含 `\r\n` / `\r` 混合换行的标题/无序有序列表/引用/行内代码、流式尚未闭合的 fenced 代码块（`unclosed: true`）及已闭合代码块，并向 `tokenizeCodeLine` 分别输入 Shell（含 `https://example.com/path#fragment` URL 片段与独立 `# comment` 注释）、CSS（含 `#0f172a` / `#38bdf8cc` hex 色值、`--bg-surface` 与 `/* comment */`）、Python 与 Rust/TypeScript 代码片段；同时输入 Markdown `[evil](javascript:alert(1))`、`[d](data:text/html,x)`、`vbscript:`、`file:` 危险协议链接与合法 `https://` / `http://` 链接校验链接白名单输出；③ **4 档过程展示密度与工具/卡片纯逻辑单测（`timeline-cards-and-density.test.ts`）**：驱动 `buildTimelineDisplayEntries` 在 `expanded`、`all`、`compact` 与 `zen` 4 种模式下处理混合时间线（含 `reasoning_block`、连续多条及单条只读检索工具、常规写/命令工具调用、`plan_checklist`、`file_diff`、`turn_usage`、带/不带待决冒泡门禁的 `subagent_delegation`、运行中 `isComplete: false` 与失败文案特征的 `tool_call`、`kind: "unknown"` 错误提示、被后续回复取代的中间 `assistant_message`、待决 `approval_card` 与 `elicitation_card`），验证各档位分组/折叠/隐藏与 `zen` 模式安全底线（待决门禁、含待决门禁子代理、运行中/失败工具、错误提示条目与紧邻前序助手上下文永不隐藏，且同轮 `turn_usage` 在 `zen` 隐藏、非 `zen` 关联至同轮助手气泡）；④ **多题 `ElicitationCard` 状态机、审批双形态与画布纯模型单测（`timeline-cards-and-density.test.ts` & `conversation-canvas.test.ts`）**：在 `elicitation-model` 单测中初始化含 `recommended: true` 预选与 `allowCustomInput: true/false` 的多子题草稿及单题草稿，校验初始「推荐预选」与「已确认」计数隔离、单题默认推荐预选可直接提交且全空禁用、单选/多选取消最后一项后清空选中并重置 `reviewed: false`、顶部题号 Tab 与上一题/下一题翻页推进已确认态、`allowCustomInput: false` 强制输出 `customNote: null` 及防重提交与终态回显模式；校验 `ApprovalCard` 命令/补丁形态判别与选项透传、`TurnFileChangesCard` 文件增删行统计，以及 `conversation-model` 的 `PendingAttentionItem[]` 树聚合（按先待提问、后待审批排序且携带 `ancestryPath`）、折叠态静默预拉取计划去重、工作区拓扑统计与 `computePrependedScrollTop` 向上分页高度差计算；同时确认全套既有 Vitest 单元测试（含 `components-model.test.ts`、`timeline-helpers.test.ts`、`workbench-store.test.ts` 等）全量运行通过。
- 预期结果：① `npm --prefix clients run check:static` 零错误零警告通过，确认 `src/components/markdown/` 与 `src/components/timeline/` 零 `innerHTML`、零原生 `<select>`、零 `props` 解构且严格遵守 `styles -> components -> workbench` 单向分层（零反向导入 `src/workbench/*`）；② `markdown-renderer.test.ts` 全绿通过：CRLF 准确归一化，流式未闭合代码块即时识别语言并输出 `unclosed: true` 词法 token，Shell 仅对行首或空白后 `#` 标注释而不误伤 URL `#fragment`，CSS `#hex` 着色为 `num` 字面量而非注释，仅 `http(s)://` 保留外链而危险协议一律降级为安全纯文本节点；③ `timeline-cards-and-density.test.ts` 全绿通过：`expanded` 默认展开全流程、`all` 合并连续只读探索工具、`compact` 收敛连续已完成可折叠中间活动为单行工作流折叠条、`zen` 隐藏中间过程与被取代助手气泡同时严格保留全部待决门禁、带待决门禁子代理、运行中/错误工具调用及出错条目；④ `elicitation-model` 精确隔离「推荐预选」与「已确认」计数、允许自由取消单/多选最后一项并严格按 `allowCustomInput` 门控补充说明载荷，`conversation-model` 准确产出带 `ancestryPath` 的待介入列表、拓扑统计与无跳动高度差锚点，全套 `npm --prefix clients run test:unit` 100% 通过零退化。

### WKBN-024 对话时间线双内核 E2E：顶栏工作区拓扑、4 档密度、唯一待介入提醒条定位、多题提交回显、子代理冒泡审批与 390x600 零溢出

- 用例级别：L6
- 操作步骤：在本地安装 Playwright `chromium` 与 `webkit` 双内核浏览器且完成前端构建（`npm --prefix clients run build`）后，执行 `npm --prefix clients run test:e2e`（或在根目录执行 `npm run check:web`，涵盖新增 `clients/tests/e2e/conversation-timeline.spec.ts` 及既有 `desktop-smoke.spec.ts`、`workbench-shell.spec.ts`、`desktop-workbench.spec.ts`），在 `chromium`（Blink）与 `webkit`（WebKit）下访问独立预览路由 `/?conversation-preview=1`（同时检查 `1280×800` 标准视口与 `390×600` 窄视口）：① **零 `innerHTML` Markdown 词法着色、危险链接降级与流式代码复制**：校验预览时间线中含 CRLF 换行、流式未闭合代码块（Shell URL `#fragment`、CSS `#hex`、Python、Rust/TS）、合法外链与 `javascript:` / `data:` 危险协议链接的渲染结果，确认零 `<script>` 或危险 `href` 注入（`window.__aurigaXss === undefined`）、点击代码块一键复制按钮响应正确；② **顶栏工作区拓扑弹层、4 档密度切换与 LIFO `Escape` 栈**：点击顶栏工作区胶囊打开工作区拓扑详情 Popover（核对分支、工作区路径、增删统计与 Fork 入口），打开右侧 4 档展示密度切换 Popover 并逐档切换 `expanded -> all -> compact -> zen`，按 `Esc` 验证接入全局 LIFO 焦点栈优先收起最顶层弹层（而非误中断运行态）；③ **4 档过程展示密度 DOM 交互与 `auriga-blob` / 只读任务清单 / 本轮文件变更卡片**：在 `all`（标准）下检查连续只读探索工具默认折叠摘要组（点击展开逐条查看）、常规工具输出 `196px` 封顶及点击「加载全文」触发按需 `auriga-blob` 分片拉取，验证 `compact` 下「已执行 N 步工作流」单行折叠条及局部展开，验证 `zen` 隐藏中间卡片同时保底保留待决提问/审批与错误/运行中条目；检查 `PlanChecklistCard` 仅展示进度条与步骤状态图标（零 `<input type="checkbox">` 或假勾选控件），点击 `TurnFileChangesCard` 文件条目触发审阅回调回显；核对 `cancelled_queued` 用户气泡徽章、`supportsRevert`「重新编辑」二次确认声明（仅回退对话、不改动磁盘文件），以及助手气泡模型/`TurnUsage` 统计（及演示可选耗时）、`supportsFork` 单条 `Fork` 与 `RawInspector` 入口；④ **多题 `ElicitationCard` 左右翻页提交锁定与双模式回显**：在多题结构化提问卡中核对初始「推荐预选」与「已确认」计数隔离，测试点击已选项取消最后一项、顶部题号 Tab 与底部「上一题 / 下一题」翻页、受 `allowCustomInput` 门控的补充说明填写及提交/跳过按钮，提交后验证卡片立即终态锁定并切换「全部对照 / 左右翻看」两种只读模式完整回显问答与补充说明（并对照验证跳过态锁定展示）；⑤ **唯一顶部待介入提醒条、`◀ / ▶` 切换定位与折叠态子/孙代理静默预拉取冒泡**：核对对话区首屏加载后（子/孙代理 UI 仍保持折叠态）通过静默预拉取使顶部唯一聚合提醒条准确汇总主会话与嵌套子/孙会话全部待提问与待审批总数且绝不渲染任何高危一键盲批按钮；通过 `◀ / ▶` 切换至嵌套子代理待审项并点击「定位处理」，验证自动展开对应祖先 `SubagentDelegationCard`（折叠态先核对冒泡待审/待答/运行徽章计数，展开后 1:1 复用共用时间线渲染器）、平滑滚动至目标双形态 `ApprovalCard`（含命令/补丁双形态预览、100% 依据服务端 `options` 渲染按钮与显式「取消本轮」分支、来源标注与「查看子 Agent」跳转）并施加高亮闪烁，随后完成裁决验证待介入计数清零/递减；⑥ **冷历史向上分页滚动锚点保持与双内核窄视口零溢出**：在长对话时间线滚动至中部位置点击顶部「加载更早历史轮次」（`session_history_page`），测量新历史轮次插入前后当前锚点元素相对视口的偏移量，点击底部悬浮纯「最新输出」胶囊验证平滑回底；切至 `390×600` 窄视口并分别测量 `document.documentElement`、工作台外层壳及内部时间线容器均满足 `scrollWidth <= clientWidth`、`scrollHeight <= clientHeight` 零水平/垂直溢出，原生 `<select>` 计数为 `0`，全程零 `console.error` 与 `pageerror`；同步确认 `/?smoke=1`、`/?shell-preview=1` 与 `/` 全套既有 E2E 用例保持全绿零退化。
- 预期结果：① `chromium` 与 `webkit` 双内核下 `/?conversation-preview=1` 页面完整渲染并零 `console.error`、零 `pageerror`、零原生 `<select>`、零 `innerHTML` 违规与零 XSS 执行；② 顶栏工作区拓扑弹层与 4 档密度切换 Popover 准确响应且按 LIFO `Escape` 焦点栈逐层收起；③ 4 档密度过滤、只读工具组折叠、`196px` 封顶与 `auriga-blob` 按需拉取、纯只读 `PlanChecklistCard`、`TurnFileChangesCard` 审阅回调与用户/助手非对称气泡操作全部按契约生效；④ `ElicitationCard` 推荐预选与已确认计数严格分离、支持单/多选取消最后一项与左右翻页，提交/跳过后立即锁定并可在「全部对照 / 左右翻看」模式下完整回显答案与补充说明；⑤ 顶部唯一待介入提醒条不提供盲批按钮、`◀ / ▶` 切换与「定位处理」自动展开祖先子代理链并高亮定位至嵌套待决卡片，子代理折叠态冒泡徽章与双形态 `ApprovalCard` 动态选项及显式取消分支裁决闭环生效；⑥ 向上加载更早历史轮次后原阅读位置滚动锚点误差保持在容差范围内不发生跳动、底部「最新输出」胶囊平滑回底，`1280×800` 与 `390×600` 窄视口在 `chromium` 和 `webkit` 双内核下均零水平/垂直溢出，且全部既有 E2E（`desktop-smoke.spec.ts`、`workbench-shell.spec.ts`、`desktop-workbench.spec.ts`）保持全绿零退化。

### WKBN-025 Diff 引擎、零 `innerHTML` 片段合成、实时双源/快照模型 Vitest 单测及静态单向分层门禁

- 用例级别：L1/L2
- 操作步骤：在工作区执行 `npm --prefix clients run check:static` 与 `npm --prefix clients run test:unit`，重点覆盖 `tests/security-boundaries.test.mjs`、`tests/workspace-boundaries.test.mjs`、`clients/tests/unit/code-diff-engine.test.ts`、`clients/tests/unit/workbench-inspector-model.test.ts` 及全部既有单元测试，并检查受改文件范围：① **静态单向分层与零修改边界门禁**：运行 `npm --prefix clients run check:static`（含 `tsc --build`、双 `tsc --noEmit`、`eslint .` 启用 `eslint-plugin-solid`、`workspace-boundaries.test.mjs` 与 `security-boundaries.test.mjs`），核对 `src/components/code/` 绝对未反向导入任何 `src/workbench/*` 模块、全新增源码零 `innerHTML`、零原生 `<select>`、零 `props` 解构，且未触碰 `crates/*`、冻结工作台文件及非 `inspector.css` 样式文件；② **Diff 引擎核心算法与新版坐标校验（`code-diff-engine.test.ts`）**：输入包含 `\r\n`/`\r` 混杂换行、统一枚举归一（`added/modified/deleted` 与 `add/update/delete`）、公共前后缀裁剪、超过 `1_500_000` DP 单元预算的超大双文件序列（验证降级路径无异常且行内容 100% 完整）、连续增删配对行内词级差异（`computeIntralineWordDiff`，含整行替换退化）、超过 5 行连续未修改上下文折叠（`foldSplitContext` 验证首尾各留 2 行及 `scopeSignature` 提取与全量展开切换）、标准与非 `L1` 起始 Hunk（如 `@@ -120,4 +120,5 @@`）及截断降级 Unified Diff 解析（验证 `parseUnifiedDiffToSplitModel` 产出 `newLines: readonly SourceCodeLine[]` 时保留真实 `lineNumber: 120, 121...` 而非重编为 `L1`、提取新旧行、Split 配对与增删统计），以及 `formatLineRangeRef` / `parseLineRefSpec` 对有效正整数闭区间（单行 `@path:Lstart`、非首行 Hunk 如 `@path:L120`、逆序自动归一化多行 `@path:Lstart-Lend`）和 `<= 0`、非整数、旧版无效坐标的拒绝拦截；③ **零 `innerHTML` 三层片段合成（`code-diff-engine.test.ts`）**：驱动 `highlight-segments.ts` 将 `tokenizeCodeLine` 词法 token、词级差异区间与大小写不敏感页内搜索命中切分为平铺 `RenderedCodeSegment[]`，验证跨 token 边界的词级高亮与搜索高亮共存不破坏片段完整、全局 `searchHitIndex` 单调递增及恶意 `<script>`/`<img onerror>` 文本保持纯字符串切片；④ **实时双源加载、`createHostBlobTextLoader` 生产适配器、竞态中止与不可变快照/目录聚合（`workbench-inspector-model.test.ts`）**：注入 `HostPlatformPort` 桩与受控 `fetch` 桩直接测试 `createHostBlobTextLoader(hostPort)`，验证按 `(nodeId, blobId)` 顺序调用 `hostPort.resolveBlobUrl(nodeId, blobId)`（分别覆盖 Windows `http://auriga-blob.localhost/...` 与 macOS/Linux `auriga-blob://localhost/...` URL 形式）、透传 `AbortSignal`、非 2xx HTTP 响应抛错及超出最大字节上限拦截；同时注入确定性 `MockTransport` 与 `BlobTextLoader` 替身测试 `loadLiveWorkspaceFile` 分别处理内联 `content`/`baseContent`（不请求 Blob）、大文件 `contentBlobId`/`baseContentBlobId` 并行透传 `AbortSignal` 拉取全文、`isBinary: true` 与 `exceedsSizeLimit: true` 安全拦截短路（不触发 Blob 请求）以及预设已中止信号或并发中断时的 `AbortError` 隔离；测试 `loadSnapshotFileDiff` 分别消费内联 `preview` 与 `truncated && diffBlobId` 旁路全文并验证返回独立快照上下文不受后续实时文件列表变动影响；测试 `buildWorkspaceTree` 的会话变更筛选、关键字匹配自动展开过滤空目录、折叠目录红/黄/绿变更色点聚合计数及子代理数据归并；同时确认全套既有 Vitest 单测 100% 通过。
- 预期结果：① `npm --prefix clients run check:static` 零错误零警告通过，`src/components/code/` 严格遵守 `styles -> components -> workbench` 单向分层且全仓零 `innerHTML`、零原生 `<select>`、零 `props` 解构；② `code-diff-engine.test.ts` 全绿：CRLF 准确归一，大文件超越 DP 预算平滑降级不卡死、不丢行，Split 配对与行内词级 Diff 精确拆分，> 5 行上下文自动折叠并携带作用域签名，Unified Diff 精准还原新版行序列与 Split 模型且非 `L1` 起始 Hunk 的 `newLines` 严格保留真实 `lineNumber`（如 `120, 121...`）供准确生成 `@path:L120`，坐标工具仅接纳正整数新版闭区间并严格拒绝非法或旧版坐标；③ `highlight-segments.ts` 输出纯结构化 `RenderedCodeSegment[]`，三层高亮切分边界精确且全局搜索序号连续无重复；④ `workbench-inspector-model.test.ts` 全绿：`createHostBlobTextLoader` 准确调用 `resolveBlobUrl(nodeId, blobId)`（兼容三平台 URL 形式）、透传 `AbortSignal` 并拦截非 2xx 与超限响应，内联与 `BlobTextLoader` 旁路透明切换，二进制与超限文件提前拦截，已中止请求不会写入过期结果，历史快照与实时工作区完全隔离，目录树筛选与色点聚合统计准确；全部既有 Vitest 单测无退化。

### WKBN-026 右侧「文件 / 子 Agent」检视面板与双栏只读 `源码 / Split Diff` 代码审阅工作台双内核 E2E

- 用例级别：L6
- 操作步骤：在完成前端构建（`npm --prefix clients run build`）后运行 `npm --prefix clients run test:e2e`，在 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核下访问独立预览入口 `/?inspector-preview=1`（挂载受控 `MockTransport` 与确定性 `BlobTextLoader` 替身）：① **右侧检视面板「文件」标签页筛选、截断提示、刷新、目录色点与交互**：检查右侧面板默认激活「文件」标签页并聚焦「会话变更」子筛选，核对仅展示会话变更文件与未折叠/折叠目录节点的修改/新增/删除色点聚合；切换至「工作区文件」并触发 `truncated: true` 场景验证明确截断提示与总数统计；点击刷新按钮验证重新发送 `workspace_files_list`；输入关键字过滤验证空目录被自动隐藏且匹配子目录自动展开；悬浮并点击文件行尾 `@` 按钮，校验未打开代码审阅窗且当前会话输入框立即新增对应相对路径引用芯片；随后直接单击文件行，验证不弹出二次确认即直接进入双栏代码审阅窗；② **右侧「子 Agent」标签页展示**：切换至右侧「子 Agent」标签页，核对各委派子代理标题、状态圆点（含运行中/待决脉冲状态）、驱动徽章与最近摘要，验证无子代理场景展示明确空态，点击子 Agent 条目正常打开子 Agent 弹窗；③ **代码审阅窗顶栏约束、变更导航、上下文折叠、换行、搜索与 `[`/`]` 切换**：验证顶栏仅存在 `源码`（默认）与 `Split` 两个视图切换按钮（全局断言不存在 Unified 视图按钮及任何「还原/回滚/写入/保存」工作区文件按钮）；依次测试 `[` / `]` 切换左右列表文件、切至 `Split` 模式校验超过 5 行的连续未修改上下文自动折叠为折叠条（点击逐块展开并测试全量上下文展开/收起开关）、点击上一/下一变更块核对游标计数与滚动定位、开关自动换行按钮验证容器样式切换；按 `Ctrl+F`（macOS 为 `⌘F`）或点击搜索图标激活页内搜索框，输入关键字后按 `Enter` / `Shift+Enter` 校验全局命中计数递进高亮跳转，再按第一次 `Esc` 验证优先关闭搜索框而审阅窗保持打开；④ **实时双源加载、并发防竞态、安全拦截与已删文件引导**：在实时工作区模式分别点击内联小文件（`<= 128 KiB`）、大文件（`128..=512 KiB`，触发 `BlobTextLoader` 拉取 `blob-ws-large-cur` / `blob-ws-large-base` 渲染全文与 Split 对比）、二进制文件（`isBinary: true`）与超限文件（`exceedsSizeLimit: true`），再在延迟加载文件未完成前快速切换至另一文件验证过期响应不覆盖当前视图；点击已删除文件验证 `源码` 态展示友好引导卡片，点击引导内一键切至 `Split` 按钮验证呈现旧版基线删除行；⑤ **新版行号区间连选与禁止旧版坐标引用**：在 `源码` 视图及 `Split` 视图右栏点击新版行号，再配合 `Shift + 单击` 另一行号（测试正序与逆序连选），核对底部弹出选区胶囊显示 `@relative/path:Lstart-Lend` 与选中行数；依次点击「复制选区」、「引用到输入框」（关闭或检查主输入框确认注入精确 `@relative/path:Lstart-Lend` 芯片）与「追问选区」（校验触发带问题与区间引用的提问流）；随后在 `Split` 视图左栏（旧版删除行）尝试点击与 `Shift + 单击` 行号，验证不产生任何选区状态或引用胶囊。
- 预期结果：① 双内核下右侧面板「会话变更 / 工作区文件」切换、`truncated == true` 截断提示、刷新、关键字过滤、目录色点聚合、行尾 `@` 防冒泡注入芯片及单击文件行直达审阅窗全部按契约生效；② 「子 Agent」标签页准确渲染状态圆点、脉冲提示、驱动徽章、摘要与空态，点击条目打开详情弹窗；③ 代码审阅窗严格只读且仅保留 `源码 / Split` 双视图（零 Unified 按钮、零工作区还原写入入口），变更块导航、> 5 行上下文折叠/展开、自动换行、`Ctrl+F`/`⌘F` + `Enter`/`Shift+Enter` 搜索及首按 `Esc` 优先关搜索、`[` / `]` 切文件均准确无误；④ 内联小文件与 `auriga-blob` 旁路大文件均能透明渲染，并发快速切换时过期请求被中止丢弃，二进制与超限文件展示只读安全拦截卡片，已删文件可从源码引导一键切入 `Split` 查看旧版基线；⑤ 仅 `源码` 与 `Split` 右栏新版行号支持单击及 `Shift` 闭区间连选并精准回填 `@relative/path:Lstart-Lend` 芯片、复制或追问，`Split` 左栏旧版行号保持不可交互且严禁作为当前文件坐标引用。

### WKBN-027 不可变轮次快照隔离、双栏子 Agent 协同审阅弹窗、`Esc` 往返栈与三主题窄视口零溢出双内核 E2E

- 用例级别：L6
- 操作步骤：在完成前端构建（`npm --prefix clients run build`）后运行 `npm --prefix clients run test:e2e`（或在根目录运行 `npm run check:web`），在 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核下验证 `/?inspector-preview=1` 及全部既有 E2E 回归（`desktop-smoke.spec.ts`、`workbench-shell.spec.ts`、`conversation-timeline.spec.ts`、`desktop-workbench.spec.ts`）：① **不可变历史轮次快照模式与实时工作区完全隔离**：从时间线历史轮次 `TurnFileChangesCard`（或快照触发入口）分别打开包含内联 `preview` 的快照文件与标记 `truncated: true` 且携带 `diffBlobId` 的长补丁快照文件（触发旁路补丁拉取）；检查顶栏显式展示「历史轮次快照 · 只读」标识、左侧目录树严格限定为该轮次快照文件集、`源码` 与 `Split` 均基于快照解析呈现；随后通过交互或测试触发实时工作区文件变更/刷新/还原模拟操作，再次切换并校验已打开的历史轮次快照内容与文件集保持完全不变；② **双栏子 Agent 协同审阅弹窗外壳统一、复用 `TimelineView`、密度切换与取消归属**：打开子 Agent 协同审阅弹窗，核对外壳结构（左侧子代理切换栏 + 右侧主视口 + 底栏规范）与代码审阅窗 1:1 统一；验证右侧主视口复用受控 `TimelineView`（`isSubagent = true`，完整呈现思维链/工具调用/审批卡片等），切换顶栏 4 档展示密度（`expanded` / `all` / `compact` / `zen`）及 `[` / `]` 步进切换左侧子代理，测试点击「复制对话」验证复制完整委派对话文本；核查运行中（`running`）子 Agent 弹窗全局不存在任何独立停止按钮且顶栏显式提示「随主回合统一取消」，查看底部工具范围与关联文件胶囊完整显示；③ **关联文件跳转、「返回子 Agent」与 LIFO `Esc` 往返栈**：在子 Agent 弹窗底部点击关联文件（并对照测试子代理时间线内文件变更卡），验证记录 `returnToSubagentId` 并互斥切换展示对应文件的代码审阅窗且顶栏出现「返回子 Agent」按钮；先点击「返回子 Agent」验证关闭代码审阅窗并原路恢复至原来源子 Agent 弹窗，随后再次跳转至代码审阅窗并连续按两次 `Esc` 键（在无搜索框展开时验证首按 `Esc` 退回原来源子 Agent 弹窗，次按 `Esc` 关闭子 Agent 弹窗）；同时测试在弹窗开启态切换主会话确认弹窗与返回栈状态被清空防串台；④ **Obsidian / Slate / Daylight 三主题、恶意 XSS 零执行、`390×600` 窄视口零溢出与既有回归**：在 `1280×800` 与 `390×600` 窄视口下轮流切换 Obsidian、Slate、Daylight 三套主题（并注入含 `<script>window.__aurigaXss=99</script>`、`<img src=x onerror="window.__aurigaXss=100">`、`javascript:` 链接的源码/快照/子代理文本），测量根文档 `document.documentElement`、工作台壳与两类审阅弹窗主体均满足 `scrollWidth <= clientWidth`、`scrollHeight <= clientHeight` 零溢出，校验 `window.__aurigaXss === undefined`、零原生 `<select>`、零 `innerHTML` 违规及全程零 `console.error` 与零 `pageerror`；同步确认全部既有 E2E 用例保持全绿。
- 预期结果：① 历史轮次快照透明消费内联 `preview` 与 `diffBlobId` 旁路完整补丁，显式标记「历史轮次快照 · 只读」并将目录树限定于快照文件集，后续实时工作区改动绝不篡改快照内容；② 子 Agent 弹窗外壳与代码审阅窗 1:1 统一，复用 `TimelineView` 正常渲染，4 档密度与 `[` / `]` 切换及复制完整对话均正常生效，严禁出现独立子代理停止按钮并在 `running` 态清晰标注「随主回合统一取消」；③ 点击关联文件跳转代码审阅窗记录 `returnToSubagentId`，点击「返回子 Agent」或按 `Esc` 准确原路退回原来源子 Agent 弹窗，再次按 `Esc` 关闭子 Agent 弹窗，切会话无串台；④ `chromium` 与 `webkit` 双内核在三套主题及 `1280×800` / `390×600` 窄视口下均保持零水平/垂直溢出、零 XSS 执行、零原生 `<select>`、零控制台报错，且全部既有 E2E 回归（`/?smoke=1`、`/?shell-preview=1`、`/?conversation-preview=1`、`/`）保持全绿零退化。

### WKBN-028 左侧「节点-目录-会话」三级导航树、跨平台同名目录消歧、状态筛选、断连探针与静态边界校验

- 用例级别：L1/L2/L3/L5（Windows 本地静态扫描 + Node 单测 + Playwright 双内核）
- 操作步骤：在仓库根目录与 `clients/` 下依次执行：① **静态分层、样式隔离与 Wave 2 边界校验**（`npm --prefix clients run check:static` 及 `workbench-sidebar-modals.test.ts` 源码扫描）：验证 `tsc` 严格编译（含 `exactOptionalPropertyTypes: true`）、`eslint-plugin-solid`、两包边界、`security-boundaries.test.mjs`（零 `innerHTML`、零原生 `<select>`、`styles -> components -> workbench` 单向导入）；扫描 `src/styles/sidebar.css` 确认去除注释后零硬编码 `#hex` 色值且零 `backdrop-filter`，扫描 `src/workbench/sidebar/*` 与 `src/workbench/modals/*` 确认零 `<select>` 与零 `innerHTML`；② **跨平台路径提取、同名消歧与树分组/排序/折叠单测**（`npm --prefix clients run test:unit`）：在 `workbench-sidebar-modals.test.ts` 中输入含 Windows 盘符路径（`D:\work\Auriga`）、UNC 路径（`\\wsl$\Ubuntu\work\Auriga`）及 POSIX 路径（`/Users/dev/Auriga`、`~/projects/Auriga`）的同节点同名目录，测试 2 段消歧（`projects/Auriga` vs `sandbox/Auriga`）、深层多级消歧（`/a/sub/Auriga` vs `/b/sub/Auriga`）及仅盘符/根前缀不同（`C:\work\Auriga` vs `D:\work\Auriga`）的紧凑路径回退；校验目录 `pinned` 置顶排序、同目录会话按 `approval -> question -> running -> idle -> done` 排序、五胶囊状态筛选与计数（`all`/`blocked`/`running`/`done`/`archived`）、单目录超 3 条默认折叠与搜索非空时自动展开全部命中目录；③ **Playwright 双内核三级导航树交互**（`npm --prefix clients run test:e2e -- tests/e2e/workbench-sidebar.spec.ts`）：在 `chromium`（Blink）与 `webkit`（WebKit）访问 `/?sidebar-preview=1`：通过 `@kobalte/core/select` 切换环境节点范围并核对原生 `<select>` 计数为 `0`；点击展开本地过滤框输入关键字筛选后按 `Escape` 收起；点击「一键折叠/展开全部目录」与节点折叠开关；验证同节点同名目录展示已消歧父路径段，测试目录置顶/取消置顶与目录内「按目录新建」入口；在超过 3 条会话的目录验证默认仅显示 3 条，点击展开历史与再次收起；切换五胶囊状态筛选核对计数与会话列表联动；核查所有会话行仅含状态圆点、标题、分支与单色驱动图标且不含 `+N / -M` 代码增删行数噪音；点击断连节点的重连探针按钮及底部统一设置入口按钮并校验对应回调触发与节点/启用驱动摘要显示。
- 预期结果：① `check:static` 与源码扫描全绿，零原生 `<select>`、零 `innerHTML`、零 `backdrop-filter`、零硬编码 `#hex` 色值，严格遵守单向分层与 Wave 2 文件隔离边界；② Windows 盘符/UNC 与 POSIX 路径提取及逐级父路径段消歧在所有碰撞层级下 100% 区分，目录置顶、状态排序、计数与超 3 条折叠/搜索展开纯逻辑单测全部通过；③ `chromium` 与 `webkit` 双内核下三级树筛选、折叠、置顶、断连探针回调、底部设置入口及无代码行数噪音呈现均符合预期，全局原生 `<select>` 计数为 `0` 且零 `console.error` / `pageerror`。

### WKBN-029 防脉冲单驱动外部原生会话按需懒加载、乱序竞态防护、不支持降级与零落库双路径接管

- 用例级别：L2/L5（Windows 本地 Node 单测 + Playwright 双内核）
- 操作步骤：在 `clients/` 下通过 Vitest Node 单测（`npm --prefix clients run test:unit`）及 Playwright `chromium` + `webkit` 双内核（`npm --prefix clients run test:e2e -- tests/e2e/workbench-sidebar.spec.ts` 访问 `/?sidebar-preview=1`）执行：① **零自动扫描防脉冲基线**：记录 `window.__aurigaMockHost.getCommandCalls()`，打开 `/?sidebar-preview=1` 首屏加载后立即切换 `@kobalte/core/select` 节点范围与五胶囊状态筛选（`全部` → `待介入` → `全部`），核对目录内外部会话面板保持收起且 `external_sessions_list` 调用次数；② **单驱动按需懒加载与游标「加载更多」**：在指定目录下显式点击「加载外部历史会话」，校验仅针对当前选中单个驱动（如 `codex`）发出 1 次 `external_sessions_list`（`cursor: null`）；随后点击「加载更多」携带 `nextCursor` 追加第 2 页；③ **快切驱动乱序防护与 `capability_unsupported` 降级**：在纯逻辑单测与双内核交互中连续切换 `Codex` → `Antigravity` → `Pi` 胶囊（使前序慢请求晚于最新请求返回），验证递增 `requestToken` 丢弃过期响应不覆盖当前驱动视图，且每次请求仅含单一 `harnessId`；切至返回 `capability_unsupported` 的 `Pi` 驱动验证界面呈现明确可读降级提示且目录其他功能不受影响；④ **零落库只读预览（含截断与防 XSS）**：切回 `Codex` 分别点击第 1 条与第 2 条外部原生会话条目触发 `external_session_preview`（第 1 条包含超长早期截断 `truncated: true` 与含脚本字符串正文），核查独立只读预览槽位 `externalPreviewThread` 渲染、截断提醒文本、安全纯文本呈现（零脚本执行）及常规 `sessions` 列表条目数量；⑤ **双路径接管闭环**：对第 1 条外部预览会话点击「登记并接管」，核查发出 `external_session_prompt`（`text: null`）且新登记会话进入常规会话列表并清空 `externalPreviewThread`；打开第 2 条外部预览会话输入非空首条消息并点击「直接发消息接管」，核查发出 `external_session_prompt`（携带非空 `text`）并将新会话切入常规会话列表；同时验证单测中已登记会话从外部未登记列表中去重过滤。
- 预期结果：① 首屏加载、刷新及切换节点/状态筛选期间 `external_sessions_list` 调用次数严格为 `0`；② 显式点击后严格按单驱动发出单次分页请求并支持游标「加载更多」追加；③ 快速切驱动时过期慢响应被安全丢弃，`Pi` 返回 `capability_unsupported` 时呈现友好可读降级提示；④ 点击预览仅写入独立只读预览槽位、展示截断提示且零执行脚本，未接管前常规本地会话列表零新增（零落库）；⑤ 「登记并接管（`text: null`）」与「直接发消息接管（非空 `text`）」两条路径均精确调用 `external_session_prompt` 并无缝切入常规会话列表，双内核全程零 `console.error` / `pageerror`。

### WKBN-030 会话上下文菜单、四类 `@kobalte/core/dialog` 受控弹窗生命周期、双视口双内核零溢出与全量回归

- 用例级别：L2/L3/L5（Windows 本地静态扫描 + Node 单测 + Playwright 双内核及全回归）
- 操作步骤：在仓库根目录与 `clients/` 下依次执行：① **弹窗纯模型单测**（`npm --prefix clients run test:unit`）：在 `workbench-sidebar-modals.test.ts` 中验证 `session-modals-model.ts`：常用工作区预设收集去重（仅源自已知会话目录及注入预设）；`resolveForkExecutionMode` 对外部只读预览返回 `locked_external_preview`、对同驱动且 `supportsFork: true` 返回 `native_fork`、对异构驱动或 `supportsFork: false` 返回 `fresh_worktree_fallback`；`suggestForkBranchName` 生成 `fork/<原分支语义>-<harness>-f<序号>` 并跳过同节点同目录已有分支；`validateForkBranchName` 拦截空串、空白、`..`、`~`、`^`、`:`、`\`、连续/尾斜杠、`.lock` 及大小写不敏感重名分支；跨平台隔离 Worktree 路径预览格式；② **上下文菜单、LIFO `EscapeStack` 与四类 `@kobalte/core/dialog` 弹窗实测**（Playwright `chromium` 与 `webkit` 访问 `/?sidebar-preview=1`）：分别通过右键与三点按钮打开上下文菜单（验证视口防溢出定位与 `Escape` 单层收起）；① 打开**重命名弹窗**提交新标题验证 `session_rename`，再输入空白提交恢复默认名；② 打开**新建会话弹窗**验证常用预设芯片填充、手动路径输入、`@kobalte/core/switch` Worktree 开关，切换至离线节点（`connected: false`）验证提交按钮禁用、离线提示与点击「前往环境设置」关闭弹窗并触发 `onOpenEnvironmentSettings` 回调，切回在线节点提交验证 `session_create`；③ 先在外部只读预览态验证 Fork 入口锁定不可提交分叉，再对支持原生分叉的 `Codex` 会话打开 **Fork 弹窗**：输入重名/非法分支名确认阻断提交，保持同驱动与合法建议名提交验证 `session_fork`；重新打开 Fork 弹窗切换目标驱动为异构 `Antigravity` 验证降级为独立 Worktree 启动全新空白会话模式并调用 `session_create`（`useWorktree: true`）；④ 对含受管未清理 Worktree（`isWorktree && !worktreeCleaned`）的会话先后打开**归档弹窗**与**彻底删除确认弹窗**，验证每次打开且切换目标时 `cleanupWorktree` `@kobalte/core/checkbox` 默认均为不勾选 `false`；先不勾选确认归档验证 `session_archive({ cleanupWorktree: false })`，切至「已归档」筛选测试取消归档；再打开彻底删除弹窗确认初始未勾选后显式勾选并点击危险确认按钮，验证发出 `session_delete_hard({ cleanupWorktree: true })` 与列表移除；③ **双视口（`1280×800` 与 `390×600`）防溢出与 `EscapeStack` 下拉放行**：在 `390×600` 窄视口展开左栏抽屉并分别在上下文菜单、四类弹窗打开态（含弹窗内展开 `@kobalte/core/select` 下拉按 `Escape` 验证仅关闭下拉不误关弹窗）及注入超长不可换行分支/路径名后，测量 `document.documentElement` 与 `[data-testid="workbench-shell"]` 满足 `scrollWidth <= clientWidth`、`scrollHeight <= clientHeight`，检查所有模态/抽屉遮罩 `backdropFilter === "none"`、原生 `<select>` 计数为 `0`、零 `innerHTML`；④ **全量工程检查与既有回归零退化**：执行 `npm run check:spec && npm run check:web`（包含 `check:static`、`test:unit`、`vite build` 与 Playwright `chromium` + `webkit` 全套 `desktop-smoke.spec.ts` `/?smoke=1`、`workbench-shell.spec.ts` `/?shell-preview=1`、`desktop-workbench.spec.ts` `/` 及 `workbench-sidebar.spec.ts` `/?sidebar-preview=1`），并检查 `git diff` 确认未修改任何受保护边界文件。
- 预期结果：① `session-modals-model.ts` 纯逻辑单测 100% 通过，工作区预设、三态 Fork 模式判定、分支命名/非法与重名校验及跨平台隔离路径预览全部准确；② 上下文菜单防溢出与四类 `@kobalte/core/dialog` 受控弹窗均按精确契约参数发出指令，离线节点新建强拦截并可跳转环境设置，外部只读预览锁定 Fork，异构或不支持原生分叉准确降级为独立 Worktree 新建，`cleanupWorktree` 每次打开强制默认不勾选 `false`（未勾选传 `false`，显式勾选传 `true`）；③ `1280×800` 与 `390×600` 双视口双内核下弹窗下拉 `Escape` 逐层剥离准确、`backdropFilter === "none"`、根文档与 `[data-testid="workbench-shell"]` 零水平/垂直溢出、零原生 `<select>`、零 `innerHTML`、零 `console.error` / `pageerror`；④ `npm run check:spec`、`npm run check:web` 及既有 `/?smoke=1`、`/?shell-preview=1`、`/` 全套回归保持全绿零退化，且 Wave 2 物理零修改边界完全成立。

### WKBN-031 设置中心与命令中心纯逻辑校验、精简诊断格式、四级权限裁剪及静态安全红线门禁

- 用例级别：L1/L2/L4
- 操作步骤：在 `clients/` 下执行 Vitest Node 单测（`npm --prefix clients run test:unit`，覆盖 `clients/tests/unit/workbench-settings-command.test.ts` 与 `clients/tests/unit/workbench-ops-inspector.test.ts`）与全量静态门禁（`npm --prefix clients run check:static`）：① **失败关闭配对码解析器（`parseFailClosedPairingCode`）**：依次传入合法 `https://` 与 `wss://` 的 `auriga-pair:v1:` URL-safe Base64 配对码（含大小写混合 64 位十六进制 `spkiSha256`），以及空串、非 `auriga-pair:v1:` 前缀、损坏 Base64/非 JSON、明文 `http://` 或 `ws://`、携带 `?token=1` 查询参数或 `#frag` 锚点的 URL、空 `nodeId`/空 `pairingToken`、不足或非十六进制 64 位 `spkiSha256`；校验成功返回的脱敏预览对象结构与 `hasPairingCodePrefix` 判定；② **物理绝对路径校验器（`validatePhysicalAbsoluteBackupPath`）**：依次传入 `""`、含 `\0` 或 `\n` 控制字符、以 `/` 或 `\` 结尾的目录路径、`~`、`~/backup.auribak`、`~\backup.auribak`、相对路径（`./a.auribak`、`../a.auribak`、`backups/a.auribak`、`C:relative.auribak`）、双斜杠 `//server/bad`，对比合法 POSIX 绝对路径（`/var/backups/node.auribak`）、Windows 盘符绝对路径（`D:\Auriga\node.auribak`、`C:/Auriga/node.auribak`）与 UNC 绝对路径（`\\fileserver\share\node.auribak`）；③ **Windows `.cmd` / `.bat` 拦截（`validateCustomProgramPath`）、只读安装命令指引与废弃并发/熔断/预热辅助清退校验**：分别向 `validateCustomProgramPath` 传入空串（回退 `PATH`）、含 `\0`/`\r`/`\n` 控制字符、`C:\bin\codex.cmd`、`"C:\bin\agy.BAT"`、`'pi.cmd'` 与原生可执行路径 `C:\bin\codex.exe` / `/usr/local/bin/agy`；校验 `resolveOfficialHarnessInstallHint` 对 `codex`、`agy`、`pi` 及未知驱动返回只读终端命令；通过模块命名空间反射校验 `settings-helpers.ts` 已彻底移除 `GLOBAL_CONCURRENCY_PRESETS`、`GLOBAL_CONCURRENCY_DEFAULT`、`GLOBAL_CONCURRENCY_MIN`、`GLOBAL_CONCURRENCY_MAX`、`validateGlobalConcurrencyLimit`、`clampGlobalConcurrencyLimit` 与 `getOpenCircuitHarnesses`，`ops-helpers.ts` 已彻底移除 `DEFAULT_PREWARM_COOLDOWN_MS`、`buildPrewarmScopeKey` 与 `shouldTriggerSessionPrewarm`；调用 `formatDoctorReportText` 传入携带旧并发/熔断/合规字段的 `HostDoctorSummary`，核查输出文本与 `validateDoctorRedaction`（及 `checkDoctorReportRedaction`）对过渡期 `ALLOWED_HARNESS_DOCTOR_KEYS` 白名单兼容及非法键/敏感凭据（`sk-*`、`Bearer `、私钥 PEM）拦截结果；④ **2A 最小权限单向降级与禁提级（`validatePairingGrantRole`）**：构造 `(requestedRole, grantedRole)` 全矩阵：`("client", "client")`、`("client", "notifier")`、`("notifier", "notifier")`、`("notifier", "client")` 以及任一方为 `"unknown"`，并校验 `formatDesensitizedPushBindingSummary` 与 `describeSettingsDeviceRevokePrompt`；⑤ **四级 `AccessScope` 权限裁剪与 `⌘K` 命令生成过滤**：针对 `local_owner`、`local_admin`、`remote_client`、`remote_notifier`（及 `unknown`）逐项核对设置中心 6 标签顺序与可见性、本机启停/2A 网关/Harness 可见性、存储物理路径隐匿、备份/诊断显隐及命令中心条目权限；调用 `buildCommandCenterItems` 传入含常规会话、已归档会话、常规源码、`changeKind === "deleted"` 已删源码、`isBinary: true` 文件及缺省 `isBinary` 的 `.png`/`.exe`/`.wasm` 二进制文件并核对过滤结果与视图模式路由，同时校验 `ArrowUp`/`ArrowDown` 环形步进索引；⑥ **物理删除、样式收口与写范围静态红线扫描**：运行 `npm --prefix clients run check:static`，通过 `node:fs` 校验 `src/workbench/settings/CircuitBreakerBanner.tsx` 与 `src/workbench/composer/prewarm-controller.ts` 物理不存在，递归扫描 `clients/apps/desktop-workbench/src/` 全源码确认零残留引用 `CircuitBreakerBanner`、`prewarm-controller` 或 `createComposerPrewarmController`，扫描 `src/styles/settings.css` 去注释后确认已移除 `.aw-stepper*` 与 `.aw-circuit-banner*`、收敛为 `.aw-top-banner*` 且零 `backdrop-filter`，确认全源码原生 `<select>` 计数为 `0`、零 `innerHTML`、`styles -> components -> workbench` 零反向导入、SolidJS 零 `props` 解构，并校验本次变更范围零触碰 `crates/*`、`clients/packages/contract-client/*`、`mock-transport.ts`、`docs/*` 与 `README.md`。
- 预期结果：① 仅合法 `https://`/`wss://` 无参数端点与 64 位 hex 指纹配对码解析成功，返回预览对象彻底剔除 `pairingToken`，其余非法样例全部失败关闭拒绝；② `validatePhysicalAbsoluteBackupPath` 精准拦截 `~`、波浪号子路径、相对路径、盘符相对路径与目录路径，仅放行合法 POSIX、Windows 盘符与 UNC 物理绝对路径；③ `validateCustomProgramPath` 忽略首尾引号后准确拦截 `.cmd`/`.bat`（不区分大小写）与控制字符并放行空串与原生二进制；废弃的并发池、熔断筛选与预热门控函数导出全部为 `undefined`；`formatDoctorReportText` 仅输出系统基础指标与 `Harness[<id>]: enabled=<bool> found=<bool>`（及可选脱敏 `path=`/`version=`），严禁包含 `concurrency=`、`circuit=` 或 `advisory=`，而 `validateDoctorRedaction` 对过渡期含旧键的合法载荷返回空问题数组并对越界字段或敏感凭据准确报错；④ `validatePairingGrantRole` 允许 `client -> client | notifier` 与 `notifier -> notifier`，严格拒绝 `notifier -> client` 越权提级及 `unknown`；⑤ 四级 `AccessScope` 裁剪矩阵与设计一致，`buildCommandCenterItems` 跳过全部二进制文件，非删除源码路由 `mode = "source"`，已删源码固定路由 `mode = "split"`，`remote_notifier` 仅保留无会话敏感信息的本地外观/快捷键命令；⑥ 全量 `check:static`、两份废弃模块物理不存在与零残留引用扫描、`.aw-top-banner*` 样式收口及 Wave 1 零越界边界核对 100% 通过。

### WKBN-032 双内核设置中心六标签骨架、LIFO `Escape` 焦点栈、环境节点运维与失败关闭配对码擦除

- 用例级别：L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核下打开 `/?settings-preview=1`（分别于 `1280×800` 宽屏与 `390×600` 窄屏视口执行）：① **六标签排序与窄屏防溢出**：打开设置中心弹窗，读取左侧分组导航（宽屏）与顶部标签条（`<640px` 窄屏）标签文本顺序，测量外框 `document.documentElement` 与 `[data-testid="settings-modal"]` 双轴不溢出（`scrollWidth <= clientWidth` 且 `scrollHeight <= clientHeight`），并测量内部 `.scroll-region` 仅零横向溢出（`scrollWidth <= clientWidth`，允许正常垂直滚动）；② **LIFO `Escape` 逐层剥离不误停运行回合**：在激活一个运行中会话（运行态徽标保持可见）的前提下打开设置中心，再从「环境节点」打开「添加远程节点」配对抽屉（`modal_substate` 层），连续按两次 `Escape` 键并观察每一步弹窗显隐与运行态徽标状态；③ **本机停机二次确认、重连与远程节点移除（无纯远程切换入口）**：确认预览页与「环境节点」Tab 内不存在 `preview-mode-remote_only` 与 `env-enable-local-host-btn` 控件；在本机在线态点击「停止后台宿主」，在二次确认弹窗先点击取消再重新打开并点击确认验证调用 `host_shutdown`，随后点击「重新连接宿主」验证调用 `desktop_reconnect_host`；切至远程节点详情点击「移除远程节点」，在专属二次确认弹窗确认文案内核实“仅断开本地连接并释放暂存附件租约，不修改远端真实会话”提示，先取消再确认验证调用 `desktop_remove_remote_node` 且不发出远端会话删除指令；④ **失败关闭配对抽屉与密码框 DOM 立即擦除**：打开配对抽屉，先分别粘贴/输入非法 `http://` 端点、非 64 位 hex 指纹以及携带 `auriga-pair:v1:` 前缀的非法配对码验证报错阻断提交（且带前缀输入/粘贴后同样同步擦除密码框 DOM 值）；随后向 `<input type="password">` 分别通过 `paste` 事件与 `input` 事件输入合法 `auriga-pair:v1:` 配对码，立即读取 DOM `inputEl.value`，填写可选节点显示名称后提交配对并核对未向传输层泄漏明文状态或报错；⑤ **四级 `AccessScope` 权限辅助单测**（`workbench-settings-command.test.ts`）：验证 `resolveEffectiveSettingsScope(localHostScope, activeNodeScope)` 在本机 `local_owner`/`local_admin` 与远程 `remote_client`/`remote_notifier` 组合下的作用域裁剪结果（无 `startupMode` 参数）。
- 预期结果：① 设置中心严格按「环境节点 → Harness → 会话与权限 → 外观与排版 → 快捷键 → 维护与诊断」排序渲染，`1280×800` 双栏与 `390×600` 顶部标签栏外框双轴无溢出、内部 `.scroll-region` 零横向溢出；② 第 1 次 `Escape` 仅关闭内层配对抽屉（`settings-modal` 仍打开），第 2 次 `Escape` 关闭 `settings-modal`，后台活跃运行回合零中断；③ 页面与源码零残留纯远程切换与「开启本机宿主」按钮，本机停机二次确认、重连与远程节点专属移除（仅断本地并释放暂存附件租约，零修改远端会话）全部精确触发对应指令；④ 合法配对码与携带 `auriga-pair:v1:` 前缀的输入/粘贴后密码框 DOM `input.value` 在 `chromium` 与 `webkit` 下均立即等于 `""`，预览信息仅显示脱敏地址/节点与分组指纹，非法格式失败关闭阻断提交，`resolveEffectiveSettingsScope` 单测通过，全程零 `console.error` 与零 `pageerror`。

### WKBN-033 双内核本机远程网关热启、单次配对码倒计时、2A 最小权限角色降级与脱敏分级撤销

- 用例级别：L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核下访问 `/?settings-preview=1`（覆盖 `1280×800` 与 `390×600` 视口），分别以 `local_owner`、`local_admin` 与 `remote_client` / `remote_notifier` 验证本机远程网关与 2A 设备治理：① **权限隔离对照**：分别切换为 `remote_client` 与 `remote_notifier`，检索页面与设置弹窗全部 DOM 节点，确认本机远程网关区、配对码签发、2A 待审队列与已配对设备账本物理隐藏（计数严格为 `0`）；② **网关热启确认回显**：切回 `local_owner`（并对照 `local_admin`），点击开启本机远程网关唤起确认弹窗，核对弹窗回显监听地址、TLS 模式与 4 字符分组 SPKI 指纹，先取消再确认执行 `remote_enable` 并观测状态切换为已开启；③ **单次配对码倒计时与刷新**：点击签发/刷新单次配对码，观测倒计时秒数显示与递减刷新（或点击刷新生成新倒计时），核查展示的脱敏说明且未暴露永久私钥；④ **2A 待审审批单向降级与禁提级警示**：在预览测试控制中注入两条待审 2A 请求——第 1 条申请角色为 `client`、第 2 条申请角色为 `notifier`；点击审批 `client` 请求打开审批弹窗，先核验可选“确认原角色（`client`）”或“降级为只读通知端（`RemoteNotifier`）”，选择降级为 `notifier` 后提交并校验传输调用 `pairing_request_decide` 的 `grantedRole === "notifier"`；随后点击审批 `notifier` 请求打开弹窗，核验页面明确展示“禁止越权提级为 `client`”受限只读警示且无任何提级至 `client` 的选项，确认批准后校验 `grantedRole === "notifier"`；⑤ **已配对设备脱敏绑定计数、分级撤销与 DOM 零泄露扫描**：核对已配对设备列表展示角色徽章、分组指纹与脱敏推送绑定计数（`Client` 委派中继或 `Notifier` 绑定数），分别点击 `client` 设备与 `notifier` 设备的撤销按钮核对二次确认弹窗中的分级影响文案（先点取消，再确认撤销触发 `device_revoke`）；最后全量读取 `document.body.innerText` 与全部 DOM 属性（`value`、`title`、`aria-label`、`data-*`），断言零出现测试桩持有的原始 HPKE 公钥或 `pt_*` 哨兵令牌。
- 预期结果：① `remote_client` 与 `remote_notifier` 物理隐藏本机网关与 2A 设备账本；② `local_owner` 与 `local_admin` 均可在确认真实监听地址、TLS 模式与分组指纹后热启远程网关并刷新单次配对码倒计时；③ `client` 请求支持确认原角色或单向降级为 `RemoteNotifier` 并精确携带 `grantedRole` 提交，`notifier` 请求呈现禁提级警示且严禁提级至 `client`；④ 已授权设备仅展示脱敏绑定计数与分组指纹，按角色分级二次确认撤销生效，全量 DOM 文本与属性中原始 HPKE 公钥和 `pt_*` 出现次数严格为 `0`，双内核各视口零溢出、零 `console.error` 与零 `pageerror`。

### WKBN-034 双内核「Harness」按需集成目录、声明式 `customArgs` 防注入、环境重载按钮与维护诊断三卡片

- 用例级别：L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在 Vitest 单测（`clients/tests/unit/workbench-settings-command.test.ts`）及 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核下执行 `workbench-settings-command.spec.ts`（`/?settings-preview=1` 既有设置中心常规回归）联合 `desktop-workbench.spec.ts`（L2268–2335 已覆盖的按需目录增删与环境重载端到端回归，均覆盖 `1280×800` 与 `390×600` 双视口及三套主题；零修改 `clients/**`）：① **已集成项与按需集成目录（`availableCatalog`）、无并发池/熔断/说教横幅校验**：在 `local_owner`（对照 `local_admin`）打开设置中心「Harness」标签页，检查已集成驱动卡片（名称与单色图标、启停开关、`PATH` 探测路径、原生 `defaultPermissionMode` 下拉——仅展示驱动真实声明的 `permissionModes`、无枚举不展示——及可展开的 `customProgram`/`customArgs` 区）和未集成按需目录区（`availableCatalog`）；点击某开关切换启用状态验证**绝不顺带提交输入框未保存草稿**；验证顶栏与设置页中并发进程池卡片、步进器、单租户说教卡片与风控熔断横幅元素计数严格为 `0` 且零派发废弃指令；② **添加/移除声明式集成、`customArgs` 防控制字符注入、`.cmd/.bat` 拦截与「重载环境并平滑重启」按钮**：在 `workbench-settings-command.test.ts` 与 `desktop-workbench.spec.ts` 验证从目录添加建议项及添加/编辑声明式 ACP（含 `displayName`、`customProgram`、`customArgs` 数组分词与控制字符注入拦截）、内置原生插件卡片无移除按钮而声明式卡片支持点击移除派发 `harness_config_remove`、`.cmd`/`.bat` 内联拦截；点击「重载环境并平滑重启」（`[data-testid="harness-reload-env-btn"]`）按钮校验派发 `harness_reload_env` 并展示脱敏反馈；③ **`remote_client` 与 `remote_notifier` 隐藏本地 Harness 与环境重载入口**：切换为远程节点/角色核对相关入口计数为 `0`（远程节点 Tab 明确提示「仅支持在本机节点重载环境」）；④ **维护与诊断三卡片、存储瘦身与物理绝对路径备份**：在 `workbench-settings-command.spec.ts` 执行 `host_doctor`、`storage_stats`、`storage_compact_cold` 与 `host_backup_create`（拦截 `~`/相对路径），在双视口三主题下校验容器与 `.scroll-region` 零溢出、零原生 `<select>`、零 `innerHTML` 与零报错。
- 预期结果：① 「Harness」标签页清晰区分已集成项与 `availableCatalog` 按需目录，原生插件不可移除、声明式项可增删；切换启停开关绝不顺带提交未保存草稿；并发池、熔断与说教横幅计数严格为 `0`；② `customArgs` 正确分词透传且控制字符/非法 ID/`.cmd`/`.bat` 被内联拦截；「重载环境并平滑重启」（`harness-reload-env-btn`）派发 `harness_reload_env` 并反馈脱敏摘要；③ `remote_client` 与 `remote_notifier` 彻底隐藏本地集成与环境重载控件；④ 诊断与备份契合规范，双内核双视口三主题下零双轴溢出、零原生 `<select>`、零 `innerHTML`、零 `backdrop-filter: blur()` 与零 `console.error`/`pageerror`。

### WKBN-035 双内核 `⌘K` 全局命令中心导航、四级 `AccessScope` 全矩阵裁剪与既有套件全回归

- 用例级别：L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核下完成命令中心、四级权限裁剪全矩阵与全仓既有套件回归：① **`⌘K` 命令中心键盘导航与已归档会话跳转**：在 `/?settings-preview=1`（`1280×800` 与 `390×600`）按 `Control+k` / `Meta+k`（并对照点击顶栏命令中心按钮）打开 `CommandCenterModal`，确认遮罩 `getComputedStyle(...).backdropFilter === "none"`；使用 `ArrowDown`/`ArrowUp` 移动高亮项后在搜索框过滤目标已归档会话并按 `Enter` 确认，核查弹窗收起、侧栏筛选自动切换至 `archived` 且目标已归档会话被激活；② **工作区源码过滤跳过二进制与已删文件直达 `Split`**：重新打开命令中心输入关键字检视工作区文件组，核查输入源中包含的二进制文件（`isBinary: true` 或 `.png`/`.wasm` 等）未出现在命令结果中；选中常规源码文件验证跳转并传出 `mode = "source"`；再次打开命令中心选中 `changeKind === "deleted"` 的已删源码文件，验证直达视图回调固定接收 `mode = "split"`；③ **主题、展示密度、设置页直达与 LIFO `Escape`**：经命令中心依次触发切换主题（`obsidian` / `slate` / `daylight` 核对 `<html data-theme>` 变更）、切换展示密度（核对密度状态更新）与直达指定设置标签页（如「外观与排版」或「快捷键」）；在活跃运行态会话存在时按 `Escape` 收起 `CommandCenterModal`，核对弹窗关闭且运行态保持不中断；④ **四级 `AccessScope` 裁剪全矩阵验证**：在 `/?settings-preview=1` 分别切换 `local_owner`、`local_admin`、`remote_client`、`remote_notifier`（其中 `remote_notifier` 下保持 `WorkbenchShell` 原生顶栏隐藏与 `⌘K` 屏蔽，通过 `restrictedView` 插槽内的受控预览入口触发设置/命令中心对照），逐一测量宽屏 `1280×800` 与窄屏 `390×600` 下 `document.documentElement`、`[data-testid="settings-modal"]` 与 `[data-testid="command-center-modal"]` 外框双轴防溢出（`scrollWidth <= clientWidth`、`scrollHeight <= clientHeight`）与内部 `.scroll-region` 零横向溢出（`scrollWidth <= clientWidth`），确认 `remote_notifier` 命令中心不暴露任何会话跳转或工作区源码条目且设置中心仅开放无敏感信息的本地外观/快捷键偏好；⑤ **既有套件全量零退化回归**：运行 `npm --prefix clients run check`（覆盖 `check:static`、`test:unit`、`vite build` 及 Playwright `chromium` + `webkit` 下 `desktop-smoke.spec.ts` `/?smoke=1`、`desktop-workbench.spec.ts` `/`、`workbench-shell.spec.ts` `/?shell-preview=1` 与新增 `workbench-settings-command.spec.ts` `/?settings-preview=1`），核对全局原生 `<select>` 计数为 `0`、零 `innerHTML`、零 `console.error` 与零 `pageerror`。
- 预期结果：① `⌘K`/`Ctrl+K` 与顶栏按钮均可打开命令中心，键盘上下导航与回车筛选准确，选中已归档会话自动切换侧栏 `archived` 筛选并激活该会话；② 二进制文件全部被跳过，常规源码直达 `source` 视图，已删源码固定直达 `Split` 对比视图；③ 主题、密度与设置页跳转指令精确生效，按 `Escape` 遵循 LIFO 焦点栈收起弹窗而不中断后台活跃回合；④ 四级 `AccessScope` 在设置中心与命令中心均严格按矩阵裁剪，`remote_notifier` 保持原生顶栏/`⌘K` 屏蔽且可通过受控受限插槽预览入口核验，`1280×800` 与 `390×600` 下根与弹窗外框双轴零溢出、内部 `.scroll-region` 零横向溢出、遮罩零 `backdrop-filter`；⑤ 新增及全部既有前端静态检查、Vitest 单测与 Playwright 双内核套件（`desktop-smoke`、`desktop-workbench`、`workbench-shell`）100% 通过且零报错、零退化。

### WKBN-036 能力驱动悬浮弹性输入坞、状态栈、全程零预热脉冲与归档离线保护校验

- 用例级别：L2/L3/L5（Windows 本地静态扫描 + Node 单测 + Playwright 双内核）
- 操作步骤：在仓库根目录与 `clients/` 下依次执行：① **静态门禁、样式合规与 `prewarm-controller` 物理删除扫描断言**（`npm --prefix clients run check:static` 及 `npm --prefix clients run test:unit` 中 `workbench-composer.test.ts` 源码扫描用例）：验证 TS 严格编译、`eslint-plugin-solid`、工作区两包与单向分层规则；通过 `node:fs` 校验 `clients/apps/desktop-workbench/src/workbench/composer/prewarm-controller.ts` 已物理删除（`existsSync` 为 `false`），扫描 `src/workbench/composer/` 全部源码与 `index.ts` 确认零残留导出或引用 `prewarm-controller`、`createComposerPrewarmController` 与 `onPrewarm`，确认零原生 `<select>` 与零 `innerHTML`；读取 `src/styles/composer.css` 剥离 CSS 注释后断言零硬编码 `#hex` 颜色与零 `backdrop-filter` / `-webkit-backdrop-filter`；② **纯模型能力门控与 `PlanChecklist` 状态栈单测**（`npm --prefix clients run test:unit`）：验证 `composer-model.ts` 对全能力 `codex`（有模型、有推理强度、有高危权限档）、真实 `agy` 预设、无推理强度预设（`supportsEffort: false` / `supportedEfforts: []`）与无推理/无权限预设（`pi`）四类能力组合的模型、推理强度（仅 `supportsEffort && supportedEfforts.length > 0` 显示，不支持时 `effort` 载荷必为 `null`）与权限模式（`permissionModes` 为空隐藏，`dangerous: true` 标记警示）门控计算及默认回显；验证从主时间线提取 `PlanChecklist` 摘要（含空清单、「全部完成 + 回合结束」自动隐藏与切会话折叠态复位）；③ **Playwright 双内核状态栈、动态选择器、分叉引导、全程零 `session_prewarm` 脉冲与归档/离线保护实测**（`npm --prefix clients run test:e2e` 在 `chromium` 与 `webkit` 访问 `/?composer-preview=1`）：依次切换① 全能力 `codex`、② 真实 `agy` 预设、③ 无推理强度预设（`no_effort`）与 ④ 无推理/无权限预设（`pi`），检查选择器精确显隐、全局 `<select>` 计数为 `0`、切换模型与 `dangerous: true` 高危权限档呈现警示样式并派发 `session_config_update`；展开锁定驱动徽章旁的分叉菜单，对比正常态（`supportsFork: true` 发起同驱动分叉及跨驱动独立 Worktree 新会话引导）与外部预览/归档态（分叉禁用）及按 `Escape` 收起；注入进行中及「全部完成 + 回合结束」的 `PlanChecklist` 验证原地展开/收起（零 `<input type="checkbox">`）、自动收起隐藏及切会话折叠态复位，校验服务端只读排队展示无撤回/`splice` 按钮且 `queuedInputs === 0` 时隐藏；依次触发点击「程序自动聚焦」按钮、切换冷会话场景、鼠标真实点击聚焦 `[data-testid="composer-input"]`、失焦后按 `Tab` 键聚焦输入框、先输入空白字符再连续输入多字符非空草稿（尚未点击发送），等待超过 `350ms` 后读取 `window.__aurigaComposerPreviewMetrics()` 核查 `prewarmCount` 与 `commands` 列表，再显式提交提示词核查 `session_prompt`；最后切换至离线节点会话验证断连重连横幅、发送锁定与点击「立即重连」恢复，切换至 `archived: true` 已归档会话验证文本框与全部工具栏控件禁用并点击「取消归档后继续」验证派发 `session_archive`（`archived: false, cleanupWorktree: false`）解锁恢复。
- 预期结果：① `check:static` 与源码/样式扫描断言 100% 通过，`prewarm-controller.ts` 已物理移除且零残留引用，零硬编码十六进制色值、零 `backdrop-filter` / `-webkit-backdrop-filter`、零原生 `<select>`、零 `innerHTML`；② `composer-model.ts` 纯单测全绿，四类能力门控、不支持推理强度时 `effort` 传 `null` 约束、`PlanChecklist` 完结隐藏及切会话复位准确生效；③ `chromium` 与 `webkit` 双内核下四类能力组合显隐与 `session_config_update` 派发准确，分叉菜单门控正确，`PlanChecklist` 原地折叠/完结隐藏、服务端只读排队展示与 `0` 值隐藏全部成立；程序性聚焦、冷会话切换、用户主动点击/`Tab` 聚焦及连续键入草稿全过程 `metrics.prewarmCount` 与 `session_prewarm` 指令观测次数均严格等于 `0`，仅显式提交时派发 `session_prompt`；离线阻断重连与归档禁用及一键取消归档恢复闭环通过，全程零 `console.error` 与 `pageerror`。

### WKBN-037 单一事实源 @ 文件引用浮层、16 MiB 附件租约、纯芯片/纯图片发送、活跃回合排队转向与窄视口零溢出校验

- 用例级别：L2/L3/L5（Windows 本地 Node 单测 + Playwright 双内核及全回归）
- 操作步骤：在仓库根目录与 `clients/` 下依次执行：① **纯模型 `@` 过滤/提取/消歧、`16 MiB` 附件校验、载荷构造与动作按钮状态机单测**（`npm --prefix clients run test:unit`）：验证 `filterEligibleAtFiles` 过滤显式 `isBinary: true` 与常见二进制扩展名（`.png` 等）及 `changeKind: "deleted"` 已删文件并支持路径/文件名大小写不敏感匹配；验证 `stripAtQueryOnSelect` 剥离 `@query` 并存入完整相对路径芯片；验证提交前扫描手打 `@path:Lstart-Lend`（拒绝含 `..` 的路径穿越），并验证 Monorepo 裸文件名唯一时自动补全完整相对路径、存在多个同名文件（如 `packages/a/index.ts` 与 `packages/b/index.ts`）时保留原文不误吞；验证 `16 MiB` 单文件硬上限校验（`16 * 1024 * 1024` 放行、`+1` 字节拒收）；验证 `buildOutboundPromptPayload` 序列化前置引用行，并在无正文仅有 `@` 芯片或仅有待发附件时构造合法非空载荷；验证空闲态、外部预览态及活跃回合（阻塞等待用户 vs 运行中、`supportsSteer: true` vs `false`）的动作按钮与快捷键解析（含仅「具写权限、在线、非归档/非预览、活跃回合无草稿且无文本选区」允许 `Ctrl+C` 中断）；② **Playwright 双内核 `@` 浮层、附件租约、外部预览接管与活跃回合排队/转向交互**（`npm --prefix clients run test:e2e` 在 `chromium` 与 `webkit` 访问 `/?composer-preview=1`）：通过 `ComposerPreview` 可控注入包含二进制文件（显式 `isBinary: true` 与 `.png` 扩展名）、`deleted` 文件及 Monorepo 同名文件（`packages/a/index.ts` 与 `packages/b/index.ts`）的工作区夹具，键入 `@` 或点击 `@` 按钮打开锚定于输入坞上方的浮层，核查二进制与 `deleted` 文件均被剔除，使用 `ArrowUp`/`ArrowDown`/`Enter`/`Tab` 选中插入结构化芯片（校验文本框 `@query` 剥离、芯片保留完整路径且点击触发 `onOpenFileRef`），经 `<EscapeStackProvider>` 捕获阶段分发与 Kobalte 弹出层协同测试 `Escape` 优先关闭 `@` / 分叉浮层而不误触发外层或全局取消；测试手打 `@<相对路径>:L1-L5` 提交提取及 Monorepo 同名文件（`packages/a/index.ts` / `packages/b/index.ts`）输入 `@index.ts` 保留原文不误吞；测试文件选择与粘贴截图（`paste`）对 `> 16 MiB` 超限文件拒收提示、合规文件生成附件芯片、移除单个附件芯片单点释放 `blob_lease_release`（验证仅触发 `=== 1` 次而非重复派发），并分别执行纯图片附件无正文发送与纯 `@` 引用芯片无正文发送；切入外部预览态，验证无草稿点击「登记并接管」派发 `external_session_prompt`（`text: null, attachmentBlobIds: [], effort: null`）、输入草稿后点击「发送并接管」发送非空接管载荷；切入活跃回合态，在「具写权限、在线、非归档/非预览、无草稿且无文本选区」时检查「停止 / 取消本轮」并验证按 `Ctrl+C` 快捷派发 `session_cancel`（补充对比只读权限、有草稿与有文本选区时按 `Ctrl+C` 均不误中断）；输入草稿后测试 `Enter` 触发「加入排队」、对比 `supportsSteer: true` 与 `false` 时「转向纠偏」按钮显隐及点击或按 `Ctrl+Enter`/`⌘Enter` 派发 `session_steer`，并验证 IME 组词期（`isComposing: true`）按 `Enter`/`Escape` 不误提交或误关闭；③ **双内核 `720px` / `390×600` 多主题防溢出与全回归验证**（`npm run check:spec && npm run check:web`）：在 `chromium` 与 `webkit` 下分别切换 `obsidian`、`slate`、`daylight` 三套主题、加载长路径芯片并在 `720px` 阅读列宽与 `390×600` 窄视口测量 `document.documentElement` 与输入坞根容器满足 `scrollWidth <= clientWidth`、`scrollHeight <= clientHeight`，且校验输入坞与工具栏各按钮 `getBoundingClientRect().right <= window.innerWidth`（右边界不越出视口、无局部裁剪）；同时复跑 `/?shell-preview=1`、`/?smoke=1` 与 `/` 既有全套回归并核查零触碰 `DesktopWorkbenchApp.tsx`、`workbench-store.ts`、`mock-transport.ts`、`crates/*` 与 `@auriga/contract-client`。
- 预期结果：① `@` 二进制（含 `isBinary: true` 与 `.png` 等扩展名）及 `deleted` 过滤、剥离/手打提取与 Monorepo 同名消歧、`16 MiB` 上限、纯附件/纯芯片非空载荷与动作按钮及 `Ctrl+C` 安全门控纯单测 100% 通过；② `chromium` 与 `webkit` 双内核下 `@` 浮层过滤与经 `<EscapeStackProvider>` / Kobalte 协同的键盘/`Escape` 优先关闭准确，手打行号引用与 Monorepo 同名（`packages/a/index.ts`、`packages/b/index.ts`）歧义保留原文不误吞，超 `16 MiB` 文件拦截、合规附件租约生成与单点移除释放 `blob_lease_release` 严格触发 `1` 次闭环成立，纯图片与纯 `@` 芯片无正文发送成功；外部预览 `text: null` 登记与非空接管载荷准确；活跃回合仅在具写权限、在线、非归档/非预览、无草稿且无选区时 `Ctrl+C` 快捷中断（只读权限、有草稿或有选区均不误抢）、`Enter` 入队、`supportsSteer` 条件显隐与 `Ctrl/⌘+Enter` 派发 `session_steer` 及 IME 保护全部符合预期；③ `720px` 与 `390×600` 视口及三套主题下工具栏与浮层弹性换行零溢出且输入坞与工具栏按钮右边界不越出视口（无局部裁剪），全局零原生 `<select>`、零 `innerHTML`、样式零硬编码色值与零 `backdrop-filter` / `-webkit-backdrop-filter`，全程零 `console.error` 与 `pageerror`，`check:spec` 与既有全量回归全绿零退化。

### WKBN-038 `StartupModeDialog` 与旧面板物理清退、样式静态门禁、核心单测及全量 8 套件双内核零退化回归

- 用例级别：L1/L2/L4/L5（Windows 本地 + 三平台 CI）
- 操作步骤：在仓库根目录与 `clients/` 下依次执行物理清退核查、静态安全门禁、Vitest Node 单测及全量双内核 E2E 回归：① **物理清退清单、零死引用与 CSS 收口核查**：核对早期旧面板（`ExternalSessionsPanel.tsx`、`HostOpsPanel.tsx`、`NodeStoragePanel.tsx`、`RemotePairingModal.tsx`）、前序下线的 `CircuitBreakerBanner.tsx`、`prewarm-controller.ts` 以及本次下线的 `clients/apps/desktop-workbench/src/workbench/StartupModeDialog.tsx` 均已物理删除（`existsSync` 为 `false`）；递归扫描 `clients/apps/desktop-workbench/src/` 全源码确认零导入或引用 `StartupModeDialog`、`startupMode`、`selectStartupMode`、`enableLocalHost`、`remote_only`、`pending_mode_choice`、`remote-only-empty-view`、`env-enable-local-host-btn`，且零调用 `session_prewarm`、`host_concurrency_update` 与 `harness_circuit_reset`；核验 `tokens.css` 清理废弃 `.wb-startup-dialog`、`wb-mode-choice-grid`、`.wb-mode-card*` 规则块同时保留 `.ext-preview-container`/`.ext-preview-header`/`.ext-preview-items`、`.wb-pill`/`.wb-pill-run`、`:root` 三主题令牌、`.selectable-content`、`.scroll-region`、`.desktop-*`、`.kobalte-*`、`.raw-inspector-*`，核验 `settings.css` 去注释后保留 `.aw-top-banner*` 且全量 CSS 去注释后零 `backdrop-filter: blur()`；② **静态安全与单向分层门禁**：执行 `npm --prefix clients run check:static`（含 `tsc --build tsconfig.json --pretty false`、`tsc --noEmit -p tests/tsconfig.json`、`tsc --noEmit -p apps/desktop-workbench/tsconfig.app.json`、`npm --prefix clients run lint` 启用 `eslint-plugin-solid`、`node --test tests/workspace-boundaries.test.mjs tests/security-boundaries.test.mjs`）与 `npm run check:spec`，核对 `@auriga/contract-client` 零 DOM / 零 `@tauri-apps/*`、`styles -> components -> workbench` 单向导入、全源码零 `innerHTML`、零原生 `<select>` 与零 `props` 解构；③ **Vitest 单元测试全量回归**：执行 `npm --prefix clients run test:unit`，验证 `workbench-composer.test.ts`、`workbench-multinode.test.ts`、`workbench-settings-command.test.ts`、`workbench-store.test.ts`、`workbench-ops-inspector.test.ts` 与 `loadBlobText` 分片解码及 `mock-transport.ts` 契约矩阵全部通过；④ **全量 8 个 Playwright 双内核套件零退化回归**：运行 `npm --prefix clients run build` 并通过 `npm --prefix clients run test:e2e` 在 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核完整执行全部 8 个套件（`desktop-smoke.spec.ts` `/?smoke=1`、`workbench-shell.spec.ts` `/?shell-preview=1`、`workbench-sidebar.spec.ts` `/?sidebar-preview=1`、`conversation-timeline.spec.ts` `/?conversation-preview=1`、`workbench-composer.spec.ts` `/?composer-preview=1`、`workbench-inspector.spec.ts` `/?inspector-preview=1`、`workbench-settings-command.spec.ts` `/?settings-preview=1`、`desktop-workbench.spec.ts` `/`），全程采集 `console.error` 与 `pageerror`。
- 预期结果：① `StartupModeDialog.tsx` 与前序已下线组件全部物理不存在，全源码、样式及 `dist/` 构建产物零残余 `StartupModeDialog` / `startupMode` / `remote_only` / `pending_mode_choice` / `.wb-startup-dialog` / `.wb-mode-*` 死引用且零派发 `session_prewarm` / `host_concurrency_update` / `harness_circuit_reset`；② `check:static` 与 `check:spec` 退出码为 `0`，严格遵守两包边界、单向分层、零 `innerHTML`、零原生 `<select>` 与零 `props` 解构；③ Vitest 全套单元测试 100% 通过；④ `chromium` 与 `webkit` 双内核下全部 8 个 Playwright E2E 套件 100% 全绿通过，零双轴溢出且零 `console.error` 与 `pageerror`。

### WKBN-039 正式根入口 `/` 直启三栏 IDE 全模块闭环（含零隐式覆写、按需集成、`idleWarning` 轻条与 `ApprovalCard` 按 `kind` 排位）

- 用例级别：L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核下执行 `clients/tests/e2e/desktop-workbench.spec.ts`（覆盖 `1280×800` 与 `390×600` 视口，驱动 `/` 根入口）：① **直接进入工作台、零废弃弹窗与桌面生命周期守护**：验证直启三栏主工作台（零 `StartupModeDialog`、零旧熔断横幅）、`CloseGuard`、`.aw-top-banner` 断连显式重连、`RawInspectorDrawer`、`local_admin` 与 `remote_notifier` 受限视图；② **多节点导航树、受控生命周期弹窗（新建零隐式覆写 `null`）与外部原生会话接管**：在 `NewSessionModal` 验证冷态空模型表自然隐藏模型下拉、未改选或改选后切回驱动默认项时 `session_create` 严格传 `{ model: null, permissionMode: null }` 零隐式覆写，仅显式选择非默认项才透传目标值；③ **中央共用时间线、`idleWarning` 静默软提示轻条、双形态 `ApprovalCard` 按 `kind` 排位与 `ComposerDock`**：触发 `setSessionIdleWarning` 注入 `{ idleSecs, triggeredAtMs }` 观测 `[data-testid="turn-idle-warning-bar"]` 非破坏性轻提示条及手动「中断」按钮（断言零 D4 手动释放按钮），切换会话与断连重连后核验轻条保活，随后推送新输出验证自动消退，点击「中断」验证派发 `session_cancel`；校验超过 4 项混合 `kind` 的 `ApprovalCard` 按标准 `kind` 排位并折叠收纳多余项、点击展开并提交原始 `optionId`；在 `ComposerDock` 验证仅展示 `observedModel` / `observedPermissionMode` 而不自动触发 `session_config_update`，冷态空模型自然隐藏，聚焦与草稿期 `session_prewarm` 为 `0`，高频流式零失焦、`@` 引用与 `16 MiB` 附件闭环；④ **右栏检视、`CodeReviewModal` 与 `SubagentWorkbenchModal` 往返**：校验 `206` Range 加载、不可变轮次快照与 `Esc` 往返；⑤ **`SettingsModal` 六标签、`Harness` 按需集成与环境重载、`⌘K` 命令中心与四级 `AccessScope` 裁剪**：在「Harness」页点击「重载环境并平滑重启」（`[data-testid="harness-reload-env-btn"]`）调用 `harness_reload_env`、从 `availableCatalog` 添加/移除 `declarative_acp` 集成、切至远程节点验证隐藏环境重载按钮并给出本机提示，并在 `1280×800` 与 `390×600`（三主题）核验零溢出、零原生 `<select>`、零 `innerHTML` 与零报错。
- 预期结果：① `/` 直启工作台零废弃弹窗/熔断残留，生命周期守护贯通；② 新建会话未改选或选回默认项时 `model`/`permissionMode` 严格下发 `null` 零隐式覆写；③ `idleWarning` 轻提示条跨切会话与断连重连保活、新输出自动消退且一键中断派发 `session_cancel`；`ApprovalCard` 100% 依据服务端 `options` 按 `kind` 统一排位并在超 4 项时优雅收纳折叠；`ComposerDock` 冷态容错与零隐式覆写、零预热脉冲全部生效；④ 右栏与弹窗往返正确；⑤ 设置中心按需集成与本机环境重载按钮（`harness-reload-env-btn`）按权限严格显隐，双内核双视口三主题下零双轴溢出、零原生 `<select>`、零 `innerHTML`、零 `backdrop-filter: blur()` 且零 `console.error` / `pageerror`。

### WKBN-040 `resolveInitialPermissionModeForHarness` 单测、活跃回合状态机、防跳台、租约/外部预览与 Mock 契约回归

- 用例级别：L1/L3/L5
- 操作步骤：在 `clients/` 目录执行 Vitest 单元测试与 Playwright 双内核回归（`npm --prefix clients run test:unit` 与 `npm --prefix clients run test:e2e -- tests/e2e/desktop-workbench.spec.ts`）：① **`resolveInitialPermissionModeForHarness` 与设置辅助单测**：在 `clients/tests/unit/workbench-settings-command.test.ts` 与 `clients/tests/unit/workbench-sidebar-modals.test.ts` 中测试 `resolveInitialPermissionModeForHarness(defaultPreset, capabilities)` 全分支矩阵——覆盖 `capabilities` 为 `null`/`undefined`、无 `permissionModes` 的 `pi`（返回 `null`）、含 `{ read-only, workspace-write, danger-full-access(dangerous: true) }` 的 `codex`（分别传入 `"plan"`、`"supervised"`、`"accept_edits"`、`"bypass_permissions"` 四个 preset）、无匹配项回退 `defaultPermissionMode` 及拒绝误选非 `bypass_permissions` 下的 `dangerous: true` 模式；② **活跃回合状态机与筛选防跳台**：依次验证同一会话经历「待决提问 → 运行中 → 待决审批 → 全部完结」后状态精确收敛；在侧栏处于「待介入」或「运行中」筛选条件时，操作当前会话回答提问或批准审批使其转为完成态，对照用户随后主动点击另一筛选胶囊时的画布保留行为；③ **跨会话草稿/引用/附件隔离、四类租约释放与零落库外部预览**：在同节点多会话与跨节点会话间分别录入草稿、`@` 引用与待发附件并切换仅发送当前会话；依次触发移除未发附件、硬删除会话、断开与移除远程节点及离开未接管外部预览会话；打开外部原生预览校验 `sessions` 列表零写入且切走即销毁；④ **`mock-transport.ts` 净身与确定性契约覆盖**：核查 `mock-transport.ts` 彻底移除 `session_prewarm`、`host_concurrency_update`、`harness_circuit_reset` 及全部并发/熔断状态字段后，按权限矩阵执行 `session_rename`、`session_config_update`、Worktree 创建/归档清理、`elicitation_respond`、`workspace_files_list`、`workspace_read_file`（内联、`Blob` 旁路、二进制、`> 512 KiB` 超限 `exceedsSizeLimit: true` 与路径穿越拒绝）、`pairing_request_decide` 角色降级及子/孙会话外层 `subagentSessionId` 审批归属。
- 预期结果：① `resolveInitialPermissionModeForHarness` 全部分支精确返回预期模式或 `null`，绝不向无 `permissionModes` 驱动映射非空值，也绝不在非 `bypass_permissions` 下误选 `dangerous: true` 条目；② 活跃回合状态机严格按 `question -> running -> approval -> done` 收敛且终态零残留运行态；非用户主动切换筛选时 `canKeepActiveThreadPinned` 维持 `true` 杜绝跳台，仅主动换筛选时重选；跨会话草稿/引用/附件零串台，四类清理均按所属 `nodeId` 触发 `blob_lease_release`；外部预览槽位零落库且离开即销毁；③ `mock-transport.ts` 全部现行契约响应与子/孙会话外层归属确定性通过，且不存在任何已下线并发/预热/熔断契约残留。

### WKBN-041 `NewSessionModal` 多节点能力隔离、零隐式覆写新建、四类受控弹窗与双内核双视口零溢出

- 用例级别：L4/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在 Vitest 单测（`workbench-sidebar-modals.test.ts`）及 Playwright `chromium` + `webkit` 双内核（分别覆盖 `1280×800` 与 `390×600` 视口）下运行 `desktop-workbench.spec.ts` 与 `workbench-sidebar.spec.ts`：① **异构多节点与无历史会话远程节点新建隔离 + 零隐式覆写**：在 `/?multinode=1` 及 `/?multinode=1&remoteEmptySessions=1` 下打开 `NewSessionModal`（校验 `useWorktree` 默认 `false`、无预设芯片污染），切换本机与远程节点核对仅展示目标 `nodeId` 下已启用驱动、候选模型与权限档位，且零历史会话远程节点路径输入为空；分别测试（a）选择 `codex` 在**冷态空模型表（`models: []`）**下自然隐藏模型选择器且提交 `model: null`；（b）恢复 `models` 后先切换再**切回驱动默认项** `defaultModel` / `defaultPermissionMode` 提交 `session_create`；（c）显式选择**非默认** `model` 与 `permissionMode` 提交；（d）切换无权限枚举 `pi` 隐藏权限选择器并传 `permissionMode: null`；（e）停用单个/全部驱动与选中离线节点拦截回调；② **上下文菜单、Fork 降级与默认不清理 Worktree**：验证重命名、外部只读预览锁定 Fork、同驱动 `session_fork` vs 异构降级 Worktree、重名/非法分支拦截及归档/硬删除默认 `cleanupWorktree: false`；③ **跨内核双视口样式与安全门禁**：检测原生 `<select>`、`innerHTML`、`backdrop-filter: blur()`、`console.error`/`pageerror` 与双轴溢出。
- 预期结果：① `NewSessionModal` 严格按 `(nodeId, harnessId)` 隔离能力与工作区路径；**未主动改选、冷态空模型或选回驱动默认项时 `session_create` 严格下发 `model: null` / `permissionMode: null`（零隐式覆写）**，仅显式非默认项才透传目标值；`pi` 隐藏权限选择器并传 `null`；全禁用与离线节点准确拦截并引导跳转；② 外部预览禁 Fork，异构降级 Worktree，重名/非法分支被拒，`cleanupWorktree` 默认 `false`；③ `chromium` 与 `webkit` 双内核 `1280×800` 与 `390×600` 下零原生 `<select>`、零 `innerHTML`、零 `backdrop-filter: blur()`、零 `console.error`/`pageerror` 且根与壳双轴零溢出。

### WKBN-042 本地 Harness 按需集成、`customArgs` 防注入、`harness_reload_env` 入口、远程隐藏与双内核三主题回归

- 用例级别：L1/L4/L5
- 操作步骤：执行 `npm run check:web` 与 Playwright `chromium` + `webkit` 双内核回归（`tests/e2e/workbench-settings-command.spec.ts` 保留现有设置中心常规回归，`tests/e2e/desktop-workbench.spec.ts` L2268–2335 与 `tests/unit/workbench-settings-command.test.ts` 验证已落地的按需目录/环境重载/`customArgs` 测试，覆盖 `1280×800` 与 `390×600` 视口及三套主题；零修改 `clients/**`）：① **`local_owner` 本地「Harness」页完整功能与零废弃派发**：在 `workbench-settings-command.spec.ts` 与 `desktop-workbench.spec.ts` 打开「会话与权限」页确认无全局 4 档权限预设；切至「Harness」页检查已集成项（名称/图标/启停/`PATH` 探测/原生默认权限/自定义路径与参数、`customArgs` 防控制字符注入与 `.cmd`/`.bat` 拦截）与 `availableCatalog` 按需目录（添加/移除声明式 `declarative_acp` 集成，内置原生插件不可移除）；点击「重载环境并平滑重启」（`[data-testid="harness-reload-env-btn"]`）触发 `harness_reload_env` 核查反馈摘要；校验 DOM 与命令日志中并发进程池卡片、熔断横幅、单租户说教卡片与废弃指令派发计数均为 `0`；② **远程权限隐藏与仅本机提示**：切换 `remote_client` 与 `remote_notifier` 打开设置中心及切换至远程节点 Tab；③ **双内核三主题零溢出与全仓静/动态门禁**：检测双视口三主题溢出、原生 `<select>`、`innerHTML` 与控制台报错，并于根目录运行 `npm run check:spec` 与 `npm run check:web`。
- 预期结果：① 「会话与权限」无全局 4 档权限预设；「Harness」支持已集成项与 `availableCatalog` 目录添加/移除声明式集成（内置不可移除）、`.cmd`/`.bat` 与控制字符 `customArgs` 内联拦截及本机「重载环境并平滑重启」（`harness-reload-env-btn`）派发；并发池、熔断、说教横幅及废弃命令派发次数严格为 `0`；② `remote_client` 与 `remote_notifier` 完全隐藏本地 Harness 与环境重载入口，远程节点 Tab 明确提示「仅支持在本机节点重载环境」；③ `chromium` 与 `webkit` 双内核双视口三主题下全程零双轴溢出、零原生 `<select>`、零 `innerHTML` 与零控制台报错，`npm run check:spec` 与 `npm run check:web` 退出码均为 `0`。

### WKBN-043 假预设清理、目录面包屑纯模型、Mock 权限校验与双内核本机/远程目录浏览交互

- 用例级别：L2/L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：确认端口 `4173` 空闲后执行 `npm run check:web`（包含 `check:static`、Vitest 单元测试、`vite build` 与 Playwright `chromium` / `webkit` 双内核全量 E2E，原始日志存入 `testing/runs/host-list-directories-356/`）：① **假预设清零与纯模型 / Mock 权限单测**：运行 `clients/tests/unit/workbench-ops-inspector.test.ts`，核验 `DEFAULT_WORKSPACE_PRESETS` 与 `loadWorkspacePresets(null)` 为空数组（无 `D:/Workspace/Auriga` 等硬编码假预设）；验证 `buildDirectoryBreadcrumbs` 对空串、Windows 反斜杠/正斜杠路径、UNC 路径（`\\server\share\repos`）与 POSIX 路径（`/home/alice/work`）的解析，`filterDirectoryEntries` 关键字过滤与 `normalizeDirectoryErrorMessage` 错误映射；验证 `mock-transport` 对 `local_owner` 缺省与 `~/` 目录浏览放行以及对 `remote_notifier` 拒绝返回 `unauthorized`；② **双内核嵌套弹窗交互与本机/远程节点统一浏览**：在 Playwright `chromium` 与 `webkit` 下访问 `/?multinode=1` 工作台，点击新建会话打开 `modal-new-session` 并填写标题 `"I01 Worktree Test"`；点击 `new-session-browse-dir-btn` 弹出 `modal-directory-browser`，依次测试本机节点主目录按钮（`dir-browser-home-btn` 回到 `C:/Users/mock`）、进入子目录验证 `Git` 仓库徽章（`dir-browser-git-badge-0`），按 `Esc` 键验证仅关闭目录弹窗而外层 `modal-new-session` 与标题输入完好保留；再次打开目录弹窗切换盘符 `D:/` 并选中 `D:/Workspace/Auriga` 回填；随后切换至远程在线节点 `remote-gpu-1`，点击「浏览文件夹」核验节点徽章 `"GPU 算力节点"`、主目录 `/home/remote-dev`、进入目录识别 `Git` 徽章并点击「选择当前目录」（`dir-browser-confirm`）回填 `/home/remote-dev/projects/Auriga-Remote`；③ **静态门禁、样式层级与零溢出检查**：核验 `eslint-plugin-solid`、零 `innerHTML`、零原生 `<select>`、窄视口及多栏下无水平/垂直溢出且零 `console.error` / `pageerror`。
- 预期结果：① `DEFAULT_WORKSPACE_PRESETS` 与默认 `loadWorkspacePresets(null)` 严格为 `[]`；面包屑解析、过滤、错误映射与 `mock-transport` 权限单测全部通过；② `chromium` 与 `webkit` 双内核下 `DirectoryBrowserModal` 位于外层 `NewSessionModal` 遮罩之上正常响应全部点击（不被外层遮罩拦截），本机多盘符浏览与远程 Linux 目录浏览及路径回填均准确生效，按 `Esc` 严格仅收起内层 `modal-directory-browser` 而外层表单保持打开且标题未丢失；③ `npm run check:web` 全部静态检查、Vitest 单测、构建与双内核 E2E 回归全绿退出码为 `0`，零溢出、零控制台报错。

### WKBN-044 `session_review` 能力门控、四类目标受控弹窗、互斥禁用与双内核闭环回归

- 用例级别：L2/L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：确认 `127.0.0.1:4173` 端口空闲后，在仓库根目录与 `clients/` 下依次执行静态门禁、Vitest 单元测试、构建与 Playwright `chromium` + `webkit` 双内核 E2E（原始日志与失败截图存至 `testing/runs/workbench-session-review-352/`）：① **纯模型门控矩阵与四类 `ReviewTargetWire` 负载校验单测**：运行 `npm --prefix clients run test:unit`（重点覆盖 `clients/tests/unit/workbench-session-review.test.ts` 与全量既有单测，含 `workbench-store.test.ts`）：核验 `resolveSessionReviewGate` 对无选中会话、`capabilities.supportsReview: false`（`pi` / `agy` 及任意未知不支持驱动名）、四级 `AccessScope`（`local_owner` 与 `remote_client` 放行，`remote_notifier`、`local_admin`、`unknown` 严格隐藏）、`isExternalPreview: true`、已归档会话（`archived: true`）及节点离线（`!nodeConnected`）一律返回 `visible: false, enabled: false`；对可写且支持审查的会话分别在 `isRunning: true`（`turn_busy`）、`queuedInputs > 0`（`queued_inputs`）及 `pendingApprovals > 0 || pendingElicitationsCount > 0`（`pending_gates`）状态下返回 `visible: true, enabled: false` 及对应中文禁用提示；验证 `buildReviewTargetPayload` 对 `uncommittedChanges`、`baseBranch`（含首尾空白裁剪与空值拦截）、`commit`（必填 `sha` 裁剪/拦截与可选 `title` 空串省略/非空保留）及 `custom`（必填 `instructions` 裁剪/拦截）的构造与错误提示；验证 `buildCommandCenterItems` 中 `act:review` 随 `canAccessSessions` 与 `canReviewActiveSession` 精确显隐；验证 `mock-transport` `case "session_review"` 对归档会话、忙碌/排队会话与空白参数返回契约错误，对合法请求下发 `user_prompt`、`assistant_message` 与 `file_diff` 增量且不破坏 `workbench-store.test.ts`；② **静态门禁与五道跨 WebView 样式防线校验**：运行 `npm --prefix clients run check:static`（含 `tsc --build`、`tsc --noEmit`、`eslint .` 启用 `eslint-plugin-solid`、`workspace-boundaries.test.mjs` 与 `security-boundaries.test.mjs`）及 `npm --prefix clients run build`，同时检查新增 `SessionReviewModal.tsx`、`InspectorPanel.tsx`、`CommandCenterModal.tsx`、`inspector.css` 与 `sidebar.css` 源码无 `props` 解构、零 `innerHTML`、零原生 `<select>`、零 `backdrop-filter: blur()` 且零十六进制硬编码色值（仅消费 `tokens.css` 语义变量）；③ **双内核双视口交互闭环、双入口、`Esc` 焦点栈与状态隐藏/互斥验证**：在 Playwright `chromium` 与 `webkit` 双内核（分别覆盖 `1280×800` 标准视口与 `390×600` 窄视口，运行 `npm run check:web`）访问工作台并验证：a) 对 `supportsReview: true` 的空闲可写 Codex 会话（新建或解除待决审批后的空闲 Codex 会话），先后从右栏文件检视面板（`[data-testid="inspector-code-review-btn"]`）与 `⌘K` 命令中心（`act:review`）唤起 `SessionReviewModal`，确认单选胶囊组（`role="radiogroup"` / `role="radio"`）无原生 `<select>`；测试按 `Esc` 经全局 LIFO `EscapeStack`（`id: "modal-session-review"`, `tier: "modal"`）关闭弹窗且不误关底层壳层，校验在 `baseBranch` / `commit` / `custom` 选中状态下输入空白值时阻止提交并展示中文提示，且关闭重开弹窗或切换会话后表单自动复位至 `uncommittedChanges`；随后依次提交 `uncommittedChanges`、`baseBranch`、`commit`（含可选标题）与 `custom` 四类 `ReviewTargetWire`，检验向控制面发送 `session_review` 指令并在主时间线实时渲染审查文本流与结构化 `FileDiff` 卡片；b) 切换至 `supportsReview: false` 会话（`pi` / `agy`）、`/?scope=remote_notifier` 与 `/?scope=local_admin`、外部只读预览会话、已归档会话以及离线节点，检查右栏入口与 `⌘K` `act:review` 条目显隐；c) 切换至带有待决审批（如默认 `sess-alpha`）、活跃回合运行中或存在排队输入的 Codex 会话，检查右栏入口可见但呈禁用态并附带明确中文互斥提示、点击不触发弹窗与命令；d) 在 `1280×800` 与 `390×600` 下测量 `document.documentElement`、`[data-testid="workbench-shell"]` 与弹窗容器的 `scrollWidth <= clientWidth`、`scrollHeight <= clientHeight` 并采集全程 `console.error` 与 `pageerror`。
- 预期结果：① Vitest 全量单元测试（含 `workbench-session-review.test.ts` 与 `workbench-store.test.ts`）退出码 `0`，100% 覆盖全部门控条件、四级 `AccessScope`、三类互斥阻塞态、四类 `ReviewTargetWire` 合法构造与空白拦截以及 `mock-transport` 兼容行为；② `npm --prefix clients run check:static` 与 `vite build` 退出码 `0`，`eslint-plugin-solid` 与安全/分层扫描零违规，新增组件与样式严格满足零原生 `<select>`、零 `innerHTML`、零 `backdrop-filter: blur()` 与零硬编码色值；③ `chromium` 与 `webkit` 双内核（`1280×800` 与 `390×600`）全量 E2E 退出码 `0`：可写空闲 Codex 会话可经右栏与 `⌘K` 双入口正常完成 `Esc` 关闭、空输入拦截、跨会话/重开复位及四类 `ReviewTargetWire` 提交并在时间线实时呈现文本流与 `FileDiff`；不支持审查、只读/非写作用域、外部预览、已归档与离线节点下双入口均严格隐藏且绝不误触发；运行中/排队/待决审批或追问下入口禁用并提示等待当前回合或待决交互完成；双视口全程零水平或垂直溢出、全局 `<select>` 计数为 `0` 且全程零 `console.error` 与 `pageerror`。

### WKBN-045 新建文件夹纯模型校验、Mock 权限/冲突处理与双内核本机/远程创建交互闭环

- 用例级别：L2/L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：确认端口 `4173` 空闲后执行 `npm run check:web`（包含 `check:static`、Vitest 单元测试、`vite build` 与 Playwright `chromium` / `webkit` 双内核全量 E2E，原始日志存入 `testing/runs/host-create-directory-388/`）：① **纯模型校验与可变 Mock 树单测**：运行 `clients/tests/unit/workbench-ops-inspector.test.ts`，校验 `validateNewDirectoryName` 对合法名称、空串/空白、`.`、`..`、`/`、`\`、控制字符、`< > : " | ? *`、尾随点/空格、`> 255` 字节及 Windows 保留设备名（`CON`、`nul.txt`、`COM1` 等）的拦截结果；校验 `normalizeCreateDirectoryErrorMessage` 对服务端脱敏 `publicMessage`、`unauthorized` 及 `capability_unsupported` 的中文映射；验证 `mock-transport` 实例隔离的可变虚拟目录树：以 `local_owner` 与 `remote_client` 调用 `host_create_directory` 后新目录立即可被 `host_list_directories` 与 `session_create` 识别，验证重复创建重名报错、预置只读目录（本机 `D:/ReadOnly`、远程 `/srv/readonly`）拒写报错及以 `remote_notifier` 调用时返回 `unauthorized`；② **双内核本机与远程创建交互、并发锁与嵌套 `Escape` 焦点栈 E2E**：在 Playwright `chromium` 与 `webkit`（覆盖 `1280×800` 与 `390×600` 视口）访问 `/?multinode=1` 打开 `NewSessionModal`（填写会话标题），唤起 `DirectoryBrowserModal` 后依次在本机节点（`C:/Users/mock/projects`）与远程在线节点（`/home/remote-dev/projects` 及只读目录 `/srv/readonly`）点击「新建文件夹」展开内联输入条 `.aw-dir-browser-create-bar`：验证输入非法名称（如 `bad:name`、`CON`、尾部点等）触发客户端预校验提示且不发出请求；验证展开输入条时首按 `Esc` 仅收起内联创建条而不关闭 `DirectoryBrowserModal` 或外层 `NewSessionModal`（再按 `Esc` 才关闭 `DirectoryBrowserModal` 且外层标题保留）；切换至 `/srv/readonly` 验证触发无写权限中文错误；在合法父目录提交创建期间验证新建/提交按钮处于锁定状态防并发状态错乱，创建成功后验证输入条收起、列表自动刷新并展示成功操作条，重复提交同一名称验证报错提示，并分别测试通过「直接选中」及「进入目录 + 选择当前目录」回填新建路径并成功提交 `session_create` 启动会话；③ **静态门禁与双视口布局零溢出回归**：核验 `eslint-plugin-solid`、零 `innerHTML`、零原生 `<select>`、宽/窄双视口下零横向/垂直溢出且零 `console.error` / `pageerror`。
- 预期结果：① `validateNewDirectoryName`、`normalizeCreateDirectoryErrorMessage` 与 `mock-transport` 可变目录树权限/冲突/只读/联动 `session_create` 单测全部通过；② `chromium` 与 `webkit` 双内核及 `1280×800` / `390×600` 视口下本机与远程节点均正常展开内联新建条、严格遵守 `modal_substate` 高于 `modal` 的 LIFO `Escape` 焦点栈逐层收起顺序、准确展示非法名/重名/无写权限脱敏中文错误，提交期间按钮禁用防并发错乱，创建成功后即时刷新列表并支持通过「直接选中」或「进入目录 + 选择当前目录」回填路径成功创建会话；③ `npm run check:web` 全部静态检查、Vitest 单测、构建与双内核 E2E 回归全绿退出码为 `0`，零溢出、零控制台报错、既有套件零退化。

### WKBN-046 前端 D1/D2/D3/D8/D9/D10a 联合端到端回归：零隐式覆写、`idleWarning` 轻提示、按需目录/环境重载与 `ApprovalCard` 按 `kind` 排位收纳

- 用例级别：L2/L3/L5（Windows 本地 Node 单测 + Playwright 双内核）
- 操作步骤：在 `clients/` 下执行既有前置 `#427` 已落地的 Vitest 单元测试（`workbench-store.test.ts`、`conversation-canvas.test.ts`、`workbench-settings-command.test.ts`、`timeline-helpers.test.ts`）及 Playwright `chromium` + `webkit` 双内核回归（`desktop-workbench.spec.ts` L2180–2335、`conversation-timeline.spec.ts`、`workbench-settings-command.spec.ts` 现有设置中心常规回归与 `workbench-composer.spec.ts`，严守 `#428` 零修改 `clients/**`）：① **D2/D3 零隐式覆写与冷态空模型容错**：在 `NewSessionModal` 验证冷态 `models: []` 自然隐藏模型选择器且切回默认项时 `session_create` 严格下发 `null`；在 `ComposerDock` 验证展示 `observedModel`/`observedPermissionMode` 时零自动触发 `session_config_update`；② **D8 `idleWarning` 内存态轻提示全链路**：注入 `SessionSummary.idleWarning` 验证 `[data-testid="turn-idle-warning-bar"]` 渲染非破坏性提示与手动「中断」引导（零 D4 释放按钮），切换会话、历史分页合并及模拟断连重连后仍保持存活，收到新流式 `StreamDelta`、进入待决审批/提问挂起或 `Watch` 推 `null` 后自动消退，点击「中断」派发 `session_cancel`；③ **D1/D9 按需集成目录、`customArgs` 防注入与本机环境重载**：在 `desktop-workbench.spec.ts`（L2268–2335）与 `workbench-settings-command.test.ts` 中验证从 `availableCatalog` 添加/移除 `declarative_acp` 集成（内置插件无移除按钮、未保存草稿切换启停不误提交）、`customArgs` 含控制字符校验拦截，点击「重载环境并平滑重启」（`[data-testid="harness-reload-env-btn"]`）调用 `harness_reload_env` 并核对切至远程节点 Tab 隐藏按钮；④ **D10a `ApprovalCard` 动态选项全量保留与按 `kind` 薄排位收纳**：在 `conversation-timeline.spec.ts` 与 `timeline-helpers.test.ts` 渲染含超过 `4` 项混合标准 `kind` 与无 `kind` 自定义规则的 `ApprovalCard`（如 `approval-card-appr-overflow-6`），核验按标准 `kind` 排位顺序（允许一次 → 收纳更多永久允许 → 自定义未知规则 → 拒绝 → 永久拒绝 → 显式取消本轮），点击「更多允许」展开并点击裁决按钮核对回送原始精确 `optionId`；⑤ **双视口静态与样式门禁**：执行 `npm run check:web` 验证双视口三主题零溢出、零 `<select>`、零 `innerHTML`、零 `backdrop-filter: blur()` 与零控制台报错。
- 预期结果：① Vitest 单测与 Playwright 双内核 E2E 100% 通过：冷态空模型自然隐藏无假名单，`NewSessionModal` 切回默认项下发 `null` 与 `ComposerDock` 观测态展示均严守零隐式覆写；② `idleWarning` 轻提示条跨切会话与断连重连保活、新输出/待决挂起/推 `null` 自动消退、手动中断派发 `session_cancel`；③ 按需集成目录增删、`customArgs` 防注入与「重载环境并平滑重启」（`harness-reload-env-btn`）按权限精确生效；④ 超 4 项 `ApprovalCard` 100% 零截断保留全部动态选项并按 `kind` 统一排位收纳折叠，展开点击准确回送原始 `optionId`；⑤ `npm run check:web` 全绿退出码 `0`。

### WKBN-047 本机 `mode: "url"` 网页授权确认交互、远程只读引导隔离与 `DiagnosticNoticeCard` 防 XSS 渲染

- 用例级别：L2/L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：执行 `npm run check:web`（含 `tsc`、`eslint-plugin-solid`、`workspace-boundaries.test.mjs`、`security-boundaries.test.mjs`、Vitest 单元测试、Vite 构建与 Playwright `chromium` + `webkit` 双内核全量回归）：① 在 `clients/tests/unit/timeline-cards-and-density.test.ts`、`contract-client-timeline-recovery.test.ts`、`conversation-canvas.test.ts`、`timeline-helpers.test.ts` 中构造 `mode: "url"` 卡片与 `DiagnosticNotice`（含潜在 XSS 测试文本与超长密度门控样本），校验流/历史恢复投影、密度过滤、`url_auth` 分支判断及 `mock-transport` `local_owner` vs `remote_client` 权限行为；② 检查 `ElicitationCard.tsx` 本机与远程视图隔离逻辑以及 `DiagnosticNoticeCard.tsx` 纯声明式文本渲染与零 `innerHTML` 门禁。
- 预期结果：① 模型与 `mock-transport` 单测 100% 通过，`mode: "url"` 脱敏显示与本机/远程权鉴隔离准确无误；② 远程视图仅呈现本机只读操作引导且零交互按钮，`DiagnosticNoticeCard` 零 `innerHTML` 与零脚本执行风险；③ `npm run check:web` 全绿退出码 `0`（零控制台错误及零边界违规）。

### WKBN-048 保守默认能力、Mock 对齐及图像拦截与全非图标去 `"codex"` 特判纯模型单测

- 用例级别：L2/L3
- 操作步骤：在 `clients/` 下运行 Vitest Node 单测与静态边界检查（`npm --prefix clients run test:unit && node --test tests/workspace-boundaries.test.mjs tests/security-boundaries.test.mjs`），覆盖 `workbench-composer.test.ts`、`workbench-sidebar-modals.test.ts`、`workbench-inspector-model.test.ts`、`workbench-ops-inspector.test.ts`、`external-preview.test.ts`、`timeline-helpers.test.ts`、`workbench-settings-command.test.ts` 与 `workbench-store.test.ts`：① **保守默认与 Mock 对齐**：验证 `FALLBACK_HARNESS_CAPABILITIES` 将全部 6 个新增能力布尔位设为 `false`、`optionDescriptors: []`，核查 `mock-transport.ts` 能力映射同时覆盖支持图像/外部会话与不支持图像/外部会话的驱动能力组合；② **图像附件前置拦截纯模型**：校验 `composer-model.ts` 中图像能力判断、file `<input>` `accept` 字符串计算与附件校验函数——在 `supportsImageAttachments: false`（与保守未定义回退）下测试 `.png`/`.jpg`/`.jpeg`/`.webp`/`image/png` 拦截返回明确的“当前驱动不支持图像附件”提示且允许 `.txt`/`.md`/`.json`/`.pdf`/`.log`/`.csv` 文档附件通过；在 `supportsImageAttachments: true` 下放行图像文件；③ **全非图标去 `"codex"` 特判纯逻辑与源码扫描**：向 `composer-model.ts`、`sidebar-model.ts`、`session-modals-model.ts`、`inspector-model.ts`、`external-preview-model.ts`、`timeline/helpers.ts`、`settings-helpers.ts` 输入仅包含自定义驱动（如 `["claude-acp", "my-agent"]`，完全不含 `"codex"`）与空白驱动列表场景，检验默认选中首个可用启用驱动、自定义驱动显示名称泛化及 Fork 分支命名建议泛化（如 `fork/<branch>-<harness>-f1`）；同时递归扫描 `clients/apps/desktop-workbench/src/` 业务源码（仅豁免 `src/components/ui/icon-paths.ts` 品牌图标映射、注释及 `mock-transport.ts` / `*Preview*.tsx` 测试夹具），断言已消除所有非图标硬编码 `"codex"` 特判。
- 预期结果：① Vitest 全部单元测试 100% 通过，确认 `FALLBACK_HARNESS_CAPABILITIES` 与 Mock 夹具严格对齐；② `supportsImageAttachments == false` 准确拦截图片并放行非图片文档附件，`true` 时完整放行图片；③ 不含 `"codex"` 及空白驱动列表场景下默认驱动推导、显示名格式化与分支命名自然泛化，无任何硬编码回退 `"codex"`；④ 非图标生产业务源码扫描零残留 `"codex"` 硬编码特判，`workspace-boundaries.test.mjs` 与 `security-boundaries.test.mjs` 全绿通过。

### WKBN-049 Playwright 双内核 `ComposerDock` 图像附件前置拦截与外部会话能力指示（兼容 `WKBN-029`）

- 用例级别：L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在 `clients/` 下通过 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核运行 `npm --prefix clients run test:e2e -- tests/e2e/workbench-composer.spec.ts tests/e2e/workbench-sidebar.spec.ts`：① **图像附件前置拦截实测（`/?composer-preview=1`）**：切换至声明 `supportsImageAttachments: false` 的驱动场景——检查 `<input data-testid="composer-file-input">` 的 `accept` 属性并核对不含 `image/*`（仍保留文档扩展名）；分别通过 `setInputFiles` 选入 `.png` 图片与向 `composer-input` 派发含 `image/png` 的 `paste` 剪贴板事件，记录命令计数与 `composer-inline-error` 提示，随后再通过 `setInputFiles` 上传普通 `.txt` / `.md` 文档附件并点击发送按钮提交 `session_prompt`；再切回 `supportsImageAttachments: true` 驱动验证 `<input accept>` 包含 `image/*` 且选择/粘贴图片正常挂载芯片发送；② **外部原生会话弹窗能力提示与 `WKBN-029` 兼容（`/?sidebar-preview=1`）**：打开目录「外部历史会话」受控弹窗（`DirectoryExternalSessions`），核查支持与不支持 `supportsExternalSessions` / `supportsExternalPreview` / `supportsNativeResume` 的驱动能力态势标识清晰可读，随后执行原有 `WKBN-029` 流程（包括快速切换至不支持列举的 `pi` 驱动并点击查看权威 `capability_unsupported` 降级说明，再切回支持驱动完成预览与双路径接管）。
- 预期结果：① `supportsImageAttachments == false` 时，`<input accept>` 明确不含 `image/*`、选择与粘贴图片立即在 `composer-inline-error` 展示“当前驱动不支持图像附件”前置拦截提示（附件芯片计数保持 `0` 且后端上传/命令调用计数零增加），而同一会话选择普通文档附件照常挂载并成功发送；`supportsImageAttachments == true` 时完整支持图片附件发送；② 外部历史会话弹窗准确呈现驱动的外部列举/预览/原生恢复能力指示，同时保留切换至不支持驱动验证 `capability_unsupported` 权威降级提示的能力，既有 `WKBN-029`、`WKBN-036`、`WKBN-037` 全绿零退化，双内核零 `console.error` / `pageerror`。

### WKBN-050 无 `"codex"` 自定义驱动全工作台双内核端到端校验及全仓三连检门禁

- 用例级别：L1/L3/L5（Windows 本地全量 + 三平台 CI）
- 操作步骤：在仓库根目录执行完整前端检查与全仓三连检门禁：① **无 `"codex"` 自定义驱动全工作台 Playwright 双内核 E2E**：在 Playwright `chromium`（Blink）与 `webkit`（WebKit）下针对仅配置自定义驱动（不含 `"codex"`，覆盖 `NewSessionModal`、`ForkSessionModal`、`InspectorPanel`、`ExternalPreviewList`、`HarnessesTab`、`WorkbenchSidebar` 与 `DesktopWorkbenchApp` 主壳）执行交互验证——打开新建会话弹窗检查默认选中驱动、打开 Fork 弹窗检查分支建议、检查右侧检查器与设置中心 Harness 标签页焦点选中项及外部预览展示名称，测量 `1280×800` 与 `390×600` 双视口零双轴溢出、零原生 `<select>`、零 `innerHTML` 与零脚本/控制台报错；② **全仓三连检最终收口**：在仓库根目录依次执行 `npm run check:spec`、`npm run check:web`（`tsc --build`、`tsc --noEmit`、`eslint .` 启用 `eslint-plugin-solid`、`workspace-boundaries.test.mjs`、`security-boundaries.test.mjs`、Vitest 全部单测、Vite 生产构建及 Playwright 双内核全部 `*.spec.ts` 套件）与 `npm run check:rust`（包含前端构建、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 与全工作区 lib/bin/integration/doc 测试），将原始执行日志存入被忽略目录 `testing/runs/harness-capabilities-session-options-498/`。
- 预期结果：① 仅配置非 `"codex"` 自定义驱动时，工作台全部弹窗、检视器、外部预览与设置页默认选用首个可用启用驱动并自然泛化展示名与分支建议，绝不误回退或渲染硬编码 `"codex"` 文案，双视口双内核零溢出、零原生 `<select>`、零 `innerHTML`、零 `console.error` / `pageerror`；② `npm run check:spec`、`npm run check:web` 与 `npm run check:rust` 全部退出码 `0`（全绿通过）。

### WHS-001 目录请求与自定义校验

- 用例级别：L5
- 操作步骤：为原生和标准 ACP 目录项分别构造添加请求，覆盖非空推荐参数和无参数。对自定义表单校验已有 ID、目录保留 ID、非法 ID 和合法参数。
- 预期结果：两种轨道均保留 ID、显示名、启用、空路径和空权限模式，请求对象无 `source`、`customArgs` 键。重名和非法 ID 被拒绝，合法参数保序。

### WHS-002 来源、参数和移除资格独立判定

- 用例级别：L5
- 操作步骤：对同为标准 ACP 的内置 Pi 和声明式项分别省略参数，再测试原生无参数、仅有非空参数、缺少来源及移除字段的旧回包。交叉测试内置误报可移除、声明式可移除及禁用移除。
- 预期结果：仅声明式显示自定义标记。标准 ACP、声明式或带非空参数时提供参数编辑，原生无参数及缺少全部判断依据时隐藏。内置即使收到 true 也受保护，非内置须明确 `removable: true` 才具备移除资格，缺省不授权。

### WHS-003 本机设置实际操作和出站命令

- 用例级别：L6
- 操作步骤：两内核分别打开本机设置，从目录添加内置标准 ACP 项，展开卡片，普通保存、修改参数再清空保存。取消自定义添加后重新打开，提交合法 ID 与参数，再移除自定义项。逐步读取命令记录和回显。
- 预期结果：目录更新省略来源和参数，内置卡片无自定义标记及移除入口。参数可编辑，普通保存省略 `customArgs`，修改后传入对应数组，显式清空传空数组。取消无写入，自定义提交包含 `declarative_acp` 和输入参数，回显自定义标记，移除命令仅指向获授权的自定义 ID。

### WHS-004 远程与通知端配置隔离

- 用例级别：L6
- 操作步骤：两内核分别以远程客户端和通知端进入工作台，检查可达设置入口及标签，并比较交互前后的模拟宿主命令记录。
- 预期结果：两种身份均无法进入本机 Harness 管理，无新增 `harness_config_update`、`harness_config_remove` 或 `harness_reload_env`。

### WKBN-051 当前会话证据与取消新建

- 用例级别：L5
- 操作步骤：打开新建弹窗后取消。令目录和同工具另一会话声明支持恢复，当前摘要依次缺少能力、声明 `supportsNativeResume=false`、明确为真，再切回缺失。交叉设置有历史、运行中、已归档等条件。对可写且能力未知的新会话尝试首次发送。
- 预期结果：确认新建前可见临时上下文的有效期、空闲回收或退出风险和历史仍可查看的说明，取消不创建会话。仅当前明确为真时说明工具支持恢复，不保证本次成功。其余显示未知与条件式风险，不断言临时或已失效。正常首次发送可达，原有归档限制不变，提示不触发探测或预热。

### WKBN-052 直接输入的回执、重复提交与草稿归属

- 用例级别：L5
- 操作步骤：以文字和有效附件发起直接发送，延迟回执，尝试重复提交、编辑和移除附件。分别返回同属 `capability_unsupported` 的上下文结束与其他能力错误、暂时不可用、账号限制、非契约异常。再测试手动重试成功、非输入坞调用成功、原草稿版本已变更及作用域清理后迟到的成功和失败回执。
- 预期结果：未决期间同一输入仅发一次且不可改动。失败保留文字和有效引用，按本次脱敏消息分别给出手动新建、稍后重试或账号指引，不按类别或关键词锁定。结果不明时提醒先核对历史，不断言未发送，非契约异常不暴露原始内容。仅匹配原请求与草稿版本的直接发送成功消费相应输入并清除反馈，其他来源和过期回执不清空新草稿或重建已清理状态。

### WKBN-053 双内核宽窄屏下手动重试与手动新建

- 用例级别：L6
- 操作步骤：按共用矩阵打开新建弹窗并取消，依次查看能力缺失、为假和为真的会话。直接发送，模拟暂时失败并附带长串与 HTML 标记，检查输入区后主动重试成功。另一次返回明确上下文已结束的宿主指引，浏览旧历史后手动新建并切回。
- 预期结果：新建与状态符合 WKBN-051。错误按纯文本换行，无标记生成的元素。首次失败后无额外发送，手动重试仅增加一次发送，成功清除对应草稿和错误。结束提示引导手动新建，旧历史和失败草稿可回看，新建命令仅在确认时增加一次，新会话无旧草稿或自动输入。弹窗与输入区无横向溢出或遮挡，键盘焦点可达，无未处理异常。

### WKBN-054 双内核宽窄屏下断线重连与跨节点隔离

- 用例级别：L6
- 操作步骤：按共用矩阵准备两个节点的同 ID 会话及同节点另一会话，分别输入不同草稿。发送未决时切换再返回，模拟本机断线、首次重连失败和再次成功，编辑新输入后投递旧连接回执。另测远程短暂掉线与主动断开、移除节点、删除会话，检查附件租约。浏览历史及外部只读预览后退出。
- 预期结果：反馈和草稿仅属于原节点原会话。断线解除未决状态，保留短暂掉线期间的草稿，离线禁止发送，结果不明时提醒核对历史。重连恢复订阅，无重发、新建或失效判定，旧回执不影响新输入。主动清理后已释放租约不复活。历史读取无工具启动命令，外部预览可进退，无普通会话恢复提示或新增权限入口。重连控件和提示可见可操作，无横向溢出或未处理异常。

### VWSH-001 三主题、五区断点与平台安全区

- 用例级别：L5
- 操作步骤：双内核打开 `/vue.html`，分别不传偏好、传有效深色偏好，轮换三主题并读取计算色值。以 1440×900 和 390×600 对照 `docs/prototypes/auriga_agent.html`，保持主题、缩放和示例场景一致，记录区域、排版和控件差异。逐一测量 1141/1140/1139、810/809/808、769/768/767、641/640/639 像素宽度下各区位置、可见性和抽屉初态。切换 Windows、macOS、Linux 标记，检查四边安全区和边缘控件命中。
- 预期结果：示例标识可见。首次默认 Daylight，有效偏好优先，Obsidian、Slate、Daylight 切换时面板实色随之改变。宽窗依次为左轨 48、会话栏 264、主对话占余宽、协作区 340、右轨 40。宽度低于 1140 时协作区、低于 809 时会话栏转为默认关闭的抽屉。低于 768 时两轨为 42 和 36，低于 640 时右轨隐藏，协作入口仍可操作。各平台控件避让安全区，根及外壳无双轴溢出，无页面与控制台错误。

### VWSH-002 双侧调宽、取消与恢复

- 用例级别：L5
- 操作步骤：在 1440 像素宽窗用指针分别拖动两处分隔条至下限、上限和中间值，再聚焦每处分隔条按左右键并记录宽度。拖动中发送 pointercancel 后继续移动。将窗口缩至 1140、809、390，再恢复原宽。
- 预期结果：两侧均可双向调节，左栏不小于 240、协作区不小于 260，空间允许时主区至少 480。取消后移动不再调宽。转抽屉后对应分隔条不可见且不可聚焦，缩窗只约束实际宽度，恢复原宽后两侧回到各自最后有效偏好。

### VWSH-003 抽屉互斥、组合输入与焦点返回

- 用例级别：L5
- 操作步骤：390×600 下依次打开会话和协作抽屉，验证互斥。回到会话抽屉打开搜索，输入查询，中文组合输入期间派发带 isComposing 的 Esc，组合结束后逐次按三次 Esc，每步核对查询、浮层和活动元素。再打开浮层并跨断点使触发者隐藏，关闭后用 Tab 巡检。
- 预期结果：两抽屉不同时展开。组合期间不清空或关闭。之后第一键只清空，第二键只关闭搜索并还焦搜索入口，第三键关闭抽屉并还焦开启按钮。触发者失效时焦点回到可见导航。隐藏区域不进入焦点序列，键盘焦点可见。

### VWSH-004 跨节点同名会话、后台更新与协作切换

- 用例级别：L5
- 操作步骤：在窗口模型准备 A/1、A/2、B/1 三个节点与会话组合，各写不同草稿。打开 B/1 时向 A/1 投递模拟消息。切换文件、任务、子代理页、主题和抽屉，再切回各会话。仅向 A/2 发送含 HTML 标签的示例文本，核对各时间线与草稿。双内核通过实际界面复测选择、编辑、切页和发送。
- 预期结果：后台事件只更新 A/1，当前仍为 B/1。协作页可见内容随选择切换，主题与抽屉不丢选择和输入。三个草稿互不覆盖，发送仅向 A/2 追加一次本地文本，无标签执行，其他会话消息与输入不变。

### VWSH-005 窗口级订阅释放与迟到事件

- 用例级别：L5
- 操作步骤：从绑定外记录全局监听和模拟端口订阅基线。创建两个独立窗口实例，对其中一个投递消息，保留回调。搜索或编辑未结束时卸载该实例，调用旧回调并派发按键。验证另一实例仍可用，释放后重复挂载、更新、释放三轮。
- 预期结果：在用窗口每个事件只响应一次，实例之间不共享选择与草稿。卸载后迟到消息和按键不能更新旧模型或污染新实例，仍存活的窗口可独立更新。全部释放后监听和订阅逐轮回到基线。

### VWSH-006 双入口回归及真实通信与持久化隔离

- 用例级别：L5
- 操作步骤：检查 Tauri 构建目录与 Vue 依赖图。双内核实测旧版 `/` 与独立 `/vue.html?picker` 的既有搜索选择、关闭、重开与卸载回归。沿用 `clients/tests/e2e/vue-preview.spec.ts` 的独立探针，先验证能捕获网络、WebSocket、宿主调用及存储写入。新上下文中只放行预览页面及本次静态资源，预置存储哨兵，从工作台加载至切换主题、搜索、切会话、发送、刷新全程记录。
- 预期结果：Tauri 继续使用 `dist/web`，旧版首次默认 Obsidian 与三栏保持，独立搜索仍可操作并正确释放。Vue 默认进入示例工作台，构建图不引入真实宿主桥。探针正控均被捕获，正常预览无业务网络、套接字、宿主调用或持久化写入，哨兵未变，刷新不恢复本轮编辑。

### CTI-001 重叠分页、稳定排序与全字段增量差分

- 用例级别：L5
- 操作步骤：从空表加载最新页，再前插重叠旧页和中间缺页。对同一键先收序号 10 的完整 append 历史、12 的正文追加，再收 11 的旧历史和重复的 12。交替输入 replace、空串、显式 null 与新增键，覆盖文件差异、用量、冷态元数据、提问、计划、提示词状态与诊断字段。逆序插入同锚点不同轮次及同轮不同键，修改已有行的轮次后再新增，逐步差分并回读移动过的键。
- 预期结果：历史按完整快照合并，12 只拼一次，旧历史不回滚。空串替换清空正文，显式 null 保留对应已有载荷。排序与原函数逐步一致，新增时按锚点、轮次、键排序。插入、重排和补页后按键与按范围读取一致。

### CTI-002 多实例、并发请求与换代隔离

- 用例级别：L5
- 操作步骤：建立 A/1、B/1、A/2 三个节点与根会话组合，在各自主会话和两个子会话写同名键、不同正文。向子页写入更高水位。对同一作用域并发申请两页并逆序完成，再取消第三页后交付结果，另交叉使用不同实例的请求标记。保留未完成的主页、子页和侧表请求，显式从 G1 换到 G2，先检查空态再复用原键写入小序号帧，最后送达 G1 的高序号帧和所有旧响应。
- 预期结果：各键、通知和待决数据不串实例，子页不推进主水位。两份有效页均能合并，已取消、跨实例及旧代际结果不改变当前快照。换代通知可触发重读，旧行、侧表、水位和待决缓存清空，新代际相同键独立生效。

### CTI-003 嵌套待决、关系变化与终态一致发布

- 用例级别：L5
- 操作步骤：构造根、两个子会话和一个孙会话，在多层加入待审批和多题提问，重放重复卡片。通过侧表变更孙会话父级，另测环状关系。分别输入 approved、submitted、cancelled 终态，再补旧 pending 页。每次通知回调立即读取卡片、待决明细与祖先计数并和原聚合器比较。
- 预期结果：每个有效待决项只计一次，换父后旧路径扣减、新路径增加，环引用有界结束。终态退场且旧页不复活。无需再发正文即可读到同一版本的卡片、排序明细和计数。

### CTI-004 订阅初值、跳版重读与幂等释放

- 用例级别：L5
- 操作步骤：在已有三行时注册两位读者，保留初始范围、单行快照及深拷贝。订阅返回后立即更新中间行，再做尾部新增、区间内插入与历史前插。读者一故意跳过一次变化，在下一通知按版本检查并重读窗口，读者二连续读取。连续两次释放读者一，再发正文及重置，最后核对保存的旧快照。
- 预期结果：初值到首次更新无遗漏，回调内可读取对应版本。正文仅通知目标行，其余行引用不变。结构变化以新增键和受影响区间或重置提示重读，跳版恢复后两位读者的相同窗口一致。释放无异常，只有读者二继续接收变化。所有旧快照内容与保存值一致。

### CTI-005 普通正文与尾部新增的操作计数

- 用例级别：L5
- 操作步骤：分别预置 100、1,000、10,000 行含嵌套待决项的历史，清零计数。对首、中、尾普通行分别追加、替换并按键读取，再顺序追加新键。对实际遍历、复制、排序、聚合及索引重建路径计数，另跑旧实现或强制走相应操作作阳性对照，再独立执行乱序插入、卡片变更和历史补页。
- 预期结果：阳性对照能检出相应操作。既有正文更新和按键读取均无整表扫描、整表复制、索引重建或全树待决重算，每次有效正文只影响一行。正常尾部新增无全表排序。乱序插入、卡片聚合、历史合并与索引重建各自报告成本。

### CTI-006 单会话与二十会话合成负载对照

- 用例级别：L5
- 操作步骤：运行 `npm --prefix clients run bench:timeline`，相同平台、Node 版本和构建模式下，原投影与候选分别使用相同初始历史及输入序列。单会话分别用 100、1,000、10,000 行，再用 20 个独立会话按同一时钟交错回放并注明每会话行数。稳态各组至少 3 轮，每轮 1 秒，每会话每秒 100 个独立正文帧，逐帧更新并按键读取。计时外比对结束状态。
- 预期结果：每轮单会话 100 帧、20 会话共 2,000 帧逐一处理，无跨会话刷新，最终状态一致。报告实际帧数、采样数、投影耗时中位数和 P95、通知及受影响行数、全量操作次数与独立冷路径成本。无毫秒硬阈值。展示批次、Markdown 解析、DOM 和界面帧率标为未运行。

### VCON-001 三入口构建隔离

- 用例级别：L5
- 操作步骤：在 `clients` 运行 `node --test tests/dual-build.test.mjs`，先构建生产、预览、候选，再倒序重建，逐次比较其余目录的文件清单和字节。检查各入口静态和懒加载模块、产物及默认壳配置。
- 预期结果：桌面包 `dist` 下 `web/index.html`、`vue-preview/vue.html`、`vue-candidate/index.html` 均可独立生成，重建不改兄弟目录。候选使用 Vue 和真实 Tauri 桥，无 Solid 入口、示例数据、模拟传输或运行时测试开关。预览不引入真实桥，生产不引入 Vue。默认壳仍指向 `web`，内容安全策略和窗口权限不变。

### VCON-002 注册屏障和本机断线

- 用例级别：L5
- 操作步骤：分别延迟本机帧、断开、远程帧和节点状态监听的注册完成，检查首次读取时序。分别返回已连接所有者、未连接、引导异常，并在引导待决时先通知断线再返回成功。另在会话已显示后通知断线并重放旧帧。异常和断线原因中放入唯一合成标记。
- 预期结果：四项监听全部完成后才读取启动状态和远端清单。成功路径复用预握手且本机只建一份订阅。未连接或引导失败不发本机摘要请求，断线清除已有摘要，迟到成功和旧帧不恢复在线。公开状态可区分失败与断开，界面和日志无异常原文标记。

### VCON-003 按节点授权及未归档过滤

- 用例级别：L5
- 操作步骤：用本机和远端分别遍历 `local_owner`、`local_admin`、`remote_client`、`remote_notifier` 和未知值，另测远端空授权与未连接。再让本机所有者和两个已连接的远程客户端分别返回同 ID 不同标题的会话及已归档项，交错更新列表和推送，保存更新前快照。
- 预期结果：仅已连接的本机所有者和远程客户端各自在所属通道先订阅再读列表。无权节点无摘要请求，有明确受限状态。两种来源都过滤已归档项，同 ID 在三组各自保留。更新一组不改其他组或历史快照。

### VCON-004 列表与订阅交错

- 用例级别：L5
- 操作步骤：暂停列表观察加载，再分别返回空列表、非空列表、错误。列表成功后推送替换快照。独立重跑，先推送有效非空或空快照，再返回旧列表或错误。另让订阅发送失败或收到订阅错误，随后放行成功的空列表。
- 预期结果：加载、成功空态和同步失败可区分。有效推送覆盖整组，空推送清除旧项，之后过期列表及错误均不生效。订阅失败不能被列表成功掩盖，其他节点仍可接收更新。

### VCON-005 枚举滞后与单节点换代

- 用例级别：L5
- 操作步骤：远端枚举待决时先推送 A 第 2 代在线，再返回 A 第 1 代、B 及冒用本机键的记录，重复发送 A 第 2 代同一快照。保留 A 待决请求并推送会话，断开 A，再以第 3 代上线。向 A 重放旧响应、旧订阅和低代次状态，再向 B 投递带 A 新 ID 的帧，最后向正确节点投递有效帧。另测 A 在线直接换代并降为通知权限。独立重跑两组同代次乱序，均在枚举待决时推送 A 在线和摘要。第一组再推送断开事件后让枚举返回旧在线记录，第二组直接让枚举返回旧连接中记录。
- 预期结果：枚举补入 B，不能改写本机或回退 A。重复快照不重复订阅。A 失效即清空，其新旧请求和订阅 ID 分别不同，错节点和旧帧均不抢占新结果。降权后不再读取。B 和本机持续更新，全局监听不重启。同代次第一组保持断开、摘要为空，无新增订阅或列表请求。第二组保持在线，原摘要和订阅保留，后续推送仍生效。

### VCON-006 中途取消和重复销毁

- 用例级别：L5
- 操作步骤：使部分监听注册成功后下一项拒绝。另在注册、启动读取、枚举、列表分别待决及正常订阅时连续释放两次，再完成挂起操作并直接调用保存的旧回调。重新挂载一轮，对比监听和订阅计数。
- 预期结果：部分失败释放已注册项，迟到的解绑句柄也只清理一次。可发送的活动订阅各退订一次，已断线的本地回调清零。销毁后无新增业务请求或模型更新，无未处理拒绝，不发停止宿主、会话或任务命令。重挂后每个事件只处理一次。

### VCON-007 双内核只读候选

- 用例级别：L6
- 操作步骤：执行 `npm --prefix clients run test:e2e`，在 Chromium 和 WebKit 打开实际构建的候选。先不提供桥，再从页面外于加载前注入可计数的 Tauri API 替身。让本机、远程读者和受限节点同时出现，延迟列表后返回空或失败，向可读节点推送同 ID 摘要和含 HTML 标签的标题，再断开其中一个。检查页面、控制台、异常及出站调用。
- 预期结果：无桥明确不可用，无示例或假在线。双内核均展示真实候选渲染的分组和对应加载、空、受限、失败状态，标题为纯文本且未创建标签。断线只清除对应组。无敏感错误原文、页面异常、写入口或超出共用范围的调用。

### VCON-008 真实桌面壳读取

- 用例级别：L6
- 操作步骤：在独立构建目录仅将 Tauri 的 `build.frontendDist` 指向本次候选产物。运行 `cargo run -p auriga-host --features desktop-shell --bin auri-desktop -- --data-dir <独立空目录> --log-dir <独立日志目录>`。先核实宿主握手，再通过真实窗口可访问性树或 WebView 自动化检查候选本机组及摘要读取完成态，关闭窗口。各平台单列证据。
- 预期结果：宿主握手成功，候选通过真实桥显示本机在线及成功的空列表，无示例和驱动启动。握手与列表分别判定，只有启动日志或冒烟退出时，未观察到的列表项记 `not-run`。若窗口明确显示错误则判失败。

### VSMS-001 授权入口与普通目录创建

- 用例级别：L5
- 操作步骤：并列在线 local_owner、remote_client、remote_notifier、离线节点。先只看摘要，再分别进入两个可管理节点的新建表单，返回禁用项、空集合及多个自定义启用项。试空目录、取消，再明确选择非首项，输入目录，分别带标题和不带标题提交。
- 预期结果：初始保留 VCON 的摘要订阅和未归档读取，无管理页预取或写入。仅前两者有入口。打开新建才取目标节点 harness_config_list，仅启用项可选。无配置、无目录或取消均零写入。每次有效提交仅发一次 session_create，workspacePath、harnessId、title 与输入一致，无标题为 null，省略模型、权限、会话选项及工作树参数。成功后当前列表刷新，无探测或预热。

### VSMS-002 改名、归档、恢复与删除

- 用例级别：L5
- 操作步骤：先以空白再以有效标题改名。对同名的不同会话分别取消和确认归档，按需切到归档列表，返回混合列表，恢复后切回。再取消和确认删除。每次提交均挂起回执并重复提交。刷新活动列表期间先推送新摘要，再返回旧列表。
- 预期结果：空白及取消零写入。有效操作各一次，session_rename 标题正确，session_archive 的 archived 依次为 true、false，session_delete_hard 只命中确认目标，均不清理工作树。归档和删除各有独立确认。归档视图重取 includeArchived=true 并只列归档项，恢复后活动列表可见，删除后详情清空。早发列表不能覆盖新推送。

### VSMS-003 失败、未知结果与连接替换

- 用例级别：L5
- 操作步骤：让写请求返回含私密标记的拒绝，再模拟已发未回时断开。同节点同会话重新连接，分别在确认前和发送后换连接。挂起配置、归档列表及写回执，切节点、降权、返回摘要或卸载后再交付旧成功和旧失败。
- 预期结果：拒绝给出脱敏反馈，失败和结果未知均不冒充成功、不自动重发。失效目标与弹窗消失，旧确认不能向新连接发命令，迟到结果不改变新目标的列表、表单及提示。其他节点保持可用，卸载后无新增业务命令或未处理异常。

### VSMS-004 历史分页与结构保留

- 用例级别：L5
- 操作步骤：选择冷会话，反序返回同代主历史和子会话索引。提供超过十轮、含结构化工具内容、原始扩展和重复锚点的重叠页。连续请求更早轮次，直到无下一页。对比合并前后的条目、顺序及子会话数。
- 预期结果：选中后只新增 session_history_page 与 session_subagents_list。主历史 backward_from_latest 每页 10 轮，首次 cursorTurn=null，续页沿用返回游标，相同在途页不重复请求，到头停止。按作用域去重，结构字段完整，主子不串项，无预热、探测、发送或实时流订阅。

### VSMS-005 缺口、重读与过期历史

- 用例级别：L5
- 操作步骤：分别注入历史缺口、页失败、子索引失败、索引与首页代际不同及续页换代，主动重读。让旧页及旧索引在新基线建立、切至同节点另一会话、跨节点同键切换、摘要移除目标、断线或销毁后返回。
- 预期结果：缺口和读失败可识别，冲突数据不合并，重读能恢复一致快照。旧请求不能重置新基线、覆盖子索引或复活已移除详情。未发任何写入或驱动启动指令。

### VSMS-006 双内核管理闭环

- 用例级别：L6
- 操作步骤：复跑 VCON-007 的无桥及只读阶段。用合成桥进入授权节点，完成新建、改名、归档、查看归档、恢复和彻底删除。对归档和删除先按 Esc 再重开，检查目标、风险文案和焦点。延迟回执时双击，另在确认中撤销权限。
- 预期结果：无桥不回退示例，摘要页仅授权节点新增管理入口，初始调用不变。弹窗明确目标，删除说明不可撤销及原生记录风险。Esc 单次仅取消当前层并恢复焦点，撤权关闭弹窗，均无误发。成功操作各有唯一对应请求与列表变化。宽窄窗操作均可达，无页面溢出或未捕获异常。

### VSMS-007 双内核快照与阅读位置

- 用例级别：L6
- 操作步骤：合成桥返回含超长文本、HTML 标签、非文本条目及子会话的快照。记录可见条目和相对位置，前插更早轮次。注入缺口和失败后重读。切至另一节点同键会话后释放旧页，最后断开当前节点。
- 预期结果：明确标示快照，文本不生成标签或执行脚本，非文本显示类型，子会话数正确。前插后原阅读锚点保持，错误可见且重读恢复。窄窗可在列表和详情间返回，旧内容不串入，断开清空详情。核对新增请求仅为历史和索引读取，无页面溢出或控制台错误。

### VSMS-008 Windows 隔离空宿主只读验证

- 用例级别：L6
- 操作步骤：按 testing/guides/vue-workbench.md 的 Windows 候选步骤在独立进程构建并运行真实桌面壳，仅临时指定候选 frontendDist，使用本次新建的空数据和日志目录。核对握手及窗口可访问性树，进入本机管理页查看空列表后返回并关闭，不提交任何会话操作。
- 预期结果：真实桥显示本机在线、摘要加载完成且为空，管理入口可达，进入仍为空，返回摘要正常。无示例、驱动启动或会话写入，关闭后本次宿主退出。只观察到启动日志不能判定页面通过。

### VTLM-001 跨块流式解析和安全降级

- 用例级别：L3
- 操作步骤：用含 CRLF、表格分隔行、空行、围栏内空行、跨片闭合围栏和链接的文本逐字符追加，记录稳定块引用与重解析范围。再跨块替换并清空，分别与一次完整解析深比较。通过新旧导出检查 Shell URL 片段、CSS 色值、Python、Rust 和 TypeScript 代码。单独让一条消息解析失败。
- 预期结果：换行归一化，稳定前缀复用，未闭合围栏内的空行不截断代码，闭合与替换后结构和词法结果与完整解析一致。Shell 片段和 CSS 色值不误作注释。解析失败只降级该条为安全原文，其他消息及待决卡仍可读。

### VTLM-002 从已应用快照开始跟随

- 用例级别：L5
- 操作步骤：先停留摘要，再进管理查看普通、归档、运行中未归档三类会话。普通会话手动开始，运行会话延迟返回首屏，摘要代际与历史不同。首屏实际为 G1/10，重放 10，追加两次 11，返回标有更高水位的旧分页，再替换 12。另测无持久化快照、首屏失败、错误根键或作用域。切换到另一节点同名会话，向后台追加后切回。
- 预期结果：摘要不订阅时间线，普通默认快照，归档不可跟随。运行会话首次打开自动跟随。成功应用后仅以 G1/10 续接一次，11 只拼接一次，12 生效，旧分页不推进流游标。空快照无游标，错误基线不订阅。后台数据更新，前台不显示后台内容，切回不重复订阅。

### VTLM-003 连接失效与主动释放

- 用例级别：L5
- 操作步骤：令两节点同时跟随，断开 A 并放行旧页、侧表及旧流。A 新连接先授权再下发含原键的摘要，延迟新首屏。分支重跑摘要缺键、拒绝、降为通知权限、停止、归档、删除、销毁窗口，在回补待决时重复释放，再放行响应并重放旧帧。
- 预期结果：断开即清除 A 旧投影，B 仍可更新。只有同节点获权且摘要确认键后才重读，用新连接及新快照水位恢复。缺键不读，拒绝、撤权和删除不保留恢复意图。可用连接退订不重复，释放后旧结果不再更新或发请求，窗口销毁后监听回到初始数。

### VTLM-004 分页回补与缺口判定

- 用例级别：L5
- 操作步骤：从 G1/5 发出滞后通知，目标为 15，依次返回覆盖 6 至 10、11 至 15 的页和有效侧表，再投递 16。分别重跑缺少中间区间、尾页只到 14、写入缺口、错误根键或作用域、侧表代际冲突及回补失败。触发重新读取并返回完整历史。
- 预期结果：旧流停止，完整回补后按 G1/15 重订，16 只应用一次。异常数据不污染索引，无法证明完整时可见缺口或错误，不显示已完整恢复，不越过缺失区间续订。重新读取能建立有效基线。

### VTLM-005 换代重建窗口与异常中断

- 用例级别：L5
- 操作步骤：在 G1 旧页在途时发重置至 G2，延迟 G2 首屏，释放旧页和旧帧。首屏为 G2/3，在返回前让桥产生 4，收到续订后按请求游标回放，接着推送 5。另测重建失败、流拒绝、流关闭，错误中放入唯一合成标记，恢复权限后从界面或模型触发重读。
- 预期结果：重置即停旧流并清空旧行、侧表和游标，旧结果不能复活。重订使用 G2/3，4 和 5 有序且各出现一次。中断有脱敏提示及重读入口，不泄漏错误标记，不自动循环重试，合法重读恢复。

### VTLM-006 高频正文与结构变化分离

- 用例级别：L5
- 操作步骤：为长历史中的可见行保留引用，连续向同一行分片追加带稳定前缀的 Markdown，另向后台会话发不同正文。在显示帧刷新前插入新行和待决卡，再刷新并替换目标正文。记录历史规模、输入帧数、通知和刷新行数、解析复用量及最后序号。
- 预期结果：逐帧归并无丢失，正文只刷新目标行，无关行引用稳定，后台不触发前台正文刷新，无逐帧全表重建。新增和待决不等待正文刷新。稳定块有复用，最终正文及结构与顺序完整处理一致。

### VTLM-007 双内核富文本、复制与只读过程

- 用例级别：L6
- 操作步骤：历史返回标题、列表、表格、引用、行内样式、脚本和事件属性文本、HTTP(S) 及 javascript、data、vbscript、file 链接。流式追加未闭合带语言代码，再补闭合。点击复制分别模拟成功和拒绝。展开和收起思考、工具，检查非文本结构、待决审批和提问。
- 预期结果：受控节点结构正确，危险文本无可执行元素或副作用，仅 HTTP(S) 可点击。代码有着色，闭合前有输出中提示，闭合后消失，复制值等于代码原文，成功与失败反馈有别。展开可读，非文本类型明确、原数据保留，待决可见且不发裁决。

### VTLM-008 双内核跟随与重新授权

- 用例级别：L6
- 操作步骤：从摘要进入管理，打开运行会话 A，切换到普通 B，向 A 发增量。点击跟随 B，返回 A。模拟远端断连、新连接、重新授权和摘要确认，分别检查桥请求与可见正文。恢复后点击停止，再投递旧帧。
- 预期结果：A 自动跟随，B 点击前为快照，后台增量仅回到对应会话时可见。断连后旧正文不可见，确认前不提前读历史，确认后从新基线接收增量。停止后不再刷新或取消宿主任务。

### VTLM-009 双内核长历史与阅读锚点

- 用例级别：L6
- 操作步骤：连续加载多于展示窗口容量的变高消息，记录总行数、窗口上限和最大挂载行数。跟随到底追加，向上翻阅，记录首个可见稳定键及相对滚动容器顶边的偏移。前插旧页，再追加尾行并改变锚点上方内容高度，布局稳定后复测。双向浏览至两端，再上翻并点击回到最新。
- 预期结果：挂载数不超过实现窗口上限且小于总数，两端可达。跟随到底时保持最新，上翻后不被拉回，前插和高度变化后原键与相对位置保持，记录实际像素偏移。回到最新后尾行可见，继续追加能跟底。

### VPRM-001 提交权限、共享队列与取消

- 用例级别：L5
- 操作步骤：对在线可写普通会话分别设空闲、运行且已排两条、已排三条、非运行但待审批或追问。提交正文，再清空草稿尝试停止运行。对只读、离线和归档分别重复提交和停止。
- 预期结果：空闲和运行未满时各发一次 session_prompt，仅含 sessionId、text、attachmentBlobIds。满队及待决阻塞保留草稿，不提交。运行无草稿停止只发 session_cancel 和 sessionId，队列数跟随摘要，不自行出队。无写权限、离线或归档均无写命令。

### VPRM-002 选择和手打引用

- 用例级别：L5
- 操作步骤：提供 a/index.ts、b/index.ts、已删文件、显式二进制文件及图片。查询并选择首项，单独提交引用。另提交含 @b/index.ts:L1-L5 和 @index.ts 的正文。挂起 A 的文件查询，切换到 B 后返回结果。
- 预期结果：候选排除已删及二进制文件。选择只替换对应查询，纯引用提交含完整相对路径。手打引用保留路径和行号，同名歧义保留原文。迟到的 A 列表不进入 B。

### VPRM-003 附件边界与租约清理

- 用例级别：L5
- 操作步骤：向指定节点选择 16 MiB 与多一字节的文件。对已上传附件分别移除、删除会话、释放窗口或确认发送成功后释放窗口。另挂起上传，切换会话或断开并重新连接后再返回。
- 预期结果：仅合规文件按原始字节上传至所属节点，超限有提示。有效连接上丢弃未发附件各尝试一次 blob_lease_release，已发送附件不释放。回执不串会话，旧连接上传不挂入新草稿，也不借新连接释放。

### VPRM-004 在途锁定、拒绝与未知结果

- 用例级别：L5
- 操作步骤：在同节点不同会话及跨节点同会话 ID 写入不同草稿。延迟带附件提交，重复发送并尝试移除，切页后分别返回成功、明确拒绝、结果不明。再模拟断开重连、旧成功迟到及撤权或删除。
- 预期结果：在途只提交一次且附件不变。成功只消费原稿并跟随原会话，拒绝保留文字和有效附件。未知结果提示核对，不自动重发、不重复提交或主动释放归属未明的租约。断开后仅重新授权并核对同一会话才恢复文字，附件需重选。旧回执不改变新状态，撤权与删除清除对应草稿。

### VPRM-005 候选输入、排队和停止

- 用例级别：L6
- 操作步骤：选择冷会话，聚焦键入，推送连续正文增量。分别模拟输入法组词回车、Shift/Ctrl/Meta 加回车，再以普通回车提交。推送运行摘要后输入并排队，模拟队满再次提交。测试有草稿、有选区和清空且无选区时的 Ctrl+C，另一次用按钮停止。
- 预期结果：流更新保持焦点和输入内容。仅一个主操作随状态切换，组词和组合键不提交，普通回车发送或排队各一次，满队保留原稿。仅运行且无草稿无选区时快捷停止，按钮停止同样各发一次取消。全程无预热、配置写入或转向命令。

### VPRM-006 候选引用、图片与窄窗安全

- 用例级别：L6
- 操作步骤：键入 @，按 Esc 收起并重新打开，选长路径后纯引用发送。选择文件并移除，粘贴合成图片后纯图片发送。注入含 HTML 标记与长连续字符的文件名或拒绝提示，检查节点、命令和元素边界。
- 预期结果：Esc 不提交。两次提交分别携带引用文本和图片 ID，移除只释放一次，成功图片无释放。标记不生成可执行元素，页面与输入区无水平溢出，主操作完整可达，无未处理页面错误。

### VGAT-001 点击时复核权限与待决目标

- 用例级别：L5
- 操作步骤：对本机所有者和远程客户端分别裁决审批、提交表单及尝试网页打开、确认、取消。更换为管理员、通知端和未知权限。保留旧点击回调，分别在切会话、离线、撤权、归档、投影缺口或恢复中、条目与待决聚合不符、换代后触发。
- 预期结果：仅在线可写且目标仍有效的 local_owner 和 remote_client 可操作普通卡，网页操作仅限 local_owner。合法请求准确绑定连接、根会话和待决标识，其余零派发。

### VGAT-002 重复提交与乱序回执

- 用例级别：L5
- 操作步骤：挂起审批和回答，连点并切走再返回，对另一根会话、另一连接和不同卡种复用同一标识。依次模拟成功后延迟终态、明确拒绝、结果不明和目标错配，错误含敏感哨兵。删除会话、连接重建或换代后重建同名卡，再释放旧回执。
- 预期结果：各目标独立，处理中和成功待投影时每项仅发一次。只有宿主终态更新计数与结果。拒绝不伪造成功，结果不明时锁定并提示重新读取，无自动重试。旧或错配回执不改变新卡，错误提示和日志无哨兵。

### VGAT-003 结构化答案与字节边界

- 用例级别：L5
- 操作步骤：构造两张含推荐单选和多选的多题卡，分别打开和关闭卡片级 allowCustomInput。分别取消最后一项，尝试缺题、纯空白、越权补充、仅有效补充，以及首尾去空白后 UTF-8 长度为 16384 和 16385 字节的混合中文输入。检查提交与跳过命令。
- 预期结果：推荐预选不计作手动确认。缺答、空白独答与超限无法提交，禁填卡不携带补充正文。允许自填时有效说明可独立作答，恰好上限通过。提交逐题保留原题与选项标识，卡片级 decision.customNote 仅一份，跳过仅发取消决定。

### VGAT-004 审批选项展开与明确取消

- 用例级别：L6
- 操作步骤：回放命令审批和子代理冒泡的补丁审批，混入超过四项的乱序标准选项、同名异标识及未知选项。切换会话后返回，展开全部并选择未知项，另一张点击取消本轮。分别回放终态。
- 预期结果：来源、工具、原文预览可辨，按 kind 排列且所有候选可达。接收、切换与展开零裁决。两次点击各发一条 approval_decide，分别携带精确原 optionId 和取消决定，终态只读。

### VGAT-005 多题交互、跳过与终态回看

- 用例级别：L6
- 操作步骤：用题号与前后翻页切换推荐单选及多选，取消最后一项再补答，填写允许的说明并提交。回放与本地草稿不同的 submittedAnswer，切换逐题与全部视图。另开一张未答完的卡跳过并回放取消。
- 预期结果：确认进度与推荐分离，切题保留选中状态且不发命令。仅提交和跳过各发一次 elicitation_respond。回看完整展示宿主题干、答案和说明，跳过明确标记，终态不可编辑，草稿不持久化。

### VGAT-006 本机网页授权与异常卡安全呈现

- 用例级别：L6
- 操作步骤：本机先查看脱敏 urlAuth，再点击打开、完成授权，另一张直接取消。切换远程客户端重放。加入空卡、模式冲突、未知模式和含 HTML 事件属性文本的诊断，检查 DOM、导航、新窗口及命令记录。
- 预期结果：无自动操作或前端直开网页。打开仅发 elicitation_open_url，仍待确认。完成和取消分别经 elicitation_respond 发 url_auth_completed 和 cancelled。远程仅有本机引导，无网页授权按钮。异常与诊断卡只读，无脚本执行、原始授权地址泄漏或裁决命令。

### VCFG-001 新建会话的候选隔离与默认值

- 用例级别：L6
- 操作步骤：两节点提供同标识但名单不同的自定义驱动，另含禁用驱动。用键盘选择非默认模型和高危权限，切换驱动再返回，取消后重开。分别不选、选声明默认项、只改一项、同时改两项后提交，逐次检查 session_create。另在提交前撤下所选候选。
- 预期结果：候选只来自当前节点启用的目标驱动，高危项有文字警示。切换驱动和重开均清空旧选择，取消不建会话。每次提交只建一次，未选及默认项省略，仅仍有效的显式非默认项传入对应标识。

### VCFG-002 运行配置的单项更新与异步隔离

- 用例级别：L6
- 操作步骤：回放观测值与声明默认值不同的会话，再回放空名单。在线可写、未归档且空闲时分别切换模型、高危权限及切回默认项。挂起更新，重复操作并尝试发送。分别模拟忙碌、离线、归档、撤权和切到另一会话，释放旧回执。另注入标识错配的成功回执和含敏感哨兵的失败回执。
- 预期结果：观测值只回显，空名单无虚构选项，高危权限有警示。每次有效变更只发一条 session_config_update，携带正确会话标识和单个变化字段，切回默认也显式传值。处理中无重复更新和消息发送，无权或不可写状态不派发。成功后刷新宿主摘要，错配不报成功，结果不明提示核对，旧回执不改变新会话，失败不自动重试，提示与日志不含哨兵。

### VCFG-003 推理强度仅随目标会话普通消息发送

- 用例级别：L6
- 操作步骤：在支持推理强度且名单非空的会话 A 选择非默认值，发送普通消息，再选回默认发送。重新选择后切到 B 发送。分别在选择后移除该档、清空名单或关闭支持标记，再发消息。检查各次 session_prompt 和配置命令。
- 预期结果：仅目标会话发送时仍受支持的显式非默认选择进入 effort。默认、未选、失效或不支持时该字段省略或为 null，B 不继承 A 的选择。无能力或名单为空时不提供可选强度，选择强度不触发 session_config_update。

### VSTG-001 节点内导航、断点与草稿保留

- 用例级别：L6
- 操作步骤：进入节点管理，提供运行中和待审批会话及另一节点的同名会话。按标题搜索、清空，再打开会话输入草稿。切换明、暗、石板主题，在宽窗拖动左右分隔条。依次调整至 1140、1139、809、808 和 390 像素宽，窄窗返回列表再进入原会话，打开协作抽屉，按 Esc 关闭并恢复宽窗。记录焦点与桥上连接次数。
- 预期结果：搜索仅匹配当前节点摘要，状态与摘要一致。三主题实际变色，宽窗五区依次排列，拖动分别改变列表和协作区宽度。低于 1140 时协作区转抽屉，低于 809 时列表与详情可互返。抽屉打开时背景不可操作，Esc 关闭后焦点回到入口。全程保留原草稿，未重建连接。

### VSTG-002 当前主时间线的只读协作投影

- 用例级别：L6
- 操作步骤：会话 A 的主历史含两份不同计划、截断的文件差异和历史子代理，打开各协作页，再追加和替换条目。单测记录索引读取键和订阅数。关闭后重开，切至空会话 B，投递 A 的迟到事件，再让当前会话换代并复用旧条目键。
- 预期结果：按主时间线顺序显示最近计划、文件差异预览与历史子代理索引，明确截断与缺失，空态无示例内容。普通增量只读变动键，无全量回读或额外工作区读取。关闭释放协作订阅，后台跟随正常，重开显示最新内容。切换和换代后不显示旧数据。

### VSTG-003 显式检查、纯文本与逐层还焦

- 用例级别：L6
- 操作步骤：准备含 HTML 标签和唯一哨兵的消息及缺少原始字段的消息。右键打开菜单后按 Esc，再分别用上下文菜单和键盘选择检查，核对协作区文本、元素、日志与存储。分别点击返回、按 Esc，并在来源条目卸载后再关闭一次。检查期间触发换代。
- 预期结果：取消菜单只关闭当前层并还焦，显式选择后才展示对应条目已投影的 JSON。标签按文本呈现，不生成对应元素、不执行脚本，缺失原始字段有提示，日志和持久化存储无哨兵。返回或 Esc 恢复来源焦点，来源卸载时聚焦当前详情。换代关闭旧检查。

### VFIL-001 按需读取、分段边界与过期回执

- 用例级别：L6
- 操作步骤：打开工作区文件页，筛选截断清单，分别加载含基线的内联文件和旁路文件。让新旧两侧内容不同，在分段处拆开中文字符，正文含 HTML 标签与唯一标记。测试每侧恰好 512 KiB、超出一字节、二进制、失败、路径穿越、重定向和错误分段范围。返回其他会话或路径的结果。延迟清单或正文，分别在切换文件、退出、切换节点、连接换代与撤权后释放，检查请求、界面和日志。
- 预期结果：仅在具备权限时按需请求当前会话，筛选结果准确，清单截断可见。按所属节点读取正确分段，限内两侧完整且无乱码。超限、二进制与读取失败有明确提示，非法路径、重定向、错误分段及错配回执均无法注入内容。失效读取中止或丢弃，迟到结果不覆盖新状态。标签仅作文本显示，日志和错误不含正文标记。

### VFIL-002 历史补丁隔离与只读导航

- 用例级别：L6
- 操作步骤：准备两个轮次及实时工作区的同路径不同内容，分别打开内联、旁路和缺失完整补丁的快照，变更实时数据并检查请求记录。进入实时审阅，在源码和 Split 间切换，用含两个变更块、长行及连续未改行的文件测试前后定位、折叠展开、换行与多处命中的页内搜索。切换文件，打开已删除文件并沿引导查看旧版。
- 预期结果：快照标明历史来源，仅展示所选条目的文件集和补丁内容，缺失时明确提示，不调用实时正文接口补齐。实时变动不改写快照。新旧行、变更块与搜索定位准确，折叠及换行可逆，切换文件不残留上个文件的命中。删除文件可从源码引导进入 Split 查看旧行，无写入入口。

### VFIL-003 新版选区、草稿归属与逐层还焦

- 用例级别：L6
- 操作步骤：保留已有草稿，在源码及 Split 新版点选第 5 行，按 Shift 反向扩选至第 2 行，再试选旧版删除行。分别复制、引用、带问题追问并点击草稿引用。尝试不安全路径、非正行号、归档会话及选中后切换会话或撤权。重新选行并打开搜索，连续按 Esc 检查焦点和当前层。
- 预期结果：仅新版可选，单行引用为 `@src/a.ts:L5`，反选得到 `@src/a.ts:L2-L5`。复制内容为新版第 2 至 5 行，草稿不变。引用和追问只向当前可编辑草稿追加规范引用及用户填写的问题，保留原文并聚焦输入框。非法、过期及只读操作不改草稿。点击引用定位实时工作区对应行。Esc 依次关闭搜索、清除选区、退出文件详情、关闭协作区，焦点回到来源。

### VAGT-001 历史分页、实时合并与迟到回执

- 用例级别：L6
- 操作步骤：从协作区依次选择历史子代理 A 和带可靠标识的实时委派 B，另投递缺标识的同名委派。记录根游标，加载更早页，先推送同键新版实时消息再回放旧页。分别返回根会话、子标识、代际或条目归属错配的页、含正文标记的错误及写入缺口。延迟请求，分别在退出详情、切换子代理、切换根会话或节点、重置换代和撤权后释放。
- 预期结果：只按当前根会话和可靠子标识按需读取，不凭名称串联。子页按序合并且不重复、不回退实时版本、不推进根游标。错配及过期结果无法写入当前详情，失败与缺口有明确提示，错误和日志不回显正文标记。浏览不新增独立子会话控制通道。

### VAGT-002 委派步进、四档密度与复制范围

- 用例级别：L6
- 操作步骤：让根会话与两个子代理各含唯一正文标记，目标子代理有未载入页。点击委派并用 `[`、`]` 前后切换。回放含标签的正文、连续已完成工具、运行中与失败工具、待决审批和提问、同轮多条回复。检查默认档，依次切换全展开、精简、专注，复制目标对话并核对剪贴板和桥调用。
- 预期结果：选中项、代理身份与状态一致，运行中提示随主回合统一取消，无独立停止入口。正文标签不会执行。默认显示全部，全展开保留过程，精简合并已完成步骤，专注隐藏中间活动并保留最终回复、待决事项、运行中及失败工具。复制仅含目标已载入正文，不混入根或其他代理内容，缺页时不宣称完整。

### VAGT-003 历史文件快照与逐层还焦

- 用例级别：L6
- 操作步骤：在 1280×800 与 390×600 下覆盖 daylight、obsidian、slate 三主题。为子代理两个条目和实时工作区准备同路径不同内容及各自独有文件。从子详情打开指定条目的文件变更，核对文件集与正文，选中新版行并打开搜索。逐次按 Esc，记录当前层和焦点。重新进入后用返回按钮复测。
- 预期结果：仅展示所选条目的历史文件和补丁，不以实时内容补齐。Esc 依次关闭搜索、清除选区、返回原子对话并聚焦文件触发控件，再返回子代理列表和会话。返回按钮也能恢复原子对话及触发焦点。各层控件可达，根窗口无水平溢出。

### VEXT-001 目录入口、分页与驱动切换

- 用例级别：L6
- 操作步骤：启动、刷新、切换节点并仅展开菜单。分别从活动目录更多和右键菜单进入浏览，提供禁用首项及两个启用驱动，第二个未声明列举、预览和恢复能力。加载含重复原生标识和已登记项的下一页，切换驱动并返回不支持错误。关闭、切换目录或重连后释放旧页。用离线、无读权限和仅通知节点复测。
- 预期结果：进入浏览前无 `external_sessions_list`。打开仅请求当前连接和目录的首个启用驱动，翻页沿用返回游标，追加时去重，从可接管列表过滤已登记项并单独展示已登记标识。切换只查询选中驱动，能力提示不阻断尝试，宿主不支持时可读提示且仍可切回。旧页不污染新列表，离线或未授权不发起查询。

### VEXT-002 只读预览、归属与附件回收

- 用例级别：L6
- 操作步骤：点击原生会话，返回含截断标志、脚本和事件属性标签的预览。检查常规列表、时间线和持久化状态。延迟另一预览，切换目标、退出或撤权后返回，另试目录、驱动或原生标识错配。分别移除附件、携附件退出、切换节点后完成旧上传。用 Esc 逐层退出并检查焦点。
- 预期结果：点击后浏览弹窗关闭，预览显示截断提示和字面文本，无标签执行。预览仅驻留独立内存，不改写常规会话，不派发建会话、预热或接管命令。旧结果与错配响应不能覆盖当前视图，未发送附件含迟到上传仅经原连接释放一次。Esc 每次退出一层并还焦。

### VEXT-003 显式登记、正文校验与主时间线跟随

- 用例级别：L6
- 操作步骤：只读与可写用户分别尝试空草稿登记、仅附件、附件加空白、补正文后发送。对照普通会话仅附件发送。尝试未声明图片支持的驱动、超限文件及显式选择推理强度。连击提交，分别返回成功、结果未知、成功后刷新失败。延迟回执期间切换节点或会话，另返回会话标识或代际错配的列表和首屏。
- 预期结果：只读无写请求。仅登记的 `external_session_prompt` 携带 `text: null`、空附件，不能借登记丢弃草稿。仅附件或附空白不接管、不代填，提示补正文，补充后仅发一次用户正文与所属附件标识，普通会话仍可只发附件。不支持的图片和超限文件被拒绝，未显式选择的配置不覆写。结果未知不重试、不提前释放已派发附件，刷新失败单独提示且不重复接管，错误不泄漏正文。两条路径成功后刷新列表，仅同节点、会话和代际匹配时进入主时间线、加载首屏并跟随，迟到回执不抢回焦点。

### VSYS-001 分组导航、授权与焦点恢复

- 用例级别：L6
- 操作步骤：以本机所有者打开设置并逐页切换，检查全局用量和桥接请求。在瘦身确认框连续分次按 Esc。以无会话读取权的本机管理员、远程客户端、仅通知节点复测。延迟运维响应，分别换页、换节点、断连重连或关闭设置后再返回。
- 预期结果：工作台含通用、外观、通知、快捷键，运行环境含节点连接、智能体驱动，远程接入含网关服务、信任设备，系统含存储空间、数据备份、运行诊断、关于。未接入项明示状态，全局用量明确不可用。打开设置不预热驱动。管理员可使用本机运维且不请求会话列表。远程隐藏本机管理入口，仅通知角色还隐藏存储。旧响应不回填，旧确认不能操作新节点。Esc 逐层关闭并还焦。

### VSYS-002 节点账单与冷态瘦身

- 用例级别：L6
- 操作步骤：为本机所有者、管理员与远程客户端提供数值可区分的账单，分别返回正常和软水位预警。打开确认后取消，再打开并连续提交。模拟释放成功、结果未知和成功后刷新失败。以仅通知角色尝试读取与瘦身。
- 预期结果：按当前节点回显数据库、WAL、空闲页、子代理占比和附件占用，远程不露物理路径。预警不自动清理。确认标明目标及仅折叠冷态过程、保留主对话和图像附件。取消零派发，确认只向所属连接发送一次 `storage_compact_cold`，成功呈现释放统计并刷新账单。未知不报成功，刷新失败单独提示，均不自动重试写操作。仅通知角色无存储请求。

### VSYS-003 脱敏诊断与备份指引

- 用例级别：L6
- 操作步骤：以本机所有者和管理员分别触发诊断，向报告及错误注入未知字段和合成敏感值。尝试空值、相对路径、波浪号、目录结尾和非法文件名，再提交含空格及单引号的合法绝对文件路径，分别模拟成功及未知结果。两类远程角色尝试诊断和备份。
- 预期结果：仅显示允许的系统和驱动探测信息，页面和错误不泄漏敏感值。非法路径零派发。合法提交按原路径调用一次 `host_backup_create`，成功按回执展示路径、身份指纹及按平台安全引用路径的只读 `auri backup restore --input` 指引。页面无恢复入口或恢复请求，未知不报成功、不自动重试。远程无诊断和备份入口或请求。

### VDRV-001 本机授权与按需读取

- 用例级别：L6
- 操作步骤：分别以本机所有者、管理员、远程客户端和仅通知角色打开设置，再尝试访问驱动页。提供同轨道不同来源的集成与可用目录。延迟列表响应，分别在离页、换节点、断连重连后释放旧响应。
- 预期结果：仅本机所有者和管理员进入驱动页时请求 `harness_config_list {}`。按宿主声明区分集成、声明式来源与可用目录，安装指引只读。远端无管理入口或管理请求。浏览不触发写入、重载、会话创建或预热。离页清除草稿，旧结果不回填。

### VDRV-002 目录添加、自定义参数与权限

- 用例级别：L6
- 操作步骤：从目录添加，再自定义添加含空格及独立参数的驱动。分别尝试混合大小写的 .cmd 和 .bat 路径、控制字符、无效 JSON、非字符串项，以及 64 与 65 项、单项 1024 与 1025 字节、名称 128 与 129 字节的 UTF-8 样本。编辑不同来源和轨道的记录，覆盖缺少可选字段、无权限枚举及高危权限，分别修改启用状态、程序和权限，核对请求及成功回读。
- 预期结果：目录添加的 `harness_config_update` 仅带 harnessId、enabled。自定义显式声明 `declarative_acp`，保留显示名、程序和参数数组顺序及空格。合法上限可提交，非法或超限输入提示且零派发。按来源和轨道显示适用字段，仅提供真实权限选项并提示高危风险，不按厂商推断。未改参数及观测默认不写回，成功后按宿主回读展示。

### VDRV-003 移除确认、显式重载与失败反馈

- 用例级别：L6
- 操作步骤：尝试移除内置、未授权、缺少可移除标记及明确可移除的非内置项。取消确认，再分别在确认前切换节点和正常确认时连续提交。手动连续触发环境重载。针对写操作模拟成功、回执身份不符、断连、结果未知及成功后列表刷新失败，在错误中注入合成路径与参数。
- 预期结果：禁止移除的记录、取消和过期确认均零派发。复核授权后仅向所属连接发送一次 `harness_config_remove {harnessId}`，显式重载仅发一次 `harness_reload_env {}`。核对连接和回执后刷新，不把错配或未知结果当成功。未知与刷新失败分别提示，刷新前阻止重复提交，不自动重试写操作。提示与日志无路径、参数或原始错误。

### VGWY-001 本机权限、开关确认与短期配对码

- 用例级别：L6
- 操作步骤：以本机所有者、管理员、远程客户端和仅通知角色访问网关与信任设备页。模拟已关闭、已开启及缺少指纹的状态，分别取消、换节点后确认和正常确认开关。开启后申请配对码并点击复制，推进时钟至过期，另测关闭网关、离页和断连时仍有有效码或签发回执迟到。
- 预期结果：仅本机所有者和管理员可管理，远端无入口、管理查询、订阅或写入。读取 `remote_status` 和 `host_status` 不自动开启。确认框列出监听地址、TLS 模式与分组指纹，开启前核对宿主身份，开启后以实际 TLS 指纹为准。信息不足、取消和旧确认零派发，有效确认仅发一次对应的 `remote_enable` 或 `remote_disable`。仅按需发送 `remote_pairing_code`，`ttlSeconds` 为 300。展示倒计时和网络可达性提示，仅显式复制写入完整合成码。过期、关闭、离页或断连立即清除并禁止复制，迟到结果不回填，持久化与日志无原文。

### VGWY-002 待审刷新、角色限制与裁决回执

- 用例级别：L6
- 操作步骤：延迟 `pairing_requests_list` 跨过刷新周期。对 client 分别保留原角色、降至 notifier，对 notifier 尝试提级再按原角色批准，另测拒绝。确认期间模拟设备、指纹或角色变化、请求过期、未知角色和连续提交。返回匹配、错配回执或提交后断连，再离页。
- 预期结果：仅活动管理页刷新，同一时刻最多一次待审查询。核对请求标识、设备、期限、角色和分段的 64 位公钥指纹，批准仅通知角色前突出受限警示。提级、过期、未知及目标变化均零派发。每次有效裁决仅发一次 `pairing_request_decide`，携带所属 requestId、approve，仅批准时传入所选 grantedRole，拒绝时省略。回执匹配后刷新，错配不报成功，断连未确认时提示结果不明，不自动重试写入。离页停止轮询。

### VGWY-003 设备推送、绑定脱敏与分级撤销

- 用例级别：L6
- 操作步骤：挂起 `device_list`，先推送较新的 `paired_devices` 再释放旧查询。提供已绑定和未绑定 client、绑定多个目标的 notifier，注入合成公钥、路由标识与令牌，检查页面文本和属性。分别取消和确认两类撤销，确认前另测设备消失、角色或认证代次变化。模拟成功、断连与离页，再投递旧推送。
- 预期结果：旧查询不能覆盖新推送。显示角色、分组指纹、客户端绑定状态和通知设备绑定数，页面及错误反馈无原始 HPKE 公钥、完整路由标识或令牌。确认框按角色说明影响，撤销 notifier 提示关联客户端绑定受影响。取消或目标失效零派发，复核通过仅发一次 `device_revoke {deviceId}`，成功刷新设备和关联绑定。失联未确认时提示结果不明，不自动重发。断连或离页释放订阅与计时器，旧推送不污染新页面。

### VNOD-001 角色入口、粘贴校验与脱敏

- 用例级别：L6
- 操作步骤：分别选中本机、远程客户端和仅通知节点。粘贴格式损坏、地址非法、节点或令牌缺失、指纹异常、已过期和指向本机的码。再粘贴有效 v1 码，核对预览，分别取消或等到过期再提交。检查页面文本、表单值、属性、持久化和日志。
- 预期结果：本机和远程客户端可管理当前桌面节点，仅通知端无入口。无效码和自连显示明确原因，有效码展示节点标识、地址和每四位分组的公钥指纹。未确认、取消和提交时已过期均不调用 `desktop_submit_pairing`。原码和令牌均不出现在上述检查范围。

### VNOD-002 单次提交、串行待审与批准归属

- 用例级别：L6
- 操作步骤：分别带备注和不带备注确认，连续提交，关闭并重新打开设置。将轮询挂起跨过刷新周期，依次模拟待审后批准、拒绝、过期、超时、提交失联和标识错配，错误中夹带合成令牌。另测窗口释放后回执迟到。
- 预期结果：每次有效确认仅调用一次 `desktop_submit_pairing`，携带原码和可选备注。窗口内只保留一个待审操作，关闭设置不丢失进度。仅以返回的 pairingSessionId 串行调用 `desktop_poll_pairing`，核对会话、请求和目标节点。匹配批准后仅按宿主快照更新侧栏在线状态及权限。拒绝、过期、结果未知及错配可区分，不误报成功、不泄漏原始错误或自动重发写入。终态、期限到达或窗口释放后停止轮询，迟到结果无效。

### VNOD-003 已保存节点操作、旧事件隔离与恢复探活

- 用例级别：L6
- 操作步骤：提供本机和两个已保存远程项，断开后重连其中一个，交错投递旧代次回执和事件。模拟网络、证书、认证失败和其他错误。移除时分别取消、确认前使目标失效、正常确认，之后推送旧快照再重新配对。密集触发上线、聚焦、恢复可见，跨过节流期再触发，释放窗口后重复。
- 预期结果：仅对有效远程项按 nodeId 调用 `desktop_disconnect_remote_node`、`desktop_connect_remote_node` 或 `desktop_remove_remote_node`。移除须二次确认并说明只删除桌面记录、不会撤销对端信任，取消和失效零派发。错误分类明确。断连清除旧会话投影，旧事件不能覆盖新连接、恢复已删除项或影响其他节点，重新配对按批准快照接纳。每个节流期内窗口至多调用一次 `desktop_probe_remote_connections`，下期可再次触发，不探测模型。释放后监听与计时器均停止。

### VWIN-001 关窗摘要、取消、确认重试与监听释放

- 用例级别：L6
- 操作步骤：打开设置，重复注入 `auriga://close-guard-active`，分别提供运行中两项、待审一项和异常摘要。按 Esc、点击取消，再次触发后连续确认。挂起确认回执，模拟失败后重试。分别在监听注册完成前后卸载窗口组件，再投递事件。
- 预期结果：设置上方只出现一个确认框，准确显示运行和待审计数，异常摘要保守提醒。Esc 仅退一层，取消保留窗口，两者均无关窗请求。确认期间仅调用一次 `desktop_confirm_close_window`，失败提示不回显原始错误，重试可再次派发。始终不发停机请求。窗口仅有一个关窗监听，卸载及迟到注册均释放，后续事件无效。

### VWIN-002 失联后显式恢复、授权切换与旧响应隔离

- 用例级别：L6
- 操作步骤：本机所有者与远程节点同时在线时注入 `auriga://host-disconnected`。观察断连态，再点击“重新连接宿主”。依次模拟失败后重试、重连中再次断开后旧握手成功、非法远程授权、本机标识与已有远程冲突。分别以所有者和管理员成功恢复，交错投递旧状态、会话摘要与远程增量。
- 预期结果：失联明确提示并清除旧本机状态和订阅，仅显式操作才调用 `desktop_reconnect_host`。失败可重试，过期或非法握手不能恢复在线，冲突不得覆盖远程节点。仅按当前有效握手恢复本机身份及 `host_status` 订阅。所有者恢复 `sessions_summary` 订阅和摘要查询，管理员无会话读取且看不到旧投影。旧回执不能污染新连接，其他远程节点持续更新。

### VWIN-003 按当前节点权限确认停机与识别受理状态

- 用例级别：L6
- 操作步骤：以本机所有者、管理员、远程客户端和仅通知端分别进入设置的节点连接页。核对状态和目标，先取消停机，再于确认前切换节点、撤销授权或替换连接。有效确认时连续点击，先模拟拒绝，再模拟受理并延迟投递实际断连事件。
- 预期结果：仅当前本机 `local_owner` 或 `local_admin` 可见停机入口。确认框说明目标与影响，取消、目标变化、授权失效或连接换代均零派发。有效确认仅向对应本机连接发送一次 `host_shutdown`。拒绝不误报成功，受理时不宣称已离线，断连事件到达后才显示断开。全程不强杀、不关窗、不自动重连。

### VAPP-001 两处切换主题与窗口隔离

- 用例级别：L6
- 操作步骤：打开两个相同启动条件的窗口。在一处经设置外观页和工作台按钮分别切换 Obsidian、Slate、Daylight，用键盘退出并重开设置，切换节点和授权角色。对照另一窗口及重新加载后的启动状态。
- 预期结果：外观页明确说明主题仅当前窗口生效。两处选中态与根节点 `data-theme`、计算样式 `color-scheme` 一致，弹窗同步配色。退出设置后焦点返回触发处。切换节点和角色保留主题，受限角色不新增业务权限。另一窗口保持原样，重新加载沿用启动外观。主题切换不读写主题偏好或请求宿主保存。

### VAPP-002 阅读宽度、草稿和窄窗恢复

- 用例级别：L6
- 操作步骤：在主会话载入长消息并输入多行草稿。清空测试偏好后重新加载，检查默认列宽，依次选取 720、920、780 像素，每次测量主消息列与输入区的宽度，再缩至 390×600 并恢复原宽，重开设置核对选中项。最后选 920，缩窄后在同源新窗口核对恢复值。
- 预期结果：默认上限为 780 像素。空间充足时两列均按所选上限显示，窄窗随可用空间收缩，恢复后重新达到原上限。缩放与切换期间选择和草稿始终保留，切换宽度不重建输入框。新窗口恢复 920，未持久化草稿。

### VAPP-003 主子密度、待决定位与阅读锚点

- 用例级别：L6
- 操作步骤：注入超过一个显示窗口的历史，包含连续只读工具、思考、运行及失败工具、错误提示、待审、待答和带待决的子代理。记录可见消息键，离开底部切换四档，加载更早历史并定位待决项。打开子代理核对初始密度，再局部切换并返回主会话。对照原始条目、权限和订阅。
- 预期结果：默认标准合并连续只读工具，全展开逐项展示，精简汇总连续已完成步骤，专注隐藏普通中间过程，仍可查看运行、失败、错误及所有待决入口。折叠和前插历史后按稳定消息键定位准确，保留仍可见的阅读锚点。主子共用规则，子代理初始继承窗口选择，局部调整不改主会话，子代理待决只读。主会话保持有限窗口和分页，密度切换不改原始投影、授权或订阅。

### VCMD-001 键盘选择、互斥与取消

- 用例级别：L6
- 操作步骤：让主会话保持运行，输入多行草稿并唤起 @ 候选。分别用快捷键 Ctrl+K、⌘K 和顶栏按钮打开面板，输入无匹配词后按 Enter，再改用有多个结果的词，按上下键和 Enter。重开后按 Esc。已有设置弹窗及输入法合成期间分别尝试快捷键。切到摘要只读和仅通知角色重试。
- 预期结果：打开后搜索框获焦，@ 候选关闭。无匹配时不执行，方向键移动高亮，Enter 只执行当前项一次。Esc 仅关闭顶层并还焦触发处，草稿和运行状态保留，无发送或停止调用。已有弹窗和合成输入不被抢占。受限角色无会话命令入口，快捷键不触发目录读取。

### VCMD-002 跨筛选查找与迟到应答

- 用例级别：L6
- 操作步骤：给两节点配置同名会话，当前节点包含活动、归档及两份清单重复的会话。按标题、目录和 gitBranch 分别检索，从活动切至归档，再切回活动。让归档读取失败，随后延迟读取，在关闭重开或切换节点后才返回旧清单。另在确认前撤销目标有效性。
- 预期结果：命令中心仅打开时按需读取，重复目标以活动为准。有效选择同步切换当前节点筛选和会话，不修改归档、不停止原回合。失败明确提示且活动目标仍可用。旧响应不能污染新面板或其他节点，失效目标不触发跳转。

### VCMD-003 文件定位与窗口命令

- 用例级别：L6
- 操作步骤：为当前主会话注入普通、已删、二进制文件及绝对路径、上级越界路径。搜索并打开可用文件，模拟清单截断、失败和切会话后迟到的清单。按不同权限搜索设置分组，切换主题、过程密度并对照另一窗口，再打开新建表单取消，切换协作区。
- 预期结果：普通文本进入源码，已删文本进入 Split。二进制与非法路径不可选、无读取，旧会话结果不生效，清单异常有提示且其他命令仍可用。设置只显示并直达获准分组。主题和密度与当前窗口既有控件同步，不改另一窗口或长期偏好。新建仅打开表单，无创建调用，协作区与原入口行为一致。

### VREV-001 双入口与派发前复核

- 用例级别：L6
- 操作步骤：在在线可写、未归档的空闲普通会话中分别从文件页与命令中心打开审查。固定驱动名称切换 supportsReview，再分别模拟无写权限、离线、归档及外部预览。恢复权限后依次注入运行、排队、待审批和待追问状态。另在表单已打开时改变忙闲、授权或当前会话，再尝试确认。
- 预期结果：仅声明支持且符合权限和会话条件时显示双入口。忙碌时入口禁用并说明相应原因，其他不符合条件时隐藏。派发前条件或归属失效均无审查调用。

### VREV-002 四种目标、取消和草稿保护

- 用例级别：L6
- 操作步骤：预置多行草稿和附件，从两入口打开表单，逐层按 Esc 检查焦点。重开后分别尝试空白分支、提交哈希和指令，再分轮提交未提交变更、基准分支、指定提交和自定义指令。输入值带首尾空白，自定义指令含多行缩进和末尾换行，提交标题分别留空和填写。等待回执时重复确认。
- 预期结果：Esc 仅关闭顶层并还焦，取消和空白必填项不派发，校验失败有提示。每次有效确认仅发送一次 `session_review`，参数仅含 `sessionId` 和 `target`。按类型分别为仅含类型的 `uncommittedChanges`、带 branch 的 `baseBranch`、带 sha 的 `commit`、带 instructions 的 `custom`，branch、sha、title 去首尾空白，非空提交标题才附 title。custom.instructions 仅用 trim 判空，有效指令保留原文缩进、首尾空白和换行。草稿与附件保留，无普通消息调用。

### VREV-003 审查跟随、拒绝和迟到回执

- 用例级别：L6
- 操作步骤：在会话 A 预置普通草稿和附件后提交审查，返回匹配会话和代际且有有效 runId 的确认，依次推送文本增量和文件差异。保持同一连接，分轮模拟拒绝、会话或代际不符及无效运行标识，错误中带合成指令标记。另在回执前分别断线并通过新连接重开 A、切至会话 B 或另一节点的同标识会话，再放行旧回执和事件。
- 预期结果：有效确认后 A 的时间线持续显示审查文本和结构化文件变更。无效回执不能启动跟随，拒绝与结果未知有明确提示，错误不回显标记，无自动重发。同一连接内拒绝或收到错误回执时保留普通草稿和附件。断线换连接后保留草稿文本和审查结果未知状态，旧连接的附件不可复用，需重新选择。旧响应和事件不改变新会话的时间线、忙闲、提示或草稿。

### VFRK-001 派生入口、能力复核与新会话归属

- 用例级别：L6
- 操作步骤：在在线可写的普通会话 A 预置历史和草稿，从会话操作、命令中心及已完成主助手消息进入派生，对照未完成消息。分别切换源会话 `supportsFork` 和目标驱动，另测离线、只读、归档和外部预览。开窗后分轮撤权、禁用驱动、改变能力或切换节点再确认。有效提交时重复确认，模拟成功、拒绝、错误源标识、新旧标识相同、列表缺失目标或代际不符，再让旧连接回执迟到。
- 预期结果：仅符合条件的普通会话可派生，消息入口仅对支持派生的已完成主助手消息出现，明确派生当前会话，不传消息截断点。失效或执行模式改变时不能沿用旧确认。仅同驱动且支持时发送一次指向 A 的 `session_fork`，否则事先说明不继承历史，确认后仅向所选驱动发送一次 `session_create`。拒绝或未知结果不自动重试或降级。原生回执须匹配 A，仅在同一连接刷新可见独立目标且代际匹配后进入，过期回执不抢占新视图，返回 A 后历史和草稿保留。

### VFRK-002 目录预填、分支校验与零隐式覆写

- 用例级别：L6
- 操作步骤：从已有目录打开新建，检查默认值并提交一次普通新建。再分别启用工作树、执行原生派生和空白派生。依次输入空白新分支、含 `..` 的非法分支、与基准同名及同目录已知分支，按目标平台检查大小写。用另一目录的同名分支作对照，分别留空基准或指定 `main`，填写合法新分支后检查请求，模拟宿主拒绝冲突。
- 预期结果：新建预填对应目录，默认不启用工作树。两条派生路径均锁定来源节点和目录，强制 `useWorktree: true`。无效或已知冲突输入有提示且不派发，其他目录不误拦。合法请求携带 `newBranch`，空基准沿用当前分支，指定时传 `baseBranch`，未改模型、权限等配置不覆写。宿主拒绝时不进入虚构会话，不重发。

### VFRK-003 清理选择重置与目标复核

- 用例级别：L6
- 操作步骤：对受管且未清理的工作树分别打开归档和彻底删除确认框，勾选后取消再重开，分轮按默认和勾选状态确认。另测恢复、普通目录和已清理工作树。勾选后分别模拟路径变化、目标消失或撤权再提交。返回仅确认会话操作的回执。
- 预期结果：仅归档或彻底删除符合条件的工作树时可选清理，展示目标、路径及不可逆风险，每次默认关闭。取消或目标失效无请求。仅主动勾选并确认才向匹配会话的 `session_archive` 或 `session_delete_hard` 传 `cleanupWorktree: true`，恢复永不请求清理。界面不从会话操作成功推断磁盘清理成功。

### VSBR-001 同名目录消歧、折叠搜索与原路径操作

- 用例级别：L6
- 操作步骤：同节点注入 `C:\work\app`、`D:\work\app`、`\\server\share\app`、`/a/sub/app`、`/b/sub/app`，分别准备恰好三条和四条会话。展开第四条、收起、置顶和取消置顶，单独折叠再全部收合。搜索第四条标题，改为无匹配再清空。从消歧后的目录打开新建并取消，再进入外部浏览。
- 预期结果：目录名能区分盘符、共享路径和深层父目录。四条默认只显示前三条，展开可见全部，三条无需展开。置顶目录排在普通目录前，取消后恢复普通排序。搜索可见全部命中项，清空后保留原折叠状态。新建预填和浏览目标均为原始完整路径，取消不创建会话。

### VSBR-002 优先级分组、筛选与当前会话保持

- 用例级别：L6
- 操作步骤：注入待审批、运行、已完成摘要及有效待回答投影，组合待回答与运行、运行与待审批，并对照未加载历史的会话。切换优先级视图，逐项检查全部、待介入、运行和已完成。选中运行中的 A，保留另一运行项 B，将 A 更新为完成，再显式切换到待介入。
- 预期结果：状态按已知待回答、运行、待审批、已完成依次判定，待回答与待审批归入待介入。优先级视图依次列出待介入、运行和已完成，显示节点、目录及驱动。筛选仅展示匹配项，唯一例外是状态更新后不再匹配的当前选中行。不为推断状态补拉历史。A 完成后保留其选中行并显示新状态，当前内容仍属于 A，不自动切到 B，显式改筛选后选中符合新条件的会话。

### VSBR-003 普通视图恢复、节点与授权隔离

- 用例级别：L6
- 操作步骤：在两个获准节点放入相同目录。宽窄窗口分别在首节点置顶并折叠，切换节点后返回，在树与优先级视图分别进入归档再返回。设置冲突筛选和搜索，通过命令中心跳转普通及归档目标。分别从两种普通视图进入归档后重载，再另开同源窗口并对照仅通知角色，检查模拟桥调用和浏览器存储。
- 预期结果：切换归档不覆盖普通视图选择，同路径目录状态不跨节点。命令跳转后目标在正确视图可见且被选中。仅通知角色无会话管理或命令跳转入口。重载和新窗口恢复最后选择的普通视图，归档、置顶、折叠、展开、搜索和筛选均未保存，不额外探测驱动。

### VFLD-001 跨平台目录导航和路径回填

- 用例级别：L6
- 操作步骤：在可写本机和远程新建会话中填入标题及不可达路径，打开浏览，模拟读取失败后返回主目录。分别用 `C:\work\app`、`\\server\share\work`、`/home/dev/app` 核对面包屑，切换盘符，进入子目录、返回上级并点击祖先。过滤到 Git 项、无匹配再清空，分别选中子项和当前目录。
- 预期结果：`host_list_directories` 发往所选节点，不可达时可回退。盘符根、共享根和 POSIX 根保持完整，父级、主目录、盘符和 Git 标识符合桥返回值。清空过滤恢复列表。两种选择均只回填对应完整路径，标题保留，路径仍可手输，不创建目录或会话。

### VFLD-002 创建单层目录与失败恢复

- 用例级别：L6
- 操作步骤：在本机和远程打开新建条。单测覆盖空白、`.`、`..`、两种路径分隔符、控制字符、非法符号、尾随点或空格和保留设备名。界面提交非法名，再用合法名称连续确认，延迟回执。分别模拟重名、拒写、创建成功但刷新失败，错误附带敏感标记。另在成功刷新后分别直接选中和进入再选择当前目录。
- 预期结果：非法名或未确认时无写入。每次有效确认只向当前节点发送一条 `host_create_directory`，参数为当前父目录和单段名称，等待中重复确认无效。错误显示固定中文提示，不含敏感标记，允许修正重试。成功刷新当前列表可见新目录，两种操作均回填新路径。刷新失败不自动重发创建。

### VFLD-003 嵌套退出、过期回执和权限隔离

- 用例级别：L6
- 操作步骤：宽窄窗口分别从新建会话打开目录浏览和新建条，连续逐次按 Esc 并检查焦点。延迟读取，关闭重开并先返回新结果再返回旧结果。延迟创建，关闭后切至另一节点再返回旧回执。另在浏览中撤销写授权，并以仅通知角色尝试进入。
- 预期结果：每次只退出一层，依次还焦新建文件夹、浏览文件夹和新建会话入口。前两次保留外层表单，取消输入无写入。迟到回执不覆盖新列表、不回填路径、不在新节点触发刷新或错误。失权后弹窗卸载，仅通知角色无入口且无目录读写命令。

### VMSG-001 原文复制和消息底栏

- 用例级别：L6
- 操作步骤：注入含换行、Markdown 和敏感标记的用户输入、已完成与流式助手消息，对比有无时间、模型和用量的记录。用悬停、键盘聚焦和触屏查看底栏。分别复制用户和已完成助手正文，模拟写入成功及含敏感标记的拒绝。
- 预期结果：桌面悬停或聚焦显示操作，触屏常显。仅显式复制时写入对应原文，不带渲染标签或底栏信息。流式助手无已完成消息操作。成功与失败反馈可区分，提示和日志不泄露正文或异常详情。时间按本地 `MM-DD HH:mm` 显示，助手显示可用模型，缺失信息省略，不推算耗时或常驻展示用量。

### VMSG-002 编辑资格与确认前复核

- 用例级别：L6
- 操作步骤：在支持回退的可写主会话编辑已派发输入，修改后进入确认并取消。对照未支持回退、只读、归档、子会话、外部预览、已取消未派发和无有效轮次。分别模拟运行、排队、审批、待回答、历史不完整及请求中，在确认前变更原消息、代际或撤销权限。
- 预期结果：只有符合资格的用户消息开放编辑，编辑时回填原文。确认明确说明从本轮起裁剪本轮及后续对话、磁盘文件不变、只重发新正文。取消、忙碌、数据不完整或目标失效时均无回退和发送命令，撤权后不可继续操作。

### VMSG-003 回退与重发顺序、失败恢复及迟到回执

- 用例级别：L6
- 操作步骤：预存独立草稿、引用和待发附件，编辑带历史附件的第 N 轮并连续确认，延迟回退和重读。分别返回成功、拒绝、结果不明及会话、轮次、磁盘标志或代际错配。再模拟重读失败、换代不一致、重新忙碌、重发拒绝或结果不明。等待期间切换会话、切至另一节点同名标识会话或重连，再放行旧回执。对比显式选定的推理强度仍有效、失效和未选三种情况。
- 预期结果：仅向原节点发送一次 `session_revert`，参数仅含原 `sessionId` 和 `beforeTurnIndex = N`。回执会话匹配、`revertedToTurnIndex = N`、`filesystemUnchanged = true` 且返回新代际后重读摘要、主历史及子会话索引。仅原连接和选择仍有效、新代际一致且空闲时向原会话发一次 `session_prompt`，只含新正文和仍有效的显式选项，不复用历史附件，不消耗草稿、引用或待发附件。回退或重读未核实不得发送。失败或结果不明时在有效原上下文保留编辑文本供核对，不报成功、不自动重试。迟到回执不在新上下文触发写入或覆盖内容。

### VSET-001 新建工作树按窗口、节点和登记身份隔离

- 用例级别：L6
- 操作步骤：核对初始新建表单，在通用页开启工作树预选，重开新建，分别留空分支、输入非法分支、取消表单、本次取消勾选后提交、填写合法分支后确认。对比派生和归档清理选项。切换节点、替换同一远程节点的登记身份、另开窗口及重载页面。
- 预期结果：初始关闭，仅显式开启后本窗口同节点同登记身份的后续新建表单预选。修改偏好不写宿主或持久存储，不触发探测。无效或取消不创建。本次取消勾选不影响下次，普通新建省略工作树参数。合法确认只向目标节点发送一次带 `useWorktree: true` 和对应 `newBranch` 的 `session_create`，未改配置保持省略。派生仍强制独立工作树，清理仍默认关闭。其他节点、登记身份、新窗口和重载后均不继承。

### VSET-002 快捷键权限、面板切换与返回

- 用例级别：L6
- 操作步骤：对照可读会话与仅通知角色的快捷键列表。在可读会话写草稿，用 Ctrl 和 Meta 分别配合 B、J 往返切换。折叠后离开会话，再检查窄窗返回列表。打开设置弹窗、模拟组合输入和重复按键时分别重试。
- 预期结果：列表仅含对应权限下已实现的操作，仅通知角色无法通过快捷键进入会话。宽窗 B 组合键切换停靠会话栏，J 组合键切换协作区，当前会话和草稿保留，离开及窄窗均可返回列表。弹窗内、组合输入中或重复按键不切换面板。

### VSET-003 未接入能力说明与版本复制边界

- 用例级别：L6
- 操作步骤：分别用本机和仅通知角色查看通用、通知和关于。注入已知宿主版本及缺失版本，核对前端包清单和项目许可。为节点、路径及异常消息放入不同的合成敏感标记，先只浏览，再显式复制，模拟剪贴板成功与拒绝。
- 预期结果：说明全局用量、防休眠、桌面通知、系统权限及免打扰不可用，不从历史推算、不请求系统授权。仅通知角色无会话入口。前端版本及许可与项目一致，宿主版本按来源展示，缺失明确标示未提供。浏览不写剪贴板，每次复制只写一份版本与许可摘要，无节点身份、路径或异常详情。成功和失败提示可区分，提示和日志不泄漏敏感标记。

### VCTX-001 临时上下文与发送失败后的输入保护

- 用例级别：L6
- 操作步骤：打开新建并取消。让同工具另一会话支持恢复，当前会话的 `supportsNativeResume` 依次缺失、为假和为真。在可写会话输入正文并直接发送，分别注入明确结束、暂时失败、夹带合成敏感标记的异常和结果不明。切换节点后送达旧回执，再返回原会话检查草稿与调用记录。
- 预期结果：新建前说明临时上下文回收或退出后可能需要新建，历史仍可查看。仅当前明确为真时说明支持恢复，不保证成功。缺失或为假提示未知与风险，仍可发送。明确结束引导手动新建，暂时失败允许主动重试，未知错误仅给通用提示，页面与日志无敏感标记。结果不明提示先核对历史。原草稿和有效引用保留，其他会话不受影响，无自动重发、新建或额外探测。

### VCTX-002 静默提醒消退与手动中断

- 用例级别：L6
- 操作步骤：运行中保留未提交输入，先给另一会话推送 `idleWarning`，再给当前会话推送，分别清零和结束回合但保留旧警告。再次运行并告警，核对撤权时的操作，再在可写会话手动中断，回执到达前重复操作。
- 预期结果：仅当前运行会话有警告时显示软提示，清零或结束立即消退。提示本身和撤权后操作均不触发中断。手动中断只向当前授权目标发出一次请求，保留原输入。

### VCTX-003 工作区详情、派生与四档展示

- 用例级别：L6
- 操作步骤：在宽窄窗口打开顶栏详情，核对长路径、分支、工作树和模型。按 Esc，重新打开后切换至部分字段缺失的会话。逐档切换展示模式。对比具备派生能力与无权限的会话，从可用入口打开派生表单后取消。
- 预期结果：详情与当前摘要一致，缺失字段不猜测，切换后关闭旧详情。Esc 仅关闭当前弹层并还焦顶栏触发器。四档均可选且作用于画布，窄窗控件可达。派生仅对授权目标可用，表单来源正确，取消不发起派生。

### VCTX-004 取消排队后安全回填正文

- 用例级别：L6
- 操作步骤：在可写主会话空输入区重新编辑含多行正文和原附件记录的 `cancelled_queued` 消息。分别在已有文字、仅有附件、忙碌、只读、子会话及切换节点后尝试同一动作，对照仍在排队的消息。
- 预期结果：仅原可写主会话空闲且输入为空时原样回填已取消排队的正文并聚焦，不重建原附件。其他条件下无法借此改写输入或覆盖附件。历史保持原状，桥上没有自动发送或回退请求。

### VREF-001 前置引用识别与历史原文保护

- 用例级别：L6
- 操作步骤：用单测与模拟历史分别输入以 `[引用工作区文件: @src/a.ts:L8-L3, @src/a.ts:L3-L8]` 和 `@src/b.ts @src/a.ts:L4` 开头的多行正文。对照普通用户名、正文中途的引用、路径穿越、绝对路径、外部协议、控制符、零行号及超长歧义前缀。在已就绪主会话、归档、外部预览、只读子会话及助手消息中检查展示和桥调用。
- 预期结果：仅已就绪主会话的普通用户消息为有效前缀提供按钮。首例只有一个第 3 至 8 行按钮，次例分别提供整文件和第 4 行按钮。原文含前缀、换行与重复项完整保留。无效内容保持文本，不产生文件按钮或外链。显示历史不触发工作区清单或文件读取。

### VREF-002 实时文件定位、切换隔离与逐层返回

- 用例级别：L6
- 操作步骤：保留未发草稿，令实时文件、历史快照与其他目录同名文件内容不同。点击用户消息区间引用，核对请求、来源和新版行号，打开搜索后逐次按 Esc。分别模拟清单仅含同名异路径、读取失败和行号超出文件范围。延迟清单或文件回执，切换到另一节点同名会话后再释放旧回执，检查两处草稿和焦点。
- 预期结果：仅在显式点击后对当前授权主会话按实时清单精确匹配并读取目标，展示当前工作区来源，高亮新版闭区间并滚动可见。Esc 依次关闭搜索、清除选区、退出详情与协作区，恢复触发按钮或可用后备焦点。无精确匹配时不读文件，各类不可用均有明确提示，不误选其他行或文件。旧清单不触发跨会话读取，迟到结果不覆盖新视图或抢焦。草稿保持原样，无自动发送。

### VTOOL-001 主子工具卡的摘要、分组与展开

- 用例级别：L6
- 操作步骤：在主时间线和只读子时间线放入连续只读调用和独立工具调用，覆盖运行中、完成和失败。输出含超长行、多行、末尾标记、带事件属性的 HTML 和重复或畸形资源标识。切换四档密度，打开只读组，展开再收起工具原文，检查页面节点及桥调用。
- 预期结果：各档保持既有可见性与只读分组，组内各卡可区分名称、状态和有界摘要。展开可核对完整换行与末尾标记，收起恢复摘要。恶意内容只显示为文本，无注入节点或执行。每张卡仅为本条正文的合法资源提供去重入口。浏览、切换密度和展开内联正文均不读取旁路资源或执行工具。

### VTOOL-002 按字节续读与跨会话隔离

- 用例级别：L6
- 操作步骤：在主子卡分别点击资源及继续读取，核对请求。单测和模拟桥组合覆盖短文本完整响应、分段边界拆开中文字符、恰好及超过 256 KiB 的资源。依次模拟错位、总长变化、长度不符、续段返回完整响应、超大单段、非法 UTF-8 和含敏感标记的异常，再重试。延迟回执期间切换至另一节点同名会话、替换时间线或卸载子卡，随后释放旧响应。
- 预期结果：每次点击只向当前授权节点请求归属匹配的资源，从零起连续读取，每段最多 65536 字节。首段可接受有界完整文本，合法分段无乱码、遗漏或重复。未读完时提示可续读，恰好读完不报截断，超过 262144 字节时停读并明确提示上限。异常段不追加，错误不含敏感标记，可从零重试。上下文失效后旧请求不再续读，迟到结果不污染新卡。

### VCARD-001 主子清单进度与协作区任务页

- 用例级别：L6
- 操作步骤：依次载入两张主清单和一张不同进度的子清单。最新主清单含已完成、进行中、待处理各一项。展开各卡并查看任务页，更新最新主清单为全部完成，再替换为空清单。切换到无清单会话，检查可操作控件及桥调用。
- 预期结果：每张卡独立显示本条进度和中文状态，只有 `completed` 计入完成数。任务页跟随最新主清单从 1/3 更新到 3/3，不混入子清单或旧项。空清单不显示全部完成，无清单时不残留旧内容。无勾选、任务执行或写入请求。

### VCARD-002 从主子变更卡精确定位历史文件

- 用例级别：L6
- 操作步骤：在主时间线不同条目及子时间线放入同路径、内容不同的补丁，一条含多个文件。预览覆盖文件头、上下文、两增一删、截断和缺失。保留草稿，展开卡片并选择非首文件，核对快照和桥请求。分别从主卡和子卡进入，按 Esc 返回。覆盖来源卸载、索引替换和切换会话后才返回的旁路补丁。
- 预期结果：统计只计预览正文的 +2、−1，排除文件头与上下文，截断或缺失有明确提示。按当前条目和文件下标打开只读快照，仅使用该条目的预览或对应旁路补丁，无实时工作区读取。旧目标失效后不匹配其他同名文件，迟到内容不回填。直接进入时 Esc 返回来源，子卡进入时先退回子详情，焦点回到触发器或可用后备位置，草稿不变。

### VCARD-003 折叠委派待办与只读来源跳转

- 用例级别：L6
- 操作步骤：构造运行中的子代理及其下级，分别注入待审和待答各一条，另设同名兄弟代理。查看折叠委派，依次从主画布委派、审批和提问打开来源并按 Esc 返回。模拟终态更新、缺失或歧义标识，延迟子历史页至切换会话或换代后返回。核对详情正文、焦点、原待办操作和桥调用。
- 预期结果：折叠卡提示运行中，祖先显示待审、待答各一项，兄弟不串计，终态后对应计数消退。各入口按当前根会话和可靠子标识进入正确只读详情，返回时恢复来源或后备焦点。无可靠目标时明确提示不可用，不猜测或误发请求。旧页不污染新详情。查看行为不发起审批、答复或取消，详情无独立裁决和停止入口，原待办仍可在主画布处理。

### VPREF-001 旧值继承、新值优先与保存失败

- 用例级别：L5
- 操作步骤：记录存储读写、删除与桥调用。分别从空存储、仅有旧宽度和普通侧栏视图及混合本机与远端的旧聚合键 `auriga.desktop.nodeRecentWorkspaces.v1` 启动。打开本机新建表单，先取消再成功创建，逐项修改偏好并重开两次。分别混入新版缺失、新旧冲突、非法宽度、归档视图和损坏目录数据。使获取存储、读键和写键分别抛出含合成路径的异常，检查窗口状态、提示及日志。
- 预期结果：空存储使用默认值。有效新值优先，仅缺失新版时继承对应旧值，聚合键只提取本机字段，损坏按项降级。启动、恢复及取消无回写，无额外业务命令。显式更新仅写对应新版键，旧键原样保留。存储受限仍可操作，保存失败保留窗口内选择并提示未保存，提示与日志不含路径或异常正文。

### VPREF-002 分节点最近目录与创建回执

- 用例级别：L6
- 操作步骤：为本机及两个可写远端在旧聚合键和 `auriga.vue.recent.v1.<节点标识>` 预置不同合成记录，记录存储访问及桥调用。切换节点打开新建表单，在本机与远端成功创建，覆盖七条以上路径、重复路径和不同于提交值的返回目录，另验证空白记录过滤。选择最近目录后分别取消、提交失败和成功复用。保持连接切换节点再返回。分别在已有远程记录时断连重连、撤权再授权、移除重加、替换同节点连接和重载，连接失效后补送原请求成功回执。每步核对列表及存储。
- 预期结果：远端初始为空，远程目录操作不访问存储，旧远端键不读、不改、不删。仅显示当前节点最多六条有效路径，选择只回填，不浏览、探测或创建。仅当前授权连接成功回执使提交路径去重置顶，超限淘汰最旧项。取消、失败和迟到回执无写入。同一有效连接可复用列表，各节点互不影响。连接失效或重载后远端列表为空，本机新值可恢复。除阅读宽度、普通侧栏视图和本机最近目录外不保存工作树预勾选、业务配置、草稿、正文、附件或认证信息。无新增宿主偏好调用，不向远端同步列表。
