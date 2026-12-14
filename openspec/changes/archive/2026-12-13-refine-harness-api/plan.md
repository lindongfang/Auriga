# Plan

## Execution Model

基于 3150544e，在 codex/harness-api-contract 独立工作树串行开发，保留交接的三份文档。tester 独立起草用例。两项规范检查及独立 reviewer 放行后 coder 开工，集成门禁绑定干净本地提交。用户随后授权推送功能分支并在 CI 通过后经 PR 合并。

## Parallel Assessment

四阶段共用驱动接口及测试，按顺序推进。集成后独立验收与检视并行，均不继承开发对话。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 兼容、虚报和泄漏基线 | 无 | coder | crates/harness-api、crates/harness-runtime | 消费者和负例 | PV1 |
| WP2 | SC1、SC2 三项前置契约 | WP1 | coder | crates/harness-api、crates/harness-runtime、crates/node、crates/control-plane | 声明、两路报告与恢复 | PV2 |
| WP3 | SC3 四项操作 | WP2 | coder | crates/harness-api、crates/harness-runtime、crates/node、crates/control-plane | 分项转发及拒绝 | PV2 |
| WP4 | SC4 会话与内容 | WP3 | coder | crates/harness-api、crates/harness-runtime、crates/node、crates/control-plane、docs/architecture/backend | 隔离、结构化内容与脱敏 | PV1、PV2、PV3 |
| WP5 | SC1 至 SC4 集成 | WP4 | tester、reviewer | openspec/changes/refine-harness-api | 独立结论 | PV1 至 PV4 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 固定旧消费者 | PV1 |
| 2 | WP2 | 三项前置全部通过后才扩展 | PV1、PV2 |
| 3 | WP3 | 依赖有效能力 | PV1、PV2 |
| 4 | WP4 | 核对旧事件消费 | PV1 至 PV3 |
| 5 | WP5 | 固定集成版本 | PV1 至 PV4 |

## Project Verify

按用户确认拆分验收范围。本次集成以 Windows 受控驱动、真实运行库和控制面测试、进程替身实收、独立消费者、治理与依赖门禁、独立审查及验收为准。PV3 的真实双轨 HAPI-011、跨平台实机及独立供应链等未完成证据转入[后续变更 verify-harness-api-live](https://github.com/lindongfang/Auriga/blob/0a35c160199771456e131764cb079c4ce8de648e/docs/plans/backend-refactor/harness-api.md#L199)。保留全部用例和历史失败记录。CI 另行检查多平台构建与测试。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 cargo test -p auriga-harness-api --locked 与 cargo run -p auriga-harness-api --example independent --locked，独立包 cargo run --locked | HAPI-001、HAPI-009 旧源码可用，交互双确认 |
| PV2 | 根目录 cargo test --locked -p auriga-harness-runtime -p auriga-control-plane -p auriga-node | HAPI-002 至 HAPI-009、HAPI-012 逐项复核计数、隔离和失败路径 |
| PV3 | 根目录按 testing/guides/driver-conformance.md 运行一致性、依赖与治理命令，按 testing/guides/harness-verification.md 运行实机检查 | HAPI-001、HAPI-010、HAPI-011 分平台核对实收与回收，缺环境记 not-run |
| PV4 | 根目录 node testing/suites/verify-suite.mjs --change refine-harness-api、npm run check:spec、git diff --check | 全部用例关联有效，无格式错误 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Harness] 零覆写及唤醒 [Lens-Contract] 兼容与报告 [Lens-Security] 权限与隔离 | PV4 通过，R1 无有效高危或完成 R2 收敛 | passed | R1 独立 reviewer，3150544e 加六份产物与三份交接文档，PV4 通过，零发现，无需 R2 |
| 集成交付门禁 | 独立 reviewer 与 tester | [Lens-Harness] 真实线缆 [Lens-Platform] 进程回收 [Lens-Security] 泄漏 [Lens-Contract] 老消费者 | 固定版本独立复验并关闭高危，必要时 R2 收敛 | passed | 7be27aea 合入主线后独立 tester 复验通过，独立 reviewer 零发现。原 R1 -> R2 (clean-pass) 闭环在本次复审中未见回退。限已拆分的受控验证范围 |

## Main E2E

```yaml
mode: required
```

从真实 ingress 握手经会话控制面、节点桥接至独立实例或受管进程，实机另行验证。使用临时数据库、隔离目录及回环随机端口，核对进程树回收和共享路由存活。

## Risks

旧布尔无法区分未知与否定，必须核对重复调用。建连已消费与原生持久化独立判断，分别验证建连消费后丢失和原生保留。真实环境缺失不能用替身代签。

## Handoff

