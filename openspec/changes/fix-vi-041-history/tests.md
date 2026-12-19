# VI-041 保留正文按需读取验收

## 共用执行条件与真实边界

- HSEG-001 至 HSEG-007 均为本专项必验，归入 `session-transcript`。长期用例和整合用例仅复验下列受影响场景。三平台、原生窗口、实际负载及完整整合的覆盖另列，未运行的部分记 `not-run`。不得据专项结果关闭原问题。
- 独立验收与审查核对同一干净受测提交。记录基线、锁文件、工具与程序摘要、命令、配置、环境、命中数、退出码和清理结果。仅使用离线锁定依赖、合成正文与私有临时库，独享 `CARGO_TARGET_DIR`、临时目录和回环端口。Windows 在启动检查的同一 PowerShell 进程加载 `. ./testing/ci/windows-owner.ps1`。结束、失败或取消均回收本轮进程和临时资源。仅在 `testing/runs/fix-vi-041-history/` 留脱敏计数、错误类别和摘要，不保存帧、正文、凭据或浏览器跟踪。
- 宿主使用真实 Node、权限入口、协议和展示库。先运行 `cargo test --locked --offline -p auriga-node --all-features --test mock_acp_harness --test mock_codex_app_server --no-run`，在测试程序同目录核对同版两种受控驱动各一个。存储测试用 `cargo test --locked --offline -p auriga-transcript-store --all-features`。普通宿主回归用 `cargo test --locked --offline -p auriga-node --all-features --test transcript_anti_bloat_host -- --test-threads=1`。计量例须各自独占进程，按完整名单独显式执行，零命中、缺替身或编译失败均无验收效力。
- 逐段核验均从当前页、当前修订的 offset 0 开始。每次请求分别计量，含宿主交付前重验。Base64 解码后核对预期原始字节的对应区间，每段 1 至 65536 字节，解压合计至多 131072 字节。下一偏移等于本次起点加解码字节数，末段无下一偏移，拼接无重漏。列表、页各解压零字节。静止库中比对同一只读观察连接的数据库版本计数或等价提交证据、引用与对象写入计数，排除读取改库。读取不新增驱动调用。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/session-transcript/spec.md | 过程正文保留窗口即时可读 | 重开前后分段读取截断正文 | HSEG-001、HSEG-002、HSEG-004、HSEG-006、HSEG-007 |
| specs/session-transcript/spec.md | 过程正文保留窗口即时可读 | 过程正文修订和隔离 | HSEG-002、HSEG-003、HSEG-004、HSEG-005、HSEG-007 |
| specs/desktop-workbench/spec.md | 只读浏览过程条目的保留正文 | 展开已裁剪的过程正文 | HSEG-007 |

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/session-transcript/spec.md | 单条目落盘硬上限与首尾窗口截断防爆 | 重型过程条目单批及跨批滑动截断与核心对话免截断 | HSEG-001、HSEG-002、HSEG-006 |
| openspec/specs/session-transcript/spec.md | 结构化历史和只读引用 | 分段追加与独立读取预算 | HSEG-001、HSEG-002、HSEG-004、HSEG-006 |
| openspec/specs/session-transcript/spec.md | 结构化历史和只读引用 | 共享对象与失效引用 | HSEG-003、HSEG-005 |
| openspec/specs/client-protocol/spec.md | 一致轮内续读和授权详情 | 位置失效与详情限制 | HSEG-003、HSEG-007 |

## Cases

### HSEG-001 默认两批 Unknown 在当前连接读完

