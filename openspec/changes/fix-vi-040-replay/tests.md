# Tests

## 共用执行条件与真实边界

- VIREP-001 至 008 均为本专项必验，主归属 `session-execution`。按同一干净受测提交独立执行，逐项保留命令、环境、退出码、实际命中、关键计数和限制。明细仅存本地 `testing/runs/fix-vi-040-replay/`。断言不符记 failed，未具备入口、零命中或仅部分覆盖记 not-run，均不放行。
- 只用合成数据、受控驱动、独立临时根及独占回环端口。Windows 在启动测试的同一 PowerShell 进程先执行 `. ./testing/ci/windows-owner.ps1`。离线锁定依赖，并行构建独享 `CARGO_TARGET_DIR`。结束或失败均解除测试屏障、关闭订阅与宿主、回收本次进程。禁止真实用户数据、外联和记录敏感正文。
- Rust 库测试在根目录运行 `cargo test --locked --offline -p auriga-node --lib --all-features <筛选词> -- --test-threads=1 --nocapture`。各筛选词单独执行或在完整套件按名逐项核实。002 至 006 的新增回归筛选 `vi040_`。用可控驱动、记录端和有超时的屏障控制顺序，跨接入层时经真实 Hello 与授权，按客户端实收的订阅标识逐帧核对。记录端独立于被测回放环，不能仅比较总数、内部发送结果或最终文本。
- 007、008 只核对本次路径依赖的既有客户端与宿主回归。区分进程内、本机测试桥、加密回环和浏览器替身。保留[整合用例](../archive/2026-12-26-integrate-vue-workbench/tests.md)的原生实窗及整体结论，不能用本专项替代。合入 VI-041 后另在组合版本复验回放中并发读取详情、断线、切换、撤权和单次发送。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/session-execution/spec.md | 时间线留存增量的完整交接与可观察终止 | 有效区间与代际切换 | VIREP-001、VIREP-002、VIREP-003、VIREP-004、VIREP-007、VIREP-008 |
| specs/session-execution/spec.md | 时间线留存增量的完整交接与可观察终止 | 确认缺口与关闭归属 | VIREP-002、VIREP-005、VIREP-006、VIREP-007、VIREP-008 |

## Cases

### VIREP-001 满环原例与写入受阻期间的断点续传

- 用例级别：L4/L5
- 操作步骤：筛选 `sess_005_full_ring`，只命中[原夹具](../../../testing/suites/session-execution/full_ring.rs)一项。核对干净基线隔离导出的同断言失败记录与受测提交。依次生成开始、513 个独立锚点和结束，取记录末 512 帧。同代用首个留存序号减一，跨代用相同位置。再筛选 `sess_005_`，核实 [SESS-005](../../../testing/suites/session-execution/tests.md) 的普通回放与 `sess_005_two_inputs_blocked_writer_live_cut_and_resume` 均执行。
- 预期结果：修前真实失败为同代 256、跨代 255。修后两组各 512 条，跨代首帧且仅一次 Reset，另计。逐条相等的字段含流标识、代际、事件号、锚点、合并模式和增量内容，coalesced 为假。阻塞真实写线程时同根双输入仍串行，20 条混合增量逐次亚秒到达，按第十条位置重连从第十一条补齐。同一代有效游标不重置。实时接续另核 003。

### VIREP-002 帧上限、字节淘汰与可续接下界

- 用例级别：L4/L5
- 操作步骤：构造空环（含已有非零水位的空环）和留存 255、256、257、511、512 帧各组。再用单帧可发且总量超过 2 MiB、不足 512 帧的增量触发字节淘汰。按已产生的帧顺序和环计费核算留存后缀。分别无游标、同代最新、留存中间、最早留存序号减一、再早一条（仅当可表示）和跨代订阅。随后发布一条可识别的新事件。
- 预期结果：无游标取全部留存，跨代先一次当前代 Reset 再取全部留存。同代只补严格晚于游标的部分，最早留存序号减一仍有效。空环下界为当前水位，零点无下溢。空环有效订阅与最新游标都可继续收新帧。再早一条仅收到当前代和订阅时当前水位的 StreamLagged，紧跟同标识 SubscriptionClosed(Lagged)，无增量或实时挂接。字节先触顶按实际淘汰后的下界判定。

### VIREP-003 回放中继续发布，主子同根与多订阅交接

- 用例级别：L5
- 操作步骤：在同一根交错生成主子增量，含重复锚点上的 Append、Replace。保留健康订阅，用无游标、同代最早有效和跨代位置分别订阅满环。通过限制出站许可暂停回放中段，确认尚未送完时再让同根发布不同锚点的实时事件，等待健康端收到后放行。经接入层比对实收序列，另用 `sess_011_single_actor_subagent_tree` 回归主子归属。
- 预期结果：健康端先行推进，执行体不等待慢端。每组只在跨代时先重置一次，随后原样交付全部 512 帧，再从分界水位之后接上实时。重复锚点的回放仍逐条保留。按 001 的字段及主子归属逐帧核验，无漏、重、乱序或串流。既有实时合并仅限协议允许的同锚积压。

