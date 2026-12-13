# Plan

## Execution Model

阶段 7 在工作空间、双轨存储、驱动、控制面与客户端迁移后实施。主执行者按用例对照旧实现并迁移，独立 tester、reviewer 分别验收与检视同一干净提交。

## Parallel Assessment

WP1 和 WP2 共享清单与门禁，串行开发，只有交付门禁并行读同一快照。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 包名、库与 CLI | none | coder | Cargo.toml、Cargo.lock、crates/、commitlint.config.mjs | 无头节点 | PV1 |
| WP2 | SC2、SC3 桌面、内部测试接线与 SDK | WP1 | coder | crates/、docs/、testing/、openspec/、.github/、.gitignore、.gitleaks.toml、README.md、AGENTS.md、clients/、package.json、Cargo.toml、Cargo.lock | 桌面和节点入口及验收 | PV1、PV2、PV3 |
| WP3 | SC1–SC3 独立验收与交付 | WP2 | tester、reviewer | testing/runs/、openspec/changes/ | 同一提交验收和审查 | PV1–PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先验证无头命令 | PV1 |
| 2 | WP2 | 再验证附着和 SDK 隔离 | PV1、PV2、PV3 |
| 3 | WP3 | 固定提交 | PV1–PV3 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 cargo build -p auriga-node --bin auri --locked、cargo test -p auriga-node --test workspace_dependency_rules --locked、以 crates/node/examples/embedded.rs 为工作区外最小消费者，反向编译内部访问器 | 无头、目录锁、统一准入和公开签名 |
| PV2 | 根目录 npm run build:web 后，先 cargo build -p auriga-node --bin auri --locked 和 cargo test -p auriga-node --test mock_acp_harness --test mock_codex_app_server --no-run --locked，再 cargo build -p auriga-desktop --locked、cargo test -p auriga-desktop --locked 和 cargo test -p auriga-desktop --features in-process --locked | 普通与备选依赖、桌面附着和安全 |
| PV3 | 根目录 node testing/suites/verify-suite.mjs --change separate-node-and-desktop、npm run check:spec、git diff --check、npm run check:rust、npm run build:rust、cargo deny check | 全部用例，既有回归、构建、链接及依赖审计通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Governance] 依赖 [Lens-Security] SDK、桌面隔离及准入 | 单变更与全仓规格通过且无未决高危 | passed | 独立 R1 通过，ND-PRE-R1-01 要求从实际构建目录定位产物，单变更与全仓规格通过 |
| 集成交付门禁 | 独立 reviewer | [Lens-Governance] 依赖 [Lens-Security] SDK、桌面隔离及准入 | 独立验收和审查通过，阻断项闭环 | passed | R1 三项销单，R2 点状修复及增量复核通过，598fb413 独立验收及 Release 复测通过 |

## Main E2E

```yaml
mode: not-applicable
reason: pure-refactor
basis: 仅拆分 Rust 内部实现，未改变用户流程
alternative_checks:
  - PV1 节点和命令
  - PV2 桌面验收
  - PV3 全仓 Rust 集成和静态检查
```

## Risks

测试路径误改可能导致空扫描，须核对实际执行数。工作树全量检查使用独立构建目录。

## Handoff

按 openspec/config.yaml 交接干净工作树的 git rev-parse HEAD 与上述范围。有效高危按 R1 销单和唯一 R2 冷审收敛。日志限 testing/runs/separate-node-and-desktop/。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

| ND-PRE-R1-01 | 编码前 reviewer | minor | 编码前 | 固定仓库 target 可能误用旧构建 | WP2 | closed | 改由本轮 CARGO_BIN_EXE_auri-desktop 推导同级及 Release 路径 |

