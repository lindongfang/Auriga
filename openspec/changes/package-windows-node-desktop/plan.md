# Plan

## Execution Model

基线 `970e3aa7e5517d6e4ee6682339010d7cfbfd8ed9`。主执行者兼 coder，维护[设计](design.md)、计划和[任务](tasks.md)。`package_tester_next` 独立设计用例及验收，`package_tech_next` 和 `package_spec_next` 独立核对技术安全、规格与验收。各角色不继承开发对话，按[变更流程](../../config.yaml)交接。

## Parallel Assessment

无头及外部消费者先在各自的空输出目录构建。桌面工作台产物与普通桌面编译按顺序执行。全特性、嵌入和测试程序独立输出，不能覆盖安装包输入。准备隔离机器与核对交付输入可并行，升级、变更和卸载只在可还原的专用隔离环境中按场景分别进行。正式集成期间跟踪文件只读。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | NPKG-001 至 005 无头与独立客户端 | 编码前门禁通过 | coder | `testing/ci/client-consumers.mjs` 及同目录的外部客户例程、`crates/node/tests/`、`crates/client/tests/`、`crates/control-store/` 和 `crates/transcript-store/` 的连接入口与直接消费者回归 | 独立依赖、真实握手与授权、会话、附件、恢复、存储和关停 | PV1、PV2 |
| WP2 | NPKG-006 至 008 桌面双进程 | WP1 | coder | `clients/apps/desktop/src-tauri/`、`crates/node/tests/`、`crates/platform/src/` 的系统提示与安装互斥、`crates/node/src/bin/auri.rs` 的启动保护、`testing/ci/`、`docs/architecture/backend/platform.md` | 同目录附着、冷启动和热连接、活跃任务、失败和拒绝回归。普通图形入口可见错误、两程序维护互斥及外置双夹具。与 WP1 共享的入口变动后重跑原组 | PV3、PV4 |
| WP3 | NPKG-009 成包 | WP1、WP2 | coder | `testing/ci/` 下 Windows 组包、同包维护检查源码及校验脚本、`package.json`、`testing/guides/`、`README.md` | 单 MSI 与相邻清单的可复做入口，校验两份输入来源、架构、版本、哈希、维护策略及反例 | PV5 |
| WP4 | NPKG-010 至 013 实装与维护 | WP3 | coder | `testing/ci/`、`testing/guides/`、本变更计划和任务 | 受控任务、运行映像、故障对照包和安装事务记录入口，开发核验及环境缺口。正式实装各项单列在 WP5 | PV3 至 PV6 |
| WP5 | 同版独立验收及检视 | 已完成的开发与验证资产提交 | package_tester_next、package_tech_next、package_spec_next、主执行者 | `testing/runs/package-windows-node-desktop/`，轮次结束仅主执行者更新 `openspec/changes/package-windows-node-desktop/plan.md` 及 `openspec/changes/package-windows-node-desktop/tasks.md` | 逐例独立验收、普通原生窗口、实装、占用、维护、回滚与卸载重装分别实测、双视角结论及问题复核 | PV1 至 PV6 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 确定独立程序和客户边界 | 生产依赖、握手、回执、附件与恢复 |
| 2 | WP2 | 核实实际双进程关系 | 普通桌面、工作台、受控任务 |
| 3 | WP3 | 锁定同版发行输入 | 原生构建、包表和解包 |
| 4 | WP4、WP5 | 实际安装与同版验收 | 新装、活跃维护、回滚、卸载及重装 |

## Project Verify