交接本目录六份产物、规则、git rev-parse HEAD 与干净状态。以本地分支受测提交交接，发现问题按原提出者复验，修复后重新绑定提交。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1-HAPI-01 | R1 reviewer | major | 519e60e2 | 失效历史配置阻断恢复 | 43bc8a21 | closed | 原 reviewer 增量核验 |
| R1-HAPI-02 | R1 reviewer | major | 519e60e2 | 跨目录分叉重复确认 | 71af6523 | closed | 原 reviewer 增量核验 |
| R1-HAPI-03 | R1 reviewer | major | 519e60e2 | 已知默认配置回填 | 71af6523 | closed | 原 reviewer 增量核验 |
| R1-HAPI-04 | R1 reviewer | major | 519e60e2 | 未确认模型与结构化入口 | 71af6523 | closed | 原 reviewer 增量核验 |
| R1-HAPI-05 | R1 reviewer | major | 519e60e2 | 执行明确否定后重复请求 | 71af6523 | closed | 原 reviewer 增量核验 |
| R1-HAPI-06 | R1 reviewer | major | 519e60e2 | 删除结果过早投影 | 71af6523 | closed | 原 reviewer 增量核验 |
| T-01 | tester | major | 519e60e2 | 结构化入口绕过协商 | 71af6523 | closed | 独立 tester 复测 |
| R2-HAPI-01 | R2 reviewer | major | 43bc8a21 | 延迟创建可能下发新确认的默认项 | ffdb10e8 | closed | R2 同会话复核及 tester 复测 |
| P0-1 | 用户复核 | major | 2d1dff60 | 首次恢复漏查实例明确否定 | 29bbafe2 | closed | HAPI-002 独立复验，R2 核查 |
| P0-2 | 用户复核 | major | 2d1dff60 | 拒绝后仍发布支持或重复下行 | 29bbafe2 | closed | HAPI-007 独立复验，R2 核查 |
| P1-1 | 用户复核 | major | 2d1dff60 | 同代旧结果污染新绑定 | 29bbafe2 | closed | HAPI-003 独立复验，R2 核查 |
| R1-BIND-01 | R1 reviewer | major | 29bbafe2 | 无根创建误清列举否定、并发匿名创建冲突 | e8c76514 | closed | 原 reviewer 销单，tester 独立复验，R2 无新增问题 |
| CAP-P1-01 | 用户复核 | major | 68f98d58 | 活跃绑定占满空闲缓存后阻止创建、恢复和协商 | ea698c3a | closed | 独立 tester 增量复验，R1 reviewer 零发现 |

## Verification Results

### 归档前集成验收

独立 tester 与 reviewer 在干净的 7be27aeafa81e5a6ee6315f9f693a5ee7956ff6b 并行验收和复审。受控范围通过，取代下方各历史快照的待交付状态。合入主线 05a0be30 带入的 ACP 授权错误和审批通知代码与主线一致，独立审查无新增发现。

- Windows 四包完整回归 598 通过，0 失败，21 忽略。包含一致性 7、治理 14、依赖 15。双轨进程替身核验启动参数、零覆写和取消隔离，回收 14 个进程。两条创建路径、恢复、明确否定、重绑和超出空闲容量的在途请求均通过。
- 两个示例和独立消费者运行成功，冻结源文件与 3150544e 一致，旧字段和事件穷举匹配编译通过。PV4 三项通过。脱敏日志在 testing/runs/refine-harness-api/ 下，前缀 accept-7be27aea。
- HAPI-011 真实双轨、跨平台实机、完整跨节点权限和外发哨兵矩阵、独立供应链复核仍待后续变更。历史真实回合失败未改判。以下按旧受测快照保留记录。

### 活跃绑定容量整改

受测版本为 codex/harness-api-contract 的 ea698c3a428a51103f5a96e25088a772e5ba45af。Windows 受控共享驱动。修复前同时持有 1024 个会话句柄，额外创建和恢复均返回 InternalUnavailable，第 1025 个在途协商也遭拒绝。

- 修复后额外创建、恢复均成功，原会话的明确否定仍只下行一次。1025 个不同作用域的协商同时挂起，重复请求共用原探测。取消后重试总计 1026 次探测。1075 个活动作用域释放后空闲缓存保持 1024 项，旧持有者退出不污染新世代。
- 独立 R1 审查无发现，独立 tester 的 23 项工厂检查和 PV4 通过。运行库全包 105 项、节点驱动一致性 7 项、治理 14 项、依赖 15 项均通过，工厂检查包含在运行库全包内。格式及四包全目标全特性严格 Clippy 通过。记录在 testing/runs/refine-harness-api/ 下的 capacity-runtime.log、capacity-node.log 和 accept-ea698c3a 前缀日志中。
- 本轮未做真实进程容量压测，未复跑全部跨节点和跨平台矩阵。下述历史全量回归归属各自受测提交。原集成门禁 2.1 保留。


