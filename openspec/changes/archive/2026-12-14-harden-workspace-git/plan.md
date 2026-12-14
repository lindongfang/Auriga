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

合并后 1.5 编码前增量复核 passed。独立 Tech/Sec 与 Spec/QA 已核对共享身份、清理预算及授权、捕获回收、帧长度和字段兼容，tester 更新 WGIT-002、005、008 与 PLAT-023。Vue 旧单 WGIT-IQA-R2-01 单列待处理。

1.5 Windows 开发验证见 testing/runs/harden-workspace-git/backend-six/。red.log 与 red-cleanup.log 记录旧实现的读管错误合并、显式 null 被接受、过期及超深目标仍被删除。pv23.log 四包 356 通过、5 忽略，recovery.log 真实进程取消与超时叠加回收失败通过，node.log 节点隔离、文件沙箱与依赖规则 25 通过。lint3.log、spec3.log 通过。ts-rs 无法解析字段的自定义反序列化属性，显式类型及两项生成物核对通过。未执行前端交互与非 Windows 运行验证。

df95f36a 独立 Windows 增量验收见 tester/df95f36a/time.log。WGIT-R2-TS-07 由 backend-six/red-start.log 复现启动部分成功却丢失回收结果，修正后 reviewfix.log、review-platform.log 通过。WGIT-IQA-15-01 补数字、状态查询错误叠加回收失败、多子项共享重试、授权不可复用、清理后同名重建。另见 reviewdocs.log、detached.log、lint4.log，acl.log 仅对照普通目录观察与绑定前后的 Windows 访问控制描述符。待原审查者复核。



| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 Tech/Sec 与 Spec/QA | [Lens-Platform] 身份与回收 [Lens-Security] 删除证明 [Lens-Contract] 三态与帧预算 [Lens-Frontend] 过期响应 [Lens-Governance] 验收真伪 | PV1 通过且六产物无未闭环高危 | passed | R1 -> R2 (clean-pass)；fcfb0c7d 四项经原审查者核销，2e99d03d 冷审 Tech/Sec 通过，Spec/QA 一项局部遗漏在 4114871e 同会话复核通过 |
| 集成交付门禁 | 独立 Tech/Sec 与 Spec/QA | [Lens-Platform] 实际进程与句柄 [Lens-Security] 误删与越权 [Lens-Contract] 导出样本 [Lens-Frontend] 双内核 [Lens-Governance] 退化证据 | 固定提交独立验收通过且高危闭环 | passed | R1 -> R2 (clean-pass) 仅指检视。8e1638d8 两视角八单由原审查者在 4f2e7453 核销，独立 R2 双视角零新增，原 R2 在 d99b2cc6 和 12574195 复核测试增量通过。fd0bb68d 新增验收断言，8a680b8a、56300d77 和 f0a9d481 由原 R2 同会话复核。4a24dfa6、95c6fcd8 和 82453ef3 双视角增量复核通过。跨平台验收未齐；用户确认按当前已完成范围先行归档，未运行项保留 not-run 并转后端重构计划持续跟踪 |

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
| WGIT-R2-TS-05 | R2 Tech/Sec | blocker | fd0bb68d | 读写文件在 Unix 可能返回 EOF，无法注入读错误 | 8a680b8a | closed | 改为只写且先断言读取失败，原 R2 同会话核销。Unix 仍待实测 |
| WGIT-AT-05 | tester | major | fd0bb68d | 合同客户端验收脚本未声明 Node 全局变量 | 8a680b8a | closed | 显式导入依赖，静态检查与 7 组合同响应复验通过 |
| WGIT-AT-06 | tester | major | 8a680b8a | 环境取证与短超时共用启动预算 | 56300d77 | closed | 分开取证与挂起，保留 120 毫秒截止，两线程沙箱 6/6 通过 |
| WGIT-AT-07 | tester | major | 56300d77 | 输出超限步骤曾超过 4 秒，定向复跑通过 | f0a9d481 | closed | 改为整块写满合法前缀，检查到限标记、再超一字节，仍要求 4 秒内返回 |
| WGIT-USER-01 | 用户 | major | 1f5fdc45 | 合法双向相对指针导致创建确认失败 | 4a24dfa6 | closed | Git 2.56 真实登记、创建、探测和移除通过，两方向经目录连接回退均拒绝 |
| WGIT-USER-02 | 用户 | major | 1f5fdc45 | 完整帧按路径末尾裁剪会先丢变更文件 | 4a24dfa6 | closed | 长请求标识单条预算保留 z.txt，混合宿主响应保留全部 20 项变更 |
| WGIT-USER-03 | 用户 | major | bfc7d0f5 | Windows 短时共享冲突导致创建后归属读取失败 | 95c6fcd8 | closed | 原 tester 八组验证通过，仅重读，add 恰好一次，身份和登记检查保留 |
| WGIT-AT-08 | tester | major | 95c6fcd8 | 首轮 PV5 并发创建第二棵工作树未确认 | 82453ef3 | closed | 原 tester 核销可复现的同仓创建交错。历史首次失败缺少阶段，不能确定触发原因 |

