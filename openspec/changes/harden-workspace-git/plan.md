# 工作区 Git 整改实施计划

## Execution Model

独立 tester 起草用例，规划者整合。两项规格检查通过后由独立双视角 reviewer 审查。门禁 passed 后交新 coder 会话串行开发、自测并提交，独立 tester 和 reviewer 不继承开发对话，按同一干净提交并行验收。有效 blocker 或 major 经原提出者销单后仅加一次冷启动 R2，结构性失败停手交用户裁决。

## Parallel Assessment

WP1 和 WP2 共用平台与工作区文件，WP3 同时涉及宿主装配，依序写入同一工作树。WP4 只读检视与独立验收可并行，隔离运行数据与构建输出。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 进程登记、预算与停机 | 无 | coder | crates/platform、crates/workspace、crates/node、docs/architecture/backend | 统一执行入口和宿主生命周期测试 | PV2 |
| WP2 | SC3 清理与补偿 | WP1 | coder | crates/platform、crates/workspace、crates/control-plane、crates/node、docs/architecture/backend | 归属核验、重试与失败传播测试 | PV2、PV3 |
| WP3 | SC2 降级及协议兼容 | WP2 | coder | crates/workspace、crates/node、crates/control-plane、crates/protocol、schemas/protocol、clients、docs/architecture | 协议导出、界面和跨端测试 | PV3、PV4 |
| WP4 | SC1–SC3 集成交付 | WP3 | tester、reviewer | testing/runs/harden-workspace-git、由统筹回填本变更 plan.md 与 tasks.md | 独立证据与结论 | PV1–PV5 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定执行所有权 | PV2 |
| 2 | WP2 | 基于完整命令结果判断归属 | PV2、PV3 |
| 3 | WP3 | 接通已有执行结果与视图 | PV3、PV4 |
| 4 | WP4 | 锁定唯一受测提交 | PV1–PV5 |

## Project Verify