### 能力整改增量复验

本地分支 codex/harness-api-contract 的受测提交为 e8c765147e0e6b65c2660ba2ca15084c062f1730。Windows，测试使用受控驱动。三项原问题先在 2d1dff60 上复现。R1 补充的两条回归在修改前分别出现重复探测和第二个句柄打开失败。

- 29bbafe2 独立 tester 验证 61 项，覆盖 API、工厂、节点桥、控制面摘要和配置、驱动一致性、治理与依赖。两次被明确否定的固定恢复共零下行，未知恢复允许一次尝试。分叉和会话操作拒绝后同一绑定各只下行一次，权限和临时错误不撤销能力。同代重绑和配置换代均隔离旧分叉的晚到结果。
- e8c76514 独立 tester 增量复跑工厂 20 项及 PV4 均通过。无根创建前后列举仅协商一次，匿名句柄相互隔离，换代后过期创建被拒绝。原 R1 复核关闭 R1-BIND-01，独立 R2 静态收敛审查零发现。日志在 testing/runs/refine-harness-api/ 下，前缀 accept-29bbafe2 和 accept-e8c76514。
- 最终版本四包 cargo test --offline --locked --no-fail-fast（测试线程数 2）通过 594 项，失败 0 项，忽略 21 项，记录为 binding-e8c76514.log。前一轮并行构建期间节点文档测试找不到运行库文件，最终整轮单独运行通过。独立示例 independent、registered 和冻结旧消费者均运行成功。四包全目标全特性严格 Clippy、格式及规范检查通过。前述各组覆盖重叠，不累加。
- 本次只验收三项整改和关联回归，未补齐真实双轨多轮、macOS、Linux 与独立供应链证据，沿用下述 2.1 限制，未归档、未推送。

### 前次集成记录


受测版本为本地 `codex/harness-api-contract` 分支 `ffdb10e8474af8531fb3b863a11423195c114d39`。Windows，Cargo 1.98.1。原始记录位于 `testing/runs/refine-harness-api/`。下表只记录实际覆盖，不将局部检查当成整项跨平台验收。

- 基线 3150544e 的独立示例在单独 Cargo 工作区运行。改动前的回归断言复现旧 open 接收无法报告的非空补丁以及配置调试输出包含哨兵。
- 最终版本执行 `cargo test --locked -p auriga-harness-api -p auriga-harness-runtime -p auriga-control-plane -p auriga-node --no-fail-fast -- --test-threads=2`，退出 0，587 通过、0 失败、21 忽略。含驱动一致性 7、治理 14、依赖 15。早期 ACP-028 计时失败和中间版本文档测试依赖加载失败在最终完整复跑均未再出现。四包 Clippy 全目标、全特性、拒绝警告检查通过。
- 独立 tester 按提交增量复验。519e60e2 定向 61 项，71af6523 定向 41 项，43bc8a21 定向 9 项，ffdb10e8 延迟创建 6 项，均通过。各轮覆盖重叠，不累计计数。R1 原审查者销单，R2 复核关闭唯一新增问题。
- HAPI-001 两个仓库示例和冻结旧示例的独立 Cargo 包执行通过，另核对旧结构体字段与事件穷举匹配。
- HAPI-002 至 HAPI-005 覆盖工厂新旧声明、受控并发与重复否定、代际失效、创建两路实际消费、主动延迟、默认过滤、原生恢复与句柄易失项。未穷尽所有节点、名称交换与真实驱动组合。
- HAPI-006、HAPI-007 覆盖跨目录分叉的源作用域、节点删除三态、预览预算、列举与预览分离、缺入口与同范围否定。独立实例的全部权限组合未逐项实机验证。
- HAPI-008 至 HAPI-010、HAPI-012 覆盖受管替身的取消隔离、进程回收、健康与静默回归，结构化有界通道、扩展词法、交互确认、附件及调试输出检查。未对每一类敏感字段和所有外发面执行完整哨兵矩阵。
- HAPI-011 实机部分未通过。最终版本真实 agy ACP 握手与 Codex 生命周期探针均通过。开发阶段两次真实 Codex 合成回合均收到错误终态，第二次仅能分类为 unclassified，原因未确定。第二次探针确认删除自身测试会话，首次在清理前断言失败，可能留下测试会话。未在最终版本重复发送付费请求，真实双轨多轮恢复、取消及完整线缆验证未完成。
- macOS、Linux 实机和独立供应链复核未执行。客户端消息、数据库和依赖未变更。集成任务 2.1 待验收，未归档、未推送。