- 用例级别：L6
- 操作步骤：在固定基线 `86e8568f` 核对[原例](../../../crates/node/tests/transcript_anti_bloat_host/history_budget.rs)失败证据和测试源码，再对受测提交按相同断言运行 `cargo test --locked --offline -p auriga-node --all-features --test transcript_anti_bloat_host -- --ignored --exact barriers::history_matrix::budget::imb_025_unknown_before_reopen --test-threads=1 --nocapture`。同一锚点写入两批 `part-{seq}`、五万次“界🌱”、`尾-{seq}`，第二批 Append，各刷净。默认配置下保持原库及连接打开，查列表、历史页和直接快照，再向宿主逐段取详情。另用同样输入在正常关库重开后复核。
- 预期结果：原例两版各命中 1 项。基线在首段探测 131073 字节、`detail_received=false`、退出 101。修复后退出 0，单锚点终序 2、无写入缺口，页为 Message / Truncated。700022 字节来源保留头 104841、标识 40、尾 157260 字节，累计丢弃 437921 字节。详情各段 Complete 只表示保留的 262141 字节连续可读，符合共用预算。首次读成功不依赖重开，重开结果一致。

### HSEG-002 滑动窗口、正文标识字面量和替换

- 用例级别：L5/L6
- 操作步骤：将 Unknown 和普通 ToolCall 的 `text_delta` 分开测。覆盖单批超限、先未超限的分段前缀再追加越限、已截断后跨批连续追加、长短 Replace。让中文和四字节字符跨越段及头尾切点，覆盖 65535、65536、65537 字节和默认硬上限附近。在未经截断的原文以及保留头尾都放入与系统截断标识完全相同的字面量。逐次刷净并复查直接快照、实存分段、页和详情。用输入字节独立计算预期，不调用被测裁切函数，也不按标识拆正文。
- 预期结果：首次超限先扣标识长度，头预算取剩余字节的 40% 向下取整，尾用余量，切点向保留区内对齐 UTF-8。后续锁定实际头部，按剩余容量取最新合法尾部。每次累计损失等于自最近一次替换以来的原文字节减实际保留头尾字节。原文标识不引发截断也不改变锁定位置。短替换清零，长替换独立重算。保留值不超限，独立段按原字节连续覆盖、各自合法且不超过 64 KiB。预览不能代替详情，适用的 Message 详情按共用规则读完。

### HSEG-003 主子同键、修订失效和缺口

- 用例级别：L5/L6
- 操作步骤：主子域同键异锚写不同长正文，分别按页给出的子域和修订交叉取段。暂停在非零偏移，更新目标或无关锚点，核对旧修订、换代、错误子域、错误字段及撤销访问后再次取段。另注入真实写入缺口并查询。联跑 `tsref_001_detail_cross_node_stale_and_sliced` 和 `imb_019_tool_fields_revalidate_after_unlink_for_main_and_child`，区分适配器和协议返回。
- 预期结果：合法请求只返回指定归属的原始字节，无关更新不改变目标。修订变化后旧请求要求重读，协议层对应 `history_restart_required`，新修订从零开始。错配不能取得其他正文，无权拒读，失效引用不能继续读取。写入缺口在页和可返回的数据段明示，不能伪报 Complete。错误中无正文。

### HSEG-004 开库整理旧单块和回退读取

- 用例级别：L5
- 操作步骤：使用固定基线或独立构造的合成库，覆盖未分段 `tz-*`、已有 `tz-seg-*`、无新增私有信息的旧截断行。旧单块覆盖 65536、65537、131072、131073 字节及默认截断窗口，另设长度、摘要或文件损坏对照。用候选程序打开，先核查整理后的引用与分段，再逐段取详情。核对后续 Append、Replace 及再重开。联跑 `append_to_legacy_truncated_item_after_reopen`。在已关闭的新写库隔离副本用基线读者核对保留正文和损失。
- 预期结果：超过 65536 字节的合法旧单块在开库时即整理为各自不超过 64 KiB 的独立段。等限对照与已有合格段无需重写。正常样本保留内容、损失、归属和序号，首次读取与再次重开均符合共用预算，追加不会丢前缀，未引用旧件按原规则清理。损坏不能以预览续写或伪报成功，原引用受保护，其余正常行仍可读。基线能读取新写段。数据库版本和表结构不变，不在读取时转段。

### HSEG-005 共享段释放和失败回滚

