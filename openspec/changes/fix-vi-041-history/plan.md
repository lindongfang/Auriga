# Plan

## Execution Model

从干净的整合基线 86e8568f0db3ea1e6bfe1533cf5773853e00e3ba 建立独立 codex/fix-vi-041-history。主执行者兼开发者，独立 tester 编制用例并验收，独立 tech 与 qa 分审技术安全和规格验收。三者均未继承开发对话。主执行者按原结论维护计划与任务。

## Parallel Assessment

开发按存储和宿主顺序进行。Vue 与存储可并行，联调时统一使用同版程序。独立检视与验收在同一干净提交并行，测试者独占其目标目录。计量逐例单进程，双内核与桥接独占本机端口。全程离线，临时目录在专项工作区下，Windows 启动进程前加载 `testing/ci/windows-owner.ps1`。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1–3 分段、窗口、引用和回滚 | 无 | coder | crates/transcript-store/src、crates/transcript-store/tests | 兼容写入与回归 | PV1、PV2 |
| WP2 | SC1–4 宿主回归与 Vue 保留正文只读展开 | WP1 | coder | crates/node/tests、clients/apps/desktop/vue、clients/tests、openspec/changes/fix-vi-041-history | 字节、预算与归属证据 | PV2–4 |
| WP3 | 独立验收、检视与记录 | WP2 | tester、tech、qa、主执行者 | testing/runs/fix-vi-041-history、openspec/changes/fix-vi-041-history | 受测提交与逐例判定 | PV1–4 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先核存储不变量 | 分段及旧库回归 |
| 2 | WP2 | 同一专项提交锁定开发结果 | 宿主原例与详情消费者 |
| 3 | WP3 | 只提交判定记录 | 核受测差异及规格 |

不合入任何其他分支。

## Project Verify

