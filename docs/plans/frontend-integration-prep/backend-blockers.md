# Vue 工作台后端专项接入与复验

[WP7 终判](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#wp7-同轮终判-016f8341)已通过。下表保留当时接入的修复和待实测边界。后文是原触发条件、修复建议与交回要求，供复现及回归定位。已修复的问题从当前候选复验，只有复现原故障时才重新调查。行为与验收按 [D-15 至 D-18](decisions-needed.md#d-15-保留-windows-超长工作目录的切换阻断)、D-21、对应规格和原用例裁定。请在取得专项授权后，按 [OpenSpec 流程](../../../openspec/config.yaml)处理。不要将本机实验副本直接当成提交或修复结果。

## 接入状态

以 [WP7 同版记录](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#wp7-同版交付复验-854c65c8) 为准。相对恢复点 `3e6a2c4a` 保留已合入的后端专项。自 `66b7ba2e` 到 `854c65c8`，后端只有 EX-18 至 EX-20 的回归测试，未改变产品逻辑。

| 专项 | 已证范围 | 仍需区分的条件 |
| --- | --- | --- |
| BR-05 / NPKG-Q01 | 按 D-21，Windows 以错误 267 拒绝超长工作目录时，Vue 明示提交未完成并保留正文。D-16 实测普通和扩展写法双向冷重开，锁与两个库的文件身份相同。 | 活节点查询沿用启动时的写法。系统拒绝不再阻断代码修复，禁自动换目录或重发。WPATH-T05 按当次指示暂忽略，未记通过。 |
| VI-040 | D-17 对应原例通过。双核真实宿主连续接收满环 512 条及其后 2 条实时记录，核对逐条顺序、断连后的新快照与单根续订。 | 组合场景使用受控驱动。实际远端配对和原生窗口另验。 |
| VI-041 | D-18 对应原例通过。在同一组合中读取主、子历史详情，核对切换、撤权、迟到回执和单次发送。 | 客户端同时在途和存储层并发分列，后者另见 [独立交付复核](../../../testing/evidence/integrate-vue-workbench-delivery-review.md)。 |
| VI-076 | Windows 首次并发准备驱动目录的修复已接入，本地库和运行库复核通过。 | Linux 和 macOS 的 VPD-005、006 缺少真机，保留未执行。 |

前端按 [D-19](decisions-needed.md#d-19-仅交付-vue) 从全新的合成根使用 Vue。下文仅为后端专项保留撤回修补、保护测试库的方案。没有旧前端数据迁入、应用降级或再次升级的验收路径。

| 专项 | 直接影响 | 何时可交回整合 |
| --- | --- | --- |
| [BR-05 / NPKG-Q01](#windows-长路径)（含 VI-046、[VI-056](#默认-webview-配置目录的长数据根反例)） | 选中长工作目录后可能建得成会话却发不出第一条消息。长数据根另有探测目录创建失败和默认主窗不可用 | 同根崩溃恢复、短数据根配长工作区的真实发送、受控探测目录、默认主窗启动及 D-16 的库锁对照均有证据 |
| [VI-040](#满环回放) | 断流后客户端可能只收到仍可回放事件的前半段，且收不到缺口通知 | 同代、跨代、后续实时逐帧与慢消费者的明确退出均通过 |
| [VI-041](#历史详情) | 历史卡片可见，保留的长正文无法按需读出 | 重开前首段与所有后续段可读，原有截断语义、读写预算和旧库兼容均通过 |
| [VI-076](#vi-076-windows-首次并发准备驱动目录)（第 6 批新增） | 两个已就绪的驱动在全新短根首次并发准备探测目录时，有时只有一个完成探测 | 平台共享目录的并发、失败及隔离回归完成，同版普通和解包程序双目标均实收，后续实窗链路完整 |

## 基线和证据等级

- 原三项位置按整合提交 `3e6a2c4a0939a9bf136a6224047be4d95e53b691` 标注。复核至 `c368357c`，这三项对应的产品代码未变，专项按符号复定位。对照后端 `d194c78e`。三项对应的既有代码路径在整合前已存在，不能据此豁免整合验收。另查[执行记录](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#verification-results)中的原始失败、勘误及 EX-11、EX-13。
- 原三项的本机相对路径以 `D:\auri-vi-20261216\dot9b75a\` 为根。2026-12-18 核对到的文件列出 SHA-256，便于再次确认。旧 `testing/runs/integrate-vue-workbench/` 下的原始流水未在恢复时找到。只剩文件名的项目用于追溯条件，不能代替验收。另有非 Git 实验副本，不得混入受测源码。
- 每次验证记录干净提交、测试叠加差异、锁、命令、目标与测试程序摘要、实际样本计数、退出码及清理。使用隔离导出、独占构建和合成目录。Windows 加载 [CI 测试进程所有者设置](../../../testing/ci/windows-owner.ps1)。只在输入、实现或受测环境有实质变化时复测已确认的失败。本轮没有修改这三个专项的后端产品实现，当前候选沿用已记录的原例和独立复核边界。

## Windows 长路径

**分别判断四个节点环节，另查桌面窗口**。依据 [BR-05](../backend-refactor/remaining-issues.md#br-05)、[NPKG-005 第 2 至 5 步](../../../openspec/changes/package-windows-node-desktop/tests.md#npkg-005-双库独占恢复与故障隔离) 与 [IVS-008](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/tests.md)。原关联编号为 DAEM-005-R1-WIN-LONG、HINTG-Q03、DREG-013、NPKG-Q01 和 VI-046。

**当前整合口径（2026-12-19）**。NPKG-Q01 的部分长工作目录由 Windows `CreateProcessW` 直接返回错误 267，属于系统限制场景。该项在本次 Windows/Vue 整合中不再要求后端代码修复，原失败和复现资料继续作为专项交接依据。由于公开协议没有错误 267 字段，前端保持未知结果语义，提示提交未完成、正文已保留、附件需重新选择，且不会自动重发或改用替代路径。该口径不覆盖默认 WebView 配置目录长数据根反例，也不关闭 WPATH-T05 的首窗回收超时记录。

1. **开库**。第 8 批处理过控制库及展示库长路径。分离工作区后双库可打开、提交、重开，不能推出任意工作目录的原生子进程可启动。
2. **工作目录**。[崩溃工作进程](../../../crates/node/tests/mock_acp_harness.rs) 的 `run_crash_worker(false)` 让工作目录等于数据根。[ACP 启动](../../../crates/harness-runtime/src/harness_adapter/drivers/acp/backend.rs) 的 `build_base_launch_config` 把会话目录传给 `ManagedProcessSpec.cwd`，最终到 [Windows 进程创建](../../../crates/platform/src/process.rs) 的 `spawn_platform_process`、`CreateProcessW`。原独立启动对照在长目录报 267。主窗实收止于建会话后，未看到驱动承接、成功回执和历史，草稿仍在。错误码来自独立对照，尚未证明每次原链路中止的唯一原因。
3. **探测目录**。同一 ACP 文件的 `resolve_or_create_probe_cwd` 到 [受控目录](../../../crates/platform/src/fs/controlled.rs) 的 `Directory::neutral`、`root/bind`。[规范化](../../../crates/platform/src/paths.rs) 的 `normalize_windows_canonical_path` 会去掉扩展前缀，[创建子目录](../../../crates/platform/src/fs/windows.rs) 又以普通路径调用 `CreateDirectoryW`。根长 225 个 UTF-16 单元加 22 成功，226、237 报 206，238、239 报 3，更长时还可能在验证阶段失败。两种起始拼写均需核实。此路径可独立于工作目录失败。
4. **运行中端点**。按 [D-16](decisions-needed.md#d-16-数据根路径写法与端点)，显式数据根与启动时写法相同才能要求运行中状态查询及附着成功。普通路径和 `\\?\` 扩展路径必须指向同一物理库和锁，互斥争锁且停机后可双向重开。保留既有端点派生，不能把异写法运行时查询计成同写法成功。

**最小复现及对照**

1. 用同版受控 ACP、短数据根，在默认 Vue 窗口实填工作区，创建会话并只发送一次。另从节点侧核对真实目录。旧入口的历史对照仅用于定位既有问题。比较 64、237、264、282 个 ASCII 字符和 264、282 字节但仅 152、170 个 UTF-16 单元的多字节绝对路径。核对绑定目录、进程身份、工作目录中的相对文件、实际输入、成功回执、历史、草稿、双库与进程回收。两版旧实测均 4/6，两个最长 ASCII 根均未送达。保留 `new-path/Workspace-{K,L,M,N}.jsonl` 的历史记录。
2. 先构建同版 `mock_acp_harness`，确保测试目标内只有本版替身。运行下列原例。按 [目录构造](../../../crates/node/tests/headless_session_loop.rs) 反推临时根，逐轮核最终拼出的绝对数据根，不能只量临时前缀。必要时仅在隔离副本加测试接线，用 [Windows 长度夹具](../../../crates/node/tests/support/windows_paths.rs) 产生 237、238、264、282 的同根样本，直接调用 `run_dirty_recovery(..., "--role=crash-worker")`，不改就绪时限、保护策略或工作目录。原例使用随机数字，仍需实测长度。

```powershell
cargo test --locked -p auriga-node --all-features --test mock_acp_harness --no-run
cargo test --locked -p auriga-node --all-features --test headless_session_loop -- --exact daem_005_hard_kill_dirty_recovery_and_deep_path --test-threads=1 --nocapture
```

3. 10 秒内 B 完成且已排空，A 已有增量但仍脏。实收 `HostStatus`，核对两会话代际和实际水位，仅结束本轮崩溃进程并核回收。只读检查仅 A 脏，原根重启后 A 换代重置，B 保持原代际并可继续发送。失败时核 [check_cwd](../../../crates/node/tests/headless_session_loop/dirty_recovery.rs) 的直接启动对照。原记录 `new-path/Deep-{C,D}.jsonl` 有版本复用勘误，237、238 通过，264、282 就绪前退出 101。另跑 `npkg_005_recovery_with_distinct_workspace` 仅作分离根对照。
4. 再固定短工作区，逐个长数据根核正常运行、受控目录逐级验证、显式探测及收尾。执行原例完整矩阵，含 239、240、1060、1120 及 480 单元 / 1264 字节样本。按普通→扩展→普通和反向两组检查同拼写附着、异拼写争锁、库及旁文件标识、离线读回与重开。历史记录 `new-alias/neutral-compare.json`、`verified-0267.json` 和 `Release-{P,Q}.jsonl`，保留异拼写运行中查询失败以及第一读者文件信息不全的勘误。
5. 现存 `q01p2/log/r-launch-a.out` 摘要 `be2f4417404755dfa68e7d4c6a1b284b2ef37cbea4be03b966f1bd401ff23311`。直接、受管以及普通、扩展拼写的两组长 ASCII 样本共 8 次报 267，短根缺目录也可报 267。结合 `r-launch-a.json` 和 `q01p2/e/r-comparison.json`，当时含实验性受控目录改动，仅作定位线索。

**修复方向与回退**。在平台层分别验证受控父目录句柄与系统调用路径的转换、进程创建时真实工作目录能否原样使用。先用同一映像、相同权限对照，分开量出系统拒绝发生的位置。要求子进程从目标目录启动且相对访问正确，保留所有者、权限、重解析点防护、继承及整树回收。若系统调用不支持等价行为，交专项评审确定方案，保持阻断。禁止截短、短名或目录别名、切到短根再假装成功、改变启动参数与环境、放松密钥和路径校验、修改端点哈希。按受控文件和进程适配分别回退，恢复原实现及完整匹配的程序对。

### 默认 WebView 配置目录的长数据根反例

**VI-056，IVS-008 / NPKG-005 关联观察**。本项追加在长路径专项，和 267 工作目录错误、VI-046 的探测目录创建分开复验。默认配置下两版均未取得可交互窗口。节点可达不证明桌面能附着。不同根因能否合并修复尚未确认，不能用改写环境消掉默认条件。

- **程序与现象**　独立普通程序对 `d194c78e` 与 `3e6a2c4a` 的 Vue 解包程序对。Vue 短根对照三段完成。对 1120 个 ASCII 字符的绝对数据根加 Windows 扩展前缀，同拼写状态查询与双向争锁符合预期。桌面未取得可操作主窗，旧、新均退出 101。两根都创建了 `webview-profile/EBWebView`，应用日志没有足以定位的错误。Vue 普通写法另一次窗口等待超时，测试浏览器收尾见 `diag07-scope-cleanup.json`。
- **已知边界**　[原生桌面壳](../../../clients/apps/desktop/src-tauri/src/bin/auri_desktop.rs) 的 `run_desktop_shell` 在数据根建立 `webview-profile`。创建主窗时将同一目录传给 `data_directory`，在 `build` 后调用 `show`。两版该路径代码相同，差异限 EX-06 正常退出时的调试计时。控制锁、目录已出现、无可交互主窗均已核实。暂无证据断定失败出在文件系统、浏览器子进程、设备身份初始化、建窗或显示中的哪一步。
- **复现与归因**　按 [Windows 单包指南](../../../testing/guides/windows-node-desktop.md) 使用新合成根、独享进程和 64 字节工作目录，固定两件程序、WebView2 版本及权限。短根做对照，长数据根按 1120 个码元另建。节点 `auri daemon start --foreground --data-dir <root> --log-dir <root>\logs`，同拼写查状态，再运行 `auri-desktop --data-dir <root> --log-dir <root>\logs`。默认组不注入 WebView 目录。对照组仅给测试桌面子进程采用 [既有独立配置方式](../../../testing/suites/desktop-workbench/vue-startup.mjs) 的全新私有 WebView 目录，数据根、日志、节点和工作区不作替换。分别记录到达控制面、主窗、首个控件、启动进程、退出状态及本轮子树回收。测试日志只记类别、阶段、系统代码和摘要。
- **接手要求**　先在专项隔离夹具区分上述阶段，核清具体失败调用，再评估受影响层最小修复。核实原配置链、权限、持久性、并行根隔离和退出回收。两版均失败，且无证据表明 Vue 页面可以处理窗口未就绪的情况。禁止在产品静默注入 `WEBVIEW2_USER_DATA_FOLDER`、重定向用户配置、截短数据根或共享个人配置。若涉及数据存放或安全边界，须先单独裁决。回退使用原程序对和原路径策略，不自动迁移已有用户数据。
- **证据**　整合树忽略目录 `testing/runs/integrate-vue-workbench/resume-3e6a/d16/`。默认扩展路径见 `diag02.jsonl`、`diag05.jsonl`，默认普通路径见 `diag07.jsonl`，独立配置旧版对照见 `diag06.jsonl`。诊断交叉核对 `diagnostics.json` 的 SHA-256 为 `42057f9754a718e56ddddef15c9208ef5ec90361c51e7f16136b60c3ab5dfbb2`。D-16 的完整独立目录验证与本项默认行为分判。
- **独立目录的适用范围**　`dmvp02`、`dmve01`、`dmsp02`、`dmse02` 四组共 156 段，工作区固定 64 字节。13 种数据根形态分别做普通→扩展→普通及反向往返。两版每个根前两段各单发，末段仅核历史，累计 104 次下行。312 次同写法归属核对和异写法互斥争锁符合预期，运行中 312 次换写法查询不可达。首轮文件信息 144 次不完整，含 60 次普通长路径句柄报 3 及 104 次首次缺控制库 `-shm`，重合 20 次。按物理文件标识和 624 份停机副本只读重放核对。主记录 `matrix-dmvp02-dmve01-dmsp02-dmse02.json` SHA-256 `74488c9b9770bdf1c2deca279baddc442a0508d89a987a22b756279c100ea2ea`。不把独立测试目录视作产品修复。

## 满环回放

**触发与根因**。[SESS-005](../../../testing/suites/session-execution/tests.md) 的事件仍在 [SessionHub](../../../crates/node/src/domain/session_hub.rs) 的 512 帧、2 MiB 双上限内。[回放与广播](../../../crates/node/src/domain/session_hub/replay.rs) 的 `ActorContext::handle_subscribe` 在交出接收端前向容量 256 的通道逐条 `try_send`。同代到 256，换代先发一条 Reset 后只容纳 255。满时将 `attach_live` 置为假并退出，尾帧未送且未接续实时。`broadcast_event` 也将 Full 与 Closed 合并移除。[接入层](../../../crates/node/src/ingress/session.rs) 的 `run_cursor_subscription_task` 遇源结束可只回报内部订阅结束，主循环仅删除标识。已证实环内静默截断，未证明持久库丢失。实时积压、接入层各种关闭竞态还应分别验证。

**最小复现**。在干净提交的独立临时源码导出中将[原夹具](../../../testing/suites/session-execution/full_ring.rs)复制到 `crates/node/src/tests/m2_tests/full_ring.rs`，仅在该目录 `mod.rs` 增加一次 `mod full_ring;`。原件 SHA-256 `0f9b1c6c082bad7d2f0d79ff274459734d01281b54b1a01c1622047bdabfec7b`。勿混入时钟试验或改变 Tokio 特性。准备好锁定输入后执行下列命令，核对实际命中 1 项。

```powershell
cargo test --locked --offline -p auriga-node --lib --all-features sess_005_full_ring -- --test-threads=1 --nocapture
```

- 记录 513 条不同锚点及开始、结束，共 515 条。取原记录最后 512 条。同代从最早留存序号减一开始，跨代从旧代际同位置开始，先验唯一 Reset。逐条比较流标识、水位、合并模式和增量，禁止合并。两版原记录均退出 101，预期 `[512, 512]`，实收 `[256, 255]`。原夹具验证留存序列，后续实时需另加断言。
- 可核查 `d17-baseline62b/checks-final/verify.json`（`b29bc1041bb15df3bfb09374396fde8a722896d0e3f3e7d22a028266591841d9`）、同根 `result.json`（`f5d2dbc761d833c1fa93d3f89925339c4f6e262f413f4cc71419c96e9a77ea01`）和 `logs/sess_005_full_ring_delivers_every_retained_frame.{out,err}`。对照 `d194c78e`、`8c417699` 的历史 `ex11-v1-*`。初次测试接线未编译、汇总解析失败与真正断言失败分开计。

**最小修复方向**。在同一个会话定序任务内划定一致水位并原子登记实时接收者，持有有界的留存序列，向接入层顺序交付 Reset、留存及其后的实时事件。保留内存与帧上限，避免在该任务内等待慢读者。对真正越界或积压无法继续的订阅按合同可靠发出滞后水位和明确的 `SubscriptionClosed(Lagged)`，与主动退订、撤权、停机分开处理。禁止只扩容队列、越过水位、静默断流、用历史回灌或客户端轮询重发代替交付。

**回归和接入**。覆盖空环、无游标、最新及最早有效边界、早一条、255/256/257/511/512 帧与字节上限先触发、主子同根及多订阅。回放期间插入新事件，验证接缝无缺失、重复或乱序。慢端积压时健康端继续，取消、撤权、退出无挂起。核 [SESS-005、006](../../../testing/suites/session-execution/tests.md) 与 [IVW-008、009、011](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/tests.md) 的本机和加密远程通道，Vue 仅按已应用位置续传，业务命令发一次。回退限对应节点改动，保持既有线协议，退回后恢复阻断。

## 历史详情

**触发与根因**。[IMB-025](../../../testing/suites/session-transcript/tests.md#imb-025-外置与预算) 在重开前直接取详情失败。[写入合并](../../../crates/transcript-store/src/store.rs) 的 `resolve_merged_anchor_payload` 到 `compact_and_extract_anchor_text`，再到 [segments::store](../../../crates/transcript-store/src/store/segments.rs)。无前缀且条目可截断时会走整块外置，默认首尾窗口约 256 KiB，可能留下单个 `tz-*` 对象。[ReadView::detail](../../../crates/transcript-store/src/store/view.rs) 读整块触发[解压上限](../../../crates/transcript-store/src/compaction.rs)的 128 KiB 加 1 探测，[宿主适配](../../../crates/node/src/snapshot_adapter/history.rs) 将读取错误转成 Restart。实际失败样本为 Unknown 的 Message 字段。普通 ToolCall 正文、旧对象转换及进一步追加的波及面待核，勿推断所有工具字段均失败。

**最小复现**。独占目标和进程。先编两种受控驱动，各确保仅一个同版副本，后执行[原宿主用例](../../../crates/node/tests/transcript_anti_bloat_host/history_budget.rs)。它带有显式忽略标记，常规测试通过不能覆盖此项。

```powershell
cargo test --locked --offline -p auriga-node --all-features --test mock_acp_harness --test mock_codex_app_server --no-run
cargo test --locked --offline -p auriga-node --all-features --test transcript_anti_bloat_host -- --ignored --exact barriers::history_matrix::budget::imb_025_unknown_before_reopen --test-threads=1 --nocapture
```

- 用同一 Unknown 锚点写两批 `part-{seq}`、五万次 `界🌱` 及 `尾-{seq}`，第二批 Append，各自刷净，保持连接与原库打开。列表和页解压均为 0，单锚点终序 2，页为 Message / Truncated，直接快照首尾及累计丢弃字节有效。首段 offset 0 解压 131073 字节、`detail_received=false`、退出 101。首轮替身缺失不算命中。
- `v041review62/baseline-p2.json`（`84e0fffc69b39ec982d8c97f39abb8cc36459ee14363ceb9296a689f890003ee`）关联 `logs-p2/imb_025_unknown_before_reopen.{out,err}`。历史 `ex13-v1-{d194c78e,3894cd3b}*` 使用隔离导出的相同测试接线，不能假定较早提交直接含该用例。改变预算的实验不计修复证据。

**最小修复方向**。在展示库单写事务内保留原 UTF-8 首尾窗口及精确累计损失，超过解压预算的保留文本改用现有 64 KiB 独立段。核实 `prepare`、`convert_legacy`、后续 Append / Replace、旧引用替换、回滚与垃圾回收。分段边界对齐字符，不能从用户正文中的分隔符反推截断元数据。只读端点不能隐式改库。若旧对象需格式迁移，先单独确认兼容与回退。禁止提高解压上限、缩窗、先重开、用摘要替换正文或把可截断规则扩到核心消息。

**回归和接入**。页保留 Truncated 和丢弃量，对已保留的连续正文详情核 Complete。逐次 Base64 解码后比较原字节，每次取 1 至 65536 字节，解压不超 131072 字节，下一偏移严格接续，末段无下一偏移。验证列表和页零解压、详情无写入、真实缺口与版本失效、重开前后、主子与分叉、重复追加及替换、旧对象、边界多字节、取消与失败回滚。联跑 `imb_025_per_field_writes_list_page_and_detail`、IMB-026、TRNS-038，核 [IVW 历史及详情](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/tests.md) 的真实宿主读取和 Vue 请求归属。回退前用隔离副本验证旧读者识别新写入，禁止对用户库试降级。

## VI-076 Windows 首次并发准备驱动目录

**独立于原三项。以下为 Windows 修复前的复现记录。** 6.17 在 `c368357c` 的普通及解包程序发现。影响 [IVW-013](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/tests.md#ivw-013-受控驱动实收参数与协议报文) 和依赖双驱动冷探测的连续性。一次打开新建表单，即使两个受控程序都已启用并可用，也可能仅有一个实际启动。短根也会出现，与 VI-046 的目录长度条件分开。此项按现有断言记录失败，未增设产品决策或授权。

**依据及边界**

- [Vue 新建页客户端](../../../clients/apps/desktop/vue/backend/api/index.ts) 发送一次 `harness_config_list`。[节点的 snapshot_runtime_configs](../../../crates/node/src/harness_adapter/mod.rs) 对就绪目标有界并发，按驱动合并相同作用域的请求。[ACP](../../../crates/harness-runtime/src/harness_adapter/drivers/acp/backend.rs) 的 `resolve_or_create_probe_cwd` 与 [Codex](../../../crates/harness-runtime/src/harness_adapter/drivers/codex/daemon.rs) 的 `resolve_or_create_empty_cwd` 为两个不同目标，都先取同一数据根的 `runtime`，再取各自的空子目录。
- [Directory::runtime、neutral、private、exclusive](../../../crates/platform/src/fs/controlled.rs) 在私有目录首次创建后先用含删除权的独占句柄验证，再释放并按身份重开。并行调用看到已存在时会立即按共享目录要求重开。[Windows 目录打开](../../../crates/platform/src/fs/windows.rs) 的 `open` 对目录不共享删除权，两个打开阶段交叠可能互相排斥。合成对照在创建一侧和复用一侧都观察到错误 32。平台库 Git 树 `f83665303fed9dd19cc998b7be54d15228774d1a` 和上述节点、两驱动相关文件在 `d194c78e` 与 `c368357c` 相同。结论限原有平台路径可复现。未在后端基线另建一套程序，也未在实窗日志取得同一错误码，不能据此断定每次实窗首败的唯一原因。
- 真实窗口用[连续性脚本](../../../testing/ci/windows/desktop-continuity.ps1)及[驱动实收断言](../../../testing/ci/windows/desktop-driver-audit.mjs)。普通和解包程序各测 active、approval、shared，在首次目录检查处均退出 1。一个根只见 Codex 的初始化与模型列表，五个根只见 ACP 初始化，对应只有各自的子目录。没有这一批的后续运行、审批、共享或恢复通过结论。其他脚本和单目标成功分列。

**最小复现**

1. Windows x64 在全新隔离的短路径下建空数据根，先不创建 `runtime`。无需 Vue、节点、数据库、用户凭据或真实驱动。用同版 `auriga-platform`，两个线程等同一个 `Barrier::new(2)`，同时调用 `Directory::neutral(Some(&root), name, &OnceLock::new())`。两个 `name` 分别为 `acp-probe-cwd`、`codex-empty-cwd`。对每个返回值分别查目录身份、空目录和错误分类，并在同轮结束后检查子目录是否存在。每轮用独立新根。
2. 对照组各用新根，第一组顺次调用，第二组先通过同一平台 API 取得并释放 `Directory::runtime(&root)` 再并发。预建只用于定位。单独保留控制组，不能把预建写进启动器、产品或正式验收。
3. 本机 `testing/runs/integrate-vue-workbench/resume-3e6a/` 下的 `d20-directory-c368357c.rs` 为开发探针。`d20-directory-c368357c-a/inputs.json`（SHA-256 前 16 位 `a340aead50dd383e`）含工具、编译参数、库与输出摘要。按该记录在新目录编译后给程序一个不存在的绝对目录参数。核 `groups.csv` 的每一行，程序正常退出仅代表记录完成。新根并发 12/12 组各一侧 `Occupied / Validate / Some(32)`，同轮仅一个目标子目录可见。顺序和预备目录各 3/3 组双侧成功。实窗证据见[6.17 同版开发复核](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#617-唯一入口同版开发复核)。

**最小建议和交回条件**

1. 取得专项授权后，在平台层验证同一父目录身份和子目录名下的首次创建、权限校验、释放独占句柄与按身份重开能否作为一个受协调的步骤。范围只覆盖目录准备，不把不同根、不同目标的驱动运行串在同一把锁上。优先补可控交叠顺序的回归，再选最小实现。保留权限、重定向拒绝、回收、错误分类和外部占用的失败出口。不得增加删除共享、绕过校验、吞掉其他占用、无限重试、改变原生命令或降低双目标判据。Vue 无法决定节点内目录句柄的生命周期，禁止自动补查、提前建目录、重发或填入模拟能力。
2. 验证新根两种顺序、已有根、跨根、已占用、权限不符、非空、取消和回收，核对多平台适用路径。实窗在同版普通及解包程序各复验上述三场景。应看到两个目标各一次，ACP 仅初始化后回收，Codex 仅按正常能力流程，禁止提前创建会话。再查同目标合并、热读、禁用、失败冷却、真实任务连续、关闭与重连。保留失败对照及下行逐帧和进程证据。
3. 单独提交、独立复核后连同修前修后原件交回。接入需在同一干净整合版本重新验证相关平台库、节点和两个驱动、Vue 及普通包。若有回归，撤回该专项自身的实现，保留失败及数据根，不改目录权限、接口或用户数据。

## VI-022 并发请求的接收顺序

**原触发**　普通 Windows 真实窗口在进入 `config-unknown` 后做联合离线校验。首次与同版复测均失败。第一组 `config-choices` 的请求号为 1 至 14、16、15，第二组为 1、2。两组类型、唯一性和连续性满足要求，第一组没有通过 [Config 原序断言](../../../testing/suites/desktop-workbench/vue-config-state.mjs#L47)。联合校验阶段不能用来推断哪两条原生命令倒序。现场只保留数字，没有保留相关帧正文。

**已定位范围**　`d194c78e` 与 `854c65c8` 的 `harness-protocol` 树相同。同输入两路并发退订能复现数字顺序变化。[连接](../../../crates/harness-protocol/src/engines/codex_app_server/connection.rs#L803)取号后仍要编码，再由[路由](../../../crates/harness-protocol/src/transport/router.rs#L464)登记待决项和入队。两次取号与两次入队可能顺序不同。[写线程](../../../crates/harness-protocol/src/transport/runtime.rs#L668)依次发送，回应按请求号匹配。在受控对照中两条回应都匹配成功，不能据此推断真实窗口最后两条也是退订。Vue 无法控制共享原生连接的入队顺序。

**复现与交接**　原件在 `testing/runs/integrate-vue-workbench/wp7-tester/wp7-driver-854c65c8/` 的 `VI-022.md`（`adee9b5153728b7c`）、`vi022-scope.json`（`01145e8b8de0534c`）及各自的输入、事件和日志。使用同一受控对端、两个本地路由和 5 + 3 轮正常交互。先注销本地路由，再各发一次退订。两版串行对照均收到 1 至 16，并发首组均收到 1 至 14、16、15。以未改的接收断言验明。真实场景分别见 `shell-release-config-01.json`（`fcb2422ce7d4094f`）和 `-02.json`（`7836705552d1dbdb`）。

**修复与复验**　用户要求由子 Agent 推进同连接发送定序。[EX-21](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#ex-21-同一连接请求定序) 已在 `e650b40e` 单独实施，其他后端范围保持冻结。开发侧固定交错已从实收 2、1 变为 1、2。以下实现约束在后续回归继续适用。保留当前顺序判据，核实共用编号空间的普通请求、退订和非阻塞中断。先在连接定序之外准备参数，待发送时在同一条连接内为取号、最终封装、待决登记和成功入队统一定序，区间外等待回应。单独挪动取号位置仍有被另一请求插入的可能。保留同一会话已经确定的语义顺序，并测量大字段的额外复制和等待成本。处理取消、编码失败、排队已满、超时和连接关闭，防止阻塞中断或遗漏清理。不得把记录排序后再比对、删除断言、重发请求或让前端串行等待掩盖问题。

**接入条件**　先按同样输入验证串行和并发，复核响应归属、每路恰好一次注销和退订、共享守护进程关闭及两实例独立。再以修复提交构建普通桌面并重跑 IVW-013 的配置及相关驱动场景，由独立验收者按原条件核实。出现回归时仅撤回专项改动，保留此次原件和未通过状态。

**同版复核**　`853d8a59` 的[独立验收及同轮审查](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#wp7-请求顺序与实窗交付复验-853d8a59)核实原接收顺序。普通与解包 A 的两进程分别按原序收到 1 至 16 和 1、2，未重排。19 项边界组涵盖两入口、位数变化、4 MiB、超限后续号、末号竞争与回应匹配。VI-022 原问题关闭。IVW-013 的完整驱动选项、继承、原生引用及恢复仍须各自验收。此轮未再修改后端产品。

## CSTR-010 工作树展示路径的旧专项判据

**范围**　Windows 原专项第④项有冲突，整合尚未签过。验收要求工作树准备结果的调试输出连脱敏相对展示名也隐藏，现有 Rust 单测明确要求保留这个值。独立测试只在合成对象上直接检查两种调试格式。实际物理路径和会话标题已隐藏，没有证明产品运行时写过该对象。不能据此声称泄露真实路径或把冲突移交发布平台。

**位置和复现**　[工作树准备](../../../crates/workspace/src/worktree.rs)生成显示名，[适配](../../../crates/node/src/worktree_adapter.rs)分开传递物理路径和展示值，[调试输出](../../../crates/node/src/ports/worktree.rs)保留后者。[CSTR-010](../../../testing/suites/control-store/tests.md#L83)第④项与 [Rust 断言](../../../crates/node/src/tests.rs)分别要求隐藏和可见。用仅含合成标记的四种对象做普通和美化格式对照。在 `eb9e0cd2`、`d194c78e`、`854c65c8` 只有该准备结果的相对展示值触发原专项反例，三次退出 101。前端基准只核源码同一性。原件与完整命令见 `testing/runs/integrate-vue-workbench/wp7-tester/wp7-driver-854c65c8/CSTR-010.md`（`166c9a3ea054f57c`）及 `cstr-010-scope.json`（`8b23cbfa9099cf34`）。

**处置**　Vue 不控制 Rust 调试格式。由工作树和控制存储专项按安全边界统一调试输出与测试预期。若确认隐藏脱敏展示值，仅调整准备结果的调试表示及对应反向断言，不改变合法工作区展示、存储、清理目标或授权。回归四类对象两种格式、工作树准备和确认清理、VCTX-003 与 VFRK-003。保留迁移各自版本端点。需要撤回时仅撤回专项格式改动和成对断言。本轮未修改后端该项，未擅自调整原判据。

## 交回同版候选

1. 专项负责人交付可定位的实现、用例、原触发反例、对照、同版通过日志和独立结论。说明最小产品差异、兼容边界、资源上限、平台覆盖及回退。任一缺失，保留对应问题原状态。
2. 授权接入后复核与整合分支的真实差异。上述问题涉及节点、受控目录、授权与历史路径，组合版本仍须验回放期间详情读取、断线、切换、撤权、重启、附件归属与单次发送。制品按新提交从干净源码构建，重新核对 Vue 嵌入、实际启动及正式构建与独立预览隔离。按 IVS-016 在全新根使用 Vue，验证同版重启、原身份读取及副本恢复。
3. 交 WP7 同版独立验收和两视角审查，按原编号复核及关闭。不得由开发者代签、用另一平台的模拟结果替代真机、或将已知失败改列发布项。核对[唯一入口条件](../frontend-refactor/overview.md#旧前端清退验收)并在唯一入口的同版提交上复验受影响路径。
