# Plan

## Execution Model

基线 `970e3aa7e5517d6e4ee6682339010d7cfbfd8ed9`。主执行者兼 coder，维护[设计](design.md)、计划和[任务](tasks.md)。`package_tester_next` 独立设计用例及验收，`package_tech_next` 和 `package_spec_next` 独立核对技术安全、规格与验收。各角色不继承开发对话，按[变更流程](../../config.yaml)交接。此处与工作包表保留初始分工，集成接替见[交接](#handoff)。

## Parallel Assessment

无头及外部消费者先在各自的空输出目录构建。桌面工作台产物与普通桌面编译按顺序执行。全特性、嵌入和测试程序独立输出，不能覆盖安装包输入。准备隔离机器与核对交付输入可并行，升级、变更和卸载只在可还原的专用隔离环境中按场景分别进行。正式集成期间跟踪文件只读。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | NPKG-001 至 005 无头与独立客户端 | 编码前门禁通过 | coder | `testing/ci/client-consumers.mjs` 及同目录的外部客户例程、`crates/node/tests/`、`crates/client/tests/`、`crates/client/Cargo.toml` 的测试依赖声明、`crates/control-store/` 和 `crates/transcript-store/` 的连接入口与直接消费者回归 | 独立依赖、真实握手与授权、会话、附件、恢复、存储和关停 | PV1、PV2 |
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
| 集成交付门禁 | R1 pkg_tech_resume、pkg_spec_resume，R2 pkg_r2_tech、pkg_r2_spec | [Lens-Harness] [Lens-Platform] [Lens-Contract] [Lens-Security] [Lens-Frontend] 同版成包、实机新装、维护、回滚、活跃任务、用户数据 | 同版独立验收和审查通过，全部必验通过，问题闭环 | blocked | `9651f83d`、`837ac7a9`、`e7c99551`、`dcf3c0b7`、`8f24bc94`。R1e 关闭 S10、T10、Q04。R2 两视角修复检视通过，Q01、Q02、Q05、Q06 仍 open，验收及交付阻断。 |

## Main E2E

```yaml
mode: required
```

无头实连由工作区外客户端按已有角色接入独立进程。实际桌面以普通用户在授权的隔离机单包安装，经正式路径和真实本机握手附着。用受管合成输入核对关窗、重开、保持运行期间拒绝维护，有序停止后验证安装失败恢复、升级、卸载及重装。

## Risks

预先核对路径或版本不能保证切换期间无占用。缺少实测不放行。保留平台文档重试窗口差异，不能擅自改动产品时限。仅在隔离的可还原测试环境验证安装和恢复，不发布或操作真实数据。

沿用[第 6 批的分组](../verify-driver-integration-boundaries/plan.md#分别核对三种启动条件)。NPKG-002、007、008 和实装组分别记录新根首次安全初始化、已有根常规冷启动与附着运行节点。区分管理状态、桌面所有者握手和窗口可交互。保留正式冷启动及热附着各五轮和原时限，不用预热、推迟鉴权或提前报告就绪压低样本。先定位性能瓶颈，缺少确定收益时保留分析和未通过项，其他独立工作继续。

## Handoff

应用更新使本次主会话中断。恢复后 `package_tester_next` 与 `package_tech_next` 的会话已不可用。集成交付由新独立 tester `package_tester_relay` 和 Tech/Sec `package_tech_relay` 接替，Spec/QA 由仍可恢复的 `package_spec_next` 继续。保留原独立用例及编码前 R1、R2 轨迹。接替人各自核对原风险、实现、受测提交、构建及验收证据，不继承任何签字。按本轮实际交接和独立回传补记提交、证据与结论。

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
| NPKG-T01 | 集成 R1 `package_tech_relay` | major | `9651f83db55f666c07c4a3c231786b4fabd21291` | 删根后恢复登记未清时两程序可提前启动，复核两方向的末步故障和接手。 | `837ac7a98c7dbd5c970be4ecbf6d90cdf2db694d` | closed | `pkg_tech_resume` R1b 核实。删共同目录后未回写及清登记失败时，两版受管入口均拒绝。 |
| NPKG-T02 | 集成 R1 `package_tech_relay` | major | `9651f83db55f666c07c4a3c231786b4fabd21291` | 首次写值失败留下空登记，核对创建者补偿、写后失败与外来状态。 | `837ac7a98c7dbd5c970be4ecbf6d90cdf2db694d` | closed | `pkg_tech_resume` R1b 核实。首次写失败、写后失败和外来键分别核实，见 guard。 |
| NPKG-T03 | 集成 R1 `package_tech_relay` | major | `9651f83db55f666c07c4a3c231786b4fabd21291` | 桌面测试无界等待，断言失败可漏停节点，核实本轮进程、端点和锁。 | `e7c99551ef71fbd196a7b88895e46b3f12047963` | closed | `pkg_tech_resume` R1c 核实直接句柄、Unix 脱组、连接与输出截止及失败留根。仿真和原生范围分列。 |
| NPKG-T04 | 集成 R1 `package_tech_relay` | major | `9651f83db55f666c07c4a3c231786b4fabd21291` | 恢复入口仅排除升级移除内层，还须拒绝普通子安装和未知状态。 | `837ac7a98c7dbd5c970be4ecbf6d90cdf2db694d` | closed | `pkg_tech_resume` R1b 核实。普通子安装及升级移除内层均拒绝，真实事务未验。 |
| NPKG-T05 | 集成 R1 `package_tech_relay` | minor | `9651f83db55f666c07c4a3c231786b4fabd21291` | 重开核对漏掉无会话号的进程或探测，分段核对完整记录。 | `e7c99551ef71fbd196a7b88895e46b3f12047963` | closed | `pkg_tech_resume` R1c 核实真实额外启动与作业记录对账。同源 S02 原漏报按阻断处理。另见 T09。 |
| NPKG-T06 | 集成 R1 `package_tech_relay` | major | `9651f83db55f666c07c4a3c231786b4fabd21291` | 外层写提交方向后刷盘或回读失败，真实回滚不能更正登记。 | `837ac7a98c7dbd5c970be4ecbf6d90cdf2db694d` | closed | `pkg_tech_resume` R1b 核实。核实原事务真实回滚更正方向及禁止接手改向。 |
| NPKG-T07 | 集成 R1 `package_tech_relay` | minor | `9651f83db55f666c07c4a3c231786b4fabd21291` | 当前用户进程令牌不满足显式传给系统目录接口的权限要求。 | `837ac7a98c7dbd5c970be4ecbf6d90cdf2db694d` | closed | `pkg_tech_resume` R1b 核实。当前用户与模拟调用选择对照通过，未实际切换用户。 |
| NPKG-T08 | 集成 R1b `pkg_tech_resume` | blocker | `837ac7a98c7dbd5c970be4ecbf6d90cdf2db694d` | 两替身在 Unix 仍要求 Windows 专用环境变量，直连检查又注入这些值。 | `e7c99551ef71fbd196a7b88895e46b3f12047963` | closed | `pkg_tech_resume` R1c 核实两份程序按平台原有字段校验，Windows 直跑及 Linux 仿真。原生平台缺项另列。 |
| NPKG-S01 | 集成 R1 `package_spec_next` | major | `9651f83db55f666c07c4a3c231786b4fabd21291` | 清理末步残留时双入口未拒绝，复核与 T01 同源的两种中断位置。 | `837ac7a98c7dbd5c970be4ecbf6d90cdf2db694d` | closed | `pkg_spec_resume` R1b 核实。双入口私有登记与两方向末步失败对照通过。 |
| NPKG-S02 | 集成 R1 `package_spec_next` | major | `9651f83db55f666c07c4a3c231786b4fabd21291` | 核对两驱动的所有启动与探测增量，补额外进程和列表请求反例。 | `e7c99551ef71fbd196a7b88895e46b3f12047963` | closed | `pkg_spec_resume` R1c 核实分段核对及两份真实替身的八组空参和错参启动，均拒绝。收尾另见 T09。 |
| NPKG-S03 | 集成 R1 `package_spec_next` | major | `9651f83db55f666c07c4a3c231786b4fabd21291` | 恢复模型只取发送方记录，缺少工作台实际接收与会话隔离证明。 | `e7c99551ef71fbd196a7b88895e46b3f12047963` | closed | `pkg_spec_resume` R1c 核实普通工作台三场景 14 次实际选中值和 6 正 26 负。中断两轮另见 Q04。 |
| NPKG-S04 | 集成 R1 `package_spec_next` | major | `9651f83db55f666c07c4a3c231786b4fabd21291` | 冒烟和窗口异常路径未保证限时回收，停止前可能重复失败断言。 | `dcf3c0b734dd5a284844ff14f8bb38761675848e` | closed | `pkg_spec_resume` R1d 核实 R1c 脱组与本次持续、短时残留、异常和取消回收。换窗另列 S10。 |
| NPKG-S05 | 集成 R1 `package_spec_next` | blocker | `9651f83db55f666c07c4a3c231786b4fabd21291` | 干净系统观察器依赖全局 node，缺少绝对路径与摘要核实。 | `837ac7a98c7dbd5c970be4ecbf6d90cdf2db694d` | closed | `pkg_spec_resume` R1b 核实。无全局 node 且父子路径不变，显式核准运行时及 4 项拒绝通过。 |
| NPKG-S06 | 集成 R1 `package_spec_next` | major | `9651f83db55f666c07c4a3c231786b4fabd21291` | Unix 只比较进程号或用记录时间代替实际创建时间。 | `837ac7a98c7dbd5c970be4ecbf6d90cdf2db694d` | closed | `pkg_spec_resume` R1b 核实。系统创建标识、复用和缺失反例及交叉检查通过，Unix 原生未验。 |
| NPKG-S07 | 集成 R1 `package_spec_next` | major | `9651f83db55f666c07c4a3c231786b4fabd21291` | 仅凭通用维护拒绝即判命中占用，须区分预检、未知及确证冲突。 | `837ac7a98c7dbd5c970be4ecbf6d90cdf2db694d` | closed | `pkg_spec_resume` R1b 核实。模型、真实独占句柄和报告误因拒绝通过，实装未验。 |
| NPKG-S08 | 集成 R1 `package_spec_next` | major | `9651f83db55f666c07c4a3c231786b4fabd21291` | 工作目录只查字段名，缺探测、共享守护、建态和环境差异实收。 | `837ac7a98c7dbd5c970be4ecbf6d90cdf2db694d` | closed | `pkg_spec_resume` R1b 核实。两程序目录、环境与漏字段反例通过，Unix 另记 T08。 |
| NPKG-S09 | 集成 R1 `package_spec_next` | major | `9651f83db55f666c07c4a3c231786b4fabd21291` | 两会话的取消与正常终态仅凭发送方和离线合并计数，缺实时判别。 | `837ac7a98c7dbd5c970be4ecbf6d90cdf2db694d` | closed | `pkg_spec_resume` R1b 核实。受控远端双会话订阅、终态和撤权核实，真人批准未验。 |
| NPKG-Q01 | 集成 R1 `package_tester_relay` | major | `9651f83db55f666c07c4a3c231786b4fabd21291` | DAEM-005 同根纯英文 264、282 字节均在创建工作进程时报 267。 | 待修复 | open | `pkg_test_resume` R1b 核实。纯英文同根原链两次 101，工作目录对照普通和扩展拼法均报 267。 |
| NPKG-Q02 | 集成 R1 `package_tester_relay` | major | `9651f83db55f666c07c4a3c231786b4fabd21291` | 全历史脱敏检查仍有 20 个原有命中，增量为零。 | 待修复 | open | `pkg_test_resume` R1b 核实。增量 48 个提交未命中，历史仍 20 项，退出 1。 |
| NPKG-Q03 | 集成 R1 `pkg_test_resume` | major | `9651f83db55f666c07c4a3c231786b4fabd21291` | 完整 Rust 检查在工作区三项时限测试中失败。 | `837ac7a98c7dbd5c970be4ecbf6d90cdf2db694d` | closed | `pkg_test_resume` R1b 核实。按原命令和时限第二次全量退出 0，保留两次历史超时，不推断根因。 |
| NPKG-T09 | 集成 R1c `pkg_tech_resume` | blocker | `e7c99551ef71fbd196a7b88895e46b3f12047963` | 节点停机后已见替身存活，审计等其退出后误判成功。首次存活即失败，启动前和最终清理另查。 | `dcf3c0b734dd5a284844ff14f8bb38761675848e` | closed | `pkg_tech_resume` R1d 核实同版两驱动、两次停机、两入口八组均拒绝，保留首次失败、限制重启且核实退出。 |
| NPKG-Q04 | 集成 R1c `pkg_test_resume` | major | `e7c99551ef71fbd196a7b88895e46b3f12047963` | 普通工作台重启后侧栏行未通过按钮判定，连续两次在恢复输入前中断。限时核实同窗当前标题及目标行。 | `8f24bc94d8d862eb2d9da31b661ea41879b54498` | closed | `pkg_test_resume` R1e 复核三次普通主动恢复、同窗导航和受控瞬态、换窗及逾期分支，原报错与关联误判均已消除。限验收工具。 |
| NPKG-Q05 | 集成 R1c `pkg_test_resume` | major | `e7c99551ef71fbd196a7b88895e46b3f12047963` | 默认保护下新根初始化超 500 毫秒。按原入口分列首次、常规冷启动及在线附着。 | 待修复 | open | daem006 和 node-start 各 4/5 超时。保留 HINTG-Q01 和原限值。R1e 首次各 3/5 超 500，分组数据见独占计时。 |
| NPKG-Q06 | 集成 R1c `pkg_test_resume` | major | `e7c99551ef71fbd196a7b88895e46b3f12047963` | 新根普通窗口首次可操作超 1500 毫秒。按同一时钟区分窗口与控件就绪。 | 待修复 | open | startup 第五轮 4149 毫秒。DESK-003 中位通过另列。R1d 结果见分组验收，仍保留原失败及门槛。R1e 可用时间未超限，原超时未定位。 |
| NPKG-S10 | 集成 R1d `pkg_spec_resume` | blocker | `dcf3c0b734dd5a284844ff14f8bb38761675848e` | 读取后窗口身份改变仍可误判成功，后续计时或合成动作使用错误控件。查询返回、采信及操作前核实原窗口。 | `8f24bc94d8d862eb2d9da31b661ea41879b54498` | closed | `pkg_spec_resume` R1e 核原窗口、进程及控件树，刷新缓存句柄，确认查询返回、计时、终态与操作前均拒绝错窗。见 spec-R1e-final。 |
| NPKG-T10 | 集成 R1d `pkg_tech_resume` | blocker | `dcf3c0b734dd5a284844ff14f8bb38761675848e` | 标题或控件查询越过七秒后仍接受或调用导航。重查与等待共用原截止，返回时和动作前核时。 | `8f24bc94d8d862eb2d9da31b661ea41879b54498` | closed | `pkg_tech_resume` R1e 核标题、控件及调用对象迟到，含两段累计超时，无逾期采信、调用或重复导航。见 tech-R1e-review。 |

## Verification Results

### WP1 开发核对

开发基线 `2f4aa438c6ecd82a5c3f15202dd8936b5694b53b` 加本批未提交差异。以下均为 Windows 开发证据，按 `testing/runs/package-windows-node-desktop/` 下的前缀查原记录。独立验收须另锁定干净提交、重建程序，不沿用这些签字。

- `wp1-path-red-b` 在 237 字节根读写、备份、锁和恢复正常。238 字节时 252 单元的展示库主名能创建，开启增量回收时 SQLite 返回错误 14。此时临时回滚日志名再加 8 个字符已达 260，在正常写前日志出现之前就会失败。超过默认虚拟文件系统字节预算时高版本库检查也未能报告实际版本。两库各自集中到私有连接入口，保持标志和非 Windows 行为。Windows 按需只规范化现有父目录，用内置长路径文件系统。未引入跨库或控制库到平台的依赖。
- `wp1-path-a` 用 124、237、238、239、240、264、282、1060、1120 字节英文根和 480 个 UTF-16 单元、1264 字节多字节根核实真实两库读写、日志、互斥、备份、只读诊断及普通与扩展拼法交叉重开。高版本、损坏、缺失和无效路径分别检查。`wp1-stores-a` 两库 63 项通过，依赖、节点分层和驱动护栏 44 项通过。
- `wp1-build-a` 单独构建普通 `auri 0.1.0`，SHA-256 为 `57E58B020E4D072F4DDC5CB88C363F71B884F716E24B1CE84AC179E10D6CD262`。`wp1-devgrid-a` 十组正式程序均按默认策略回报硬件不可导出，双库和写前日志均已见，实收管理状态并有序停止。该组含外部进程探测开销，只作路径诊断。独立工作进程仍用原软件保护策略，十组中 124、237 至 240 就绪，其余五组发送请求时失败。
- 原 DAEM-005 用同一根同时存库和充当会话工作区。原先忽略发送失败回执，等待不到增量只能看到就绪超时。改为直接识别公开错误分类。`wp1-long-d` 在 264 与 282 字节均为 `InternalUnavailable`，未见替身启动。`wp1-chain-b` 237、238 字节完整恢复。264、282 字节英文根仍 **failed**。同一程序经 `ManagedProcessRegistry` 以正常短目录启动成功，改用故障目录及其扩展拼法都在 `CreateProcessW` 返回 267。`wp1-child-a-cwd.txt` 独立对照在本机普通写法 258 单元成功、259 起失败。参见微软[设置当前目录](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-setcurrentdirectory)及[长路径限制](https://learn.microsoft.com/en-us/windows/win32/fileio/maximum-file-path-limitation)。不改工作区，不借映射、改注册表、改原生命令或放宽期限绕过。
- 补充对照 `wp1-utf-b` 使用原例，数据根与会话工作区一致，264、282 字节多字节根分别为 246、252 单元，均完整恢复。`wp1-crash-e` 的 `npkg_005_recovery_with_distinct_workspace` 从一开始即把独立工作区与长数据根分开，264、282、1060、1120、1264 字节五组均通过。保留 10 秒，实际 A 水位 2、B 水位 5，强杀后只读核实仅 A 脏，管理身份、版本、保护匹配，A 换代，B 保持原代至终态 10，替身退出、锁释放。两类补充均不抵消原英文根失败。第 5 批长路径观察、第 6 批 HINTG-Q03 和第 7 批 DREG-013 待各自原独立角色核对。
- `wp1-clients-a` 六种构建边界通过。仅开 `local` 时签名原文和验签用例因直接引用可选 `ring` 无法编译。只补仓库已准入、已锁定的测试依赖，保持本机生产特性。`wp1-clients-b` 的 native、local、remote 分别 21、14、8 项及各 1 项文档测试通过，本机生产图未引入 ring、rustls 或 hyper。锁文件无变化。
- `wp1-client-build-e` 离线构建两个独立工作区外程序。每个只启用一种特性，核对清单、锁定来源、生产依赖图和可执行摘要。`wp1-local-b` 在普通发行节点上实收本机管理状态，核对双根身份与选主。相同名称的异目录桌面副本仍仅具本机管理范围。会话读写、越权订阅、重复握手、错误版本与节点拒绝。非交互启用和审批未产生监听或设备。
- `wp1-remote-a` 原外部程序错误地预期远程也能执行管理查询。按[指令授权](../../../crates/node/src/domain/ops.rs)改验该调用被拒绝且状态订阅成功。`wp1-remote-c` 逐一核对五个子进程、受控宿主授权前拒绝及授权后真实回环。16 MiB 暂存成功，超一字节在外部客户端拒绝，另认领合成附件、前后实收相同 HTTP 206 区间。已应用 4、收到 5，重连后重新订阅两项、先补回 5。会话设备和提醒设备撤权均实收 `DeviceRevoked`，重新配对为 `RepairingInvalidated`，热关闭和停机为 `HostShutdown`。普通节点真实终端启用、批准及后续链路仍 `not-run`。
- `wp1-lifecycle-a` 无头 34 项、启动与信任 3 项、密钥与配对 4 项通过，6 项忽略分列。`wp1-lib-a` 节点库 294 项、HINTG-015 定向 6 项与全仓规格通过。拆分夹具注册并修正局部编译与断言后 `wp1-lint-c` 四包严格检查、`wp1-crash-f` 原例默认根通过。
- `wp1-full-a` 用全特性构建，逐一校验原程序与测试副本摘要。网关 11、提醒 10、存储 14、备份 11、嵌入 4、历史防膨胀 21、只读扩展 20、驱动切换 119 项通过。合计 210 项通过、7 项忽略。另以 `wp1-tsref-a` 单跑 TSREF-007，双宿主签名恢复通过。两边为测试宿主的受控替身。
- `wp1-ordinary-g` 缺少指定构建目录，尚未启动被测程序。改用已核对的 `external-e` 产物，`wp1-local-c` 复跑通过。启动和停机异常时的回收限本次创建的前台子进程，超时保留失败。两件程序入口加上安装保护后须复跑。
- WP1 已完成双库修复、节点与客户端开发验证入口。NPKG-005 原长英文工作区、真实终端、人工作业和其他平台均按上列状态保留。下文各批开发自测均不能代签独立验收。

### WP2 开发核对

沿用 WP1 开发基线和记录目录。Windows 本机普通 Release 组合 `wp2-pair-b` 的节点 SHA-256 为 `BA84B6551C79D63EB8E58DB86286BD9D59F4EC18EF9C651BA776162B2536A3C0`，桌面为 `D65F6DA3CC1E88D70A5F9FD663FA65A173721793F1E0FC25BEC9303E856CAB9F`。本组使用默认目标，普通桌面未启用嵌入特性。默认节点仍依赖开发运行库。交付组显式 x64 目标和静态运行库另验。

- `wp2-web-a` 静态检查 14、单元 206、双内核 116 通过。Chromium 与 WebKit 各 58，分别命中桌面冒烟 1、工作台 19、会话恢复 7、输入 5，含恢复与预览不提交对照。`wp2-desks-a` M3 六项、M4 九项通过，含旧配置读写、保留配对及移除参数拒绝，四项忽略单列。`wp2-guard-b` 三包全特性 Clippy 和两个映像守卫测试通过。
- `wp2-baseline-a` 跑 [DESK-003](../../../clients/apps/desktop/src-tauri/tests/m3_desktop_shell/startup.rs)。每组五轮。累计附着、首屏回调和从创建前到冒烟退出的总时长中位数依次为首次 618.448 / 1176.063 / 1271.617 ms，原根有历史冷启 90.839 / 558.483 / 638.521 ms，热附着 5.642 / 469.684 / 560.015 ms。实测进程数 5 / 5 / 1，原有首屏、总时长和热附着判据通过。对端进程与创建时间、硬件保护、状态和退出后锁重获均单独核实。
- [普通窗口](../../../testing/ci/windows/desktop-startup.ps1) `wp2-boot-c` 另从创建前计至“新建”按钮可操作及实际打开对话框。单位 ms，样本顺序与记录一致。15 次均完成实收，验证相同用户、节点端点、映像、版本 0.1.0、协议 1、原身份、`hardware_non_exportable`、异根离线及锁与两库均仅原节点持有。11 次核实原进程退出、原端点不可用、锁再取并释放。热组单独在桌面启动前记录原节点。

| 条件 | 按钮可用 | 对话框出现 | 分别取中位数 |
| --- | --- | --- | --- |
| 首次初始化 | 1365、1404、1416、1372、1370 | 1501、1526、1541、1489、1440 | 1372 / 1501 |
| 保留历史冷启动 | 717、724、701、714、1024 | 801、876、853、870、1179 | 717 / 870 |
| 活节点附着 | 659、626、649、614、598 | 744、771、861、774、756 | 626 / 771 |

首次初始化到实际交互有三轮超过 1.5 秒，保留未达项。按钮可用到实际打开包括自动化重新定位、调用、页面响应和再次观察，不能把这段全归给产品，也不能扣除。首屏与常规冷起差异集中在附着前，前批实测硬件身份初始化成本单列。先在交付组合、可比硬件复测，不减少身份校验或改变阈值。热附着 300 ms 核对握手，不套用整窗交互。第 6 批节点 500 ms 项继续保留。`wp2-boot-a` 单轮诊断，`-b` 热组中断，已按内核身份独立确认并正常停机，改为逐轮检查上一条历史、清除失效窗口引用后完整重测。

- `wp2-mocks-c`、`wp2-x64-mocks-a` 为两份外置 x64 程序的构建、导入与摘要。`wp2-fixture-direct-b` 核对错误入口、说明、额外字段和错误取消。`wp2-continuity-{active,approval,shared}-a` 用[普通窗口和真实协议入口](../../../testing/ci/windows/desktop-continuity.ps1)分别取消关窗、确认退出、无窗口推进、重开核对期间及后续输出。只在正常停机后对齐控制库和展示库。每个原生会话单一代际、一次输入、一份运行回执、一个终态，窗口重开未发恢复。ACP 活跃与审批水位分别为 5、7，仅审批组有一张卡、一次明确放行。共享 Codex 进程 48584 的两组原生标识和回合不同，只有第一组收到一次定向中断并取消，第二组再推进后正常完成，水位分别为 5、6。两类单独再启后实收 `session/resume` 与 `thread/resume`，返回新观测，原生会话和持久配置未变，未改参数无覆写，双回合水位各为 8、9。替身组不计真实厂商测试。
- 早期 `wp2-controls`、`wp2-active`、`wp2-shared` 调试中遇异步控件、共享读、独占控制库、控件名、单次控件调用失败及 Codex 原生标识前缀匹配问题。保留原记录，不自动重发未知结果。最终组用已验证的控件、原生前缀、序列、回执及终态计数完整重测。没有改变产品锁、原生入口或恢复行为。
- `wp2-timing-a` 默认入口就绪 6.179 ms、仅管理权限 5.262 ms 拒绝、协议不兼容 5.568 ms 拒绝，延迟 1.2 秒监听在 1210.340 ms 成功。迟到连接约 3841.533 ms 收到首帧，欢迎超期，入口在 5000.290 ms 返回失败。持锁无监听在 5000.300 ms 失败。等待间隔仍为 25、50、75 ms 封顶，入口与查找各自起点，保持实现并修正文档。单独记录产品版本不同而协议相同的成功对照。
- `wp2-rejected-e` 普通发行 Windows 图形程序在持锁、身份和协议拒绝时各一次可见固定原生提示，从创建前到出现分别为 5098、95、87 ms，确认后均退出 1。冒烟分别为 5059、58、60 ms，脱敏标准错误、无弹窗。每次只新增桌面，原锁身份和重获符合预期。`wp2-loss-b` 实际本机管道读完一条待回执请求后分别断流、截断和告别，各一次通知、零重发，新连接早到帧和新订阅各一次，旧回调阻塞直至放行才切换。关窗检查失败准许退出。`wp2-live-loss-a` 真实普通窗口两次收到节点停机，先拒绝重连直接关窗，再由同一窗口 14184 显式重连到原身份新进程并实收一次。异常半帧和挂起回调为受控管道对照。
- `wp2-entry-e` 受控目录中两版本、文件占位、目录、直接与快捷方式、先行进程拒写和反向竞争均已实测。较早的 `-a` 过早释放标识，逐一核实本轮进程后正常关闭和停机。`-b` 至 `-d` 的前置拒绝、缺目录或无重叠均不充作并发证据。此处未执行安装事务。Windows 开发验证、其他平台、真人授权、安装实测与独立角色结论分列。

### WP3 开发核对

基线同 WP2。只在本用户私有目录验证，包未安装、未签名、未发布。见[组包和实装验收指南](../../../testing/guides/windows-node-desktop.md)。输出代号指向本机本变更私有验证目录及对应的构建根，日志仅留本地。

- `wp3-arc-a` 导出基线，1,819 个文件的路径和 Git 对象逐项复算相同。`wp3-src-a` 核实开发工作区复制，`wp3-dev-a` 发现 Cargo 详细输出夹有构建脚本行，改为提取结构化产物并核对唯一目标、源码、真实链接和特性。`wp2-inproc-a` 与 `wp2-inproc-rejection` 用实际嵌入特性作拒绝对照。旧版和当前版使用同一程序，不能证明跨产品版本兼容。
- `wp3-db-b` 用 145,046 和 131,072 字节两份样本核对分块二进制及摘要。`wp3-ddl-a` 核对列类型和完整表。`wp3-cab-a` 组装并解出两件程序逐一比对。`wp3-dll-c`、`-d` 核实 /MT 检查 DLL 的编译、系统导入和试验入口。`wp3-negative-a` 共 27 项反例，逐件命中缺失、架构、导入、受测版本、特性或摘要，含实际 VCRUNTIME140.dll 与 ucrtbased.dll，不执行拒绝样本。
- `wp3-dev-b` 独立构建记录 `pair.json` 的 SHA-256 为 `316b096c48262b42bf7079dc92c7e2082c7500d11daf2f3930233f031f98caa1`。`wp3-real-bin` 同目录实测组合，节点 `119c5367e691b800e139002da4b59a70e19dddbaa881f7200a0f95bd257b1149`，普通桌面 `9febfd49c1e074bbc3fd111242cfdaffdd261981c3fe67341f21dcad50b27cc6`，分别 10、29 项系统导入。
- `wp3-boot-a` 从创建前至按钮可用和实际打开新建对话框，单位 ms。硬件不可导出保护，5 / 5 / 1 个进程，均另核端点、身份、文件占用、实际退出与锁重获。第一组五次交互、第二组一次超过 1500 ms，第二组一次按钮可用也超过。分别保留这些观测和 DESK-003 的累计附着与首屏，不能用中位数抹去个别超时。第 6 批指标及结论不变。

| 条件 | 按钮可用 | 对话框出现 | 分别取中位数 |
| --- | --- | --- | --- |
| 首次初始化 | 1490、1417、1380、1428、1414 | 1627、1537、1506、1552、1538 | 1417 / 1538 |
| 保留历史冷启动 | 706、667、719、1533、729 | 856、822、805、1675、818 | 719 / 822 |
| 活节点附着 | 650、611、636、648、683 | 806、819、847、885、892 | 648 / 847 |

- `wp3-live-loss-a` 原窗口 9820 经 47592 停机后显式重连 50500，实收一次。`wp3-rejected-a` 三种拒绝在 5109、97、88 ms 可见各一次原生提示，5246、115、106 ms 失败退出，冒烟 5058、59、61 ms 退出 1。均未出现第二节点，锁可再取。`wp3-active-a` 选择已激活会话时遇陈旧控件。只对选择动作有界重取当前控件，不自动重发输入。`wp3-active-b`、`wp3-approval-b`、`wp3-shared-b` 分别通过 12、9、18 个检查点。ACP 恢复、同进程 Codex 两回合只中断第一轮及第二轮继续均实收。
- `wp3-dev-c` 第一轮完整开发组包，`assembly.json` 的 SHA-256 为 `4300acb795fc7c5cf321b93101e337f686e976b37236f068df1baa67f56c49ea`，普通 MSI 为 `e24a2e1f266abf32e78e7edc057ca89b6ef968fd2e6e086dc536bb68f4e3280a`。独立目录 `wp3-read-c` 按相同摘要重复核验。两次均读回 11 件 MSI，每件 17 张表及嵌入流，27 项输入、8 项表反例有效，私有登记与目录实物、7 组模型通过。此版未包含后续内层回滚修正、故障观察停顿和组包暂存，不能作为最终候选。

- `wp3-dev-d` 在工作树外三个独立目标构建同源码默认对照、静态运行库节点和普通桌面。组包锚点 `c231cb920092233d06a8c87033e04b44f4fb5dfbb4d38f2b70bfc5c4df6b004d`，普通 MSI 摘要 `c342c7a01a1bd2a2467456c0bcc9836d10c5c82a3611166f50eb08f6d24310b5`。校验后才从暂存区移出。构建读回及另起空目录的 `wp3-read-d` 各核实 11 份包、27 项输入、9 项表反例，含内层不得排入提交。私有环境下 11 组事务模型通过。后续只调整测量、并发对照及记录，交付须从干净提交重建并比较。

### WP4 开发核对

- `wp4-observer-a` 自检缺少私有根创建函数，显式引入后 `wp4-observer-b` 通过。双版本 PowerShell 能加载只读观察器。全新目录用合成文件、快捷方式、未知测试标识和模拟登记检查组件、文件、标识、日志及拒绝。`wp4-inspect-a` 单独编译并检查真实安装快捷方式的协议对端。真实安装必须由独立角色在可还原隔离机使用已登记入口和未改参数的普通程序，不能用合成样本补签。
- `wp4-client-build-f` 和 `wp4-remote-a` 重建工作区外两种独立程序，纯远程程序 `cce318c01c2f5e46649dee30ae1f407ab20a301db8476ed19908545677b821d2`。受控回环 2 项通过，含五条授权与撤回路径，另用进程 41896 在受控宿主完全停机再启后用同一内存测试设备签名，固定原节点与证书，核对原会话同代历史、原附件区间 206、管理越权拒绝与撤权。普通节点仍须本人在真实终端核对确认。宿主重启不覆盖卸载重装。
- `wp4-marker-red-a` 发现晚期故障时旧版内层已释放标识，外层通过终检，随后配对的内层回滚通知在模型第 111 行误报失败。改为仅对已核实的同一内层及已释放状态空操作返回，外层独自排入完成登记。`wp4-marker-b` 的 11 组模型通过，核对错标识拒绝和外层登记逐字节不变，增加提交、回滚两个方向的登记重开与逐项中断。实际动作调度及恢复仍待实装。
- `wp4-specweb-a` 变更与全库结构、前端 206 项单元和 116 项双内核端到端通过。`wp4-pv4-edges-a` 三项静态门禁 44 个用例、协议 45 项通过。`wp4-pv4-supply-a` 公告、禁令、许可证、来源均正常，根与 clients 的 npm audit 都为 0 项。全历史扫描在受测提交后另列。

- `wp4-pv1-units-a` 两库 63 项、节点库 294 项、两组文档 26 项、三种客户端 native / local / remote 含各自文档 22 / 15 / 9 项均通过。仅本机生产图未出现 ring、rustls、hyper 或 reqwest。`wp4-pv1-cycle-a` 无头 34、启动信任 3、密钥配对 4、存储路径 2 项通过，无头 6 项忽略。命中 NSA-006、DAEM-004、014 和 HINTG-015 的准入、背压、定序及单次告别。
- 对照 IMB-015、017 及 CSTR-011 至 016，核对 `wp4-pv1-units-a`、`wp4-pv2-all-a` 的逐例日志。包含损坏回执、跨窗口淘汰和授权先验，`sess_073_074_ephemeral_keys_do_not_wait_for_sqlite_writer`，v7 投影迁移失败、v8 存量布局、写入回滚、`cstr_015_016` 两端删除重放和节点隔离。扩展授权不因重放复活。控制提交后展示失败及备份恢复用合成数据。真人备份恢复未执行。
- `wp4-reject-vm-a` 五组缺少隔离机前提的登记、维护参数均在写目录前明确退出 1。开发机不运行安装事务。`wp4-archive-base-a` 单独导出 1819 个基线对象，逐一与 Git 核对，正式模式在源码导出前拒绝未提交工作树。
- `wp4-pv2-all-a` 核实同一次构建原件 12 份、隔离副本 11 份，前后摘要不变。网关 11、提醒 10、存储 14、备份 11、嵌入 4、展示 21、只读扩展 20、驱动切换 119，另显式命中 TSREF-007 的签名双宿主 1 项。合计 211 项通过、8 项忽略。含 DBND-Q11、S15 相关的重绑定后首次输入按新握手核实、默认值认领前复查、旧连接范围隔离三组。`wp4-inproc-a` 单独开进程内特性命中 DESK-018 通过。外置两例在 `wp4-remote-a` 另测，四项厂商、两项资源专项不计通过。
- `wp4-chain-a` 命中原 DAEM-005 英文根 237、238 字节。分别 609、584 ms 就绪，按原 10 秒判据收齐两身份、水位 2 / 5、仅 A 脏、换代及 B 同代至 10，停机后锁释放。264、282 字节仍在进程创建时报 267，普通与扩展工作目录均失败，短对照通过。原例 `wp4-utf-a` 同字节数对应 246、252 UTF-16 单元均正常恢复。`wp4-pv1-cycle-a` 独立工作区五组通过。均保持原路径、保护策略和时限。
- `wp4-pair` 从已核实的 `wp3-dev-d` 取节点 `58349fd933bfd535cbaf8fe5ead96fd46721b9e038b0a15ed8e2a1cf93113383` 和桌面 `3235376cc1eaadd2fb3ae8a186fa549e6fe5320c71a5976ee8a48456be17be67`。以下为安装前独立部署。`wp4-local-a` 仅本机程序与节点管理握手实收，通过原有授权、选主、异根、非交互与停机对照。`wp4-devgrid-a` 10 组默认保护的普通节点均核实两库和写前日志、硬件不可导出身份、远程关闭、状态与正常停止。工作进程 5 组就绪，另 5 组提示请求 `InternalUnavailable`、启动计数 0。文件旁路探测与外部 CLI 轮询包含额外耗时，不计为启动验收。
- `wp4-desks-a` 默认桌面 M3 八项、M4 九项通过，五项忽略另列。`wp4-{active,approval,shared}-a` 实际窗口各走 12、9、18 个检查点。ACP 合成回合分别至 5、7，后者仅一次审批。共享进程 26660 两回合同在，前一取消、后一继续，分别至 5、6。独立恢复实收 `session/resume`、`thread/resume`，均无未改项回填，终态至 8、9。`wp4-live-loss-a` 节点退出后关窗，不自动拉起。另一窗口 45320 显式重连 19552 成功一次。`wp4-rejected-a` 持锁、身份、协议三种 GUI 拒绝从创建前至可见为 5131、114、91 ms，冒烟退出为 5055、60、63 ms。每次一件程序退出 1，提示分别一次、零次，锁均重获。
- `wp4-entry-a` 串行创建三个进程，快捷方式先退出，三者共同区间为空。`-b` 同时起跑后统一查映像，另一组有短进程已退。改为各启动线程取得句柄后立即核对实物，再按进程创建与退出时间实测交集。`-c`、`-d` 在两个版本、未知标识、程序先行四组各三件均验证通过，最短交集 12.4039 ms。已运行组合先行时两映像冲突，业务仍在，关窗后独立查询原节点成功。未运行安装服务。
- `wp4-pv4-a-cross` 11 个后端包在全新输出中各检查 78 个目标，Linux x86_64、macOS ARM64 全特性全目标通过。对齐 Rust 和 Zig 目标名，工具摘要沿用第 5 批。另查桌面，`wp4-cross-desktop-a` Linux 入口在 glib-sys 等依赖缺少目标系统库和 pkg-config 交叉配置处停止。macOS Cargo 成功，初版统计把 13 组本地依赖误算为入口包，改按清单路径检查，`wp4-pv4-mac*-b` 及 `wp4-mac-retest*-a` 确认默认和全特性桌面各命中 8 个目标。均属 `cargo check`，没有替代原生构建、运行或前端检查。

- `wp4-compare-negative-a` 用两套已核实开发包在内存执行比较，拒绝混用源码快照及同一次组包重复提交，均未生成比较报告。`wp4-implementation-a` 逐一解析 20 件 JavaScript 模块与 15 件 PowerShell 脚本，格式、差异检查通过。
- `wp4-full-a-start`、`wp4-full-a` 两个空目录分别执行 `npm run build:rust`、`npm run check:rust`，两份模拟程序各仅一件。格式、全特性 Clippy、单元、集成、文档通过。89 份结果累计 2159 次通过、0 失败、47 次忽略，含两次 Cargo 命令重复执行的单元测试。两种受控驱动检查了原生参数、审批、共享取消与恢复，未访问真实厂商。`wp4-full-a-last` 前端 14 项静态、206 项单元、双内核各 58 项通过。全检期间另补普通节点计时及调整入口取证，新增部分按以下记录单跑。开发证据不覆盖干净提交的独立门禁。
- `wp4-daem-a`、`wp4-startup-a`、`wp4-delivery-a` 串行执行，使用测试构建 `auri`（SHA-256 `80700cab1c91cb950f9365f6a4affd2bf35b6f330417015e2ac4c551a96b8fc9`），4 件原件与 3 件隔离副本摘要未变。DAEM-006 原正式新根依次 504.471、553.524、592.498、492.616、522.305 ms，4/5 超 500 ms，**failed**。五次停机 62.418 至 83.410 ms，三次空闲常驻均 18,034,688 字节，处理器 0.000%。另跑后段，单向延迟第 95 百分位 3.066 ms，三次受管组回收 581.040、574.000、579.229 ms 均排空且锁可重获。两项诊断通过不抵消失败。
- HINTG-015 独立诊断同样使用硬件不可导出身份。新根 552.424 ms，已有双库原根冷启五次为 66.652、71.908、99.757、67.998、87.508 ms。各轮另开管理连接 16.256、10.560、16.138、15.648、15.941、11.333 ms。同根身份一致、原进程退出、锁释放。保留与普通发行程序及真实窗口的区别。
- `wp4-standalone-build-b`、`wp4-desk-lint-b` 复核计时入口、Clippy 及用例和全仓规格。只给测试自身传入选件变量，普通业务子进程不继承这些测试位置和摘要。最后一版 macOS 桌面两种特性各 8 个目标仍通过静态检查。以下三组按同机独占顺序运行，使用上述 `wp4-pair`。计时测试与普通程序分开，`wp4-perf-build-a` 另建 Release 测试与两件夹具，逐件核实。
- `wp4-ordinary-node-a` 普通节点每个新根从创建前至管理状态实收，单位 ms，638.675、506.879、579.990、519.007、533.247。第五根写入一个已完成的合成回合后同根冷起 73.208、75.706、100.362、57.642、68.098。逐轮另开管理连接 15.625、10.813、15.786、15.406、10.773。身份、两库文件、进程和锁均核实，诊断脚本正常结束，首次初始化 5/5 超 500 ms。对照[第 6 批分段证据](../verify-driver-integration-boundaries/plan.md#分别核对三种启动条件)，差值与硬件身份首次固化及必要校验耗时一致。普通程序没有分段钩子，不能把差值全部归为硬件。建议换受支持硬件与系统同条件复核。保留原初始化、签名验签、保护等级和判据，不用延后鉴权或预启动替代。
- `wp4-baseline-a` DESK-003 的普通发行节点与桌面均与 `wp4-pair` 摘要一致，五轮首屏、冒烟总时长和热握手中位数按原判据通过。依次为从入口累计到附着、首屏及从创建前到冒烟退出的中位数，单位 ms。首次 544.841 / 1103.112 / 1193.153，同根有历史冷起 92.033 / 535.822 / 641.033，活节点 5.623 / 483.282 / 592.020。原始文件为 `testing/runs/m3-desktop-shell-and-foundation/desk-003-43656-1797376227831634700.json`。这项不测普通窗口可操作时刻。

`wp4-boot-a` 实际普通窗口使用 Release 观察器。每次均实收内核身份、协议 1、同用户、默认硬件保护和三件文件的持有者，五次、五次和一次节点启动，11 次独立核实进程退出、端点关闭及重获原锁再释放。单位 ms，从创建桌面进程前算起。

| 条件 | “新建”可操作 | 打开对话框 | 各列中位数 |
| --- | --- | --- | --- |
| 新根首次 | 1331、1456、1280、1454、1436 | 1489、1592、1420、1591、1563 | 1436 / 1563 |
| 保留历史冷启动 | 774、757、775、604、816 | 925、923、922、819、903 | 774 / 922 |
| 附着原节点 | 567、675、704、611、711 | 721、826、841、788、862 | 675 / 826 |

- 前两组分别进程创建，第三组沿用同一创建身份。15 次合成任务均实收，已有会话连续增加至 11。新根到实际交互三次超过 1.5 秒，交互目标保留未通过。观测包括自动化查找、实际调用与响应，不能减去或全归于产品。活节点 300 ms 对应热握手。分三组与前述附着及首屏分段对照，主要差异已在附着前出现。保留后续独立样本，不反复调整启动路径。
- 开发范围已核对 PV1 至 PV5，PV6 完成可还原系统专用样本和观察器。Windows 普通程序的真实终端启用、设备批准、真实备份恢复及其依赖分支，隔离系统实际新装、两次序占用、事务内早晚故障、实际提交或回滚后的恢复、升级、修复、卸载与重装均 `not-run`。Linux、macOS 的原生执行及真实厂商未运行。正式重复组包、完整历史及独立结论按干净提交另列。以上不构成集成放行。
- 回退按[设计](design.md#Migration-Plan)保留上一整套可用程序、脚本及目录。独立部署先正常关窗、停机，核实退出和锁后才可按原组合切换。未验证的安装包不部署。安装事务受阻时只允许原包按已核实方向恢复。保留两库、原生会话、密钥及配置，不靠回滚数据消除问题。

### 上游资源补充观察

- [第 6 批 HINTG-Q02](../verify-driver-integration-boundaries/plan.md) 在本批基线上独占补测，`wp4-q02-diag-b`、`-c` 均用 `wp4-res-build-a` 的 Release 程序及配对替身。仅对自有测试进程在原脚本完成各轮采样后、确认下一轮前补充系统分类，未改原判据或生产代码。两组各命中一次，九轮业务均排空、重获锁，六条共享线程稳定。资源脚本均退出 1。附加采样可能影响时序，不代替原独立复验。
- 第一组附加快照每轮多一条线程。第二组单列系统[已退出标记](https://learn.microsoft.com/en-us/windows/win32/api/processsnapshot/ne-processsnapshot-pss_thread_flags)，九轮附加快照各另有一条已退出线程，存活身份与原样本均完全匹配。按零起算第 2 至 8 轮句柄数为 144、145、145、147、145、143、143。按[句柄类型](https://learn.microsoft.com/en-us/windows/win32/api/processsnapshot/ns-processsnapshot-pss_handle_entry)分类时，指向本进程存活线程的句柄各为 6、7、7、9、7、6、6，指向已退出线程的均为 1。事件类先 13，增至 14 后回到 13，未分类由 117 降到 116。末轮 13 条存活线程中出现一个新无名身份，替换前后起点均落在 ntdll。模块起点不能确定分配者，未排除系统、运行时或业务路径的影响。保留整进程不增长要求，不能用最终回落抵消中间增长或身份替换，也不据此判定实例泄漏。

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
| NPKG-001 | pkg_test_resume | `9651f83db55f666c07c4a3c231786b4fabd21291` | not-run | T isolated-source、graphs、fetch、arch、doc、consumers、outside、drivers、fixture。12 包依赖方向，三项静态门禁 18+7+19，文档测试 1+25，六组消费者，工作区外本机和远程例程，两件 x64 外置程序编译、导入和夹具检查通过。R pack-a-build、pack-b-build 有节点摘要，均止于桌面构建。缺无图形系统、完整普通桌面与嵌入对照、两包清单和实际装载比对。长目录失败归 005。 |
| NPKG-002 | pkg_test_resume | `9651f83db55f666c07c4a3c231786b4fabd21291` | not-run | R pv2-all-a-embedded-lifecycle 4 项通过，R full-a-pv4-rust 有部分 HINTG-015 单测。T perf-build 的 m3、m4 仅编译。缺无头正式组合、完整准入及分帧与停机时序、三组测量和 DAEM-006 正式五轮。005 的测试进程不计普通节点。 |
| NPKG-003 | pkg_test_resume | `9651f83db55f666c07c4a3c231786b4fabd21291` | not-run | T outside 与 T npkg_003_004_standalone_remote_receives_authorized_frames。受控宿主下外部远程 1 项命中，五个进程分别收到撤权、提醒设备撤权、重配、热关闭及停机结果。R pv2-all-a 中 m4 为 11 项、m5 常规 10 项通过。缺普通节点本机实连、非交互拒绝、真实终端开启审批和后续普通节点链路。 |
| NPKG-004 | pkg_test_resume | `9651f83db55f666c07c4a3c231786b4fabd21291` | not-run | T client-native、client-local、client-remote 各 21+1、14+1、8+1 项通过。上项外部回环及 R pv2-all-a 中 CLTR-007 本机和远程、DREG-012 已命中。driver-model-permission-switch 记录了 HINTG-008、015、DREG-005 等单项通过，123 项整组中断，缺结束汇总。正式桌面、远程实机、7/8 序号及迟到回执全链未齐。 |
| NPKG-005 | pkg_test_resume | `9651f83db55f666c07c4a3c231786b4fabd21291` | failed | NPKG-Q01。两种构建原 DAEM-005 在 264、282 字节纯英文根均失败。T storage 63 项通过。T release-storage_integration 2 项，T release-headless_session_loop 独立短工作区 1 项通过。R pv2-all-a 中存储 14、备份 11、展示 21、只读扩展 20 项通过。完整原链、TSREF-007、普通发行节点及人工恢复未齐。 |
| NPKG-006 | pkg_test_resume | `9651f83db55f666c07c4a3c231786b4fabd21291` | failed | NPKG-Q02、Q03。R full-a-start-* 单变更 13 例、全仓 376/376 场景结构和 build:rust 通过。R full-a-last-pv4-web 的单测 206，Chromium 与 WebKit 各 58，均命中 smoke 1、workbench 19、recovery 7、composer 5 及 WKBN-036、037、DREG-012。R supply-a-* 依赖检查与两项 npm 审计通过。全历史检查与 check:rust 退出非零，协议和全量后段未齐。 |
| NPKG-007 | pkg_test_resume | `9651f83db55f666c07c4a3c231786b4fabd21291` | not-run | T fixture 双夹具驱动检查、R pv2-all-a-read-only-extensions 中 DREG-005 零连接分支通过。缺正式桌面三组五轮、真实窗口、关窗重开、活跃及待审批、共享双会话定向取消和恢复。 |
| NPKG-008 | pkg_test_resume | `9651f83db55f666c07c4a3c231786b4fabd21291` | not-run | 浏览器中有重连回归。缺正式程序默认超时、迟到握手、身份与版本拒绝、原生提示、意外断线重连和锁对照。 |
| NPKG-009 | pkg_test_resume | `9651f83db55f666c07c4a3c231786b4fabd21291` | not-run | R pack-a-build、pack-b-build 均无成包完成、校验退出或正式包摘要。两次组包、包表、嵌入载荷和错误输入反例均缺完整结果。 |
| NPKG-010 | pkg_test_resume | `9651f83db55f666c07c4a3c231786b4fabd21291` | not-run | 无合格包及获准的可还原实机。未验新装、入口、实装双进程与两驱动、失败提示。 |
| NPKG-011 | pkg_test_resume | `9651f83db55f666c07c4a3c231786b4fabd21291` | not-run | T synthetic 为合成检查。未实测两种启动次序、实际占用、升级修复卸载拒绝、任务连续和恢复入口。 |
| NPKG-012 | pkg_test_resume | `9651f83db55f666c07c4a3c231786b4fabd21291` | not-run | 未实测早晚事务故障、实际回滚与重启、成功升级、降级阻断和两方向各两种清理故障。 |
| NPKG-013 | pkg_test_resume | `9651f83db55f666c07c4a3c231786b4fabd21291` | not-run | T npkg_013_original_device_reads_persisted_session_after_restart 在受控宿主命中 1 项，原设备、历史、分段读取 206 和撤权通过。缺真实卸载、保留数据、原包重装及入口实连。 |

### 集成 R1 中断点

受测提交 `9651f83db55f666c07c4a3c231786b4fabd21291`，相对 `2f4aa438` 的 92 件变动。原轮独立 tester `package_tester_relay`、Tech/Sec `package_tech_relay`、Spec/QA `package_spec_next` 在中断后无法恢复。依次由 `pkg_test_resume`、`pkg_tech_resume`、`pkg_spec_resume` 接替，分别复核原触发条件、实现及同轮证据，不继承签字。保留原轮次和上述五领域。依据 `testing/runs/package-windows-node-desktop/tester-R1-resume-{summary,issues}.md` 及其逐项引用。表中 T 为 `tester-R1-`，R 为 `r1-`，文件省略 .txt。Windows 005、006 失败，其他 11 项不完整。Linux 和 macOS 001 至 008 原生均未执行，009 至 013 仅适用 Windows。两套成包均停在桌面构建，未取得有效候选。补记原版 `pre8-{locked,other,version}-a.txt` 三项建窗前均无提示，受测版仍需逐项对照。

两位审查者按同一受测提交核对上述记录，独立结论均为 `blocked`。T01、S01，T03、S04，T05、S02 分别同源，保留独立编号和等级。Q01 的 267 来自失败后的工作目录对照。Q02 沿用 HINTG-Q04 的原门槛。Q03 用同版原程序按原时限串行复测三项均通过，见 `r1-workspace-recheck.txt`，尚欠完整重跑。未将负载推断为根因。先完成 R1 修复与原轮复核，再按规则安排一次全新 R2。任何必验项未通过均不放行，4.1 至 4.5 保持未勾选。

### 集成 R1 修复开发核对

以下记录对应 `306f5cfcf6fae787ed972e55fe36ec8d0c65628d` 上的工作区差异。证据在本变更运行目录，省略 .txt。开发用的 `wp4-pair` 是此前程序，不能代替新受测提交。问题状态由独立复验回填，保留上轮发现、原提出者和验收限制。

- T01、S01。删根后尚有登记，原启动检查只认目录，`fix-journal-red` 预期拒绝却成功。现在仅受管布局在已取得只读共享句柄后核实当前用户的产品族登记，存在、拒读和未知均不进业务。独立副本不查该键。`fix-journal-green-a` 在进程私有注册表与两版入口对照通过。`fix-platform-test-a` 平台全特性 101 项通过，4 项忽略，`fix-platform-clippy-a` 通过。
- T02、T04、T06、T07。首次写值失败留下空键、提交写后失败无法按真实回滚更正、子安装可进恢复，分别在 `fix-guard-red-b`、`fix-guard-red-c`、`fix-outer-red-a` 复现。只补偿本次新建且仍无值无子项的键。仅匹配的原事务回滚在恢复实物后、尚未开始删除时可更正提交方向。接手不允许改方向，普通子安装和升级移除内层都拒绝。系统目录查询区分当前进程和模拟用户，身份不明禁止回退。`fix-guard-users-a` 用私有登记、试验目录和测试调用覆盖 11 组事务、10 组故障、占用及令牌选择。目录选择用替身，未切换用户。`fix-guard-set-a` 另编译核实两普通版本和 13 件隔离样本的维护 DLL。
- S07。`fix-occupancy-red-a` 复现通用拒绝冒充占用。`fix-occupancy-green-b` 核对单一预检失败前的确切原因，排除晚到、矛盾及非占用，另用真实独占句柄作对照。两种完成方向增加删除共同目录后尚未回写、清除登记前失败的独立样本。实装、真实事务和接手仍待 NPKG-010 至 013。
- T03、S04、S06。启动与回收使用同一受管身份并限时，原检查失败不妨碍清理。见 `fix-reap-a/startup-c.log`、`cleanup-c.log`、`entry-b.log`、`reject-a.log`、`reconnect-a.log`。覆盖卡住、中止、指标无效、同号替换、所有者未交付、端点未就绪但已持锁、异根仍活及原错误保留。两版布局 18 次拒绝和已有节点存活、三种附着拒绝的图形与冒烟、失联后关闭及显式重连均有开发证据。Unix 按系统创建时间核实，缺失身份不能证明延续或排除残留。`fix-identity-win-*` 核对进程、直接消费者、恢复及静态门禁。Linux x64 与 macOS ARM64 交叉检查见 `fix-identity-cross-*`，早于共享枚举最终改动，两平台原生仍未执行。
- T05、S02、S03、S05、S08。见 `fix-wire-build-b.json`、`fix-wire-direct-d`、`fix-wire-gui-{active-d,approval-a,shared-a}`、`fix-wire-timeline-a`。核对两程序各段实收、未绑定请求、启动与列表计数、工作区与四项非敏感环境差异。11 个检查点和 27 项反例。实际窗口读取选中模型 14 次，关窗重开零新增调用，恢复两种原生入口、观测更新、未选项无回填。早期误用控件名称与遗漏 ACP 恢复合法空列表已修正。观察器使用单独核准的绝对路径、版本、摘要，另核无全局 Node.js 的观察进程，见 `fix-wire-observer-no-path-a`。
- S09。出口合帧把两类空文本统一，离线行和发送端计数不足以区分。见 `fix-live-build-a`、`fix-identity-shared-{build-c,c,clippy-b,negative-digest-a}` 及 `fix-live-ps-a`。工作区外程序只开 remote，受控宿主两回合在途时订阅。A 定向取消后 B 仍运行，获准完成计数为 0，B 新进度实收到达才放行，正常结束后计数为 1。双方实收的会话、代际、轮次与终态序号一致，撤权、退出和回收通过。错误夹具摘要被拒，报告校验 1 正 8 负。普通与实装组合另有本人批准的实时观察步骤，未执行，不以此次受控结果代签。
- `fix-reap-a/baseline-a.log` 按 DESK-003 五轮开发核对，默认硬件不可导出，新根首次、原根重启的首屏中位数分别为 961.890 和 438.522 毫秒，已有节点握手中位数 5.734 毫秒，五轮复用同一创建身份。11 次退出均核实端点与锁。原始值见 `testing/runs/m3-desktop-shell-and-foundation/desk-003-18176-1797393137753542100.json`。此后抽取退出判据并补枚举失败测试。上述窗口计时不计入节点 500 毫秒判据或新受测提交的正式验收。
- Q01、Q02 保留原门槛及既有失败，未改工作区、驱动调用或历史。Q03 待在干净受测提交单独复跑完整 Rust 检查。正式性能测量与开发诊断分列，仍区分首次、冷启动、已有节点附着。

### 集成 R1b 独立复核

受测提交 `837ac7a98c7dbd5c970be4ecbf6d90cdf2db694d`，2026-12-16。由同一轮接替者继续，原提出者和接替原因沿用上节。独立 tester `pkg_test_resume`，Tech/Sec `pkg_tech_resume`，Spec/QA `pkg_spec_resume`。后两人分别核对相对 `9651f83d` 的修复、五个既有审查领域、同版逐例摘要、问题及执行证据。三方均为 `blocked`。修复核实限已验证的触发路径，不继承原版签字。安装、授权和原生实测另列。

独立记录 `testing/runs/package-windows-node-desktop/tester-R1b-{summary,issues}.md`。下表省略同目录 `tester-R1b-` 和 .txt。均由上述 tester 在该受测版本核实。Windows 13 例，3 项 failed，10 项 not-run，0 项 passed。Linux 和 macOS 的 001 至 008 原生逐例 not-run。009 至 013 仅 Windows，实际事务的交互与静默均未执行。

| 用例 | Windows | 证据和缺项 |
| --- | --- | --- |
| NPKG-001 | not-run | outside 两个独立客户端分别 74、119 包，单特性与锁定依赖核实。依赖、分层、驱动护栏 19、7、18 通过。缺独立普通、嵌入和正式包对照。 |
| NPKG-002 | not-run | 无头常规 34 过 6 忽略，启动信任 3、密钥配对 4、嵌入 4 和 cleanup 异常分支通过。缺无图形发行、三组测量及 DAEM-006。 |
| NPKG-003 | not-run | remote-legs 五进程分别核实撤权、提醒、重配、热关闭和停机。网关 11、远程 10 通过。普通本机及真人授权未验。 |
| NPKG-004 | not-run | 驱动切换 119 过 4 忽略，HINTG-008、015、DREG-005、012、CLTR-007 及回执治理命中。缺普通桌面、获准远端与 7/8 续接全链。 |
| NPKG-005 | failed | chain-debugB 原 DAEM-005 纯英文 264、282 字节分别在 278、305 毫秒退出 101。237 至 240、多字节两根、debugB-store 和 debugB-distinct 五根通过。tsref 双测试宿主签名恢复命中。存储 14、展示 21、备份 11、只读扩展 20 通过。发行及人工恢复未验。 |
| NPKG-006 | failed | Q02 历史门槛未通过。Q03 完整复跑通过。该版双内核、供应链及原生平台未齐。 |
| NPKG-007 | failed | counter、s04-a 两类漏报。fixture-debug 11 阶段、27 反例，tooling 模型与观察器、remote-shared 独立订阅及双回执通过。缺正式窗口、正式计时和本人批准。 |
| NPKG-008 | not-run | m3 桌面 11 过 6 忽略，m4 桌面 9 过。预算、迟到回调、半帧及未确认命令命中。正式程序三组提示和重连未验。 |
| NPKG-009 | not-run | guard 为受控模型，本版未制作和复核正式包。 |
| NPKG-010 | not-run | 缺实装包和获准的可还原环境，未验新装、快捷方式与实装程序运行。 |
| NPKG-011 | not-run | tooling、guard 合成维护拒绝、私有登记与真实文件占用通过。缺实装两序、升级修复卸载及连续性。 |
| NPKG-012 | not-run | guard 11 种事务与 10 个登记故障通过，未执行真实早晚回滚、切换、恢复、重启和降级。 |
| NPKG-013 | not-run | remote-restart 受控宿主重启后同设备、同历史、区间 206 和撤权通过。真实卸载与重装未验。 |

- Tech/Sec 核实 T01、T02、T04、T06、T07。T03、T05 继续修复，另报 T08。Spec/QA 核实 S01、S05 至 S09。观察器前两次预检因子进程自动补搜索目录失败，observer-no-path-c 在子进程内核实无法从路径解析运行时后完成核准入口测试。S02、S03、S04 继续保留。给审核用的路径隔离不传入受测程序。
- 当前两种验收假阳性按 blocker 处理，保留 T05、S02、S04 首报等级。空参启动时两件替身各一次真实进程、待机退出 0，零日志仍通过。测试者分别保留终态进程输入，停机和恢复后各有 1、2 件替身仍活，节点已停、锁已释放，11 个阶段与最终清理均未拒绝。独立测试者随后核实四件进程全部退出。该对照只能证明验收缺口。
- 主执行者同版 `r1b-solo-rust-a` 原三处超时消失，DAEM-033 等待配置列表超时。原目标两项见 `r1b-daem033-exact-a`。按原时限重跑 `r1b-solo-rust-b` 退出 0，独立复算 89 组、2168 次通过和 49 次忽略，含重复调用。Q03 原提出者同意关闭。`r1b-main-a-gitleaks` 48 个增量提交为零，历史 665 个提交、工具计数 656，13 个旧提交共 20 条，脱敏元数据差异 0。Q01、Q02 保持失败。
- `r1b-main-a-cross-codes` 为主执行者同版交叉检查。Linux x64 和 macOS ARM64 各 11 个后端包全目标全特性、macOS 桌面默认与全特性均退出 0。无原生执行结论。继续同轮修复及原人复核，按高危流程保留一次全新 R2。4.1 至 4.5 不勾选。

### 集成 R1b 修复开发核对

基线 `f76ead1adcbacee9a4a1bf8b7c112b6fe5ae83f8` 加本轮差异，证据路径沿用本节前缀。保留 R1b 失败与未验项，以下仅供下一次同轮独立复核。

- T03、S04。启动、前台与远端夹具排他新建临时根。直接子进程保留句柄，管道不依赖阻塞读线程。Unix 脱组后限时重查原目录、锁、同用户端点进程、授权握手和映像。没有确认身份或已发送未确认时保留根，不按进程号终止、不再发停机。见 `fix-reap-b`、`fix-identity-r1b` 和 `r1c-main-win-b`。调试前台的分组只核对流程。
- 连接限时反例 `r1c-unix-red-a` 在 Linux 监听队列满时两秒内未返回。Unix 改为连接前设非阻塞，限时结束后只交付已连接且恢复阻塞的流。`r1c-linux-final-platform-a` 70 过 1 忽略。早期环境进程组为零、缺工具的结果保留，见 `r1c-unix-pgrp-a` 及 `r1c-unix-group`。同源桌面测试程序完整链接见 `r1c-linux-desktop-link-a`，`r1c-m3-guest-a` 两项脱组反例通过，含观察失败、迟到、未确认和取消，结尾无测试进程或该组临时根。以上在无联网、无共享目录的 QEMU Linux x64 内存环境内使用普通用户，内核和运行库按 Debian 签名索引及摘要核对。仅为补充，原生平台未验。
- T08。两份替身按本机字段核实继承。Windows 保留四项，Unix 只用原有搜索路径。见 `fix-wire-r1b`、`r1c-watch-direct-a` 和 `r1c-linux-mocks-direct-b`。两端分别验证握手、回合和恢复，11 个审计阶段及 43 个拒绝对照通过。
- T05、S02、S04。匿名 Windows 作业每次启动通知与累计数对账，专用副本逐一按进程号、创建时间和原句柄核实。收尾失败不能写完成记录。`r1c-watch-counters-b` 两件替身均验证空参及错参零记录、终态后保活、两次停机、异常及取消，也核对同名异根对照。原有开发程序与新替身下 `r1c-watch-active-a`、`approval-a`、`shared-a` 通过。诊断首轮控件因目录刷新失效，只允许重新定位本地单选项，`diagnostic-c` 三组各一轮通过。失联组 `recovery-c` 在目录查询过程中主动停机，被识别为无记录启动。固定要求特定探测的 `d`、`f` 与实际按需行为不符。改为在本轮新建弹窗看见两项已配置选项再取消，不提交会话或补发探测，`g` 至 `i` 三轮均通过。S03 同版正式窗口仍待独立复核。
- `r1c-main-win-b` 格式、全工作区全目标全特性 Clippy、平台、远端、桌面、Harness 护栏与依赖边界分别通过，五组通过数 77、15、14、18、19，忽略数 3、3、7、0、0。`r1c-all-clippy-b` Linux x64 节点及平台、macOS ARM64 节点、平台及桌面均通过，macOS 桌面另验默认特性。新增与改动的八份 PowerShell、四份 JavaScript 语法检查通过。

### 集成 R1c 独立复核

2026-12-16，干净受测提交 `e7c99551ef71fbd196a7b88895e46b3f12047963`。原 tester `package_tester_relay`、Tech/Sec `package_tech_relay`、Spec/QA `package_spec_next` 的会话在中断后不可恢复。由 R1b 同一组独立接替者 `pkg_test_resume`、`pkg_tech_resume`、`pkg_spec_resume` 分别复核原问题、修复和对照，未继承签字。原轮继续，尚未进入集成 R2。

证据目录 `testing/runs/package-windows-node-desktop/`。独立 tester 的 `tester-R1c-{summary,issues}.md` 结论 blocked。下表省略同目录 `tester-R1c-` 和 .txt。Windows 13 项，2 项 passed、4 项 failed、7 项 not-run。Linux、macOS 的 001 至 008 原生各项均 not-run，009 至 013 限 Windows。

| 用例 | Windows | 同版实测和限制 |
| --- | --- | --- |
| NPKG-001 | not-run | assembly-b 核两件发行程序、默认节点和两组构建。verification 核十二包生产依赖，consumers 六组通过，outside 两套工作区外程序。单独嵌入补验见下。缺无图形工具及无开发环境实机。 |
| NPKG-002 | failed | daem006 与 node-start 首次初始化各有四轮超 500 毫秒。普通节点锁、双根、十根访问、退出及诊断见 ordinary、node-roots。缺无图形实机。 |
| NPKG-003 | not-run | ordinary 核外部程序和同名异目录副本只得本机管理权限。错误节点、版本、重复握手与越权均拒绝。remote-legs 为五个受控进程，缺普通节点真人授权。 |
| NPKG-004 | not-run | remote-legs、remote-restart、remote-shared 与 observer-cleanup 核受控会话、区间、定向取消、重启及撤权。缺获准的普通远端连续与附件全链。 |
| NPKG-005 | failed | chain-debug 复现 Q01，debug-store 十根双库、debug-distinct 五个独立工作区、node-roots 普通节点十根以及 tsref 两宿主签名重连通过。缺真人恢复确认。 |
| NPKG-006 | failed | Q02 全历史 13 个旧提交共 20 条。scan、verification、同版全量及范围检查见下。Q03 同版未复现。 |
| NPKG-007 | failed | late 短留漏报、window-active 与 window-active-b 导航中断、startup 首次窗口超限。window-active-c、window-shared、window-approval 实收 14 次选中值。普通远端实时订阅和实装缺项。 |
| NPKG-008 | passed | 仅 Windows。旧版三组无提示，attach-verify 三类图形和三类冒烟拒绝。recovery 同根第一次放弃重连退出、下次失联后明确选择重连，未覆盖在途取消。断帧、旧回调、未回执及订阅由隔离对端核实。cleanup、observer-cleanup、desk003 与默认预算实测分列。 |
| NPKG-009 | passed | 仅组包与静态核验。assembly-b、readback 逐包对照来源、程序、安装表、内嵌文件及检查库。 |
| NPKG-010 | not-run | 缺可还原的干净测试机，未实际新装或从安装快捷方式启动。 |
| NPKG-011 | not-run | 两序占用与维护只见分项对照，未实装核验拒绝及活跃任务。 |
| NPKG-012 | not-run | 两组故障样本均已读回，未实测安装事务、早晚中断、恢复接手及升级。 |
| NPKG-013 | not-run | 受控重启不能验证卸载保留及重装识别。 |

#### 复现、性能与环境

- `tester-R1c-held` 持续保活正确拒绝。`tester-R1c-late` 在节点已退出、端点消失、锁释放后，终态替身延迟 650 毫秒再结束。ACP 停机检查与最终清理分别用时 776、867 毫秒，Codex 为 756、768 毫秒，四组均误通过。是审计漏报，不能推断产品自行漏停。额外空参和错参的八组 `inject-*` 均拒绝，零新增记录。按原始计数，`reopened-codex-none` 由 1 增至 2，其余七组由 2 增至 3，更正问题记录中统一写作 2 至 3 的口径。
- `tester-R1c-navigation-errors-b` 两次在 restart 后、恢复输入发送前报缺少导航按钮。已知窗口、节点与驱动均已退出。首次收尾 3 秒后尚有四个未记录身份的作业成员，归属和退出不可追溯。`navigation` 对照中，初查标题未命中，找到目标行后标题已就位。原两次未捕获当刻控件状态，不将该对照当作已证实的故障根因。
- 独占实测 `tester-R1c-{daem006,hintg015,hintg015-diagnostic,node-start}`。DAEM-006 五个新根分别 550.294、543.517、468.931、535.537、531.323 毫秒，退出 101。空闲常驻 17,432,576 字节、处理器 0%，另跑增量第 95 百分位 3.058 毫秒、回收最长 576.208 毫秒。普通发行节点五次首次初始化 563.490、509.279、541.112、547.966、497.679 毫秒，同根常规冷启动 71.054 至 104.696 毫秒，已有节点管理附着 15.672 至 16.261 毫秒。与[第 6 批分段诊断](../verify-driver-integration-boundaries/plan.md#分别核对三种启动条件)相符。建议在其他受支持的硬件和系统按同一保护方式复测。保留原 500 毫秒限值，不跳过身份初始化。
- `tester-R1c-{desk003,startup}`。DESK-003 冷首屏、冷总时长、热附着握手中位分别 1068.544、1162.144、5.671 毫秒，原例通过。普通窗口三组各五次。新根到可操作 1213、1323、1276、1291、4149 毫秒，常规冷启动 621 至 672 毫秒，已有节点到可操作 496 至 727 毫秒。热附着握手与窗口可交互分别核对。第 5 个新根超 1500 毫秒，4274 毫秒看到对话框。`r1c-main-q06-timeline-a` 按合成根文件时间旁证，节点、展示库与 WebView 缓存目录分别约 51、564、897 毫秒出现，与前四次相近，尚不能把后续延迟归因于特定模块。
- `r1c-clean-{rust-a,web-a,build-a}`。Windows 完整 Rust 检查 89 组、2176 次通过、50 次忽略，含重复调用。保留 ts-rs 属性告警。前端 14 项静态、206 项单测、Chromium 及 WebKit 各 58 例通过。普通构建通过。`r1c-clean-a-{suite,spec}` 核单变更 13 例、全仓八项活动变更、376 个场景映射。`r1c-main-supply-a-codes` Cargo 依赖策略与两项 npm 审计通过。`r1c-main-a-gitleaks` 增量 50 个提交零命中，全史 667 次修订，工具扫描 658，旧条目脱敏元数据差异零，退出 1。未读命中正文，不改历史。
- `r1c-pack-{a,b}-build`、`r1c-read`、`r1c-manifest.json` 和 `r1c-pe-proof.json`。两套各 1907 个源对象、15 份样本、27 项输入及 9 项表结构反例、11 组模拟事务和 10 项登记故障。共 30 个独立包号，各核 18 表。普通 MSI 的 SHA-256 分别为 `6b572b877077dd76cd4375e8d30c93e80b2a7f239ba17eab059581a601f775b2` 和 `deafef6ee33390ed2128525116ed7f903b713349b871064f9e442aabb34a0a08`。节点、桌面分别差 20、24 字节，均为时间戳或调试标识。检查库另含本包号及程序摘要。程序运行用 A 组原件副本，未混装、安装或发布。
- `r1c-main-a-cross-codes`、`r1c-clean-linux-*` 和 `r1c-clean-linux-summary.json`。Linux x64 与 macOS ARM64 后端、桌面默认及全特性交叉检查与 Linux 工作区 Clippy 通过。无外网、无宿主共享目录的 QEMU Debian 13 x64 内存环境以普通用户实跑，11 个后端库 753 过 2 忽略，补齐工具后工作区依赖 37 过 1 忽略，脱组两例与观察器四例通过。DAEM-005 调试态两次未在原 80 毫秒取得重置，另次观察于 168 毫秒收到。原 Release 流程就绪 713 毫秒，A 换代与 B 原代 5 到 10 通过。仿真仅作补充，不作为原生验收或性能样本。
- `r1c-clean-attach-timing-a` 保持 5 秒入口预算。延迟监听 1.2 秒时约 1.212 秒附着，迟到后握手超时和一直未监听分别在约 5.0003、5.0006 秒拒绝。无第二次完整预算。`tester-R1c-release-temp` 确认十个短前缀下合成根均离线、锁释放。自动审查拒绝递归清理，受限临时目录保留。

#### 后续补验与同轮决定

- 原 tester 在 `tester-R1c-addendum.md` 核实八组启动数更正、第 6 批原测试者的 22 份补测记录和 Windows 显式嵌入构建。`r1c-clean-embedded-a` 使用独立干净导出、空目标目录和四份已核实前端资源。首次 `--features in-process` 发行程序 SHA-256 为 `D3E6F9EF371AD99021876031175C3F36221428589A20F55CE6F28043C78B39A1`，单独测试 DESK-018 通过。测试后同名件与首件分列，不参与组包。001 仍不完整。
- [第 5 批](../align-driver-binding-capabilities/plan.md)、[第 6 批](../verify-driver-integration-boundaries/plan.md)、[第 7 批](../verify-independent-extension-lifecycles/plan.md) 各原 tester 分别留证。Debug 237、238 字节与 Release 237 字节完成恢复。264、282 字节纯英文同根两种构建均在就绪前退出 101，单独工作程序在 Release 复现请求被拒，工作目录的系统错误 267 来自后置对照。第 7 批另补的 Debug 单独诊断被自动审查中断，记 not-run。保留 Q01，不更改原工作目录或保护策略。
- `tech-R1c-review.md` 与 `spec-R1c-final.md` 分别核实 tester 逐例结果、原始证据和五个审查领域，两者均 blocked。T03、T05、T08、S02、S03 的原触发已由各自接替者复核关闭。T09 属 blocker，S04 仍 open。Q01、Q02、Q04、Q05、Q06 均 major 未关。Q03 维持关闭。按[本轮取舍](design.md#集成-r1c-修订取舍)修复验收入口，保留 4.1 至 4.5 未勾选和后续独立 R2 要求。

### 集成 R1c 修复开发核对

`21765135` 相对 `e7c99551` 只改五份记录及设计。以下为开发验证，普通窗口、节点与外置程序来自已核实的 `e7c99551`，未代替下轮干净提交的独立实测。同目录证据省略 .txt。

- T09、S04。检查点读取时保留逐件状态，停机后发现仍活跃或停机间隔有新增专用进程时拒绝并记住失败。同根拉起前、显式重连前及最终清理分别核对。异常回收继续用原句柄、映像、创建时间、作业和摘要。`r1d-stop-c` 在静态运行库两件替身上核实延迟 650 毫秒释放、最终清理、直接收尾时节点仍在线、重启前新增且已退出、持续保活、异根隔离、空参错参、异常和取消。预设故障如实报错，最终均核对退出。`r1d-cleanup-b` 超时、取消、身份错配与监听前卡住对照通过。
- Q04。七秒内重新识别本轮进程、原窗口、标题和唯一按钮，导航最多一次。`r1d-nav-a` 受控判别 10 项通过。`r1d-window-active-a` 选错动态运行库测试副本，窗口检查正确拒绝。异常记录强制关窗和清理失败，`r1d-active-a-followup` 核实端点消失、锁已释放、已知节点和两件已记录驱动均不在场，未独立取得窗口身份。改用本轮另建的静态替身后，`r1d-window-active-{b,c,d}` 均完成 11 阶段及 4 次选中值，`shared-b` 与 `approval-b` 分别 11/7、7/3。每组通知与实际创建相符，均核实驱动退出。普通共享远程订阅未执行。
- Q06。保留原起点及门槛，新增窗口、自动化根控件时间。`r1d-startup-a` 单轮诊断按主窗口、自动化控件树、“新建”可用及对话框出现顺序，新根 1069、1102、1335、1474 毫秒，同根停净后冷启动 516、517、663、809 毫秒，已有节点 354、357、524、726 毫秒。`r1d-recovery-a` 离线关闭及明确重连通过。Q05、Q06 仍保留独立失败。未改变产品、保护策略或验收阈值。

### 集成 R1d 独立复核

2026-12-16，干净提交 `dcf3c0b734dd5a284844ff14f8bb38761675848e`。相对 `e7c99551`，`r1d-main-a-inputs.txt` 逐一核对 1908 个跟踪对象，1895 件未变，13 件变化限 Windows 验收工具、指南与变更文档。产品、构建入口、锁及依赖未变。延续 R1c 的角色接替关系，原三方会话中断后不可恢复，由 `pkg_test_resume`、`pkg_tech_resume`、`pkg_spec_resume` 继续本轮独立核实，未继承签字。以下省略 `testing/runs/package-windows-node-desktop/`，独立测试证据简称省略 `tester-R1d-` 与 .txt。

#### 停机和窗口对照

- `late` 在两件真实替身的首次及恢复后停机，分别直查和直接进入最终清理。八组均在首次存活状态拒绝。四次直查用时 0 至 13 毫秒，650 毫秒时替身仍活，随后自行退出，再启与最终清理仍拒绝。直接清理四次用时 24 至 76 毫秒，均确认退出。`held`、`cleanup` 另核持续残留、停机间隔新启动、异常、取消与异根。
- `window-active-{a,b,c}`、`window-shared`、`window-approval` 五场景共 51 个驱动检查点、22 次模型选中值匹配，均核实退出。原导航中断未复现。八组 `inject-*` 在关窗及重开时增加空参或错参替身，四组 ACP 由 2 增至 3、四组 Codex 由 1 增至 2，日志增量均为零。全部拒绝，作业最终无残留。见 `window-verify-b`，其中四组有强制关窗诊断。受控 `model` 的 16 正 48 负及 `nav` 的十项判别通过。
- `nav-edge` 五项反例失败。最后一次查标题期间换窗仍调用一次导航，读取成功时换句柄或进程仍接受。查标题迟到约 7.14 秒后仍调用，导航后回读约 7.17 秒也能误过。`spec-R1d-nav-{first,last,actions}`、`tech-R1d-nav-{deadline,probe}` 与 `tech-R1d-readiness-identity` 另核取调用对象、中途退出、换窗后的计时和模拟停止、发送、授权。只读前检查身份、只在循环末检查时钟，导致失效或逾期的同步结果仍被使用。均为受控控件，不代表真实命令被发往其他窗口。

#### 工程、发行及跨平台补验

- `r1d-clean-a-{suite,spec,prod-codes}` 单变更 13 例、全仓 376 个场景映射、锁定依赖与十二包生产依赖图通过。`r1d-clean-{build-a,web-a}` 普通构建、静态 14 项、单元 206 项、Chromium 和 WebKit 各 58 例通过。`r1d-main-a-client-codes` 原生、本机、远程三种客户端各通过 21、14、8 项及每组一个文档例。`r1d-main-supply-a-codes` 依赖策略和两项 npm 审计通过。`r1d-main-a-gitleaks` 增量 52 个提交无命中，全史 669 次修订、工具计 660，13 个旧提交 20 条命中与原脱敏元数据一致，退出 1。
- `r1d-pack-{a,b}-build`、`r1d-read`、`r1d-manifest.json`、`r1d-pe-proof.json`、`assembly-c`、`readback` 和 `pe-verify` 核两套独立发行组。各 1908 个源对象、三份锁及四份前端资源。每套各 15 份样本、27 个输入和 9 个表反例、11 个模拟事务与 10 个登记故障。共 30 个不同包号，各 18 张表。问题记录中的 `96427f1a…`、`5364d1a3…` 对应受信装配清单。普通 MSI 的 SHA-256 分别为 `07090e3d1346041ac8baaf632025861ec6415873c7c38b03b11a73ff26b2cccc`、`2e94c0b94a3448f17de4abb3d5628acd9ca6b0d6d6a199e3229e00a9c6f2973e`。节点、桌面各差 20 字节，仅时间戳及调试标识。检查库差 95 字节，另含包号和两件程序摘要。运行仅取 `r1d-pair` 核实的普通 A 组。未安装或发布。
- `r1d-main-a-cross-codes`、`r1d-clean-mac-in-process-a`、`r1d-clean-linux-*` 覆盖两平台后端和桌面目标交叉检查及 Linux 全工作区 Clippy。在无外网、无共享目录的 QEMU Debian x64 内存环境以普通用户运行 DESK-018 通过。另建 Linux 普通发行节点，172 个实际编译产物记录，无图形、测试或嵌入特性，保留链接器弃用告警。`r1d-clean-linux-emulated-auri-a` 在无图形及开发工具的仿真客体执行，未配置系统密钥服务，未选备用策略时返回 1 并离线。仅在独立合成根显式启用测试用备用策略后，状态、双库、诊断、同根排他、异根隔离、停机与重启身份一致通过。以上不能替代原生或正式性能判据。

#### 独立计时及逐例结论

- `tester-R1d-{daem006,hintg015,hintg015-diagnostic,node-start,timing-review}` 与 `r1d-main-window-breakdown`。DAEM-006 首次初始化 1005.347、552.423、520.413、523.281、529.691 毫秒，均超过 500 毫秒，退出 101。默认硬件保护，空闲常驻 17,379,328 字节、处理器 0%。单独诊断增量第 95 百分位 3.037 毫秒、回收最高 585.594 毫秒。普通发行节点首次初始化 497.766、553.668、549.698、581.037、554.025 毫秒，四轮超限。同根常规冷启动 57.936 至 90.757 毫秒，中位 80.138。已有节点管理附着 15.671 至 16.518 毫秒，中位 15.844。没有新的分段证据足以说明 1005 毫秒单次偏慢的确切原因。沿用既有硬件阶段定位和跨机建议，保留原判据。
- `desk003` 冷首屏、冷总时长和热握手中位分别 1048.201、1154.639、5.782 毫秒，通过原例。`startup` 普通窗口新根到“新建”可用 1349、1442、1336、1350、1408 毫秒。同根冷起 648 至 792 毫秒，热节点至可操作 527 至 852 毫秒。三组中位分别 1350、736、578 毫秒。新根主窗口 1065 至 1163 毫秒出现，取得自动化根控件另需 1 至 33 毫秒，“新建”可用另需 246 至 284 毫秒。本次未复现 R1c 第五轮的 4149 毫秒，但窗口身份问题仍可影响判定。未改门槛或优化产品。
- `tester-R1d-{summary,issues}.md` 结论 blocked。清单 SHA-256 为 `97C4B6D8ABBDD992B37831DAF556F7F44DCBC477A7408E8F412B1D3199AA803C`。`r1d-main-tester-checks` 核对 56 份记录共 176314 字节，文件长度与摘要均相符。Windows 两项 passed、四项 failed、七项 not-run。Linux 和 macOS 原生 001 至 008 逐项 not-run，009 至 013 限 Windows。以下引用 R1c 的结论均限相同产品、配置和未受影响的路径。

| 用例 | Windows | 复核依据及限制 |
| --- | --- | --- |
| NPKG-001 | not-run | assembly-c、engineering、scope 核双组和生产依赖。显式嵌入见 R1c 补遗。缺无图形工具和无开发环境实机。 |
| NPKG-002 | failed | Q05。首次启动超时。R1c 普通节点双根、锁、十个根沿用，仿真不补原生。 |
| NPKG-003 | not-run | 客户端三种入口均过。R1c 的本机管理及受控远端实连不补普通节点的真人审批。 |
| NPKG-004 | not-run | R1c 受控实连、区间、重启、撤权和断线适用。缺获准普通远端连续、附件及共享实时订阅。 |
| NPKG-005 | failed | Q01。R1c 双库、原链、单独工作程序和三批原测试者复核有效，同一长目录兼作工作区仍失败。 |
| NPKG-006 | failed | Q02。历史 20 条未消除。`r1d-clean-rust-a`、regression 核 89 组 2176 次通过、50 次忽略。Q03 保持关闭。 |
| NPKG-007 | failed | T09 八组拒绝，普通五组完成、六个终态。S10、T10 反例、Q04、Q06 及普通获准订阅缺口保留。 |
| NPKG-008 | passed | Windows 只含 attach、recovery、held、cleanup 实测，默认预算及受控断帧和回调对照见 R1c 同一产品。未延伸为在途取消。 |
| NPKG-009 | passed | 同版组包、读回与静态检查。两批各 15 份，未实装。 |
| NPKG-010 | not-run | 缺可还原的干净 Windows 实机，未真实安装及验证安装入口。 |
| NPKG-011 | not-run | 建模与占用对照不代替实装状态下的升级、修复或卸载。 |
| NPKG-012 | not-run | 已读回故障包，缺实际中断、回滚、恢复接手及版本切换。 |
| NPKG-013 | not-run | R1c 合成宿主重启有据，未验证卸载保留与重装识别。 |

#### 同轮检视决定

`tech-R1d-review.md`、`tech-R1d-recheck.txt` 和 `spec-R1d-final.md`、`spec-R1d-counts.txt`。两位原轮复核者分别核实上述五个审查领域及同版最终报告、56 份证据和原始样本。两方均阻断。各自关闭 T09、S04。Q03 维持关闭，Q01、Q02、Q04、Q05、Q06 仍 open。新问题 T10 和 S10 均为 blocker。依[本轮修订取舍](design.md#集成-r1d-修订取舍)继续修复验收脚本，集成任务 4.1 至 4.5 均保留，未进入 R2。

### 集成 R1d 修复开发核对

2026-12-16，基于 `f9f3a7a780bfc52b9f96eae1d19680f2a1d55b42` 的开发差异。仅调整 Windows 窗口验收工具、回归与指南。沿用 R1d 核过摘要的普通 A 组程序和两件专用替身。下列开发记录位于同一证据目录，省略 `r1e-` 及 .txt，不能代签同版独立验收。

- S10、T10 对照见 `nav-b`。19 组中 5 组按预期定位，14 组拒绝。单次同步读取迟到的五组实际用时 7107 至 7152 毫秒。导航后才延迟回读的组只调用一次，未采信结果。其余迟到组未调用。更换句柄、进程或进程退出后不采信标题。
- `window-a` 的 37 组后补充进程仍缓存旧主窗口句柄的情形。刷新前 `cached-before-a` 在首项错误采信就绪，修复后 `window-b` 六组正常、37 组拒绝。覆盖可操作计时、目标标题、输入、回读、停止、发送及模拟批准。已完成一次录入后发现窗口异常的情形没有发出点击。发送前、终态和模型回读均核对目标。
- `actual-active-{a,b,c}`、`actual-shared-a`、`actual-approval-a` 五次真实专用窗口，51 个进程检查点全部对账，22 次选中值一致、6 次终态、4 次原生恢复。每次末尾均核到驱动归零。另以 `proc-a`、`cleanup-a` 检查停机仍活、650 毫秒短留、无记录启动、清理及异根。
- `recovery-a` 失联关窗与显式重连通过，原身份只收到一次。`startup-a` 仅各一组诊断，首次初始化、常规冷启动、已有节点附着的“新建”可用和弹窗可操作分别为 1277/1433、679/832、487/702 毫秒。不替代节点或桌面正式计时。原独立意见、门禁与任务勾选保持原状，交原轮三方复核。

### 集成 R1e 独立复核

2026-12-16，干净受测提交 `8f24bc94d8d862eb2d9da31b661ea41879b54498`。沿用原交接，`package_tester_relay`、`package_tech_relay`、`package_spec_next` 因原会话中断无法继续，分别由 `pkg_test_resume`、`pkg_tech_resume`、`pkg_spec_resume` 独立复验，不继承原签字。证据位于 `testing/runs/package-windows-node-desktop/`。下文省略独立测试文件前缀 `tester-R1e-` 及 .txt。

#### 受测输入及工程验收

- `r1e-main-a-inputs` 核对 R1d 的 1908 个 Git 对象和本次的 1909 个。其中 1900 个相同，9 处差异仅 6 份 Windows 验收脚本、指南和两份变更记录，产品与构建入口未变。脚本语法见 `r1e-main-a-ps-verify`。
- `r1e-main-engineering` 汇总同版构建、完整 Rust 89 组 2176 过、50 忽略，前端静态 14 过、单测 206 过、Chromium 与 WebKit 各 58 过。客户端默认带原生、本机、远程分开执行，各过 21、14、8 项和各一例文档测试。单变更 13 例、全仓 376 处场景映射与 12 包生产依赖图通过。Linux、macOS 后端及桌面交叉检查和 Linux 工作区 Clippy 通过，原生验收仍缺。
- `r1e-main-supply-a-codes` 依赖准入及两项 npm 审计通过。`r1e-main-a-gitleaks` 增量 54 个提交无命中。全历史 671 次修订、工具计 662，13 个旧提交共 20 条命中，脱敏元数据对照不变，退出 1，保留 Q02。
- 两组 `r1e-pack-{a,b}-build`、`r1e-read`、`r1e-manifest.json`、`r1e-pe-proof.json`，受信清单分别以 `03707d79` 和 `73b08507` 开头。各含 15 件实包，30 个独立包号，每件核 18 张表。每组 27 个输入和 9 个表反例、11 个模拟事务、10 项登记故障。两份普通 MSI 的 SHA-256 分别为 `6c48c9c077a01f7769c9c2bcf103ad93ad4c0d19fba850cab368694c89d5feec`、`bab5a4a71adc27a02d8184f673ee36abc19e7b11a64b83eebadc4d928a6af21b`。节点、桌面及维护检查库对应的不同字节各为 19、20、91。差异仅为时间戳和调试标识，检查库另含包号和程序摘要。运行组取 `r1e-pair` 复核的普通 A 组，未安装或发布。

#### 窗口身份、截止和恢复

- `nav` 与 `window-guard` 的 19 组导航、43 组控件测试均符合预期。测试者另以 `nav-{first,last,edge}` 共 24 组覆盖换窗、引用替换、缓存句柄、查询迟到和进程退出。五组迟到分别在读取返回后拒绝，前四组未发导航，已调用的一组未重放。技术审查另以两段 3600 毫秒同步查询核对共用七秒截止。同步调用本身仍可能迟到，返回后不能再采用结果或补发操作。
- `actions` 的 6 正 120 负覆盖真实函数的内存控件路径。模拟输入、发送、停止、批准均在正常对照实际触发。引用变化在检查前被拒绝时，原 `end-check` 误要求再次刷新。测试者按拒绝位置调整计数，`end-check-b` 的 2 正 47 负通过。另核模型 16 正 48 负。两位审查者的阶段性独立对照分别为 64 和 150 组。
- `window-{active-a,active-b,active-c,shared,approval}` 五次普通窗口，51 个作业检查点、22 次模型选中、6 个原回合终态、11 次历史核对，4 次恢复。首次和重开后的额外空参或错参启动共八次，实测进程合计从 14 增至 22，驱动自报均未增加，全部拒绝，最后作业为空。四次故障场景另有强制关窗诊断。
- `window-verify` 中的五个摘要针对原始 `progress.jsonl` 文件。清单覆盖的是筛选字段再输出的报告，摘要各异。测试者以 `tester-R1e-window-provenance.md` 单独核对逐行来源，未更改原清单。两位审查者和主执行者分别复核保留字段，28、28、28、39、20 共 143 条事件摘要吻合。见 `tech-R1e-window-addendum.md`、`spec-R1e-window-provenance.txt` 及 `r1e-main-provenance.txt`。只有原测试者复核了未脱敏原文件。

#### 独占计时

`timing-review` 与 `r1e-main-window-breakdown` 分别复算 15:04 后的独占样本，单位毫秒。各行使用自身起点，普通程序保留默认硬件保护。

| 入口 | 首次初始化 | 同根进程冷启动 | 已有节点附着 |
| --- | --- | --- | --- |
| DAEM-006 原判据 | 508.054、563.1832、486.4133、489.4666、511.8265，3/5 超 500，退出 101 | 不适用 | 不适用 |
| HINTG-015 分段诊断 | 520.734 | 五次 50.302 至 81.555 | 六次 10.921 至 16.3 |
| 普通节点，每组五次 | 中位 520.455，3/5 超 500 | 中位 71.81 | 管理查询中位 15.635 |
| DESK-003，每组五次 | 首屏和总时长中位 1066.9589、1152.9957 | 首屏和总时长中位 485.9072、584.6453 | 累计握手中位 5.7853 |
| 普通窗口，每组五次 | “新建”可用中位 1339，实际打开弹窗中位 1461 | 可用 657，弹窗 799 | 可用 511，弹窗 646 |

- `daem006` 未通过，`hintg015` 和 `hintg015-diagnostic` 单独执行，单向传递 p95 为 3.041。保留 Q05 与 HINTG-Q01。第 6 批的[分段分析](../verify-driver-integration-boundaries/plan.md#分别核对三种启动条件)定位到首次身份固化与校验，本次仍未见可安全省去的重复工作，建议在其他受支持硬件对照。未改指标、密钥保护、就绪条件和起点。
- `desk003` 原判据通过。`startup` 普通窗口新根主窗口出现 1046 至 1226，取得自动化根耗时 1 至 35，“新建”可用再需 212 至 236。五轮可用 1296、1368、1312、1339、1440。第五轮到弹窗 1565，另保留原 4149 异常。握手、可操作、实收对话框分别报告，不能以计时中位数消去超时样本。

#### 逐项验收

`tester-R1e-summary.md`、`tester-R1e-issues.md` 与 `tester-R1e-manifest.txt`。主执行者在 `r1e-main-tester-checks.txt` 逐一核对 62 件共 275745 字节，清单 SHA-256 为 `1D9DB6AA347E4DB71C2DF3A6689B07E37F9FDF0DD63B6CEFBAE89C5184EF4C67`。独立测试者另核 R1d 56 份清单和 R1c 九份未变分支关联依据，见 `scope` 与 `records-check`。Windows x64 2 项通过、4 项失败、7 项未执行。Linux、macOS 的 001 至 008 原生项逐项均为 not-run。

| Windows 用例 | 独立结论 | 同版实测及未完成部分 |
| --- | --- | --- |
| NPKG-001 | not-run | 已核 12 包生产依赖图、普通与显式嵌入隔离。缺无开发工具、无图形服务的干净机器。 |
| NPKG-002 | failed | Q05。默认保护的 DAEM-006 和普通节点首次各三次超时。R1c 同根争用和异根保持原覆盖。 |
| NPKG-003 | not-run | 三种客户端构建和执行有证。R1c 本机管理及受控五条外连不替代普通远端真人批准。 |
| NPKG-004 | not-run | R1c 受控远程重启、撤权、区间及共享取消有效。普通工作台真实接续、附件和远端订阅未验。 |
| NPKG-005 | failed | Q01。普通和分离工作区的 DAEM-005 通过。R1c 的 264、282 字节同一英文长目录在创建进程时仍失败，双库入口及原独立复核结论均保留。 |
| NPKG-006 | failed | 完整工程与依赖检查通过，Q03 维持关闭。Q02 原有历史扫描命中保留。 |
| NPKG-007 | failed | 普通窗口和新反例已验，原 Q06 仍未解决。共享实时远程订阅缺普通实连。 |
| NPKG-008 | passed | Windows 六例附着、离线关闭与另次显式重连、异常退出及清理。原始默认五秒入口本版命中两次，六组分段见 R1c 未变路径。不外推为在途取消。 |
| NPKG-009 | passed | `assembly`、`readback` 与 `pe-verify` 核对双组实包及回读，不含安装。 |
| NPKG-010 | not-run | 缺可还原的干净隔离机，未新装和核对真实入口。 |
| NPKG-011 | not-run | 模拟事务与占用对照不覆盖实装升级、修复、卸载。 |
| NPKG-012 | not-run | 中断、回滚接手、版本切换、清理与恢复未实装验证。 |
| NPKG-013 | not-run | 同设备重启不替代真实卸载保留及重装。 |

#### 跨批 Linux 补充对照

- 主执行者使用同一干净提交交叉构建 Linux x64 Release 集成测试。见 `r1e-clean-linux-{integration,pv2}-a` 和对应的 `-inputs.json`。默认组及全特性组分目录，Cargo 实际选中 14 和 8 件，含各自双替身。全特性在新目录构建。保留链接器选项弃用告警。QEMU TCG、Debian 13 内核 6.12.117、普通用户 1000、纯内存根、无网卡或共享目录，仅客体回环。显式使用合成 CI 的 Linux 文件密钥配置。编译期宿主路径在客体内仅链接到本组 CLI 或测试资源，不改生产代码。这些均不是原生、实装、真实厂商或默认密钥策略的通过证据。
- `r1e-main-linux-supplement.json` 汇集七份 `r1e-guest-*` 记录内的 19 次测试程序执行，共报 345 过、1 失败、18 忽略，含重复。ACP-051 在精简客体因未带 Git 而无法创建测试仓库。补入已核测试工具后 `proto-git-b` 用原程序按完整用例名单独重跑，命中一例并通过，首次失败保留。19 项的名字和状态没有形成可连续抽取的同一行，另按程序列出的名称以 `--exact` 定向重验全部 19 项通过，见 `r1e-main-linux-confirm.txt`。未把复核次数叠入原计数。
- 覆盖驱动能力与会话恢复、共享取消与并发隔离、插件订阅和授权、存储、无头双库重启及停机。全特性 PV2 五个目标共 53 过、3 忽略，另以本组双替身、Node.js 和已编译的契约客户端单独命中 TSREF-007 通过。保留原生平台及真实授权缺口。
- HINTG-006 在 `r1e-guest-cycles-a.sh` 和同名 .txt 中按原入口单独命中一次。九轮均排空并重获锁，静置后各 11 条线程、9 个文件描述符、无子进程。按线程号和内核创建时刻核对全组与四条创建、一条回收和一条通知线程，身份均稳定。三件程序测试前后摘要一致。该结果不改变 Windows 的 HINTG-Q02 或任何未验门禁。

#### 同轮检视结论

`tech-R1e-review.md`、`tech-R1e-recheck.txt`、`spec-R1e-final.md` 与 `spec-R1e-counts.txt`。两位审查者均已核对五个绑定领域、逐例结果和证据清单。技术审查者关闭 T10，规格与验收审查者关闭 S10。原测试者关闭 Q04，Q03 维持关闭。未发现新增有效 blocker 或 major。交付仍阻断，Q01、Q02、Q05、Q06 仍为 major 且 open，集成任务 4.1 至 4.5 保留未勾选。修复影响按流程转一次独立 R2。

### 集成 R2 独立复审

2026-12-16。受审实现 `8f24bc94d8d862eb2d9da31b661ea41879b54498`，两位新审查者在干净提交 `e641738c69c4dc7df8decc5550f5d5a023ca8d72` 核查。两版之间仅本计划有差异。原轮提出者、接替原因、受测版本与逐次复核见[交接](#handoff)、[问题表](#findings)及[集成 R1e](#集成-r1e-独立复核)。以下文件位于本变更的 `testing/runs/package-windows-node-desktop/`，摘要均为 SHA-256。

- Tech/Sec `pkg_r2_tech` 的 `tech-R2-review.md`（`4224E3C63DA65C9A2E8AA9B9F3F23BDEBF636C802393E64C02B2EC7F78055C1F`）判定修复影响检视 `passed`。按 `tech-R2-evidence-c.txt` 核对逐项计数和计时。独立内存控件 43 项及 `tech-R2-navigation.txt` 另 4 组导航均符合。累计 7091 毫秒返回后拒绝操作，调用为零。同步系统查询尚在执行时不能中断。复算脱敏后的 143 条窗口事件，未独立读取脱敏前的原始字段。
- Spec/QA `pkg_r2_spec` 的 `spec-R2-review.md`（`112EB85D0C15F8DF16D665902C86C49054FA099F5B450DD16C6A96013D1F6C18`）判定修复影响检视 `passed`。见 `spec-R2-recompute.txt` 及 `spec-R2-controls.txt`。十种合成输入逐组比较 `dcf3c0b7` 与 `8f24bc94`。累计延迟旧版 7216 毫秒且已触发一次，新版 7179 毫秒未触发。错窗、失效与目标标题不符均拒绝，触发后失效未追加第二次。核对双组安装包的组装与回读记录，未进行实装。
- 两人各自复核 R1 至 R1e 的修复上下游及五个绑定领域的最高风险项。T01 至 T10、S01 至 S10、Q03 和 Q04 维持原轮关闭。均无新增有效 blocker、major 或结构性问题，不追加审查轮次。独立 tester 的 Windows 结果仍为 008、009 通过，002、005、006、007 失败，001、003、004、010 至 013 未执行。Linux、macOS 原生 001 至 008 未执行。Q01、Q02、Q05、Q06 均为 major 且 open，任务 4.1 至 4.5 未勾选，集成交付 `blocked`。

### Linux 发行构建与桌面渲染初查

主执行者在上述 `e641738c` 做补充诊断。保留未通过记录，不作为 tester 签字或原生验收。未修改产品、前端入口、桌面权限或 WebKit 隔离策略。

- `r2-linux-pair-f-{source,node,web,desktop,embedded,verify}-a.txt`。锁定输入的 1909 个对象前后相符。在独立空输出目录交叉构建 Linux x64 Release。先构建无前端的节点，再生成 4 份网页资源共 1,139,496 字节。普通节点生产依赖含 10 个内部包，普通桌面仅含 Client、Desktop、Platform、Protocol，均无测试特性及嵌入节点特性。显式嵌入组含 12 包。另建的 `desktest-a` 是测试程序，未用于这组运行，也未执行其桌面测试。保留链接器选项及网页体积提示。
- 复现使用 QEMU TCG、Debian 13 内核 6.12.117、2 个虚拟处理器、4608 MiB、普通用户、无网卡的内存客体。使用 CI 合成文件密钥设置、`WEBKIT_DISABLE_DMABUF_RENDERER=1`、Xvfb 与临时会话总线。普通 `auri` 和 `auri-desktop` 的摘要见 `verify-a` 和各次运行头。启动空数据根，桌面使用 `--smoke-exit-after-ready`。另由系统 MiniBrowser 加载仅含静态标题的本地 HTML，不经过 Auriga。脚本与记录分别为以下同名的 `.sh` 和 `.txt`。
- `r2-linux-x-probe-a` 显示服务可用。`r2-linux-x-smoke-a` 195 秒未得就绪，`r2-linux-x-phase-b` 可见节点、窗口、两库及 WebKit 网络进程，未持续观测到网页渲染进程。补齐语言环境与辅助功能服务后，`r2-linux-x-runtime-c` 和补入 Mesa 显示相关组件的 `r2-linux-x-runtime-d` 使用同一脚本和两件相同发行程序。两份运行记录摘要分别为 `50A5514FFB410792344E1BFC686C5989798DC322E058323DD8F9EA2033ECFCB8`、`49B97765EE9BED52422C79EA6020F7275F4B726886EA39C6FFB7ABDB22AB877E`。组件清单见 `r2-linux-x-manifest-{b,c}.json`，来源见 `r2-linux-x-inputs-*.txt`。
- 两组均产生两库和一把锁，桌面在 69 秒外部保护期限内未报就绪，退出 143。静态页三次检查均未读到目标标题，对照脚本退出 61，MiniBrowser 报 `WebProcess CRASHED`。两程序均报默认 EGL 显示创建失败 `EGL_BAD_PARAMETER`。虚拟机退出 0 只说明客体关机完成。首次就绪失败，后续在线附着、停机后冷启动均未执行，没有可用的桌面性能数据。
- 已定位到 WebKit 与共用图形栈的显示初始化环节。独立浏览器也会失败，Auriga 业务逻辑并非复现的必要条件。尚不能区分 WebKit 版本、EGL 提供者及驱动选择、虚拟显示与仿真兼容性，也不能排除独立产品问题。后续在受支持的原生 Linux 桌面按同版双程序与静态页分组核对，先记录显示会话、WebKit、驱动和 EGL 初始化结果，再核对实际工作台的首屏、重开和节点连续性。本轮排查到此为止。
