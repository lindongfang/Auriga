# Auriga 桌面工作台前端 AI 探索与视觉验收指南

本文说明如何使用 Playwright MCP 在 [Vue 工作台](../../clients/apps/desktop/vue/)上开展探索性交互和视觉验收。先用独立只读预览确认基础操作，再根据场景切换到有对应数据与权限的测试环境。

> **核心原则**：AI 负责发现传统脚本漏掉的交互竞态与视觉破损并产出客观证据；人工确认后的 `P0`/`P1` 缺陷须在修复 PR 中固化为 `clients/tests/e2e/` 下的确定性 Playwright 用例，不让非确定性 LLM 调用阻塞主干 CI。

---

## 1. 相关资产索引

| 资产路径 | 职责 |
| :--- | :--- |
| [testing/ai-qa/scenarios/workbench-exploratory.md](scenarios/workbench-exploratory.md) | 桌面工作台 `S1` 至 `S9` 高风险探索剧本与全局不变量 |
| [.agents/skills/ai-ui-qa/SKILL.md](../../.agents/skills/ai-ui-qa/SKILL.md) | 可复用的 Playwright MCP 探索执行与多模态审图协议 |
| [.agents/skills/design-system/SKILL.md](../../.agents/skills/design-system/SKILL.md) | 极简留白与三主题视觉审图基准 |
| [clients/playwright.config.ts](../../clients/playwright.config.ts) | 正式页面和预览的双内核测试及端口配置 |
| [.github/ISSUE_TEMPLATE/ai-ui-qa-bug.yml](../../.github/ISSUE_TEMPLATE/ai-ui-qa-bug.yml) | 原子化 GitHub Defect Issue 表单模板（1 根因 = 1 Issue） |
| [testing/ai-qa/publish-issues.mjs](publish-issues.mjs) | 查重、Cloudinary 自动传图、原子建单与清本地脚本 |
| `testing/ai-qa/artifacts/` | 每次验收产出的临时截图、`report.md` 与 `issues.json`（已由 `testing/ai-qa/.gitignore` 忽略，发单后可自动清空） |

---

## 2. 前置配置：为 QA Agent 挂载 Playwright MCP

在执行 QA 的编码 Agent（Codex / Antigravity / Claude Code 等）的 MCP 配置中加入官方 Playwright MCP：

```json
{
  "mcpServers": {
    "playwright": {
      "command": "npx",
      "args": [
        "@playwright/mcp@latest",
        "--viewport-size", "1440x900",
        "--output-dir", "testing/ai-qa/artifacts/raw"
      ]
    }
  }
}
```

> **使用 Magpie 等 MCP 管理器时**：若你通过 Magpie 统一管理 MCP，直接在 Magpie 中启用 `playwright` 并同步到对应编码客户端配置（例如 Antigravity 的全局 `mcp_config.json`）即可，无需重复手写上述 JSON；客户端面板确认 `playwright` 已连接后，新开会话即可使用。

---

## 3. 启动独立的 Vue 只读预览