- 用例级别：L5/L6
- 操作步骤：核实普通宿主回归中 `barriers::history_matrix::fork::imb_026_forked_running_child_retains_shared_objects` 命中。另让同根不同锚点、分叉两侧和运行中子域共享长正文段，含另一条目的非末段。依次替换、两次冷折叠、解除引用，核对 `history_segments`、`session_blob_refs`、对象表及磁盘。另在新段已写、事务尚未提交时注入失败，查旧锚点、序号、段、引用与临时文件，重开复核。对照缺失或损坏分段后追加。
- 预期结果：只移除对应正文的无效段，保留其他锚点、子域和分叉的有效共享段，仍能逐字节读取。二次折叠无重复回收，最后引用解除后拒读，正常回收或按既有待回收记录重试。附件、图像和差异等非目标引用不受误删。事务失败不发布半成品，旧数据不丢失，失败产生的新件不残留，写入缺口按合同保留。

### HSEG-006 独立字段和长文写入预算

- 用例级别：L5/L6
- 操作步骤：用 HSEG-001 的命令将末级用例名换为 `imb_025_per_field_writes_list_page_and_detail`，核对普通消息、公开推理、审批、差异、独立工具输入输出。联跑展示库 TRNS-013 至 016 和 TRNS-020。按[展示历史验收](../../../testing/guides/transcript-store.md)的 TRNS-038 合成组，在无其他高负载任务时不设置 `AURIGA_TRANSCRIPT_SAMPLE`，运行 `cargo test --release --locked --offline -p auriga-node --features transcript-performance --test transcript_anti_bloat_host -- --ignored --exact trns_038_profile --test-threads=1 --nocapture`。
- 预期结果：两个独占例各命中 1 项。五种完整字段各还原 1114112 字节，工具输入输出按各自损失区间和状态逐段核对，仍为 Truncated。核心对话和公开推理不受过程截断，安全媒体去重、损坏降级和冷折叠豁免不退化。五轮共十个新库，每轮 16 MiB 对象写量不超过 8 MiB 的 2.5 倍，封存段无重写，首屏页零解压，详情符合预算，宿主首屏序列化不超过 200 ms。记录每轮物理写量及峰值，单列实际样本、界面绘制和进程工作集的覆盖情况。

### HSEG-007 Vue 只读展开保留正文、请求归属与取消

- 用例级别：L5/L6
- 操作步骤：按[展示历史验收](../../../testing/guides/transcript-store.md)准备正式与预览构建、Chromium 和 WebKit。运行 `npm --prefix clients run test:unit -- vue-history-detail.test.ts` 和 `npm --prefix clients run test:e2e -- vue-history-detail.spec.ts --workers=1 --retries=0`，独占 4175 至 4177。再独占 4186 和 `target/verify`，在 `clients` 下运行 `node node_modules/@playwright/test/cli.js test --config playwright.host-vue.config.ts vue-history.spec.mjs --workers=1 --retries=0`。核对 IVW-006、007、011 的详情路径、主子两套 2 MiB 正文、取消重试、切换、迟到成功与拒绝。在两个内核另用 HSEG-001 的 Unknown 和普通 ToolCall 的 Message / Truncated 页样本，检查展开前、手动续读和完整展开后的裁剪提示、丢弃量、实际请求和渲染字节。注入非 Complete、空段、错误偏移及总长不符。对照其他字段、缺口、失权和失效修订，并尝试复制、编辑和回填。
- 预期结果：普通可读字段只在显式操作后请求，每段复核节点、连接、根、代际、子域、条目、锚点、字段与修订，线上不增锚点。实际渲染可分段回看，取消不再续发，迟到段与失败不串会话，旧修订不污染新内容。内存宿主与真实 Node 结果分列，后者仅用桥替代桌面壳、用受控驱动准备数据。被裁剪的过程 Message 在原连接可只读展开，全程保留裁剪提示和丢弃量。只接受连续的 Complete 段，实际浏览内容与保留窗口逐字节一致，不得把保留部分当成完整原文复制、编辑或回填。非法段不得进入正文、推进进度或标为完成，其他字段的损失状态和拒绝规则不变。普通可读字段通过不能抵消裁剪项失败。