以下命令从仓库根执行，Cargo 锁定且离线，浏览器依赖按两份锁离线安装。详细命令与限定见[用例](tests.md)。HSEG-001 至 HSEG-007 按各自必验范围执行，不将配套长期套件的部分验证记为整例通过。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change fix-vi-041-history`、`npm run check:spec`、`cargo fmt --all --check`、变动包全特性 Clippy 禁警告 | HSEG-001 至 HSEG-007 的结构及工程门禁全绿 |
| PV2 | `cargo test --locked --offline -p auriga-transcript-store --all-features`、协议包测试、节点分层与依赖规则 | HSEG-002 至 HSEG-005，分段、兼容、故障回滚和只读归属。旧读者在本地基线导出中核同一合成副本 |
| PV3 | 下方原例与分字段同入口、同版普通宿主套件和[展示历史指南](../../../testing/guides/transcript-store.md)的 Release 合成计量 | HSEG-001 至 HSEG-006，真实响应、预算、IMB-026、TRNS-038，忽略项分别精确命中 1 项 |
| PV4 | `npm --prefix clients test`、`npm --prefix clients run test:e2e -- vue-history-detail`、`npm --prefix clients run build:preview`（双核前）、同入口 `--config playwright.host-vue.config.ts vue-history` | HSEG-007，IVW-006、007、011 的历史详情路径，核双内核归属、修订及取消 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | tech、qa | [Lens-Security] [Lens-Contract] [Lens-Frontend] 事务、窗口、旧件、消费者边界与验收断言 | 两项结构校验通过，独立审查通过，编码前问题已关闭 | passed | pre-code 86e8568f R1，design F0AED9A5、tests 9A6657A0、plan 7A6C10CC。tech 核事务、回收、解压重验与只读边界，qa 核授权、增量、红例与七项映射。两者均通过，无有效问题 |
| 集成交付门禁 | tech、qa | [Lens-Security] [Lens-Contract] [Lens-Frontend] 实际差异、回滚、计量与独立证据 | 必验项全部通过，独立验收与审查均通过，问题已关闭 | blocked | R1 5ce40515，tech 与 qa 均已核独立执行原件并阻断。六条 major 涉及四组边界，原提出者在 8957ec79 已复核关闭。tester 关闭 HSEG-TST-01 后 tech 和 qa 在 045e9c97 确认 R1 闭环。全新 r2tech、r2qa 同轮发现两组局部遗漏，待复核 |

## Main E2E

```yaml
mode: required
```

同版受控驱动各一份，真实节点进程内协议客户端写读合成根，关闭后核重开。Vue 双核经测试桥接真实宿主另验，桥替代壳 IPC。独占 4175–4177 和 4186，夹具关闭进程和临时根，不读取日常数据。

## Risks

旧格式、头尾字面量冲突、跨段引用和真实缺口须分别核对。仅用合成样本，不外发、不在线审计、不使用真实账号。三平台、真实负载、实窗与完整整合结果逐项分列。原 D-18 由整合负责人另行复验和关闭。

## Handoff

只交付本地专项。确认干净受测 SHA 和 Git 状态，核对[设计](design.md)、[验收用例](tests.md)与下列复现入口。合并 VI-040 后仍须断流中读取主子详情，重连校验修订和已应用位置，复核附件归属、越权拒绝、输入仅发送和执行一次，核旁路订阅不受影响。

```powershell
cargo test --locked --offline -p auriga-node --all-features --test mock_acp_harness --test mock_codex_app_server --no-run
cargo test --locked --offline -p auriga-node --all-features --test transcript_anti_bloat_host -- --ignored --exact barriers::history_matrix::budget::imb_025_unknown_before_reopen --test-threads=1 --nocapture
```

### 专项复验入口

- 先独占预编译两种驱动，核可执行文件各一个。除上面原例外，末级名分别替换为 `imb_025_per_field_writes_list_page_and_detail`、`hseg_002_003_scoped_message_updates` 运行。去掉 `--ignored --exact` 和名称，单线程联跑普通套件，包含 IMB-026 和 HSEG-005。Release 计量另按 PV3，不设置真实样本路径。
- HSEG-004 在私有空临时目录中设 `AURIGA_HSEG_ROLE=writer`，从候选执行 `cargo test --locked --offline -p auriga-transcript-store --all-features --test history_objects -- --ignored --exact hseg_004_cross_version --test-threads=1`。程序关库后将该目录下的 `vi041-writer` 复制为同级 `vi041-reader`。在固定 86e8568f 导出仅叠加同一 `crates/transcript-store/tests/history_objects.rs` 测试源，另设目标目录、同一临时目录与角色 `reader` 执行相同命令。仅在测试副本上验证。
- 若 PV4 默认端口被占用，复制 Playwright 配置到忽略目录，只重定位相对路径并改用三个独占端口，保留原用例、内核、超时和断言。宿主桥同样允许将配置与桥中的回环端口同步改到 44186，按摘要核对用例，再单独运行。证据根 `testing/runs/fix-vi-041-history/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| HSEG-QA-01 | R1 qa | major | 5ce40515 | 无私有头长的旧行按新上限识别头部，调低上限遇标识字面量会错裁 | 8957ec79 | closed | 以旧保留长度求边界，核调限后两组追加 |
| HSEG-QA-02 | R1 qa | major | 5ce40515 | 过程正文的图像跨 64 KiB 封存边界后追加未提取 | 8957ec79 | closed | 有界合并并核对图像、共享与伪图 |
| VI041-TS-02 | R1 tech | major | 5ce40515 | 同上，整图追加时预览还会残留编码，未满尾段需验来源 | 8957ec79 | closed | 页预览、详情与媒体引用逐项核 |
| HSEG-QA-03 | R1 qa | major | 5ce40515 | 65537 字节旧单块转段可能复用已损坏的同名文件，丢失原件 | 8957ec79 | closed | 复用前核元信息、物理长度和原字节，失败按行回滚 |
| VI041-TS-01 | R1 tech | major | 5ce40515 | 同上，涉及 96 KiB 旧单块及普通新写 | 8957ec79 | closed | 同长错内容、错误登记和后续有效复用 |
| HSEG-QA-04 | R1 qa | major | 5ce40515 | 过程快照在旧件转段后绕过较小的配置还原限额 | 8957ec79 | closed | 4096 字节限额预览、核心豁免与分段详情对照 |
| HSEG-TST-01 | R1 tester | major | 8957ec79 | WebKit 长行只读自动展开反复刷新，2 MiB 子会话未在 30 秒内读完 | 045e9c97 | closed | 保持原请求和时限，验证刷新、错误和取消 |
| HSEG-QA-R2-01 | R2 r2qa | major | 045e9c97 | 连续缩容后旧头和标识恰等或超限，退化分支会丢失标识 | 待复核 | open | 分别验证 104881 与 104880 限额 |
| VI041-R2-TS-02 | R2 r2tech | major | 045e9c97 | 同上，丢失标识后继续追加会产生缺口 | 待复核 | open | 旧头和尾部分开重划，复核再开和追加 |
| VI041-R2-TS-01 | R2 r2tech | major | 045e9c97 | 宿主已要求重读、本地尚未换代时错误发布旧段 | 待复核 | open | 第三段失效与普通错误对照 |

