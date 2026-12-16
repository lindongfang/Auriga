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
| PV6 | `npm --prefix clients run bench:timeline`、`bench:workbench`、`bench:soak`（后二者同目录同前缀），原生三平台另测 | IVW-019 至 022、IVS-009 与时间线、主题、协作和性能场景。逐内核核对四档、更新量、无全量排序、P95 和回收趋势。按[运行基线](../../../docs/architecture/operations.md#3-性能与资源质量基线)判定冷启动 1.5 s、附着 300 ms、节点 500 ms，未定预算无通过结论 |
| PV7 | [Windows 单包指南](../../../testing/guides/windows-node-desktop.md)的 `npm run package:windows` 与 `npm run check:package:windows`，以独立可信摘要回读 | IVS-008 至 016、IVW-023。两次独立构建、普通与候选可区分、真实隔离机安装和维护。实际配对、无头与双进程、同数据根旧→候选→旧→再升级逐项复核 |
| PV8 | `git rev-parse HEAD`、`git status --porcelain`、逐例复验与受审版本差异 | 对照所有增量和有效存量用例、独立审查与验收、问题复核，缺一不可。受测提交后仅记录性变动按流程核实继承资格 |

外部输入遵循 [#594](../../../docs/architecture/operations.md#4-验收中的外部数据复用)。固定依赖依两锁、Cargo.lock 和 Playwright 指定浏览器修订，工具与包依官方可信记录独立核对版本、平台、摘要。动态 RustSec 和含撤回状态的索引以官方核实后 24 小时内为限，撤回、缺失、变更立即失效。仅准备数据可复用只读副本，每人核实范围、时间、实际读入和独立执行结果。仅当[依赖规则](../../../docs/architecture/dependencies.md)四项齐备时可在本地使用 `npm run check:supply:rust:offline`，在线原失败另记。npm 审计、授权服务、真实驱动、实机、正式 CI 及发布的在线要求不能替换。相同来源的失败与重试跨执行者合计。

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 Tech/Sec | 独立技术审查 | [Lens-Contract] [Lens-Security] [Lens-Platform] [Lens-Harness] [Lens-Frontend] 传输、窗口、身份与原生行为 | 双校验与技术方案独立通过，问题关闭 | pending | 待固定规划提交 |
| 编码前门禁 Spec/QA | 独立规格审查 | [Lens-Governance] [Lens-Frontend] [Lens-Harness] [Lens-Contract] 场景、退路、交付边界 | 双校验与覆盖独立通过，问题关闭 | pending | 待固定规划提交 |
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

默认 Rust 后端、原生壳、协议、工作区、存储、权限和打包行为均无变化。若有例外，先在这里记录可重现证据、根因、客户端边界、已排除选项、最小改动、兼容风险、验证和回退，单独提交后补结果。

## Handoff

- 本地 `codex/integrate-vue-workbench`，工作树 `C:\Users\jack\.codex\worktrees\integrate-vue-workbench\Auriga`。进度以本节、[任务](tasks.md)与 Git 历史共同恢复。原工作树原样保留。详细运行记录在本机 `testing/runs/integrate-vue-workbench/`，制品隔离目录 `D:\auri-vi-20261216`。不在仓库保存原始请求、凭据或会话数据。
- 2026-12-16 核对本地与 origin 同名尖端一致，整合分支起点为后端 `d194c78e0c7833b77e5f92d00fa525caafc313b5`，Vue `fc0232cf11edccd4426a8fdd8d88170558a67bb4`，main `8e94db301fe05ffe6d02cb93ca17340f08b22fa1`。两功能分支共同基点 `d8839e46aae7a6dce413f770f66662cb1737d25e`。Vue 从旧记录 `09eeef4e` 至采用版本只更新索引和三份准备资料。六份原始准备资料可在 Vue 上述提交的 `docs/plans/frontend-integration-prep/` 追溯。
- 当前在 WP1。核对两项结构检查后提交整套规划，交两名独立 reviewer 审查。编码前门禁通过再启动 WP2。恢复时先对照 `git status --short`、`git log --oneline d194c78e..HEAD`、门禁和本地日志，避免重复迁入。

| 批次 | 范围与状态 | 本地提交与证据 | 后端变化及原因 |
| --- | --- | --- | --- |
| 0 | 基线已核对，规划审查待执行 | `3de3d9b3` 定向吸收 #594，见下方基线记录 | 无，仅主干验收规则、文档和检查 |
| 1 | 待实施，三套入口 | WP2 | 计划无 |
| 2 | 待实施，共享客户端 | WP3 | 计划无 |
| 3 | 待实施，会话与订阅 | WP4 | R-01 不移植，R-02 先取证 |
| 4 | 待实施，工作台其余功能 | WP5 | 计划无 |
| 5 | 待实施，候选与独立交付核验 | WP6、WP7 | 计划无，组包例外事前记录 |
| 6 | 切换条件未满足，保留旧生产 | 依赖候选通过，未清退 | 无 |

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

- 受测版本待锁定。以下是主执行者的基线核验，不计为独立验收。Windows，Node 22.20.0、npm 10.9.3、Cargo 1.98.1。
- `d194c78e` 的 `npm run check:spec`、`npm run build:web`、`cargo check --workspace --locked` 退出 0。吸收 #594 后 `npm run check:spec` 退出 0，原 clients 树 `npm run check:web` 退出 0，静态 14、单元 206、双内核各 58。见 `base-*.log` 与 `main-594.log`。网页原有大分块告警保留。
- `fc0232cf` 的独立网页构建退出 0，`ui-assets.json` 固定比较制品。根、原后端 clients、Vue clients 各自在线 `npm audit` 退出 0，均为 0 项，见 `audit-0-*.json`。合并后的依赖及安全结论待检。
- 旧版 `d194c78e` 独立干净导出。两层安装、网页及两程序发布构建退出 0。`base-programs.json` 记录 `target-baseline/release` 的 SHA-256，`auri.exe` 为 `CEF5CC57A5A8282A88E52CEFE00632746817DA04154F06103CE0C79285B0E14A`，`auri-desktop.exe` 为 `70C6EB24E07B5B4F3A58FDCC58F298737F4BBB953AB6B58187B62EDBE8286F59`。无数据迁移，回退以匹配旧桌面与同版节点、隔离合成根通过前后读写为条件。
- 尚未独立执行增量用例，无独立审查结论。未验证项包括 PV1 至 PV8 的最终受测版本与全部实机条件。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
