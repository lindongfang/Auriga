# Plan

## Execution Model

独立 tester 编制验收，独立 Tech/Sec 和 Spec/QA 双视角审查，coder 按来源串行移植。工作树 codex/desktop-client-node-boundaries，起点 0603e4e4。固定源 11e02c3b，不移动 main。

## Parallel Assessment

多个提交交叠协议、Node 装配和工作区配置。按父版本顺序单线程改动，同一快照的独立检视与测试并行。Web 构建与预览验收串行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2 | none | coder | docs、crates、Cargo.toml、Cargo.lock、clients/apps/desktop/src-tauri、testing、openspec/changes/archive | #577、#581 文档、平台与驱动 | PV1、PV2 |
| WP2 | SC1、SC3、SC4 | WP1 | coder | crates、clients、schemas/protocol/v1、Cargo.toml、Cargo.lock、package.json、docs、testing、openspec/changes/archive、openspec/changes/verify-transcript-real-environment | #582、#578 历史、回执、协议、旧入口最小兼容和 TSREF-004 投影回归 | PV1、PV3、PV4 |
| WP3 | SC1、SC2、SC4 | WP2 | coder | .github/workflows/ci.yml、clients、schemas/protocol/v1、crates、Cargo.toml、Cargo.lock、docs、testing、openspec/changes/harden-workspace-git、openspec/changes/integrate-main-backend | #584、#583 CI 与工作区、兼容测试及移植清单 | PV1 至 PV5 |
| WP4 | SC1 至 SC4 | WP3 | tester、reviewer、主执行者 | openspec/changes/integrate-main-backend/plan.md、tasks.md | 独立验收与审查 | PV1 至 PV5 |

各包以设计表限定的源差异和必要适配为限，不引入 Vue 目录、专属测试和依赖。长期规格与长期套件按归档流程同步，不提前覆盖长期行为或冒用原验收。

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 历史依据和平台原语 | 驱动与进程回收 |
| 2 | WP2 | 历史先于回执 | 协议样本、恢复和独立构建 |
| 3 | WP3 | 叠加 CI 与工作区变更 | 对照六个源提交，核验冲突和排除项 |
| 4 | WP4 | 固定受测提交 | 独立复验与审查 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change integrate-main-backend、npm run check:spec、git diff --check | 结构、增量、用例和来源清单一致 |
| PV2 | cargo test --locked -p auriga-platform -p auriga-harness-runtime -p auriga-harness-protocol、cargo test --locked -p auriga-node --test harness_governance_rules --test harness_governance_d1_d11_e2e | 进程回收与线缆断言，真实驱动另记 |
| PV3 | cargo test --locked -p auriga-control-store -p auriga-transcript-store -p auriga-protocol、cargo test --locked -p auriga-node --test storage_integration --test node_layer_rules --test workspace_dependency_rules | 双库、协议、分层、负例及主线专项用例 |
| PV4 | npm run build:web、cargo test --locked -p auriga-client、cargo test --locked -p auriga-desktop --all-features、npm run check:web | 另跑 cargo build --locked -p auriga-client --no-default-features，再分别附加 --features local 和 --features remote，双内核命中非零，原生壳和共享契约回归 |
| PV5 | cargo test --locked -p auriga-workspace、npm run check、npm run build:rust、git diff --check 0603e4e4 HEAD | 三平台、临时 Git 仓库、全量编译测试、CI 分级与路径检查 |

从根目录执行。WP1 主验 IMB-004 至 012，WP2 主验 IMB-013 至 026，WP3 主验 IMB-001 至 003、027 和 028，WP4 独立验收全部用例。按 tests.md 补充专项命令、可重复负例和超时断言。涉及安全、协议或状态机的修复先在隔离夹具复现失败，保留失败及修复证据，不用跳过、空测试或静态检查代替运行结果。

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | Tech/Sec 与 Spec/QA | [Lens-Platform] 监督与 Git 归属 [Lens-Security] 权威与隔离 [Lens-Contract] 线格式与两库 [Lens-Harness] 零覆写 [Lens-Frontend] 旧入口兼容 [Lens-Governance] 来源与验收 | PV1 及两视角审查收敛 | passed | 0603e4e4 加本变更。PV1 通过，IMB-QA-01 已关闭，Tech/Sec 与 Spec/QA 均 R1 → R2 (clean-pass) |
| 集成交付门禁 | 独立 tester 和双视角 reviewer | [Lens-Platform] 回收 [Lens-Contract] 重放与恢复 [Lens-Security] 准入 [Lens-Harness] 线缆 [Lens-Frontend] 双内核 [Lens-Governance] CI 与排除项 | 同一干净提交验收和审查闭环 | passed | 双视角审查 passed，R1 三项及 R2 出口②两项均由原审查人复核关闭，最终受测 84d38893。独立验收仍有未覆盖项；用户确认按当前已完成范围先行归档，未运行项保留 not-run 并转后端重构计划持续跟踪 |

