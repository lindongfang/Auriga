# M3-1：本机桌面程序身份核验、Tauri v2 桌面壳与前端工程基座

## Why

Milestone 1 / 2 无头本机控制面与 S1 三平台桌面拓扑原型均已落地。现在需要将 S1 验证通过的本机桌面身份核验、`AttachedOwnerPipe` 拓扑、`auriga-blob` 安全协议与 Tauri v2 桌面壳正式产品化，消除 S1 暴露的 Unix 登录环境采集阻塞冷启动缺陷，并在前端工作区建立 SolidJS、Kobalte 与 Playwright 双内核工程基座，为后续 M3-2 / M3-3 全功能桌面工作台提供安全可信的运行壳。

## Success Criteria

- 用户明确确认的约束与选择（不可改动）：
  1. Milestone 3 按 **S1 + 3 变更** 推进，本变更（M3-1）为正式落地的第 1 个变更；
  2. 运行时依赖守住 **零 `MPL-2.0` 红线（A 方案）**：优先检查裁剪 Tauri 特性消除 `dirs-sys`/`option-ext`，无法消除时保留极简 `dirs-sys` 补丁移除 `option-ext`；
  3. **M3-1 正式落地时一并清理移除 S1 实验原型目录、临时工作流与 `s1-topology-probe` 实验特性门**；
  4. 当前仅拥有 Windows 物理设备，Linux / macOS 三平台实测通过 GitHub Actions 与跨内核本地/CI 检查推进，环境受限的人工观感项如实记 `not-run`。
- 编号成功判据：
  - `SC1`（三平台桌面身份核验）：`auriga-platform` 正式提供三平台对端进程可执行文件路径查询与只读共享删除打开原语；`auriga-control-plane` `TrustGate` 对本机 Owner 通道中通过受托桌面可执行程序路径核验且自报 `LocalWorkbench` 的同用户连接授予 `LocalOwner`，非桌面程序最多授予 `LocalAdmin`，受管 Harness 进程树直接拒绝。
  - `SC2`（冷启动去阻塞）：`auri daemon` 启动优先完成数据目录锁、存储与 `TrustGate` 初始化并绑定监听本机 Owner 通道，Unix 登录 Shell `PATH` 快照采集改为后台异步预热（首个 Harness 拉起或诊断需环境摘要时按需等待且保持既有有界超时），消除 S1 暴露的冷启动附着超时阻塞。
  - `SC3`（Tauri v2 分离桌面壳与 `AttachedOwnerPipe`）：`crates/host` 通过可选 Cargo feature `desktop-shell`（保证无头 `auri` 二进制零 GUI / `libwebkit2gtk` 运行时依赖）交付正式桌面壳；默认采用 `AttachedOwnerPipe` 自动探测/拉起并有界指数退避附着守护进程，保留 `InProcessHost` 备选通道不移除（S1 结论：冷启动与 macOS WKWebView 辅助进程内存复验前暂缓移除），支持桌面重启不中断后台活跃 `Run`、后台宿主异常退出明确提示及停机/关窗前活跃任务提醒钩子。
  - `SC4`（安全策略、`auriga-blob` 与上行旁路）：桌面窗口配置严格封闭 CSP（禁止 `unsafe-inline` / `unsafe-eval` / 外部脚本 / 外部 `connect-src` 与外部导航）与最小白名单 `capabilities`（禁用 `tauri-plugin-shell` 等宽泛插件）；`auriga-blob` 按三平台实测精确校验主窗口 `Origin`（Windows `http://tauri.localhost`，Linux/macOS `tauri://localhost`）、支持 `206 Range` 附着只读直读（Windows `FILE_SHARE_READ | FILE_SHARE_DELETE`）与三大安全响应头、非安全格式（SVG/HTML 等）强制降级、缺/错 `Origin` 返回 `403`；提供 Tauri IPC 协议帧桥接与本机临时附件上行 `Blob` 旁路。
  - `SC5`（供应链合规与 S1 清理）：落地 A 方案守住全部桌面目标运行时依赖图零 `MPL-2.0`（含零 `option-ext`），主线 `deny.toml` 仅精确豁免构建期例外并纳入 `workspace_dependency_rules.rs` 六目标运行时依赖图断言；一并清理 `spikes/s1-tauri-prototype/`、`.github/workflows/s1-tauri-probe.yml` 与 `s1-topology-probe` 特性门并维护文档引用不断链。
  - `SC6`（前端工程基座与双内核门禁）：`clients/` 引入 `solid-js`、`vite`、`vite-plugin-solid`、`@kobalte/core`、`@tauri-apps/api`、`eslint-plugin-solid`、`vitest`、`@playwright/test`；保持 `@auriga/contract-client` 零 DOM 与零 `@tauri-apps/*` 绑定；落地五道跨桌面 WebView 样式一致性防线基础设施、`npm run check:web`（含 ESLint `solid/no-innerhtml` 与 `styles → components/timeline → workbench` 单向导入检查）、Playwright `chromium`（Blink）+ `webkit`（WebKit）双内核测试与最小可运行 SolidJS 桌面冒烟壳。
  - `SC7`（三平台 CI 与全仓门禁）：升级 `.github/workflows/ci.yml` 覆盖三平台桌面壳编译检查、供应链隔离与 Playwright 双内核门禁，确保 `npm run check`、`npm run build:rust` 与全量安全门禁全绿。
