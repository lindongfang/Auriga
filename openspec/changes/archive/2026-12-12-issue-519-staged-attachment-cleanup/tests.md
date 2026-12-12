# Tests

## 共用执行条件与真实边界

在仓库根目录执行。每例使用隔离的临时工作区、数据目录和日志目录，客户端通过进程内连接接入，避免占用固定端口。结束、失败或取消时回收测试创建的受管进程树、文件句柄与临时资源。每个过滤名须命中有实际断言的测试。原始执行日志存入 `testing/runs/issue-519-staged-attachment-cleanup/`，在 `plan.md` 汇报精简结果。缺环境或入口的项目记 `not-run`。

集成用例使用实际宿主、驱动和文件系统，从受管 `mock_codex_app_server` 或 `mock_acp_harness` 子进程采集实收参数和标准流 JSON。替身通过屏障控制事件次序，测试期间无需联网或调用模型服务。Unix 系统打开文件通常仍允许删除目录项，占用分支使用受控删除错误验证，Windows 另用禁止共享删除的真实文件句柄核验。同一断言的替身与平台实测分别记录。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/acp-driver/spec.md | Codex 原生附件安全透传（image Data URL 与受控临时 localImage） | 小图 Data URL、大图受控临时 localImage 清理与主动载荷拦截 | ACP-037、STAGE-005、STAGE-006 |
| specs/acp-driver/spec.md | Codex 原生附件安全透传（image Data URL 与受控临时 localImage） | 正常终态、取消与连续回合的副本隔离 | STAGE-001、STAGE-002 |
| specs/acp-driver/spec.md | Codex 原生附件安全透传（image Data URL 与受控临时 localImage） | 会话退出、有界回收与宿主持锁启动清扫 | STAGE-003、STAGE-004 |

## Cases

### STAGE-001 默认宽限、到期清理和重复清理

- 用例级别：L3
- 操作步骤：运行 `cargo test -p auriga-host --locked --lib staged_attachment`。核对宿主默认装配向生产清理组件传入 30 秒。用缩短时钟或有明确检查点的短延迟安排两批副本，分别覆盖相同 Blob 的两个副本、空批次和重复提交同一副本。同步确认批次登记，在各自到期前和第一批到期后分别检查磁盘。读取工作区原件和永久 Blob 的内容作对照。
- 预期结果：默认值为 30 秒。截止前副本保持可读及只读，第一批到期后只移除第一批的副本，第二批到自己的截止点才清理。空批次结束无任务，重复清理缺失副本可正常完成。工作区原件、永久 Blob 内容和暂存公共父目录均保留。

### STAGE-002 生产回合终态、取消和迟到插话

- 用例级别：L5
- 操作步骤：在 `codex_app_server_interop` 中缩短清理窗口。通过宿主命令提交带超预算光栅图的回合 A 和 B，等 A 正常终结，再让 B 发送现有 `turn/interrupt` 并收到取消终态。使用不同的测试文件，逐次核对各自终态前、窗口内和到期后的 `localImage` 路径。经生产 `HarnessPort` 会话句柄等待 `prompt` 成功及 `TurnStarted`，对当前回合发送带附件的 `turn/steer`，立即放行成功回执。保持回合活跃并跨过一个缩时窗口后检查插话副本，再放行终态并检查其完整宽限。另开一组会话，由受管替身记录 A 的 `turn/steer` 请求并扣住成功回执，依次放行 A 终态、B 启动、A 的回执。控制 B 继续活跃，跨过 A 迟到批次的期限后再结束 B。再验证无后续活跃回合时迟到成功，以及 `turn/steer` 拒绝时对已创建副本的回收。
- 预期结果：普通和取消回合副本都从对应终态起经历完整宽限，继续读取文件有效，随后各自清理。当前回合即时成功的插话副本在整个活跃期保持可读，包括成功回执已超过一个缩时窗口的时点，终态后经过完整宽限才清理。`turn/steer` 线上保留 A 的 `expectedTurnId` 和 `localImage { path }`，绑定 A 的迟到副本单独等待宽限并在 B 仍活跃时清理。B 的文件持续可用至自身窗口结束。无后续回合时迟到副本同样有界回收，拒绝回执维持原错误语义且清理已创建副本，健康会话仍可继续。
- 在 A 的迟到插话用例中，B 活跃后重复发送同一线程中 A 的终态，再发送标记为不可重试的 A 回合错误通知。跨过一个缩时窗口后确认 B 继续活跃且暂存副本仍可读，待 B 收到自己的终态后再回收。
- 运行 `staged_attachment_steer_timeout_keeps_file_until_turn_finishes`。确认受管替身已实收带 `localImage` 的插话，扣住回执直到接口返回原有的 `InternalUnavailable`。保持回合活跃并跨过一个缩时窗口，副本仍可读。放行该回合终态后，副本经过完整宽限才回收。

### STAGE-003 停机、断连、文件占用与任务排空