## Main E2E

```yaml
mode: required
```

临时宿主目录和隔离 Git 仓库，用 auri、独立 Client 和现有 auri-desktop 验证本机与远程链路、重启与恢复。使用回环地址和测试设备。结束核对进程、监听、锁及临时资源释放。外部真实驱动、模拟驱动和原生窗口分别取证。

## Risks

WP2 核对旧入口 ConversationCanvas.tsx 定位逻辑是否受复用键影响，区分投影与视图证据。不修改真实数据。记录未执行项及平台差异，日志仅存 `testing/runs/integrate-main-backend/`。遇到必须依赖排除项、改写权威或不可兼容行为时停手确认。

## 移植记录

- #577 1e0a75bb 对照后无净变更。六份文档在 0603e4e4 已含相同内容，保留 Node 路径、职责补充及 ADR-0042、0043，避免重复插入展示库章节。

- #581 e20b27c2 平台和驱动按现有分层适配。Node 沿用平台脱敏封装。独立远程 Client 不引入平台依赖，配对封装同样改为私有字段。保留本分支远程池和附着退避。

WP1 在 Windows 通过平台及两项 Harness 库测试、全目标全特性检查、驱动治理和进程恢复。进程恢复最初选中旧模拟驱动，先以 cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --no-run 重建，再跑 6 项通过。外部实机与其他平台另验。

- #582 45d15eef 迁入 Node 分层、双库、共享契约和宿主桥接。排除 Vue、TimelineIndex、#579 的审批专属测试及相关 UI 夹具。TSREF-004 原先两条合为 historyxxx，修复后两条独立。Windows PV3 与桌面合计 194 项通过，单测 199、双内核 114 项通过。旧网关夹具裸文件返回 404，改用登记附件后网关 11 项及 TSREF-007 双宿主签名恢复通过。旧视图待办定位仅用 itemKey，视图歧义留待 Vue 验收，不作为共享投影证据。

- #578 be64671d 控制库 v9、分层回执与共享请求号移植到现有工作台及文件读取，排除 Vue 调用点。跨启动测试先复现重复请求号，再验证两次独立编号。旧预览改用重新查询的会话摘要。Windows 双库、协议、Client 和 Node 定向 431 项通过，Client 无默认特性、local、remote 构建和桌面回归通过。单测 201 项、双内核修复后零重试 114 项通过，Clippy 通过。

- #584 2141ae29 变更识别、Rust 与双内核分工、主线性能分级及 CI 并发。保留独立消费者检查。工作台已有单次构建，沿用现有脚本，排除 Vue 基准和指南。YAML 解析及任务检查通过，远程 CI 未运行。

- #583 11e02c3b 移植受管 Git、工作树归属与清理、文件清单协议到现有 Node 分层。保留 harden-workspace-git 原始验收上下文，WGIT-006 的 Vue 交互暂缓，原主线验收不计入本分支。#579 整项排除，含审批重启、桌面退避及 Vue 专项。Windows 真实 Git 默认期限、Rust 构建、六种独立消费者构建通过。IMB-028 共享客户端先复现接收非法 null，修复后文件沙箱 6 项、单测 202 项、双内核 114 项通过。ts-rs 警告无法解析自定义反序列化，已核对生成的可选布尔与解码测试。PV1 通过，PV5 全仓运行结果交接后汇总。

## Handoff

