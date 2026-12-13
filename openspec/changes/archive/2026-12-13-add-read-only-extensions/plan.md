# Plan

## Execution Model

阶段 8 由一个开发会话按依赖顺序集成。独立 tester 编写用例、独立 reviewer 编码前审查，交付时在同一干净提交并行复验。

## Parallel Assessment

开发工作包共享类型、授权及集成门禁，串行实施。双视角 reviewer 分别审查技术安全和需求交付。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 接口与双注册 | none | coder | Cargo.toml、Cargo.lock、crates/extension、crates/node/tests、commitlint.config.mjs | 轻量接口、运行管理与依赖门禁 | PV1 |
| WP2 | SC2 授权、事件与存储 | WP1 | coder | crates/protocol、crates/client、crates/control-store、crates/control-plane、clients、合同生成物 | 版本协商、权限、迁移与投递账本 | PV2 |
| WP3 | SC2、SC3 节点装配、恢复和隔离 | WP2 | coder | crates/node、crates/extension、docs、README.md、.github、openspec | 内置扩展、故障回归和说明 | PV3、PV4 |
| WP4 | 全部场景 | WP3 | tester、reviewer | testing/runs/add-read-only-extensions | 验收和审查证据 | PV1–PV4 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先限定外部接口 | PV1 |
| 2 | WP2 | 冻结持久化与授权边界 | PV1、PV2 |
| 3 | WP3 | 仅在节点接线 | PV1–PV4 |
| 4 | WP4 | 固定干净提交 | PV1–PV4 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 cargo test -p auriga-extension --all-features --locked、cargo test -p auriga-node --test workspace_dependency_rules --locked，另用外部项目 cargo run 与 cargo tree -e normal | 仅默认 api 无调度依赖，运行隔离 |
| PV2 | 根目录 cargo test -p auriga-protocol -p auriga-control-store -p auriga-control-plane -p auriga-client --locked | 协商、线上合同、拒权、迁移、重复确认和恢复 |
| PV3 | 根目录 cargo build -p auriga-node --bin auri --locked、cargo test -p auriga-node --test mock_acp_harness --no-run --locked、cargo test -p auriga-node --test read_only_extensions --locked -- --test-threads=1 | 真实入口端到端、重启与故障 |
| PV4 | 根目录 node testing/suites/verify-suite.mjs --change add-read-only-extensions、npm run check:spec、npm run check:rust、npm run build:rust、npm run check:web、cargo deny check、git diff --check | 规格、依赖、三平台 CI 入口、Rust 与跨内核检查 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立双视角 reviewer | [Lens-Security] 权限、恢复和竞态 [Lens-Contract] 协商与事件 [Lens-Governance] 需求映射与隔离 | 单变更、全仓规格及独立审查通过 | passed | 双视角 R1 修订销单，唯一 R2 无新增，14 用例与全仓规格通过 |
| 集成交付门禁 | 独立双视角 reviewer | [Lens-Security] 撤权和持久确认 [Lens-Contract] Rust 与 TS 合同 [Lens-Governance] 真实证据和依赖 | 固定提交全部阻断项关闭 | passed | 96596f34 双视角 R1 销单 -> R2 (clean-pass)，独立增量验收通过 |

## Main E2E

```yaml
mode: required
```

工作区外最小扩展应用和真实 Node SDK 使用独立临时目录。经 Hello 与 LocalOwner 管理命令授权，使用仓库模拟 ACP 进程产生事件，验证扩展接收、断点恢复和撤权。检查同目录重新启动、进程退出，无真实用户数据操作。

## Risks

崩溃与确认并非一个事务。重点验证稳定标识、重启补发、去重及授权世代隔离，外部业务结果不纳入确认。

## Handoff

按 openspec/config.yaml 交接干净 git rev-parse HEAD，读写范围见工作包。证据仅保存在 `testing/runs/add-read-only-extensions/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

| EXT-TS-01、GOV-01 | 编码前双视角 R1 | major | 设计 | 旧授权重放 | 设计与 ROEXT-004 | closed | 同事务幂等、撤权后重放及回滚 |
| EXT-TS-02、GOV-02 | 编码前双视角 R1 | major | 设计 | 延迟入队可能扩大受众 | 设计与 ROEXT-005、014 | closed | 产生时冻结受众，入队复核原世代 |
| EXT-TS-03 | 编码前技术 R1 | minor | 设计 | 迁移计划表述过期 | ADR-0039 | closed | 分开描述无渠道和已提交 |

| EXT-INT-TS-01 | 技术安全 R1 | major | 54658fad | 撤权与开始回调竞争 | 96596f34 | closed | 互斥复核、在途取消 |
| EXT-INT-TS-02 | 技术安全 R1 | major | 54658fad | 空闲断开误报失败 | 96596f34 | closed | 三种会话终态 |
| EXT-INT-TS-03、EXT-T01 | 技术安全 R1、验收 | major | 54658fad | 无人在线或提交延迟时重复发布扩大受众 | 96596f34 | closed | 发布游标、三方竞争 |
| EXT-QA-01、EXT-QA-02 | 需求交付 R1、验收 | blocker | 54658fad | 生产链路覆盖不足 | 96596f34 | closed | 真实节点接收与崩溃恢复、分类、三方和备份 |
| EXT-QA-03、EXT-T02 | 需求交付 R1、独立验收 | major | 54658fad | 生产渠道和恢复验证缺口 | 96596f34 | closed | 真实节点广播、冻结、迟到确认和恢复 |
| EXT-QA-04 | 需求交付 R1 | major | 54658fad | 可选字段合同不一致 | 96596f34 | closed | 双向类型与线上样本 |
| EXT-QA-05、EXT-INT-TS-04 | 双视角 R1 | major | 54658fad | 撤权统计陈旧 | 96596f34 | closed | 同事务重算、回执重放 |
| EXT-DEV-01 | 开发回归 | major | 54658fad | 查询与变更同键未冲突 | 96596f34 | closed | 双向冲突回归 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| PV1–PV4 初验 | 独立 tester | 54658fad | blocked | Windows check:rust 分阶段汇总 1277 通过、26 忽略（有重复），build:rust 通过，runtime.rs 有两项预期 lint 未触发。外部最小消费者、5 项负向导入、依赖门禁及 cargo deny 通过。上表阻断由增量复验关闭。 |
| ROEXT-001–014 受影响范围 | 独立 tester | 96596f34 | passed | Windows 66 项通过，含节点 7、调度 2、控制面 1、控制库 4、协议 38、依赖门禁 14。真实节点、模拟 ACP、控制库、进程确认前退出重投、同机恢复及三方竞争。其余未变范围沿用初验。日志 testing/runs/add-read-only-extensions/tester-96596f34 和 tester-54658fad。 |
| PV2、PV3、PV4 | 开发回归 | 96596f34 | passed | 工作区全特性全目标 clippy、格式、控制面 165、控制库 4、协议 38、扩展运行和节点 9 项通过。check:web 单元 187，双内核 110 首次通过，4 项 WebKit 重试通过。两个工作进程关闭重试后完整复测 114 项通过，见 web-final.log 和 web-bounded.log。 |
| 环境及组合边界 | 独立 tester | 96596f34 | not-run | macOS、Linux、真实模型、跨机与清除失败的扩展恢复组合、完整敏感标记扫描未验证。三方竞争采用手动发布的完成事件，审批测了待决及取消，未逐步复现批准后超时重投。可信扩展须避免在 panic 中包含敏感值，测试进程的默认 panic hook 可打印合成异常。未验证外部通知服务送达。 |
