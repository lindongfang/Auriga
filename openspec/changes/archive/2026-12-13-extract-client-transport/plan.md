# Plan

## Execution Model

根据迁移计划在接口稳定后并行准备。主执行者按用例对照旧实现并迁移，独立 tester、reviewer 分别验收与检视同一干净提交。

## Parallel Assessment

WP1 和 WP2 共享清单与门禁，串行开发，只有交付门禁并行读同一快照。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 本机与远程传输、桌面接线 | none | coder | crates/client/、crates/host/、crates/platform/src/ipc.rs、crates/remote-gateway/（仅测试观察）、Cargo.toml、Cargo.lock | 独立传输 | PV1 |
| WP2 | SC2、SC3 独立协议调用和重连 | WP1 | coder | crates/client/、crates/host/、docs/、testing/、openspec/changes/、README.md、commitlint.config.mjs | 请求匹配与按流恢复 | PV2、PV3 |
| WP3 | SC1–SC3 独立验收与交付 | WP2 | tester、reviewer | testing/runs/、openspec/changes/ | 同一提交验收和审查 | PV1–PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先验证独立消费者与依赖范围 | PV1 |
| 2 | WP2 | 再验证独立客户端与恢复 | PV1、PV2、PV3 |
| 3 | WP3 | 固定提交 | PV1–PV3 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 cargo test -p auriga-host --features desktop-shell --test m3_desktop_shell --test m4_desktop_multinode_and_remote_mode --test workspace_dependency_rules --locked | 本机握手、远程固定、附着与依赖 |
| PV2 | 根目录 cargo test -p auriga-client --locked 及 cargo test -p auriga-host --features desktop-shell --test m5_remote_notifier_and_hpke --test mock_acp_harness --locked cltr_007 和工作区外独立消费者 | 身份核对、命令、订阅与游标恢复 |
| PV3 | 根目录 node testing/suites/verify-suite.mjs --change extract-client-transport、npm run check:spec、git diff --check、npm run check:rust、npm run build:rust、cargo deny check | 全部用例，既有回归、构建、链接及依赖审计通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 帧与游标 [Lens-Governance] 依赖 [Lens-Security] 授权 | 单变更与全仓规格通过且无未决高危 | passed | CLTR-R1-01 经 R1 销单，唯一 R2 冷审零新增问题 |
| 集成交付门禁 | 独立 reviewer | [Lens-Security] 连接隔离 [Lens-Governance] 依赖 [Lens-Contract] 帧与恢复 | 独立验收和审查通过，阻断项闭环 | passed | 2979da2dd4f5cfc2b585bef4ea383fd08e2a1197 独立增量复验通过，R1 销单，R2 冷审零发现 |

## Main E2E

```yaml
mode: not-applicable
reason: pure-refactor
basis: 仅拆分 Rust 内部实现，未改变用户流程
alternative_checks:
  - PV1 桌面双通道与依赖图
  - PV2 独立调用与授权恢复
  - PV3 全仓 Rust 集成和静态检查
```

## Risks

测试路径误改可能导致空扫描，须核对实际执行数。连接只使用隔离测试节点。工作树全量检查使用独立构建目录。

## Handoff

按 openspec/config.yaml 交接干净工作树的 git rev-parse HEAD 与上述范围。有效高危按 R1 销单和唯一 R2 冷审收敛。日志限 testing/runs/extract-client-transport/。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| CLTR-R1-01 | R1 reviewer | major | 编码前 | 缺少单项拒绝隔离 | CLTR-005 | closed | R1 复核，R2 通过 |
| CLTR-INT-R1-01 | reviewer | blocker | e606d2a5 | 中继空快照不足以证明授权密文和零越权帧 | 88e27895 | closed (fixed) | 真实审批提醒解密和入口计数 |
| CLTR-INT-R1-02 | reviewer | major | e606d2a5 | 恢复测试绕过公开调用 | 88e27895 | closed (fixed) | 真实管道多流恢复、取消和降权 |
| CLTR-INT-R1-03 | reviewer | major | e606d2a5 | 对端停读后写入任务可能不退出 | 88e27895、2979da2d | closed (fixed) | 持续停读，回收后才释放对端，原审和 R2 通过 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| CLTR-001–006 | 独立 tester | 2979da2d | passed | Windows 客户端 7+1、格式和 Clippy 通过，2979da2d/。88e27895/ 另有独立对端 5 项、外部消费者编译及 E0451、平台 43 过 1 忽略、网关 6 项 |
| CLTR-007 | 独立 tester | 88e27895 | passed | 真实本机和远程节点 2 项，含中继触发、授权解密和双端计数，88e27895/ |
| CLTR-008 | 独立 tester | 88e27895 | passed | PV1 自动化 23 过、3 忽略，含干净目录 DESK-004，88e27895/ |
| PV3 | 独立 tester | e606d2a5 | passed | 首次并行遇文件占用，串行 check-rust-serial.log 累计 1246 过、26 忽略，含重复。构建、规格及 deny 通过，后续按上述范围增量验证 |
| 其他环境与交互 | 独立 tester | 2979da2d | not-run | macOS、Linux、桌面真实窗口操作和显式环境探针未执行 |

开发侧 Windows 通过客户端 4 项、拒绝伪造文档编译 1 项、仅路径依赖的工作区外消费者编译、真实本机与远程节点和中继组 4 项、依赖 12 项。桌面本机与远程 10 项通过，3 项忽略。开发目录有被忽略的旧权限文件，DESK-004 留给干净工作树复验。桌面帧桥按原约定允许负向测试显式发出重复 Hello，由控制面拒绝并断开，Rust 独立调用层不接受重复握手。
