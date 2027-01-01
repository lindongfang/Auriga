# Interrogate 对抗性审查与架构闭环验证记录

日期为 2027-01-01。
结论：`PARTIAL`（首轮 3 路对抗审查 16 项 Findings（F1–F16）与二次独立交叉复核 [interrogate-recheck-2027-01-01.md](interrogate-recheck-2027-01-01.md) 检出的 7 项验收障碍（R1–R7）均已完成架构修正与全仓文档闭环，`npm run verify`、二次复核契约复检与全仓本地链接校验 `PASS`；涉及真实 Rust/Node/Tauri 代码实现的动态回归测试留待阶段 1 垂直切片执行）。

## 任务等级与审查范围

本任务按 L3 处理。在 3 个隔离 Git worktree 中并行启动 3 路对抗性审查子代理（Harness Protocol Adversary、Auth Transport Adversary、Storage Recovery Adversary），对三阶段产品需求（`docs/requirements/000`–`003`）、ADR（`docs/decisions/001`、`003`、`004`）及权威架构文档（`docs/architecture/`）进行真机探针与原型攻防（零付费 LLM API 推理调用），随后由主控独立重跑全部 19 条候选发现的复现命令，按共享根因合并 3 组、剔除 1 项未打破意图的子项，最终确认 **16 条有效 Findings（F1–F16）** 并逐条完成架构修正落盘。

## F1–F16 核验与闭环总表