在仓库根按 [README](../../README.md#快速开始)安装依赖，运行以下命令。

```sh
npm --prefix clients run dev:preview
```

访问 [http://127.0.0.1:5175/](http://127.0.0.1:5175/)，使用本次单独启动的进程。端口占用时先核对占用者。页面标题应为“Auriga · 只读预览”，列表应有“只读预览 · 项目概览”。打开会话，按 Ctrl/⌘+K 搜索 `src/overview.ts`，确认能在协作区查看示例。首次启动默认为明亮白昼。预览不需要启动 Rust 节点。

[合成桥](../../clients/apps/desktop/preview/bridge.ts)只提供一个示例会话、历史和单文件对比。输入合成文本后提交应明确拒绝并保留草稿。生产页没有原生桥时会提示不可用，不能靠 URL 参数切换到预览、启用其他权限或注入数据。

## 4. 选择验证环境

| 场景 | 入口与证据 |
|---|---|
| 只读界面探索 | 使用上面的开发预览，检查 S1、S3、S5、S6、S7 和 S9 中示例实际具备的步骤。可复核[固定预览回归](../../clients/tests/e2e/vue-preview.spec.ts) |
| 受控交互 | 按[工作台指南](../guides/vue-workbench.md#本地运行)分别构建生产与预览，运行 `npm --prefix clients run test:e2e`。Playwright 独占 4175、4176、4177，生产页面由测试进程注入受控对端。按[各场景](scenarios/workbench-exploratory.md)所列测试复核权限、排队、长历史、子代理与故障 |
| 宿主与下行 | 用[浏览器直连宿主](../guides/transcript-store.md#tsref-008-至-tsref-010-真实宿主与浏览器)和[独立节点与 Windows 实窗](../guides/vue-workbench.md#独立节点与-windows-实窗)核对授权、实际请求、重开与清理。只用隔离合成环境，真实设备和外部账号另按授权范围执行 |

## 5. 大文件与长正文

工作区实时文件、历史补丁与消息原文分别验证。只读示例没有大文件或历史分段数据，缺少样本时保留未执行。用[文件审阅](../../clients/tests/e2e/vue-files.spec.ts)、[工具输出](../../clients/tests/e2e/vue-tools.spec.ts)和[历史详情](../../clients/tests/e2e/vue-history-detail.spec.ts)检查分段、取消和换代。真实附件读取另验 [Blob、Files 和 Paste](../guides/vue-workbench.md#独立节点与-windows-实窗)。遇到请求失败时记录来源和操作，不能自动忽略。

---

## 6. 标准执行闭环与启动提示词

### 5 步原子化闭环（GitHub Issue + Cloudinary 自动传图）

1. **拉起预览服务**　按第 3 节启动 `http://127.0.0.1:5175/`，确认示例可用。
2. **跨模型 Clean-Room 执行**：新开无开发历史的独立会话，优先选用与前端编码主力不同厂商且多模态视觉较强的模型，发送下方启动指令，产出 `testing/ai-qa/artifacts/<YYYYMMDD-HHMM>/report.md`、`issues.json` 与截图。
3. **人工快速复核**：打开本次 `report.md` 及截图，剔除无需改动的 `P2` 细枝末节，筛选确认需要修复的真实缺陷 ID（例如 `BUG-01,BUG-02`）。
4. **一键原子建单并清理本地**：
   - 确保本机已配置 Cloudinary 用户环境变量（`CLOUDINARY_CLOUD_NAME`、`CLOUDINARY_API_KEY`、`CLOUDINARY_API_SECRET`，或 `CLOUDINARY_URL`；**仅存本机环境变量，严禁写入或提交进仓库**），且 `gh auth status` 已登录。
   - 外部图床 URL 属于公开链接。只有取得明确授权后才可发布已脱敏的合成样本截图。禁止上传个人数据、凭据、真实会话或原始报文。
   - 先预览查重与渲染结果，确认无误后再正式上传截图、原子建单并自动清空本次本地目录：
     ```powershell
     # 1. 干跑预览（查重 + 校验截图路径，不上传图片、不建单）
     node testing/ai-qa/publish-issues.mjs testing/ai-qa/artifacts/<YYYYMMDD-HHMM> --ids BUG-01,BUG-02 --dry-run

     # 2. 正式发布：查重 -> 签名上传截图至 Cloudinary -> 逐条 gh issue create -> 清空本次本地目录
     node testing/ai-qa/publish-issues.mjs testing/ai-qa/artifacts/<YYYYMMDD-HHMM> --ids BUG-01,BUG-02 --cleanup
     ```
5. **单 Issue 修复并收编为 E2E**：另开修复会话处理单条 Issue（例如 `gh issue view <编号>`），在对应 `clients/tests/e2e/vue-*.spec.ts` 中补齐最小回归断言，PR 描述写明 `Fixes #<编号>` 以在合入后自动关单，并同步更新 `workbench-exploratory.md` 对应条目状态。

### 可直接复用的 QA Agent 启动提示词

```text
请使用 .agents/skills/ai-ui-qa/SKILL.md，在 http://127.0.0.1:5175/ 运行 testing/ai-qa/scenarios/workbench-exploratory.md 的 S1 至 S9 中适用的预览步骤。核实只读示例、五区、命令中心、草稿拒绝和文件对比。
多节点、权限、审批、运行中回合等使用指南列出的双内核夹具或已授权的隔离实窗验证。逐项标明环境、实际覆盖和缺口。未具备条件的步骤记录未执行。禁止通过 URL 注入模拟权限、连接私人数据或直接发布截图。
完成后在 `testing/ai-qa/artifacts/<YYYYMMDD-HHMM>/` 输出 `report.md`、`issues.json`（按“1 个独立根因 = 1 条对象”拆分）与对应截图，不要直接创建 GitHub Issue。
```

---

## 7. 发版前 Tauri 原生壳补充冒烟

Playwright MCP 运行于 Chromium，无法完全替代打包后的原生 WebView（Windows WebView2 / macOS WKWebView / Linux WebKitGTK）。发版前可对 `auri-desktop` 实机窗口额外做 3 项快速核验，必要时截屏交给视觉模型对照 `design-system` 复查：

1. 自定义标题栏拖拽区与三平台安全区避让是否正常；
2. 系统全局快捷键（如 `⌘K`/`Ctrl+K`、`⌘,`/`Ctrl+,`）是否存在原生拦截冲突；
3. 原生 WebView 下的字体渲染、细滚动条与边框对比度是否存在内核差异。
