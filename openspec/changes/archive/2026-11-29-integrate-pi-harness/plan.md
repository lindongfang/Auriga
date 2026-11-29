# Pi 接入配置与 ACP 兼容性实施计划

## Execution Model

- 执行：主执行者统筹；`tests.md` 已由独立 `tester`（`7293fafd`）基于规划基线完成起草；经独立 `reviewer` 在编码前门禁核签 `passed` 后，委派独立 `coder` 会话（不与 `tests.md` 起草会话混用）按 `WP1` → `WP2` → `WP3` 串行推进探测、无版本绑定配置模板、验证脚本、文档与隔离验收实现；全部实现任务勾选并提交为受跟踪工作区干净的本地分支集成 `commit SHA` 后，并行启动独立 `tester` 与独立 `reviewer` 执行 `WP4` 集成交付门禁。
- 隔离：工作位于独立受管 worktree `.worktrees/integrate-pi-harness-archive`（分支 `feat/integrate-pi-harness-archive`，合并自原功能分支 `feat/integrate-pi-harness` @ `8d753034` 与最新已归档基线 `feat/deliver-native-session-import` @ `1e0e13e7`），严禁修改主仓库根目录检出与原外部 worktree；除受管工作目录与 `.tmp/` 独占数据根外，绝不改动 `app/src/`、`app/Cargo.toml`、`clients/web/src/`、根 `package.json`、`package-lock.json`，绝不绑定 `pi` 版本，并在注入任何隔离环境变量前动态解析当前 OS 活动用户的真实 Pi 状态根目录作为保护基线（不存在或无法定位时显式标为 `unverified`），绝不触碰该真实状态根目录。
- 门禁：仅设两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change integrate-pi-harness` 与 `npm run check:spec` 通过后，由独立 `reviewer` 一次性合审 `proposal.md`、`specs/`、`design.md`、`tests.md`、`plan.md`、`tasks.md` 并登记 `passed`）；② 集成交付门禁（锁定单一受测集成 `commit SHA` 后并行完成独立 `tester` 逐例实测与独立 `reviewer` 全量 diff 检视）。

## Parallel Assessment

- **当前变化间并行**：本变更写范围完全独立于后端正在进行的 `deliver-agent-session-tree`（零 `app/src/`、`clients/web/src/` 及 SQLite Schema 修改），在独立 worktree `feat/integrate-pi-harness` 中并行交付。
- **变更内包间串行与并行**：`WP1`（本机 `pi` 入口只读定位、候选外部 ACP 服务端供应链/许可证审查及协议探测）是 `WP2`（`format: 1` 模板与启动/协议验证脚本）与 `WP3`（真实 `acp-remote.exe` 节点 + 同源 Web/WSS 兼容性验收）的前置事实依赖，因此 `WP1 → WP2 → WP3` 由单一 `coder` 串行收敛；`WP4` 在锁定固定集成 `commit SHA` 后，独立 `tester` 与独立 `reviewer` 均只读消费受跟踪文件并将报告写入 `.gitignore` 忽略目录 `testing/runs/integrate-pi-harness/`，可完全并行执行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 完成本机 `pi` 只读隔离路径定位、候选外部 ACP 服务端（如 `pi-acp`）供应链/许可证/审计审查，以及 `testing/probes/pi-harness/discovery/` 隔离协议探针（验证 ACP v1/v2 握手、不声明 `fs`/`terminal` 委托及 `-32601` 反向请求下外部服务端与本机 `pi` 行为、只读双组件版本采集、缺失入口/非 ACP 拒绝与升级解耦基础；覆盖 `PIH-002`、`PIH-004`、`PIH-005`、`PIH-006`、`PIH-007`、`PIH-012`、`PIH-013` 探测部分） | none | coder | `testing/probes/pi-harness/discovery/`、`docs/implementation/pi-harness.md` | 供应链/许可证审查记录、仅锁定适配器测试依赖且零 `pi` 依赖的 `discovery/package.json` + `package-lock.json`、隔离探针脚本及 `docs/implementation/pi-harness.md` | 运行隔离探针并核验 `npm --prefix testing/probes/pi-harness/discovery audit --audit-level=high` 与 `~/.pi` 零变更 |
| WP2 | 完成无版本绑定 Windows 原生 PE 绝对路径 `format: 1` 启动配置模板、`testing/probes/pi-harness/verify.ps1` 验证入口（校验 `parse_profile` UTF-16LE 参数、`mcp_servers`/`extra` 能力过滤与保留键拒绝、Web 表单与底层配置字段分层对照，以及相对路径/`.ps1`/缺失入口/非 ACP 拒绝）与说明文档分层补齐（覆盖 `PIH-001`、`PIH-002`、`PIH-003`、`PIH-004`、`PIH-008`） | WP1 | coder | `testing/probes/pi-harness/profiles/`、`testing/probes/pi-harness/verify.ps1`、`docs/implementation/pi-harness.md`、`docs/implementation/pi-harness-web.md` | 无密钥无真实路径占位 `format: 1` 配置模板、分层契约与负向拒绝验证脚本、`docs/implementation/pi-harness-web.md` | 执行 `testing/probes/pi-harness/verify.ps1` 并确认 `PIH-002`、`PIH-003`、`PIH-004` 通过 |
| WP3 | 基于 `npm run build:rust` 产出的真实 `acp-remote.exe` 节点，构建 `testing/probes/pi-harness/acceptance/` 与 `testing/probes/pi-harness/README.md`，在独占 `.tmp/` 数据目录与隔离 Pi 状态根上完成 `PIH-006`、`PIH-008`–`PIH-014` 可重复验证（含能力独立报错、结构保真与限制分层、恢复/历史分离、权限断线、取消与 Job Object 后代归零、失败清理及复用动态真实用户 Pi 状态根目录基线的前后零修改对比，若无法定位或不存在则显式记 `unverified`，缺隔离模型凭据时实名输出 `not-run`） | WP2 | coder | `testing/probes/pi-harness/acceptance/`、`testing/probes/pi-harness/README.md`、`docs/implementation/pi-harness.md`、`docs/implementation/pi-harness-web.md`、`openspec/changes/integrate-pi-harness/tasks.md` | 可重复兼容性验收脚本与运行指南、各层实现说明、勾选 `1.1`–`1.3` 并锁定干净受测集成 `commit SHA` | `PV1`、`PV2`、`PV3` 全部通过（零产品代码 diff） |
| WP4 | 在单一锁定本地分支集成 `commit SHA` 上并行执行独立 `tester`（`PIH-001`–`PIH-014` 正式验收）与独立 `reviewer`（全量 diff、供应链、防假阳性与硬规则交付检视），关闭全部阻断项并完成门禁结果回填 | WP3 | tester + reviewer | `openspec/changes/integrate-pi-harness/plan.md`、`openspec/changes/integrate-pi-harness/tasks.md`（运行日志存被忽略路径 `testing/runs/integrate-pi-harness/`） | 独立验收与检视报告、`Code Review` 集成门禁 `passed`、`Verification Results` 摘要与勾选 `2.1` | `PV1`–`PV4` 全绿或 `not-run` 边界按实名规则确认，零未闭环阻断项 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先证实本机 `pi` 隔离入口、候选外部 ACP 服务端供应链合规性及无 `fs`/`terminal` 委托下的真实协议表现；若适配器不合规或需改产品代码则在此停手 | 核验 `discovery/` 独立锁文件零 `pi` 依赖、审计无未处理高危项、探针可运行且 `~/.pi` 无变更 |
| 2 | WP2 | 基于 `WP1` 实测启动链与能力边界固化无密钥 `format: 1` 模板、配置分层核验与负向拒绝脚本 | 运行 `testing/probes/pi-harness/verify.ps1` 与相关 Rust/Web 定向单测 |
| 3 | WP3 | 基于 `WP1`–`WP2` 接入内嵌前端的真实 `acp-remote.exe` 节点与 WSS/Web 工作台验收，检查零产品源码改动并锁定集成 `commit SHA` | 运行 `node testing/suites/verify-suite.mjs --change integrate-pi-harness`、`npm run check`、`npm run build:rust`、`git diff --check` |
| 4 | WP4 | 在单一受测集成 `commit SHA` 上并行执行独立 `tester` 与独立 `reviewer` 交付门禁并回填结果 | `npm run check:spec` 与 `git diff --check` 通过 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | Worktree 根目录执行 `node testing/suites/verify-suite.mjs --change integrate-pi-harness` 与 `npm run check:spec` | OpenSpec 变更结构、6 产物齐全、四列需求关联 100% 覆盖、`WP1`–`WP4` 与 `tasks.md` 双向绑定、链接卫生校验全绿（退出码 `0`） |
| PV2 | Worktree 根目录执行 `npm run check`、`npm run build:rust`、`git diff --check`，并检查 `git diff 1e0e13e7..HEAD -- app/ clients/web/ package.json package-lock.json` | 零未授权产品源码或根/Web/Rust 依赖变动；全仓格式、Clippy、Rust 测试、Web 校验/Vitest/构建与 `acp-remote.exe` 单二进制编译均退出码 `0`（对应 `PIH-001`） |
| PV3 | Worktree 根目录执行 `testing/probes/pi-harness/verify.ps1` 及 `testing/probes/pi-harness/discovery/` 供应链/探针脚本 | `PIH-002`–`PIH-005` 通过，零 `pi` 版本锁定、无密钥/真实路径泄漏、负向拒绝生效且无高危供应链漏洞 |
| PV4 | Worktree 根目录运行 `testing/probes/pi-harness/acceptance/` 验收入口覆盖 `PIH-006`–`PIH-014` | 覆盖全部可控与真实节点/外部 ACP 服务端/本机 `pi` 链路、Job Object 后代归零，以及与 `PIH-013`/`PIH-014` 共用的动态解析真实用户 Pi 状态根目录前后零污染对比（不存在或无法定位时显式标为 `unverified`）；缺失隔离模型凭据的真实 LLM 步骤严格记为 `not-run` 并附明原因 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | 一次性合审 `proposal.md`、`specs/pi-harness-compatibility/spec.md`、`design.md`、`tests.md`、`plan.md`、`tasks.md`：用户确认依据、无 Pi 版本绑定与零产品代码写边界、Windows 无 Shell 启动约束、供应链/隔离边界与 `PIH-001`–`PIH-014` 可证伪性 | `PV1` 通过且独立 `reviewer` 零未闭环阻断问题 | passed | 基线 `HEAD` `cbd8bd36` 之上规划工作区经独立 `reviewer` 初审（`PIH-PRE-001`–`PIH-PRE-003`）及增量复核通过（全部闭环 `closed`，零未决阻断项；见审查线程 `pih-pre-code-review-2`） |
| 集成交付门禁 | 独立 reviewer | 绑定固定受测集成 `commit SHA` 审查全量 `git diff 1e0e13e7..<tested-sha>`：零产品代码漂移、候选外部 ACP 服务端许可证与安全审计、Windows Job 进程树归零、日志脱敏与防假阳性断言、`Verification Results` 真实性及 `docs/pitfalls.md` 晋升复核 | 独立 `tester` 完成实测且全部阻断问题经原提出者复核关闭 | passed | 已绑定受测集成提交 `6a24bc98afe6906b0661a17f4e90bc84ef806db6` 完成独立 `tester`（`PIH-001`–`PIH-014` 全覆盖通过，`VERDICT: PASSED`）与独立 `reviewer`（只读审查全量及 `eaadf590..6a24bc98` 增量差异，零阻断问题，`docs/pitfalls.md` 7 项均为 `Seen 1×` 无需晋升，`VERDICT: PASSED`）门禁签署 |

## Main E2E

```yaml
mode: required
```

- **真实入口**：通过 `npm run build:rust` 编译生成内嵌同源 Web 前端静态资源的真实 `acp-remote.exe` Windows 节点二进制，启动本地 HTTPS 配对入口与 `/api/access/v1/control` TLS WSS 管理连接，经目录接口与同源 Web 工作台安装指向外部 ACP 服务端（如 `pi-acp`）与本机已安装 `pi` 的 Windows 原生 PE 绝对路径配置（`PIH-014`）。同时执行无凭据隔离负向对照（`session/new` 返回 `-32000`）与基于用户第四轮授权的 `.tmp/` 隔离配置接种实测（向独占 `.tmp/` `PI_CODING_AGENT_DIR` 按文件级只读复制 `auth.json`、`models.json`、`models-store.json` 及剥离版 `settings.json`，验证真实 Pi LLM 推理、内置工具、扩展权限断线裁决、`session/load` 与取消闭环，绝不直接写入或读出 `%USERPROFILE%\.pi\agent` 凭据内容或消费真实原生会话）。
- **数据隔离**：全部测试数据目录（`node.sqlite3`、`transcript-cache.sqlite3`）、工作区与重定向的 Pi 配置/会话/Agent 根目录均创建在仓库 `.tmp/` 独占临时子目录中，绑定系统分配的空闲回环端口；在注入任何隔离环境变量前动态解析当前 OS 活动用户的真实 Pi 状态根目录并建立只读保护基线（`auth.json`、`models.json`、`models-store.json` 及其同身份别名均仅比对元数据，`authContentIntegrity: unverified`，不存在或无法定位时显式标为 `unverified`），执行中严禁改写或安装本机 `pi`，并在日志与输出中严禁泄漏任何 API Key、凭据或模型供应商配置。
- **清理验证**：每个场景（含异常注入、中途取消与 `finally` 收尾）确认节点正常关闭并核查 Windows Job Object 活动后代进程数（含 `pi-acp`、`pi` 及工具孙进程）归零、SQLite 句柄关闭、监听端口释放及 `.tmp/` 独占目录（含短暂接种的隔离认证副本）可无锁删除，最后复用同一动态基线比对真实用户 Pi 状态根目录确认零污染（或如实记录 `unverified`）。

## Risks

- **[外部 ACP 服务端供应链、许可证或协议不兼容]**：候选 `pi-acp` 可能存在高危漏洞、非宽松许可证，或在平台不声明 `fs`/`terminal` 客户端能力（非审批反向请求一律回 `-32601`）时直接阻断工具执行且无法修改通用 ACP 代码。缓解：在 `WP1` 首阶段即完成供应链审计与独立隔离协议探针，若证实阻塞则停手报告而不越界改动产品代码。
- **[在线接种隔离配置中的凭据/模型路径脱敏与真推理不确定性]**：在线闭环需要复制 `auth.json`/`models.json` 最小认证文件到 `.tmp/` 并触发外部模型网关与 Pi 内置工具。缓解：通过独立句柄校验防止日志或快照读取凭据字节，仅输出计数/状态而不打印模型网关 URL、Key 或私密路径；`finally` 保证清空 `.tmp/` 临时副本且无凭据负向用例独立保留。
- **[Windows 多层子进程或文件锁残留]**：适配器（`node.exe`）拉起 `pi-launcher.js` → `pi` → 工具子进程形成三层以上进程树，若直接用 `.cmd`/Shell 包装或关闭不等待 Job 收敛易出现孤儿进程或目录占锁。缓解：严格采用原生 PE 绝对路径启动入口避免 `cmd.exe` 包装，并在验收脚本内置 RAII/`try..finally` 清理与 Job 计数及目录删除验证（对齐 `docs/pitfalls.md`）。

## Handoff

- **基线分支与工作树**：独立受管 worktree `.worktrees/integrate-pi-harness-archive`，分支 `feat/integrate-pi-harness-archive`（基于最新已归档基线 `1e0e13e7` 合入 `feat/integrate-pi-harness` @ `8d753034`）；严禁修改主仓库根目录检出与原外部 worktree。
- **权威输入路径**：[proposal.md](proposal.md)、[design.md](design.md)、[tests.md](tests.md)、[tasks.md](tasks.md)、[pi-harness-compatibility 增量规格](specs/pi-harness-compatibility/spec.md)、[AGENTS.md](../../../../AGENTS.md)、[硬规则清单](../../../../docs/hard-rules.md)、[踩坑观察池](../../../../docs/pitfalls.md)、[总体架构](../../../../docs/architecture/overview.md)。
- **读写边界**：`coder` 仅在 `testing/probes/pi-harness/`、`docs/implementation/pi-harness*.md` 与本变更 `tasks.md` 声明范围内写入（严禁修改 `app/`、`clients/web/`、根 `package.json`、`package-lock.json`、`.agents/` 与当前 OS 活动用户的真实 Pi 状态根目录）；`tester` 与 `reviewer` 在门禁阶段对所有受跟踪代码只读，详细运行与审查原始日志保存在本地被忽略目录 `testing/runs/integrate-pi-harness/`。
- **验证入口**：见 `## Project Verify` 表中 `PV1`–`PV4`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| PIH-PRE-001 | 独立 reviewer | major | cbd8bd36 + 规划工作区 | `PIH-011` 将单会话取消（同共享实例第二会话存活）与关闭整实例（所属 Job 进程归零且外部对照进程存活）混在同一阶段断言，导致关闭共享实例后第二会话无法继续使用原连接 | working-tree | closed | 已拆分 `PIH-011` 为单会话取消、正常整实例关闭与超时保留清理三阶段独立断言，经独立 `reviewer` 增量复核确认关闭 |
| PIH-PRE-002 | 独立 reviewer | major | cbd8bd36 + 规划工作区 | `PIH-013` 硬编码特定用户目录下的 `.pi\agent` 且允许路径不存在直接通过，换账户运行时可能掩盖真实用户目录污染；须在设置隔离变量前动态解析当前活动用户真实 Pi 状态根目录，无法定位时记 `unverified` 并让 `PIH-013`、`PIH-014` 与 `PV4` 共用同一基线 | working-tree | closed | 已更新 `tests.md`、`plan.md` 与 `tasks.md` 统一采用动态真实用户 Pi 状态根目录基线及 `unverified` 规则，经独立 `reviewer` 增量复核确认关闭 |
| PIH-PRE-003 | 独立 reviewer | minor | cbd8bd36 + 规划工作区 | `proposal.md` 仍将 `x-deferred: true` 描述为当前状态，未更新为历史记录及待过编码前门禁 | working-tree | closed | 已保留 `2026-11-17` 历史记录并写明 `2026-11-21` 已移除 `x-deferred: true` 待过编码前门禁，经独立 `reviewer` 增量复核确认关闭 |
| PIH-REV-001 | 独立 reviewer | blocker | 0ebf20f1 | `startup.mjs` 在 `USERPROFILE` 存在时未校验默认状态目录是否实际存在即跳过入口推导候选，且 `lstat` 将符号链接或 Windows 目录联接（Junction）仅记为链接而不遍历目标内容；需在注入隔离环境前逐个确认候选实际目录（无法确认时输出 `unverified`）、循环安全地跟踪链接目标树，并继续仅比较 `auth.json` 元数据且显式标注其内容完整性为 `unverified` | eaadf590 | closed | 已按优先级校验实际目录、循环安全遍历目录联接、在同一打开的 `FileHandle` 上绑定身份校验与内容读取并收敛普通单链接文件为 O(F)（9 项无跳过回归 + 真实用户 Pi 状态根目录 `unchanged`；保留并发跨目录新建符号链接指向单硬链接普通文件及凭据路径数随树增长的理论边界说明），经独立 `reviewer`（`pih-delivery-reviewer-4`）与独立 `tester`（`pih-delivery-tester-4`）复验确认关闭 |
| PIH-REV-002 | 独立 reviewer | blocker | 0ebf20f1 | `handshake.mjs` 与 `browser.mjs` 仅在父进程仍存活时调用 `taskkill` 且忽略结果，父进程先退出而后代仍持有管道时可能挂起或漏杀，且 `browser.mjs` 删除 `hold-prompt` 报错会跳过其后进程清理；需使用跨父进程退出的 Windows Job Object 所有权机制并在有限时间内验证活动进程归零，确保每步清理独立捕获异常，并增加父进程提前退出持管后代与清理步骤报错回归场景 | eaadf590 | closed | 已改用 `OwnedProcess` Windows Job Object 跨父进程退出监督后代归零、独立捕获并聚合每步清理异常且保留主异常、补齐节点强制退出等待上限，并覆盖父进程早退持管后代与双故障/仅清理失败后代归零回归，经独立 `reviewer`（`pih-delivery-reviewer-4`）与独立 `tester`（`pih-delivery-tester-4`）复验确认关闭 |
| PIH-REV-003 | 独立 reviewer | major | 0ebf20f1 | `browser.mjs` 附加目录场景未断言完整 `terminal / refused / protocol` 分类，断线重连审批仅检查页面含 `allow_once` 文本（且单次刷新列表及重载评估存在瞬态竞态）；需断言完整分类，在重连前后比对同一待审批请求标识与关联会话标识，并加固审批列表轮询与页面重载瞬态容错 | d1bd1417 | closed | 已改用 CDP `Page.reload` + `Page.loadEventFired` + `readyState === 'complete'` 并仅重试已知导航瞬态错误，经独立 `reviewer`（`pih-delivery-reviewer-3`）与独立 `tester`（`pih-delivery-tester-3`）复验确认关闭 |
| PIH-TST-001 | 独立 tester | major | 5bbbf76b | `testing/probes/pi-harness/acceptance/controlled.rs:1` 与其引入的共享模块重复声明 `allow(dead_code)`，触发 `clippy::duplicated_attributes` 导致验收包 `cargo clippy --all-targets --locked -- -D warnings` 退出 `1` | d1bd1417 | closed | 已移除重复 `allow(dead_code)` 并将验收包 `fmt`/`clippy` 纳入 `verify.ps1`，经独立 `tester`（`pih-delivery-tester-3`）与独立 `reviewer`（`pih-delivery-reviewer-3`）复验确认关闭 |

