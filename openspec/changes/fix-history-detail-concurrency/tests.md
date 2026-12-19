# Tests

## 共用执行条件与真实边界

- HDC-001 至 HDC-008 均为 Windows 本地专项必验，主归属 `client-protocol`。以 `2630944fe4f3ce6c429d52af87b42ebc6e731078` 为修前基线。核对受测提交、干净状态、锁文件、测试接线差异、实际测试程序及输入摘要。所有用例记录命中数、断言、退出码和清理情况。仅编译、零命中、跳过或仅完成部分步骤均不得通过。每条失败保留首次原始输出，条件无变化时不反复重跑。
- 使用独占的临时根、`CARGO_TARGET_DIR`、数据库、受控驱动与本机端口。设好 TEMP、TMP 后在启动测试的 PowerShell 进程加载 `. ./testing/ci/windows-owner.ps1`，核对新目录所有者。只用离线锁定依赖和合成正文。保留脱敏日志至 `testing/runs/fix-history-detail-concurrency/`，不记录敏感正文、密钥或凭据。结束、取消或失败时回收本轮进程、连接、订阅、测试数据及临时副本，保留可复核的接线差异。
- 后端 L5 使用真实展示库、只读视图和宿主适配器，受控同步点只决定提交顺序。L6 经过真实 Node、准入、协议和展示库，驱动为受控替身。先运行 `cargo test --locked --offline -p auriga-node --all-features --test mock_acp_harness --test mock_codex_app_server --no-run`，确认同版两种替身在测试程序旁各一份。联合用例自带受控驱动。历史读取不应引起新回合。
- 下文宿主命令为 `cargo test --locked --offline -p auriga-node --all-features --test transcript_anti_bloat_host`。显式执行忽略例时，各进程单独追加 `-- --exact <完整名称> --ignored --test-threads=1 --nocapture`，每次必须命中 1 项。预算模块前缀为 `barriers::history_matrix::budget::`。HDC-002 至 HDC-004 的新增自动化在实际所在包和测试目标按 `hdc_` 筛选，以 `-- --list` 核实名单，单线程独占运行，忽略例另按完整名执行。
- 按交接材料 `vi040-check-2630944f` 中的 `sha256.txt` 校验使用的夹具和日志，核对 `versions.json`。原件只读。每种夹具分别追加在独立干净导出的 `crates/node/tests/transcript_anti_bloat_host/history_budget.rs` 末尾，先查重名。两个联合夹具定义同名模块，不能同时接线。原件缺失时依据下列步骤重建并记录差异。旧日志只作诊断对照。
- 每条详情使用页给出的当前修订，从偏移 0 起读，后续用实际返回的下一偏移。Base64 解码后逐字节对照独立输入或预期窗口。单段 1 至 65536 字节，下一偏移等于本段起点加实返长度，末段无下一偏移。按字节拼接后核对 UTF-8、总长及状态。计量时每请求含交付重验解压合计至多 131072 字节，避免把并发写端解压计入读端。
- 记录专项以外的工程检查及环境限制。HDC-008 的必验范围为实际单测，另行记录双内核工程检查。上述专项不签署整合、跨平台、真实设备、原生桌面、外部真实驱动、在线审计或发布验收，不涵盖满队列撤权告别帧必达。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/client-protocol/spec.md | 无关写入期间的授权详情续读 | 同代无关事件提交 | HDC-001、HDC-002、HDC-005、HDC-006、HDC-007 |
| specs/client-protocol/spec.md | 无关写入期间的授权详情续读 | 详情依据变化或失效 | HDC-003、HDC-004、HDC-005、HDC-006、HDC-008 |

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/client-protocol/spec.md | 一致轮内续读和授权详情 | 双方向分片与并发修改 | HDC-006 |
| openspec/specs/client-protocol/spec.md | 一致轮内续读和授权详情 | 位置失效与详情限制 | HDC-002、HDC-003、HDC-004、HDC-005、HDC-006、HDC-008 |
| openspec/specs/session-transcript/spec.md | 结构化历史和只读引用 | 分段追加与独立读取预算 | HDC-002、HDC-005、HDC-007 |
| openspec/specs/session-transcript/spec.md | 结构化历史和只读引用 | 共享对象与失效引用 | HDC-003、HDC-006 |

## Cases

### HDC-001 不带回放的无关写入探针