- 非目标（明确排除）：
  - 不包含 M3-2 的完整 `@auriga/contract-client` 状态机/`CursorStream` 恢复实现与多栏时间线业务组件（消息、审批卡、子 Agent 展开、会话列表与分页交互）；
  - 不包含 M3-3 的外部原生会话只读浏览、`RawInspector`、工作区/Harness 配置向导、备份恢复 UI 与真实 Codex/Pi 全链路桌面联调；
  - 不包含 Milestone 4 的系统密钥环/TPM、`p256` 设备签名、WSS/TLS 远程接入与桌面多节点汇总；
  - 不移除 `InProcessHost` 备选通道。

## What Changes

- **平台原语与供应链门禁（`host-platform`）**：
  - 将 S1 实验模块中的三平台对端可执行文件路径解析与跨平台文件只读共享删除打开原语转正至 `auriga-platform` 正式 API，并移除 `s1-topology-probe` 特性门与 `crates/platform/src/s1_topology*` 实验代码；
  - 根 `Cargo.toml` / `deny.toml` / 工作区正式补丁目录收口 Tauri v2 依赖图，在 `workspace_dependency_rules.rs` 强制断言六大桌面目标的运行时正常依赖闭包不含 `option-ext` 及任何构建期 `MPL-2.0` 例外包。
- **守护进程冷启动与桌面准入（`host-daemon`）**：
  - 调整 `HeadlessHost::start` 初始化顺序：优先绑定并监听 `LocalOwnerListener`，将 Unix 登录 Shell `PATH` 快照采集异步预热（首个 Harness 拉起或诊断需环境摘要时按需等待且保留超时兜底）；
  - `TrustGate` 与宿主本机接入层移除 `S1VerifiedDesktop` 实验变体，新增正式的桌面路径核验准入变体：仅当本机 Owner 通道对端为受托桌面可执行程序且自报 `LocalWorkbench` 时授予 `LocalOwner`，未通过核验最高授予 `LocalAdmin`，受管 Harness 进程树直接拒绝；保留 `InProcessHost` 备选；
  - **清理移除** `spikes/s1-tauri-prototype/`、`.github/workflows/s1-tauri-probe.yml` 及 `crates/{platform,control-plane,host}` 中的 `s1-topology-probe` 实验特性与 CLI 探针选项。
- **Tauri v2 桌面壳与前端工程基座（新增能力 `desktop-shell`）**：
  - `crates/host` 新增可选 feature `desktop-shell`（默认不开启，保持无头 `auri` 零 GUI 依赖），交付 `auri-desktop` 二进制、`AttachedOwnerPipe` 自动拉起与退避附着、Tauri IPC 传输桥接、本机临时附件上行 `Blob` 旁路、严格封闭 CSP 与最小 `capabilities`、`auriga-blob` 协议处理器及宿主异常退出/停机活跃任务提醒钩子；
  - `clients/` 引入 SolidJS、Vite、`@kobalte/core`、`@tauri-apps/api`、ESLint（`eslint-plugin-solid`）、Vitest 与 Playwright，落地五道样式防线基础与最小可运行 SolidJS 桌面冒烟壳，升级 `.github/workflows/ci.yml` 三平台检查。

