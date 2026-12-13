# Tests: 标准 ACP `url` 模式网页授权安全确认卡与未知反向请求只读诊断提示（#420 / D10b）

## 共用执行条件与真实边界

- 全部跨进程与单元验证均使用独立隔离的临时 `--data-dir`、`--log-dir`（禁用 ANSI）与独立工作区目录，绝不触碰用户真实配置、数据库或外部登录目录；Windows 下并行或隔离构建时配置隔离目标目录（如 `.target-wt`）并限制 `CARGO_BUILD_JOBS=2`，避免影响用户运行中的守护实例。
- 跨进程验收依托真实 `HeadlessHost`、`ControlPlaneApp`、`SessionActor`、`TranscriptStore`（维持基线 v6 零迁移）及纯净编译态 `mock_acp_harness` / `mock_codex_app_server` 子进程，核验真实 stdio JSON-RPC 线缆与 OS 进程回收（禁止仅以内存桩代替跨进程协议交互与零覆写校验）。
- 完整外部 OAuth URL（含 `code`/`state` 查询参数）仅作为测试注入哨兵验证全链路零泄漏，必须在日志、数据库、流广播、历史分页与前端传输结构中保持 `0` 出现次数。
- 本地运行证据目录按规范对应被忽略路径 `testing/runs/acp-url-elicitation-reverse-notice-420/`（本文档仅以反引号文本引用）。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/acp-driver/spec.md | 标准 ACP URL 模式网页授权协商校验与双轨未知反向请求观察上报 | 标准 ACP url 模式网页授权能力协商、严格 URL 白名单校验与危险协议失败关闭 | ACP-059 |
| specs/acp-driver/spec.md | 标准 ACP URL 模式网页授权协商校验与双轨未知反向请求观察上报 | 标准 ACP 与 Codex App Server（单会话与 Mux）未知反向请求 `-32601` 不阻塞并触发脱敏诊断观察 | ACP-059 |
| specs/client-protocol/spec.md | URL 模式网页授权契约、`elicitation_open_url` 指令与只读诊断提示卡片（46 变体） | ElicitationMode::Url、elicitation_open_url 与 DiagnosticNotice 往返编解码、全脱敏与 46 变体零漂移 | PROT-045 |
| specs/session-execution/spec.md | URL 模式网页授权仅限本机拥有者操作、完整 URL 仅驻留宿主内存与只读诊断卡片投射 | URL 模式授权仅限 LocalOwner 打开系统浏览器与完成确认，完整 URL 零落库零日志零外发 | SESS-039 |
| specs/session-execution/spec.md | URL 模式网页授权仅限本机拥有者操作、完整 URL 仅驻留宿主内存与只读诊断卡片投射 | 未知反向请求与拦截危险 URL 投射为只读 DiagnosticNotice 卡片且不污染 AttentionTracker | SESS-039 |
| specs/desktop-workbench/spec.md | 桌面工作台 URL 模式网页授权安全确认卡与未知反向请求只读诊断提示卡 | 本机 URL 网页授权确认交互、远程只读引导隔离与 DiagnosticNoticeCard 只读防 XSS 渲染 | WKBN-047 |

## Cases

### ACP-059 标准 ACP URL 模式协商校验与双轨（单会话/Mux）未知反向请求 `-32601` 观察上报

- 用例级别：L3/L4/L5（Windows/macOS/Linux）
- 操作步骤：在独立隔离工作区运行 `cargo test -p auriga-platform --locked browser::tests`、`cargo test -p auriga-harness-protocol --locked`（含 `acp_driver_integration` 与 `codex_app_server_mux`）及 `cargo test -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test elicitation_barrier_e2e --all-features --locked`：① **URL 白名单、`initialize` 能力声明隔离与启动参数纯洁性**：验证 `validate_external_auth_url` 对 `https://`、loopback `http://` 与全部危险/异常 URL 的放行与拦截；对比冷探测（`harness_config_update` + `harness_config_list`）与会话建连（`start_session`）的 `initialize` 载荷及常规回合线缆零覆写；② **合法 URL 授权流与危险 URL 失败关闭**：针对 `mock_acp_harness` 发送合法 `mode: "url"` 请求（含高危 OAuth 查询参数哨兵）分别回传确认与取消，并测试 `javascript:` / 非 loopback `http://` 请求的自动拒绝与 `BlockedExternalUrlAuth` 观察通知；③ **ACP 与 Codex（单会话及 `Mux` 并发多槽位）未知反向请求 `-32601` 观察**：注入含控制字符和原始载荷哨兵的未知方法 `ServerRequest`，校验 `-32601` 响应、清洗方法名回调、同回合与兄弟 `Mux` 槽位无阻塞零串台以及停机 PID 归零。
- 预期结果：① 仅会话连接 `initialize` 声明 `{"elicitation":{"form":{},"url":{}}}`，冷探测保持无 `elicitation.url`，启动参数纯洁且常规回合零模型/权限覆写；`validate_external_auth_url` 精确拦截危险 URL；② 合法 `mode: "url"` 回写标准 `accept`/`cancel`，完整敏感 URL 与查询哨兵在 `Debug` 及日志中出现次数为 `0`；非法 URL 自动返回 `cancel`（零递增待决计数）并精确触发 `BlockedExternalUrlAuth`；③ ACP 与 Codex（单会话及 `Mux` 多槽位）未知反向请求持续立即回写 `-32601`、零阻塞当前或并发槽位并触发脱敏 `UnsupportedReverseRequest` 回调，停机后全部受管进程彻底归零。