## Verification Results

基线 Windows 11，原 D 盘 v041review62 原件缺失。比对 EX-13 夹具和 c368357c 至固定提交的三份文档差异。独占构建两驱动各一份，原例 1 项命中 1 失败、退出 101。列表和页解压为零，单锚点终序 2 和快照断言通过，首段 offset 0 解压 131073，detail_received=false。见 `testing/runs/fix-vi-041-history/dev/red.log`（3C3ED039E01563E9） 及同目录驱动摘要。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| HSEG-001 | coder | 86e8568f | failed | 原故障证据，非修复后验收 |

### 首次独立验收

受测提交 `5ce40515796aee101359cd262689d4620dc517de`，tester 按当时的 tests.md（9A6657A0）在 Windows 离线实测。保留 `tester/` 内初次入口分隔符有误的未执行记录，宿主有效结果取 `run-*`。逐命令和退出码见各日志首行及 `status.log`，输入见 `checks.log`、`sources.csv`。开发证据含失败项的校验清单见 `dev/verification.sha256`（AAF3C7B0E17027A3）。本轮未放行。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| HSEG-001 | tester | 5ce40515 | passed | `run-imb_025_unknown_before_reopen.log` 1/1，重开前后各 262141，峰值 131072 |
| HSEG-002 | tester | 5ce40515 | passed | `store.log`、`run-hseg_002_003_scoped_message_updates.log` 1/1，原窗口和替换断言 |
| HSEG-003 | tester | 5ce40515 | passed | 同上及 `run-host.log`，主子、撤权、换代与缺口 |
| HSEG-004 | tester | 5ce40515 | passed | `store.log` 旧件矩阵、`writer.log` 和 `reader.log` 各 1/1，`cross-sha.log`、`legacy-files.log` |
| HSEG-005 | tester | 5ce40515 | passed | `run-host.log` 普通 31 含 IMB-026 和共享段，`store.log` 失败回滚 |
| HSEG-006 | tester | 5ce40515 | passed | 分字段 1/1，`run-profile.log` 1/1，五轮对象写量同开发验证，宿主首屏 4717–7815 微秒 |
| HSEG-007 | tester | 5ce40515 | failed | `browser.log` 14/14，`bridge.log` 10/12，WebKit 子域两项 30 秒超时。`bridge-fresh-webkit.log` 同断言新进程 2/2，`bridge-fresh-sha.log` 核对摘要 |
| HSEG-002、004、005、006 增量边界 | tester | 5ce40515 | not-run | 见 Findings，新候选另验 |

首轮 PV1 通过，展示库普通 67、协议 45、分层等规则 44。Vue 静态 24、单元 976、构建隔离 3、专项单元 61。下一轮在运行前划分宿主桥进程，单独执行 WebKit 子域迟到响应两例，其他十例分开，端口独占、用例不变、超时不变、禁用自动重试。

### 首轮修订复验

