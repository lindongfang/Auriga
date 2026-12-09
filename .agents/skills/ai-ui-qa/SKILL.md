---
name: ai-ui-qa
description: 使用 Playwright MCP 对 Auriga 桌面工作台执行探索性交互测试与多模态视觉验收，输出带客观证据的缺陷报告。
---

# Auriga 前端 AI 探索与视觉验收协议

本技能用于在 Clean-Room 独立会话中，驱动挂载 Playwright MCP 的 QA Agent 对 `clients/apps/desktop-workbench` 执行探索性交互验证与极简留白视觉审图。

## 执行前置

1. 确认目标前端 URL 已可访问（默认读取用户提供的本地地址，如 `http://localhost:5173`，可由 Web Mock 模式或本地真实 Host 启动；执行包含 `S9` 的全量 Harness 行为样式验收时使用 `/?multinode=1&showcase=1`，只读权限边界补充使用 `&scope=local_admin`）。
2. 在 `testing/ai-qa/artifacts/<YYYYMMDD-HHMM>/` 下建立本次运行产物目录（该目录已被 `testing/ai-qa/.gitignore` 忽略，不得提交进 Git）。
3. 依次读取以下基线文件：
   - `testing/ai-qa/scenarios/workbench-exploratory.md`（探索剧本与不变量）
   - `.agents/skills/design-system/SKILL.md`（极简留白与视觉规范）
   - `openspec/specs/desktop-workbench/spec.md`（按需查证具体交互条款）

## 执行纪律（必须严格遵守）

1. **全程监听异常**：打开页面后持续采集浏览器 `console.error`、`pageerror` 与失败的网络/IPC 请求。任何未预期报错直接计入至少 `P1`。
2. **真操作，不靠读代码脑补**：必须通过 Playwright MCP 真实点击、输入、按键（含 `Escape`、`⌘K`/`Ctrl+K`、方向键）和缩放视口；禁止跳过实操仅靠读源码推断“应该没问题”。
3. **关键态必截屏**：严格按剧本的“必截屏节点”保存 PNG 截图至本次产物目录，至少覆盖：
   - 默认与正常交互完成态（`1440x900`）
   - 浮层/弹窗展开态（`@` 浮层、`⌘K`、设置弹窗、审批卡、Diff 审阅、子代理弹窗）
   - 窄屏临界态（`1024x700`）与宽屏态（`1920x1080`）
4. **多模态视觉审图清单**：必须实际查看每一张保存的截图，逐项对照 `design-system` 与剧本全局不变量核查：
   - 是否出现文字截断异常、按钮挤压、元素重叠或根节点意外横向滚动条；
   - 留白密度、分割线/边框层级、对齐基准线是否保持极简留白风格；
   - 是否出现已清退元素的回流（左栏代码行数、顶栏 Commit/PR、右栏冗余计数/Discard/子代理独立停止、设置与输入坞历史并发池/熔断/预热脉冲文案）。
5. **零幻觉定证**：每一条缺陷必须附带**截图相对路径、Console/DOM 原始报错摘录或明确可复现操作序列**；没有实证的“疑似风险”严禁写入报告。
6. **只测不改、不直接发单**：本技能仅负责本地探索取证并产出报告与结构化清单，不直接修改业务源码，也不直接调用 `gh issue create` 提交未筛选 Issue；确认后的缺陷由人工复核后通过 `testing/ai-qa/publish-issues.mjs` 原子发布，再交独立修复会话处理并固化进 `clients/tests/e2e/`。

## 输出格式

在 `testing/ai-qa/artifacts/<YYYYMMDD-HHMM>/report.md` 输出结构化验收报告，包含：

1. **执行摘要**：目标 URL、执行时间、覆盖剧本（`S1`~`S9`）、通过/失败统计、总览结论。
2. **Harness 行为样式覆盖矩阵**（执行 `S9` 或对话区专项验收时必填）：逐项列出全部 13 类对话区行为样式（11 类协议 `TimelineItemKind` + 连续只读工具组 + 精简工作流折叠条）及多 Harness 能力退化/只读边界的实测状态（`PASS` / `FAIL`）、对应截图与关联缺陷 ID。
3. **缺陷清单（按 `P0` → `P1` → `P2` 排序）**，每条必须包含：
   - **ID 与严重度**：`P0`（阻断/崩溃/数据或权限串台）| `P1`（交互错位/焦点丢失/Console 报错/明显视觉破损）| `P2`（留白/对齐/微调瑕疵）
   - **所属剧本与视口**：例如 `S3 / 1024x700`
   - **复现步骤**：编号列出每一步点击、输入与按键
   - **实际结果 vs 预期不变量**：对照剧本不变量写出偏差
   - **客观证据**：截图相对路径（如 `./s3-at-popover-narrow.png`）+ Console/DOM 关键摘录
   - **疑似模块**：指向 `clients/apps/desktop-workbench/src/` 下的具体目录或文件
4. **建议固化至 E2E 的回归用例**：为每条确认的 `P0`/`P1` 给出目标测试文件（`clients/tests/e2e/workbench-*.spec.ts`）与最小断言要点。

同时在同一产物目录生成机器可读清单 `testing/ai-qa/artifacts/<YYYYMMDD-HHMM>/issues.json`，供 `testing/ai-qa/publish-issues.mjs` 原子建单（**原子化原则：1 个独立根因 = 1 条 `issues` 对象**，同一问题影响多视口合并为 1 条；`screenshots` 仅填写相对当前产物目录的图片文件名或子路径，禁止越界路径）：

```json
{
  "runId": "<YYYYMMDD-HHMM>",
  "targetUrl": "http://localhost:4174/?multinode=1",
  "baseCommit": "<当前 git HEAD 短哈希>",
  "issues": [
    {
      "id": "BUG-01",
      "severity": "P1",
      "scenario": "S3",
      "viewport": "1024x700",
      "title": "窄屏多行输入时 @ 提及浮层被顶部边界遮挡",
      "steps": ["打开 ...", "切换视口 1024x700 并输入 ..."],
      "actual": "浮层顶部超出视口，首项不可点",
      "expected": "浮层紧贴输入框或光标且完全位于可视区域内",
      "consoleEvidence": "无或原始 Console/DOM 摘录",
      "screenshots": ["s3-at-popover-narrow.png"],
      "suspectedModule": "clients/apps/desktop-workbench/src/workbench/composer/",
      "e2eTarget": "clients/tests/e2e/workbench-composer.spec.ts",
      "e2eAssertion": "窄屏输入 6 行文本后触发 @ 浮层，断言浮层 boundingBox.y >= 0"
    }
  ]
}
```
