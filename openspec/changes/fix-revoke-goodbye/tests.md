# Tests

## 共用执行条件与真实边界

- RVGB-001 至 RVGB-007 均必验，主归属 `device-trust`。在同一干净受测提交执行，记录环境、版本、筛选、命中数、退出码、断言和限制，日志存于本地 `testing/runs/fix-revoke-goodbye/accept/`。缺入口、零命中或只覆盖部分条件记 not-run，断言失败记 failed，均不得放行。原始诊断单列，不能替代正式判定。
- 仅使用独占临时根、`CARGO_TARGET_DIR`、受控驱动、临时数据库、合成设备和动态回环端口。Windows 在启动命令的 PowerShell 进程先设置专属 `TEMP` 和 `TMP`，执行 `. ./testing/ci/windows-owner.ps1` 并确认通过。成功或失败均解开测试屏障，关闭测试宿主、连接及本次启动的进程。日志只记代际、计数、顺序、原因及耗时，不输出断言令牌、密钥或业务正文。
- 在根目录运行 `cargo test --locked --offline -p auriga-node --all-features --lib <筛选词> -- --test-threads=1 --nocapture`。各词分别执行，或在完整测试输出按名核对。新增库测筛选 `rvgb_`。集成测试用 `--test <目标>` 替换 `--lib`。每个目标目录先运行 `cargo test --locked --offline -p auriga-node --all-features --test mock_acp_harness --test mock_codex_app_server --no-run`，确认各有一份同版替身。使用真实节点和协议，替身只模拟驱动，受控传输的范围见 004。
- 以旧授权复核已失效为准，另记发起撤销、通知、最后一次发送前复核、客户端实际收帧及注销。用带超时的同步点控制顺序。已经交给传输的帧可完成，仍在队列内的帧不得为告别而排空。服务端候选数和入队数不能证明客户端收件。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/device-trust/spec.md | 远程授权失效时的终止投递与回收 | 发送队列饱和但传输仍可写 | RVGB-001、RVGB-002、RVGB-003、RVGB-005、RVGB-007 |
| specs/device-trust/spec.md | 远程授权失效时的终止投递与回收 | 传输阻塞、断开与并发清理 | RVGB-002、RVGB-003、RVGB-004、RVGB-005、RVGB-006、RVGB-007 |

## Cases

### RVGB-001 同一摘要在剩一格和零格时撤销

- 用例级别：L5
- 操作步骤：核对 `2630944f` 独立导出中的原始失败记录。按交接清单 `sha256.txt` 核对 `notice-probe.rs`、`notice-head.log`、`notice-prior.log`。原探针追加到导出副本 `crates/node/src/tests/m2_tests/mod.rs`，库测用 `-- --exact m2_tests::review_revoke_queue_control --test-threads=1 --nocapture` 精确命中一项。正式用例走实际远程预认证入口和终止接口，沿用 SESS-008 的设备配对及所有者撤销。接收 Welcome 后只订阅 SessionsSummary。发送容量依次为 2、1，暂停消费，核实一个摘要已入队且读端保持连接，再撤销并复核旧授权。恢复写端读取至关闭。
- 预期结果：原裸通道两组均注销，剩一格有告别，满队列无告别。原探针对摘要先到的要求仅供对照。正式用例在失效后无须取走摘要即可取得唯一 DeviceRevoked 终止原因，两组均停止业务、旧授权立即失效，连接及订阅释放。用 005 单独证明网络实收。

### RVGB-002 多路失效、待发回执和旧代隔离

- 用例级别：L5
- 操作步骤：分别覆盖注册表监听、连接自身监听和 `sweep_revoked_connections` 兜底。对照重复通知，同一设备分别撤销及重配对，保留本机所有者和新代对照。令旧连接有待交付命令结果，在取消时保留可写位置，检查失效分支是否冲刷回执。用旧授权请求业务并检查派发计数。补跑 `sess_008_device_revocation`、`trst_004_watch_paired_devices`、`ivl_001_` 和 `issue_532_backpressure`。
- 预期结果：旧代只终止一次，撤销为 DeviceRevoked，重配对为 RepairingInvalidated。旧授权拒绝且无新增派发，取消后不冲刷结果，迟到通知不能终止新代。失效连接的双向通道关闭，最后一条连接注销才释放对应临时租约。所有者仍可读，新代授权有效。握手登记复核、观察摘要等待和重复通知均无挂起。

### RVGB-003 撤销与停机在终止发送前后交错

- 用例级别：L5
- 操作步骤：分别控制旧授权先失效、先进入停机但终止发送前才失效、停机终止帧已开始写入后才失效。覆盖失效广播尚未调度而普通业务帧已可选的窗口。以发送前复核、首次开始终止写入及对端收帧区分顺序，包含有空位和普通队列已满的情形。
- 预期结果：终止写入前已失效时，跳过未交付的业务帧，可写端只收到一次 DeviceRevoked。已开始发送 HostShutdown 时不得替换或补发。终止后无业务帧或订阅积压提示。未失效的停机对照仍使用 HostShutdown，重复通知不延长停机期限。