## Verification Results

受测分支 `codex/workspace-refactor`。开发集成 `8e1638d8815adc25bf376158b13b2ef8bc515e10`，修复 `4f2e7453dfd4d9bde5fce97f56604eb5ea688ba5`，测试增量 `d99b2cc66eb4032fe5ca5c3385f14711bc3eeb9c`、`12574195a0278a4834dbcba2a2802834d2bb2317`。下表按原独立 tester 的增量验收记录列出 Windows 结果。缺平台或缺少独立实测的子项不计通过。

开发回归证据在 `testing/runs/harden-workspace-git/`。基线加断言或单点退化后，`red1.log` 检出私有登记、取消和超限前缀，`red2b.log` 检出首次缺证、目录消失、抢建、同名替换及旁树丢失，`redcomp.log` 检出补偿吞错，`wp2b.log` 检出空集混淆，`redframe2.log` 检出信封超界。R1 的 `r1red.log` 在修复前检出空 Job 额外写端超时、非法状态路径及提前删除原生会话。修复后对应定向回归通过。Unix 启动登记窗口退化未执行。

独立证据在 `testing/runs/harden-workspace-git/tester/` 及其各提交子目录。首轮 PV1 通过，PV2 68 通过，控制面与协议 227 通过。PV3 和 PV5 出现并发 Git 超时。4f2e7453 复验 PV2 70 通过，控制面工作树 3 通过，节点三套 39 通过，构建通过。该轮全仓检查有三项驱动空闲退出超时，定向 8 项通过。d99b2cc6 双内核 114 首过、2 重试通过，前端单测 194 通过。工作区短锁测试连续两次未观察到重试。另有一次正常创建返回 `CreationUnconfirmed`，后续复跑通过，原因未确定。

首轮修复后的 Windows 复验 12574195，工作区两线程 28/28 通过（33.30 秒）。`CI=1 npm run check` 退出 0（582.71 秒），`npm run build:rust` 退出 0（12.77 秒）。前端 194 单测通过，双内核 111 首过、5 重试通过，WGIT-006 在两内核均首过。此前失败项本轮均命中通过，tester 四单均已关闭。后续补测及剩余门禁见下文。

### 创建未确认的排查

d99b2cc6 的 `tester/d99b2cc6/check.log` 在正常创建 `replace` 时记录了 `CreationUnconfirmed`。保留夹具的只读复查发现目标目录、索引、分支和 Git 登记均存在。重跑原 `wgit_add_race_replace_and_prune` 用例，4 个进程并发共 100 次全部通过（119.7 秒，`diagnosis/stress.log`）。该轮未启用故障注入。原失败没有阶段信息，磁盘最终状态不足以反推当时失败原因。