## Capabilities

### New Capabilities
- `desktop-shell`: 定义 Tauri v2 桌面壳分离构建、`AttachedOwnerPipe` 自动拉起与附着、`auriga-blob` 安全自定义协议与上行 `Blob` 旁路、严格 CSP 与最小 `capabilities`、桌面重启任务连续性/异常提示钩子，以及 SolidJS + Kobalte + Playwright 双内核前端工程基座的对外可观察行为。

### Modified Capabilities
- `host-platform`: 补充本机通道三平台对端可执行文件路径查询、只读共享删除打开原语，以及六大桌面目标运行时零 `MPL-2.0` 的供应链依赖隔离门禁。
- `host-daemon`: 补充冷启动优先绑定本机监听并异步预热登录环境快照的行为，正式化本机 Owner 通道桌面程序核验授予 `LocalOwner` 与 `InProcessHost` 保留规则，并清理 S1 实验特性与残留。

## Impact

- **后端 Crate**：`crates/platform`、`crates/transcript`（仅公开只读路径分片辅助函数）、`crates/control-plane`、`crates/host`（新增可选 `desktop-shell` 特性、`auri-desktop` 入口与 Tauri 配置/权限文件）、`crates/host/tests/workspace_dependency_rules.rs`。
- **供应链与构建配置**：根 `package.json`、根 `Cargo.toml`、`Cargo.lock`、`deny.toml`、正式最小 `dirs-sys` 补丁目录（若最小 Tauri 特性仍传递引入 `dirs-sys` -> `option-ext`），清理 `spikes/s1-tauri-prototype/` 与 `.github/workflows/s1-tauri-probe.yml`。
- **前端工作区**：`clients/package.json`、`clients/package-lock.json`、`clients/apps/desktop-workbench/`、`clients/tests/`（维持 `@auriga/contract-client` 零 DOM / 零 Tauri 边界）。
- **CI 与治理文档**：`.github/workflows/ci.yml`、`docs/architecture/decisions.md`（登记 ADR-0019）、`docs/dependencies.md`、`docs/roadmap.md`、`docs/s1-tauri-topology-evidence.md`（检查历史引用链接）。
- **后继变更前置关系**：本变更完成后，M3-2（`@auriga/contract-client` 传输内核 + 核心会话工作台）与 M3-3（外部原生会话/运维视图/真实 Harness 联合验收）直接基于本基座推进。

## Exploration

- **已确认的用户决策与依据**：
  - 用户明确确认 Milestone 3 按 **S1 + 3 变更** 推进（本变更为 M3-1）；
  - 用户明确确认 **A 方案**（守住运行时零 `MPL-2.0` 红线：优先排查 Tauri 最小特性裁剪，无法消除时保留极简 `dirs-sys` 补丁移除 `option-ext`）；
  - 用户明确确认 **M3-1 正式落地时一并清理移除** `spikes/s1-tauri-prototype/`、临时工作流与 `s1-topology-probe` 特性门；
  - S1 三平台实测结论已在 `docs/s1-tauri-topology-evidence.md` 合入 `main`：确认 M3 继续以 `AttachedOwnerPipe` 为首选、暂缓移除 `InProcessHost`、锁定三平台主窗口 `Origin`（Windows `http://tauri.localhost`，Linux/macOS `tauri://localhost`）、锁定 Linux 冷启动阻塞根因在于登录环境采集阻塞 `LocalOwnerListener` 监听。
- **术语复核与 ADR 计划**：
  - 复核 `docs/glossary.md`（将在实施阶段按需确认是否补充 `auriga-blob` / `AttachedOwnerPipe` 等条目）；
  - 本变更涉及桌面拓扑暂缓移除 `InProcessHost` 裁决、Tauri 构建期 `MPL-2.0` 豁免与 `dirs-sys` 运行时补丁边界、三平台 `auriga-blob` `Origin` 规则与可分离 `desktop-shell` 特性架构决策，将在实施时按 `AGENTS.md` 在 `docs/architecture/decisions.md` 正式登记 **ADR-0019**。
