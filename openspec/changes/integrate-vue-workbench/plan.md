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
| WP7 | 同一版本的集成核验及切换判定 | WP6 | tester、reviewer、lead | tester 与 reviewer 仅写忽略的各自报告，由 lead 更新 plan.md 和 tasks.md | 逐例状态、检视问题与门禁结论 | PV1 至 PV8 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 后端为底，先吸收主干规则与审查依据 | 差异、双校验及编码前独立结论 |
| 2 | WP2 | 逐路径迁入，生产图不变 | 两种顺序构建，单记待适配错误 |
| 3 | WP3 | 共享类型与内核先稳定 | 两入口、公共消费者、时间线预算 |
| 4 | WP4 | 会话与连接是工作台数据归属依据 | 真实壳、订阅、驱动、负例 |
| 5 | WP5 | 补全各域并比对原交互 | 双内核、授权边界、详情、视觉与资源 |
| 6 | WP6 | 固定可辨认的完整候选 | 工程全量及独立程序、包、回退 |
| 7 | WP7 | 所有独立证据绑定同一提交 | 复核差异与必验结果，未通过时禁止切换和归档 |

## Project Verify

默认在仓库根目录执行。全部增量用例及受影响的既有工作台、桌面壳、协议、驱动与交付回归均按[验收指南](../../../testing/README.md)核对真实覆盖，保留原编号与原断言。PV 分组用于定位入口，逐例完整标准见 [tests.md](tests.md)。任何必验子项缺失须标明，不能按整组推定通过。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `git status --short`、`git diff --check`、`git diff --stat d194c78e`、`node testing/suites/verify-suite.mjs --change integrate-vue-workbench`、`npm run check:spec` | IVS-001、所有场景及旧新映射，三方依据、流程和套件校验通过，逐批审查后端、权限和生成物差异 |
| PV2 | 根和 clients 各 `npm ci`、在线 `npm audit`，根 `npm run check:supply:rust`、CI 同版 Gitleaks 全历史与增量脱敏检查 | IVS-005 至 007，核验锁、准入、原生最小权限和敏感信息。全历史与本次新增分别记录 |
| PV3 | `npm run build:web`、`npm --prefix clients run build:preview`、`npm --prefix clients run build:vue`、`npm run check:web`，另核对逆序构建 | IVS-002 至 005、全部旧新前端 L1 至 L5 与适用 L6。两套类型、有效反例、单元、Chromium 与 WebKit、产物隔离均通过，原生和实测另验 |
| PV4 | `cargo check --workspace --locked`、`npm run check:rust`、`node testing/ci/client-consumers.mjs`，按 CI 运行节点及驱动消费者 | IVW-001 至 018、共享协议、生成物、边界与控制面实收。三平台工作区编译与合同全绿，原 Rust、协议、Tauri 差异逐项复核 |
| PV5 | 依[工作台指南](../../../testing/guides/vue-workbench.md)用候选壳及独立节点操作真实入口，补做原生驱动记录 | IVS-008 至 012、IVW-001 至 018、023 与所有关联 Vue 行为用例。合成可控驱动和已授权真实 Codex、标准 ACP 分列，核对下行启动及原生报文、零覆写、无注入、缓存隔离、重连、十次刷新及清理 |
| PV6 | `npm --prefix clients run bench:timeline`、`bench:workbench`、`bench:soak`（后二者同目录同前缀），原生三平台另测 | IVW-019 至 022、IVS-009 与时间线、主题、协作和性能场景。VPRD-002 对照 `fc0232cf` 的 `docs/plans/frontend-integration-prep/inventory-and-matrix.md` V01 至 V16，同数据、主题、缩放、视口与内核留图对比并记录差异与依据。逐内核核对四档、更新量、无全量排序、P95 和回收趋势。按[运行基线](../../../docs/architecture/operations.md#3-性能与资源质量基线)判定冷启动 1.5 s、附着 300 ms、节点 500 ms。保留 DESK-003 原五轮中位数，同时按 NPKG-002 独立预热后五新根逐轮计至管理状态实收，NPKG-007 分旧生产与候选、新根及已有根逐轮核页面真实可交互与活节点附着，超限单列。未定预算无通过结论 |
| PV7 | [Windows 单包指南](../../../testing/guides/windows-node-desktop.md)的 `npm run package:windows` 与 `npm run check:package:windows`，以独立可信摘要回读 | IVS-008 至 016、IVW-023。两次独立构建、普通与候选可区分、真实隔离机安装和维护。实际配对、无头与双进程、同数据根旧→候选→旧→再升级逐项复核 |
| PV8 | `git rev-parse HEAD`、`git status --porcelain`、逐例复验与受审版本差异 | 对照所有增量和有效存量用例、独立审查与验收、问题复核，缺一不可。受测提交后仅记录性变动按流程核实继承资格 |

外部输入遵循 [#594](../../../docs/architecture/operations.md#4-验收中的外部数据复用)。固定依赖依两锁、Cargo.lock 和 Playwright 指定浏览器修订，工具与包依官方可信记录独立核对版本、平台、摘要。动态 RustSec 和含撤回状态的索引以官方核实后 24 小时内为限，撤回、缺失、变更立即失效。仅准备数据可复用只读副本，每人核实范围、时间、实际读入和独立执行结果。仅当[依赖规则](../../../docs/architecture/dependencies.md)四项齐备时可在本地使用 `npm run check:supply:rust:offline`，在线原失败另记。npm 审计、授权服务、真实驱动、实机、正式 CI 及发布的在线要求不能替换。相同来源的失败与重试跨执行者合计。

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 Tech/Sec | tech、tech_r2 | [Lens-Contract] [Lens-Security] [Lens-Platform] [Lens-Harness] [Lens-Frontend] 传输、窗口、身份与原生行为 | 双校验与技术方案独立通过，问题关闭 | passed | R1 tech 在 394bff9c 提出 T1-01 至 03，fa127a96 原提出者逐项复核关闭。R1 -> R2 tech_r2 于 bca00730 核实桥接代次、双锚、原文、驱动与逐轮计时，无新增高危或遗漏 |
| 编码前门禁 Spec/QA | specqa、qa_r2 | [Lens-Governance] [Lens-Frontend] [Lens-Harness] [Lens-Contract] 场景、退路、交付边界 | 双校验与覆盖独立通过，问题关闭 | passed | R1 specqa 在 394bff9c 提出 Q1-01 至 06，fa127a96 原提出者逐项复核关闭。R1 -> R2 qa_r2 于 bca00730 核实覆盖、声明与原生分层、双核和实机阈值，无新增高危或遗漏 |
| 集成交付门禁 Tech/Sec | 独立技术审查 | [Lens-Contract] [Lens-Security] [Lens-Platform] [Lens-Harness] [Lens-Frontend] 实际差异和原生证据 | 必验项全过、独立验收与审查通过、问题关闭 | pending | 未锁定受测提交 |
| 集成交付门禁 Spec/QA | 独立规格审查 | [Lens-Governance] [Lens-Frontend] [Lens-Harness] [Lens-Contract] 逐例证据和有效存量回归 | 必验项全过、独立验收与审查通过、问题关闭 | pending | 未锁定受测提交 |

## Main E2E

```yaml
mode: required
```

先在可控的隔离数据下从旧桌面、Vue 候选壳分别连接真实独立 `auri`，以启动、打开、新建、发送、暂停、审批与取消、断流恢复、查看详情、编辑确认、设置及关闭为主链。再按用例分开核对真实驱动、普通远端和已安装入口。每次使用新建测试根、合成工程和独占端口，仅在回退序列复用同一合成数据。退出后检查属主 PID、子进程、端口、订阅、临时引用、租约、日志脱敏和用户数据隔离。仅回收本轮资源，保留脱敏证据。浏览器替身、受控进程、普通授权客户端与实装各自记账。

## Risks

[后端遗留台账](../../../docs/plans/backend-refactor/remaining-issues.md)保留 BR 原号，复现条件与剩余验证见原条目。新发现按下表记录，不改变正式阈值。

| 编号 | 现象、归因及影响 | 已查与待验 |
| --- | --- | --- |
| VI-001 | 首次从干净导出仅安装 clients 时，根包 prepare 找不到 Husky，属安装顺序 | 重以根和 clients 两层锁顺序安装成功。PV2、PV3 继续核对干净安装 |
| VI-002 | 三平台、原生窗口、性能与十次刷新不能从 Windows 浏览器外推。关联 BR-02 至 06、08、09 | 先在本机分别执行 PV5 至 PV7，缺少的真实平台保留未验，R-02 按客户端证据裁决 |
| VI-003 | 真实驱动、普通设备与实装需隔离授权与干净机器。关联 BR-01、11、12、15、16 | 先验证独立节点、受控驱动和程序回读。PV5、PV7 分开核实前提，不借用个人数据或凭据 |
| VI-004 | BR-07 原有全历史扫描与本增量结论分开 | PV2 核验两种范围，仅记录规则、数量及覆盖，不输出命中正文 |
| VI-005 | 仅测试目录的 pi-acp 0.0.36 在线审计报告两项 high，当前版本无兼容修复，未运行该适配器。无项目依赖变动 | 官方注册表完整性与版本匹配，见 `pi-{source,latest,audit}.json`。Pi 保留未验，其他真实标准 ACP 分开记录 |
| VI-006 | 原版 `fc0232cf` 的回到最新浮条遮住网页授权操作。390×600 下 Chromium 和 WebKit 中点击中心均落在浮条 | 视觉专项在本机 `testing/ai-qa/artifacts/20261216-2015/baseline/` 留证，WP5 定向回归 VPRD-002，保留外观及阅读锚点 |
| VI-007 | 原版任务抽屉由 1440×900 调宽后缩至 1024×700，焦点落回 BODY，Esc 无效 | 两内核 `escape.json`。WP5 保护还焦与最上层退出 |
| VI-008 | 原版首个列表未到时，节点菜单定位到窗口底边之外 | 两内核 `status.json`。WP5 覆盖加载中菜单，核对根无溢出 |
| VI-009 | 原版 Windows 平台 390×600 的断线重连与窗口控件重叠 | 见 `guard-offline.png`，WP5 复核命中目标及安全区 |
| VI-010 | 迁入版严格类型检查 19 处错误。旧 API 读取已移除的授权字段、依赖旧恢复选项，后端客户端未带时间线索引 | 见 `wp2-vue-red.log`、`wp2-candidate-red.log`。WP3 适配后 Vue、预览、原生产和测试严格类型均通过，未恢复删除字段 |
| VI-011 | VSMS-007 两核共四项失败。缺口状态禁用了只读向前分页，历史快照提示与缺口警报又同时朗读 | `wp4-web-e2e.log` 464/468。已允许有缺口的历史只读分页，仍禁追随与写入，合并提示。`wp5-ui1.log` 双核专项 60/60，待全量 |
| VI-012 | 仅校验应用类型无法发现测试夹具依赖的旧全局声明、CSS 类型和 Node 类型缺失 | `wp4-types-5.log`、`wp4-static-5.log`。扩展测试类型检查，新增开发期声明包，线上双审计 0 项 |
| VI-013 | 原版与候选正常历史的 VI-007 已修复。历史未就绪时窄窗挂载备用面板缺少初始焦点，按 Esc 无效。旧封装还缺 P-05 文件清单截断标记 | Vue 候选配对视觉报告。补挂起与失败两种回归，按实际字段补正普通测试数据 |
| VI-014 | 子代理面板激活时，万行主时间线的 100 次正文更新会触发 8000 次范围读取，首次挂载重复建表 | 轮次投影按复合定位订阅，正常同场景只读 100 个变化行，初订仅构建一次。见 `agent-turns-{red,green,eslint}.log`，待工作台实测 |
| VI-015 | **正式切换阻断，用户已裁决保留原后端，BR-02 另案。** 同一主体的连接数归零后，新连接在旧清理前已经成功暂存，新租约和文件仍被旧清理一起删除。影响重连后的附件认领 | IVW-018 未通过。`wp6-lease-3.log` 的 DREG-005 固定先后，`survived=false file=false`。HINTG-008 等待 EOF 的串行对照存活。旧测试只判文件与记录一致，退出 0 不代表满足本次标准。实际写入与清理同时重叠、迟到释放仍未验。后续在节点与存储明确租约交接后复跑三组，不改前端重发与清理规则 |

Rust 产品代码仅 EX-02。未修改 Tauri 壳、协议、工作区、存储和权限。原生程序使用真实候选构建，默认入口不变。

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

## Handoff

- 本地 `codex/integrate-vue-workbench`，工作树 `C:\Users\jack\.codex\worktrees\integrate-vue-workbench\Auriga`。进度以本节、[任务](tasks.md)与 Git 历史共同恢复。原工作树原样保留。详细运行记录在本机 `testing/runs/integrate-vue-workbench/`，制品隔离目录 `D:\auri-vi-20261216`。不在仓库保存原始请求、凭据或会话数据。
- 2026-12-16 核对本地与 origin 同名尖端一致，整合分支起点为后端 `d194c78e0c7833b77e5f92d00fa525caafc313b5`，Vue `fc0232cf11edccd4426a8fdd8d88170558a67bb4`，main `8e94db301fe05ffe6d02cb93ca17340f08b22fa1`。两功能分支共同基点 `d8839e46aae7a6dce413f770f66662cb1737d25e`。Vue 从旧记录 `09eeef4e` 至采用版本只更新索引和三份准备资料。六份原始准备资料可在 Vue 上述提交的 `docs/plans/frontend-integration-prep/` 追溯。
- 编码前门禁已通过（`fa127a96`、`bca00730` 的 `pre-fix-snapshot-*.log` 和 `pre-r2-*.log`）。WP3/4 已完成首轮适配及单元验证，WP5 已进行视觉与双内核专项对照，WP6 已验证 Windows 候选和独立进程。下一步核对 R-02、性能、组包与最终全量回归。用户已明确本次不修改 BR-02，见 VI-015，保留 SolidJS，其他候选验证继续。恢复时先对照 `git status --short`、`git log --oneline d194c78e..HEAD`、门禁和本地日志，避免重复迁入。

| 批次 | 范围与状态 | 本地提交与证据 | 后端变化及原因 |
| --- | --- | --- | --- |
| 0 | 基线已核对，编码前两轮通过 | `3de3d9b3` 定向吸收 #594，`394bff9c` 规划与用例，见下方基线记录 | 无，仅主干验收规则、文档和检查 |
| 1 | 迁入完成，三种构建均已复验 | `fb30c0c7`，见 VI-010 | 无，旧壳仍使用 dist/web |
| 2 | 索引与协议已接入，待同条件性能核对 | `1276e28c` 内核与隔离，`d0965fdf`、`wp3-rows2.log` 同名行窗口、待办与协作区六项 | 无，共享 TypeScript 客户端适配 |
| 3 | 恢复与编辑已接入，Windows 实测主链，待补真实驱动与重连 | `99b0850c`、`fa739884`、`02297e9e` | `3a538731` EX-02，跨进程审批序号重复，R-01 不移植，R-02 先取证 |
| 4 | 进行中，已接入清单、远端首选与窄窗修复 | `932b1bb0`、`11dff9dc`、`9b17d3d4`，VI-006 至 009 双核专项复核通过 | 无，Vue 与验证资产 |
| 5 | 进行中，Windows 二进制、回退与生命周期已实测 | `wp6-candidate2.json`，`898e219c` 候选打包入口，待组包与独立验收 | 无生产后端改动，EX-01 仅打包显式选项，EX-03 仅节点测试 |
| 6 | VI-015 阻断切换，保留旧生产 | 依赖候选通过，未清退 | 无 |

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
- 尚未独立执行增量用例。未验证项包括 PV1 至 PV8 的最终受测版本与全部实机条件。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
