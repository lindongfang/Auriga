# Plan

## Execution Model

基线 4db1fd49。独立 tester 起草，独立 Rust reviewer 检视，coder 实施。

## Parallel Assessment

共享工作区路径和构建产物，编码串行，集成并行验收与检视。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 | none | coder | Cargo.toml、Cargo.lock、crates/desktop、crates/node/tests、clients、.gitignore、.gitleaks.toml、.github、docs、testing（受控脚本与文档）、openspec/changes/archive（仅校验要求的对应来源和断链） | 路径迁移与引用同步 | PV1、PV2 |
| WP2 | SC2、SC3 | WP1 | coder | clients、crates/node/tests、testing | 监听隔离、桌面构建与附着回归 | PV2、PV3 |
| WP3 | SC1 至 SC3 | WP2 | reviewer、tester、主执行者 | openspec/changes/relocate-desktop-shell/plan.md、tasks.md | 集成交付记录 | PV1 至 PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 同步入口 | 双工作区、锁文件和资源 |
| 2 | WP2 | 生命周期 | 原生壳与工作台 |
| 3 | WP3 | 固定提交 | 独立验收 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | node testing/suites/verify-suite.mjs --change relocate-desktop-shell、npm run check:spec | 结构与套件一致 |
| PV2 | npm run build:web、npm run check:web，按 tests.md 验证路径及监听 | 命中非零且断言通过 |
| PV3 | cargo fmt --all --check、cargo build --locked -p auriga-node --bin auri、cargo build --locked -p auriga-desktop、cargo clippy -p auriga-desktop --all-targets --all-features --locked -- -D warnings、cargo test --locked -p auriga-desktop --all-features -- --test-threads=2、git diff --check | 桌面回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Governance] 范围与规格 [Lens-Platform] 启停 | PV1 与契约核验通过 | passed | 4db1fd49 加规划，PV1 通过，R1 零发现。技能原文保留 |
| 集成交付门禁 | 独立 reviewer 与 tester | [Lens-Security] CSP、窗口和附件隔离 [Lens-Platform] 冷启动、附着与路径 [Lens-Contract] 协议保持 | 用例通过且问题闭环 | passed | 审查 passed，R1 → R2 (clean-pass)，0e64a07b 无新增高危。独立验收仍有未执行项；用户确认按当前已完成范围先行归档，未运行项保留 not-run 并转后端重构计划持续跟踪 |

## Main E2E

```yaml
mode: required
```

仓库根目录执行 tests.md。使用隔离目录、测试设备、回环监听和本地模拟服务。保留原工作台，排除 Vue 切换与功能重构。

## Risks

三平台分别记录，缺环境记 not-run，日志存入 `testing/runs/relocate-desktop-shell/`。

## Handoff

干净本地提交交独立验收和审查，不推送。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| RDS-R1-001 | R1 | blocker | 2d4ecae7 | 桌面壳移出 crates 后生产凭据检查漏扫 | 0e64a07b | closed | red.log 复现。R1 复审确认，独立 tester 重测 6 项通过，见 independent-guardrails.log |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| RDS-001、002 | 独立 tester | 2d4ecae7 | passed | Windows 核对唯一性、锁文件和双目录 m3，各 6 项通过。两处 Web 构建复核开发日志 |
| RDS-003 | 独立 tester | 2d4ecae7 | partial | 布局和 Vite 监听 2 项通过，复核正反探针。Tauri 开发自动重建 not-run |
| RDS-004、005 | 独立 tester | 2d4ecae7 | passed | DESK-004、005，独立构建、依赖树、动态导入、17 项依赖规则及进程内模式通过 |
| RDS-006 | 独立 tester | 2d4ecae7 | partial | DESK-002、008 通过。使用现有发布二进制独立跑 DESK-003 各 5 次，冷就绪中位数 1167 ms，热握手 21.7 ms。真实窗口取消关闭与退出续接全流程 not-run |
| RDS-007 | 独立 tester | 2d4ecae7 | partial | 多节点 9 项通过，复核双内核各 57 项日志。未独立重跑浏览器或逐代清点连接与订阅 |
| RDS-R1-001 | 独立 tester | 0e64a07b | passed | 仅改门禁测试和设计记录，增量重测全部 6 项通过 |
| RDS-001 至 007 | 独立 tester | 0e64a07b | not-run | macOS 和 Linux 缺少运行环境 |

受测提交为 2d4ecae7ad716d2be966919bc2f9e1992beb2f4e，增量修复为 0e64a07bc816c73f7716946d7a5e78efbd32347b。Windows 独立测试沿用既有缓存，全特性 26 项通过，3 项默认忽略。另跑 DESK-003，DESK-009 两个真实驱动未执行。日志见 independent-all.log、independent-layout.log、independent-binaries.log。仅回填门禁记录，任务 2.1 保持未勾选。

### Windows x64 开发自测

- RDS-001、002、004、005 通过。152 个文件迁移。根和应用目录构建及 m3 各 6 项通过。默认依赖树、objdump 导入表及显式进程内测试符合预期。全特性 26 项通过，3 项默认忽略，另跑 DESK-003。Node 两组 23 项、发布脚本模拟 8 项、格式与 Clippy 通过。
- RDS-003 临时副本原生和生成目录探针不影响静态检查，移至前端后 ESLint 和 TypeScript 均检出。Vite 实际监听测试通过。缺少 Tauri CLI，原生开发自动重建未验证。
- RDS-006 发布版各 5 次，冷启动首次就绪和总耗时中位数 1209 和 1322 ms，热附着握手中位数 21.9 ms。热窗口就绪单次达 4575 ms，握手指标不代表整窗就绪。DESK-002、008 通过，真实窗口手工退出续接全流程与 DESK-009 真实驱动未执行。
- RDS-007 多节点原生 9 项、前端单测 190 项通过。双内核首轮 5 项 WebKit 经重试通过。第二轮与清空并重建预览目录时间重叠，2 项 Chromium 超时。固定产物后以 2 并发、零重试复跑全部 114 项通过。未逐代采集全部连接与订阅计数。
- macOS 和 Linux 未执行。以上为开发自测，独立门禁另记。