受测提交 84d38893e411a2d924339cccbfe9f1f79c39abd6，开发基线 0603e4e4。交付门禁待补独立实测，用户确认按已完成范围归档（未运行项保留 not-run），不推送。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| IMB-QA-01 | Spec/QA R1 | major | 0603e4e4 | #582 跨执行复用键用例依赖排除项 | 规划修订 | closed | WP2、IMB-018、设计改用既有投影接口，双视角 R1 复核销单，执行证据已验证 |
| IMB-TECH-01 | Tech/Sec R1 | major | 2cb77a21 | 附件停读阻塞退出 | 8a0c0fa2 | closed | redtech.log 超时，greenTech.log 中断与超时均通过 |
| IMB-QA-02 | Spec/QA R1 | major | 2cb77a21 | 工作台同名执行误写 | 8a0c0fa2 | closed | redqa.log 错写，greenQA.log 双锚点通过 |
| IMB-QA-03 | Spec/QA R1 | major | 2cb77a21 | 同轮续读位置丢失 | 8a0c0fa2 | closed | redqa.log 未保存，greenQA.log 主子独立续读通过 |
| IMB-TECH-02 | Tech/Sec R2 | major | 8a0c0fa2 | 预览拼接不连续正文 | 84d38893 | closed | red2.log 复现 previewtail，green2.log 通过 |
| IMB-QA-04 | Spec/QA R2 | major | 8a0c0fa2 | 换代后子页位置未清 | 84d38893 | closed | red2.log 复现，green2.log 验证换代与迟到主子页 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| SC1 至 SC4 | 独立 tester | 2cb77a21 | partial | Windows 独立执行 247 项通过，完整 11、部分 16、未执行 1。开发全仓 npm run check 通过，见 testing/runs/integrate-main-backend/all4.log。修复后另做增量复验 |
| IMB-012、018 | 独立 tester | 8a0c0fa2 | passed | 三项修复定向通过，tester-r2-{node,desktop,unit}.log 共 206 项，含主子续读和附件停读。原审查人复核销单，不扩大完整场景覆盖 |
| PV1 至 PV5 增量 | 开发 | 8a0c0fa2 | passed | greenQA.log 204 单测与 114 双内核，greenTech.log 附件及 Clippy，delta8.log 网关、分层、文件沙箱和 Desktop 共 67 通过、3 忽略及 Rust 构建。格式、规格、基线差异检查通过 |
| IMB-018、019、022 增量 | 独立 tester | 84d38893 | passed | tester-84d38893-web.log，静态 14 项、单测 206 项及双内核 114 项，复验正文修订、换代与旧页拒绝。其余范围继承前轮证据，未再全跑 Rust |

### 独立验收范围

Windows 首轮以 tester-rust.log、tester-unit.log、tester-tsref007.log、tester-isolated.log 和全仓日志交叉核对。增量复验与首轮有重叠，不相加计数。归档来源和 harden-workspace-git 原记录不作为本分支实测。

| IMB 编号 | 结果 | 已有证据与剩余范围 |
| --- | --- | --- |
| 013、015、018、021 至 028 | Windows 范围完整 | 48 种请求和响应，重放隔离、主子万项与双锚点、展示库拒收与恢复、归属清理、受管 Git 和文件清单三态 |
| 001 至 003 | 部分 | 六来源和排除项、六消费者、分层、双宿主签名恢复已核。缺全冲突逐块独立核查、三入口双实例竞态和跨平台 CI |
| 004 至 008 | 部分 | 进程池饱和、回收和权限覆盖。缺首等待取消、大量已接管实例、双宿主复合故障、Unix 权限和迟到副作用全矩阵 |
| 009、010、012 | 部分 | 脱敏、受控驱动、附件和停读已核。缺全程环境与出站组合、桌面轮询和跨实例持锁重启 |
| 011 | not-run | 未使用真实外部 Codex 或 ACP 账户发起模型请求 |
| 014、016、017 | 部分 | 回执、改名、控制库升级已有自动化。缺真实双窗口重启加迟到确认、多主体并发及隔离旧样本全矩阵 |
| 019、020 | 部分 | 详情分段、撤权、单订阅及双宿主签名恢复已核。缺错位错误子码全矩阵、真实帧界限叠加迟到与超时 |

未执行 Linux、macOS、远程 CI、独立供应链审计和重型性能验证。待专用环境补测，原生窗口端到端与浏览器双内核分开取证。Vue 适配、#579 独有审批及退避另项。
