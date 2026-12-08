# Auriga 桌面工作台前端 AI 探索与视觉验收指南

本文档用于指导在本地以**模式 A（Web Mock 预览）**快速拉起 `clients/apps/desktop-workbench`，并驱动挂载 Playwright MCP 的独立 QA Agent 执行探索性交互测试与极简留白视觉验收。

> **核心原则**：AI 负责发现传统脚本漏掉的交互竞态与视觉破损并产出客观证据；人工确认后的 `P0`/`P1` 缺陷须在修复 PR 中固化为 `clients/tests/e2e/` 下的确定性 Playwright 用例，不让非确定性 LLM 调用阻塞主干 CI。

---

## 1. 相关资产索引

| 资产路径 | 职责 |
| :--- | :--- |
| [testing/ai-qa/scenarios/workbench-exploratory.md](../../testing/ai-qa/scenarios/workbench-exploratory.md) | 桌面工作台 `S1`~`S8` 高风险探索剧本与全局不变量 |
| [.agents/skills/ai-ui-qa/SKILL.md](../../.agents/skills/ai-ui-qa/SKILL.md) | 可复用的 Playwright MCP 探索执行与多模态审图协议 |
| [.agents/skills/design-system/SKILL.md](../../.agents/skills/design-system/SKILL.md) | 极简留白与三主题视觉审图基准 |
| [clients/playwright.config.ts](../../clients/playwright.config.ts) | 确定性双内核 E2E 与 `vite preview` 托管配置参考 |
| [.github/ISSUE_TEMPLATE/ai-ui-qa-bug.yml](../../.github/ISSUE_TEMPLATE/ai-ui-qa-bug.yml) | 原子化 GitHub Defect Issue 表单模板（1 根因 = 1 Issue） |
| [testing/ai-qa/publish-issues.mjs](../../testing/ai-qa/publish-issues.mjs) | 查重、Cloudinary 自动传图、原子建单与清本地脚本 |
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

## 3. 拉起模式 A（Web Mock 预览服务）

`clients/playwright.config.ts` 默认通过 `vite preview` 在 `4173` 端口（`--strictPort`）托管 `clients/apps/desktop-workbench/dist/web`。为避免与并行 `test:e2e` 或其他 worktree 抢占 `4173` 端口，**AI 探索验收建议固定使用独立端口 `4174`**。

非 Tauri 浏览器运行时下，`platform-port.ts` 会自动切入内存 `createMockWorkbenchTransport`，无需启动 Rust 后端即可覆盖多节点与全模块交互。

### 方式一：生产构建预览态（推荐首轮验收，与 E2E 产物一致）

在仓库根目录执行：

```bash
npm run build:web
npx --prefix clients vite preview clients/apps/desktop-workbench --host localhost --port 4174 --strictPort
```

### 方式二：热更新开发态（边测边修免重复构建）

在仓库根目录执行：

```bash
npx --prefix clients vite clients/apps/desktop-workbench --host localhost --port 4174 --strictPort
```

### 就绪校验

确认 `http://localhost:4174/` 返回 `200 OK` 且页面正常渲染出默认 `obsidian` 主题三栏工作台即可开始探索。

---

## 4. 模式 A 入口 URL 矩阵

`DesktopWorkbenchApp.tsx` 与 `mock-transport.ts` 支持通过 URL Query 直接注入多节点、纯远程及权限裁剪上下文，无需改动代码即可覆盖全部剧本：

| 入口路径（基址 `http://localhost:4174`） | 挂载状态说明 | 对应剧本 |
| :--- | :--- | :--- |
| `/?multinode=1` | **主推荐入口**：本机节点 + 异构远程 GPU 节点（`agy` 已禁用、模型/权限与本机不同）+ 超长名称只读哨兵节点 | `S1`~`S8` |
| `/?mode=remote_only&scope=remote_client&multinode=1` | 纯远程模式 + 远程权限裁剪（验证隐藏本机设置/网关/诊断/备份） | `S2`、`S7` |
| `/?mode=remote_only&multinode=1&remoteEmptySessions=1` | 纯远程且远程节点零历史会话（验证跨节点能力发现与新建会话） | `S2` |
| `/?bootMode=pending_mode_choice` | 首次启动二选一引导弹窗 | 补充验收 |
| `/?scope=remote_notifier` | 受限只读中继视图（验证顶栏与 `⌘K` 屏蔽） | `S7` |

### 单模块隔离预览路由（定向排查用）

当只需深度排查单个模块（如各类极端状态、离线横幅、归档锁等）时，可直接访问 `clients/apps/desktop-workbench/src/app.tsx` 保留的 7 个独立预览入口：

- `/?shell-preview=1`：三栏壳层、拖拽钳位与三主题
- `/?sidebar-preview=1`：左侧三级导航树与四类会话生命周期弹窗
- `/?conversation-preview=1`：对话时间线、4 档过程密度、提问卡与审批卡
- `/?composer-preview=1`：弹性输入坞、`@` 浮层、能力矩阵与排队/转向
- `/?inspector-preview=1`：右侧检视面板、Split Diff 审阅与子 Agent 工作台
- `/?settings-preview=1`：弹窗式设置中心与 `⌘K` 全局命令面板
- `/?smoke=1`：`DesktopSmokeApp` 基础样式与安全区防线