| ID | 发现摘要 | 核验状态 | 最终架构与文档闭环方案 |
| --- | --- | --- | --- |
| F1 | Codex 单 `app-server` 复用多 thread 与排他 `active writer` 锁及 Win32 Job Object 强杀互斥；空会话首轮前无 rollout | VERIFIED & RESOLVED | 对齐官方架构：AF_UNIX WebSocket 直连本机唯一共享 `codex app-server daemon`（实测 18.7–92.5 MB 私有内存，实现终端实时双端无感同步）；不纳入 Auriga `KILL_ON_JOB_CLOSE` Job Object，单会话中止走原生 `turn/interrupt`；空会话首轮前维持草稿态 |
| F2 | Pi `get_entries` 只读内存致静默分叉、无列举 RPC、`switch_session` 劫持 `cwd`、Worktree 删除后报 `MissingSessionCwdError` | VERIFIED & RESOLVED（二次复核补强 R1–R3、R5） | 改为全机唯一共享 `auriga-pi-host`（基于 Pi 官方 SDK，实测 5 并发会话仅多 ~1.4 MB 私有内存）；复用 CLI 同源 `createAgentSessionServices` 保护 Prompt 缓存并加 SHA-256 前缀一致性测试；`list_native_sessions` 按规范化 `cwd` 严格过滤 `SessionManager.list` 防目录碰撞；`read_native_history` 纯只读解析 `.jsonl` 不调 `SessionManager.open` 防 v2 原地迁移及 Worktree 回收报错；收窄为顺次单活跃写入者切换 + 写前 0ms 重载 + 写后尾行父链分叉告警；全仓清理禁用 `switch_session` 残留 |
| F3 | Pi Extension 仅靠 `tool_call` 存在多处绕过且 `ctx.ui.editor` 无超时致 `abort` 死锁 | VERIFIED & RESOLVED | 回归第一性原理：尊重 Pi 原生无工具门禁与无沙箱行为，不伪造工具拦截保安，如实标注 `Unisolated/Unsupported`；仅由 `auriga-pi-host` 自建 `ExtensionUIContext` 原样透传用户自装扩展弹窗并统一挂接 `AbortSignal` 与超时计时器，消除 `editor` 死锁 |
| F4 | Pi 传 `--no-approve` 仍在信任判定前读取 `.pi/settings.json` `sessionDir` 逃逸写盘 | VERIFIED & RESOLVED | 不信任工作区启动 Pi 时显式传入 Pi 全局默认会话目录作为 `sessionDir` 覆写项目配置，并强制 `noExtensions: true` |
| F5 | 全平台三态 Patch `Clear` 在 Codex 不可表达、已加载 thread 忽略 `thread/resume` 覆盖、字段名拼写不符 | VERIFIED & RESOLVED | 保留 `Unset`/`Set(value)`，`Clear` 改为字段级显式声明 `clearable: true \| false` 与生效时机 `scope`；修正 Codex 真实字段名（`sandbox`/`sandboxPolicy`/`effort`/`summary`/`serviceTier`） |
| F6 | Pi `get_commands` 无参数 Schema 与风险等级，且扩展命令绕过工具门禁 | VERIFIED & RESOLVED | `actions` 明确分型为 `structured`（带 Schema 与风险标）与 `slash_command`（自由文本 `raw_args`，风险标为 `Unspecified`，前端作 `/` 命令补全）；与尊重 Pi 原生无门禁原则统一，同时升级为三环开放插件模型 + Auriga 层统一结构化 Skill/文件意图 |
| F7 | 纯局域网 HTTP 丢弃 `Secure` Cookie 且禁 SW；自签 HTTPS 仍拒装 SW；Tailscale 反代头信任边界缺失 | VERIFIED & RESOLVED | 诚实分层：Tailscale HTTPS 为满血 PWA + `HttpOnly/Secure/SameSite=Strict` Cookie（仅信 `127.0.0.1` 的 `X-Forwarded-Proto: https`）；局域网明文 HTTP 诚实降级为非 PWA 普通网页 + JSON Body 续期并显式提示风险 |
| F8 | 原生 `EventSource` 无法带 Bearer 头、默认零 CORS 拦多节点与桌面壳、`SameSite=Strict` 击穿跨 IP/独立托管/Tauri | VERIFIED & RESOLVED | 结合竞品（T3 Code / codex-host / OpenCode）调研，升级为 **HTTPS JSON 强幂等命令 + WebSocket (`cursor`) 事件流 + 一次性 `ws-ticket`**；默认开启受控 CORS 白名单（放行 Tauri Origin 及已配置源）与 WS `Origin` 校验；`/api/v1/auth/refresh` 支持同源 Cookie 与桌面/跨站 JSON Body 双递交 |
| F9 | 同源多标签页并发静默续期触发滚动 `refresh_token` 重放自杀吊销 | VERIFIED & RESOLVED（二次复核补强 R4） | 前端按上下文特征检测：安全上下文（Tailscale HTTPS / `localhost`）用 `navigator.locks` 加互斥锁并经 `BroadcastChannel` 广播新 `access_token`；局域网明文 HTTP 非安全上下文严禁裸调 `navigator.locks`，降级以 `BroadcastChannel` 协调并由服务端 `previous_refresh_hash` + 10–15 秒并发宽限期兜底（超窗或更早代次重放才熔断） |
| F10 | PWA SW 空闲回收杀活跃 SSE；HTTP/1.1 六连接池饿死紧急审批 POST | VERIFIED & RESOLVED | 事件通道切换为 WebSocket 天然免疫 SW 拦截且不挤占 HTTP/1.1 六连接池；同时硬性规定 `apps/web` 的 SW `fetch` 入口第一行直接 `return` 放行 `/api/` 与非 GET 请求 |
| F11 | 短期 `access_token` 到期与原生 `EventSource` 自动重连存在断流两难 | VERIFIED & RESOLVED | 经 WebSocket 发送 `auth.renew` 帧在令牌到期前原地无断流续期，到期未续期服务端严格断开 |
| F12 | Rust `\\?\` 路径传给 Pi 触发 `ENOENT`；非管理员 NTFS Junction 穿透不存在新建文件校验 | VERIFIED & RESOLVED | 采用 Rust/Tauri 业界标准组合收口至 `auriga-platform::fs_guard`：入口拒 `..` 与非法 ADS；节点自身文件 I/O 用 `cap-std` 目录句柄防 Junction/TOCTOU；跨进程路径用 `soft-canonicalize` + `dunce::simplified()`，严禁手写 `strip_prefix` |
| F13 | Windows Git Worktree 共享 `.git` 可横向串 hook、CWD 占用致 `remove --force` 失败脱管留孤儿目录、NTFS ADS 绕过 `git diff` | VERIFIED & RESOLVED | 对齐 Claude Code / Codex / T3 Code 实践保留默认 Git Worktree，诚实明示仅作文件并发防写冲突而非 OS 强沙箱；节点自调 Git 强制加 `-c core.hooksPath=NUL`；`node.db` 维护 Worktree 回收台账（活跃上锁、清理前检未提交改动、先停进程释句柄、Windows 占用标 `pending_cleanup` 后台重试）；明示 `git diff` 审阅不含 NTFS ADS |
| F14 | 游标仅用 `node_sequence` 导致节点重启静默丢崩溃前实时流、且终端外部续聊不触发回源 | VERIFIED & RESOLVED | 升级复合游标 **`(node_boot_id, node_sequence)`**，`boot_id` 变化或超窗返回显式 `RESET_REQUIRED` 拉齐快照与原生历史；Codex 经共享 daemon 实时广播终端续聊，Pi 对活跃查看的 `.jsonl` 挂载按需轻量文件监听并辅以 `stat(mtime, size)` 兜底 |
| F15 | 文档所写 Codex 通知名 `autoApprovalReview` 在 `0.180.0` Schema 中不存在 | VERIFIED & RESOLVED | 修正为真实方法名 `item/autoApprovalReview/started`、`item/autoApprovalReview/completed`、`autoApprovalReview/strictReviewRequired` |
| F16 | 跨文档封闭枚举残留、字段/枚举命名冲突与过期待复核表述 | VERIFIED & RESOLVED（二次复核补强 R5–R7） | 统一 `driver_id`、`owner_kind`、`scope` 及 `snake_case` 枚举值，清理首轮过期表述；经二次独立交叉复核又检出阶段 3 禁用 `switch_session` 残留、群聊 `interrupted` 枚举缺漏与并行审批分支目标歧义 3 处跨文档缺口（见下方 R5–R7），均已完成闭环修复 |

## 二次独立交叉复核（R1–R7）闭环记录

首轮修复落盘后，独立复核快照 [interrogate-recheck-2027-01-01.md](interrogate-recheck-2027-01-01.md)（保留原文作为历史审计记录，不作篡改）通过 Pi 1.12.0 与 Edge 159 真机探针及文档契约脚本检出 7 项有效验收障碍，说明首轮关于“Pi 绝不静默分叉”与“跨文档实质冲突清零”的断言在该快照上尚不成立。经逐项复现确认并获人工拍板后，全部 7 项均已同步修订落盘：

| ID | 复核发现摘要 | 核验状态 | 闭环修正方案与落盘文档 |
| --- | --- | --- | --- |
| R1 | Pi 两端同时打开交替追加时，写前 `stat` 仍会在毫秒窗口或未关闭终端持续写入下造成 `.jsonl` 父链分叉（`preflight=true`，`active` 缺失一端消息） | VERIFIED & RESOLVED | 诚实界定 Pi 仅承诺“顺次单活跃写入者切换”，不承诺两端并发交互绝不分叉；保留写前 `stat` + 0ms 重载与活跃监听，并新增写后复核 `.jsonl` 尾行父链，检测到并发分叉立即显式告警并展示会话树（[auriga-harness-runtime.md](../architecture/auriga-harness-runtime.md)、[004-architecture-pruning-and-boundaries.md](../decisions/004-architecture-pruning-and-boundaries.md)、[002-direct-session-and-remote-approval.md](../requirements/002-direct-session-and-remote-approval.md)） |
| R2 | 只读回看调用 `SessionManager.open()` 载入旧版 v2 会话时会原地迁移重写源文件为 v3（`v2 read unchanged=false`） | VERIFIED & RESOLVED | `read_native_history` 严禁调 `SessionManager.open()`，改为纯只读解析 `.jsonl` 文本行投影历史（同时彻底免依赖已删 Worktree 目录）；仅在续接写入时才按会话 `open()`（[auriga-harness-runtime.md](../architecture/auriga-harness-runtime.md)、[004-architecture-pruning-and-boundaries.md](../decisions/004-architecture-pruning-and-boundaries.md)、[002-direct-session-and-remote-approval.md](../requirements/002-direct-session-and-remote-approval.md)） |
| R3 | Pi 默认会话目录编码将 `/`、`\`、`:` 均替换为 `-`，导致 `app-one` 与 `app/one` 落入同一目录、`SessionManager.list()` 混入跨工作区会话 | VERIFIED & RESOLVED | `list_native_sessions(workspace_root)` 调用 `SessionManager.list` 后必须按规范化 `cwd` 逐条严格过滤，仅返回属于当前授权工作区及托管 Worktree 的会话（[auriga-harness-runtime.md](../architecture/auriga-harness-runtime.md)、[004-architecture-pruning-and-boundaries.md](../decisions/004-architecture-pruning-and-boundaries.md)、[002-direct-session-and-remote-approval.md](../requirements/002-direct-session-and-remote-approval.md)） |
| R4 | 局域网明文 HTTP（非回环地址）下 `isSecureContext=false` 且 `navigator.locks` 为 `undefined`，直接调用抛出 `TypeError` | VERIFIED & RESOLVED | 前端按上下文特征检测区分：安全上下文（Tailscale HTTPS / `localhost`）走 `navigator.locks` + `BroadcastChannel`；局域网明文 HTTP 严禁裸调，降级以 `BroadcastChannel` 协调刷新状态并由服务端 10–15s 并发宽限期兜底（[auriga-architecture.md](../architecture/auriga-architecture.md)、[001-auriga-technology-selection.md](../decisions/001-auriga-technology-selection.md)、[004-architecture-pruning-and-boundaries.md](../decisions/004-architecture-pruning-and-boundaries.md)、[000-auriga-product-roadmap.md](../requirements/000-auriga-product-roadmap.md)、[002-direct-session-and-remote-approval.md](../requirements/002-direct-session-and-remote-approval.md)） |
| R5 | 阶段 3 编排设计第 67 行残留引用已在运行时禁用的 Pi `switch_session` 作为纠偏入口 | VERIFIED & RESOLVED | 移除 `switch_session` 调用表述，改为通过驱动允许的原生恢复入口经 `auriga-pi-host` 按会话独立打开，与运行时约束完全一致（[auriga-workflow-orchestration.md](../architecture/auriga-workflow-orchestration.md)） |
| R6 | 阶段 2 群聊需求要求重启后在途投递标为 `interrupted`，但 `CollaborationMessage` 投递状态枚举缺失 `interrupted` | VERIFIED & RESOLVED | 将 `CollaborationMessage` 投递状态枚举补全为 `queued\|delivered\|acked\|interrupted\|failed`，使重启恢复约束与数据契约完全自洽（[003-multi-harness-collaboration.md](../requirements/003-multi-harness-collaboration.md)） |
| R7 | 阶段 3 并行分支 A、B 汇入同一审批节点 C 时未定义切入对话纠偏的目标会话选择规则 | VERIFIED & RESOLVED | 为 `workflow_gate` 审批请求显式增加 `intervenable_targets: Vec<{ work_item_id, session_id, worktree_ref }>`（示例中绑定 `[A, B]`）：单上游一键直入，多路并行分支在审批卡片展示各分支摘要与 diff 由用户显式点选目标分支后切入对应 `ManagedSession`（[auriga-workflow-orchestration.md](../architecture/auriga-workflow-orchestration.md)、[001-workflow-orchestration.md](../requirements/001-workflow-orchestration.md)） |

## 已执行验证与清理

| 检查项 | 结果 | 证据 |
| --- | --- | --- |
| 3 路对抗发现独立重跑核验 | PASS | 全部 19 条候选命令独立重跑完毕，合并 3 组共根因项、剔除 1 项 `_arena/` 历史归档误报，核定 16 条有效 Findings |
| 跨文档一致性脚本复检 | PASS | 复跑 `check_cross_doc_conflicts.mjs`：封闭枚举违规、字段命名冲突、过时待复核声明、旧认证口径全部归零 |
| 临时 worktree 清理 | PASS | 移除 3 个 `interrogate` 隔离 worktree（`adv-1`、`adv-2`、`adv-3`），`git worktree list` 仅保留主工作区 |
| 二次交叉复核 7 项契约与关键词复检 | PASS | 复跑 [interrogate-recheck-2027-01-01.md](interrogate-recheck-2027-01-01.md) 第 5/6/7 项检查命令与 R1–R4 全仓扫描：`runtime_forbids=False`、`representable=True`、`intervenable_targets` 已贯穿编排设计与需求 001、无旧口径残留 |
| 文档格式与全仓本地链接校验 | PASS | 检查 `docs/` 下全部 32 个 Markdown 文件（106 条本地相对链接）及根目录 `README.md`/`AGENTS.md`（2 个文件、5 条链接）：无行尾空白、末尾含换行符、0 断链 |
| 工程全量门禁 (`npm run verify`) | PASS | `format`、`lint`、`typecheck`、`secret-scan`、`deps:check`、`test`、`build` 全部通过 |

## 剩余未执行项（转入阶段 1 实现期验收）

- Rust 4-crate Workspace 构建与 `#![forbid(unsafe_code)]` 校验
- `cap-std` + `soft-canonicalize` + `dunce` Windows Junction / ADS / `\\?\` 自动化安全测试
- `builtin.codex` 共享 daemon + `builtin.pi` 共享 SDK host（含与原生 Pi CLI 前缀 SHA-256 字节一致性、`read_native_history` v2 零写盘、`list_native_sessions` `cwd` 严格过滤及写后父链分叉告警）端到端测试
- HTTPS JSON + WebSocket (`ws-ticket` / `auth.renew` / 复合游标 `RESET_REQUIRED`) + 安全/非安全上下文多标签页并发续期与手机真机 Tailscale/局域网接入测试
- 阶段 2/3 Git Worktree 回收台账 `pending_cleanup`、群聊 `interrupted` 恢复与多路并行 `intervenable_targets` 审批切入故障注入测试