- tech、qa 在同一轮分别复核设计 FF39AF5F1B17、tester 追加的验收断言 F6A844655DDB、计划 291616A07E6B，通过规划增量。见 `revision/pre-{single,spec}.log`。
- 以 5ce40515 产品运行 `cargo test --locked --offline -p auriga-transcript-store --all-features --test history_objects -- r1_ --test-threads=1`，命中 4 项全败，退出 101。旧窗调限和媒体分别字节不符、合法旧单块被回收、直接快照解压 98304。修后同一组 4/4，退出 0。见 `revision/{red,green}.log` 及退出码。其后调整测试断言写法避免失败时打印正文，补充无法核实旧头部的拒绝对照。
- `revision/store-guards.log` 普通 71/71，格式通过，首次测试静态警告已修正，见 `revision/{clippy,clippy-final}.log`。普通宿主 31/31、默认协议主例、分字段和主子独占均各 1/1，见 `revision/host.log` 及各自末级名日志。HSEG-006 在分字段程序内另用独立库和宿主读适配器验证 4096 限额，过程和核心各读完 98304 字节，页零解压，单次适配器详情峰值 65536。真实 Node 协议仍用默认配置。
- 修订仅涉及展示库三处源文件、两份回归及专项记录。独立复测需重建两种受控驱动、复跑宿主桥和合成计量，按受测文件内容核定可沿用证据。

### 首轮修订独立复验

受测提交 `8957ec79ee1c6e06fb14beb37634e763f3191330`，tester 重跑受影响路径。技术与规格两位原审查人均核过执行证据，共关闭六条审查记录。见 `retest/` 下的 `status.log`、`manifest.csv`、`programs.csv`、`sources.csv` 与各日志首行。PV1 通过，协议 45、分层等 44 通过。HSEG-007 仍未通过。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| HSEG-001 | tester | 8957ec79 | passed | `run-imb_025_unknown_before_reopen.log` 1/1，262141 / 437921，峰值 131072 |
| HSEG-002 | tester | 8957ec79 | passed | `run-hseg_002_003_scoped_message_updates.log` 1/1，`store.log` 71 含跨段图像及预览 |
| HSEG-003 | tester | 8957ec79 | passed | 主子独占及 `host.log` 31，修订、缺口和隔离 |
| HSEG-004 | tester | 8957ec79 | passed | `store.log` 调限、字面量和无效窗口保护，`writer.log`、`reader.log` 各 1/1，同源 97D2E748FF072E28，`cross-sha.log`、`legacy-files.log` |
| HSEG-005 | tester | 8957ec79 | passed | `store.log` 含同长错误内容、元信息损坏和正常复用，`host.log` 含分叉与共享回收 |
| HSEG-006 | tester | 8957ec79 | passed | 分字段与 `profile.log` 各 1/1。4096 适配器两类各 98304，页 0，详情峰值 65536。五轮各 6968032 / 13935879，零重写，宿主首屏 4496–6317 微秒 |
| HSEG-007 | tester | 8957ec79 | failed | `unchanged.log` 核客户端沿用首轮 14/14 等。真实桥分进程 11/12。WebKit 子域迟到成功 30 秒仅读到 1966079 / 2097191，见 `webkit-child-success.log` |

HSEG-TST-01 定位使用忽略目录的计时副本，单列诊断，不代替正式用例。见 `latency/before.log` 与 `*-instrument*.log`。同一子域样本的后续 31 段，宿主往返中位 13 毫秒、向 WebKit 交付中位 799 毫秒。该次完成，仍保留独立失败。相同只读路径的合成 2 MiB 裁剪对照中，窗口满后 15 毫秒回执延迟到约 400 毫秒。首次诊断把末四段按字符而非字节比较导致失败，修正诊断以 UTF-8 字节核对后耗时 10818 毫秒，见 `latency/big-checked.log`。

### 只读展开刷新复验

tech 和 qa 均已通过同轮规划修订，design A4A7179A、tests CE00FDAA、plan B56EF8CF，两项结构检查见 `latency/pre-*.log`。保持原桥、权限、超时、段长及单步操作。仅对自动展开合并已验证段的显示，刷新计时器随每次操作单独释放。

- 同源计时副本的 31 段宿主往返中位仍为 13 毫秒，页面交付中位为 4 毫秒，31 段交付累计从 21425 降至 5219 毫秒。2 MiB 合成裁剪正文的自动展开由 10818 降至 3813 毫秒。见 `latency/{before,after,big-checked,big-after}.log`，仅本机定位对照。
- `latency/{client,preview,dual}.log` 前端 24 静态、976 单元、3 构建隔离，预览构建及 24 项双内核历史详情均通过。可控时钟验证待显示段在 119 / 120 毫秒的进度变化、取消、错段重试、撤权、修订替换和迟到段。
- 原版真实宿主桥在 44186 单进程双内核运行 12/12，零自动重试。WebKit 子会话迟到成功整例 11.9 秒。核实际逐段渲染、顺序拼接、峰值四段、迟到回复隔离和最终驱动次数。见 `latency/official.log`。