## Verification Results

- **受测集成提交与工作区核验**：工作树 `.worktrees/integrate-pi-harness-archive` 分支 `feat/integrate-pi-harness-archive`，受测集成 `HEAD` `6a24bc98afe6906b0661a17f4e90bc84ef806db6`（基于 `1e0e13e70ee24b36489d22d3e0c941047f5902dc` 合入 `8d753034`）。`git diff --quiet 1e0e13e7 -- app clients/web package.json package-lock.json` 退出码 `0`（零未授权产品源码与依赖漂移），`git diff --check 1e0e13e7..HEAD` 退出码 `0`。本次实测仅作只读记录的环境组件：`pi` `1.6.0`、`pi-acp` `0.0.35`（MIT 许可证）；全仓及产品依赖均未绑定或锁定 `pi` 版本。
- **独立 `tester` 命令实测（同 SHA `6a24bc98afe6906b0661a17f4e90bc84ef806db6`）**：
  - `node testing/suites/verify-suite.mjs --change integrate-pi-harness`：退出码 `0`（14 项用例）。
  - `npm run check:spec`：退出码 `0`（20 active items、10 archived items、`Schema 'spec-driven' is valid`、17 durable suites / 292 cases / 273/273 scenarios mapped）。
  - `pwsh -NoProfile -File testing/probes/pi-harness/verify.ps1`：退出码 `0`（验收包 `cargo fmt` / `cargo clippy --all-targets --locked -- -D warnings`、`pi-owned-probe` 编译、`startup.test.mjs` 11/11、`npm audit --audit-level=high` 0 漏洞、`controlled.rs` 8 passed / 1 ignored、`node_configuration_profile` 7/7、`acp_runtime_capabilities_config_wire` 5/5、`acp_runtime_ownership_io` 15/15、`acp_tool_projection_acceptance` 19/19、`platform_owner` 13/13、`catalog-workspace.test.ts` 10/10、`profile-form.test.ts` 2/2，以及缺失 `pi.cmd` / `pi-acp` 时确定性输出 `status: "not-run"`）。
  - `$env:CARGO_INCREMENTAL='0'; pwsh -NoProfile -File testing/probes/pi-harness/acceptance/run.ps1 -EvidenceDir testing/runs/integrate-pi-harness/tester`：退出码 `0`，产出 17 行脱敏 JSONL 证据（无 API Key / Token / 模型网关 URL / 真实私密路径泄漏），同时实测 `controlled.rs` 8 passed / 1 ignored 与 `sct_red_check_approval_uncontrolled_and_cross_epoch_two_step_rejected` 1 passed。
  - 全仓静/动态复核：`npm run check` 中 `check:spec`、`check:web`（`tsc --noEmit` + 48 files / 1092 Vitest + `vite build`）、`cargo fmt --check`、`cargo clippy --all-targets --locked -- -D warnings` 与 `npm run build:rust` 全通；默认不限并发运行 `cargo test --all-targets --locked` 时 `--lib`（1183 项）出现 8 项节点超时（`Elapsed(())`，退出码 `101`），改用 `--test-threads=1` 复跑该 8 项 8/8 通过且 `cargo test --manifest-path app/Cargo.toml --all-targets --locked -- --test-threads=4` 全量通过（退出码 `0`）。