[用例](tests.md)全部必验。按各例指定的操作逐项执行。仓库根目录运行，Windows 开始前在同一 PowerShell 会话设置 `CARGO_TARGET_DIR` 并加载 `testing/ci/windows-owner.ps1`。各产物独立目标目录。分列 Linux、macOS、Windows、仅 Windows 安装及仅原生图形环境的适用项。保存脱敏的命令、退出码、特性、进程身份对照、版本和摘要。交叉检查和浏览器不能代替原生执行或安装。缺少隔离机、确认终端、图形会话、两版候选和受控中断时对应项 not-run。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `cargo build --locked --release -p auriga-node --bin auri`、`cargo metadata --locked --no-deps --format-version 1`、`cargo tree --locked -p auriga-node -e normal,features` 、`cargo test --locked -p auriga-control-store -p auriga-transcript-store`、`cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test headless_session_loop -- --test-threads=1` 和 NPKG-001、002 的实际启动与长路径测试组 | 无图形依赖、锁与默认远程状态、真实身份、状态查询、控制连接和停机均核实 |
| PV2 | `node testing/ci/client-consumers.mjs`、`cargo test --locked -p auriga-client --features native`、`cargo test --locked -p auriga-client --no-default-features --features local`、`cargo test --locked -p auriga-client --no-default-features --features remote`、`cargo test --locked -p auriga-node --all-features --test mock_acp_harness --test mock_codex_app_server --test m4_remote_gateway_and_tls --test m5_remote_notifier_and_hpke --test storage_integration --test m2_lifecycle_external_backup --test embedded_lifecycle -- --test-threads=1`、`cargo test --locked -p auriga-node --all-features --test mock_acp_harness --test mock_codex_app_server --test m5_probe_and_cross_client_e2e -- --ignored --exact transcript_recovery::tsref_007_two_hosts_signed_recovery --test-threads=1 --nocapture`，复核 IMB-015、017 和 CSTR-011 至 016，另按 NPKG-003 至 005 执行工作区外实连、原生隔离根及双库故障组 | 真实配对、权限、会话、断连、附件及撤权各有对应证据。独立编译和实连分开计 |
| PV3 | `npm run build:web`、`cargo build --locked --release -p auriga-desktop --bin auri-desktop`、`cargo test --locked -p auriga-desktop --test m3_desktop_shell --test m4_desktop_multinode_and_remote_mode -- --test-threads=1`、`cargo test --locked --release -p auriga-desktop --test m3_desktop_shell desk_003_ -- --ignored --test-threads=1` 和 NPKG-007、008 的交互组 | 普通构建无 Node，显式 `in-process` 对照独立。各五轮冷启动和热附着，实际桌面关窗任务连续，失败不拉起替代节点 |
| PV4 | `node testing/suites/verify-suite.mjs --change package-windows-node-desktop`、`npm run check:spec`、`npm run build:rust`、`npm run check:rust`、`npm run check:web`、`cargo deny --all-features --locked check`、根与 `clients` 的 `npm audit --audit-level=high`、同版全历史脱敏检查和 NPKG-006 规定的分层及契约组 | 三平台原生编译、协议生成与兼容样本、双内核、依赖与供应链、桌面权限及安全边界 |
| PV5 | 预定 `npm run package:windows`、`npm run check:package:windows`，从空目录重复组包，按 NPKG-009 运行包表、嵌入文件、各版快捷入口和错误输入对照 | 同版两份普通发布程序的独立来源证明、依赖、实际载荷、目标路径、版本和操作顺序齐备，错误输入不得产生可用候选包 |
| PV6 | 仅在隔离机使用本版包和先前对照包。按 NPKG-010 至 013 分别通过 Windows Installer 执行安装、升级、修复、卸载及重装，交互操作与静默执行单列。同步执行同版 NPKG-007、008 | 分开核实实际运行路径、拒绝占用、任务连续、升级故障命中和回滚、原身份和数据保留。单纯解包或改写产物不算通过 |

#### 交付前分项复核

- PV1 另按 NPKG-001、002 在独立目录取齐依赖、核实所有生产特性和实际链接。分别命中 `m3_daemon_startup_and_trust`、`m4_keyvault_trust_and_pairing` 及显式嵌入对照。保留 `daem_006_release_performance_and_resource_baseline` 的正式五次新根全量结果和原限制，`startup::hintg_015_initial_restart_and_live_attach` 分组三种条件，必要时按原入口单跑 `hintg_015_release_delivery_and_reap_diagnostic`。普通发行程序按实际身份、历史与映像另记，不与测试程序混算。保持首启身份固化、签名与验签、原 500 毫秒及所有后段判据。
- PV1、PV2 另按 NPKG-005 复核 `transcript_anti_bloat_host`、两库初始化、损坏与缺失库、原有旧布局和直接只读诊断。DAEM-005 在 237、238、264、282 字节的 Windows 真实根分别核实就绪、锁、停机前后两组实际水位、管理回执及同代后续事件，不能以固定序号替代水位。