### R1 最终独立验收

受测提交 `045e9c97e6703f552209fd8b7c4d82a5dd9b8e54`。tester 核对工作树干净并逐例判定通过。相对 8957ec79 仅更改 HistoryField.vue、双核测试与专项文档。依据 `final/unchanged.log`，展示库、宿主、测试及锁文件无变更，crates 树同为 255a3a3a。HSEG-001 至 006 采用 tester 本人在 8957ec79 的 `retest/` 原件，HSEG-007 在当前提交完整重跑。命令、退出码、输入和程序摘要、未变更证据及清理记录见这两个本地目录的日志和清单。两版清单分别核对 26/26、14/14，通过 SHA-256 一致性检查。下表列出摘要前 16 位。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| HSEG-001 | tester | 045e9c97 | passed | `retest/run-imb_025_unknown_before_reopen.log` 37C3163C8C88D893，1/1。原库原连接和重开各读回 262141，丢弃 437921，解压峰值 131072，列表、页均为零 |
| HSEG-002 | tester | 045e9c97 | passed | `retest/store.log`、主子更新独占 1/1，含正文标识字面量、追加与替换、跨段图片及伪图 |
| HSEG-003 | tester | 045e9c97 | passed | `retest/run-hseg_002_003_scoped_message_updates.log`、`retest/host.log`，修订与主子隔离、撤权、缺口 |
| HSEG-004 | tester | 045e9c97 | passed | `retest/{store,writer,reader,cross-sha,legacy-files}.log`，新旧各 1/1，旧件开库、调限和损坏保护。仅合成 v7 副本和固定基线读者 |
| HSEG-005 | tester | 045e9c97 | passed | `retest/{host,store}.log`，IMB-026、共享段回收及故障回滚 |
| HSEG-006 | tester | 045e9c97 | passed | `retest/run-imb_025_per_field_writes_list_page_and_detail.log` 和 `retest/profile.log`（22573C15E90F9C37）各 1/1。五轮十库，页零解压、封存段零重写。4096 限额对照为存储和宿主适配器 |
| HSEG-007 | tester | 045e9c97 | passed | `final/browser.log` 84052F92F1F6F449，内存宿主 24/24。另见 `final/bridge.log` 13AAEC77E99436A7，实际宿主桥一次连跑 12/12，WebKit 子域迟到成功 11.5 秒、拒绝 11.6 秒 |

- 真实宿主桥仍用仓库原用例 D282A4A921AA4B1E、生产资源、一个工作进程和零自动重试。30 秒完成断言、实际渲染段与请求一一比对、同时显示最多四段、逐字节拼接全过。两内核的裁剪正文交互采用内存宿主，实际宿主桥用普通主子长正文，真实裁剪字节和解压预算由 Node 协议用例核实。
- `final/status.log` 的工程检查、正式与预览构建通过。前端静态 24、单元 976（含专项 61）、隔离 3。后端展示库 71、协议 45、工程规则 44、普通宿主 31 和四项独占全部通过。证据汇总辅助命令首次路径变量缺失，写入被系统拒绝，校验专项绝对路径后完成，未在卷根生成文件。
- R1 原提出者分别复核关闭 Findings 的七条记录，tech 与 qa 均确认 R1 闭环。

### R2 局部修复与开发复验

R2 原审查者已在同轮核准补充规划，design A1E7B21D、tests E67BF86F、plan BCA9816C，两项编码前检查见 `r2dev/pre-{single,spec}.log`。以下修前运行保留 045e9c97 产品代码，仅增加回归。修后相同断言并入对应套件。