| ND-R1-01 | reviewer R1 | major | 042811bb | 库能调用 CLI 入口 | b3cf1fd8 | closed | 命令只编入二进制，工作区外反向编译通过 |
| ND-R1-02 | reviewer R1 | major | 042811bb | 取消等待导致停机中断 | b3cf1fd8 | closed | 节点任务独占清理，首轮轮询后丢弃等待仍关闭通道并可重启 |
| ND-R1-03 | reviewer R1 | major | 042811bb | 管理停机没有唤醒嵌入节点 | b3cf1fd8 | closed | 真实 auri stop 后身份保持，旧句柄拒接 |
| ND-R2-01 | reviewer R2 | major | b3cf1fd8 | 回复队列已满时停机后旧连接仍能接收 | 7c9cab85 | closed | red-full.log 复现，green-full.log 和独立 embedded_lifecycle 3 项通过，注销与租约清理保留 |
| ND-T-01 | tester | major | 7c9cab85 | subscribe_watch 超过 Clippy 100 行限制 | 598fb413 | closed | 复用订阅上限检查，权限顺序不变，Clippy 重测通过 |
| ND-PERF-01 | 主执行者 | major | 042811bb | 五轮冷启动总耗时中位数 1905.70 ms，空闲重测 1793.15 ms，缩短重试后仍为 1684.38 ms | 598fb413 | closed | 本机握手后并行初始化桌面身份和隐藏窗口，保持两项冷启动及热握手预算 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| DESK-015、018、020、022 | 独立 tester | 042811bb、b3cf1fd8、7c9cab85 | passed | Windows 无头链接、依赖闭包、双配置桌面、附着及权限、工作区检查。首轮 check:rust 按测试目标去重 768 通过、25 忽略。build:rust、deny 四项、规格与差异检查通过。 |
| DESK-016 | 独立 tester | 7c9cab85 | passed | 独立工作区普通依赖示例运行成功，无 test-support，12 个受限接口逐个确认编译失败。 |
| DESK-017 | 独立 tester、主执行者 | 042811bb、b3cf1fd8、7c9cab85、598fb413 | passed | 独立验证争锁、数据库故障恢复、停机回归。主树临时外部应用使用公开 Node 和 Client，隔离配置指向 mock_acp_harness，发送 PERM_ASK。按 Client 的 Error::Goodbye(HostShutdown) 确认停机，未自动批准、模拟进程已退出、同目录重启身份不变，见 combined-final.log。 |
| DESK-022 | 主执行者 | 042811bb | passed | check:web 类型、静态、187 单测及双内核检查，通过重试的 3 项 WebKit 再按单工作线程禁重试复测通过。此后未改前端。 |
| DESK-015–022 | 独立 tester | 598fb413 | passed | Windows check:rust 去重 773 通过、25 忽略、0 失败（含重复 1264 通过、26 忽略）。控制面 164、嵌入停机 3、反向编译 4，普通桌面 18 和进程内 19 各忽略 3，含设备密钥并发测试。build:rust、check:spec、格式、差异通过。见独立树 59-*.log。 |
| DESK-019 | 主执行者 | 598fb413 | passed | Windows x64 普通 Release 实际配套程序，五轮首屏回执、含退出总耗时、热握手中位数分别为 1201.80、1302.47、22.34 ms，空闲另五轮 1224.39、1321.50、21.91 ms。见 release4-smoke.log、idle-final.log。持续任务见 DESK-002/007/008。 |
| DESK-021 | 主执行者 | 598fb413 | passed | 临时空目录启动正式窗口，工作台本机在线，新建会话按钮可用，关窗后仍可通过命令停机。Windows 自动化首次观察到按钮可用的单次耗时为并行负载 2594 ms、空闲 1432 ms，含控件发现开销，区别于 DESK-003 中位数。旧配置和移除参数见 DESK-010。 |
| 平台与外部环境 | 主执行者 | 598fb413 | not-run | 本轮未验证 macOS、Linux、硬件 TPM 专项与真实驱动授权会话。未将忽略的外部环境用例计入自动通过数。 |