- 用例级别：L5
- 操作步骤：分别在基线和受测导出接入 `boundary-probe.rs`。交叉设置 `A40_DETAIL_KIND=assistant`、`unknown` 与 `A40_DETAIL_ORDER=sequential`、`overlap`。每组显式运行预算模块的 `unrelated_append_during_detail`。先保存 131073 字节，在首段实际返回的 65536 处读第二段，顺序或屏障并发地向另一锚点写 1 字节。逐轮刷净后独立核对水位、代际、缺口、目标修订、引用和字节。
- 预期结果：每组命中 1 项、24 次试验及 25 次稳定核对。第二段 65536 字节，下一位置 131072。记录基线各组实际重读数，不以偶发次数或外层取样定位失败。受测版四组重读均为零，目标和独立核对均一致。确定性修前失败另见 HDC-002。

### HDC-002 读取与交付重验分别跨过无关提交

- 用例级别：L5/L6
- 操作步骤：在两次独立操作中分别进入 `detail` 和 `validate_delivery`。后者先取得合法候选响应。只在指定阶段首次读段后、打开复验快照前暂停。向同根同代另一锚点提交并刷净，确认水位已增且无缺口再释放。分开记录两阶段命中数与前后边界，限时等待。至少用 HDC-001 的普通助手非零偏移在两阶段分别锁定基线失败，修后执行同断言。联用 HDC-005、HDC-007 核对主子同源键异锚、普通助手全文及两类截断正文。计量一次实际跨提交的完整读取和交付。
- 预期结果：两阶段分别确实跨过提交，写入能在读者暂停时完成。基线同目标因根水位变化各自返回 Restart，测试失败并留证。受测版请求的节点、连接、根、代际、子域、锚点、条目键、字段、修订、偏移及引用仍有效，字节、下一偏移与状态均等于稳定结果，交付成功且满足共用预算。无无限重读、整篇解压、全库扫描或写端全程等待。仅在两次请求之间提交不能证明本例。

### HDC-003 目标变化、引用撤下及错配

- 用例级别：L5/L6
- 操作步骤：沿用 HDC-002 的两个阶段，改为向目标追加或替换，使受查段字节仍相同而修订已变。分别验证旧修订和新修订。另测目标删除，并在根水位不变时折叠目标或解除段引用。用缺件或失效引用作负例，用其他仍有效的共享引用作对照。单独改错根、代际、子域、条目键、修订中的锚点、字段和偏移，覆盖跨节点旧位置、超出正文的偏移及非法位置形状。另在交付前更改候选数据、下一位置或状态，逐一核对。
- 预期结果：两个阶段均拒绝已变修订，即便请求段的字节一致。已删除、回收或缺件的旧目标不可继续读，其他合法引用仍可读。新修订按新页从零读。形状非法返回 `invalid_request / history_position_invalid`，已失效的详情或不一致候选须重读，适配器为 Restart，协议为 `internal_unavailable / history_restart_required`。错配不得读出其他正文，拒绝结果不泄露旧段。

### HDC-004 真实缺口、边界倒退与连接失效

- 用例级别：L5/L6
- 操作步骤：在读取或交付重验中改变代际、使快照消失、失去连接所有者或引入写入缺口。另用只读快照对或等价边界判断测试覆盖水位倒退、缺口前后不变且水位推进、同水位稳定缺口。联跑 HDC-005 的真实写入失败与 HDC-006 的同键等待者。原请求停在交付前时让同键请求等待，分别取消一个等待者、撤销测试设备授权，并复查原请求、其他等待者及同键重试。
- 预期结果：换代、丢快照、水位倒退、缺口变化及带缺口的水位推进均不得交付旧段。稳定缺口的有效段为 WriteGap，页明示缺口。失去所有者为 Denied，失权在协议层为 `unauthorized`，无正文。取消者不应用迟到结果，有权的其余请求仍可完成。撤权后等待者及重试不能凭已完成候选取回内容。

### HDC-005 多字段预算、主子修订与保留窗口

- 用例级别：L5/L6
- 操作步骤：在预算模块逐个显式运行 `imb_025_per_field_writes_list_page_and_detail`、`imb_025_unknown_before_reopen`、`hseg_002_003_scoped_message_updates`。运行 `cargo test --locked --offline -p auriga-transcript-store --all-features --test anti_bloat_foundation -- --test-threads=1`，核实 HSEG-002 字面量和分段边界、TRNS-013 至 016。按各字段核对 IMB-025、HSEG-002/003 的原始字节、替换及滑动窗口、重复标识、错误子域和字段、换代与注入写失败。
- 预期结果：三个忽略例各命中 1 项。列表与页不解压正文。完整消息、公开推理、审批和差异完整还原，工具输入与输出各自标明 Truncated 及损失区间。Unknown 两批输入 700022 字节，保留头 104841、标识 40、尾 157260 字节，丢弃 437921 字节。重开前后页均标明截断，Complete 段只代表保留的 262141 字节可连续读完。主子同键不串读，旧修订失效，更新其他锚点不改变原目标。预算、缺口、损坏降级和只读断言通过。