从仓库根运行，按 [测试设计](tests.md) 逐例确认命中和断言，过滤后零用例视为未执行。核心缺陷先留原实现失败或受控退化失败证据，再跑修复版。原始记录置于 `testing/runs/harden-workspace-git/`。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change harden-workspace-git` 和 `npm run check:spec` | 单变更和全仓规范检查均退出 0 |
| PV2 | `cargo test -p auriga-platform -p auriga-workspace --locked` | WGIT-001、WGIT-002、PLAT-023、WGIT-007、WGIT-008 三平台进程、预算、路径及清理负例 |
| PV3 | `cargo test -p auriga-control-plane -p auriga-protocol --locked` 和 `cargo test -p auriga-node --all-features --locked` | WGIT-003、WGIT-004、WGIT-005、WGIT-009 权限、会话、真实宿主及合同 |
| PV4 | `npm run check:web` | WGIT-005、WGIT-006 类型、单测与 Chromium、WebKit 交互 |
| PV5 | `npm run check` 和 `npm run build:rust` | 三平台工程检查、真实构建与全部必需用例通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 Tech/Sec 与 Spec/QA | [Lens-Platform] 身份与回收 [Lens-Security] 删除证明 [Lens-Contract] 三态与帧预算 [Lens-Frontend] 过期响应 [Lens-Governance] 验收真伪 | PV1 通过且六产物无未闭环高危 | passed | R1 -> R2 (clean-pass)；fcfb0c7d 四项经原审查者核销，2e99d03d 冷审 Tech/Sec 通过，Spec/QA 一项局部遗漏在 4114871e 同会话复核通过 |
| 集成交付门禁 | 独立 Tech/Sec 与 Spec/QA | [Lens-Platform] 实际进程与句柄 [Lens-Security] 误删与越权 [Lens-Contract] 导出样本 [Lens-Frontend] 双内核 [Lens-Governance] 退化证据 | 固定提交独立验收通过且高危闭环 | pending | R1 -> R2 (clean-pass) 仅指检视。8e1638d8 两视角八单由原审查者在 4f2e7453 核销，独立 R2 双视角零新增，原 R2 在 d99b2cc6 和 12574195 复核测试增量通过。跨平台验收未齐，2.1 待定。 |

## Main E2E

```yaml
mode: required
```

使用独立数据目录、临时真实 Git 仓库与本机通道启动 HeadlessHost，握手后从会话创建到查询、清理、停机，验证磁盘、登记、进程及端口；桌面双内核另验响应展示。替身故障注入与真实入口分开记证，回收仅限测试资源。

## Risks

Windows 占锁与 Unix 删除语义不同，分别使用真实锁与确定性故障注入。环境缺失标 not-run，不代签三平台、真实驱动、安全或供应链结果。

## Handoff

限定 codex/workspace-refactor 本地工作树。新会话读取 AGENTS.md、openspec/config.yaml、角色文件和本变更六产物，按表内范围实施。开发勾选和验收代码入库后以 git status 干净及 git rev-parse HEAD 交接，保留集成项未勾选，不传开发对话，不推送。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| WGIT-T01 | R1 Tech/Sec | major | pre-code fcfb0c7d | 破坏性 prune 影响旁树 | 2e99d03d | closed | R1 原提出者复核对应设计、规格与测试修订通过 |
| WGIT-T02 | R1 Tech/Sec | major | pre-code fcfb0c7d | Unix 启动后登记前存在准入窗口 | 2e99d03d | closed | R1 原提出者复核对应设计、规格与测试修订通过 |
| WGIT-T03 | R1 Tech/Sec | major | pre-code fcfb0c7d | 目录消失不证明解绑 | 2e99d03d | closed | R1 原提出者复核对应设计、规格与测试修订通过 |
| WGIT-QA-01 | R1 Spec/QA | major | pre-code fcfb0c7d | 缺证保留与无条件补偿冲突 | 2e99d03d | closed | R1 原提出者复核对应设计、规格与测试修订通过 |
| WGIT-QA-02 | R2 Spec/QA | major | pre-code 2e99d03d | 派生失败后未覆盖有证据但移除受阻 | 4114871e | closed | R2 原审查者同会话确认 WGIT-009 三组对照及吞错退化断言 |
| WGIT-TS-01 | R1 Tech/Sec | blocker | 8e1638d8 | 并发绑定时补偿可能误删共享工作树 | 4f2e7453 | closed | 监督锁内定序、写库保护和持久引用复查，派生与外部登记屏障通过 |
| WGIT-TS-02 | R1 Tech/Sec | major | 8e1638d8 | 写库超时不能证明写入失败 | 4f2e7453 | closed | 超时留存，延迟提交期间禁止清理 |
| WGIT-TS-03 | R1 Tech/Sec | major | 8e1638d8 | 工作树移除前推进原生删除 | 4f2e7453 | closed | 移除失败零原生删除，成功后才尽力删除 |
| WGIT-TS-04 | R1 Tech/Sec | major | 8e1638d8 | 无法表示的状态路径被静默跳过 | 4f2e7453 | closed | 校验新旧路径，损坏整单不可用 |
| WGIT-IQA-01 | R1 Spec/QA | major | 8e1638d8 | 替换测试未进入已解绑清残路径 | 4f2e7453 | closed | 补齐同次留残、单侧缺证及复查时替换矩阵 |
| WGIT-IQA-02 | R1 Spec/QA | major | 8e1638d8 | 无效路径会误报空集 | 4f2e7453 | closed | 正常前缀后损坏、重命名源及两列表模式回归通过 |
| WGIT-IQA-03 | R1 Spec/QA | major | 8e1638d8 | 预览未检验正式入口的迟到响应 | 4f2e7453 | closed | 生产加载器五项测试通过，双内核另验展示 |
| WGIT-IQA-04 | R1 Spec/QA | major | 8e1638d8 | 真实连接断开和查写隔离缺断言 | 4f2e7453 | closed | 写方断开、并发取消、关闭准入和排空回归通过 |
| WGIT-AT-01 | tester | major | 8e1638d8 | 清残及对象替换负例不足 | d99b2cc6 | closed | 同次解绑、失败清单、祖先替换与 Windows 目录连接实测 |
| WGIT-AT-02 | tester | major | 8e1638d8 | 停机竞争和加载器覆盖不足 | d99b2cc6 | closed | 真实连接、组长退出后持管停机与生产加载器复验 |
| WGIT-AT-03 | tester | major | 8e1638d8 | Windows 并发运行偶发 Git 超时 | 4f2e7453 | closed | 空 Job 额外写端稳定复现超时，修复后原失败场景均通过 |
| WGIT-AT-04 | tester | major | d99b2cc6 | 短锁固定时间释放，可能错过首次删除 | 12574195 | closed | 首次重试同步释放且只核对本次计数，原两线程复验 28 项通过 |

## Verification Results

受测分支 `codex/workspace-refactor`。开发集成 `8e1638d8815adc25bf376158b13b2ef8bc515e10`，修复 `4f2e7453dfd4d9bde5fce97f56604eb5ea688ba5`，测试增量 `d99b2cc66eb4032fe5ca5c3385f14711bc3eeb9c`、`12574195a0278a4834dbcba2a2802834d2bb2317`。下表按原独立 tester 的增量验收记录列出 Windows 结果。缺平台或缺少独立实测的子项不计通过。

开发回归证据在 `testing/runs/harden-workspace-git/`。基线加断言或单点退化后，`red1.log` 检出私有登记、取消和超限前缀，`red2b.log` 检出首次缺证、目录消失、抢建、同名替换及旁树丢失，`redcomp.log` 检出补偿吞错，`wp2b.log` 检出空集混淆，`redframe2.log` 检出信封超界。R1 的 `r1red.log` 在修复前检出空 Job 额外写端超时、非法状态路径及提前删除原生会话。修复后对应定向回归通过。Unix 启动登记窗口退化未执行。

独立证据在 `testing/runs/harden-workspace-git/tester/` 及其各提交子目录。首轮 PV1 通过，PV2 68 通过，控制面与协议 227 通过。PV3 和 PV5 出现并发 Git 超时。4f2e7453 复验 PV2 70 通过，控制面工作树 3 通过，节点三套 39 通过，构建通过。该轮全仓检查有三项驱动空闲退出超时，定向 8 项通过。d99b2cc6 双内核 114 首过、2 重试通过，前端单测 194 通过。工作区短锁测试连续两次未观察到重试。另有一次正常创建返回 `CreationUnconfirmed`，后续复跑通过，原因未确定。

最终 Windows 复验 12574195，工作区两线程 28/28 通过（33.30 秒）。`CI=1 npm run check` 退出 0（582.71 秒），`npm run build:rust` 退出 0（12.77 秒）。前端 194 单测通过，双内核 111 首过、5 重试通过，WGIT-006 在两内核均首过。此前失败项本轮均命中通过，tester 四单均已关闭。其余平台及下列缺口仍待补验，集成交付门禁保持 pending。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| WGIT-001 | tester | 4f2e7453 | Windows 部分通过 | 搜索顺序、环境、EOF、非法分支、依赖门禁。未逐条记录全部命令参数 |
| WGIT-002 | tester | 4f2e7453 | Windows 部分通过 | 双流、超限、超时、后代持管、空 Job 读管通过，未逐组合注入所有读管错误 |
| WGIT-003 | tester | d99b2cc6 | Windows 通过 | 真实 Owner 拒绝、单查询取消、写方断开、排队、组长退出后持管停机及重启 |
| WGIT-004 | tester | 4f2e7453 | Windows 部分通过 | 沙箱、列表降级、损坏路径、独立统计通过，部分异常由执行器或解析器单测覆盖 |
| WGIT-005 | tester | 4f2e7453 | Windows 部分通过 | 三态合同、类型变异 2322 与 2578、帧预算通过，临界长请求号为控制面单测 |
| WGIT-006 | tester | d99b2cc6 | Windows 通过 | Chromium 与 WebKit 展示用模拟传输，正式加载器五类迟到响应由单测覆盖 |
| PLAT-023 | tester | 12574195 | Windows 部分通过 | 真实 Git、旁树登记和内容、占用回归，未比对全部管理目录摘要 |
| WGIT-007 | tester | d99b2cc6 | Windows 部分通过 | 抢建、指针损坏、缺目录、列表失败与超限，未穷举跨仓伪造 |
| WGIT-008 | tester | d99b2cc6 | Windows 通过 | 同次解绑清残、同名及祖先替换、目录连接、旁树与外部哨兵 |
| WGIT-009 | tester | 4f2e7453 | Windows 通过 | 真实节点与 Git，受控驱动，派生补偿、并发绑定、延迟提交、硬删顺序及重启 |
| 全部跨平台用例 | tester | 12574195 | not-run | Linux、macOS、Unix 登记前窗口及链接分支无执行环境。真实 Harness、独立安全及供应链专项未签署。保留 2.1 未勾选，不归档 |