fd0bb68d 起，单测构建给出固定阶段标签和捕获错误类别，不记录 Git 输出、路径或命令参数。真实 Git 写盘后分别注入七种失败，覆盖 `add.exit`、`add.execute`、`owner.read`、`list.exit`、`list.parse`、`list.execute`、`list.absent`。每组均验证仅一次 add、无 remove 或 prune、目标哨兵保留。正常对照成功。未将故障注入视为历史问题的自然复现，未放宽删除证明或增加写入重试。

### Windows 补验与剩余门禁

补验提交 `fd0bb68d0f40f9352bf6595ea3eed7fa91c0b829`，`8a680b8a366b151a5af50d6c84adb4a6a2fc8ae9` 复测后，仅修改 DAEM-031 测试，最终受测 `f0a9d481c6e7dd31f85d73ae6a7a57521b722058`。以下沿用原 tester 增量复验。独立证据目录为 `testing/runs/harden-workspace-git/tester/fd0bb68d/` 及同级 `8a680b8a/`、`56300d77/`、`f0a9d481/`。

8a680b8a 的 PV1 单变更检查通过，PV2 75 通过、2 忽略（其中默认截止已单跑，文件列表含探测 5.044 秒，工作树列举 30.003 秒）。PV3 控制面与协议 227 通过，节点默认并发 307 通过、21 忽略。七组宿主帧均命中。两线程沙箱曾未读到环境记录，56300d77 分离环境取证和短时限后通过。该轮输出超限步骤曾超时，原二进制定向复跑通过，未确定原因。

最终 f0a9d481 两线程沙箱 6/6 通过（12.40 秒）。`CI=1 npm run check` 退出 0（571.50 秒），`npm run build:rust` 退出 0（8.54 秒）。前端 194 单测通过，双内核 115 首过、1 重试通过，WGIT-006 双内核首过。原 tester 确认 Windows 验收通过，WGIT-AT-01 至 07 均已关闭，双视角检视通过。

除 PV1–PV5 外，单独运行 `cargo test -p auriga-workspace --locked wgit_default_deadlines -- --ignored --nocapture`，文件计时包含仓库探测。合同桥接需先 `npm run build:web`，仅为 `cargo test -p auriga-node --all-features --locked --test workspace_fs_sandbox wgit_owner -- --nocapture` 设置 `AURIGA_TEST_WGIT_CLIENT=1`，核对 7 条 `WGIT-005 client`。默认运行不执行 JS 桥接。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| WGIT-001 | tester | 8a680b8a | Windows 通过 | 两套反序搜索路径，实收文件和工作树命令参数、工作目录、环境、标准输入和非法分支零启动 |
| WGIT-002 | tester | 8a680b8a | Windows 通过 | 默认截止另跑，等限与多一字节、双流与后代持管。两种读端错误在共用平台捕获层注入 |
| WGIT-003 | tester | 8a680b8a | Windows 通过 | 本机 Owner、写方断开、查询隔离、排队和组长退出后持管停机，Unix 登记窗口另列 |
| WGIT-004 | tester | f0a9d481 | Windows 通过 | 两种视图的真实仓库、未提交仓库、非 Git、故障清单、统计失败时的类型和未知行数、普通文件读取 |
| WGIT-005 | tester | 8a680b8a | Windows 通过 | 长请求号和多字节转义路径。真实宿主响应解码再编码后由合同客户端接收，握手和传输通道用替身，含省略字段对照 |
| WGIT-006 | tester | f0a9d481 | Windows 通过 | Chromium 和 WebKit 模拟传输展示，生产加载器另验五类迟到响应 |
| PLAT-023 | tester | 8a680b8a | Windows 通过 | 真实 Git、短锁与持续占用、失联旁树内容和管理目录逐文件比较、登记与分支保留 |
| WGIT-007 | tester | 8a680b8a | Windows 通过 | 跨仓双向指针及登记伪造、独占指针读失败、缺证拒绝与重启 |
| WGIT-008 | tester | 8a680b8a | Windows 通过 | 同次清残、目标与祖先替换、Windows 目录连接、外部哨兵 |
| WGIT-009 | tester | 8a680b8a | Windows 通过 | 真实节点与 Git，受控驱动，派生补偿、并发绑定、写库超时、硬删顺序及重启 |
| 跨平台验收 | tester | f0a9d481 | not-run | Linux、macOS 缺少独立执行证据，保持 2.1 未勾选 |