---

## 5. 已知预览边界：`/__mock_blobs/*` 路由桩说明

在非 Tauri 浏览器模式下，`blob-text-loader.ts` 读取超过 `128 KiB` 的工作区大文件会发起 `/__mock_blobs/<blobId>?nodeId=<nodeId>` 请求（带 `Range` 头）：

- 在确定性 E2E（`clients/tests/e2e/desktop-workbench.spec.ts`）中，该路径由 Playwright 的 `page.route`（`installMockBlobRoutes`）拦截并返回 `206 Partial Content`。
- 当前 `vite.config.ts` 未挂载 `/__mock_blobs/` 本地中间件，因此直接通过 Playwright MCP 访问模式 A 时，点开超过 `128 KiB` 的模拟大文件会触发 `404`。
- **处理约定**：执行 `S6` 时聚焦常规内联源码与 Split Diff 审阅；若触发 `/__mock_blobs/` `404`，记录为已知预览边界即可，勿判为产品缺陷（该大文件分片链路已有确定性 E2E 与 Rust `i01_workbench_full_stack_e2e` 覆盖）。

---

## 6. 标准执行闭环与启动提示词

### 5 步原子化闭环（GitHub Issue + Cloudinary 自动传图）

1. **拉起预览服务**：按第 3 节启动 `http://localhost:4174`。
2. **跨模型 Clean-Room 执行**：新开无开发历史的独立会话，优先选用与前端编码主力不同厂商且多模态视觉较强的模型，发送下方启动指令，产出 `testing/ai-qa/artifacts/<YYYYMMDD-HHMM>/report.md`、`issues.json` 与截图。
3. **人工快速复核**：打开本次 `report.md` 及截图，剔除无需改动的 `P2` 细枝末节，筛选确认需要修复的真实缺陷 ID（例如 `BUG-01,BUG-02`）。
4. **一键原子建单并清理本地**：
   - 确保本机已配置 Cloudinary 用户环境变量（`CLOUDINARY_CLOUD_NAME`、`CLOUDINARY_API_KEY`、`CLOUDINARY_API_SECRET`，或 `CLOUDINARY_URL`；**仅存本机环境变量，严禁写入或提交进仓库**），且 `gh auth status` 已登录。
   - **重要安全边界**：外部图床 URL 属于公开链接，仅上传模式 A（Web Mock）脱敏预览截图；若连真实宿主测试，上传前必须确认画面不含凭据或私人信息。
   - 先预览查重与渲染结果，确认无误后再正式上传截图、原子建单并自动清空本次本地目录：
     ```powershell
     # 1. 干跑预览（查重 + 校验截图路径，不上传图片、不建单）
     node testing/ai-qa/publish-issues.mjs testing/ai-qa/artifacts/<YYYYMMDD-HHMM> --ids BUG-01,BUG-02 --dry-run

     # 2. 正式发布：查重 -> 签名上传截图至 Cloudinary -> 逐条 gh issue create -> 清空本次本地目录
     node testing/ai-qa/publish-issues.mjs testing/ai-qa/artifacts/<YYYYMMDD-HHMM> --ids BUG-01,BUG-02 --cleanup
     ```
5. **单 Issue 修复并收编为 E2E**：另开修复会话处理单条 Issue（例如 `gh issue view <编号>`），在对应 `clients/tests/e2e/workbench-*.spec.ts` 中补齐最小回归断言，PR 描述写明 `Fixes #<编号>` 以在合入后自动关单，并同步更新 `workbench-exploratory.md` 对应条目状态。

### 可直接复用的 QA Agent 启动提示词

```text
请使用 `.agents/skills/ai-ui-qa/SKILL.md` 技能，对 `http://localhost:4174/?multinode=1` 执行 `testing/ai-qa/scenarios/workbench-exploratory.md` 中的 S1~S8 探索性交互与视觉验收，并补充检查 `http://localhost:4174/?mode=remote_only&scope=remote_client&multinode=1` 的权限裁剪。
注意：当前 Web Mock 预览未挂载 `/__mock_blobs/` 路由桩，S6 聚焦常规内联源码与 Split Diff 审阅，若遇到 `/__mock_blobs/` 404 记录为已知预览边界即可，勿判产品缺陷。
完成后在 `testing/ai-qa/artifacts/<YYYYMMDD-HHMM>/` 输出 `report.md`、`issues.json`（按“1 个独立根因 = 1 条对象”拆分）与对应截图，不要直接创建 GitHub Issue。
```

---

## 7. 发版前 Tauri 原生壳补充冒烟

Playwright MCP 运行于 Chromium，无法完全替代打包后的原生 WebView（Windows WebView2 / macOS WKWebView / Linux WebKitGTK）。发版前可对 `auri-desktop` 实机窗口额外做 3 项快速核验，必要时截屏交给视觉模型对照 `design-system` 复查：

1. 自定义标题栏拖拽区与三平台安全区避让是否正常；
2. 系统全局快捷键（如 `⌘K`/`Ctrl+K`、`⌘,`/`Ctrl+,`）是否存在原生拦截冲突；
3. 原生 WebView 下的字体渲染、细滚动条与边框对比度是否存在内核差异。