- PV1 先建立相同身份保护策略下可重放的失败对照，受测工作程序和双库入口分开记录。按[崩溃恢复原用例](../../../crates/node/tests/headless_session_loop.rs)的实际进程、正式锁、原始正常会话、脏会话代际与水位验证。普通根、238 至 240、264、282、超过 1024 字节、等价拼法和多字节分别留证。记录实际根长度、文件打开、写前日志、写入及只读重开、出错阶段、权限与回收，不写出私有目录。
- PV2 先以工作区外仅开 `local` 的客户程序和普通发行节点实连，验证真实 `LocalAdmin`、同节点管理查询和非受信工作台身份拒绝。另以只开 `remote` 的授权测试客户端实连。工作区外程序连接受控宿主与普通发行程序分别记录。普通发行程序缺[真人确认](../../../docs/architecture/security.md)时，开启、审批及依赖两者的步骤保持未执行。重跑第 6 批的 `hintg_015_`、`framing`、`backpressure` 及 `embedded_lifecycle`，核实半帧、双向背压、单次告别、正常重连与清理、持续不可写端共用 500 毫秒。外部实收与内部计数分别记录。
- PV2 的 TSREF-007 单独命中，核对两份受控程序实际选择，保留两宿主隔离、恢复后的会话和签名重连语义。IMB-015、017 与 CSTR-011 至 016 逐项查实际命中和历史布局，避免缓存旧版消费者的结果。没有外部账号时不启动真实厂商。
- PV2 与 PV4 另检[第 7 批](../verify-independent-extension-lifecycles/plan.md)的直接消费者。按已入库用例复跑或从本版全检核实 `read_only_extensions`、`driver_model_permission_switch`、`m5_remote_notifier_and_hpke`、Node 和控制库 DREG-007 至 012 对应组及双内核 `workbench-composer`。将已应用 4、收到 5 的受控结果与 NPKG-004 的 7、8 样本和工作区外独立程序分开。等待普通清理和旧通道结束后的新暂存须能认领，清理结束前的重叠另行观察。
- PV3 按普通桌面入口重复冷启动及附着。默认五秒总预算覆盖查找和握手，分别复测持锁、迟到端点、始终不可达和已就绪的情况。仅缩短测试时限的旧例单列，不能冒充默认重试窗口或性能通过。
- PV3 的[原始计时](../../../clients/apps/desktop/src-tauri/src/bin/auri_desktop.rs)以 `boot_t0` 为起点。`attachHandshakeMs` 包含握手前的桌面初始化及探测，`firstReadyMs` 到首次首屏回调。另用父进程从创建前计到退出。保留原字段、原判据和每轮顺序，分开真实交互与诊断分段。现有[测试](../../../clients/apps/desktop/src-tauri/tests/m3_desktop_shell.rs)的 `shutdown_daemon_and_wait` 等待超时后也会返回。常规冷启动必须有原进程退出、端点不可达、锁可重获且已释放的正证据。保留之前的基线文件，每次写入新的受测证据位置。
- PV5 对照普通构建，按[独立构建](design.md#三个独立构建入口)另核对 Windows x64 两份普通交付程序与安装检查的实际运行库链接、非系统依赖及工具版本。保留默认构建的独立记录，不向其他目标和用户环境写入编译选项。
- PV5 锁定两份程序所用的相同源码和特性。逐次保留普通产物与内容清单、MSI 摘要、文件目录及组件、嵌入 CAB 校验、反例退出码和重复成包结果。套件维护守卫与实际登记位置分开验证。PV6 用两版包在可还原系统观察占用拒绝、切换中断及回滚、升级成功后再附着、卸载和重装，列明未运行的事务与风险。缺隔离环境时只清点工具、生成包、读表和验载荷，保留实装任务。

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | R1 package_tech_next、package_spec_next，R2 package_pre_r2_tech、package_pre_r2_spec | [Lens-Harness] [Lens-Platform] [Lens-Contract] [Lens-Security] [Lens-Frontend] 发行来源、身份、占用、原生附着与真实安装证据 | 结构和两视角独立审查通过，问题全部关闭 | passed | `pre-code pre-c` 原轮九项均经提出者关闭，R2 两位全新复审者分别通过，详见下方记录 |
| 集成交付门禁 | package_tech_next、package_spec_next | [Lens-Harness] [Lens-Platform] [Lens-Contract] [Lens-Security] [Lens-Frontend] 同版成包、实机新装、维护、回滚、活跃任务、用户数据 | 同版独立验收和审查通过，全部必验通过，问题闭环 | pending | 待干净受测提交 |

## Main E2E

```yaml
mode: required
```

无头实连由工作区外客户端按已有角色接入独立进程。实际桌面以普通用户在授权的隔离机单包安装，经正式路径和真实本机握手附着。用受管合成输入核对关窗、重开、保持运行期间拒绝维护，有序停止后验证安装失败恢复、升级、卸载及重装。

## Risks

预先核对路径或版本不能保证切换期间无占用。缺少实测不放行。保留平台文档重试窗口差异，不能擅自改动产品时限。仅在隔离的可还原测试环境验证安装和恢复，不发布或操作真实数据。

沿用[第 6 批的分组](../verify-driver-integration-boundaries/plan.md#分别核对三种启动条件)。NPKG-002、007、008 和实装组分别记录新根首次安全初始化、已有根常规冷启动与附着运行节点。区分管理状态、桌面所有者握手和窗口可交互。保留正式冷启动及热附着各五轮和原时限，不用预热、推迟鉴权或提前报告就绪压低样本。先定位性能瓶颈，缺少确定收益时保留分析和未通过项，其他独立工作继续。

## Handoff

两项结构检查后交独立编码前门禁。提交实现、验收资产和已完成开发勾选，集成任务保留未勾。由独立角色锁定同一提交及受测安装包哈希，逐例核实原始记录。原轮问题按稳定编号闭环，有效高危闭环后仅启动一次全新 R2。仅记录提交须验证实际差异。

PV3、PV5、PV6 跨工作包验证[安装互斥](design.md#安装事务期间的启动互斥)。两版直接运行、快捷方式、相反进入顺序、嵌套与失败回滚须有进程、文件和登记的实际观察。开发使用受控的安装布局和原生守卫试验，隔离实装分别实测两处事务故障。按[维护恢复](design.md#已提交或已回滚但维护标识未释放)另验提交及回滚两种完成方向，分别在清理失败和清理前中断后由原包接替清理，拒绝在途与未知状态。分别核实无终端图形失败提示、ACP 与共享 Codex 在普通组合和实装中的实收与取消隔离。开发构建和实装的程序、受控任务和证据分开记录。候选生成后重查无头依赖和入口、双库及独立客户端。

独立安装验收由本批 tester 负责。开发时先核对安装验证资产并执行环境允许的操作，单列受限项。普通节点真人配对、正式原生窗口和安装事务的逐项验证属于集成交付，必须使用干净受测提交对应的程序和安装包。缺环境时记录 `not-run`，不勾选相应实测及总门禁，不能用打包脚本自测替代。Windows 长目录另交第 5 批原独立观察者 `binding_test_next` 和第 6 批 HINTG-Q03 原提出者 `whole_tester_next` 核实。按 DAEM-005 的原失败条件分别核对 `62ad4e35`、`b2b80bdb` 与本批受测版。第 7 批独立测试者 `dual_tester_next` 另核 DREG-013 在 264 和 282 字节根的恢复。保留原始失败和短目录对照，不因单次启动成功代签崩溃恢复、两库内容、只读检查或其他平台结果。[原工作进程](../../../crates/node/tests/mock_acp_harness.rs)显式设置 `keyvault_prefer_hardware=false`。此处的相同策略指同组修复前后保持一致。普通 `auri` 发行程序在另一组新根按默认策略核实，不混用数据根或引用对方的耗时与保护等级。独立角色均在同一干净提交复核，构建、占用、停机和性能测量按需错开。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| NPKG-PRE-T01 | 编码前 R1 Tech/Sec `package_tech_next` | major | pre-code pre-a | 009、011、012。前后占用采样挡不住未提交时从新版直接启动节点并占用原数据根。 | pre-code pre-c | closed | 原提出者核实 pre-b 的两序启动互斥及 pre-c 外层完成登记与原包恢复。两种完成方向下清理前中断和清理失败共四组，见 009、011、012。 |
| NPKG-PRE-T02 | 编码前 R1 Tech/Sec `package_tech_next` | major | pre-code pre-a | 009、012。仅在旧版移除前中断，无从证明原登记、组件与入口被移除后能恢复。 | pre-code pre-b | closed | 原提出者核实 009、012 两组区分早期故障与已撤走旧版文件、登记和入口后的晚期故障。 |
| NPKG-PRE-T03 | 编码前 R1 Tech/Sec `package_tech_next` | major | pre-code pre-a | 007、010。原实装条件只启用 ACP，默认共享程序可能只待机退出，未验证两会话与定向取消。 | pre-code pre-b | closed | 原提出者核实 001、007、010 真实双夹具入口、无开发运行库加载与两会话定向取消分列。 |
| NPKG-PRE-T04 | 编码前 R1 Tech/Sec `package_tech_next` | major | pre-code pre-a | 008、010。正式 Windows 图形入口建窗前仅写标准错误，返回值不能证明快捷方式用户看见附着失败。 | pre-code pre-b | closed | 原提出者核实 008、010 三种图形入口失败须用户看见脱敏提示，保留退出与锁断言。 |
| NPKG-PRE-S01 | 编码前 R1 Spec/QA `package_spec_next` | major | pre-code pre-a | 008、010。未要求从无终端真实入口看见占锁、身份或协议失败提示并核实退出、未删锁和无替代节点。 | pre-code pre-b | closed | 原提出者核实 008、010 由普通与开始菜单快捷方式观察可见提示，冒烟和断线分列。 |
| NPKG-PRE-S02 | 编码前 R1 Spec/QA `package_spec_next` | major | pre-code pre-a | 012。旧版未实际移除也允许判回滚，未逐一排除新版残留登记和可用入口。 | pre-code pre-b | closed | 原提出者核实 012 保留晚期移除实证、两版本登记、旧版入口及重启后实际附着。 |
| NPKG-PRE-S03 | 编码前 R1 Spec/QA `package_spec_next` | major | pre-code pre-a | 007、010。缺普通程序和实装共享 Codex 的实收、恢复及两份外置夹具在无开发运行库机器上的加载条件。 | pre-code pre-b | closed | 原提出者核实 001、007、010 核实两份独立程序、共享实收、定向取消与恢复不回填。 |
| NPKG-PRE-S04 | 编码前 R1 Spec/QA `package_spec_next` | minor | pre-code pre-a | 001。原步骤在桌面目录调用根包的 build:web，工作目录不正确。 | pre-code pre-b | closed | 原提出者核实 001 明确在受测源码副本的仓库根构建前端，隔离桌面输出。 |
| NPKG-PRE-S05 | 编码前 R1 Spec/QA `package_spec_next` | major | pre-code pre-b | 009、011、012。已有事务提交或回滚后，清理失败或在清理前中断，后续启动与维护可能被永久拒绝。 | pre-code pre-c | closed | 原提出者核实 pre-c 仅由原包在新外层执行序列比对登记与实体，拒绝在途、未知、冲突和错误包。四组现场均须证明恢复前拒绝与恢复后附着。 |

## Verification Results

### 编码前 R1 第二次增量复核

基线 `970e3aa7e5517d6e4ee6682339010d7cfbfd8ed9`。两位原提出者逐一核对 `pre-code pre-c` 七件对象。`pre-c-objects.txt` 的 SHA-256 为 `212AF6D9789D74EB2E922A2561FEB34D5895CDB9C2B4CA830AAA4B95D2F42A7A`。仅就维护恢复补设计 `876286a7511756798633cc9a7ab81433db8e1a6d`，由独立测试员 `package_tester_next` 补 009、011、012 的步骤和预期，用例对象 `2d5eb1c9d6a2837589766127ab50d817ea590acc`，保留原 13 例。主执行者的 `pre-c-suite.txt` 和 `pre-c-spec.txt` 记录单变更 13 例、现行 22 项、归档 114 项和长期映射 376/376 结构检查通过。

沿用上表五个审查领域。Tech/Sec `package_tech_next` 复核两程序启动保护、内外层不同清理责任、外层完成方向、逐项清理及中断，关闭 T01。Spec/QA `package_spec_next` 复核两方向各两种故障、错包和矛盾状态拒绝、清理前拒绝和完成后同一节点重连及数据对照，关闭 S05。原轮九项均闭环，保留 pre-b 其余七项结论，无新增 P0。独立复审范围为修复上下游、判据有效性及绑定领域 P0。

### 编码前 R2

全新独立复审核对同一 `pre-code pre-c`，均不继承原轮签字。通过条件为原轮问题均经提出者复核、失败及恢复路径可实际观察、不削弱权限、原生缓存、平台和性能条件，修复未带入新 P0。

- Tech/Sec `package_pre_r2_tech` 核对 61 个基线输入、审查前后七件对象和两份结构记录，结论 `passed`。平台与安全复核 T01、T02、S02、S05 的双入口互斥、嵌套、旧版实移除前后失败和完成后的受控清理。驱动与契约复核 T03、S03 的两个真实入口、双会话、定向取消及另一会话继续。前端与平台复核 T04、S01、S04 的建窗前提示、三种启动条件及根目录构建入口。无新增问题。
- Spec/QA `package_pre_r2_spec` 核对 61 个基线输入、七件对象及结构记录，结论 `passed`。按 ADR-0046、长期规格和桌面增量复核 T01、S05 的两种启动顺序与四组恢复，T02、S02 的旧文件、登记、键和入口实际撤走与回滚，T03、S03、S04 的两份外置程序、构建目录及普通组合和实装分别实收，T04、S01 的三个无终端初次附着失败与已附着后失联、维护互斥的区别。五个领域无新增问题。三平台、双内核、权限、未改项零覆写及三组启动测量的原判据不变。

主执行者据此放行编码。审查时保留 `plan.md` 对象 `416f157366d6bb321bb28054c49785005f561fdf`，本次只回填原提出者结论及 R2 结果。结论限编码前规划。真实程序、接入、安装、回滚和恢复各自待验。

### 编码前 R1

`pre-code pre-a` 基线 `970e3aa7e5517d6e4ee6682339010d7cfbfd8ed9`。`testing/runs/package-windows-node-desktop/pre-a-objects.txt` 的 7 份对象清单 SHA-256 `99E8FA7D4E09C47FC4AB66865B3B1F1329BF4C0E0458B56D42814421F414A1FD`。单变更 13 例，全仓现行 22 项、归档 114 项及长期 376/376 个场景通过结构检查。两位独立审查者 `package_tech_next` 与 `package_spec_next` 对照全部对象、相关真实代码、61 个基线输入和结构实证，按 Code Review 表所列五组标签和判据均判 `blocked`。7 条 major、1 条 minor 分原提出者管理。无须推翻架构，局部修订后交原轮复核，再做一次全新 R2。

### 编码前 R1 第一次增量复核

`pre-code pre-b` 与 `pre-a` 基线一致。独立 tester `package_tester_next` 维护 `tests.md`，对象 `3507250211235411b2f7aceb9946a5661afc3dac`。修订设计对象 `c9edb4aa547f857d34fa22d9a30670475a8037d2`。清单 `pre-b-objects.txt` SHA-256 `BAB938D8F56D6B40B62EEA066261987F0AC4753EA847FB415A5301E261C1C9E9`。七份对象逐项核实，13 例、全仓和 376/376 场景校验通过。两位原审查者按原五组标签、范围和条件核实直接变更，分别关闭 T02 至 T04、S01 至 S04。T01 的互斥已补，清理失败与原操作中断后的受控恢复仍缺，另一视角记 S05。两人均判 `blocked`。按同轮次补正后再核实。

### 无终端附着失败对照

`970e3aa7` 的第一次导出采用系统默认换行，665 个输入的字节与 Git 不同，编译前拦截。第二次明确 `core.autocrlf=input` 与 `core.eol=lf`。见 `pre8-gui-b-check.txt` 的 1,812 个原始对象全匹配，根和客户端离线依赖、前端与普通桌面构建均退出 0，构建后再次全匹配。Windows 普通 Release 桌面版本 0.1.0，摘要前缀 `610A3811`，同目录节点 `73340454`。

`pre8-locked-a.txt` 经本次测试目录的图形快捷方式启动普通桌面。独立新根持锁无监听，5,098 毫秒后退出 1。对所属进程 90 次观察均未见主窗口，原锁文件持续存在，未见额外节点、控制库或残留进程，释放后可重获锁。与建窗前仅写标准错误的原实现相符。其余两种拒绝、候选提示和正式开始菜单入口须另验。

### 修复前程序对照

仅用于复现，受测已有源码为 `970e3aa7e5517d6e4ee6682339010d7cfbfd8ed9`。同一保护策略、独立新根。文件清单见 `base8-970e3aa7-a-artifacts.txt`。主程序为默认 Release，测试为默认带 `test-support` 的调试构建。分段观测有额外开销，不能充当性能样本。

- `pre8-stage-a.txt` 直跑本版原始工作进程。124、237 字节根有两份会话标识和就绪信号。238、239、240 两个主文件及控制库写前日志可见，未见展示库写前日志，展示库阶段退出 101。264、282、1060、1120 和 480 个 UTF-16 单元但 1264 个 UTF-8 字节的多字节根在控制库阶段退出 101，两个主文件均未见。首轮普通程序因诊断工具对保护等级枚举中的下划线识别有误而中止，不计入普通程序样本。
- `pre8-stage-b.txt` 单独重跑普通程序。124、237 状态可查，238 至 240 的状态也能查到且正常停止，但仍未见展示库写前日志和共享内存，不能据此通过。以上样本均为硬件不可导出。另五个深根均在控制库阶段退出 1，未报告就绪。两个程序在检查后摘要不变，普通节点残留 0。
- `prior-q03-a-chain.txt` 按原命令单独执行 DAEM-005。两次实际 237 字节通过。238、264、282 字节耗时 10,071、10,066、10,086 毫秒，原就绪等待超时，退出 101。进程号位数影响实际长度，另一次实际 239 字节也在 10,070 毫秒超时。按最终观测长度分组，6 次均核实测试临时根无残留，三个实际目标各一份且摘要前后一致。

原独立测试者 `package_tester` 所在会话因系统中断无法继续，`package_tester_next` 重新核对产品入口、原验收范围与装配条件。原草稿仅作恢复上下文。接替者按正式提案、增量与设计对象 `4fb29cd07dde0eead49fbc9e8c4c8fb181f1df30`、相关代码及第 5 至 7 批原证重新核对，提交 13 项正式用例给主执行者。文件对象 `9fa17cac59cfca6cac5f3d9ae4aab0c4532c3a6d`。编码前审查与本版验收另行记录，不继承原签字。

`testing/runs/backend-baseline/cross-module-64109ca8.txt` 从第 6 批的工作区全检区分常规与忽略项。桌面外壳常规 6 项、无头循环 33 项、备份 11 项通过。正式 DESK-003、真实厂商、TSREF-007 和专门性能组不在这些通过项中。后续的独立构建、实际窗口与实装按受测版本另验。

从第 5 批的 `DAEM-005-R1-WIN-LONG` 追到[第 6 批实测](../verify-driver-integration-boundaries/plan.md#windows-长路径)，两组发布构建中 237 字节目录通过，282 字节未就绪，受管程序单独运行在 `ControlStore` 阶段退出 101。第 6 批回修 `64109ca8` 的 `tester-R1-retest1-q3-profile.txt` 中，237 字节根通过，282 字节根原命令等待 10,080 毫秒，独立工作进程在 92 毫秒于 `ControlStore` 阶段退出 101。下列分段证据只用于定位。

第 7 批 `7685761d512255ff24201b87073db122f45637bc` 的 `testing/runs/verify-independent-extension-lifecycles/tester-R1-pv5-long-path.txt` 是另一轮独立证据。Windows 全特性调试程序按原用例单独执行，237 字节根通过，264、282 字节根分别在 10,075、10,083 毫秒超时。工作进程直接运行分别于 67、63 毫秒因 `ControlStore` 退出 101，两个库、就绪信号和会话编号文件均未出现。首轮双线程失败未记录根字节数，不能将后测的 264 字节归给首轮。原超时门槛和失败均保留。

同批 `tester-R1-pv5-238.txt` 固定工作进程数据根长度。237 字节时两个主文件和各自写前日志均可见并就绪。238 字节时两个主文件与控制库写前日志可见，未观察到展示库写前日志，工作进程在展示库阶段 281 毫秒后自行退出 101。相同 36 字节临时前缀的成组复测实际根为 236 字节，两库及写前日志与共享内存文件均可见。记录每轮真实根长度，不能由前缀或一次成功推断另一轮的长度或结论。

- `testing/runs/backend-baseline/batch8-win-length-a.txt` 探针最初链接失败，未计为通过。`batch8-win-length-b.txt` 和 `batch8-win-length-c.txt` 用锁定的 SQLite 在隔离样本内合计 136 次观测。原路径及仅换虚拟文件系统各通过 7/34，只有扩展路径通过 28/34，两者同时使用通过 34/34。保留失败计数及源日志。
- `batch8-win-length-d.txt` 的 64 项将主文件打开和 `PRAGMA journal_mode=WAL` 分段。238 至 240 个 UTF-16 单元下展示库可创建文件，切换到写前日志时失败。282 单元下两库均可在打开阶段失败。其他长目录及多字节路径还需覆盖 SQLite 本身的路径预算。仅为 Windows 补扩展路径时，1060 和 1120 个 ASCII 字符、480 个 UTF-16 单元但 1264 字节的多字节根下，两库仍失败。错误码 14 限于该探针的实际返回。正式产品验证按双库、原始和扩展路径、工作进程与恢复分层取证。

`testing/runs/backend-baseline/batch8-standalone-08422674.txt` 记录旧版 Windows CLI 两轮启动、状态、重复启动、停止和身份连续。`packaging-native-tools.txt`、`packaging-sdk-versions.txt`、`packaging-isolation.txt` 仅为工具与隔离环境清点。`packaging-learn-*` 记录 Microsoft Learn 对安装范围、安装数据库、64 位组件、重启管理及回滚顺序的说明。正式启动复核输入和环境，以上均不作本版交付证据。

同目录 `batch8-attach-07721ed1.txt` 核对 `08422674` 到 `07721ed1` 的六份相同对象。`3971cd72` 的初始附着预算为 5 秒。`a15edd6c` 文档重组前后均写 500 毫秒至 1 秒。当前普通桌面沿用 5 秒，连接后只向握手传剩余时间。占锁测试另用 450 毫秒，DESK-003 独立按冷启动 1.5 秒和热握手 300 毫秒验收。本次为静态核对，实际进程和默认超时归 NPKG-007、008。

`batch8-3c2cd3c1-from-07721ed1.txt` 同时核对本机传输、平台管道、无头测试与构建配置，13 个对象与 `08422674` 相同。第 6 批已改动本机通道，须重测附着、分帧和停机。`cross-module-3c2cd3c1.txt` 所列全检默认忽略 TSREF-007。`cross-module-3c2cd3c1-tsref007.txt` 另在独立构建目录显式命中该项，Windows 两个隔离宿主、受控驱动、签名重连与恢复通过，测试前后协议客户端构建入口哈希相同。本项仍须按 NPKG-005 在本批重测。厂商实机、实际安装、其他操作系统和冻结变更不在该证据范围。

`testing/runs/backend-baseline/batch8-package-tools-7685761d.txt` 记录第 7 批回修期间的工具与未变输入。Windows x64、PowerShell 7.7.0、Windows Installer 接口 5.0.26100.10248、MSVC 14.44.35207、SDK 10.0.26100.0，逐项核对编译与 CAB 工具、头文件及链接库摘要。另核对普通桌面入口、附着、测试及构建配置等 9 个输入与 `7685761d` 对象一致。该检查仅证明本机工具可获得，未调用安装事务。

`testing/runs/backend-baseline/batch8-crt-d502602f.txt` 以 MSVC `dumpbin /dependents` 检查 3 份已有程序。第 6 批 `64109ca8` 带测试支持的 Release 节点及第 7 批 `dev-prod-a` 的调试节点直接导入 `VCRUNTIME140.dll`。同批调试桌面未见该项。只用于确定要检查的依赖，不能代替本版 Windows x64 候选的实际导入表、逐文件来源和无开发环境的启动结果。

`base8-970e3aa7-a` 从未改产品和测试的版本离线构建普通发行节点和调试测试程序，两条命令退出 0。见同前缀 `artifacts.txt`，普通节点摘要前缀 `73340454`、工作进程 `017B9165`、无头测试 `CF9905C1`。仅供修复前对照，未用于组包。

本批起点 `970e3aa7e5517d6e4ee6682339010d7cfbfd8ed9`。本目录对应的 `testing/runs/package-windows-node-desktop/pre-base.txt` 按交接草稿的 45 个输入和 16 个补查入口核对 61 个 Git 对象，工作树与本版全部相符，清单 SHA-256 `492AEFB50B21A92693CA565A02679D5E6D6154FAF12AC93F7F8B136352463C99`。相对 `b2b80bdb` 有 17 个差异，相对 `64109ca8` 和 `47a981bb` 各有 8 个差异。按 PV1、PV2、PV4 重测本机分帧与停机、回环、扩展、回执和工作台等直接路径。复用先前失败定位，未将旧版通过结果计入新验收。

在没有现成依赖的目录单独核对安装条件。`base8-npm-cache-a` 仅以客户端锁文件准备，`npm --prefix clients ci` 处理对根包的本地引用时找不到根包的 `husky`，退出 1。`base8-npm-cache-b` 在另一空目录按根和 `clients` 两份锁文件顺序各运行 `npm ci --offline --ignore-scripts --no-audit --no-fund`，仅在构建进程设置 `HUSKY=0`，两步退出 0，核实 esbuild、TypeScript 与 Vite 存在。候选必须在节点构建完成后按此顺序准备工作台，再运行正式前端和普通桌面构建。依赖准备结果不计为前端构建通过。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