### 相对指针与最终帧裁剪增量复验

受测提交 `4a24dfa6cca21ee05023350a12bb2f05645bec1d`。开发记录 `testing/runs/harden-workspace-git/relative-red.log` 在修复前同时检出两项回归。Git 2.56 开启 `worktree.useRelativePaths=true` 后登记和回指均有效，原实现直接比较含上级目录段的路径和规范路径，返回 `CreationUnconfirmed`。历史 d99b2cc6 缺少现场指针及失败阶段记录，原因仍未确定。长请求标识使完整响应只容一条时，原实现从按路径排序的列表末尾删除了已修改的 z.txt。修复后两项通过，见 `pointers.log`。开发自测另通过 PV1、全仓格式与 Clippy、控制面与协议 228 项和 Rust 构建。

Windows 独立 tester 增量证据在 `testing/runs/harden-workspace-git/tester/4a24dfa6/`。PV2 76 项通过，Git 2.56.0.windows.2 确认实际生成双向相对指针，目录连接负例通过。PV3 控制面帧预算 2/2、节点工作树隔离 4/4 和宿主到合同客户端七组响应通过。旧 Git 若输出 `relative paths not-run`，该平台相对指针项不得计通过。原 R2 Tech/Sec 与 Spec/QA 增量复核均通过，零新增问题。未影响的默认时限、前端及全仓检查沿用上文结果，本轮未重跑完整 PV5。

### Windows 创建后只读归属确认

受测提交 `95c6fcd8e41d4f8a8330892d58c169dcf7fcd430`。历史 d99b2cc6 残留夹具复查显示正反指针均为绝对路径且相互匹配。bfc7d0f5 独立 PV5 曾通过，外部独占回指文件可复现相同症状。原实现丢失 I/O 错误分类，首次共享冲突即停止。开发证据位于 `testing/runs/harden-workspace-git/`，`sharing-red.log` 记录首次读取失败，`sharing-pv2.log` 记录修复后结果。`diagnosis/sharing-external.log` 中外部占用 120 毫秒三轮均恢复，700 毫秒负例按预期触发 `owner.sharing`，保留索引和双向指针。此负例故意令原正常创建断言失败，单独记录。

独立证据位于 `testing/runs/harden-workspace-git/tester/95c6fcd8/`。PV2 78 项通过、2 项忽略。共享冲突专项使用真实 Git 与 Windows 独占句柄，验证系统错误 32。正向指针、回指及公共目录指针短锁在第三次尝试恢复，持续占用第五次停止，无效证明一次停止，重读前指针损坏、目录替换和取消均拒绝交付。八组各执行一次 add，零 remove 和 prune，只有成功组在创建后查询一次登记。退避总计最多 260 毫秒，取消在当前等待结束后检查。原 R2 Tech/Sec 与 Spec/QA 增量复核均通过。

首轮 `check.log` 在 `git_worktree_isolation.rs:878` 返回 `CreationUnconfirmed`。原测试程序两线程 4/4 通过，开发单跑失败用例 10/10 通过。历史个案与本次均无失败阶段证据，下次复现需区分 add 执行、目录身份、本地证明及登记查询，仅记录脱敏阶段和错误类别。第二轮遇默认端口占用，备用端口 42917 分步复验通过。端口释放后 `check4.log` 和 `build4.log` 确认原命令 `CI=1 npm run check`（537.96 秒）及 `npm run build:rust`（7.80 秒）均退出 0，前端 194 单测、双内核 116 项首过，含先前失败的并发创建场景在内的 Rust 检查通过。

### WGIT-AT-08 同仓并发与节点阶段诊断