- **`PIH-001`–`PIH-014` 逐例覆盖摘要**：
  - `PIH-001`–`PIH-004`：**passed**（零产品漂移、供应链/模板合规、UTF-16LE 参数保留与脱敏拒绝、非 ACP `pi.cmd --mode rpc` 初始化拒绝）。
  - `PIH-005`–`PIH-008`：**passed**（`pi-acp@0.0.35` 协商 ACP v1，`reverse: []`，非审批 `fs/*`/`terminal/*` 反向请求回复 `-32601`；无凭据隔离下 `session/new` 返回 `-32000`，`wire2`/`additionalDirectories` 返回 `terminal / refused / protocol`；在线实测 `liveEdit: true`, `modelCount: 7`, `diff: true` 且保留 `1e9999` 原始帧；`Combo-A`/`Combo-B` 按当前连接重协商；如实记录 `otherModelBehavior: "unverified"`）。
  - `PIH-009`：**passed**（未知 `session/load` 返回 `-32602`；离线关闭进程重建后 `liveReplay: true`；在 `1e0e13e7` 下核验未发言空会话不落盘 `freshSessionListed: false`，已落盘会话可发现 `discoveredPersistedSession: true` 并经 `显式纳管` 加载为 `loaded_replayable` + `controlOwner === 'self'`）。
  - `PIH-010`：**passed**（直连 `extensionApproved: true` 与同源 Web CDP `Page.reload` 断线重连维持同一待审批请求并裁决 `0. allow_once (yes)`；受控 WSS `reconnected: true`, `pendingPermission: true`, `prompts: 1`；红线测试确认未受控与跨代际审批拒绝；如实记录 Pi 内置普通工具 `builtinPermissions: 0`）。
  - `PIH-011`：**passed（含 `strict_incomplete_disposition` 边界）**（`liveReplay` `cancelled: true`、`recovered: true`、`restoredAfterSecondSession: true`、`activeProcesses: 0`；`pi-owned-probe` `Graceful` 归零；`controlled.rs` 保留第二会话及外部对照进程存活。边界：本机环境下 `Forced` 立即归零未触发内核延迟，故 `strict_incomplete_disposition` 保持 `#[ignore]`）。
  - `PIH-012`–`PIH-014`：**passed（含元数据与路径边界）**（缺失前置确定性 `not-run` 与空白隔离 `-32000`；`.tmp/pi-*` 无锁删净，用户真实 Pi 状态根目录对比返回 `{"state":"unchanged","authComparison":"metadata-only","authContentIntegrity":"unverified"}`；真实编译 `acp-remote.exe` + 隔离 HTTPS/WSS + Edge CDP 完整贯通配对、工作目录登记、安装、受控重连、在线发现、显式纳管、扩展审批断线重连及 `web-live-note.txt` 改写为 `WEB_LIVE_77` 并队列清空）。
- **已观测约束与边界限制**：
  1. `pi`（`1.6.0` 观测）空新建会话未发送首条消息前不写 `.jsonl` 会话文件，`session/load` 返回 `-32602`；Windows `std::fs::canonicalize` 返回的 `\\?\...` 前缀与 `pi-acp` 的严格 `cwd` 字符串比对不一致，Web 登记工作区需使用标准非 `\\?\` Windows 路径方可命中列表发现，且外部持久化会话须经 `显式纳管`（`session.import`）获取执行权。
  2. `PIH-013` 中 `auth.json`、`models.json`、`models-store.json` 及其同身份别名仅比对元数据，`authContentIntegrity` 按设计记为 `unverified`。
  3. 此前全量 `Findings`（`PIH-PRE-001`–`003`、`PIH-REV-001`–`003`、`PIH-TST-001`）全部保持 `closed`，本轮无新增阻断问题。