### RVGB-004 停读、半帧与已断开连接

- 用例级别：L5
- 操作步骤：用生产 WebSocket 帧泵和可控传输阻塞写入，记录写入进度及关闭时刻。覆盖上行交接受阻、业务帧在途、Ping 或 Pong 写入、Goodbye 和 Close 等待。分别在期限内恢复、持续停读或关闭对端。撤销同时让健康连接继续工作。永久停读组在任务退出前不释放阻塞，核对注销、订阅取消、写端退出和停机完成。
- 预期结果：恢复可写时在途帧至多完成一次，随后仅一次正确告别并关闭。失效唤醒可打断上行等待。收尾沿用同一最多 500 ms 的期限，关闭应答最多 150 ms 且计入总额，按阶段记录剩余预算和调度偏差。写失败或到期不再发起写入，半帧连接不复用。撤权、注销与健康端不依赖慢端恢复。不可传输组只判定有界回收，不报送达。

### RVGB-005 真实节点满环回放期间撤权

- 用例级别：L6
- 操作步骤：在受测提交的隔离导出中按 `sha256.txt` 核对 `remote-revoke-diagnostic.rs`、`remote-natural.log` 和 `remote-writable.log`，在 `crates/node/tests/m5_probe_and_cross_client_e2e.rs` 的 `assert_eq!(mobile.push_target_configured, Some(false))` 后插入诊断段。两组单独编译，分别设置 `A40_REVIEW_PACE=natural`、`A40_REVIEW_PACE=writable`，仅后者将该测试改为四工作线程的 Tokio 运行时，暂停第 3 个候选。执行 `cargo test --locked --offline -p auriga-node --all-features --test m5_probe_and_cross_client_e2e -- --exact daem_029_three_party_concurrent_approval_lag_fail_cascade_and_zero_leak --test-threads=1 --nocapture`。临时设备经本机 TLS 加密的 WebSocket 订阅 512 帧，客户端实收第一帧即由本机所有者撤销，持续读到传输关闭。分别记录取消时队列容量、实际增量和告别数、关闭方式与清理事件。
- 预期结果：每组命中一项，实收增量的订阅、流、代际与序号连续匹配。两组各实收一次 Goodbye(DeviceRevoked) 再关闭，告别后无业务帧，未误报 StreamLagged 或 SubscriptionClosed。注册表从 2 到 1 且所有者仍能读取同代摘要。生产普通队列仍有 64 格。自然组以实际余量记录，不假定必满或固定实收数量，若未采到满队列，须用 001 的可控容量对照证明满载分支。测试观察器的额外调度断言与产品结论分列。

### RVGB-006 回放、真实积压和订阅结束

- 用例级别：L5
- 操作步骤：运行 `sess_005_`、`sess_006_`、`sess_011_single_actor`、`vi040_`、`sess_018_archive_hard_delete`、`sess_064_`。逐项核对 [SESS-005、006](../../../testing/suites/session-execution/tests.md) 和 [VIREP-003 至 006](../fix-vi-040-replay/tests.md) 的满环交接、换代、慢端、退订与同名复用、源结束、删除和迟到任务。撤权回归另见 002。
- 预期结果：同代及跨代均完整收到 512 帧，跨代先重置一次。独立实时邮箱第 256 格可用，第 257 帧导致首次缺口，只对慢端先报准确的 StreamLagged 再关闭该订阅。健康端继续推进。退订、源结束和删除分别只报告 Unsubscribed、StreamEnded 和 SessionDeleted。旧任务不干扰同名新订阅，运行取消、停机与资源释放无挂起。

### RVGB-007 网关、按已应用位置恢复和停机回归

- 用例级别：L6
- 操作步骤：回到未插桩的受测提交，重跑 005 中的 DAEM-029 原例。用 `--test m5_remote_notifier_and_hpke` 筛选 `dreg_012_real_clients_resume_only_applied_cursor_and_keep_unknown_result`，核对 [VIREP-007](../fix-vi-040-replay/tests.md)。运行库测 `rmtg_002_to_005`，在 `--test m4_remote_gateway_and_tls` 分别筛选 `rmtg_002_`、`rmtg_004_` 和 `daem_018_`，在 `--test headless_session_loop` 筛选 `hintg_015_shutdown_orders` 与 `hintg_015_slow_local_queue`。
- 预期结果：DAEM-029 和客户端恢复各一项，前者回放 512 帧后接续 3 帧实时，后者本机和加密回环均从已应用位置补齐，只恢复仍获授权的订阅，原命令实际派发一次、自动重发零次。网关单次 Hello、心跳超时、设备撤销及正常停机各自保留对应结果，停机后释放端口。慢本机连接不阻塞撤权和重配对，正常停机按原顺序交付已入队帧与唯一告别。