受测提交 `82453ef3a493259c8c66c0c565a3f44f91cf2e1b`。节点测试通过开发依赖启用 workspace 的 test-support，诊断仅打印固定阶段与捕获错误类别。开发日志位于 `testing/runs/harden-workspace-git/`。200 组双客户端创建和 50 组同步启动 add 未自然复现。随后在两条 add 均完成真实 Git 写盘、其中一条尚未返回时，以 Windows 句柄独占该树的 HEAD。另一条最终确认读取整仓登记，Git 成功退出但旁树记录缺少分支或分离状态，严格解析按预期拒绝。修复前 `at08-repeat-red.log` 5/5 命中 `list.parse`。原始 95c6fcd8 失败没有阶段记录，不能据此确认那次也是相同交错。

同一 GitHost 按规范主仓库协调创建，冲突检查至最终确认期间不得交错。不同仓库及宿主互不阻塞，排队超时、取消、停机及释放有单测。未放宽归属证明或重做 add。修复后 `at08-repeat-green.log` 5/5 通过。外部进程不受协调，单独截断登记的负例仍拒绝并保留目标，测试输出先标注预期负例再记录阶段，客户端只收到固定通用错误。

原 R2 Tech/Sec 和 Spec/QA 增量复核通过。原 tester 在 `testing/runs/harden-workspace-git/tester/82453ef3/` 记录 PV2 80 通过、2 忽略，节点两线程 4/4 通过，另跑同仓并发 3/3 通过。每组两条创建各执行一次 add，只有截断负例记录一次 list.parse。初次 PV5 遇 4173 占用，备用端口双内核通过，分次 Rust 检查曾出现两项 DAEM-033 等待超时和一次 README.md 的 HEAD 基线缺失，定向及完整复测均通过。最终默认端口 `check2.log` 的 `CI=1 npm run check` 退出 0（610.54 秒），`build3.log` 的 `npm run build:rust` 退出 0（9.38 秒）。前端 194 单测通过，双内核 113 首过、3 项 WebKit 重试通过，WGIT-006 均首过。

2.1 仍需 Linux 和 macOS 在同一受测提交按 PV1–PV5 实测并由独立 tester 逐例回填。特别核验 Unix 启动登记窗口的失败对照与恢复、进程组和持管后代回收、读错误、符号链接替换、同次清残与受控瞬时占用。新增高危须由原提出者复验。实机 Harness、物理 TPM 和独立安全/供应链专项未签署，按本变更用例范围与驱动替身证据分开记录。

### WP08 诊断传递与 WP09 Windows 偶发回收跟踪

- WP08 从 f252f1fd 验证。真实 Git 退出后注入回收失败，原工作树和文件路径分别退化为 CommandFailed 和 Failed。修正后在业务转换前保留并交付原始分类，确认回收的超时保留原超时语义。节点对外分类不变。证据在 testing/runs/harden-workspace-git/wp08-wp09/ 的 red.log、green.log。注入产生的失败不作为自然复现。
- WP09 保持跟踪。用户报告 Windows 并行运行 wgit_detached_residual_requires_original_and_complete_listing 时首次出现 cause=None、reap=Some(Failed)，后续串行及并行通过。原始完整日志、系统错误和进程存活快照未提供。该组合仅表示捕获未记录执行错误、首次回收未成功，不能据此判定残留或根因。
- Windows 四线程 before-parallel.log、parallel1–3.log、observe1–3.log 中上述目标共 7 次通过。parallel3.log 另有 wgit_file_limits_and_failures_in_both_views 的 status-limit 调用记录为空，该轮含回收注入且文件侧没有阶段日志，未能证明相关。补齐分类后连续三轮 cargo test --locked -p auriga-workspace --lib wgit_ -- --test-threads=4 --nocapture --skip wgit_mapped_reap_failure --skip wgit_partial_start 均通过，每轮 14 通过、1 忽略，未出现回收失败或未确认。后续若再现，保留提交、线程数、用例、固定分类与登记表排空结果，分开记录注入和自然失败。不得自动重放写命令。