- 用例级别：L5
- 操作步骤：在共享清理组件测试用屏障点名一项尚在等待和一项已经进入文件删除的任务，触发关闭，记录关闭前后任务登记、完成与删除调用。生产集成分别通过会话或宿主停机、受管 Codex 子进程断开触发同一收尾入口。保持默认 30 秒等待项尚未到期，并验证关闭同时到达的迟到回执或暂存请求。文件删除占用分别在重试窗口内释放和持续至重试预算耗尽，采集重试次数、退出耗时及残留路径，再释放持续占用并冷启动。确认会话停机时另一条健康共享会话仍可使用。
- 预期结果：关闭取消仍在等待的计时并等候已开始的清理，完整排空发生在 30 秒宽限到期前。关闭后任务登记和会话目录创建均停止，任务计数归零，释放屏障后的退出及持续占用情形均在固定重试与关闭预算内结束。短占用解除后目录回收，长占用仅保留受控残渣并在释放后由下一次持锁启动清扫。共享守护中的健康会话不受单会话停止影响，宿主停机后本例受管进程全部回收。
- Windows 上运行 `staged_attachment_shutdown_waits_for_inflight_rollback`。用拒绝共享删除的真实句柄阻塞构造失败后的同步回滚，在回滚持有会话目录锁时发起关闭。确认关闭等待回滚，释放句柄后回滚与关闭在预算内完成且暂存目录消失。

### STAGE-004 冷启动只清扫本实例受控孤儿

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-host --locked --test harness_governance_d1_d11_e2e d11_startup_orphan_sweep_and_multi_instance_isolation_e2e` 与 `cargo test -p auriga-host --locked --lib sweep_orphan_staged_attachments`。让实例 B 持有真实驱动发出的活跃 `localImage`，在实例 A 的 `runtime/staged-attachments/codex/` 与旧版 `runtime/codex-attachments/` 预置只读孤儿。用符号链接指向受控目录外的测试文件，并先确认链接创建成功以计入该断言。启动 A，核对 A、B、工作区原件、永久 Blob 和链接目标的磁盘内容。
- 预期结果：A 持 `host.lock` 启动后清除自身两个受控根目录内的孤儿。链接目标、工作区原件、A 和 B 的永久 Blob 以及 B 的活跃副本内容保持原样。平台不具备建立测试符号链接的能力时，该子项记 `not-run`。

### STAGE-005 附件归属、线缆形状与标准 ACP 直传

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-host --locked --test codex_app_server_interop acp_037_codex_attachments_inline_temp_local_image_and_guards_e2e` 和 `cargo test -p auriga-host --locked --test standard_acp_interop -- acp_025_4b_staged_attachments_tiering_active_payloads_and_budget_e2e acp_030_cross_session_attachment_guard_e2e`。核对 Codex 子进程实收的文本、小图和大图输入项，检查大图临时副本路径、唯一文件名、安全扩展名、只读权限和内容。对照跨会话、未转正、保留前缀及伪造图像的输入，确认下行记录和后续健康回合。标准 ACP 分别触发内联、资源链接和明确拒绝，核对 `session/prompt` 请求及数据目录。
- 预期结果：Codex 下行保持 `text`、`image` Data URL 和 `localImage { path }` 结构。大图只读副本和源内容逐字节相同，位于本实例受控暂存根目录，清理后原件和永久 Blob 内容仍一致。主动文本不以图像项下发，符合现有纯文本规则时按 `text` 传递。归属校验或保留前缀拒绝项无额外下行请求。标准 ACP 保持 `image`、`resource` 或 `resource_link` 的能力分级和归属限制，运行期间不产生回合暂存副本。
- 在同一批次先提交会产生暂存副本的已授权大图，随后放入越权附件使构造失败。确认上行保持现有拒绝语义，已暂存的副本全部回滚，子进程收到的回合请求数保持原样。

### STAGE-006 启动参数、常规回合零覆写与原生恢复

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-host --locked --test harness_governance_d1_d11_e2e -- d1_plugin_routing_declarative_acp_and_anti_injection_e2e d2_d3_empty_model_catalog_custom_model_passthrough_and_zero_override_e2e`、`cargo test -p auriga-host --locked --test codex_app_server_interop issue_426_codex_resume_observation_blind_approval_and_delayed_temp_cleanup_e2e` 和 `cargo test -p auriga-host --locked --test standard_acp_interop acp_resume_and_load_refresh_observed_without_loopback_override`。核对受管子进程实收参数和 JSON 请求顺序，含 Codex 原生 `thread/start`、`turn/start`、`thread/resume` 及标准 ACP `session/resume` 与回退到 `session/load` 后的第二轮提示。用替身回传不同的观测配置，以检查实际出站字段与提示内容。
- 预期结果：Codex 启动参数严格为 `app-server --stdio`，标准 ACP 仅用现有入口与显式配置的参数。常规建会话与回合的未改字段为 `null` 或省略。恢复沿用原线程或会话 ID，观测值没有回写到 `thread/resume`、随后 `turn/start` 或 ACP 恢复与提示请求。线上提示内容及结构化附件与既有契约一致，保持原生提示组装和缓存边界。

### ACP-037 原生附件安全透传

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-host --locked --test codex_app_server_interop acp_037_codex_attachments_inline_temp_local_image_and_guards_e2e`。在隔离数据目录收集 Codex 收到的文本、内联图片和暂存图片，随后断开会话。验证合法大图之后追加非法附件所触发的部分构造失败。
- 预期结果：出站保留 text、image Data URL 与 localImage { path }。合法 UTF-8 主动文本可作为文本处理。大图只读暂存在 runtime/staged-attachments/codex/，清理后永久附件和工作区原件仍逐字节一致。越权、未转正及内部标识在下行前拒绝，已经暂存的副本同步回滚，健康会话继续运行。