### PROT-045 `ElicitationMode::Url`、`elicitation_open_url` 与 `DiagnosticNotice` 往返编解码、全脱敏与 46 变体零漂移

- 用例级别：L1/L2/L3/L5
- 操作步骤：在**未设置** `AURIGA_UPDATE_TS_BINDINGS` 与 `AURIGA_UPDATE_JSON_SCHEMA` 环境变量下执行 `cargo test -p auriga-protocol --all-targets --all-features --locked` 与 `npm run check:web`：① 编解码 `ElicitationMode::Url`、`ElicitationUrlAuthWire`、`ElicitationOpenUrlParams`/`Result`、`ElicitationDecisionInput::UrlAuthCompleted`、`DiagnosticNoticePayload`/`DiagnosticNoticeKind`（含未知开放枚举兜底 `Unknown`、未定义裁决拒绝与省略新字段旧版 JSON 样本及 `wire_samples.json`）；② 注入高辨识展示与来源哨兵检查全字段 `Debug` 输出；③ 校验 `contract.ts`、`auriga-protocol.v1.schema.json`（46 变体闭合）及 `clients/tests/contract-types.test.ts` 正负向 TS 类型断言。
- 预期结果：① 全部新结构及第 46 个闭合指令 `elicitation_open_url` 无损往返，旧版兼容且未知闭合裁决拒收；② `Debug` 对敏感展示/来源/摘要全部掩码（零明文哨兵泄漏）；③ TS 与 JSON Schema 严格 46 变体零漂移且 `npm run check:web` 全绿退出码 `0`。

### SESS-039 URL 模式 `LocalOwnerOnly` 权鉴、宿主内存 URL 零落库与只读 `DiagnosticNotice` 全链路闭环

- 用例级别：L3/L4/L5
- 操作步骤：运行 `cargo test -p auriga-control-plane --locked`、`cargo test -p auriga-transcript-store --locked` 与 `cargo test -p auriga-node --test elicitation_barrier_e2e --all-features --locked`：① 分别以 `RemoteClient`、`LocalAdmin`、`RemoteNotifier`、`LocalOwner` 对 `ElicitationMode::Url` 待决卡片调用 `elicitation_open_url` 与 `elicitation_respond`（覆盖未装配端口兜底与装配受控 `ExternalBrowserPort` 桩场景）；② 全量扫描宿主落盘文本日志、`Debug`、`control.db`、`transcript.db`（兼查 Schema 版本维持基线 v6）、远程流事件与历史分页输出检索 OAuth 私密查询哨兵；③ 触发未知反向请求与拦截危险 URL 检查在线 `TimelineDelta`、`AttentionTracker` 待处理计数及重启后 `session_history_page` 回读，并核对 Tauri `capabilities/main.json` 权限未放宽。
- 预期结果：① 非 `LocalOwner`（`RemoteClient`、`LocalAdmin`、`RemoteNotifier`）调用 `elicitation_open_url` 或 `mode: "url"` 裁决一律返 `Unauthorized` 且不消费未决卡片；未装配浏览器端口 `LocalOwner` 返 `CapabilityUnsupported`，装配端口下仅 `LocalOwner` 打开浏览器推 `browserOpened: true` 并完成或取消卡片；② OAuth 私密查询哨兵在日志、数据库、流广播与历史分页中出现次数严格等于 `0`；③ 两类只读 `DiagnosticNotice` 零污染 `AttentionTracker` 提醒数，于 `transcript.db` 基线 v6 跨重启无损还原，权限白名单未放宽。

### WKBN-047 本机 `mode: "url"` 网页授权确认交互、远程只读引导隔离与 `DiagnosticNoticeCard` 防 XSS 渲染

- 用例级别：L2/L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：执行 `npm run check:web`（含 `tsc`、`eslint-plugin-solid`、`workspace-boundaries.test.mjs`、`security-boundaries.test.mjs`、Vitest 单元测试、Vite 构建与 Playwright `chromium` + `webkit` 双内核全量回归）：① 在 `clients/tests/unit/timeline-cards-and-density.test.ts`、`contract-client-timeline-recovery.test.ts`、`conversation-canvas.test.ts`、`timeline-helpers.test.ts` 中构造 `mode: "url"` 卡片与 `DiagnosticNotice`（含潜在 XSS 测试文本与超长密度门控样本），校验流/历史恢复投影、密度过滤、`url_auth` 分支判断及 `mock-transport` `local_owner` vs `remote_client` 权限行为；② 检查 `ElicitationCard.tsx` 本机与远程视图隔离逻辑以及 `DiagnosticNoticeCard.tsx` 纯声明式文本渲染与零 `innerHTML` 门禁。
- 预期结果：① 模型与 `mock-transport` 单测 100% 通过，`mode: "url"` 脱敏显示与本机/远程权鉴隔离准确无误；② 远程视图仅呈现本机只读操作引导且零交互按钮，`DiagnosticNoticeCard` 零 `innerHTML` 与零脚本执行风险；③ `npm run check:web` 全绿退出码 `0`（零控制台错误及零边界违规）。
