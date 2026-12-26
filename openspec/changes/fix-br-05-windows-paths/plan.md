# Plan

**Windows 九项通过八项，WPATH-002 仍未通过。** 长根原生提示确认后同次构建错误及时返回，双库与实窗联测、默认主窗验收通过。短根首窗关闭后两个浏览器进程超期，测试器实际终止一个。见[同版复验记录](#原生提示与进程退出复验)和[逐项判定](#verification-results)。

## Execution Model

固定基线 `86e8568f0db3ea1e6bfe1533cf5773853e00e3ba`。仅 `codex/fix-br-05-windows-paths` 独立工作区，主执行者兼 coder 维护计划与任务。tester 独立编写用例和验收。Tech/Sec 与 Spec/QA 分别独立只读审查，三者不继承开发对话。按仓库规则执行 R1、原轮复核及必要的一次 R2。

## Parallel Assessment

平台、进程及节点的入库修改由主执行者串行。实窗自测可使用固定程序副本与独占测试目录并行，重编后重新核摘要。独立验收及审查锁定同一干净提交，期间不改受跟踪文件。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC3 受控目录与显式探测 | 无 | coder | crates/platform/src/fs、crates/node/tests | 失败样本、路径适配与回归 | PV2 |
| WP2 | SC1、SC2、SC6 进程、原例恢复与联调目录 | 无 | coder | crates/platform/src/process.rs、crates/platform/src/paths.rs、crates/node/src、crates/node/tests | 同映像对照、同根及分离根分判 | PV2、PV3 |
| WP3 | SC1、SC4、SC5、SC7 实窗与存储 | WP1、WP2 | coder、native 自测 | testing/runs/fix-br-05-windows-paths、clients/apps/desktop/src-tauri/src、crates/platform/src/dialog.rs、testing/ci/windows | 双向三段及默认配置实测，受限项提交裁决 | PV3、PV4 |
| WP4 | 验收与检视 | WP1、WP2、WP3 | tester、reviewer、主执行者 | openspec/changes/fix-br-05-windows-paths | 干净提交和独立逐项结论 | PV1 至 PV5 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1、WP2 | 同一平台消费者，先隔离失败点 | 目录、进程、探测、恢复 |
| 2 | WP3 | 锁定同一程序对 | 实窗、双库、锁与保护 |
| 3 | WP4 | 收集同一提交的独立证据 | 仅更新记录并核差异，不合入整合分支 |

## Project Verify

仓库根目录运行，Windows 先点入 `testing/ci/windows-owner.ps1`。按 [tests.md](tests.md) 实核全部必验项。输入为本机锁定缓存、同版普通程序与替身，核对工具版本、源码和映像摘要。无外部凭据与付费调用，不做在线审计，不通过网络上传材料。无法取得的原件及跨平台环境单列。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change fix-br-05-windows-paths`、`npm run check:spec` | 两项通过且未冻结 |
| PV2 | `cargo test --locked --offline -p auriga-platform --all-features`，按 tests.md 构建唯一替身，`cargo test --locked --offline -p auriga-node --all-features --test headless_session_loop -- --exact daem_005_hard_kill_dirty_recovery_and_deep_path --test-threads=1 --nocapture`，另跑固定长度、分离根及单目标探测 | WPATH-001、WPATH-003、WPATH-004、WPATH-005，每个分组命中并实核身份、回收与原保护 |
| PV3 | `npm run build:web`，`cargo build --locked --offline --release -p auriga-node --bin auri -p auriga-desktop --bin auri-desktop`，按 Windows 单包指南前台实启与测试矩阵操作 | WPATH-002、WPATH-007、WPATH-008，原生默认窗口与数据根各断言分列 |
| PV4 | `cargo test --locked --offline -p auriga-node --all-features --test storage_integration -- --test-threads=1`，同包 `--test m5_probe_and_cross_client_e2e -- --ignored --exact transcript_recovery::tsref_007_two_hosts_signed_recovery --test-threads=1 --nocapture` | WPATH-006、WPATH-009，双库与恢复含真实读回，忽略项显式命中 |
| PV5 | `npm run check:rust`、`npm run check:web`、`cargo build --locked --offline -p auriga-node --bin auri`，三平台按 README 复核 | 编译、依赖门禁、协议、Rust 和双内核回归；分列平台、供应链与未运行项 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | Tech/Sec、Spec/QA | [Lens-Platform] [Lens-Security] [Lens-Harness] [Lens-Frontend] 目录身份、真实启动、控制面与默认主窗断言 | 双校验通过、两视角独立通过且问题关闭 | passed | 原生交互及回收取证增量 eb0eec2b 加四份产物，webview9-pre2 双校验通过，tech 与 qa 补充 R1 通过。 早期错误提示裁决经 reaccept-dialog 双校验及 tech、qa 两视角增量 R1 通过。pre-code 2833fcb5 加本专项八份产物，reaccept-pre 双校验通过。tech 与 qa 独立 R1 复核四条标准与联调目录增量通过，无新增高危问题。v3 绝对路径与拒绝处理增量经 pre3 双校验、tech 和 qa 独立复核通过，未新增问题。原方案 pre-code 86e8568f + v2（tests ec08d8df）。R1 -> R2，tech 通过，qa 提出 WPATH-Q01 后原轮复核关闭，tech 增量通过，独立 r2 复审通过。pre2 双校验通过  |
| 集成交付门禁 | Tech/Sec、Spec/QA | [Lens-Platform] [Lens-Security] [Lens-Harness] [Lens-Frontend] 调用边界、回收、下行、实窗与修前证据 | 同提交必验全过、验收与检视通过且问题关闭 | blocked | 9da049c4，tech、qa R1 支持独立判定 8 过 1 败，T05 未闭环。未进入集成。历史 3c04e3e3，R1 -> R2。tech、qa 同轮关闭 T03，delivery_r2 复核 T03 并在原 R2 关闭 T04。两视角与复审均认可 tester 的 6 项通过、3 项失败。无新增实现高危，因 002、007、008 未通过不准入。117b2cba 的 T01、T02、Q02 维持关闭。 |

## Main E2E

```yaml
mode: required
```

普通独立节点和 Vue 主窗，受控 ACP，独占合成根与端口。短根先行，固定权限，按本轮进程句柄、创建身份、状态与锁核实回收，禁止按名称清理。

针对 SC6 另测 Windows 相对输入一次解析、绝对路径保真、原生拒绝与默认窗口错误退出。使用相同物理根、权限和时限，保留原 D-15、D-16、VI-046 和 VI-056 功能结果与错误传递分项。

本轮接续 `eb0eec2b`，PV3 复跑 WPATH-002、007、008 与相对写法。普通程序、驱动和前端无改动时按摘要核对后复用 `3c04e3e3` 的冻结输入，未受影响的其余结果按原件和差异复核。测试端只在独立作业中操作归属已确认的系统提示。另跑浏览器观察工具反例，区分已出现的弹框与真正无返回、原句柄与历史快照、自然退出与实际强制终止。参见[设计](design.md#默认浏览器的原生交互和回收取证)。

## Risks

本机长路径开关保持原值。按[用户四条标准](proposal.md#success-criteria)逐操作保留结果。明确原生拒绝须同时核实反馈、数据保护与回收。超时、无有效依据或强清不得视为拒绝合规。目录准备、驱动实收、管理状态、实窗和双库五处证据互不替代。

## Handoff

交接本目录六类产物、固定基线与 PV1 至 PV5。证据相对 `testing/runs/fix-br-05-windows-paths/`。原交接的历史诊断和实验输出本机缺失，按本轮同条件实测。未授权接入、推送、归档或关闭原问题。

### 固定输入和证据口径

- 本地分支 `codex/fix-br-05-windows-paths`，基线 `86e8568f0db3ea1e6bfe1533cf5773853e00e3ba`。与 6.17 受测版 `c368357c` 间差异仅为文档。未改原整合变更。用户明确要求 Windows 目录一律使用绝对路径，系统拒绝只传错误，不做额外适配，见裁决提交 `bd8927f4`。原功能可达性留作历史。新版验收保留样本与时限，禁止替代方案。
- Windows x64 10.0.26300.0、WebView2 159.0.4402.55、LongPathsEnabled=0，沿用本机设置。Rust 1.98.1、Node 22.20.0。下列证据路径相对本机忽略目录 `testing/runs/fix-br-05-windows-paths/`，不随 Git 传输。固定代码、缓存、合成数据、受控 ACP 和真实本机通道。无在线审计、外发、付费调用或真实用户库。Windows 进程按本轮作业、原始句柄和创建时间管理。
- 旧交接的 `resume-3e6a/d16` 五份诊断文件和历史 `r-launch-a.out` 均未取得，未据此断言原始链路的唯一根因。普通发行程序基线见 `probe/baseline-ordinary.json` 和 `native/before/hashes.json`。基线节点、桌面、替身的 SHA-256 前八位依次为 `64DAAEA4`、`0148D238`、`16BCECCF`。构建测试替身可能重写同目录的节点程序。已剔除早期混入测试特性的 `native/base`、`probe/before*`，先单独锁定两份无特性的程序再构建替身。开发中间版本与测试专用配置均不作为最终默认组。
- 输入长度以普通绝对路径的 UTF-16 码元 / UTF-8 字节计，相等时只记一个数。扩展形式额外加 4/4，实长和写法以每条记录为准。平台测试中 225+22 已能建成空探测目录，后续额外子项在修前仍可失败，不能把整组失败等同于探测目录失败。
- `86e8568f..117b2cba` 产品范围为 Windows 的受控目录、路径/进程入口、节点及探测诊断、原生壳与回归。对基线 15 个产品及测试文件，无依赖和协议变化。最终交付记录另提交，受测版本不包含后续记录。

### 修前、修后和复验方法

本节和紧接的工程检查记录原基线到 `117b2cba` 的历史结果。`2833fcb5` 已按用户要求同步整合分支，以下旧记录不代替本次验收。

按上表 PV1 至 PV5 和 [独立用例](tests.md) 执行。PowerShell 先点入 `testing/ci/windows-owner.ps1`，锁定离线依赖，指定专项独享 Cargo 构建目录。以下现场脚本保存在同一忽略目录，仅适用于此工作区。从仓库根目录运行时，脚本名前加 `testing/runs/fix-br-05-windows-paths/`。重新运行须换新标签和私有根，禁止复用旧库。

#### 工作区与真实发送

由 `build_base_launch_config` 传真实工作目录，受管进程在 `CreateProcessW` 返回后立即保留错误，再由既有驱动桥按原类别处理。修前 `cwd-base.log` / 修后 `qaVerified/qaCwd.log` 的直接和受管结果均为 16/24。普通 264、282 及扩展 268、286 均已确认可访问，直接、受管各失败 4 次且均为 267。64、237、152/264、170/282 两种写法均通过相对读回。缺目录的受管入口修前在预检丢码，修后与直接调用相同。另见 `qaVerified/qaExtra.log`，相对、普通和扩展三次启动，空值在创建前拒绝，缺目录与文件占位都回 267。测试未拦截内核统计失败调用次数。修前 `native/before/work` 实窗 237 与 170/282 通过，64 与 152/264 在节点或窗口就绪处受限。264、282 各单击一次、各一条 `SpawnFailed` 267、草稿保留且无驱动实收，见同目录 `diagnostics.jsonl`。这能定位本轮调用点，不能用 267 单独证明所有历史问题由长度引起。

修后 `native/verified/qaWork` 六组均单击一次，64、237、152/264、170/282 四组各实收一次，相对文件、回执、终态、草稿清空和重启历史均已核对。264、282 各一次 267，保留草稿，用户事件、回执和终态均为 0。12 段停机读库完整，见 `audit-*/audit.json` 与 `diagnostics.jsonl`。原有通信契约仍为 `InternalUnavailable`，原生码只进本机诊断。

#### 硬退出与原根重启

先运行 `cargo test --locked --offline -p auriga-node --all-features --test mock_acp_harness --no-run` 并确认唯一同版替身。PV2 原例前后各命中 1/1，233 码元就绪分别为 711、532 ms，见 `base-recovery.log`、`r5-recovery.log`。原例夹具 `crash/matrix.ps1` 在私有临时根控制最终长度。修前 `crash/base-quiet`、`crash/base-exact`、`daem-base-264.log`、`daem-base-282.log` 与修后 `crash/qaVerifiedCrash`、`qaVerified/recovery.log` 均为 237、238 成功，264、282 在就绪前退出 101。错长样本不计。原始工作进程在 B 提示提交失败，替身启动数 0，两个工作目录写法各有独立 267 对照。原例只报告 InternalUnavailable，不能据对照认定该退出唯一原因。未进入强杀重启断言。成功组实收 HostStatus、两进程身份、B 排空、A 仍脏，停机读回仅 A 脏，A 重置、B 同代续发至序号 10，锁释放，密钥保护未降级。

精确过滤 `npkg_005_recovery_with_distinct_workspace` 前后各 1/1 命中，264、282、1060、1120、480/1264 分离根各 5/5，见 `daem-base-split.log`、`r5-split.log`。开发期间另有原例在 232 码元就绪后 B 续发失败和 237 就绪超时，见 `v3-recovery.log`、`final-crash.log`。原因未定，原时限复核通过，保留波动。

#### VI-046

`cargo test --locked --offline -p auriga-platform --all-features --test windows_paths -- --nocapture --test-threads=1`。修前 `red3-paths.log` 30 样本中 22 个在创建或后续操作失败。原 `Directory::root` 将系统规范路径去掉扩展前缀后用于原生创建，普通及扩展输入在 226、237 加 22 时返回 206，238、239 返回 3。修后受控目录内部保留系统规范父路径，使用原访问、共享与重解析点标志打开，所有长度只调用一次。见 `r1-paths.log`、`r5-platform.log` 和 `qaVerified/`，30/30 目录复用、受控子项和清理通过，身份替换与联接拒绝。修前 `probe/ordinaryDoctor`、`probe/ordinaryDaemon` 各 10/30 真实握手，止于 225。单次 1120 端点超时另见 `probe/ordinary58` 同例重核，端点就绪后仍未建成探测目录。

修后 `probe/matrix.ps1 -Version verified` 分别走 `-Route doctor`、`-Route daemon`，见 `probe/r5Doctor` 和 `probe/r5Daemon`。60/60 生成同一受控空目录，两入口各 12/30 完成启动及握手，226 的两种写法均恢复。237 起 36 组均未启动，目录存在不代表探测成功。

`probe/codes.ps1` 的 16 组对照在 `probe/goldT02`，237、282 两种拼写两条入口均有 `SpawnFailed` 267，226 四组各一次初始化，64 文件占位四组仅有 Validate，未虚构系统码。普通节点每个输出端各一条，热读没有重复，doctor 仅写标准错误流，保留原 JSON。其余长度无逐项取码，不从零启动推定统一错误。`probe/negative.ps1` 见 `probe/r5Negative`，64、225、226 污染和取消各 6/6 成功，237 四例无法先建立有效探测，未满足后续断言。进程均回收。

#### D-16

修前 `base-stores.log` 长路径和只读保护 2/2。另用基线普通程序 `native/lockbase.ps1 -Build before -Group matrix -Label lockOnly`，13 组各双向三段，共 78/78 状态正常、第二写者锁冲突、主文件标识对齐、停机副本只读校验通过，异写法运行端点 0/78 命中，残留 0。见 `native/before/lockOnly`。此组无窗口和发送，完整审计器的窗口与发送项计 0，不能代替 WPATH-007。修后 `qaVerified/db-writers.log`、`db-reject.log` 各命中 1/1，十组长度与写前日志、备份、异常样本均核对，双库包 81 项通过。未更改 SQLite、迁移、端点算法或锁策略。

正式双向三段 `native/verified/qaMat` 共 78/78 同写法查询、异根隔离、同物理锁、第二写者被锁拒绝、原节点正常停机。运行中异写法端点 0/78 命中，符合按原始绝对写法派生端点的既有规则。普通长路径的原生标识查询可报 3，保留首查结果，并以另一合法句柄与扩展写法核实卷号和文件标识，不能根据一次失败认定双库。64、124、152/264、170/282 四组的 24 段可操作，完成 16 次发送和下一段读回。首组首段退出码 0 后另需清理浏览器，`qaMatShort` 在新根单列复核 3/3 通过，未覆盖首轮结论。其余九组 54 段未进入可操作主窗，44 段返回 `build 0x8000FFFF` 并退出 1，10 段普通写法到时无返回，由夹具清理，不算错误传递合规。计划 52 次发送中 36 次未执行。强制清理桌面 10 段、浏览器 10 段，其中 9 段重叠。各轮最终残留 0。

`qaVerified/qaMat-all.json` 对账 2111/2111 进程通知，78 段设备、文件标识、156 个停机副本的只读完整性和先前提交保留均可核实。16 份实收、相对文件、回执、用户消息和完成事件逐项对上。完整窗口段首轮 23/78。初次审计器在缺失浏览器列表的 6 段抛出异常，另影响 2 段继承核对。tester 以 `qaVerified/verify-all.mjs` 重读相同副本，缺列表仍判桌面失败。保留原生普通写法的 226 次文件标识查询错误、26 次 control.db-shm 首查缺失，未把旁文件临时缺失或重建等同于换库。

#### VI-056

节点可达、配置目录存在、浏览器进程存在与主窗可点击分别记录。修前 `native/before/win` 短根两写法均可重开。1120 普通写法约 10 秒内无窗，配置目录存在但无 EBWebView，需清理。扩展 1124 在已有 EBWebView 时构建报 `0x8000FFFF`，框架 setup 触发 panic 并以 101 退出。锁定版本无法仅凭 HRESULT 确定 WebView2 内部哪个文件或组件拒绝。配置位置保持 `<数据根>/webview-profile`，无注入、私人配置替代或改动启动时限。

修后 `native/verified/qaWin` 短根两种写法各两次打开、点击新建并关闭。长根两组节点均就绪、桌面已附着、设备记录与 profile 存在，普通 / 扩展分别观察到 5 / 4 个浏览器进程，EBWebView 分别不存在 / 存在。本次均明确停在 build 并回传 `0x8000FFFF`、退出 1，耗时约 9458 / 934 ms，未见可操作窗口，原节点仍可用，88/88 进程通知、最终残留 0。首轮 `dc2340d7` 普通写法也有超时无返回，不能保证每次都能在时限内取得系统码。show 拒绝仅在隔离单测中注入，未观察到真实系统 show 拒绝。

#### 绝对路径和拒绝反馈

相对目录以 `relative2.ps1` 另起两个独立基目录，均用相同相对参数，分别用相对和最终绝对路径查询、附着、点击和正常关闭，两个基目录分用两种写法停机。4 次附着均回到各自节点，双库、日志、锁和清理符合预期，无二次拼接，见 `goldRelative/results.jsonl`。

`goldNodeReject.jsonl` 的数据或日志子路径被普通文件阻挡均为 183，空输入拒绝，4/4 非零退出且无标记、无新库。配置目录被占位时 `goldT01.jsonl` 两组均退出 1，重定向时 stderr 为 profile 183，无重定向时实际日志和入库测试核到同码。另见 `goldQ02.jsonl`，五组读取、解析、日志与空值反例均无路径或正文标记。

### 工程检查与审查

- **PV1**。编码前 pre2 和裁决后的 pre3 两项均过，受测版 `r5-suite.log`、`r5-spec.log` 通过。交付记录双校验见 `delivery-suite.log`、`delivery-spec.log`。活动变更未冻结，未改长期规格或整合变更。
- **PV2**。`r5-platform.log` 105 过、4 忽略，含进程监督 7 过、1 个仅供启动的夹具忽略。独立 `qaVerified/qaRedirect.log` 逐层三类联接返回 Redirect，哨兵不变。原例、分离根和探测按上文分列。
- **PV3**。正式 Vue 产物、两份普通程序均在本地生成，`r5-commit.log`、`r5-pair.jsonl`、`r5-release/hashes.json` 核可执行目标 features 为空且非测试，节点 `34BD9CA6`、桌面 `34371CB5`、受控替身 `3E81187F`。以冻结副本为准。用 `native/run5.ps1 -Build verified` 分别传 `-Group workspace`、`window`、`matrix` 和唯一 `-Label`，再用 `node --experimental-sqlite native/verify.mjs verified/<标签>` 在副本核对。匿名计数另见 `qaVerified/`。实窗结果未全过。
- **PV4**。`r5-remaining.log` 的 storage_integration 14/14、headless_session_loop 34 过 6 忽略，后者再次命中两项指定恢复。独立 `qaVerified/two-host.log` 显式运行忽略的签名恢复 TSREF-007，1/1，实宿主回环、ProbeHarnessPort 替身。ACP-057 单飞与目录清理各 1/1。
- **PV5**。`cargo fmt --all --check`、工作区 Clippy `-D warnings`、单独无界面构建均通过，保留 ts-rs 解析属性提示。治理 18、节点分层 7、依赖方向 19 项通过。平台包以 `cargo check --all-features --all-targets` 交叉检查 x86_64-unknown-linux-gnu 和 aarch64-apple-darwin 通过，见 `r5-<目标>.log`。两平台原生运行和双库实测 not-run。无依赖、锁文件、公开协议与前端代码变更。开发阶段 `check-web.log` 的 966 项单测通过，Chromium / WebKit 合计 680 项首过，2 项 WebKit VTLM-008 在重试后通过。未在受测提交重复未改的前端检查。未运行在线审计、真实厂商或付费驱动。
- **完整 Rust 门禁**。`npm run check:rust` 首轮未全绿，`r5-rust.log` 在 driver_model_permission_switch 目标 132 过、1 失败、4 忽略。DBND-007 `dbnd_007_catalog_edits_do_not_replace_original_option_order` 在 `bindings.rs:601` 查活动摘要时缺键，同一测试程序单线程精确命中 1/1 通过（`r5-dbnd-confirm.log`）。其余 39 个集成目标按 `rest-targets.txt` 补跑 `cargo test --workspace --all-features --locked --offline --no-fail-fast`，沿用两线程，346 过、27 忽略。工作区文档测试 34 过，见 `r5-remaining.log`、`r5-doc.log`。 同映像、原两线程完整目标复验 133 过、4 忽略（`r5-dbnd-group.log`），未复现缺键，未改该路径。未查明首次失败的成因，不将分段补验改记为整条命令一次通过。

### 四条标准复验

受测提交 `3c04e3e3d9779978dec0b7031705427943de0c47`。`2833fcb5` 已同步用户指定的整合分支，`d17533bd` 更新专项判据。Windows 10.0.26300.0 x64、WebView2 159.0.4402.55、LongPathsEnabled=0。原矩阵与时限不变。系统明确拒绝的操作按错误反馈、数据保护及回收判，功能未发生单列。可运行的其他操作仍须实测。超时无返回、迟到、强制清理或原因未知均不放行。

- PV1 用 `confirmed-suite.log`、`confirmed-spec.log` 核 9 例及全仓规格。PV3 用 `confirmed-commit.txt`、`confirmed-pair.jsonl` 和 `confirmed-release/hashes.json` 固定正式 Vue 资源、节点 `DEE25634` 和桌面 `53E55398`，两程序均无测试特性。受控 ACP `52E78E30` 来自独立 tester 的同提交 `--all-features --test mock_acp_harness --no-run` 唯一测试映像，详情见 `qa8/acp-frozen.json`。它是调试构建，只用于模拟驱动，不替代正式节点、桌面或解包验收。无注入浏览器目录、改参数、改权限、改时限、路径别名或失败后改道。
- 复现时从专项工作区按 PV1 至 PV5 操作。下列脚本相对 `testing/runs/fix-br-05-windows-paths/`。以独立目录、标签和冻结映像副本运行，先核 SHA。实窗由 `qa8/windows.ps1 -Sha <受测提交> -Group all` 按六组工作区、默认主窗、双向三段顺序执行，再用 `native/verify6.mjs`、`qa8/audit-ui.mjs`、`qa8/branches.mjs` 从每轮停机副本分别核原始功能和当前判据。证据见 `native/confirmed/` 和 `qa8/`。按创建时间、归属及映像限定清理。
- `2833fcb5` 的 `auri probe` 在创建文件后才检查宿主目录，工作区未绝对化，准备失败也未建立清理守卫。`probeDirs.ps1` 的 `redCli05.jsonl` 有相对工作区原样返回、空工作区伪就绪和三次临时根残留。`5e1f25c1` 起预先解析所有目录，仅独占新建的自动根获得清理权。准备失败与退出时清理归属对象，不接管显式目录或同名冲突。`probeOccupied.ps1` 使用不共享删除的只读句柄，原先的零重试预算覆盖了错误 32，现用单次清理策略，原有有限重试调用者不变。独立复验 `qa8/qa8probeOccupied.jsonl` 确认占用文件受保护、错误码 32、退出 1，端点关闭且无残留子进程。
- 无输出对照见 `preNoOutput.jsonl`。原生桌面无控制台且无法建立日志时，原本无可见失败原因。`5ceb03cd` 采用用户确认的 Windows 提示框。`redT04.jsonl` 证明写入器安装成功也可能写不出错误。现按同线程当前错误的实际写入结果判定。标准错误流或日志可用时不增加交互，均不可用时只显示固定阶段和可取得的系统码，确认后退出 1。自检保持无人值守。`dialogValid5.ps1`、`doubleValid5.ps1` 分别见 `okOutput.jsonl` 3/3 与 `okDouble.jsonl` 2/2，原文件与目录未被替换。独立复验见 `qa8/qa8dialogValid5.jsonl` 和 `qa8/qa8doubleValid5.jsonl`，可写错误流和无输出两类均覆盖。
- 恢复测试只增加 Windows 同根工作进程对桥接启动错误的观察，并区分独立进程的测试创建请求。保持原 10 秒、工作区、强杀和脏标断言。独立原例精确命中 1 项，实际根长 241，531 ms 就绪，重启后 A 换代，B 从 5 同代续发到 10。另测固定 237、238 成功，目标 282 首次实长 280 的记录排除后补齐准确长度。分离根五组通过。已有记录对照先在相同数据根中准备历史，再运行实际同根测试进程。264、282 的正式测试、直跑及带历史对照均分别取得一次 `SpawnFailed` 267 和协议 `InternalUnavailable`，101 来自测试就绪断言。同根强杀与后续重订阅未发生。旧事件、回执、代际均保留，A 仍脏且水位 2，沿用既有恢复语义记录缺口 0..0，B 干净且水位 5，未增加提示词提交。见 `qa8/recovery.log`、`qa8/points.jsonl`。
- VI-046 运行 `probe/allcodes.ps1 -Version confirmed -Label <新标签>` 并另跑 `probe/codes.ps1`、`probe/negative.ps1`。两种写法、15 种长度、节点和 doctor 各 30 组。60 组受控空目录均就绪，24 组完成握手，36 组拒绝启动且对应阶段与 267 均可核。独立负例的污染与取消各 6 次可达并通过，各有 2 次未到相关阶段。禁止用占位负例的 Validate 代替进程系统码。
- WPATH-002 受控 ACP 六次实窗单击，64、237、152/264、170/282 四次各实收一次，四条相对文件、用户历史、回执和完成事件一致。264 与 282 两次确认为启动拒绝。窗口显示“提交提示词失败”及“操作结果未知”，错误码只在节点侧可核。草稿仍在，重开未出现成功记录或重发。首组 64 工作区第一段桌面退出 0 后，测试工具触发浏览器强制清理，同轮有子进程身份复核异常，缺少完整的浏览器进程终态，未证实自然退出。新根 `qaWork8Short` 两段通过，保留首败。无法根据这些证据认定残留的内部原因。
- WPATH-007 使用 13 种数据根、双向各三个阶段。所有 78 段同写法状态查询成功，运行中异写法端点均不可达，第二写者均因锁互斥被拒，身份、前史、停机和 156 份副本通过。普通句柄查询文件标识的 226 次错误和旁文件首次缺失 26 次单列，未推断发生了换库。24 段短根主窗可操作，计划 52 次输入中 16 次实际发送并读回，36 次未到达。长根 31 段在时限内报告 `build 0x8000FFFF` 并退出 1（普通 4，扩展 27）。普通 237、282 各一次到期后才取到该码。另 21 段普通路径超时无返回，强清桌面 21 段、浏览器 20 段。23 段仍不合规，均保留原时限。另测相对目录时，`qa8relative2` 第一基目录首窗也进入强制清理。`qa8/relativePost` 新根两基目录四窗均正常收回，未覆盖首败。最终各组作业均无残留进程。
- WPATH-008 单独的四组默认主窗对照中，两个短根各两次实窗交互、退出后仍可附着原节点。1120 普通路径实测到 10036 ms 无返回且需强清。扩展形式实际 1124，系统组件在 622 ms 时由 build 返回 `0x8000FFFF`，启动错误正常反馈并退出，未发生成功开窗。二者都保留前台节点和已有数据。超时没有可归因的系统错误，不能以其他组的返回作替代。
- PV5 的 `npm run check:rust` 和 `cargo build --offline --locked -p auriga-node --bin auri` 在本次受测版通过，详见 `confirmed-rust.log`、`confirmed-headless.log`。DBND-007 所在目标 133 项通过、4 项忽略，仍有 ts-rs 属性解析提示。`npm run check:web` 的 976 项单测和 Chromium、WebKit 共 698 项均过，见 `confirmed-web.log`。离线 `cargo check -p auriga-platform --all-features --all-targets` 对 x86_64-unknown-linux-gnu 及 aarch64-apple-darwin 通过，仅交叉编译。两平台实机、解包静态 CRT、外部厂商驱动及在线供应链审计均未运行。

### 原生提示与进程退出复验

受测提交 `9da049c406368940ad42500af4a7ab22c5301075`。用户确认仅保留 WebView2 组件自有的本地数据目录提示，测试时可以代表用户确认一次。普通产品不代点，Auriga 反馈和所有保存的证据仍须脱敏。长根超时与短根退出延迟分判。

- 修前在独占作业执行 `qa8/qa8-run.ps1 -Build confirmed -Group window -Label <独占标签> -Start 2 -Count 1`。见 `native/confirmed/root9Red`，10045 ms 未见桌面窗口。另在 `root9Scan/scans.jsonl` 核实 1326 与 6618 ms 时桌面主窗隐藏，本次浏览器同一可见系统对话框在等待用户确认。超时强制关闭桌面后同一个框仍在。测试器原来只等桌面主窗，漏掉系统原生交互。原参数确认对照 `root9Ack` 在 897 ms 操作一次，1029 ms 取得同次构建返回，浏览器自行退出。未推测 WebView2 内部拒绝的具体文件。
- 修前的 `Snapshot().Drivers` 固定了到达检查点时的状态，进程退出后再次读取仍显示活跃。既有停止助手也可能直接返回，旧脚本将返回一律记为强杀。新观测器只对符合本轮合成路径、作业、映像、同用户、线程、父进程、窗口和按钮归属的原生错误框单击，使用登记时保留的句柄和 Windows 实际退出时间分别判断逾期、已退出与强制清理。入库反例见 `pwsh -NoProfile -File testing/ci/windows/webview-observation-tests.ps1`，独立命中 18 项。另用同版普通节点及测试替身运行单包指南的 `desktop-cleanup-tests.ps1` 和 `desktop-driver-process-tests.ps1` 均通过，见 `webview9-cleanup.log`、`webview9-driver.log`，不计作解包验证。
- 本轮 PV1 通过，见 `webview9-test-*.log`。tester 按 `qa9/windows.ps1 -Sha <受测提交>`、`qa9/qa9-relative.ps1 -Sha <受测提交>` 及 `qa9/verdict.txt` 的入口重验三组实窗和相对输入。与 `3c04e3e3` 仅相差本变更四份产物和 Windows 观察器四个文件，产品代码、依赖和构建输入未改。程序对和替身沿用上一轮并核对实物摘要。其余六项按 `qa9/reuse.json` 复核 51 份原件和 8 个测试输入，PV5 沿用同产品版本结果。两位审查者与 tester 一致，Windows 八项通过，仅 002 未通过。
- WPATH-002 6 次点击中 4 次送达，2 次原生拒绝并保留输入，无重发。首个 64/64 工作区 914 ms 就绪，关窗后 81 ms 桌面退出 0。6 个浏览器进程中首次观察仍有 5 个，3 秒后仍有 2 个。原句柄退出时刻分别晚于起点 3034.8273 和 3049.6924 ms。测试器实际调用一次终止，另一进程在停止前退出。清理后作业 22/22、余量 0。该记录确认实际超期，不能由观察器快照解释，也不能从终止后的时间推断原本自然退出耗时。重开自然回收不抵销首败。
- WPATH-007 双向三段的 78 段状态、身份、锁、历史和 156 份双库副本均通过。24 次窗口可操作，计划 52 次输入实际完成 16 次，余 36 次因系统组件拒绝未发生。另 54 段同次构建返回 `0x8000FFFF` 并退出 1。27 个普通路径原生提示各确认一次，返回 524–627 ms。27 个扩展路径无提示，返回 381–610 ms。均按时回收。相对两组 4 窗同版实测，日志读者在停机前读文件报 IOException，保留 `qa9/qaRelative9/audit.json` 首败。两次均经原脚本 finally 以绝对根正常停机，锁释放。自动审批沿用早期只读限定拒绝新根补测，命令未执行。tester 按原设备文件身份与创建时窗，在原停机根只读补核日志脱敏、双库和无二次拼接，见 `qa9/relative-offline.json`。本轮显式相对 stop 未运行，该未变 CLI 断言单独沿用 `3c04e3e3` 的 `qa8/relativePost`。
- WPATH-008 短根四窗实测通过。1120 普通根 459 ms 确认、916 ms 返回，扩展写法无弹框、2049 ms 返回。两次均为同次构建拒绝、退出 1，原节点可用，无强制收尾。两条长根都没有成功开窗。三组创建与登记分别为 225/225、2138/2138、88/88，最终作业余量 0。

### 短根首窗退出的追加定位

T05 仍然有效。独立首败 `native/confirmed/qaWork9/results.jsonl` 第一行记录了真实超期。按文件名内进程编号、创建时间和独占根对照同轮 WebView2 浏览器性能文件，退出时刻为 3034.8273 ms 的进程对应主浏览器。该轮没有逐进程终止调用标记，不能据退出顺序确定哪个进程被终止。浏览器记录过网络服务退出等待值 8，缺少最终退出分类和总耗时。该次清理已介入，无法从它还原自然会等待多久。

独立验收后的诊断不更新正式判定。见 `testing/runs/fix-br-05-windows-paths/debug9/` 下的 `read-exit-counters.ps1`、`counters.jsonl` 及 `native/confirmed/` 的下列输出。浏览器内部指标按[公开的 Chromium 计数布局](https://raw.githubusercontent.com/chromium/chromium/main/base/metrics/persistent_histogram_allocator.h)读取，只接受匹配类型、单一样本与本轮进程的固定指标。该版本内部字段仅用来与原句柄观测交叉核验，不据此推定某一项内部操作出错。

- `root10timed` 同版首发后主进程 2221.933 ms 自行退出，崩溃报告助手 2236.878 ms 退出。另四进程最迟 116.717 ms。330、1177、1912 ms 三次看到 `CrBrowserMain` 在等待，浏览器累计处理器时间不变，未见可见目录错误框。助手主线程为 `CrashpadMainThread`。未见崩溃转储。该次 `Microsoft.Shutdown.Time.OtherExit` 为 2108，另一慢样本 `root9Short` 为 2037，快速对照约 1 至 2。该字段没有给出等待对象。
- 十组补充诊断共 44 次短根窗口关闭，264 条退出观测，均在 3 秒内，最终作业均空。包括 `root10Fresh` 十二个新根，`root10Spacing` 六个间隔启动并改变关窗时刻的样本，`root10ColdWindow` 不发送只开窗，`root10IdleSend`、`root10First` 空闲约五分钟和八分钟再首发，`root10Immediately` 在长根拒绝后首发，`root10Stack`、`root10WarmBaseline`、`root10timed` 及 `qaWork9Diag`。最后一组去掉关窗前额外观察，与原六组脚本关窗前逻辑一致，12 次最慢 203.14 ms。未再取得超过 3 秒的调用栈。不能据此排除间歇性超期。
- 定位时核 `diagnostic[].exitMs` 和 `overOriginalBudget`。辅助脚本的 `exitAudit` 在追加观测结束后执行，不用于正式时限判定。只读采样对照在独立测试进程中运行 `pwsh -NoProfile -File testing/runs/fix-br-05-windows-paths/debug9/postonly.ps1 -Sha <当前干净提交> -Group workspace -Extra <新标签>`。使用原冻结映像，只向本轮已核身份的进程取本机函数栈，不保存内存转储。仍以原 3 秒判失败，另记超时后是否自然退出。该脚本依赖本地未入库的合成测试材料和同一版本运行时。正式复验仍用 `qa9/windows.ps1`。
- 桌面进入退出流程后未同步等待 WebView2 进程结束，只能解释为什么两者的生命周期分离。超期时阻塞在哪个调用尚不明确。没有引入额外等待、强杀、参数变化或路径替代。

### 接入前限制

- 允许时未完成、拒绝时不能正确反馈或无法保护数据和回收资源均阻断。用户裁决已排除别名、改用短 CWD、中转启动器、缩短路径及改配浏览器目录。它们会改变驱动看到的目录、原生命令、隔离或备份清理范围。本分支不做这些改动。显式相对根取本次启动的绝对路径，已有按相对字符串派生的旧端点可能需用原版本正常停机，再以同一基目录重启。没有改哈希、迁库或迁移配置。
- VI-076 接入时合看 `resolve_or_create_probe_cwd`、`Directory::neutral/root/bind`、`os::mkdir/open_with_share` 和探测单飞执行者。专项不另实现双目标首次争用处理。`2833fcb5` 同步时已保留整合分支的并发与取消逻辑，接入复验仍需使用最终候选。另获授权后使用同一合入候选，重跑短、长根双驱动首次并发及取消，普通版和解包程序各跑真实默认窗口、六组单发、原时限同根恢复、两写法 78 段锁与数据核对，再由整合负责人处理原问题。未执行整合 7.1、归档、向整合分支合入、推送或发布。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| WPATH-Q01 | R1 Spec/QA | blocker | pre-code 86e8568f 规划初稿 | supervision 缺 test-support 将空跑 | pre-code v2 | closed | qa 核特性和命中条件，tech 增量核普通程序不受影响，r2 复审 base-supervision.log 7 过 1 夹具忽略 |
| WPATH-T01 | R1 Tech/Sec | major | dc2340d7 | 无控制台时 profile 错误早于日志初始化 | 117b2cba | closed | tech 核 redT01 → goldT01 2/2，原文件保留，日志仅一次 183，退出 1 |
| WPATH-T02 | R1 Tech/Sec | major | dc2340d7 | 探测与显式诊断丢失阶段和系统码，节点启动日志暴露绝对根 | 117b2cba | closed | tech 核 probe/redT02 → goldT02 16 例和 gate5-probe.log 2/2，未改 JSON 和冷却 |
| WPATH-Q02 | R1 Spec/QA | major | dc2340d7 | 读取与解析桌面配置时暴露路径或正文 | 117b2cba | closed | qa 核 redQ02 和 fix-startup 3/3，goldQ02 5 个反例均无标记，未启动节点或浏览器 |
| WPATH-T03 | R1 Tech/Sec、Spec/QA | major | 5e1f25c1 | 联调自动根中样本被占用，Windows 32 被清理预算覆盖 | 5ceb03cd | closed | redOccupied、redOccupiedRelease → fixedOccupied，原文件未改，首次拒绝 32、无重试。tech 与 qa 原轮复核及 delivery_r2 复审通过 |
| WPATH-T04 | R2 Tech/Sec | major | 5ceb03cd | 无有效错误流且日志文件也不可写时，配置目录创建失败没有可用反馈 | 3c04e3e3 | closed | 原 R2 核 redT04 → okDouble、qa8/qa8doubleValid5 2/2 和 qa8dialogValid5 3/3。确认阶段与 183，原件不变，无其他落点 |
| WPATH-T05 | R1 Tech/Sec | major | 9da049c4 | 64/64 首窗桌面退出后 3 秒仍有两个浏览器进程存活 | 待修 | open | qaWork9 0-1 真实终止一次，须在原关窗和回收时限内核全子树，保护共享实例 |

## Verification Results

原轮复核 `5ceb03cd735c9f98a51e34697d86848a11608e8e`。独立 tester 的 `qa7` 与 `crash/qa7Crash` 支持 Windows 001、003、004、006、009，通过分进程创建请求号补齐旧数据对照。002、005、007、008 未完成记 not-run。两位原审查者关闭 T03，delivery_r2 同意，复审指出 T04，门禁仍阻断。单占位初测受控件编号与不支持 InvokePattern 影响，保留首轮记录，按本进程实际确认按钮复核见 `reviewDialogE.jsonl`。

四条标准首轮受测 `5e1f25c1c658b73a8b4d6a9f10cdceb44d238260`。独立 tester 在 `qa6/` 和 `crash/qa6Crash` 核对 004、006、009 的 Windows 结果通过。003 已核准确 237、238 和分离 5 组，264、282 各一次实际启动拒绝 267。补充旧记录时测试进程复用创建请求号，提前返回 InvalidRequest，不能用作保护证明。001、002、005、007、008 未完成记 not-run。tech、qa 同时确认 T03，本轮阻断。

首轮 `dc2340d740704a8f0db22e286f6f69243f6462a5`。tester 记录于 `qaIndependent/`、`crash/qaRecovery`、`probe/qaProbe`、`probe/qaNeg`、`native/independent/qaWin`。001、003、005、008 failed，004、009 passed，006 Windows passed 且非 Windows not-run，002、007 因修正启动错误分支留待下一提交，首轮 not-run。原轮发现 T01、T02、Q02，均按原触发条件复核，复核结论见上表。单独的 R2 已检查修正和其他高危风险。

历史 `117b2cbafedd137ab5535fff85df4f437c59a3b6` 按原成功矩阵记录 004、006、009 通过，001、002、003、005、007、008 未通过。见 `qaVerified/verdict.txt` 和上文历史记录。调整后的判据不追改原结果。

上一轮 `3c04e3e3` 六项通过，002、007、008 失败，原件见 `qa8/verdict.txt` 和[四条标准复验](#四条标准复验)。本表为 `9da049c4` 的独立结论。新跑 002、007、008，其他各行按 `qa9/reuse.json` 核实未改动的产品与对应原件，详见 `qa9/verdict.txt`。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| WPATH-001 | tester | 9da049c406368940ad42500af4a7ab22c5301075 | passed | 复核 qa8/qaCwd.log、qaExtra.log。直接与受管共 16 次成功、8 次 267，额外 6 个入口对照符合预期。 |
| WPATH-002 | tester | 9da049c406368940ad42500af4a7ab22c5301075 | failed | qa9/qaWork9-branches.json。4 次送达，2 次 267 保留输入。64 首窗实际强制终止一次，T05。 |
| WPATH-003 | tester | 9da049c406368940ad42500af4a7ab22c5301075 | passed | 复核 qa8/daem005-exact.log、recovery.log、points.jsonl、crash/qa8Crash。同根 241、237、238 通过，264、282 证实同次拒绝及保护。分离根 5/5。非 Windows 实机 not-run。 |
| WPATH-004 | tester | 9da049c406368940ad42500af4a7ab22c5301075 | passed | 复核 qa8/platform.log。平台 104 过 4 忽略，15 种长度双写法建目录、复用及保护通过。 |
| WPATH-005 | tester | 9da049c406368940ad42500af4a7ab22c5301075 | passed | 复核 qa8/probe-summary.json。60 组目录就绪，24 握手，36 明确拒绝，补占位、污染、取消与独立联调入口及文件占用反例。 |
| WPATH-006 | tester | 9da049c406368940ad42500af4a7ab22c5301075 | passed | 复核 qa8/stores.log、writers.log、reject.log。双库 89 过 1 忽略，两项长路径精确命中。非 Windows 实机 not-run。 |
| WPATH-007 | tester | 9da049c406368940ad42500af4a7ab22c5301075 | passed | qa9/qaMat9-branches.json。78 段双库锁和历史符合，24 次交互，54 次确认拒绝。4 次相对与绝对实窗通过，相对 stop 单独沿用旧版同输入。 |
| WPATH-008 | tester | 9da049c406368940ad42500af4a7ab22c5301075 | passed | qa9/qaWin9-branches.json。4 次短根真实交互，2 次长根构建拒绝合规，无超时或强清。测试器 18 项断言通过。 |
| WPATH-009 | tester | 9da049c406368940ad42500af4a7ab22c5301075 | passed | 复核 qa8/two-host.log。TSREF-007 显式执行 1/1，双宿主签名重连与恢复。 |

### R2 超期现场与修复复验

- 新桌面壳提交 8acbbced 在退出事件中撤销主窗口下行回调、远程事件发射器和 AppHandle 槽位，避免桌面状态继续持有窗口句柄。桌面壳编译通过，9 个库测试和 3 个二进制测试通过。该改动不改变路径、启动参数、数据布局或关窗时限。
- 新提交工作区实窗 12 窗最大浏览器退出约 279 ms。长数据根继续返回脱敏 0x8000FFFF、退出 1 并按时回收。双库矩阵实窗第 1 组第 2 段重新捕获超期，主浏览器 3576.36 ms，Crashpad 3590.47 ms。原始记录在 testing/runs/fix-br-05-windows-paths/native/fix13/qaMat9MatFix/。
- 2600、3059、3526 ms 的原句柄采样中，主浏览器线程持续位于 ntdll!NtWaitForAlertByThreadId -> oneauth!OneAuthUninitialize。Crashpad 同时存在。没有 Auriga 线程或句柄出现在等待栈。由此确认超期根因在固定 WebView2 159.0.4402.55 的 OneAuth 清理阶段，之前的 Auriga 回调清理不是根因。
- 微软公开反馈记录了 WebView2 身份组件约 2 至 3 秒后台活动及未文档化 --disable-features=msOneAuthWAM 的抑制效果，并明确该开关不是受支持的安全边界。Auriga 没有采用该开关，也没有改身份策略、数据目录、启动路径或时限。见 WebView2 问题记录 https://github.com/MicrosoftEdge/WebView2Feedback/issues/5760。
- 四条标准重新验收仍为 blocked。WPATH-T05 仍 open。当前没有不改变 WebView2 身份行为且受支持的 Auriga 修复。未引入额外等待、强杀、参数变化或路径替代。

### R3 受支持方案排查

- Wry 0.58.2 使用 WebView2 默认环境选项，`AllowSingleSignOnUsingOSPrimaryAccount` 默认值已经是 false。重复设置该选项不会改变 OneAuth 行为。
- 本机通过微软官方 Edge Update 检查未升级，仍为 159.0.4402.55。另从微软官方页面下载并解包固定版 159.0.4402.72，在不改产品代码的隔离进程中验证。6 个矩阵窗口中仍有 1 个超期，主浏览器 3686.88 ms，Crashpad 3707.11 ms，说明单纯升级到该版本不能关闭 T05。
- 在同一受测程序上设置 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--disable-features=msOneAuthWAM` 的诊断 A/B 中，6 个窗口均在 131 至 169 ms 内回收。该开关未文档化，微软公开反馈明确把它作为问题诊断现象，不能作为 Auriga 的安全边界或正式产品修复。
- 因此当前没有发现受支持且不改变 WebView2 身份行为、数据目录或启动语义的 Auriga 修复。WPATH-T05 继续 open，WPATH-002 继续 failed。未加入额外等待、强杀、路径替代、未文档化开关或数据目录迁移。

### 阶段性已知限制与交付口径

- 用户已确认将 WebView2 OneAuth 清理阶段的退出超期记录为阶段性已知限制，并继续推进本专项交付。该确认不修改 BR-05 的四条验收标准，不改变路径、启动语义、数据存放策略、身份行为、关窗时限或资源回收判据。
- 当前已证实的限制是桌面主进程退出后，WebView2 浏览器及 Crashpad 子进程偶发继续存活约 3.6 至 3.7 秒。窗口关闭、发送结果、双库锁、历史、草稿、恢复和最终残留清理在现有复验中未出现数据破坏。立即重启或清理同一 WebView2 配置目录的短时占用竞态仍属于未稳定复现的风险，不能记作零风险。
- 阶段性接受只表示已知限制可带着交付记录继续推进，不表示 `WPATH-T05` 或 `WPATH-002` 已通过。集成交付门禁继续保持 blocked，`WPATH-T05` 继续 open。待受支持的 WebView2 运行时修复可用后，须按原三秒判据重新验收，不能用本次阶段性接受替代复验。
- 本次只补充交付记录，未引入产品代码、测试代码、启动参数、环境变量、路径替代、额外等待、强杀或数据目录迁移。

### NPKG-Q01 当前整合范围调整（2026-12-19）

用户确认，NPKG-Q01 的超长工作目录拒绝按 Windows 系统限制处理。本专项保留 `CreateProcessW` 错误 267、子进程未启动、草稿保留和无成功历史的原始证据，不再要求为该限制引入后端路径替代或其他代码规避。Vue 侧必须明确提示提交未完成，说明系统可能拒绝当前工作目录或未能确认驱动启动，正文已保留，附件需重新选择，且不会自动重发、改用短路径、别名目录或替代目录。协议没有提供错误 267 时，前端继续使用未知结果语义。

该调整只改变当前 Windows/Vue 整合对 NPKG-Q01 的代码修复分类，不把历史失败改写为通过。`WPATH-T05` 继续按本文件的阶段性限制记录，默认 WebView 配置目录反例继续单独跟踪。