### VIREP-004 回放或实时积压时换代

- 用例级别：L5
- 操作步骤：分别在旧代回放尚未交完、实时增量待发时限制输出。触发实际换代通知并发布新代首条增量，再恢复可写。区分换代前已经交给传输的帧和仍留在订阅端的待发内容。
- 预期结果：旧代待发回放和积压增量失效。新代先收到一次匹配的 StreamReset，再收到新代增量，旧代内容不回流、不跨代合并、不按裸序号去重，订阅可继续。

### VIREP-005 真实积压、健康读者隔离与运行取消

- 用例级别：L5
- 操作步骤：保持健康端读取，暂停另一路消费，使其独立实时队列占满 256 格，再发第 257 条。记录首次无法投递事件的代际和序号，继续发布以区分后续水位，恢复可写。对照接收者已关闭及接入层合并预算耗尽。执行 `sess_006_slow_stream_lagged_cancel_and_goodbye_broadcast`，核对 [SESS-006](../../../testing/suites/session-execution/tests.md) 的慢端实收、健康端取消运行和宿主停机。
- 预期结果：第 256 格仍可用，新增一条才导致该订阅降级。队满时实收 StreamLagged 的代际和水位精确对应引发缺口的事件，紧接一次同标识 SubscriptionClosed(Lagged)。合并超限也按相应触发帧通知，之后无该订阅增量。接收者已关闭只回收。健康端持续收到有序事件，取消受理、驱动中止、完整终态与快照清理可核对。可写的活跃连接收到 Goodbye(HostShutdown)。

### VIREP-006 关闭原因、取消等待与同名订阅复用

- 用例级别：L5
- 操作步骤：分别令正常源结束、删除会话、主动退订、撤销设备授权、宿主退出。对照可写连接与等待发送许可时取消。退订后用相同订阅标识重新订阅，控制旧任务完成通知晚到，再发送事件并退订新实例。核对任务退出和资源释放。另跑 `sess_008_device_revocation`、`sess_018_archive_hard_delete`、`sess_064_`。
- 预期结果：可写时源正常排空后关闭原因为 StreamEnded，删除为 SessionDeleted，主动退订为 Unsubscribed，各仅一次。撤权和停机分别收到连接级 Goodbye(DeviceRevoked) 和 Goodbye(HostShutdown)，无误报滞后。旧清理不影响新订阅或旁路连接，退订后无迟到交付。已断开的传输只核实停止、回收与无挂起，不能据此证明通知送达。

### VIREP-007 本机与加密回环客户端按已应用位置重连

- 用例级别：L6
- 操作步骤：用 `cargo test --locked --offline -p auriga-node --all-features --test mock_acp_harness --test mock_codex_app_server --no-run` 准备同版受控程序，各仅一份。在相同目标下执行 `cargo test --locked --offline -p auriga-node --all-features --test m5_remote_notifier_and_hpke dreg_012_real_clients_resume_only_applied_cursor_and_keep_unknown_result -- --test-threads=1 --nocapture`。真实客户端分别经本机进程内、已配对加密回环连接节点。令已收位置领先于已应用位置，在命令已受理且未回执时断开，再握手重连。对照切换节点或降权。
- 预期结果：命中一项且两路均执行。重连只恢复获授权的两项原订阅，新的摘要和未应用增量各自可核对，已退订项不恢复。原业务命令实际派发一次，重连重发零次，切换节点或降权不沿用旧授权。此项验证客户端恢复，满环数量按 001、003 核验。

### VIREP-008 Vue 共同边界、过期结果与实际整帧限制

- 用例级别：L5/L6
- 操作步骤：执行 `npm --prefix clients run test:unit -- vue-timeline.test.ts contract-client-timeline-recovery.test.ts`，以及 Rust 库测试 `tsref_010` 和 `cargo test --locked --offline -p auriga-node --all-features --test transcript_anti_bloat_host ivw_008_ordinary_cursor -- --test-threads=1`。按[宿主与浏览器指南](../../../testing/guides/transcript-store.md)构建正式 Vue，独占 4186 和 `target/verify`，串行执行 `playwright.host.config.ts` 的帧测试与 `playwright.host-vue.config.ts` 的 vue-edit、vue-history 双内核测试。测试桥替代桌面壳通信，实际节点、协议编解码、受控驱动与浏览器用例分列。
- 预期结果：IVW-008 已收 5、已应用 4 时从 4 补到目标 15，主子 3、4、7 页均按每批最多三页、共同边界 18 完整提交后续订，重复 18 无效，19 只应用一次。IVW-009 不完整或错误页不推进水位，超时、缺口、断开、停止、换代或撤权时旧结果不能覆盖新状态或触发重发。IVW-011 直连四项中，实时和回放最终封装 262143、262144 字节可达，262145 字节仅目标订阅收到准确滞后与关闭，转义标识按通知预算准入。旁路仍可用，驱动实收一次。Chromium、WebKit 分别核验主子详情、补齐、断连及换代。
