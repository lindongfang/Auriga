# Plan

## Execution Model

- 主执行者负责工作包、受测版本、依赖与此处记录，兼任 coder。独立 tester（acceptance）编写[用例](tests.md)并验收。技术与安全、规格与验收分别由两名 reviewer 在无开发对话的新会话审查。两道门禁与问题复核遵循[变更流程](../../config.yaml)及[角色分工](../../role/reviewer.md)。仅保存本地提交。
- [七批方案](../../../docs/plans/frontend-integration-prep/integration-plan.md)与 [D-01 至 D-12](../../../docs/plans/frontend-integration-prep/decisions-needed.md)是已确认范围。候选覆盖批次 0 至 5。第 6 批另须全部[切换条件](../../../docs/plans/frontend-refactor/overview.md#旧前端清退验收)成立，才按入口与依赖变化建增量，保留切换后的干净检出、全量复验和整套回退要求。
- 编码前校验全部产物并审查，开发阶段按依赖分批自测。只在同一干净受测提交开展集成交付验收和审查，tester 逐例向主执行者及两位 reviewer 交接后，后者核实再各自下结论。有效重大问题由原轮次核实修复并另作一次独立复审。未经证实的外部条件单独保留，不能据此放行。

## Parallel Assessment

- 规则核验、用例设计和旧版制品准备可分开。WP2 与 WP3 共享类型和夹具，依次合入。WP4 确定会话和资源所有权后，WP5 可按设置、审阅、附件拆给不同执行者。入口装配和锁文件仅由主执行者整合。共用目录不并行写文件。
- 重编译、双内核、持续性能与真实窗口分时运行。每次独占数据根、端口和进程，候选与回退程序分构建目录。不得混用开发和独立验收的可写环境。WP7 两视角与验收可在同一受测树只读并行，测试独占执行环境。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 批 0，SC1 基线、差异与回退 | none | lead、tester | #594 原文件、docs、openspec/changes/integrate-vue-workbench | 受审快照、用例和双向映射 | PV1、PV2 |
| WP2 | 批 1，旧生产与两个 Vue 构建隔离 | WP1 | coder | clients/apps/desktop、clients 配置、锁与 tests、前端约束 | 构建、类型、负例、两套回归资产 | PV2、PV3 |
| WP3 | 批 2，P-01 至 P-07 共享客户端与投影 | WP2 | coder | clients/packages/contract-client、clients/apps/desktop/vue、clients/tests、前端状态文档 | 真实类型、索引、分页、恢复和精简回执 | PV3、PV4、PV6 |
| WP4 | 批 3，会话全链路、R-01 与 R-02 | WP3 | coder | clients/apps/desktop/vue、clients/tests、testing/suites/desktop-workbench、testing/guides | 实际装配、恢复和重发保护、驱动与生命周期回归 | PV3、PV4、PV5、PV7 |
| WP5 | 批 4，协作、设置、身份、附件、四档 | WP4 | coder | clients/apps/desktop/vue、clients/tests、testing/suites/desktop-workbench、docs/plans/frontend-refactor | 功能对照与异常处理证据 | PV3、PV5、PV6、PV7 |
| WP6 | 批 5，候选、双进程与交付回退 | WP5 | coder | 测试与文档、必要时 testing/ci/windows 的隔离候选路径 | 候选复现方法、打包及回退证据、干净受测提交 | PV1 至 PV8 |
| WP8 | 批 5 追加 BR-02，附属 SC4 | WP4、WP5 | lead、coder | crates/node、crates/transcript-store 的临时租约及相关测试，见 EX-04 | 重叠与迟到操作隔离、授权继承、交付与回收证据 | PV1、PV4、PV5、PV7、PV8 |
| WP7 | 同一版本的集成核验及切换判定 | WP6、WP8 | tester、reviewer、lead | tester 与 reviewer 仅写忽略的各自报告，由 lead 更新 plan.md 和 tasks.md | 逐例状态、检视问题与门禁结论 | PV1 至 PV8 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 后端为底，先吸收主干规则与审查依据 | 差异、双校验及编码前独立结论 |
| 2 | WP2 | 逐路径迁入，生产图不变 | 两种顺序构建，单记待适配错误 |
| 3 | WP3 | 共享类型与内核先稳定 | 两入口、公共消费者、时间线预算 |
| 4 | WP4 | 会话与连接是工作台数据归属依据 | 真实壳、订阅、驱动、负例 |
| 5 | WP5 | 补全各域并比对原交互 | 双内核、授权边界、详情、视觉与资源 |
| 6 | WP6 | 固定可辨认的完整候选 | 工程全量及独立程序、包、回退 |
| 6a | WP8 | 补充用户授权的后端缺陷修复，与前端长测互不依赖，最终组包使用修后版本 | IVW-018、节点并发、旁路、正式引用、停机及重开 |
| 7 | WP7 | 所有独立证据绑定同一提交 | 复核差异与必验结果，未通过时禁止切换和归档 |

## Project Verify

默认在仓库根目录执行。全部增量用例及受影响的既有工作台、桌面壳、协议、驱动与交付回归均按[验收指南](../../../testing/README.md)核对真实覆盖，保留原编号与原断言。PV 分组用于定位入口，逐例完整标准见 [tests.md](tests.md)。任何必验子项缺失须标明，不能按整组推定通过。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `git status --short`、`git diff --check`、`git diff --stat d194c78e`、`node testing/suites/verify-suite.mjs --change integrate-vue-workbench`、`npm run check:spec` | IVS-001、所有场景及旧新映射，三方依据、流程和套件校验通过，逐批审查后端、权限和生成物差异 |
| PV2 | 根和 clients 各 `npm ci`、在线 `npm audit`，根 `npm run check:supply:rust`、CI 同版 Gitleaks 全历史与增量脱敏检查 | IVS-005 至 007，核验锁、准入、原生最小权限和敏感信息。全历史与本次新增分别记录 |
| PV3 | `npm run build:web`、`npm --prefix clients run build:preview`、`npm --prefix clients run build:vue`、`npm run check:web`，另核对逆序构建 | IVS-002 至 005、全部旧新前端 L1 至 L5 与适用 L6。两套类型、有效反例、单元、Chromium 与 WebKit、产物隔离均通过，原生和实测另验 |
| PV4 | `cargo check --workspace --locked`、`npm run check:rust`、`node testing/ci/client-consumers.mjs`，按 CI 运行节点及驱动消费者 | IVW-001 至 018、IVL-001 至 005、共享协议、生成物、边界与控制面实收。三平台工作区编译与合同全绿，原 Rust、协议、Tauri 差异逐项复核 |
| PV5 | 依[工作台指南](../../../testing/guides/vue-workbench.md)用候选壳及独立节点操作真实入口，补做原生驱动记录 | IVS-008 至 012、IVW-001 至 018、023 与所有关联 Vue 行为用例。合成可控驱动和已授权真实 Codex、标准 ACP 分列，核对下行启动及原生报文、零覆写、无注入、缓存隔离、重连、十次刷新及清理 |
| PV6 | `npm --prefix clients run bench:timeline`、`bench:workbench`、`bench:soak`（后二者同目录同前缀），原生三平台另测 | IVW-019 至 022、IVS-009 与时间线、主题、协作和性能场景。VPRD-002 对照 `fc0232cf` 的 `docs/plans/frontend-integration-prep/inventory-and-matrix.md` V01 至 V16，同数据、主题、缩放、视口与内核留图对比并记录差异与依据。逐内核核对四档、更新量、无全量排序、P95 和回收趋势。按[运行基线](../../../docs/architecture/operations.md#3-性能与资源质量基线)判定冷启动 1.5 s、附着 300 ms、节点 500 ms。保留 DESK-003 原五轮中位数，同时按 NPKG-002 独立预热后五新根逐轮计至管理状态实收，NPKG-007 分旧生产与候选、新根及已有根逐轮核页面真实可交互与活节点附着，超限单列。未定预算无通过结论 |
| PV7 | [Windows 单包指南](../../../testing/guides/windows-node-desktop.md)的 `npm run package:windows` 与 `npm run check:package:windows`，以独立可信摘要回读 | IVS-008 至 016、IVW-023。两次独立构建、普通与候选可区分、真实隔离机安装和维护。实际配对、无头与双进程、同数据根旧→候选→旧→再升级逐项复核 |
| PV8 | `git rev-parse HEAD`、`git status --porcelain`、逐例复验与受审版本差异 | 对照所有增量和有效存量用例、独立审查与验收、问题复核，缺一不可。受测提交后仅记录性变动按流程核实继承资格 |

外部输入遵循 [#594](../../../docs/architecture/operations.md#4-验收中的外部数据复用)。固定依赖依两锁、Cargo.lock 和 Playwright 指定浏览器修订，工具与包依官方可信记录独立核对版本、平台、摘要。动态 RustSec 和含撤回状态的索引以官方核实后 24 小时内为限，撤回、缺失、变更立即失效。仅准备数据可复用只读副本，每人核实范围、时间、实际读入和独立执行结果。仅当[依赖规则](../../../docs/architecture/dependencies.md)四项齐备时可在本地使用 `npm run check:supply:rust:offline`，在线原失败另记。npm 审计、授权服务、真实驱动、实机、正式 CI 及发布的在线要求不能替换。相同来源的失败与重试跨执行者合计。

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 Tech/Sec | tech、tech_r2、brtech_r2 | [Lens-Contract] [Lens-Security] [Lens-Platform] [Lens-Harness] [Lens-Frontend] 传输、窗口、身份与原生行为 | 双校验与技术方案独立通过，问题关闭 | passed | BR-02 追加 R1 `0f0ce2c7`，BRT-01、02 在 `b6690172` 由原提出者复核关闭，wp8-pre2 双校验通过，R1 -> R2 brtech_r2 在 `0e0a465a` 核对 wp8-prer2 双校验、首帧和失效定序、写入点、幂等与旧行隔离，无新增高危或遗漏。原范围 passed。R1 tech 在 394bff9c 提出 T1-01 至 03，fa127a96 原提出者逐项复核关闭。R1 -> R2 tech_r2 于 bca00730 核实桥接代次、双锚、原文、驱动与逐轮计时，无新增高危或遗漏 |
| 编码前门禁 Spec/QA | specqa、qa_r2、brqa_r2 | [Lens-Governance] [Lens-Frontend] [Lens-Harness] [Lens-Contract] [Lens-Security] 场景、退路、交付边界及 BR-02 身份隔离 | 双校验与覆盖独立通过，问题关闭 | passed | BR-02 追加 R1 `0f0ce2c7`，BRQ-01 至 03 在 `b6690172` 由原提出者复核关闭，wp8-pre2 双校验通过，R1 -> R2 brqa_r2 在 `0e0a465a` 核对 wp8-prer2 双校验、三序反例、失效、迟到、同号在途与重放、重开及单次实收，无新增高危或遗漏。原范围 passed。R1 specqa 在 394bff9c 提出 Q1-01 至 06，fa127a96 原提出者逐项复核关闭。R1 -> R2 qa_r2 于 bca00730 核实覆盖、声明与原生分层、双核和实机阈值，无新增高危或遗漏 |
| 集成交付门禁 Tech/Sec | 独立技术审查 | [Lens-Contract] [Lens-Security] [Lens-Platform] [Lens-Harness] [Lens-Frontend] 实际差异和原生证据、BR-02 租约交接及写线程定序 | 必验项全过、独立验收与审查通过、问题关闭 | pending | 未锁定受测提交 |
| 集成交付门禁 Spec/QA | 独立规格审查 | [Lens-Governance] [Lens-Frontend] [Lens-Harness] [Lens-Contract] [Lens-Security] 逐例证据和有效存量回归、BR-02 时序及失败证据 | 必验项全过、独立验收与审查通过、问题关闭 | pending | 未锁定受测提交 |

## Main E2E

```yaml
mode: required
```

先在可控的隔离数据下从旧桌面、Vue 候选壳分别连接真实独立 `auri`，以启动、打开、新建、发送、暂停、审批与取消、断流恢复、查看详情、编辑确认、设置及关闭为主链。再按用例分开核对真实驱动、普通远端和已安装入口。每次使用新建测试根、合成工程和独占端口，仅在回退序列复用同一合成数据。退出后检查属主 PID、子进程、端口、订阅、临时引用、租约、日志脱敏和用户数据隔离。仅回收本轮资源，保留脱敏证据。浏览器替身、受控进程、普通授权客户端与实装各自记账。

## Risks

[后端遗留台账](../../../docs/plans/backend-refactor/remaining-issues.md)保留 BR 原号，复现条件与剩余验证见原条目。新发现按下表记录，不改变正式阈值。

| 编号 | 现象、归因及影响 | 已查与待验 |
| --- | --- | --- |
| VI-001 | 首次从干净导出仅安装 clients 时，根包 prepare 找不到 Husky，属安装顺序 | 重以根和 clients 两层锁顺序安装成功。PV2、PV3 在隔离检出验证两层安装，见 `wp6-ci1-*.log` |
| VI-002 | 三平台、原生窗口、性能与十次刷新不能从 Windows 浏览器外推。关联 BR-02 至 06、08、09 | Windows 原生与 R-02 交叠结果见下。交叉检查及 Linux 仿真另列。macOS、Linux 原生未验，实装与原生逐轮指标未过 |
| VI-003 | 真实驱动、普通设备与实装需隔离授权与干净机器。关联 BR-01、11、12、15、16 | 先验证独立节点、受控驱动和程序回读。PV5、PV7 分开核实前提，不借用个人数据或凭据 |
| VI-004 | BR-07 原有全历史扫描与本增量结论分开 | PV2 核验两种范围，仅记录规则、数量及覆盖，不输出命中正文 |
| VI-005 | 仅测试目录的 pi-acp 0.0.36 在线审计报告两项 high，当前版本无兼容修复，未运行该适配器。无项目依赖变动 | 官方注册表完整性与版本匹配，见 `pi-{source,latest,audit}.json`。Pi 保留未验，其他真实标准 ACP 分开记录 |
| VI-006 | 原版 `fc0232cf` 的回到最新浮条遮住网页授权操作。390×600 下 Chromium 和 WebKit 中点击中心均落在浮条 | 视觉专项在本机 `testing/ai-qa/artifacts/20261216-2015/baseline/` 留证，WP5 定向回归 VPRD-002，保留外观及阅读锚点 |
| VI-007 | 原版任务抽屉由 1440×900 调宽后缩至 1024×700，焦点落回 BODY，Esc 无效 | 两内核 `escape.json`。WP5 保护还焦与最上层退出 |
| VI-008 | 原版首个列表未到时，节点菜单定位到窗口底边之外 | 两内核 `status.json`。WP5 覆盖加载中菜单，核对根无溢出 |
| VI-009 | 原版 Windows 平台 390×600 的断线重连与窗口控件重叠 | 见 `guard-offline.png`，WP5 复核命中目标及安全区 |
| VI-010 | 迁入版严格类型检查 19 处错误。旧 API 读取已移除的授权字段、依赖旧恢复选项，后端客户端未带时间线索引 | 见 `wp2-vue-red.log`、`wp2-candidate-red.log`。WP3 适配后 Vue、预览、原生产和测试严格类型均通过，未恢复删除字段 |
| VI-011 | VSMS-007 两核共四项失败。缺口状态禁用了只读向前分页，历史快照提示与缺口警报又同时朗读 | `wp4-web-e2e.log` 464/468。已允许有缺口的历史只读分页，仍禁追随与写入，合并提示。`wp5-ui1.log` 双核专项 60/60，`wp6-final-web2-full.log` 复核四项通过，另见 VI-024 |
| VI-012 | 仅校验应用类型无法发现测试夹具依赖的旧全局声明、CSS 类型和 Node 类型缺失 | `wp4-types-5.log`、`wp4-static-5.log`。扩展测试类型检查，新增开发期声明包，线上双审计 0 项 |
| VI-013 | 原版与候选正常历史的 VI-007 已修复。历史未就绪时窄窗挂载备用面板缺少初始焦点，按 Esc 无效。旧封装还缺 P-05 文件清单截断标记 | Vue 候选配对视觉报告。补挂起与失败两种回归，按实际字段补正普通测试数据 |
| VI-014 | 子代理面板激活时，万行主时间线的 100 次正文更新会触发 8000 次范围读取，首次挂载重复建表 | 轮次投影按复合定位订阅，正常同场景只读 100 个变化行，初订仅构建一次。见 `agent-turns-{red,green,eslint}.log`，双核专项与工作台 6/6 见 PV6 |
| VI-015 | **`48c5aefa` 已修复，Windows 候选重连开发验证通过。独立及三平台证据未齐，原切换门槛保留。** 同一主体的连接数归零后，新连接在旧清理前已经成功暂存，新租约和文件仍被旧清理一起删除。影响重连后的附件认领 | IVW-018 原失败。`wp6-lease-3.log` 的 DREG-005 固定先后，`survived=false file=false`。HINTG-008 等待 EOF 的串行对照存活。旧测试只判文件与记录一致，退出 0 不代表满足本次标准。收紧后 `wp8-red1.log` 退出 101，EX-04 修复后三序、真正交叠、连续重连及迟到操作的开发回归通过。独立验收与实机证据分列 |
| VI-016 | Windows 独立节点新根逐轮（关联 BR 启动基线）与普通窗口逐轮超限，两个入口都出现 | `wp6-node-{legacy,vue}-{1,2}.log`、`wp6-window-{legacy,vue}-1.jsonl`。指定阈值原样，汇总见下。产品无启动优化，保留完整样本交独立性能专项 |
| VI-017 | 普通窗口无公开的精确握手耗时，现有 DESK-003 在自动退出条件下另行测量 | 两套窗口不注入调试参数。普通窗口不以首次回调或窗口出现上界代签握手。macOS、Linux 原生未验 |
| VI-018 | 原生 `wp6-Latency-2.log`。历史与侧表约 33 ms 到达，最后一条正文实际在阅读区下方 521 px，五秒仍未可见。静态快照初始没有定位到尾部，卸载组件也丢失滚动锚点 | `77b8441e` 限 Vue 阅读区。`wp6-host-view-before2.log` Chromium 三例失败（末轮超出 587.78 px，前插后切回偏移 320.125 px，跟随切回锚点不可见），修复后同组 `wp6-host-view-after1.log` 双核 6/6，位置偏移容差 1 px。两个新单元、类型和专项 ESLint 通过。原生首屏复核 47.2 ms |
| VI-019 | 已有会话点击模型或权限菜单触发额外列表请求，错误共享驱动探测结果的风险。D-04 要求沿用会话能力 | `wp6-model-red1.log` 四例均多发 `session_list`，`6c0e1f70` 去除菜单探测与跨会话探测标记。首轮 19/20 中 WebKit 等待弹层超时，统一按原 15 秒就绪窗口复核 `wp6-no-probe-verify2.log` 20/20。新建仍按需读驱动目录，不移植 R-01 |
| VI-020 | 协议已有 `optionDescriptors`，原 Vue 未提供声明驱动的会话及单轮选项。`wp6-opts-red-ui1.log` 和 `wp6-options-red1.log` 分别复现缺少控件和未核对声明 | `6812505f` 仅 Vue，按操作与当前主体区分观测和选择。`wp6-opt-keys-red.log` 还原一项变动后重选被另一项的旧声明阻塞，改为逐键核对。内置驱动未声明时不添加选择，不为验证扩展下行能力 |
| VI-021 | V04 同条件 390×600 窄窗在 `77b8441e` 复测仍有 3 项原始失败。停止跟随后最新浮条占 40 px，原点击中心 472.75 超出可读底边 457。WebKit 未裁剪几何有 1212 平方像素相交 | 见下方 77b8441e 报告。裁剪后相交为 0，滚动目标到可视区后的悬停与点击独立记录，不能替换原始失败。后续收紧首滚命中、半个按钮的安全距离与原始未裁剪判据，`5d72d325` 按原动作在两核均通过，见下方 VI-021。保留此前失败 |
| VI-022 | `wp6-Config-1.log` 在两进程、8 轮之后首次请求号断言失败。临时原始帧按约清除，未能复原序列，原因待查 | 保留连续性、唯一性、顺序、类型和逐帧校验，补两组纯数字序号。`wp6-Config-{2,3}.log` 两次通过。首轮原因不明，留独立验证核对 |
| VI-023 | Gitleaks 8.30.1 将合成用量行的 `itemKey` 当作通用 API 密钥。迁入提交 `fb30c0c7` 对应 `vue-density-contract.test.ts` 第 265 行，`fc0232cf` 中同一行和断言完全相同，后续移至第 289 行。该常量仅构造 `turn_usage` 测试行并核对其不出现在四档展示，无身份或授权用途 | `wp6-f4-scan-{delta,all,class,file,file2}.log`。替换为直接表达行用途的测试标识，保留全部断言，文件复查 0 告警，`wp6-f4-density.log` 6/6。既往 20 项之外，本次提交历史仍新增 1 项告警，增量历史与全历史均失败。未改规则、白名单或历史，须另按 BR-07 核验，当前文件结果不抵扣历史扫描 |
| VI-024 | `wp6-final-web1-full.log` 的 VSMS-007 宽窄两窗、两内核共 4 项失败。`77b8441e` 使快照先显示末轮，旧测试取了视区外第 10 条的坐标。`wp6-sms007-diagnose.log` 记录点击事件触发前浏览器自动把滚动量从 616 或 1453 改为 0 | 补真实滚轮和按钮、首尾条目可见性检查，在第 10 条可见后再按原有 2 px 限制测量前插。`wp6-sms007-verify1.log` 4/4，`wp6-sms007-verify2.log` 管理整组 14/14，类型和 ESLint 通过。没有改变阅读组件、跳过样本或放大容差 |
| VI-025 | `wp6-Lifecycle-2.log` 最小化后 `MainWindowHandle` 重新枚举到另一句柄，错误清理未能有序完成，已核实本次测试无残留进程 | `wp6-Lifecycle-3.log` 绑定原进程对象、进程号、窗口句柄与创建线程，离屏时只读原窗口状态。最小化时 `mainMatch=False`，原窗口 `IsIconic=True`，自动化身份仍完全一致。恢复后再次严查主窗口及位置，失败也先按原身份恢复窗口。真实三键和有序退出通过，仅改测试 |
| VI-026 | 无登录的 Codex CLI 0.172.0 在共享能力探针 `real_capability_cache_matrix` 未取得有效模型列表，退出 101。不能证明真实缓存隔离通过 | `wp6-real1-real_capability_cache_matrix.json`，首次未存失败阶段，`wp6-real2-real_capability_cache_matrix.json` 仅提取固定错误类别，定位至 `missing negotiated capabilities`。在缓存计数前即返回，不据此推断缓存有错。保留受控对照，待隔离授权环境补验，不读取用户配置、注入模型或额外预热 |
| VI-027 | `wp6-soak1.log` 完成后外层摘录命令的正则转义错误，外层退出 1，未保留内部 pwsh 退出码 | 重新只读解析原始日志，4 个通过、两核各 31 点、WebKit 31 个进程样本齐全，无测试脚本异常。保留原始测试和外层返回值，`wp8-seat-soak1-rc.json` 在阅读区修订后独立保存内部退出码 0，详见下方。集成验收仍由 tester 另执行 |
| VI-028 | 双窗队列脚本过早定位，还假设草稿未被接纳时仍显示停止。实际满队时已有草稿应保留，排队入口禁用。首次未核准服务端拒绝的提示 | `wp6-SharedQueue-{1,2,3}.log`。按实际队满返回和现有提示核对。第四次检查败方有“提交提示词失败”、未清空草稿、排队不可用，胜方停止后两端三项均未派发，回填仅在编辑器为空时可用。无产品改动 |
| VI-029 | `wp6-SharedQuestions-1.log` 的离线检查将展示库主域假定为 null，实际主域列写空字符串 | 保留内层可空来源和行级精确值分别校验。第二次通过，双端选项、主域、后续审批取消和原生答复一致 |
| VI-030 | `wp6-SharedChild-{1,2}.log` 中重开主域的窗口初始没有子域待办，测试误假设自动读取折叠子页 | 见[按需读取规则](../../../docs/architecture/frontend/state.md#L100)。第三次由用户动作展开子代理后验证，两个主画布均可操作，详情无独立裁决。随后收紧到两个详情都必须查到只读待审批的实际内容。未加入预取 |
| VI-031 | `wp6-ExternalPreview-1.log` 假设退出外部预览后恢复前一次会话，现有浏览动作已明确清空选择 | 离线确认只有原对照会话。返回列表后显式点击原会话，`wp6-ExternalPreview-2.log` 单次初始输入、两页、一次预览、零恢复、零新登记。无产品改动 |
| VI-032 | 仅登记外部会话成功仍停在预览。`wp6-ExternalRegister-{1,2}.log` 两份不同构建的 Windows 候选均复现。运行代际和列表相符，尚无持久消息，客户端把回执代际当作已写入的快照 | `wp6-vext-probe1.log` 的同宿主对照。指定代际读取主历史和子表均被拒绝，按实际历史读取均为空、无代际。仅登记改用按实际历史初始化，在真实空快照及匹配回执和列表下不带游标跟随。带消息接管仍强制代际。拒绝迟到、异代和不完整结果。`8ab6e363` 实包原失败与两种对照通过，见下方验证 |
| VI-033 | `wp6-vext-e2e1.log` 62 项中 61 项通过。WebKit 1280 的 VEXT-002 在附件暂存后未在 5 秒内看到补充正文提示，失败快照中提示、附件和禁用的接管按钮已出现。未能定位首次等待超时的具体原因 | `wp6-vext-exit2.log` 同一断言单进程三次均通过，`wp6-vext-exit3.log` 原两进程下 VEXT-001 与 002 两种宽度 4/4，退出后释放一次且未创建会话。保留首轮失败，未改变产品、时限和断言，独立验收另查 |
| VI-034 | 九轮释放后的线程身份波动，`wp6-cycles1.log` 严格检查退出 1。后端基线已记录同类 HINTG-Q02（BR-06），本次不能排除改动影响 | 核对逐轮线程数量、身份替换及锁证据，未见六条共享线程更换或逐轮单向增长。不以复用运行时解释代替标准。保留原测试交资源专项，未扩大优化范围 |

本轮 Rust 产品修改限 EX-02 与 EX-04。EX-04 仅改变临时租约的接入、传递和展示库写线程处理。Tauri 壳、公开协议、Rust 工作区配置、数据库结构、权限与驱动行为保持原样。原生程序使用真实候选构建，默认入口不变。

### EX-01 Windows 测试包选择候选（实施前记录）

- **现象与根因**　`node testing/ci/windows/package.mjs build --vue-candidate` 退出 1，`ERR_PARSE_ARGS_UNKNOWN_OPTION`（`wp6-opt-in-before.log`）。`build-pair.mjs` 从干净提交另行导出，先造两个节点，再强制运行 `build:web`。`verify-pair.mjs` 唯一读入 `dist/web`。`toolEnvironment` 有意排除外部 Tauri 构建参数，已有候选可执行文件无法用这套链条组包核验。
- **为何需要例外**　Vue 客户端无法决定组包选用哪套内嵌资源。覆盖默认目录、修改默认 Tauri 配置会提前切换。使用现成二进制或人工交换资源会断开源码与制品证明。直接跳过候选包无法覆盖 IVS-013 至 016 的适用部分。
- **限定范围**　只改 `testing/ci/windows` 中的构建、验包与相应验证资产，补指南。显式选择时构建独立的 `dist/vue-candidate`，只给桌面这次 Cargo 调用指定该目录。打上候选标记并在回读中核对标记、源码、资源及嵌入路径。未指定时沿用旧生产和原有输入检验。保持原锁、编译特性、MSI 产品身份、安装表、保护措施、文件与默认命令不变。
- **兼容性与风险**　主要风险为错认入口、旧制品不兼容、误将候选当作正式包。同版本应各用独立输出与可信摘要，核验命令拒绝混用。候选仅在本地验证，不能装入现有用户环境或发布。
- **验证及回退**　加入正反例。分别验证默认及候选的两次独立构建、可信摘要回读、反向拒绝，保留已有负例及命令。核查普通二进制、运行交互与受限实装条件。回退可停止选择候选并重新构建普通版，或对独立变更建立反向提交，保留全部旧制品和测试数据。
- **自测**　候选开关、错验、嵌入依赖和混入资源的五组 Node 回归通过（`wp6-pack-optin-tests.log`）。另核对 `wp6-candidate2.json` 对应的 release 桌面 Cargo 依赖清单确实内嵌六件候选资产（`wp6-current-assets.json`）。待同提交双构建及真实回读，未安装。

### EX-02 重启后同一会话的新审批复用旧编号（实施前记录）

- **现象与复现**　`11dff9dc` 对应网页的发布候选，Rust 与 `d194c78e` 相同。`vue-upgrade.ps1 -Mode Approval` 下真实桌面、节点和受控 Codex 连做三次审批通过。`-Mode RestartApproval` 前两次相同，停掉节点和驱动再打开同一会话，第三次选择允许后等不到裁决完成。两次关停后分别以只读方式核对双库，三次请求均已到达。三张卡的编号按首次出现排号，连续时为 0、1、2，审计三行，重启时为 0、1、0，审计仍为前两行。见 `wp6-{Approval,RestartApproval}-1.log` 与 `wp6-ap-{regular,restart}-1.json`。
- **根因**　`auriga-harness-runtime` 中 [Codex](../../../crates/harness-runtime/src/harness_adapter/drivers/codex/approvals.rs) 和 [ACP](../../../crates/harness-runtime/src/harness_adapter/drivers/acp/approvals.rs) 为审批分配从 1 开始的进程内序号。恢复原生线程不会恢复此计数。[控制存储](../../../crates/control-store/src/lib.rs) 必须拒绝同一会话、同一审批的重复审计。Codex 已实测，ACP 同构，另补验证。与用户点击次数或 Vue 行键无关。
- **客户端边界与取舍**　审批编号由驱动适配层分配，客户端只能按卡片原值回传。改请求号或重试无法令同一编号变成新审批。禁止删审计、放宽防重复约束或另建会话。引入持久序列、改变协议、把标识生成迁到上层均超出必要范围。
- **最小范围**　仅在 `auriga-harness-runtime` 现有反向请求公共模块和两轨分配点使用现有 `auriga-platform` 系统随机源区分新旧审批，保留轨道前缀、局部序号及原生选项，取不到随机值按现行不可交付路径取消。只处理审批编号。补内部回归，重跑同根停止再开。无新依赖、表结构、审计写法、授权模型、公开字段、Prompt、Harness API 或启动参数变化。
- **兼容与风险**　编号原为不透明字符串，旧卡与旧审计原样保留。新编号较长，须验证契约、原样回传、反向路由、撤销及存储。核对普通路径无额外命令和配置。极低概率重复仍按原审计规则拒绝。验证含模拟同序号、两轨原生适配、审批与同会话重启、治理门禁和工作区回归。回退以独立提交做反向提交并重建匹配节点，保留双库，新产生的编号仍能读取，旧问题会恢复。
- **自测**　`wp6-id-red.log` 原逻辑复用进程初始序号断言失败。修复后 `wp6-id-{green,clippy,governance,node,native}.log` 分别为运行时库 172/172、Clippy 零告警、两套门禁 18+19、审批单测 5 和节点端到端 3 通过。重建 Windows 发布模式（`wp6-candidate2.json`），`wp6-RestartApproval-2.log` 原路径重测完成。同一会话三卡编号序为 0、1、2，三行审计，原线程恢复、原生选项与三次发送核对通过，见 `wp6-ap-restart-2.json`。非真实收费服务，ACP 重启及三平台独立验证另列。

### EX-03 仅补节点集成测试（实施前记录）

- **证据与根因**　IVW-017 要求在两图已认领且登记失败时核对重开前后的记录。既有 [DBND-007](../align-driver-binding-capabilities/plan.md#L422) 的登记失败实验主要保留于隔离导出，原测试集合未含完整的两条既有会话路径。IVW-018 的 [DREG-005](../../../crates/node/tests/driver_model_permission_switch/bindings/owner.rs) 记录两种结局，已存放的新图与文件同时消失也能通过一致性断言。按原样重跑，分别记录测试退出码与业务预期。
- **边界与替代**　前端只能观察命令结果，不能确定存储提交点、特殊调度先后或驱动实收次数。只引用旧实验不构成本版证据。禁用生产故障开关及公开新增读口。只允许在 `crates/node/tests/driver_model_permission_switch/bindings` 复用已有测试设施追加断言和独立观察场景。不改 `src`、SQL 结构、包、特性、授权或原断言。无法通过现有设施观测的组保留未验，不用模拟结局补全。
- **风险及回退**　影响仅限测试时间和测试夹具，使用独立合成根、定向低并行命令、格式与 Clippy，回归原测试。保留不符合业务预期的独立记录，不能让既有问题在报告中消失。必要时单独反向提交测试补充，不涉及产品数据与程序回退。

验证结果见 `wp6-lease-{3,fmt,clippy1,web1}.log`。完整命令按 `cargo test --locked -p auriga-node --test driver_model_permission_switch -- ivw_017_ dbnd_007_ hintg_008_owner_eof_precedes_reconnect_after_cleanup dreg_005_reconnecting_before_cleanup_returns_is_separate --test-threads=1 --nocapture` 筛选，其中本轮 DBND-007 定向执行四组。两项新增测试覆盖两类已有会话认领前拒绝、认领后登记失败、成功与回执丢失、首次登记失败及队列对照。认领后登记失败两组重开仍各保留两项正式引用，均零实发、零新增消息。首次登记执行补偿，队列保留已接纳记录与取消。含原回归共 8/8、格式与定向 Clippy 通过。两条客户端路径各补五个双图片断言，含文本对照共 40/40。IVW-018 单独判失败，见 VI-015。

### EX-04 同主体重连误删临时附件（BR-02，实施前记录）

- **授权与复现**　用户在 2026-12-16 追加授权，仅处理本缺陷及其直接同源路径。`46d1d668` 保存的原裁决由此取代。`wp6-lease-3.log` 中 DREG-005 已在旧通道未退出、清理仍排队时完成新暂存。放行后行和文件同时消失。旧测试只核对两者一致。先把新图存活、可认领、只交付一次和重开保留改为硬断言，以未修的实现重跑保留失败。
- **根因**　`3be20591` 的 `ingress/session.rs` 最后注销仅交出 `client_id`，`app/workspace.rs` 在阻塞线程池排队，`transcript-store/src/store.rs` 到单写线程实际执行时才按该主体搜索和删除全部临时项。内存端口也按主体扫描。登记晚于欢迎帧，授权二次复核失败还丢弃最后注销结果。旁路在读正文后才暂存，命令可在断开后继续。单独修复批删不足以隔离迟到上传、显式释放与认领。
- **替代与边界**　客户端看不到旧写入任务和事务提交点，同一主体可有多个独立调用方。等待 EOF、固定等待、补传或重发不能覆盖所有入口。二次查活跃数会漏收且仍有时序窗口，按时间戳无法处理同毫秒、时钟回拨和迟到写。禁止以关闭清理、改变身份字段、全局排队或更改 SQL 结构规避问题。
- **最小范围**　按 [设计](design.md#同主体重连时的临时附件交接)，仅 `crates/node` 的接入、应用、临时附件端口和相关认领上下文、`crates/transcript-store` 的写入与清理及二者测试。现有原始身份、信任账本、首帧准入、协议及生成物、双库结构、权限、运行时进程、驱动参数和缓存不变。不改 Vue 重连时机或 Tauri。
- **风险与验证**　登记和锁顺序、滞后操作混用新旧租约、旧行兼容、重复释放、内存滞留、原子提交和宿主停机是主要风险。用 IVW-018 及 IVL-001 至 005核对实际交叠、反向顺序与重开，用 SESS-010、TRNS-007、DAEM-009、DBND-007、HINTG-008/015、DREG-005、IVW-017、远程预检、本机旁路和停机回归覆盖直接上下游。格式、Clippy、受影响编译、相关单元与集成测试、依赖边界、普通双进程和候选制品按修后版本验证。沿用未受影响的既有前端自测。
- **回退**　独立提交修复。需要回退时用反向提交重建同版程序对，保留正式和临时数据、协议、原目录与所有证据。无需数据库迁移。回退即恢复 VI-015 阻断，不能依靠补发弥补附件丢失。

**实施与复核**　按 `89702aa0` 已复审的方案完成。试验失败、修复后节点和展示库回归、命令及未验边界见下方 EX-04 证据。测试屏障和测试授权认领入口仅在测试构建可用。没有数据库迁移，`owner_client_id` 仍为真实核验主体。新旧组沿用原幂等键，客户端不改接线。正式候选和独立验收结果继续单列。

## Handoff

- 本地 `codex/integrate-vue-workbench`，工作树 `C:\Users\jack\.codex\worktrees\integrate-vue-workbench\Auriga`。进度以本节、[任务](tasks.md)与 Git 历史共同恢复。原工作树原样保留。详细运行记录在本机 `testing/runs/integrate-vue-workbench/`，制品隔离目录 `D:\auri-vi-20261216`。不在仓库保存原始请求、凭据或会话数据。
- 2026-12-16 核对本地与 origin 同名尖端一致，整合分支起点为后端 `d194c78e0c7833b77e5f92d00fa525caafc313b5`，Vue `fc0232cf11edccd4426a8fdd8d88170558a67bb4`，main `8e94db301fe05ffe6d02cb93ca17340f08b22fa1`。两功能分支共同基点 `d8839e46aae7a6dce413f770f66662cb1737d25e`。Vue 从旧记录 `09eeef4e` 至采用版本只更新索引和三份准备资料。六份原始准备资料可在 Vue 上述提交的 `docs/plans/frontend-integration-prep/` 追溯。
- 原范围编码前门禁已通过（`fa127a96`、`bca00730` 的 `pre-fix-snapshot-*.log` 和 `pre-r2-*.log`）。WP3/4 已完成首轮适配及单元验证，WP5 已进行视觉与双内核专项对照，WP6 已验证 Windows 候选和独立进程。R-02 交叠与连续传输验证完成，尚无原生修改依据。Windows 全量 Rust 回归通过。VI-024 后两入口回归均通过。2026-12-17 本地时间已完成前端长测取样。WP8 增量编码前门禁已通过，已收紧 DREG-005 复现故障并实施 EX-04。节点、写线程、受控驱动与重开回归通过。`48c5aefa` 后旧上传回执与新草稿、Windows 候选重连上传的开发验证通过。`1407b066` 的默认和候选 MSI 各两套已从干净提交构建并按独立摘要回读。受控实测补齐空宿主与双窗竞争，`8ab6e363` 修复外部仅登记（VI-032），实际解包及无头回归通过。`5d72d325` 已按原动作验证 VI-021，完成受影响的节点、阅读区与候选包开发复核。下一步在完成 6.1、6.2 勾选的干净提交立即执行 WP7 独立验收与交付审查，核对本轮 150 个增量和受影响存量。独立门禁前保留 SolidJS，不归档。恢复时先对照 `git status --short`、`git log --oneline d194c78e..HEAD`、门禁和本地日志，避免重复迁入。

| 批次 | 范围与状态 | 本地提交与证据 | 后端变化及原因 |
| --- | --- | --- | --- |
| 0 | 基线已核对，编码前两轮通过 | `3de3d9b3` 定向吸收 #594，`394bff9c` 规划与用例，`e28ae70f` 保存通过的编码前复审和基线自测 | 无，仅主干验收规则、文档和检查 |
| 1 | 迁入完成，三种构建均已复验 | `fb30c0c7`，见 VI-010 | 无，旧壳仍使用 dist/web |
| 2 | 索引与协议已接入，已核对同条件性能 | `1276e28c` 内核与隔离，`77b8441e` 阅读位置，`ec704cff` 前插回归，`d0965fdf`、`wp3-rows2.log` 同名行窗口、待办与协作区六项 | 无，共享 TypeScript 客户端适配 |
| 3 | 恢复与编辑已接入，Windows 已验受控主链和重连，真实驱动只做不推理的探测 | `99b0850c`、`fa739884`、`02297e9e`、`3cbdb200`、`6c0e1f70`、`6812505f` | `3a538731` EX-02，跨进程审批序号重复，R-01 不移植，R-02 取证后未改原生 |
| 4 | 已接入清单、远端首选与窄窗修复，双内核开发回归通过，待独立验收 | `777aa753`、`932b1bb0`、`11dff9dc`、`9b17d3d4`、`1ac904f6`，VI-006 至 009 双核专项复核通过 | 无，Vue 与验证资产 |
| 5 | 候选开发完成，Windows 二进制、回退与生命周期已实测。独立验收、实装及平台门槛未齐 | `wp6-candidate4.json`，`898e219c` 候选打包入口，`46d1d668` 附件测试与原裁决记录，`48c5aefa` 见 EX-04，`1407b066` 粘贴和草稿反例，`8ab6e363` 实包仅登记通过，`5d72d325` 复核 VI-021 及受影响回归 | EX-01 仅打包显式选项，EX-03 仅节点测试。EX-04 修复最后注销时未按组区分的旧临时附件清理，保留原授权与正式引用 |
| 6 | 已准备，未切换。VI-015 待独立及三平台证据，启动、历史扫描、实际安装与真实驱动等亦未过，保留旧生产 | `wp6-cut-03.json` 完成清退前清点，补充原七个未单列的用例，未清退 | 无 |

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| T1-01 | tech Tech/Sec R1 | major | pre-code 394bff9c | 远程桥缺少收发快照的连接代次校验与迟到帧反例 | fa127a96 | closed | tech 核对双向代次、缺参与跨换连同号正反例（IVS-012、VPRD-003） |
| T1-02 | tech Tech/Sec R1 | major | pre-code 394bff9c | 原生空描述符无法证明扩展键的正向实收，须分层验收 | fa127a96 | closed | tech 核对声明驱动实收、内置两轨拒绝及真实回合分列（IVW-012 至 015） |
| T1-03 | tech Tech/Sec R1 | minor | pre-code 394bff9c | 普通设置与按需探测须分开，区分冷、热与已有会话 | fa127a96 | closed | tech 核对冷态单飞、零建会话、热缓存与无回填（VDRV-001） |
| Q1-01 | specqa Spec/QA R1 | major | pre-code 394bff9c | 同域同键不同锚不得合并，索引、视图、详情与编辑须对照 | fa127a96 | closed | specqa 核对双锚读写通知、主子行与详情编辑定位（CTI、VMSG） |
| Q1-02 | specqa Spec/QA R1 | major | pre-code 394bff9c | 与 T1-02 同因，声明能力的测试驱动与原生拒绝须分别取证 | fa127a96 | closed | specqa 核对 IVW-012 至 015 与两轨空描述符、绑定测试 |
| Q1-03 | specqa Spec/QA R1 | major | pre-code 394bff9c | 中位数不能代替逐轮无头管理状态、首个可交互与热附着 | fa127a96 | closed | specqa 核对 IVS-008、009 原中位数与逐轮门槛并存 |
| Q1-04 | specqa Spec/QA R1 | minor | pre-code 394bff9c | 需以相同条件留存 Vue 原版视觉对照 | fa127a96 | closed | specqa 核对 VPRD-002 同条件双内核视觉与三个遮挡反例 |
| Q1-05 | specqa Spec/QA R1 | minor | pre-code 394bff9c | 与 T1-03 同因，显式目录读取允许按需探测 | fa127a96 | closed | specqa 核对普通偏好零探测及显式目录冷、热路径 |
| Q1-06 | specqa Spec/QA R1 | major | pre-code 394bff9c | 正文引用可能仅预览，复制和已取消队列回填须完整取回并保护期间新输入 | fa127a96 | closed | specqa 核对 VMSG-001、VCTX-004、IVW-016 完整原文及期间新稿保护 |
| BRT-01 | tech Tech/Sec R1 | major | pre-code 0f0ce2c7 | 旧上传通过前置检查后尚在排队，可能等旧清理后才写入 | `b6690172` | closed | tech 复核写线程及内存写入点检查和 IVL-003 排队反例，含同标识新图单次交付 |
| BRT-02 | tech Tech/Sec R1 | minor | pre-code 0f0ce2c7 | 复核和首帧发布间的撤权可能使结束在欢迎之前 | `b6690172` | closed | tech 复核登记锁内首帧定序与 IVL-001 撤权及重配对的通道直读、唯一注销 |
| BRQ-01 | specqa Spec/QA R1 | major | pre-code 0f0ce2c7 | 缺同请求号跨组在途合并与回执重放控制组 | `b6690172` | closed | specqa 按 domain/ops.rs 复核 IVL-004 在途合并、重复回执及同号异参拒绝 |
| BRQ-02 | specqa Spec/QA R1 | major | pre-code 0f0ce2c7 | 重开无标记临时项缺首组无上传归零及次组隔离 | `b6690172` | closed | specqa 复核 IVL-005 首组接手、封存及倒序清理，保护新组、异主体与正式引用 |
| BRQ-03 | specqa Spec/QA R1 | minor | pre-code 0f0ce2c7 | 两道规格审查未列 BR-02 的安全视角 | `b6690172` | closed | specqa 复核两道规格门禁的 [Lens-Security] 绑定 |

## Verification Results

- 受测版本待锁定。以下是主执行者的基线核验，不计为独立验收。Windows，Node 22.20.0、npm 10.9.3、Cargo 1.98.1。
- `d194c78e` 的 `npm run check:spec`、`npm run build:web`、`cargo check --workspace --locked` 退出 0。吸收 #594 后 `npm run check:spec` 退出 0，原 clients 树 `npm run check:web` 退出 0，静态 14、单元 206、双内核各 58。见 `base-*.log` 与 `main-594.log`。网页原有大分块告警保留。
- `fc0232cf` 的独立网页构建退出 0，`ui-assets.json` 固定比较制品。按 `npm.cmd --prefix clients run test:e2e` 在该导出目录运行两内核 432 项全过（`ui-dual.log`）。原版 `bench:timeline` 三轮，100、1000、10000 条及 20×10000 条每次更新读取 P95（微秒）依次为 28.5、21.5、18.9、5.5，操作计数对照见 `ui-timeline.log`，不覆盖 DOM 或真机。根、原后端 clients、Vue clients 各自在线 `npm audit` 退出 0，均为 0 项，见 `audit-0-*.json`。合并后的依赖及安全结论待检。
- 旧版 `d194c78e` 独立干净导出。两层安装、网页及两程序发布构建退出 0。`base-programs.json` 记录 `target-baseline/release` 的 SHA-256，`auri.exe` 为 `CEF5CC57A5A8282A88E52CEFE00632746817DA04154F06103CE0C79285B0E14A`，`auri-desktop.exe` 为 `70C6EB24E07B5B4F3A58FDCC58F298737F4BBB953AB6B58187B62EDBE8286F59`。在私有新根 `daemon start --foreground`、`status --json`、`stop` 的旧节点独立实测退出 0（`base-node-smoke.json`），不计时。无数据迁移，回退以匹配旧桌面与同版节点、隔离合成根通过前后读写为条件。
- 规划 `394bff9c` 的两项结构检查退出 0（`pre1-{suite,spec}.log`，145 个增量用例）。`node testing/ci/client-consumers.mjs` 六种组合通过。2026-12-16 20:14 +08:00 在线 `npm run check:supply:rust` 退出 0（cargo-deny 0.22.3，四项均通过，`base-supply*.{txt,log}`，核验时效与锁变动后须重查）。Gitleaks 8.30.1 由官方 GitHub Release 资产记录和校验清单双重核对，2026-12-16 20:09 +08:00 核实，Windows x64 压缩包 SHA-256 `d29144deff3a68aa93ced33dddf84b7fdc26070add4aa0f4513094c8332afc4e`。原规则全遮蔽扫描 `d194c78e..394bff9c` 两提交退出 0，完整可达历史 677 个提交，工具报告扫描 668 个，20 条告警，退出 1（VI-004，`base-scan-*.log`）。不对历史命中自行分类。
- 原后端实测使用隔离临时用户目录和合成工程。Codex CLI 0.172.0 的 ACP-038 生命周期、agy 的 ACP-044 initialize、real_acp_new_fields 和 real_acp_matrix 空会话分别退出 0（`base-codex-lifecycle.json`、`base-agy-*.json`）。关闭测试登录及推理开关，不能证明真实回合、个人授权、恢复或桌面 UI。
- WP2 从 Vue 定向迁入 199 个视图、辅助和测试文件，保留同名旧测试。`npm ci --prefix clients --offline` 成功，锁新增 97 个条目，未改变原已解析的包版本。未引入无消费者的 @lucide/vue。两层在线审计、运行许可与摘要检查通过。原 ESLint 9.39.5 有弃用提示。旧生产构建、原 206 个单元与迁入时 ESLint 通过，双内核清单 116 和 432（只列举）。候选构建与类型尚未过，详见 VI-010 与 `wp2-*.log`。
- WP2 预览双内核 4/4，含浏览与卸载。三种构建隔离和负例 3/3，边界、许可与布局等 26/26（`wp3-pre-ui.log`、`wp3-iso.log`、`wp3-iso-static2.log`）。这些检查不替代候选的严格类型检查。WP3 同名双锚主子域、按页退订与原传输及投影 61/61，共享包构建通过（`wp3-before-recovery.log`、`wp3-build-core.log`）。VAPP-003 复现特殊子会话名错误计数，修正计数表与子作用域读取后局部 28/28。`wp3-bench-cti.log` 无整表读、重建、排序与待办扫描，首轮延迟高于原观测，PV6 待同条件复测。
- WP3 `777aa753` 的 P-01 与远端通道改用真实的连接代次和精简回执，复核设备清单。新反例 4 项从失败转为通过，五组单测共 119/119（`remote-{order-red,order-green,combined}.log`）。真实授权设备与远端回归仍待验。
- WP3 `99b0850c` 普通首屏、展开子域、补齐与退订：首轮 `wp3-recovery-red.log` 42 处失败，其中持久化 22 误作已应用 10。修正后共享包、Vue 严格类型通过，投影与主子恢复 92/92（`wp3-recovery2.log`），增补 3/4/7 页、无效重建、缺口与跨页同键后单套 61/61（`wp3-recovery3.log`）。历史夹具迁移 11 套 211 项通过，20×10000 项按每页千项走真实索引，单帧至多 183427 字节。浏览器与原生另验。当时正文回填两个失败项见下轮复核。
- WP3 `fa739884` 详情分段、正文完整读取和草稿保护：VCTX-004 起初立即写入 1024 字符预览，接入后连同跨段 UTF-8、回看与取消 53/53。合计 63 套 813 例通过（`wp3-tests2.log`）。客户端 `check:static` 退出 0（`wp3-check3.log`），修正许可测试缺少 Node URL 导入。候选完整构建和双核待复核，WP4 继续补编辑回退后发送顺序。
- WP3 P-02 至 P-05 核对成功回执和授权摘要，保持相同请求号的未知结果保护。创建与改名、合同夹具 108/108（`remote-ack-order-green.log`）。P-05 文件可用性、详情、原文动作三组两核 32/32（`details-2055-c-e2e.log`）。首次 WebKit 长单行展开超时（`details-2051-a-e2e.log`），限制长行排版、仅最后滚动时读布局后通过。`cargo test --locked -p auriga-protocol --all-features` 45/45，六个客户端消费者通过，调试与测试配置关闭调试信息、增量编译，Windows 同用户所有权（`wp3-contract.log`、`wp3-consumers.log`）。
- WP4 编辑额外反例从 17 项失败至限内、限外与订阅屏障均通过，普通发送、配置共 89/89（`wp4-revision-{red,1}.log`）。先用同一请求号预检显式档位及其失效时的无覆写内容，确认后按仍有效的选项选择一份执行。附件未知不代删，释放失败不保证清理，纯附件提交前展示随附摘要。本轮单元总计 863/863（`wp4-unit4.log`），候选构建已过。测试目录额外严格检查发现浏览器与 Node 环境声明差异，正在复核。
- WP5 D-07 本机就绪优先、否则首个可用远端、手选不被抢占。相关单测 127/127、双内核 38/38（`remote-selection-*.log`）。VI-006 至 009 双内核新增 10/10，加上调整首次目标前提的时间线 12/12，跨宽度锚点偏移两核均小于 1 px。全量双核在复验。
- WP5 主题旧名、列宽 700/660 px、主子步骤计时与四档失败状态。单测从 7 项失败修至 93/93（`details-wp5-2104-{red,unit}.log`），双核专项含 VI-011 60/60。扩展静态检查及类型环境后，clients 锁离线重装成功、根和 clients 线上审计均 0，独立预览和顺逆序隔离构建通过（`wp5-ci1.log`、`audit-wp5-*.json`、`wp5-preview1.log`、`wp5-iso1.log`）。
- WP6 初版 Windows 发布模式候选构建，Vue 网页 SHA-256 `820794adb63d3f113cfc7c961e55ae54271716f63d73e6dde657937b7f37212c`，程序哈希见 `wp5-candidate1.json`。本次仅为测试实例指定独立的网页目录和 Cargo 输出目录，未修改默认打包与 Tauri 配置。原生交互、同根回退与性能另验。
- WP5 `11dff9dc` 同条件视觉对照与 `e11869d6` 架构、状态和映射。`testing/ai-qa/artifacts/20261216-2015/candidate-2111/report.md` 有 133 对图，原动作断言 271/274，3 项滚动裁切偏差保留，补测每核 11/11，VI-006 至 009 原故障未再现。旧协议桥反例单列。VI-013 初始四项失败，聚焦备用面板并修正夹具后，含 VI-014 的静态、构建和双内核专项 86/86 通过（`wp6-stage-*.log`、`wp6-standby-{red,green}.log`）。后一次修订未纳入上述图片。
- WP6 Windows 受控 Codex 实测。`wp6-Loop-3.log` 核对真实窗口、独立节点与驱动身份，创建、文件和大文件、任务区、审批、中止跟随、重开和中断，两次原文及未覆写配置、卡片终态、来源审计、退场均通过。首两轮脚本改正展开控件操作和会话停止导致自动关闭卡片的判定，保留显式裁决来源及两次原生响应断言。连续三次审批通过，重启问题见 EX-02。R-02 原样窗口未提供可用的 WebView2 调试监听，四次准备诊断未取得刷新结论。改用本地隔离的观察页，生产壳不开放调试权限。
- WP6 EX-01 显式候选与生产的资源、摘要和反例测试已通过 5/5。默认入口、Tauri 配置和权限未变，实际 MSI 尚待验。
- WP6 EX-02 后续实测用发行模式普通候选 `wp6-candidate2.json`。`wp6-Upgrade-3.log` 在同一合成根按 d194c78e → Vue → 旧 → Vue 检查新旧会话、历史、实体摘要、两套偏好与可操作窗口，事件数 3 → 6 → 6 → 6。`wp6-Workspace-2.log` 验证真实合成 Git 工程、文件引用、变更、归档、恢复和显式清理。`wp6-Lifecycle-1.log` 验证重复打开、待审批关窗取消与确认、原节点和驱动继续、手动重连及浏览历史无额外驱动。均用真实 WebView2、独立节点、可控驱动。升级组未覆盖安装器、其他平台或真实授权服务。
- WP6 `wp6-Loop-4.log`、`wp6-Approval-2.log` 复验普通候选及三次连续裁决。`wp6-Upgrade-4.log` 同根新旧四阶段，旧记录及受保护数据摘要匹配。事件仍为 3 → 6 → 6 → 6，历史可见 270、178 ms，第一轮超过 200 ms，未证明命中快照且同机有构建负载，不代签 IVW-021。
- WP6 `wp6-Compose-3.log` 6287 与 6290 字节两轮，重读历史预览 1023、1024 字节，编辑完整回填、返回编辑、二次确认、原生回退及实际顺序、见证文件哈希、审计双记录、展示历史只余新轮。首轮离线断言漏计 `turn/completed` 的独立空标记，已改成正文加空标记的精确序列，第二次预检脚本语法失败已修正。`wp6-Queue-1.log` 待审批时三条排入，第四条草稿保留，停止后完整回填，实收仅第一条，三条已取消。上述均用普通候选，未操作系统剪贴板。
- WP6 R-02 `wp6-Refresh-5.log` 使用 `wp6-r02-assets1.json`，普通候选 Web SHA-256 `9050ef7b79be173b3aef713432d64108bd4bdf838db9beb0157ba5dca1a74c8d` 的网页副本仅加独立观测脚本。实际窗口首次及十次刷新后逐次回到三项活动订阅，余十三项每次确认可订可退。旧页退出次数 0 至 10，各页有不同前缀，重复状态更新为零。同一窗口、节点与受控驱动，单次发送和单次审批。交叠、另一会话持续输出另验。未修改原生层。
- WP6 `wp6-Handover-2.log` 交叠页使用专用包装和真实 Tauri 调用。首测 `wp6-Handover-1.log` 将前页实际迟到的更新误记为本页第二个前缀，补实收序号及关闭后帧判定。复跑时五次先释放、五次延迟释放均由新页回到 3/16，延迟组释放前实测 6/16。最后一组旧页有五帧，其中三条会话增量与新页逐序号相符，无重复和释放后新到的旧帧。每页业务监听五个，前页注销调用五次，关窗守护一次，设置快捷键打开一次，审批一次。未核内部监听对象计数或另一会话持续输出，不把观测版当作普通候选。
- WP6 `wp6-Frames-4.log` 真实候选、独立节点与受控下行一轮，追加使已开详情失效。实际重开主、子各 2097188 和 2097191 字节，分段偏移 65535、131071，跨段汉字和尾串齐全。前三次子代理选择控件不稳，改为等待唯一的可操作代理列表行再触发。精确下行边界另以 `wp6-host-frames2.log` 的 4/4 记测试宿主证据，含实时和旧游标 262143、262144、262145 字节、转义标识、同连接旁路与单次交付。
- WP6 `wp6-Maintenance-1.log` 普通候选停用测试驱动的增删与取消、十二项账单、归档后冷态瘦身零候选、诊断、拒绝无效路径、真实备份与同版 CLI 校验、重开查历史和离线账一致。无实际空间回收样本，不执行数据恢复。
- WP6 `wp6-recover-{vue-2,legacy-1}.log` 两套普通窗口分别停机后关闭和明确重连，保持原身份且 ACP 成功。`wp6-{busy,guard}-vue-2.jsonl` 运行中和待审批各一次关窗取消及确认、重开接续，同一节点、驱动、模型和回合，没有新建或恢复驱动，结束锁释放。首轮工具把折叠为文本的会话标题和只带可访问名的选中模型误判为缺失。改为标题与工作区入口相对位置和模型触发器名称精确匹配，有子控件时同时核对。`wp6-attach-{vue,legacy}-1.log` 普通窗口及自动退出的锁、身份和协议三类拒绝各 6/6。均非安装器入口。
- WP6 Windows x64 发行版，默认 `wp6-timing-prod2.json`、候选 `wp6-candidate2.json`，静态模拟驱动 `wp6-timing-drivers1.json` 与测试程序 `wp6-timing-peer1.json`。以 Cargo 实际输出核验架构和导入。测试对端构建会重写同名桌面二进制，已重新构建默认程序对并独立取摘要。首轮 DESK-003 同目录缺历史准备夹具，在独立目录按 SHA-256 配齐三件测试程序后，以 `AURIGA_TEST_DESK_RELEASE_DIR` 指向预先核验的不同程序对，同一套测试分别执行。
- DESK-003（`wp6-desk-{legacy,vue}-2.log`）真实新根、含合成历史重启和活节点热附着各五轮，中位数按旧生产 / Vue 列。首次就绪 973.48 / 958.74 ms，至进程退出 1061.77 / 1042.10 ms，原根重启就绪 477.65 / 441.71 ms，热附着握手 5.83 / 5.85 ms，逐轮最大 7.06 / 6.09 ms 以内。自动退出预算达标。
- IVS-009 普通窗口用 `wp6-window-{legacy,vue}-1.jsonl`。新根旧 1584.0、1571.0、1532.0、1478.0、1457.0 ms，Vue 1503.1、1372.0、1490.6、1608.3、1405.5 ms，逐轮阈值分别三轮、两轮未达，判失败。已有根冷启动旧 751.0 至 945.0、Vue 688.3 至 754.1 ms。热组同一节点，每套普通窗口三组十五次均实收下行，11 次节点退出均确认端点和锁释放。旧脚本只记录数值而退出 0，Vue 脚本在全组后按超限退出 1。普通窗口握手时长见 VI-017。
- NPKG-002 原 CLI 的 500 ms 标准逐轮执行。`wp6-node-{legacy,vue}-1.log` 新根分别 2/5 与 4/5 超限。已单独预热后重测的 `-2.log` 新根旧 539.876、523.864、547.503、586.465、544.759 ms，Vue 554.888、1296.218、473.592、497.791、455.530 ms，仍然失败。重测有历史的原根重启最长 99.867 ms，活连接最长 16.375 ms。两对 CLI 由不同的构建目标目录产生，Rust 源相同。不能把既有波动归因于网页。
- R-02 并发增强 `wp6-Concurrent-4.log`，专用 `wp6-retain-refresh2.json`。第一条受控 Codex 审批未裁决，第二条声明式 ACP 受控输出。首帧出现后十次真实刷新，每页收新片段并返回审批，均为 4 已占、12 空位、12 退订成功，重复通知为零。相同节点和两条驱动未替换，分别只接收一条，最后共 199 段全部按序写入、审批可继续并终结。预检首次遇到 Node 目录链接，改用同哈希的真实路径。另两次在发送前找不到进程，改为先核对隔离程序与环境，首条发出后再检查必有唯一同源进程。此前失败保留。无额外预热、无原生壳修改。
- IVW-021 原生测量独占 Windows x64，使用受控 ACP 及另行构建的监听版。`wp6-Latency-1.log` 初版误按 null 判断合帧后的空终态正文，改核对空串、事件、结束标志、实际轮次和持久化。`-2.log` 收到全部事件但首屏真实失败，详 VI-018。`77b8441e` 后 `wp6-lat-assets3.json` 对应普通网页 SHA-256 为 `d41ad7034138d65919a2b9db4e113e8ace84f64b72609910cec3f92df697a26f`。`wp6-Latency-3.log` 剔除一次预热，20 个样本第 95 百分位 7.003 ms（限 50 ms），零缺失、重复、负时差，21 条回执。重开后历史与侧表 38.2 / 38.4 ms，末轮文字可见 45.0 ms，下一帧 47.2 ms（限 200 ms），水位与边界同为 63。重开前后进程及调用计数相同。该版不作为普通程序、外部驱动或安装包的证据。
- WP4 `3cbdb200` 真实无头宿主和 Vue。`wp6-host-frames3.log` 脚本直测 4/4，`wp6-host-all1.log` Chromium 与 WebKit 共 44/44。含 TSREF-008 主子各约 2 MiB、009 至 010 边界与 7 种受控异常，VTLM-009 首屏和阅读位置恢复。主程序口径另计。
- WP4 `6812505f` 补 IVW-012、013 会话与单轮声明。`wp6-opt-allUnit3.log` 6 个文件 195/195，边界检查 19/19，类型、ESLint、Vue 构建退出 0。`wp6-opts-ui1.log` 14/16，接管夹具生成新代却回冷态历史，客户端正确拒绝切换。按同一代修正主子页，补唯一游标、空草稿、精确带空白正文与请求数。`wp6-opts-ui2.log` 双核 16/16。声明覆盖采用受控合同数据。
- WP5 视觉复跑 `testing/ai-qa/artifacts/20261216-2015/rerun-77b8441e-1797431624409/report.md`。与 `fc0232cf` 分别配对 63 张主图，两内核各 21 组、88 状态。与 `11dff9dc` 同场景操作、边界、焦点与命中一致，无控制台、请求或页面异常。Chromium 136/137、WebKit 135/137，补测对齐后操作另为 11/11、8/8，原失败见 VI-021。
- WP6 `wp6-candidate3.json` 对应 `77b8441e` 网页，Windows x64 发行普通候选桌面 SHA-256 `6e5d94ebe263a382f20de4604fbdd0694ff9a440681bf7f9c91bedaef1c5486a`、节点 `49bcb19273b046a8cb794a2239e95367b04eb195dd5e201496e9cb3f1dff6112`，`wp6-pair-cli3.json` 双文件保留。`wp6-lat-unit1.log` 与 `wp6-lat-read1.log` 补时序变造反例和原始水位、逐帧时间复核。
- R-02 `wp6-overlap3.json` 同源独立观察版。`wp6-Concurrent-5.log` 在驱动摘要变动时中止，重新核对构建来源并冻结受控程序。`wp6-Concurrent-6.log` 10 次刷新，挂起审批与 450 ms 连续流并发。偶数页延后 4 次退订至新页已订阅，使用量 8 回到 4，稳定后空闲 12，监听 5、关闭守卫 1、前缀 1，重复与错误均 0。末次旧页 34 帧，共同区间新旧各 18 个增量标记一致，离线核对 347 段及两驱动各一次发送。无需修壳。
- WP6 `wp6-Acp-1.log` 修正编辑器控件定位，`-2.log` 误将实时结束的可空值套到合帧存储。修正后每轮核对唯一完整空串结束，另核对取消实收。`wp6-Acp-3.log` 冷读零启动、2 次按需发现、6 轮、3 条设置、1 审批、1 中断和 1 重启续聊，队列与审计正常。`wp6-Config-2.log` 两组请求号 1 至 16 及 1 至 2，2 个工作区，8 轮，1 次显式推理参数，未支持时无静默回退。二者为普通壳与受控驱动。
- PV7 `wp6-external-clients1.log` 仓外构建本机与远程最小消费者，`wp6-outside-cli1.log` 从独立普通双文件目录启动，本机通道、同根去重、异根隔离、非交互拒绝和停机通过。`wp6-outside-channel1-{build,shared,ordinary}.log` 重建受控依赖，`external_client::shared::npkg_007_shared_remote_confirms_turns` 与 `external_client::npkg_003_004_standalone_remote_receives_authorized_frames` 各 1/1。未代替实体授权设备和真实安装。
- PV6 `wp6-bench-timeline-{source,vue}1.log` 串行原版 `fc0232cf` 与候选 `6812505f`。四组各三轮，逐帧结果与无索引实现一致。20 个一万条会话中共 6000 帧，索引更新并读取中位数及第 95 百分位分别为 2.3 / 7.3 与 3.3 / 9.9 微秒，候选无索引为 117.6 / 280.2 微秒。索引冷建中位数 1217.2 与 3334.3 微秒。整读、重建、全排、移位与门禁扫描均零，局部变更与通知各 6000 次。保留增量成本变化，不虚设阈值。
- PV6 `wp6-bench-workbench-{source,vue}1.log` 原版和候选各 6/6。两核均完成每会话 100 个标记、5 万文件末端检索、差异定位与变高历史前插，锚点漂移均为 0.15625 px。Chromium 原版与候选冷切换、热切换、输入、帧间隔、文件搜索 P95 依次为 50.6 / 50.3、33.9 / 33.9、9.1 / 5.4、18 / 17.9、35 / 34.5 ms，展示批次 60 / 60。WebKit 对应为 94 / 78、62 / 62、16 / 14、18 / 18、32 / 32 ms，批次 58 / 59，未提供长任务指标。
- PV7 `6812505f` 的 Windows x64 普通发行版 `wp6-candidate4.json` 和独立副本 `wp6-pair-cli4.json`，网页 SHA-256 `c84359594fe4a13c4a6e23c5c54320f7f84bc385157b0cc949fec655821f92e2`，桌面 `2f44d56378c45d0d3c67adf93f781bdf01225dca8c34b71a3f5f86c6e68f3443`，CLI 与上一版一致。`wp6-Upgrade-5.log` 本分支默认 SolidJS 版写入、Vue 写入、默认版回读和再次升级，各阶段数据与身份校验通过，事件依次为 3、6、6、6，候选可见历史 161 / 146 ms。已写入的合成根停机后两版各自动重开 5 次。默认版首次就绪和总耗时中位数 433.64 / 521.68 ms，候选为 401.01 / 477.46 ms。自动退出结果与普通窗口逐轮交互分列。
- VI-021 进一步用 `vue-layout-regressions.spec.ts` 在 390×600 从跟随底部开始以真实滚轮首次上滚，记录按钮与滚动区域、浮条的可见交集。鼠标分支滚至可见区域中心，键盘分支通过定位待办和 Tab 聚焦，不再以鼠标修正后按 Enter。两条路径均恰一次网页确认，保持阅读位置与焦点。`wp6-v04-actions1.log` 初版 4/4，`wp6-v04-actions2.log` 加强后整组 18/18，类型与 ESLint 通过。保留首滚可读高度变化和原脚本失败，不用补测代签。
- PV5 `wp6-paste-assets1.json` 同源网页、独立测试按钮和受控 Codex。`wp6-Paste-1.log` 移除后检查工具条自身仍含合成样本名，改为只排除面板的同名固定按钮。`wp6-Paste-2.log` Windows WebView 用合成粘贴事件提交。16 MiB 加 1 字节被拒绝且无暂存文件，移除后文件数 1 回 0，随后纯文本附件、带正文图片、纯图片三轮，逐字节核对真实驱动输入、摘要、大小和同一会话的正式引用。`wp6-test-probes1.log` 测量与粘贴控制脚本 5/5。此项不操作系统剪贴板，不覆盖原生选择器、真实模型或 BR-02。
- IVS-009 以 `wp6-pair-cli4.json` 固定的普通候选运行 `wp6-desk-vue-3.log`，DESK-003 新根五轮就绪、总时长和热附着握手中位数为 961.37 / 1049.96 / 5.74 ms，停机后已有根就绪中位数 372.24 ms，通过。`wp6-vue-start1.log` 独立重建使用同一网页和 CLI，桌面 SHA-256 `fa831e24fed99d16fc8f94a47d95117aa38c6d65e32a7ceba8bf226c45a10b68`，自动退出组为 1043.86 / 1141.48 / 5.74 ms。重建后 `wp6-candidate4.json` 的原目录已变，使用验过哈希的保留副本复验。
- `wp6-window-vue-2.jsonl` 普通窗口仍使用保留副本。新根实际交互 1508.53、1430.77、1423.49、1468.10、1434.00 ms，首轮超限，整组失败。已有根 750.56、686.77、687.92、693.33、705.71 ms。热组实际业务交互 604.11 至 636.94 ms，精确握手不可取得，VI-016、017 保留。未改变 1500 / 300 毫秒预算。
- PV1 `wp6-framework1-{suite,spec}.log` 活动变更结构 145 例和全库校验通过。原版 11 个原生测试入口全部定向迁入，保留回收脚本并适配其余十个，另补本机试验与校验工具。`wp6-v04-type1.log`、`wp6-v04-lint1.log` 通过。原生脚本语法及空白检查另行执行。
- PV2 `f4dd4e66` 根与 clients 实时 `npm audit --audit-level=high` 均 0 项（`audit-wp6-f4-{root,clients}.json`），`wp6-f4-supply.log` 在线 cargo-deny 对公告、禁用、许可证、来源全部通过。完整 Git 仓库 `--root --diff-merges=separate`，增量 25 个提交 1 项，全历史范围 700 个提交，工具报告扫描 691 个、21 项。扫描失败详 VI-023、VI-004。
- PV5 `wp6-pair-cli4.json` 复验 `wp6-Config-3.log`，两进程序号连续，8 轮中仅显式选择的一轮带推理参数。`wp6-Acp-4.log` 2 次发现、6 个提示、3 条设置、1 次审批、中止和跨重启恢复全部通过。两个组均走 Windows 真实双进程和受控驱动。VI-022 首轮数据已清除且无法重建，保留原结果。
- PV1 至 PV3 `fc8034a1` 干净检出对应工作树，避免改共享 Git 钩子，以 `HUSKY=0` 在根与 clients 两层分别 `npm ci --prefer-offline --no-audit`（`wp6-ci1-*.log`，129 与 304 包）。锁无差异，在线审计另行执行。`wp6-final1-{suite,spec}.log` 145 例映射与全库结构均通过。`wp6-final-web1-full.log` 静态 26/26、单元 936/936、构建隔离 3/3、SolidJS 双核 116/116。Vue 498/502，退出非零。问题详 VI-024。`wp6-final-web1-{preview,vue,iso}.log` 另行构建和隔离校验通过。
- `wp6-origin2.log` 重新只读核对，三方远端仍为冻结版本，未推送整合分支。`wp6-Loop-5.log`、`wp6-RestartApproval-3.log` 使用 `wp6-pair-cli4.json`，实测真实窗口和节点，受控 Codex 小文件与大文件读取、任务、审批、停止跟随、重开与中断、重启裁决均通过。
- IVS-011 Windows 缩放 150% 的 `Lifecycle -WindowButtons`，普通及最大化均为 153 物理像素（102 CSS 像素），距文档右边和上边各 0，三个操作区排列、最大化、还原、最小化和复位成功。工作台关闭按钮两次均出现唯一确认，取消保留待办，确认后重附着同一节点与驱动，随后明确停机、重连、冷读。系统关闭见 `wp6-Lifecycle-1.log`。系统拖动、平台输入法、真实剪贴板、原生选择器和其他操作系统另列未验。
- PV4 `d10df356` 的 Windows MSVC x64。独立 `target-final` 使用 CI 的 `windows-owner.ps1`、rust-lld、调试符号与增量关闭。`wp6-final-rust1-{fetch,cli,consumers,check,build,proto,full}.log` 对应锁定拉取、仅节点、仓外客户端 6/6、整个工作区检查、`npm run build:rust`、协议库 45/45 和 `npm run check:rust` 均退出 0。后者包含旧页面、格式、全特性 Clippy 和各层测试。`wp6-final-rust1-totals.json` 汇总 89 条标准结果，2,180 次通过、50 次忽略、无失败，按目标及用例名去重 1,392 项通过、46 项忽略，另 3 个自带运行器的程序 34 项通过。单独运行的协议库不累加，忽略项与 IVW-018 业务失败不计通过。运行后段仅编辑 ACP 测试脚本与测试指南，未修改 Rust、网页、构建和锁文件。
- PV2 `audit-wp6-done-{clients,root}.json` 实时审计均 0 项，`wp6-done-supply.log` 的 cargo-deny 四项全通过。`wp6-d1-scan.json` 逐个核对 `d194c78e` 的提交、规则、文件、行号，17 项通用密钥和 3 项私钥分类均在整合历史中。`wp6-final-scan-{delta,all}.log` 记录 `d10df356` 增量 1、全历史 21，两者退出 1，见 VI-023。`wp6-done-isolated.log` 组包选择、延迟、合成粘贴的脚本回归 10/10。
- PV5 `wp6-Acp-5.log` 普通 Windows 候选 `wp6-pair-cli4.json` 和独立受控 ACP。保留原 6 轮并在同一会话恢复后新增一次审批。两进程各自使用请求号 9001，第一次选择数字 42，再选字符串 `allow_once`，逐帧实收、选项类型、两张不同编号的卡和两条对应审计均相符。合计 2 个探测进程、7 个提示、3 次显式设置、2 次裁决、1 次中断、1 次恢复，重启查看历史不唤醒，结束时 4 个驱动进程均退出。EX-02 的双轨跨重启验证完成。只扩测试与指南，未改后端。
- `3be20591` 的 `wp6-final-web2-{full,preview,vue,iso}.log` 已依次通过 `check:web`、两项构建和逆序隔离。静态 26/26，69 个文件 936/936，构建隔离两次各 3/3，旧生产 116/116，Vue 502/502。Chromium 和 WebKit 各含旧 58、Vue 251，VSMS-007 的四处已复验。`wp6-final-web2-anchors.json` 仅索引行号。Vue 入口主脚本 636.70 kB，保留分块提示。`wp6-source-compare1.json` 对照源端 115 个 Vue 文件，69 项相同，46 项适配，未缺文件，新增 14 项。旧生产源码 124/124 未改。两端 `clients/tests` 原有 88 和 48 条路径均在。
- `wp6-extra1-{desk002,plat104,plat111,wgit,two-nodes,retain}.log` 追加运行的默认忽略项均命中一例且通过。涵盖前台节点断连、进程交接、句柄与内存、真实 Git 截止、双宿主签名恢复 TSREF-007 和受控 NPKG-013。末项是外部独立客户端，同一设备身份与历史，范围 206，撤权成功。没有操作安装服务或真实授权设备。
- PV5 `wp6-real1-*.json` 复用本次 Cargo 构建的真实节点测试程序，使用新建空用户目录、关闭登录及推理。Codex CLI 0.172.0 的 ACP-038 生命周期通过，缓存测试失败见 VI-026。agy 1.5.25 的 ACP-044、`real_acp_new_fields`、`real_acp_matrix`、`real_acp_session_modes`、`agy_empty` 各命中一例并通过诊断。新建和恢复各四个模式。直接 Resume、Load 与宿主三组关闭前均为 plan，同一原生 ID 恢复均为 default，实际原生值匹配，不得视为设置保持或真实推理成功。
- PV6 `wp6-soak1.log` 运行 5.9 分钟，IVW-022 Chromium 159.0.8154.6、WebKit 27.2 各 30 区间加起点。分别完成 662、508 个循环，读取历史页 6,630、5,090，最大漂移均 0 px，规定重测后旧样本存活均为 0，各释放 21 份历史，Playwright 4/4。Chromium 回收后堆从 11,749 到 13,183 KiB（最高 13,275）。WebKit 未提供堆，网页进程专用内存从 505,944 到 532,504 KiB，区间 436,012 至 834,396。见 VI-027，不推定未设的内存预算。
- VI-021 `wp6-matrix3.log` 和 `testing/ai-qa/artifacts/20261216-2015/rerun-0f0ce2c7-1797437313970`。同条件 V04 的原点击坐标仍在两核落空，WebKit 未裁剪矩形仍有 1212 平方像素相交，原组退出 1。调整至可见中心后，原 Vue 两内核在 390 和 1024 仍有遮挡，390 未触发单次操作且跳底。候选在两核的 align390、align1024、hover 均无失败。两组保留各自结论。
- WP8 编码前在 `b6690172` 的 R1 五项复核关闭，`0e0a465a` 的两位独立 R2 均通过。`wp8-prer2-{suite,spec}.log` 150 例、本仓 376/376 场景映射。尚无产品验收结论。
- EX-04 `89702aa0` 后先只收紧 `driver_model_permission_switch/bindings/owner.rs`。`wp8-red1.log` 的 DREG-005 已在旧连接归零且旧通道仍开时查实新图写入，清理后 `survived=false file=false`，硬断言失败。HINTG-008 等通道结束后重连成功。修后 `wp8-loop1.log` 两者都存活，驱动实收各一次，重开后两份正式引用保留，未认领余项由当前组回收。
- EX-04 编译轨迹。`wp8-{side1,lib1}` 发现未启用语句缓存，改为事务内一次预编译、逐标识绑定。`store1` 与 `side2` 的 SQLite 夹具改用 i64，修正 WebSocket 结束接口。`lib2` 原执行体夹具改传携带归属的提交上下文。`storelint1`、`clib1`、`lintall1` 的断言、分号、默认值和调试输出问题已修正，失败时不打印附件数据。`wp8-cdef1.log` 默认节点库通过，`wp8-lintall2.log` 两个 Rust 包全目标全特性 Clippy 通过。
- EX-04 `wp8-storeall3.log` 展示库全部 61 项通过。IVL-002 在写线程内暂停第一项，确认第二项成功入队，交换次序后重复旧清理均为 0。包含同毫秒、同标识、先行上传、提交资格与撤回、倒序清理、无标记旧行、失败回滚、过期与文件删除重试。`wp8-layer1.log` 节点分层 7 项、依赖规则 19 项通过。
- EX-04 `wp8-loop2.log` 56 项。DBND-007 原五秒窗口、阻塞池、有界队列、撤回、提交、停机和最早过期；另含旧清理已提交但回调未返回时重连，以及正文已到、旧清理先完成后才执行的排队上传。`wp8-loop3.log` 端到端 IVW-018 的双向真实交叠均通过，新增的三条 IVL-004 在途用例因测试标识不足 16 字符而未进入屏障。保留原协议校验，改用合法合成标识后 `wp8-loop4.log` 3 项 10 组均通过，覆盖释放、直接发言、排队、追加、外部接管与冷恢复。每组两个同参等待者、一个同号异参和一个独立新请求，旧请求无迟到交付。
- EX-04 `wp8-routes1.log` 定向筛选 54 项，包含 IVL-001 至 004、IVW-017/018 和 DREG-005。授权被撤销与重配对分别在登记及有效性复核后停住，直接读通道到结束并核对唯一注销。欢迎发送失败也核对有无存活对端。真实本机 IPC 与回环 HTTPS 都先于控制连接上传，并在旧正文到达前断连。新旧同标识与空档两种分支均核实旧任务被拒绝、受控 ACP 实收正确图片且只能认领一次。单写线程双向交叠由两项调用同时在途、第一项持有写线程、第二项确已入队证明。另一主体保持在线，另一会话正式图不变，每次均核对实际提示、启动和单轮选项、重开后引用。
- EX-04 `wp8-drivers1.log` 37 项通过。覆盖 Codex 与标准 ACP 附件、内嵌与独立停机、下行预算、队列取消与孤儿回收。两个仅供发布构建诊断的 HINTG-015 忽略项未计入。重放夹具中用测试授权在当前组转正，不再用无分组的存储入口处理已分组的新图。`wp8-internal1.log` 四项另含内存写入点及首次轮询前已断开的命令。各筛选范围有重合，不跨日志相加。
- EX-04 `wp8-reopen1.log` 的 IVL-005 从授权旁路先传、节点无控制连接关停、原目录重开开始。首组只建连并退出，第二组及连续重连的第三组均无法认领或释放原图，按序和倒序都准确回收，最终保留两项正式引用与异主体图。IVL-002 连续 32 次验证首组未完成时隔离及全部完成后无历史清单。HINTG-015 在主线程停机时覆盖直接发言、队列、追加各自提交成功与失败以及对端恢复/阻塞的 12 个组合。`wp8-lintall3.log`、`wp8-fmt1.log` 全目标 Clippy 和工作区格式通过。复跑用 `cargo test --locked -p auriga-node --all-features --lib --test driver_model_permission_switch --test m4_remote_gateway_and_tls -- ivl_ ivw_018_ dreg_005_reconnecting hintg_008_owner hintg_015_stalled_admin --test-threads=1 --nocapture` 与 `cargo test --locked -p auriga-transcript-store --all-features`。Windows 需先按仓库准备独立测试目录和同构建受控驱动。
- `48c5aefa` 修后 `wp8-draft1.log` 的 85 项通过。IVW-018 模拟迟到的旧上传成功、失败及释放应答，新草稿复用同一标识仍保留新正文和新附件，只有用户明确提交才有一次新指令。`wp8-draft-{lint,type}.log` 与 `wp8-pscheck.log` 验证类型、静态约束和桌面用例语法。仅补验证，无前端产品、原生或后端改动。
- 同版 Windows `wp6-rel1-{perfbuild,daem,sess,idle,stream}.log`。DAEM-006 失败，五个新根启动依次 516.72、655.35、510.67、521.35、440.57 ms，四轮超过 500 ms（VI-016）。正常停机 62.13 至 90.60 ms，空闲常驻内存 17,313,792 字节，CPU 0.000%。首段失败后单独执行 HINTG-015，下行 P95 3.044 ms，强制回收 553.41、556.10、576.29 ms，均排空，保留 DAEM-006 失败。SESS-013 冷快照首屏 7 ms，DAEM-012 两组各五次独立启动，运行锁保持，空闲回收与排空通过。均为发布配置的节点测试，非安装程序。
- `wp6-install-check1.log` 的 `testing/ci/windows/check-installation-state.ps1` 通过。仅核对合成安装记录、维护拒绝与脱敏，不涉及真实安装事务。
- IVW-018 `wp8-paste-assets1.json`、`wp8-retain-paste1.json`、`wp6-Paste-3.log`。Windows 发布构建，修后节点 `d2278fc1…`。Vue 原始资源 `c8435959…` 和仅供测试的粘贴副本 `5a332c32…` 与修前逐份匹配。真实 WebView2 窗口暂存后退出，原节点和受控驱动持续运行。新窗口不等待清理直接上传另一张图片，正式文件仍在、旧暂存文件消失，新图认领成功。文本附件、图文、纯图三次实收均按原字节，无额外唤醒、恢复、覆写或重发，离线复核临时记录归零。此项在真实窗口内由合成粘贴事件输入，不接触系统剪贴板，不代替物理选择器与安装态。受控并发定序和旧应答对新草稿的反例另见 EX-04 及 `wp8-draft1.log`。
- `wp6-origin2.log` 复核 origin 三个分支与 Handoff 中的采用值一致。`1407b066` 为附件客户端反例与 Windows 重测脚本，不改产品。以下普通供试程序由同一干净提交 `1407b0668f89713c2f4681ebff8a4b8aad2c62ff` 导出。测试副本只引入运行器，不替换程序内资源。
- PV7 按[打包指南](../../../testing/guides/windows-node-desktop.md)在工作树外 `msi1` 的独立目录构建，参数 `--samples --offline --jobs 8`，仅候选另加 `--vue-candidate`。`pkg-vue-{a,b}.log` 的可信 assembly SHA-256 依次为 `a128486576744821340ad350236896d2c8296b0ed4aa16ec0a8ac4d098d3fc6d` 和 `4d9c243e725f5e604db9214969738efa6c5ee2138e6b60e0239f1b38c89094d7`。`pkg-verify-read-vue.log` 和 `pkg-read-vue-{summary,bytes}.json`，两次网页同 `c8435959…`。节点 23 字节、桌面 24 字节不同，均限文件头和三项调试目录时间戳、符号文件标识，代码节相同。原始程序和 MSI 摘要分别保留，未宣称二进制相同。
- 默认 `pkg-solid-{a,b}.log` 的可信 assembly SHA-256 依次为 `fee24f2b4a1c4a5f0b5a206ad816fb599e56ee7392a3076eac32f5a3538f8dae` 和 `a98ca82d8df0f9100383dad7102c595a578e308594d22213840cf17323a77a7e`。`pkg-verify-read-solid.log` 和 `pkg-read-solid-{summary,bytes}.json`，两次网页同 `26f5d464…`。节点和桌面分别有 24 字节不同，均限相同位置的时间戳与调试标识。`wp6-entry-guard-solid-1.log` 与候选相同条件，活动入口、冲突、关窗与进程存活检查通过。
- 四次均按构建记录在独立目录核验，每次各 15 个 MSI、27 个输入反例、9 个表结构反例，另有 11 种模拟事务和 10 种事务日志故障。`pkg-{solid,vue}-facts.json` 核对每个入口两轮 30 个不同包标识、解包字节与对应来源、替换和缺失程序、异源提交拒绝。`pkg-{solid,vue}-wrong-anchor.log` 分别用另一构建的摘要核验，均被 `assembly-anchor` 拒绝。`pkg-verify-reject-{old-as-vue,vue-as-old}.log` 双向均按 `wrong-workbench` 拒绝。没有在本机实际安装或修改已装产品，IVS-014、015 保留未验。
- 候选 A 的普通样本 MSI `eac67e6321d150258da4f2f2034e9c9683fe7d7d3a5e5b05c3c0ed66c64b464b`，实际解包仅 DesktopExe 与 NodeExe，分别与同一对输入 `210a1f1d…`、`c400e451…` 一致。`trial-vue-a.json` 是解包后独立同目录双文件的清单。`wp6-entry-guard-vue-1.log` 开发布局的活跃入口冲突、存活和关窗后单一节点通过。`wp6-Lifecycle-4.log` 和 `wp6-Loop-6.log` 由普通 WebView2 复核取消关窗、重新附着、停机后显式重连、历史回读、文件、两轮实收、审批及中断。下行程序受控。
- VSMS-008 `wp6-Empty-{1,2}.log` 在原候选、修后实际解包程序各一次，全新空根。切换目录、会话、归档和设置后仍无会话、工作区、历史或附件。关闭窗口后同一节点应答，停机后无驱动启动记录。`wp6-empty-controls1.json` 两个已有数据根均被空库检查拒绝。
- IVW-016 `wp6-SharedQueue-4.log`、`wp6-SharedApproval-1.log`、`wp6-SharedQuestions-2.log` 与 `wp6-SharedChild-3.log`。四个独立根，每根同节点两扇窗口，各自使用独立配置。自动化调用均实测交叠，开始间隔依次为 0.035、0.136、0.007、0.011 ms。服务端串行处理，核对双端结果、停机后双库和原生报文。末位只接收一个，取消三项均未下发。主子审批各一个有效结果，多题保留重复标识区分，另核对取消和跳过。详见 VI-028 至 030。
- `wp6-SharedChild-4.log` 在第二次构建的候选 B 加严核对后，两端详情各有 1 个实际待审批标记、0 个裁决动作，主画布各 1 个允许操作。两项调用交叠，开始间隔 0.011 ms。子审批与跳过结果和单次实收通过。
- VEXT-001 至 003、IVW-016。`wp6-ExternalSend-1.log` 受控 Codex 读两页、预览一次、恢复一次，含对照会话共两轮，没有预览正文回灌。仅登记有 VI-032。`wp6-vext-probe1.log` 用已有的 `target-final` 无头测试程序和隔离根定位，不作为修后验收。在 `1407b066` 干净导出目录按原锁离线安装，`wp6-vext-red1.log` 新测 11 例中 10 例不符，其中两个有效空首屏未打开，其余为请求断言。`wp6-vext-{green,cross,strict}1.log` 修正后 4 文件 181 例、其余 9 文件 169 例。收紧空游标为显式 null 后 11 例通过，不重复计数。`wp6-vext-{type,lint,build}1.log` 通过。只改 Vue 动作与验证资产，不改协议、原生或后端。
- `wp6-vext-cross-host1.log` 单独导出修复后的候选，复用已核对摘要的 `target-final` 测试对端和受控驱动。Chromium 和 WebKit 各一次真实宿主仅登记、空页无游标订阅、首条消息的实际收取与落库核对通过。既往测试对端不能替代修后节点的同版复验。
- `wp6-vext-main{,-types,-lint,-stat}.log` 本树候选、测试类型、定向 ESLint 和 Vue 边界 7/7。`wp6-source2-links.json` 在入库前核对 31 份文档内 1143 处本地目标，未发现缺失或锚点失效。分批记录以 `git log --oneline d194c78e..HEAD` 和本节为准。
- `8ab6e363` 关闭客户端仅登记问题的双核路径，并纳入双窗口、空宿主和原生接管验证。`wp8-candidate-web1.json` 的六份候选资源与预先导出验证的一致，SHA-256 `9a2cfe9a612729eeac09db0e22a8801cc53982e471b267bfb64a4c0998852292`。`wp6-actual-links.json` 在该提交核对 31 个变更文档中 1145 个本地目标，未发现缺失。
- `wp8-host-all.log` 由本树 Cargo 离线构建实际无头宿主和驱动夹具，测试替代原生壳，加载真实候选。`playwright.host-vue.config.ts` Chromium 与 WebKit 各 23 项，共 46/46。包括原文与上行帧、撤回、历史换代、阅读位置以及 VI-032 无游标订阅后第一条真实消息的单次交付和落库。`wp8-direct.log` 由 `playwright.host.config.ts` 直接核对含封装 262143、262144、262145 字节的实时与旧游标回放，及转义后订阅标识的最大滞后通知，共 4/4。
- `wp6-cut-03.json` 仅用于清退准备。源分支工作台 160 个用例编号在现有 56 个与本变更 150 个定义中均可定位。原对照未单列的 7 项已补齐，56 项均可追溯。旧生产目录 124 个文件，Vue 129 个，共享客户端 9 个。69 个单测文件中 23 个依赖旧实现，4 个独立，42 个面向 Vue。旧端与 Vue 端到端文件分别 11、37 个。实际安装与锁中仍有 `solid-js` 1.9.20、`@kobalte/core` 0.13.15、`vite-plugin-solid` 2.11.17、`eslint-plugin-solid` 0.20.1。静态解析另有两处测试模块引用编译产物，已核实两份生成文件存在。未删除旧断言或切换默认入口。
- `wp8final-scan-{delta,all}.log` 在 `8ab6e363` 按原规则只提取计数。Gitleaks 8.30.1 对 36 个增量提交与包含旧历史的整段分别报告 1、21 项，均退出 1，数量与 VI-023 相同。没有重写历史或调整豁免。
- PV6 Windows 资源严格验证 `wp6-cycles1.log`、`wp6-cycles1-summary.json`（`8ab6e363`）。Release 九轮都完成并释放锁，底层 Rust 用例 1 个通过、152.99 秒。预热后编号 2 的基线为 13 条线程和 143 个句柄，编号 3 至 8 的线程数为 13、15、15、13、12、13，句柄数相对变化 +1、+3、+3、+1、−1、−1。固定的六条共享线程身份未变，但编号 4、5 各多两条运行时线程，末轮出现一条替换旧线程的无名线程。按存量 HINTG-Q02 的严格资源判据脚本退出 1。不能将底层退出 0 当作资源通过，也不足以判定持续泄漏，见 VI-034。
- PV6 `wp8-desktop-tools1.json` 固定重建的 Release m3_desktop_shell 和两件驱动夹具。用 `trial-solid-a.json` 所指已核对的旧入口实际解包对，`wp8-solid-run1-desk.log` 的 DESK-003 通过，冷启首次就绪与总耗时中位数为 1034.35 和 1129.47 ms，热附着握手中位数 5.75 ms。`wp8-solid-run1-window.log` 去掉自动退出后，新根 1439、1401、1379、1384、1385 ms，原根冷启 824、803、713、810、706 ms，热组业务交互 705 至 829 ms，首两组本轮逐项通过。15 次实际操作和 11 次退出锁及端点已核，普通窗口的精确热握手仍未取得。保留 VI-016 原失败。
- IVS-008 `wp8-solid-run1-node.log` 首个独立组按 NPKG-002 实收管理状态，五个新根 506.622、536.979、505.195、490.574、552.676 ms。脚本只测量，退出 0 但有四轮超过原 500 ms 硬门槛。原根复启 71.189 至 90.119 ms，活节点管理附着 10.684 至 16.031 ms。
- VI-021 `wp8-seat-install1.log` 在 `8ab6e363` 的隔离导出按 clients 锁离线安装，原候选六个静态文件摘要与 `wp8-candidate-web1.json` 逐件一致。`wp8-seat-red1.log` 两核鼠标及键盘共 4 例均显示首次上滚使阅读区底边从 497 降至 457 px。先仅固定留白时原点击恢复，`wp8-seat-trial-v04.log` 中 WebKit 在 95% 滚距仍有一个未裁剪按钮矩形与浮条相交 1212 平方像素。按钮中心在 456.8，仍可操作，但下方只距浮条 2 px，点原按钮下半部可能跳底。`wp8-seat-red2.log` 校验半个操作高度，四项均为 2 < 17 px。
- VI-021 仅有待办时按控件高度预留按钮下半部。保持浮条的尺寸、位置与出现条件，其他会话无留白变动。鼠标环境下，相对已显示的旧浮条，阅读区少 17 px，去掉原底内边距 4 px。`wp8-seat-green-{vue,tests,lint,layout}2.log` 构建、测试类型、ESLint、双核布局 18/18 均通过。保留原始点击和未裁剪判据，鼠标新回归首滚即按原坐标点击，键盘仍用定位和 Tab，实收都只有一次。`wp8-seat-trial-v04-2.log`、`testing/ai-qa/artifacts/20261216-2015/trial-seat-8ab6e363-1797444785734/` 中原动作只另指定试验资源路径和输出目录，脚本和合成输入哈希经复核。每核 hit 1/1、gates 14/14。390×600 首滚后阅读区底边 440、按钮中心 415.8、浮条上边 459 px，命中自身，矩形无相交。原 Vue 同条件对照的问题继续保留。
- WP6 `pkg-vue2-a.log` 在 `8ab6e363` 从干净提交验证中间版，独立 assembly SHA-256 `3667150289817c0f6cbd6e4ed55c6aa0d6f07e4e650f723ad155d3e68630211a`，15 个 MSI、27 个输入反例和 9 个表结构反例通过，网页同 `wp8-candidate-web1.json`。从普通 MSI `0140b1cec8205693af4fd3e7d73845bdecb5e9ce9611a8650180ea6bd0f1b11b` 核对实物 `trial-vue2-a.json`，独立节点 `248a9421…`、桌面 `87dd5fbe…`。
- `wp6-External{Register-3,Send-2,Preview-3}.log` 对上列实物使用三个隔离根，普通 WebView2 双进程和受控下行。均读取两页且预览一次，恢复数 1、1、0，含对照的总回合数 1、2、1，会话数 2、2、1。VI-032 原两次失败路径的实际回归通过。仅登记未发新回合，带消息接管只发一次，纯预览未登记。未代签已授权厂商账号。当前批无后端、协议或打包改动。
- VI-021 合回本树，组件与用例逐字核对隔离试验，`wp8-seat-confirm-{vue,preview,types,lint,guards}.log` 候选、预览、测试类型、ESLint 与 7 项边界检查均通过。后续仅复核受影响路径。
- `5d72d325` 仅调整 Vue 阅读区有待办时的留白并强化回归，不改后端。`wp8-candidate-web2.json` 的 6 个文件与隔离试验逐一一致，网页摘要 `8acecaf12eb4022e17d35db35bedf60f5a25c6ba041f167b890ae3f85b8cf011`。`wp8-seat-replay.log` 在干净提交按原动作重放 V04，`testing/ai-qa/artifacts/20261216-2015/rerun-5d72d325-1797445147586/` 的 hit、gates 及对齐、悬停对照在两核均无候选失败，保留原版反例。`wp8-seat-both1.log` 布局、列宽、时间线、审批和子代理 60/60。VI-021 的开发修复已按原判据复核。
- `trial-vue3-a.json` 从干净构建的普通样本 MSI `a51a79e3f477e831d825be91a0b901fa6eb5519ae626d2e7c2baa9fdd71e7a6a` 提取，节点 `808ed876…`、桌面 `d11e41e5…`。`wp8-entry-guard-current.log` 活跃占用和退出后唯一节点通过。`wp6-SharedApproval-2.log`、`wp6-SharedQuestions-3.log`、`wp6-SharedChild-5.log` 在此对二进制上复核与待办相关的双窗口操作。调用交叠，分别相差 0.003、0.021、0.014 ms。两端裁决一致、重开历史与下行一次性实收通过。子域详情只读，主画布可操作。
- PV4 跨平台补证（`5d72d325` 主执行者，2026-12-16 18:21 至 18:33 UTC）。`wp8-available-platforms.json`，本机为 Windows x64，无已装 WSL 发行版、Windows Sandbox 或本轮专用可回退安装机。Linux x64、macOS ARM64 已有 Rust 1.98.1 标准库。按 #594 仅复用后端专项保留的固定版本发行输入，在 `D:\auri-vi-20261216` 下隔离复制、解压、编译与执行。独立结果不可继承。
- `wp8-zig-verified.json` 对照 ziglang.org 官方索引核验 Zig 0.17.1 Windows x64，`wp8-guest-fetch.jsonl` 记录各权威下载地址、时间和文件摘要。以 Debian 官方发布密钥和归档密钥核验 trixie 13.8 固定发行的 InRelease，三签均有效。初次使用 Windows 绝对密钥路径被 Git gpgv 拒绝，改相对路径。通过签名索引验证 Packages、内核清单及 258 个原始包。`wp8-guest-{signatures.log,debs.json,pcs.json}` 分项保留。Windows 同名目录和符号链接解压失败改用独立子目录及同源目标的实际内容。pkgconf 3.0.11 对照 MSYS2 1~3.0.11-2 发布摘要和包内硬链接目标，重建 172 个目标配置，未设空库或绕过库版本检查。
- `wp8-cross-dev1-{backend,desktop,default}-{linux,mac}.{json,jsonl,log}` 与 `wp8-cross-inputs.json`。按 `cargo check --locked --offline --target <target> --all-targets`，11 个后端包启用全部特性，`auriga-desktop` 分默认和全部特性。每平台后端 78 目标，两次桌面各 22 个本地目标，其中桌面包各 9 个。6 组退出 0，默认无 in-process，全特性才含。核对当前工作树、编译器输入、Linux WebKitGTK 2.52.6 和 GTK 3.24.49 的实际查询目录。交叉检查没有在目标平台运行桌面。
- 交叉检查的 ts-rs 仍提示一项 `deserialize_with` 属性无法解析，未编辑生成物。`wp8-guest-elf1.log` 首轮以 link.exe 命名的适配器被 rustc 当作直接链接器，Zig 无法解析 `--as-needed`。核对程序摘要，沿用同一适配器的 linux-gcc.exe 名称，按编译器调用。`wp8-guest-elf2-args.json`、`wp8-guest-elf2.json` 记录原依赖锁、7 个 Linux 可执行文件及摘要。QEMU Windows 20260811 安装文件经 qemu.weilnetz.de 所列 SHA-512，解压工具 7-Zip 26.06 经发布方 GitHub 记录核验，只解压运行，无安装。
- `wp8-guest-probe-run.log` 中 BusyBox 的 ps 不支持 -p，改用包内 /usr/bin/ps。`probe2` 通过。`wp8-guest-lease{1,2}-{manifest.json,run.json,run.log}`，QEMU TCG Debian 6.12.117+deb13-amd64，仅回环，无磁盘挂载和宿主目录，普通用户，内存环境随关机销毁。第一组 IVL 展示库 10 项、节点库 5 项、远程和本机旁路 2 项通过。另 15 项均未启动宿主，退出 101。`lease-diag{,2}` 确认 `receipts.rs:512` 平台密钥保管，客体无桌面密钥环。只在一次性来宾采用[Linux CI 测试配置](../../../.github/workflows/ci.yml#L144)，15 项原样复验全过，分组为 5、3、5、2，含 DREG-005、HINTG-008、IVW-017/018、迟到事务与正式引用。合计覆盖 32 项。未变更产品或宿主用户环境，仿真不计 Linux 原生通过。VI-015 后续仍按三平台和独立证据判定。
- `wp6-Upgrade-6.log` 使用上述普通 MSI 的解包对和独立保留的 `d194c78e` 成对程序，在同一隔离根完成旧→候选→旧→候选。实际 UI、身份、历史、备份和受控下行均通过，四段分别保留 3、6、6、6 个事件。两次进入候选时 147、167 ms 可见历史。自动退出条件下既有根各五次，基线与候选首次就绪中位数分别为 537.79 和 431.36 ms，不代替安装事务或普通窗口实测。
- PV6 `wp8-solid-run2-node.log` 与 `wp8-vue-run1-node.log`。另组预热后普通独立节点新根原入口 555.846、534.524、522.298、536.955、527.875 ms，候选 532.490、501.423、524.103、595.393、484.003 ms。分别 5/5、4/5 超过 500 ms。两套入口的 Rust 源相同。脚本退出 0，逐轮指标失败，VI-016 继续保留。未转换保护方式，也未修改启动逻辑。
- `wp8-vue-run1-{desk,window,recover,active,approval}.log`，候选 DESK-003 五轮冷启首次就绪及总耗时中位数 1021.94、1106.45 ms，热附着握手 5.94 ms。普通窗口新根分别 1570.70、1447.29、1576.03、1406.30、1423.49 ms，2 轮超限，原脚本退出 1。原根冷启 720.00 至 790.86 ms，热组只复用一个节点，实际交互 636.40 至 661.87 ms。三组共 15 次可交互，11 次退出均确认端点关闭和锁释放。VI-017 普通窗口精确握手仍未知。手动重连与离线关闭、任务进行及审批中的重开和驱动退出均通过。
- `wp8-cross-clippy-1-{x86_64-unknown-linux-gnu,aarch64-apple-darwin}.log` 全工作区、目标、特性与 `-D warnings` 两项通过。`wp8-guest-plain1.log` 按 `cargo build --locked --offline --target x86_64-unknown-linux-gnu -p auriga-node --lib --bin auri` 单独编译，正常特性图无桌面依赖和 test-support。`wp8-guest-cli1-run.log` 仿真客体仅携带该版 auri 程序，未装 GTK 或 WebKit。仅回环，按上述 Linux CI 的一次性密钥配置，无图形会话。先后两次前台启动进程不同，独立 CLI 管理状态实收版本 0.1.0、协议 1、无会话、远程关闭，身份和指纹不变。每次停机均确认进程退出、端点离线、两库仍在。没有在客体尝试绕过 BR-08 的原生图形门禁。
- PV4 `wp8-workspace.log`、`wp8-build.log` 的 Windows `cargo check --locked --workspace` 和 `npm run build:rust` 通过。`wp8-affected.log` 按 `cargo test --locked --offline -p auriga-node --all-features --lib` 并显式选择 embedded_lifecycle、headless_session_loop、m2_lifecycle_external_backup、m3_daemon_startup_and_trust、m4_keyvault_trust_and_pairing、m4_remote_gateway_and_tls、m5_remote_notifier_and_hpke、process_recovery、queued_prompt_lifecycle、session_recovery、storage_integration 两线程回归。12 个目标共 413 过、12 忽略，真实账号、授权设备、专项性能及资源、管道子进程未在本命令中执行。与定向命中重叠，不能累加为新增用例。`wp8-consumers-outside.log` 独立 Cargo 根的 DREG-003/014 正反例通过。
- `wp8-special1-*.log` 在 Windows 先独立构建 auri，再分别构建普通桌面和显式 in-process。正常依赖和特性树只有显式版含节点，两版均无测试特性。DESK-018 再握手与权限检查通过。`wp8-special1.json` 核验成对程序，`{ordinary,explicit}-path-1` 两种二进制各走三个实窗诊断组，启动、原根重开与热附着路径均使用独立节点，三项独占文件受保护，驱动退出。诊断每组仅一轮，不作性能或显式内嵌通道的通过依据。
- `wp6-Queue-2.log`、`wp6-Compose-4.log` 与 `wp6-Frames-5.log`，用同一解包版本、不同 Windows 隔离根。待审批三条排入、第四条保留未送，取消后 6290 字节完整回填。编辑回退核对两轮 6287、6290 字节与 1023、1024 字节预览、确认后实际下行与文件不变。主子详情 2097188、2097191 字节，动态追加失效、UTF-8 分界和末尾一致，只有一次受控输入。
- PV2 `wp8-current-scan-{delta,all}.log` 保持 Gitleaks 8.30.1、全量脱敏及原豁免。`5d72d325` 增量 37 个提交报告 1 项，含旧历史范围报告 21 项，均退出 1。`git rev-list` 该范围 712 个提交，扫描器自报扫描 703 个，`wp8-current-scan-coverage.json` 另列文件变动统计，不对计数差作未证实的归因。VI-023 与后端 BR-07 保留，不清洗历史。`wp8-portable-inputs.json` 留存本轮交叉和仿真工具、入口与来源记录的 37 份摘要，供另验时复核原始输入。
- PV1 `wp8-locked-ref.log` 于 2026-12-16 18:54:47 UTC 再查 origin，三方与上列提交一致，整合分支仅本地。`d194c78e..5d72d325` 共 390 文件、增 60848 行、删 631 行。仓库与各包的 Cargo 配置及锁、公开协议、Harness API 和 Tauri 目录无差异。`wp8-seat-links-links.json` 复核 31 份文档中 1145 个本地链接与锚点，无缺失或失效。
- R-02 `wp8-overlap1.json`、`wp8-retain-overlap.json`、`wp6-Concurrent-7.log`。`5d72d325` 的 Release 测试观察版，原网页摘要同 `wp8-candidate-web2.json`，仅测试版加入交接观测后为 `f95425a7ba9daa332c3941133db1d6a2bc7b2f37153d6dc24400118a77a0ca2c`。WebView2、独立节点与受控 Codex 和 ACP 双流。连续刷新十次，五次延迟旧页退订，交叠时旧页分别收到 25、25、24、24、34 帧。11 页逐页均有 4 个活跃、12 个空闲和 12 个释放标记，1 个有效订阅、1 个作用域、0 重复。另一流结束前累计 349 块，原审批可继续，单次交付和离线完整历史通过。保留原 Tauri 实现。
- PV7 `5d72d325` 的两份干净导出在隔离目录分别构建。`pkg-vue3-{a,b}.log` 的 assembly SHA-256 依次为 `2c14be7b5e55a6077864c0c3783f099763f4533a08a70d853bc60dfaf5052f58`、`41320731bf688dd19ac8430e409a1feab47c43085ec0cf9bf9f3731f228950ea`。每份均核对 15 个 MSI、27 个输入反例、9 个表结构反例、11 个事务模型和 10 个日志故障。`pkg-verify-read-vue3.log` 的独立摘要回读退出 0。`pkg-vue3-facts.json` 另核对 30 个 PackageCode 互异、程序各自匹配、反例集合相同。`pkg-vue3-wrong-anchor.log` 和 `pkg-verify-reject-seat-as-old.log` 分别核对串用另一套摘要与误作旧入口的拒绝。未执行真实安装维护。
- `pkg-read-vue3-{summary,bytes}.json`。两套普通样本 MSI 摘要依次为 `a51a79e3f477e831d825be91a0b901fa6eb5519ae626d2e7c2baa9fdd71e7a6a`、`3e0cd20cb8d6fb04d134ba39f6094a23ed0de41988068331478bbc7e46d0e462`。两套网页各自与 `wp8-candidate-web2.json` 一致。节点、桌面全文件各有 24 字节差异，均为 COFF 及 3 个调试记录的时间戳各 2 字节和 PDB 标识 16 字节。两组 `.text` 分别相同，无其他字节差异。未宣称位级复现。
- IVW-022 `wp8-seat-soak1.log`、`wp8-seat-soak1-{rc,summary}.json`，`5d72d325` 上独占执行 `pwsh -NoProfile -File testing/suites/desktop-workbench/vue-soak.ps1`，先保存内部命令退出码 0 再提取摘要，日志摘要相符。4/4 通过。Chromium 159.0.8154.6 与 WebKit 27.2 各采集 31 点，586、460 轮，5870、4610 次历史分页，逐点各一个活动跟随，最大漂移与回收后旧样本存活均为 0，各释放 21 份历史。
- Chromium 文档、节点、监听数逐点为 2、5490、495。回收后堆从 11714 到 13150 KiB，峰值 13152。WebKit 同一网页进程专用内存从 408552 到 717988 KiB，区间 379308 至 732952，期间多次回落。未提供堆、DOM 与监听细项，不补零或折算为增长预算。VI-027 旧记录不改。此次补验和交接仅更新计划与任务，无新增后端、原生或打包行为变更。
- 尚未独立执行增量用例。未验证项包括 PV1 至 PV8 的最终受测版本与全部实机条件。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