### HDC-006 续页固定边界、同键重验与跨节点隔离

- 用例级别：L5/L6
- 操作步骤：宿主命令追加 `-- --test-threads=1`，核实 `tsref_001_detail_cross_node_stale_and_sliced`、`tsref_002_active_views_reject_mismatches_and_release_completed_slots`、`tsref_003_ten_thousand_per_scope_and_bound_snapshot`、`barriers::tsref_002_waiters_and_same_key_retry`、`barriers::imb_019_tool_fields_revalidate_after_unlink_for_main_and_child`、`barriers::history_matrix::fork::hseg_005_shared_segments_survive_compaction`。执行 `cargo test --locked --offline -p auriga-protocol`，核对 TSREF-001 位置与契约测试。IMB-019 本次只回归上述自动化所覆盖的路径。
- 预期结果：主子各 10000 项，分别倒序和正序取页、页内正序，期间追加和替换不改变原 20000 边界，无重复或漏项。错连接、方向、根、过期组和换代不得复用位置。跨节点及过期详情拒读。工具字段解除引用后同键及下一偏移均要求重读，共享段不误删。并发等待、重试、撤权及取消符合 HDC-004，协议契约检查通过。

### HDC-007 满环中两端读主子详情并接续实时事件

- 用例级别：L6
- 操作步骤：在受测提交的两个导出分别接入 `joint-scopes.rs` 与 `diagnostic-controlled.rs`，各自显式运行预算模块的 `joint_4041::full_replay_two_scopes_and_resume`。两者均分别设置 `A40_REVIEW_CASE=control`、`truncate`。后者设置 `A40_REVIEW_REPLAY=yes`，分别跑 `A40_REVIEW_SYNC=overlap` 与 `settled`。在第 217 帧暂停，同根同代两端分别读主域和子域，双方首段后插入 4 个实时事件。交叠组不等待落库稳定，保留实际读写交叠证据。若外层采样未命中，以另加受控同步的同场景接线补证，记录差异。随后收齐余帧，模拟收 6 帧仅应用 5 帧即断开，从已应用位置重新订阅。
- 预期结果：两种原夹具分别 2 组和 4 组，每组命中 1 项。稳定组只作对照。主子源键相同、锚点不同，普通助手各 672096 字节全文。主域 ToolCall、子域 Unknown 各保留头 104839、标识 40、尾 157262 字节，`rawBytes=262141`，丢弃 409995 字节。各段与原始输入相应位置逐字节一致。健康端与回放端逐帧核对 512 + 4，顺序、内容、合并模式和流标识一致，无漏帧、重复或错误重置。重连从未应用的第 6 帧开始，终态前收齐 8 帧，再收到终态，业务派发仅一次，退订和停机完成。

### HDC-008 Vue 的无效引用、取消和详情重试

- 用例级别：L5
- 操作步骤：使用锁定的客户端依赖运行 `npm --prefix clients run test:unit -- vue-history-detail.test.ts vue-history-chain.test.ts vue-timeline.test.ts contract-client-timeline-recovery.test.ts`。检查详情拒绝旧引用、跨锚点、无权、错段、取消、迟到回复和重试，以及历史位置失效。另作双内核工程检查时，按 Vue 指南用 `npm run build:web` 和 `npm --prefix clients run build:preview` 分别构建正式与预览，确认 4175 至 4177 空闲后运行 `npm --prefix clients run test:e2e -- vue-history-detail.spec.ts --workers=1 --retries=0`。真实 Node 测试桥另独占 4186 和 `target/verify`，在 clients 目录运行 `node node_modules/@playwright/test/cli.js test --config playwright.host-vue.config.ts vue-history.spec.mjs --workers=1 --retries=0`。
- 预期结果：四个单测文件实际命中。错段或取消不推进位置，迟到回复不覆盖当前内容，无权或无效引用不泄露正文，正常重试从首个未成功位置继续。双内核结果按 Chromium、WebKit 及受控页面、真实宿主桥分列。受控页 HSEG-007 的详情重读错误清空已显示段与待显示段，显式重试从零开始，普通传输错误保留有效进度。IVW-007 的无关锚点不打断读取，目标追加或替换使旧段失效。宿主桥核实主子 2 MiB 正文、取消重试和迟到成功或拒绝。不得用分页单测代替浏览器中的详情窗口断言。