- HSEG-004 运行 `cargo test --locked --offline -p auriga-transcript-store --all-features --test history_objects -- r2_ --test-threads=1`，命中 1 项失败，退出 101。104880 限额下丢弃量错误停在 457263，预期 457266。见 `r2dev/red.log` 2A7002CC22CC7186。修复按真实缺口分别取原头和新尾，精算两侧损失。复验 104880、104881 两支含第三次重开追加并刷净，无缺口。
- HSEG-007 用专项复验入口的内存宿主配置追加 `--project=chromium -g "段 (restart|busy)"`，旧窗口残留 1 项失败，普通故障对照 1 项通过，退出 1。见 `r2dev/red-ui.log` 7540C4F0D25BEF45。只将详情命令指定的宿主重读码与失权一同作废。修后两内核核对失效计时器和重试偏移 0，普通传输故障仍从 131072 继续。
- PV1–3 见 `r2dev/{single,spec,fmt,clippy,store,drivers,driver-hashes,host}.log` 和三个独占用例同名日志。展示库 72 项、普通宿主 31 项和 IMB-025 两例、主子更新各 1/1 通过。原例 AD66A4F4195739B6。PV4 见 `r2dev/{client,preview,dual}.log`，静态 24、单元 976、隔离 3、预览构建及 28 项双内核详情用例均通过。跨版本副本、Release 计量和真实宿主桥由独立验收复核。

### 开发复验

Windows 11 x64、SSD、内存约 32 GiB，Rust/Cargo 1.98.1、Node 22.20.0。两份锁缓存安装成功。均为合成用例。证据按上述根目录定位，以下为开发验证，独立结论分开记录。

- PV1 两项结构校验、格式与两包全目标全特性 Clippy 通过。首次构建的长度类型、测试借用和静态告警已修正。见 `dev/{single,spec,fmt,lint-final}.log`。
- PV2 展示库普通 67 项通过，含窗口上下界、字面标识、短行内长度、旧件及事务中途失败。曾在另一轮可执行文件使用中遇到链接失败，串行复验通过。协议 45 项、分层和依赖及 Harness 规则 44 项通过。见 `dev/{store-final,protocol,layers}.log`。旧读者用同源测试 40E5CC722BC1B75C。基线旧件矩阵因解压计量失败，候选矩阵和回滚 2/2，候选写、基线读各 1/1。见 `compatdev/{legacy-red,candidate,writer,reader,cross-sha}-done.log`。
- PV3 见 `dev/host.log`，普通宿主 31 项全过。四个忽略项另跑。原例首次并行复验在命令接收超时，未到正文断言。保留 `dev/green.log` 失败，串行复验 `dev/imb_025_unknown_before_reopen.log`（CA07207F14AC4238）1/1，重开前后均保留 262141、丢弃 437921 字节，页和列表零解压，详情峰值 131072。分字段和主子多次修订各 1/1，见 `dev/imb_025_per_field_writes_list_page_and_detail.log`、`dev/hseg_002_003_scoped_message_updates.log`。
- PV3 Release 合成计量 1/1。五轮十库，8 和 16 MiB 各轮对象写入 6968032 和 13935879 字节，封存段重写与首屏解压均为零，详情峰值 65536 字节，宿主首屏 5418–12259 微秒。详见 `dev/profile.log`。未测实际样本、工作集及首屏绘制。
- PV4 内存宿主的修前单元两种条目均失败、双核各 1 项失败。修后静态 24、单元 976、构建隔离 3、双核 14 项全过。原端口占用时改用 44175–44177。见 `vue/{red-unit,red-browser,clients-final,preview,browser-isolated}.log`。真实宿主桥的普通主子详情单列。并行构建期间首轮 6/12，追加等待、30 秒内未读完和退出超时保留在 `dev/host-vue.log`（05D42C147B99FE5E）。
- 宿主桥默认端口占用记录于 `dev/host-vue-solo.log`。改用 44186，源用例摘要一致（D282A4A921AA4B1E），见 `dev/bridge-cases.log`。`dev/bridge-final.log` 10/12，WebKit 子域两项迟到响应在 30 秒内未读完。保留相同断言和超时，单独运行 `--project=webkit -g "child 迟到" --workers=1 --retries=0` 通过 2/2，见 `dev/bridge-webkit.log`。独立验收见上。
