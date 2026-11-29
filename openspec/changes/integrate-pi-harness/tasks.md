# Pi 接入配置与 ACP 兼容性任务

## 1. 探测、配置模板与兼容性验收实现

- [x] 1.1 WP1 在注入隔离变量前动态定位当前 OS 活动用户的真实 Pi 状态根目录作为保护基线，只读定位本机 `pi` 入口并识别隔离配置/会话环境变量，审查候选外部 ACP 服务端（如 `pi-acp`）的来源、许可证与安全审计（仅在 `testing/probes/pi-harness/discovery/` 隔离锁定适配器自身测试依赖、零 `pi` 依赖），实现隔离协议探针验证 ACP v1/v2 握手、未声明 `fs`/`terminal` 能力与 `-32601` 反向请求行为、只读双组件版本采集与进程清理，并同步初版实现文档 `docs/implementation/pi-harness.md`（覆盖 `PIH-002`、`PIH-004`、`PIH-005`、`PIH-006`、`PIH-007`、`PIH-012`、`PIH-013` 探测部分）；完成判据：`npm --prefix testing/probes/pi-harness/discovery audit --audit-level=high` 无未处理高危项、探针输出完整隔离结果且动态解析的真实用户 Pi 状态根目录前后零改动（无法定位或不存在时显式记 `unverified`）。
- [x] 1.2 WP2 编写无版本绑定、无密钥与无本机私密路径的 Windows 原生 PE 绝对路径 `format: 1` 启动配置模板（`testing/probes/pi-harness/profiles/`）及验证脚本 `testing/probes/pi-harness/verify.ps1`，实测 `parse_profile` 对 UTF-16LE 参数（空格/引号/非 ASCII/首尾空白）与 `mcp_servers`/`extra` 能力边界、对照验证 `workspace-catalog-view.ts` 通用 Web 表单字段范围、并覆盖相对路径/`.ps1`/缺失入口/非 ACP 输出拒绝用例，同步编写 `docs/implementation/pi-harness-web.md` 与更新 `docs/implementation/pi-harness.md`（覆盖 `PIH-001`–`PIH-004`、`PIH-008`）；完成判据：`verify.ps1` 及关联单测通过且配置模板与文档符合无密钥及分层真实性要求。
- [x] 1.3 WP3 运行 `npm run build:rust` 生成真实 `acp-remote.exe`，在 `testing/probes/pi-harness/acceptance/` 与 `testing/probes/pi-harness/README.md` 交付隔离端到端验收脚本与说明，验证真实节点 + 同源 Web/WSS + 外部 ACP 服务端 + 本机 `pi` 的能力/限制展示、结构保真、恢复与历史分离、页面断线存活、取消终态、Windows Job 后代进程树归零、失败/取消后临时目录解锁可删以及复用 `PIH-013`/`PV4` 同一动态真实用户 Pi 状态根目录基线的只读零污染比对（无法定位或不存在时显式记 `unverified`，缺失隔离模型凭据的真实 LLM 步骤严格输出 `not-run`），并运行全仓检查确保零产品源码漂移（覆盖 `PIH-001`、`PIH-006`、`PIH-008`–`PIH-014`）；完成判据：`PV1`–`PV4` 自测全通或按规则诚实标记 `not-run`/`unverified`，`npm run check`、`npm run build:rust` 与 `git diff --check` 退出码 `0`。

## 2. 集成交付门禁

- [ ] 2.1 WP4 固定本地分支受测集成 `commit SHA`（受跟踪工作区干净且零未授权产品改动），并行完成独立 `tester` 逐例验收（`PIH-001`–`PIH-014`）与独立 `reviewer` 交付检视；完成判据：全部阻断问题闭环且 `plan.md` 中 `Code Review` 集成交付门禁登记为 `passed`、`Verification Results` 完成摘要回填。

## Workflow follow-up

- 门禁通过且满足归档条件后，在同一本地提交内按原子顺序执行：① 将 `specs/pi-harness-compatibility/spec.md` 同步合并至 `openspec/specs/pi-harness-compatibility/spec.md`（保留 `# pi-harness-compatibility Specification`、`## Purpose`、`## Requirements` 结构，不留增量头或断链） → ② 将变更目录移至 `openspec/changes/archive/YYYY-MM-DD-integrate-pi-harness/` 并补齐内部指向变更外相对链接的 `../` 层级，同步更新 `README.md` 与 `docs/architecture/capability-map.md` → ③ 新建主归属长期套件 `testing/suites/pi-harness-compatibility/tests.md` 合入 `PIH-001`–`PIH-014` 用例正文并登记 `- Stable IDs:`、`Source definitions: openspec/changes/archive/YYYY-MM-DD-integrate-pi-harness/tests.md` 与四列 `## 需求关联` 100% 映射表 → ④ 运行 `npm run check:spec` 与适用检查通过后提交。
