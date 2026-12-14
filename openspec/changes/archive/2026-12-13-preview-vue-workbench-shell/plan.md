# Plan

## Execution Model

以 3fa1aa89 干净工作区为基线。独立测试会话编写用例，编码前审查通过后由主会话在现有分支开发。预览只用合成数据。

## Parallel Assessment

共享样式及入口串行修改。集成测试与只读检视并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 至 SC3 五区交互与窗口生命周期 | none | coder | clients/、README.md、docs/plans/frontend-refactor/、testing/guides/vue-workbench.md、openspec/changes/preview-vue-workbench-shell/ | 窗口装配、布局、示例和测试 | PV1、PV2 |
| WP2 | 交付门禁 | WP1 | tester、reviewer | testing/runs/preview-vue-workbench-shell/ | 受测版本证据及结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 固定原型行为与回归 | PV1、PV2 |
| 2 | WP2 | 复核实际提交 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change preview-vue-workbench-shell 及 npm run check:spec | 文档和场景映射通过 |
| PV2 | 根目录 npm run check:web | VWSH-001、VWSH-002、VWSH-003 三主题与布局焦点，VWSH-004、VWSH-005、VWSH-006 键隔离、回收及双入口均通过；同视口截图对照原型 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Frontend] 尺寸及状态 [Lens-Security] 预览隔离 | PV1 通过且高危闭环 | passed | R1 基于 3fa1aa89 与变更六份产物，PV1 通过。对照原型迁移决定、工作台及桌面壳规格复核断点、逐层还焦、复合键、订阅释放与双入口隔离用例，0 findings。 |
| 集成交付门禁 | 独立 reviewer | [Lens-Frontend] 操作与释放 [Lens-Security] 数据与生产隔离 [Lens-Platform] 双内核 | 同版本独立验收及审查通过 | passed | 5e2b76f271fbff0749294aca72ebe05af5c2ccf9，R1 -> R2 (clean-pass)，原提出者增量销单，独立测试通过 |

## Main E2E

```yaml
mode: required
```

## Risks

模拟消息不能代替真实协议验收。平台参数仅模拟安全区。

## Handoff

在 Windows Chromium 用同一首个示例会话对照 1440×900 与 390×600，三套主画布背景与原型一致。宽窗五区顺序、左右宽度、底部输入和问题卡片保留，窄窗以待答问题为阅读锚点。示例树压缩到两个节点，文件路径合并显示，问题卡和输入区未接入真实审批、附件或驱动配置，预览无原生窗口按钮。宽窗截图同取 0.7 设备比例，窄窗同取 1。原型深色截图只切主题属性，Vue 通过主题按钮切换。截图位于 `testing/runs/preview-vue-workbench-shell/`。

初测 Chromium 从半像素开始拖拽使另一侧最大值偏差 0.5 像素。按整数增量更新，回归使用同一指针起点，双内核重测通过。Pinia 与 Reka UI 为 MIT，npm audit 无已知漏洞。平台实机、真实宿主、驱动和版本回退未执行。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VWSH-R1-01 | reviewer | major | 7d7c1196 | Shell 可直接写 Store，示例数据与复合键归属越界 | 5e2b76f2 | closed | 原提出者复核通过 |
| VWSH-R1-02 | reviewer | major | 7d7c1196 | 抽屉及搜索还焦、遮罩后 Tab 错误 | 5e2b76f2 | closed | 原提出者复核通过 |
| VWSH-R1-03 | reviewer | major | 7d7c1196 | 宽窗关闭协作面板后侵入 Windows 安全区 | 5e2b76f2 | closed | 原提出者复核通过 |
| VWSH-F01 | tester | major | 7d7c1196 | 从导航轨或任务入口关闭抽屉还焦错误 | 5e2b76f2 | closed | 原提出者复核通过 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VWSH-001 | tester | 5e2b76f271fbff0749294aca72ebe05af5c2ccf9 | passed | 三主题对照、断点两侧和窗控避让通过 |
| VWSH-002 | tester | 5e2b76f271fbff0749294aca72ebe05af5c2ccf9 | passed | 拖拽、取消、键盘及恢复通过 |
| VWSH-003 | tester | 5e2b76f271fbff0749294aca72ebe05af5c2ccf9 | passed | 768×600 双入口原样复现后已正确还焦，遮罩 Tab 和组合输入通过 |
| VWSH-004 | tester | 5e2b76f271fbff0749294aca72ebe05af5c2ccf9 | passed | 跨节点草稿、示例消息和协作区切换通过 |
| VWSH-005 | tester | 5e2b76f271fbff0749294aca72ebe05af5c2ccf9 | passed | 双窗口隔离、重复释放、迟到事件及页面销毁通过 |
| VWSH-006 | tester | 5e2b76f271fbff0749294aca72ebe05af5c2ccf9 | passed | 双入口与网络、宿主、存储拦截探针通过 |

独立 tester 在 Windows 对 7d7c1196 全量执行 188 项单测和 134 项双内核回归，补测发现 VWSH-F01。5e2b76f2 针对变更范围重跑 Vue 双内核 22 项、生命周期 1 项、边界 5 项及独立还焦复验。主会话在同一修复提交全量重跑，188 项单测和 136 项双内核回归通过。详见 `testing/runs/preview-vue-workbench-shell/`。未验证真实 IME、macOS/Linux 原生窗口与真实宿主。
