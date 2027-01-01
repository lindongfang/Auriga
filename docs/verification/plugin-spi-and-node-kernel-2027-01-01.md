# 统一插件 SPI、对等内置插件与节点四层底架迁移验证记录

日期为 2027-01-01。
结论：`PARTIAL`（本分支 `refactor/plugin-spi-and-node-kernel` 完成 7 后端 Rust Crate + 1 桌面壳、4 纯净前端 npm Workspaces、Pi 私有自包含宿主脚本、`auriga-node` 四层底架、8 项工业级自动化架构门禁（`@ast-grep/cli` Tree-sitter Rust AST + `parse5` WHATWG HTML5 标准解析 + TS AST + `cargo metadata --locked`）、旧版 4-Crate 文档与废弃 `_arena/` 清理，以及四轮独立对抗审查与《Auriga 插件 SPI 与节点四层架构审查》全部 9 项缺陷闭环修复；`npm run verify` 连续两次幂等通过、合计 35 项自动化测试全绿、4 种内置插件 feature 裁剪组合 `cargo test --locked` 全绿与 `git diff --check` 零空白错误；涉及真实 Axum/SQLite/Codex daemon/Pi SDK/Tauri 运行态的集成与真机验收仍留待阶段 1 垂直切片执行）。

## 任务等级与高风险目录批准

- 任务等级：L2（跨模块架构重构与门禁边界升级，决策记录见 [ADR 005](../decisions/005-plugin-spi-and-node-kernel.md)）。
- 独立分支：从 `chore/bootstrap-engineering-foundation` 切出 `refactor/plugin-spi-and-node-kernel`，未触碰 `main`。
- 高风险目录变更批准：改动 `crates/auriga-platform/`、`crates/auriga-plugin-spi/`、`crates/auriga-harness/`、`crates/plugins/`、`crates/auriga-node/src/gateway/` 与 `crates/auriga-node/src/kernel/workspace/` 及全部四轮缺陷修复（含方案一门禁升级与第四轮方案 1 高价值收口）均已在编码前获人工明确确认。

## 落地迁移摘要

1. **后端 7+1 Rust Crate 重构**：[Cargo.toml](../../Cargo.toml) + [Cargo.lock](../../Cargo.lock) 升级为 8 成员：新增纯 `std`、零 `tokio` 的单一真相源 [auriga-plugin-spi](../../crates/auriga-plugin-spi/src/lib.rs)（统一段校验 `DriverId`、三环值契约、`PluginSessionEvent` 双轨枚举、`HarnessPlugin` trait 与严格 LF 防走私切帧器），由 [auriga-protocol](../../crates/auriga-protocol/src/lib.rs) 单向重导出并补全 `ApprovalScope::Delegation` 与阶段 3 `IntervenableTarget`；将内置官方插件拆为对等独立的 [auriga-plugin-codex](../../crates/plugins/auriga-plugin-codex/src/lib.rs) 与 [auriga-plugin-pi](../../crates/plugins/auriga-plugin-pi/src/lib.rs)（仅依赖 `auriga-plugin-spi` + `auriga-platform`，后者在内部自包含零第三方依赖的 [auriga-pi-host.mjs](../../crates/plugins/auriga-plugin-pi/host/auriga-pi-host.mjs)）；[auriga-harness](../../crates/auriga-harness/src/lib.rs) 提纯为零品牌通用插件宿主、无差别 `GuardedPlugin` 边界守卫与 Windows 大小写不敏感环境变量白名单过滤。
2. **节点四层正交底架（阶段 1 零二三期空壳）**：[auriga-node](../../crates/auriga-node/src/lib.rs) 重组为 `bootstrap/`（仅 [bootstrap/plugins.rs](../../crates/auriga-node/src/bootstrap/plugins.rs) 允许导入内置插件，默认开启 `builtin-codex`/`builtin-pi` features）、`kernel/{store,events,workspace,runtime,session,approval}/`（独立 4-Scope 幂等审批引擎含终态防覆写、独占纠偏锁与非静默/硬超时默认拒绝、双分区独立淘汰水位 `EventHub` 含 `ResumeControlOnly`、安全 Git 与 `WorktreeLifecycleState`、`SessionControlMode` / `BusyDispatchPolicy` / `SessionOwnerHook`）、`domains/direct/`（阶段 1 唯一业务域）与 `gateway/`；新增 [plugin_symmetry_contract.rs](../../crates/auriga-node/tests/plugin_symmetry_contract.rs) 验证内置与外部插件同构。
3. **前端保持严格 4 个纯净 npm Workspaces**：[packages/auriga-client](../../packages/auriga-client/src/index.ts) 拆出与 Rust SPI 严格三环同构嵌套的 `protocol/`、[auth/refresh-lock.ts](../../packages/auriga-client/src/auth/refresh-lock.ts)（唯一受控 `navigator.locks` 入口）、`transport/` 与按 `node_id` 隔离的 `nodes/node-scope.ts`；[packages/auriga-ui](../../packages/auriga-ui/src/index.ts) 拆出 `host/`、`query/`、`shell/`（`WorkbenchRegistry`）、`harness-renderer/`（零品牌硬编码三环渲染规划）与阶段 1 四大真实域 `features/{nodes,sessions,approvals,workspace}/`（双模态 `SessionView`）。
4. **门禁、权威文档同步与旧方案清理**：升级 [arch-check.mjs](../../scripts/arch-check.mjs)、[lint.mjs](../../scripts/lint.mjs)、[tsconfig.scripts.json](../../tsconfig.scripts.json) 与配套测试 [arch-boundaries.test.mjs](../../test/arch-boundaries.test.mjs)、[frontend-foundation.test.mjs](../../test/frontend-foundation.test.mjs)；清理废弃早期草稿目录 `docs/architecture/_arena/` 及全部 6 处现行文档旧 4-Crate/旧扁平模块名残留（将 [ADR 004](../decisions/004-architecture-pruning-and-boundaries.md) 标为 `Partially Superseded` 并统一对齐至 [ADR 005](../decisions/005-plugin-spi-and-node-kernel.md)），同步更新 [AGENTS.md](../../AGENTS.md)、[README.md](../../README.md)、[auriga-architecture.md](../architecture/auriga-architecture.md)、[auriga-harness-runtime.md](../architecture/auriga-harness-runtime.md)、[auriga-workflow-orchestration.md](../architecture/auriga-workflow-orchestration.md)、[001 技术选型](../decisions/001-auriga-technology-selection.md)、[003 节点自包含决策](../decisions/003-node-owned-orchestration.md)、[000 总纲](../requirements/000-auriga-product-roadmap.md) 与 [001 编排需求](../requirements/001-workflow-orchestration.md)。

## 独立审查 F1–F18 缺陷闭环记录

| 编号 | 缺陷摘要 | 修复落点 | 回归验证结果 |
| --- | --- | --- | --- |
| **F1** | `is_same_or_within_root` 放行 `..` 穿越并破坏 UNC / `.` 路径 | [auriga-platform/src/lib.rs](../../crates/auriga-platform/src/lib.rs) 改用结构化 Windows 盘符与 UNC 根解析，折叠 `.`、直接拒绝 `..` 与非法 ADS | PASS（单测覆盖 `..` 穿越、碰撞目录、`\\?\UNC\`、`.` 与 `PiPlugin`/`GuardedPlugin` 过滤） |
| **F2** | Rust 与 Node 双端 LF 切帧器存在超长帧尾段走私、CRLF 上限误杀、同块丢前置帧与 JS 宽松 UTF-8 4 项缺陷 | [auriga-plugin-spi/src/lib.rs](../../crates/auriga-plugin-spi/src/lib.rs) 与 [auriga-pi-host.mjs](../../crates/plugins/auriga-plugin-pi/host/auriga-pi-host.mjs) 同步引入 `discarding_oversized`、先剥 `\r` 再检上限、逐帧结果输出与 `TextDecoder('utf-8', { fatal: true })` | PASS（Rust 与 Node 双端单测均覆盖 4 项全部复现场景） |
| **F3** | `--no-default-features` 及单插件裁剪模式下 `cargo test` 失败 | [bootstrap/mod.rs](../../crates/auriga-node/src/bootstrap/mod.rs) 与 [plugin_symmetry_contract.rs](../../crates/auriga-node/tests/plugin_symmetry_contract.rs) 改为按 `cfg!(feature = "builtin-*")` 动态断言 | PASS（4 种 feature 裁剪组合 `cargo test --locked` 全绿） |
| **F4** | `GuardedPlugin::probe` 违规未降级 `Degraded`，且放行空白 `security_notes` 与 `runtime_topology` 篡改 | [auriga-harness/src/lib.rs](../../crates/auriga-harness/src/lib.rs) 统一经 `mark_degraded` 降级、检查非空白提示并校验 `caps.runtime_topology == manifest.runtime_topology` | PASS（覆盖已 `Ready` 插件二次探活违规降级、空白提示与拓扑伪造） |
| **F5** | `filter_allowed_env` 按大小写敏感匹配在 Windows 静默滤空核心系统变量 | [auriga-harness/src/lib.rs](../../crates/auriga-harness/src/lib.rs) 改为 ASCII 大小写不敏感匹配并保留宿主原键名 | PASS（覆盖 `Path`/`SystemRoot`/`ComSpec`/`windir` 混合大小写匹配） |
| **F6** | `DriverId::parse` 放行 `"builtin."` / `"plugin."` 等空名称段 | [auriga-plugin-spi/src/lib.rs](../../crates/auriga-plugin-spi/src/lib.rs) 增加 `EmptySegment` 段校验并严控 `is_builtin`/`is_external_plugin` 命名空间段数 | PASS（单测覆盖空段、首尾 `.`、连续 `..` 与缺失命名空间拦截） |
| **F7** | `ApprovalEngine` 存在并发纠偏踩踏解锁、`insert_pending` 覆写复活终态、纠偏期超时被静默吞掉 | [kernel/approval/mod.rs](../../crates/auriga-node/src/kernel/approval/mod.rs) 改为 `insert_pending` 拒重插、`begin_intervention` 校验 `lease_epoch` 与独占、`end_intervention` 核对 `turn_id`、超时返回 `ExpireOutcome` 并在解锁立转拒绝 + `force_expire_default_deny` 硬超时兜底 | PASS（单测覆盖全部 3 项攻防用例） |
| **F8** | `EventHub` 双分区共用淘汰水位导致高频瞬时流击穿未满控制面补帧窗口 | [kernel/events/mod.rs](../../crates/auriga-node/src/kernel/events/mod.rs) 拆分独立控制/瞬时淘汰水位并引入 `ReplayCheck::ResumeControlOnly` 与 `replay_control_since` | PASS（单测覆盖瞬时洪峰溢出后控制面事件仍可连续补帧，仅重启或控制区超窗重置） |
| **F9** | 前端 `DriverCapabilities` 拍平结构与 Rust 三环嵌套契约漂移 | [types.ts](../../packages/auriga-client/src/protocol/types.ts) 与 [harness-renderer/index.ts](../../packages/auriga-ui/src/harness-renderer/index.ts) 对齐完整三环嵌套结构（含 `runtimeTopology`、`core` 7 项三态与 `openExtensions.features`） | PASS（`frontend-foundation.test.mjs` 按三环嵌套结构通过并启用 `CapabilitySupport`） |
| **F10** | `stripRustCfgTest` 按首个 `#[cfg(test)]` 截断整份文件，一行注释即可致盲 Rust 机检 | [arch-check.mjs](../../scripts/arch-check.mjs) 改用单趟词法驱动的 `extractRustProductionViews` 按真实语法项/括号平衡精准剥离 `#[cfg(test)]` | PASS（单测覆盖顶部注释 `// #[cfg(test)]` 与中间测试函数后紧跟的生产违规） |
| **F11** | `stripRustCommentsAndStrings` 先删注释后删字符串，URL `//` 与 `"/*"`..`"*/"` 吞噬真实违规 | [arch-check.mjs](../../scripts/arch-check.mjs) 换为单趟词法器 `lexRustWithoutComments`，完整支持嵌套块注释、原始串 `r#"..."#` 与字符字面量 | PASS（单测覆盖同行 URL + `unsafe`/`axum` 与 `"/*"`..`"*/"` 夹 `rusqlite`） |
| **F12** | 四层与依赖门禁漏检 `super::`、分组 `use crate::{...}`、空格路径、`gateway -> bootstrap`、`use ::` / `extern crate` 与 `auriga-harness` 品牌硬编码 | [arch-check.mjs](../../scripts/arch-check.mjs) 全面升级 `containsRustCrateReference`、`containsForbiddenNodeModuleRef`、增补 `gateway -> bootstrap` 与 `crates/auriga-harness/src/` 零品牌扫描 | PASS（单测覆盖全部 5 类绕过与跨分号零误报验证） |
| **F13** | Rust 侧擦除字符串致 `"switch_session"` 100% 漏检；JS 侧漏检 Pi SDK 驼峰 `switchSession` | [arch-check.mjs](../../scripts/arch-check.mjs) 对 Rust 改用保留字符串的去注释生产视图扫描，双端同步拦截 `switch_session` 与 `switchSession` | PASS（单测覆盖 Rust 原始串 JSON-RPC 与 JS `session.switchSession()` 拦截） |
| **F14** | 阶段 1 空壳防线仅检查目录，放行 `collaboration.rs` / `workflows.ts` 等单文件空壳 | [arch-check.mjs](../../scripts/arch-check.mjs) 扩展 `validateNoPrematureStage23Shells` 同时拦截目录与 `.rs`/`.ts`/`.tsx`/`.js`/`.mjs` 单文件空壳 | PASS（临时目录单测验证单文件 `collaboration.rs` 与 `workflows.ts` 均被拦截） |
| **F15** | 前端与 Pi 私有宿主双向隔离漏检动态 `import()` 与相对路径导入前端产物 | [arch-check.mjs](../../scripts/arch-check.mjs) 用 TS AST 统一抽取静态 `import`/`export`、动态 `import()` 与 `require()`，并基于真实路径解析拦截双向越界导入 | PASS（单测覆盖前端动态 `import()` 与 Pi 宿主 `../../../../packages/...` 相对路径导入） |
| **F16** | `validateNoRawNavigatorLocks` 漏检嵌套解构、白名单内非空断言/两步绕过与 HTML 内联 `<script>` | [arch-check.mjs](../../scripts/arch-check.mjs) 与 [build.mjs](../../scripts/build.mjs) 补齐递归嵌套解构、白名单强制可选链且禁 `!` 断言、以及双端源码与 `dist/` HTML 内联 `<script>` 提取扫描 | PASS（单测覆盖嵌套解构、白名单 `!` / 两步绕过与内联 `<script>` 拦截） |
| **F17** | `PROTOCOL_VERSION` / `PLUGIN_SPI_VERSION` 校验未去注释且硬编码单引号 | [arch-check.mjs](../../scripts/arch-check.mjs) 改用词法去注释 `extractRustPubConstStr` 与 TS AST `extractExportedTsConstString`（免疫注释伪造、单双引号通吃） | PASS（单测覆盖注释含旧版本掩盖漂移与双引号合法声明） |
| **F18** | `tsconfig.scripts.json` 遗漏 `crates/plugins/auriga-plugin-pi/host/**/*.js` | [tsconfig.scripts.json](../../tsconfig.scripts.json) 补齐 `**/*.js` 与 `**/*.mjs` 双覆盖，与 `lint.mjs`/`arch-check.mjs` 完全对齐 | PASS（单测断言配置双覆盖且 `npm run typecheck` 全绿） |

## 第二轮交叉审查 R2-F1–R2-F12 缺陷闭环记录

| 编号 | 缺陷摘要 | 修复落点 | 回归验证结果 |
| --- | --- | --- | --- |
| **R2-F1** | `after_verbatim[..4]` 未校验 UTF-8 字符边界，输入 `\\?\中文` / `\\?\a🔥` 直接 Panic | [auriga-platform/src/lib.rs](../../crates/auriga-platform/src/lib.rs) 改用字节切片 `as_bytes().get(..4).is_some_and(...)` 判断 | PASS（单测覆盖 `auriga-platform`、`GuardedPlugin` 与 `PiPlugin` 零 Panic 过滤） |
| **R2-F2** | `parse_drive_root` 对 `bytes.len() == 2` 特判将 `"D:"` 与 `\\?\D:` 误判为根目录 `"d:/"` | [auriga-platform/src/lib.rs](../../crates/auriga-platform/src/lib.rs) 移除 `len == 2` 分支，强制要求 `bytes.len() >= 3 && bytes[2] == b'/'` | PASS（单测覆盖 `"D:"` / `\\?\D:` 拒收与 `D:\` / `\\?\D:\` 放行） |
| **R2-F3** | Rust `max_frame_bytes + 1` 在 `usize::MAX` 整数溢出；Node `TextDecoder` 漏设 `ignoreBOM: true` 剥离 BOM | [auriga-plugin-spi/src/lib.rs](../../crates/auriga-plugin-spi/src/lib.rs) 改用 `checked_add(1)`；[auriga-pi-host.mjs](../../crates/plugins/auriga-plugin-pi/host/auriga-pi-host.mjs) 启用 `ignoreBOM: true` 与安全减法比较 | PASS（Rust 覆盖 `usize::MAX` 与 BOM 保留，Node 覆盖 BOM 原样保留） |
| **R2-F4** | `extractRustProductionViews` 遇字段/变体/元组逗号项 `#[cfg(test)]` 跨过 `,` 和外层 `}` 吞噬生产代码 | [arch-check.mjs](../../scripts/arch-check.mjs) 追踪三类括号与泛型尖括号深度，区分项声明与逗号项，遇顶层 `,` 或外层闭合括号（不消费）立即停止 | PASS（覆盖结构体字段、无尾逗号字段、元组元素与泛型测试函数零误报） |
| **R2-F5** | `matchRustCharLiteralEnd` 截断 `'\''`/`b'\''` 并按 UTF-16 +2 失配非 BMP `'🦀'` 导致词法脱轨 | [arch-check.mjs](../../scripts/arch-check.mjs) 强制跳过转义体并按 `codePointAt` 码点长度定位闭合 `'` | PASS（覆盖 `'\''`、`b'\''`、`'🦀'` 与生命周期 `'a`） |
| **R2-F6** | `use crate::{...}` 遇嵌套花括号截断，漏检 `r#` 原始标识符、`use ::{rusqlite}`、`extern crate self as` 与 `use super::super as` 别名 | [arch-check.mjs](../../scripts/arch-check.mjs) 引入花括号平衡 `use` 树递归展开、`r#` 归一化与同文件根别名收敛追踪 | PASS（覆盖嵌套分组、`r#domains`/`r#rusqlite`/`r#axum`、`use ::{...}` 与两类根别名） |
| **R2-F7** | 白名单放行 `?.locks.request` 与 `(?.locks)!.request`；非白名单漏检参数解构、IIFE、`for-of` 与计算属性 `['locks']` | [arch-check.mjs](../../scripts/arch-check.mjs) 补齐白名单外层 `!`/无可选链消费检测与非白名单全解构形态及 `ComputedPropertyName` 解析 | PASS（单测覆盖全部 6 类绕过，同时放行合法 [refresh-lock.ts](../../packages/auriga-client/src/auth/refresh-lock.ts)） |
| **R2-F8** | `extractInlineScriptsFromHtml` 用 `/\bsrc\s*=/i` 把 `<script data-src="...">` 误判为外链脚本漏扫 | [arch-check.mjs](../../scripts/arch-check.mjs) 改用 HTML 属性表解析 `parseHtmlAttributes(attrs).has('src')` | PASS（覆盖 `data-src` 内联提取拦截与真实 `src` 外链跳过） |
| **R2-F9** | `validateDesktopNoPwa` 漏检多 token `rel="preload manifest"` 及桌面 HTML 内联 `<script>` 中的 SW API | [arch-check.mjs](../../scripts/arch-check.mjs) 按空白分词检查 `<link rel>` token 并对桌面 HTML 内联脚本同步扫描 SW API 与 `onfetch` | PASS（单测覆盖 `preload manifest` 与桌面内联 `<script data-src>` 全部拦截） |
| **R2-F10** | Pi 宿主隔离漏检 `react-dom/client`、`react/jsx-runtime` 与 `createRequire(import.meta.url)(...)` 链式/别名调用 | [arch-check.mjs](../../scripts/arch-check.mjs) 增补 `react/` 与 `react-dom/` 前缀判定，并在 `extractJsModuleSpecifiers` 识别 `createRequire` 链式与别名调用 | PASS（单测覆盖 2 类子路径导入与 2 类 `createRequire` 绕过） |
| **R2-F11** | `validateServiceWorkerBehavior` 与 `validateDesktopNoPwa` 均遗漏 `self.onfetch` | [arch-check.mjs](../../scripts/arch-check.mjs) 将 VM 沙箱中的 `selfMock.onfetch` 纳入 `fetchHandlers` 实测，并在桌面守卫拦截 `self.onfetch` | PASS（单测覆盖 Web SW `self.onfetch` 劫持拦截与桌面源码/HTML `onfetch` 拦截） |
| **R2-F12** | `extractRustPubConstStr` 在含字符串文本上正则匹配，被前置 `#[doc = r#"pub const PROTOCOL_VERSION..."#]` 欺骗 | [arch-check.mjs](../../scripts/arch-check.mjs) 改为仅在词法隔离的 `prodSegments` token 流上匹配 `code` 序列与紧随 `string` token | PASS（单测覆盖前置 `#[doc = r#"..."]` 与普通字符串均无法掩盖 `"v2"` 漂移） |

## 第三轮交叉审查 R3-F1–R3-F13 与方案一门禁升级闭环记录

按方案一在根 [package.json](../../package.json) 引入工业级解析工具 `@ast-grep/cli`（Tree-sitter Rust 真语法树，封装于 [rust-ast.mjs](../../scripts/rust-ast.mjs)）与 `parse5`（WHATWG HTML5 标准解析器），彻底废弃手写 Rust 词法器/括号平衡器与 HTML 正则，并一次性闭环全部 13 项三轮问题：

| 编号 | 缺陷摘要 | 修复落点 | 回归验证结果 |
| --- | --- | --- | --- |
| **R3-F1** | `parse_windows_absolute_path` 调用 `raw.trim()` 静默剥除 NTFS 独立目录的 Unicode/ASCII 空白与 verbatim 尾空格 | [auriga-platform/src/lib.rs](../../crates/auriga-platform/src/lib.rs) 移除 `raw.trim()`，直接拒绝控制字符与首尾/段尾空白（保留目录名中间正常空格） | PASS（`auriga-platform`、`GuardedPlugin`、`PiPlugin` 单测全覆盖 4 类空白泄漏归零） |
| **R3-F2** | `ApprovalEngine::resolve` 未拒绝空或纯空白 `idempotency_key` | [kernel/approval/mod.rs](../../crates/auriga-node/src/kernel/approval/mod.rs) 新增 `ApprovalError::InvalidIdempotencyKey` 并在入口拒绝空白键 | PASS（单测覆盖 `""` 与 `"   \t "` 均拒收且保持原状态） |
| **R3-F3** | 弱关键字字段 `pub default: bool,` 与字面量 `flag: 1 < 2,` 误触发手写 `#[cfg(test)]` 跳过逻辑 | [rust-ast.mjs](../../scripts/rust-ast.mjs) 改由 `@ast-grep/cli` Tree-sitter Rust 真 AST 精确排除 `#[cfg(test)]` 节点与子树 | PASS（单测覆盖弱关键字字段与 `<` 比较字面量零吞噬） |
| **R3-F4** | Rust 2024 `-> impl Sized + use<'a>` 与 `let r#use = { ... }` 劫持正则 `use` 抽取 | [rust-ast.mjs](../../scripts/rust-ast.mjs) 改用 Tree-sitter `kind: use_declaration` 精确提取真实导入声明 | PASS（单测覆盖 `use<'a>` 与 `r#use` 不再干扰下文违规检测） |
| **R3-F5** | 漏检 `use crate::*;` / `use super::super::*;` 根通配及 `self::super::super` 前缀与根别名 | [arch-check.mjs](../../scripts/arch-check.mjs) 结合模块深度拦截根通配并统一剥离前导 `self::` 解析 `super::` 与根别名 | PASS（单测覆盖 4 类通配与 `self::super::` 绕过） |
| **R3-F6** | SW VM 沙箱 `self !== globalThis`，放行 `globalThis.onfetch` 与裸 `onfetch` 劫持 | [arch-check.mjs](../../scripts/arch-check.mjs) 与 [frontend-foundation.test.mjs](../../test/frontend-foundation.test.mjs) 将 `swGlobal` 自身作为 VM 上下文并设 `self = globalThis = swGlobal` | PASS（单测覆盖 `globalThis.onfetch` 与裸 `onfetch` 劫持拦截） |
| **R3-F7** | HTML 正则遇引号内 `>`（`title="a>b"`）与闭合空白 `</script >` 提前截断 | [arch-check.mjs](../../scripts/arch-check.mjs) 改用 WHATWG HTML5 标准解析器 `parse5` 完整解析 DOM 树 | PASS（单测覆盖引号内 `>` 与 `</script >` 的 Web/Desktop HTML 全部拦截） |
| **R3-F8** | `validateDesktopNoPwa` 漏检 `globalThis.addEventListener`、裸 `addEventListener`、模板串 `` `fetch` ``、`navigator['serviceWorker']`、解构与 `['onfetch']` | [arch-check.mjs](../../scripts/arch-check.mjs) 改为 TS AST 统一检测桌面代码与内联脚本中的 `serviceWorker`、`fetch` 监听与 `onfetch` | PASS（单测覆盖全部 5 项绕过精准拦截） |
| **R3-F9** | 白名单放行 `const { request } = runtime.navigator?.locks`；非白名单漏检数组解构、逻辑/三元与 `Reflect.get` | [arch-check.mjs](../../scripts/arch-check.mjs) 在白名单拦截解构 `?.locks`，在统一 AST 检测中递归展开 `\|\|`/`??`/`&&`/三元、数组解构与 `Reflect.get` | PASS（单测覆盖全部 5 项绕过且放行合法 [refresh-lock.ts](../../packages/auriga-client/src/auth/refresh-lock.ts)） |
| **R3-F10** | 全仓 6 项脚本与 `tsconfig.scripts.json` 遗漏 `.cjs` 及大小写不敏感扩展名 | 同步更新 [arch-check.mjs](../../scripts/arch-check.mjs)、[lint.mjs](../../scripts/lint.mjs)、[format-check.mjs](../../scripts/format-check.mjs)、[secret-scan.mjs](../../scripts/secret-scan.mjs)、[build.mjs](../../scripts/build.mjs)、[test.mjs](../../scripts/test.mjs) 与 [tsconfig.scripts.json](../../tsconfig.scripts.json) | PASS（覆盖 `.cjs`/`.jsx`/`.mts`/`.cts` 及全部扩展名小写化） |
| **R3-F11** | Pi 宿主隔离漏检 `process.getBuiltinModule('node:module')`、解构 `createRequire`、`await import`、先声明后赋值与二次别名 | [arch-check.mjs](../../scripts/arch-check.mjs) 在 `extractJsModuleSpecifiers` 迭代收敛追踪全部 `node:module` 与 `createRequire` 别名链 | PASS（单测覆盖内置模块调用与解构/重赋值/二次别名全部拦截） |
| **R3-F12** | 纯净 Web 零 Tauri 门禁漏检 Tauri 2 运行时全局对象 `__TAURI_INTERNALS__` 与 `__TAURI_IPC__` | [arch-check.mjs](../../scripts/arch-check.mjs) 与 [build.mjs](../../scripts/build.mjs) 统一启用 `TAURI_FORBIDDEN_PATTERN` 覆盖 `__TAURI(?:_[A-Z0-9_]+)?__` | PASS（单测覆盖 `__TAURI_INTERNALS__` 与 `__TAURI_IPC__`） |
| **R3-F13** | 前置子模块 `mod legacy_v1 { pub const PROTOCOL_VERSION: &str = "v1"; }` 遮蔽顶层版本常量 | [rust-ast.mjs](../../scripts/rust-ast.mjs) 以 Tree-sitter `inside: { kind: source_file, stopBy: neighbor }` 严格限定模块顶层作用域 | PASS（单测覆盖子模块遮蔽与注释夹杂提取真实 `"v2"`） |

## 第四轮交叉审查（方案 1 高价值收口）闭环记录

经第四轮 3 路独立对抗审查（`Interrogate`）交叉验证后，按人工确认的方案 1 修复全部 3 项运行期缺陷（R4-F1/F2/F3）与高价值门禁项（R4-F4/F5/F6/F7/F8-Rust/F9-轻量/F10/F12），并在门禁防呆定位上正式封板（不再针对蓄意混淆宏展开与深层动态污点分析继续堆叠静态脚本规则，由 PR 复核与编译器/阶段 1 集成测试兜底）：

| 编号 | 缺陷摘要 | 修复落点 | 回归验证结果 |
| --- | --- | --- | --- |
| **R4-F1** | `fs_guard` 存在 NTFS 段尾点号 `.` 跨目录泄漏、UNC 根段空白、相对路径控制字符/空白、Verbatim 误折叠 `.` 与非 ASCII 目录大小写误杀 | [auriga-platform/src/lib.rs](../../crates/auriga-platform/src/lib.rs) 补齐 `validate_relative_subpath` 与 `parse_unc_root` 空白/控制字符/尾点号拦截、Verbatim 禁折 `.`、Unicode `to_lowercase()` | PASS（覆盖 UNC 空白、段尾点号、Verbatim `.`、`Café`/`CAFÉ` 与相对路径控制字符） |
| **R4-F2** | `GuardedPlugin` 对 `Degraded` 插件不阻断 `list_native_sessions`，且安全提示放行零宽/控制字符 | [auriga-harness/src/lib.rs](../../crates/auriga-harness/src/lib.rs) 引入 `has_visible_text` 过滤不可见字符并在 `list_native_sessions` 拦截 `Degraded`/`Stopped` | PASS（覆盖 `\u{200B}`/`\x07\x00` 拒收与 `Degraded` 状态阻断） |
| **R4-F3** | Node `StrictLfFrameDecoder` 构造函数未校验 `maxFrameBytes` 为非负安全整数（`NaN` 禁用 OOM 上限、`-1` 产双错） | [auriga-pi-host.mjs](../../crates/plugins/auriga-plugin-pi/host/auriga-pi-host.mjs) 构造校验 `Number.isSafeInteger(maxFrameBytes) && maxFrameBytes >= 0` | PASS（单测断言 `NaN`/`-1`/`Infinity`/`1.5` 均抛 `RangeError`） |
| **R4-F4** | `is-cfg-test-attr` 正则将 `#[cfg(all(any(windows, test)))]`、`#[cfg(all(/* , test */))]`、`#[cfg(test_flag)]` 误判为测试属性且误杀合法 `all(any(windows, unix), test)` | [rust-ast.mjs](../../scripts/rust-ast.mjs) 改用 `ast-grep` secondary labels + 去注释括号平衡递归 `isGuaranteedTestCfgAttribute` | PASS（覆盖全部 3 类生产绕过与合法嵌套测试属性零误报） |
| **R4-F5** | `all-unsafe` 漏检 Rust 2024 `#[unsafe(...)]` 属性与含空白/注释的 `unsafe trait` | [rust-ast.mjs](../../scripts/rust-ast.mjs) 覆盖 `attribute_item` 与 `isRealRustUnsafeNode` 去注释头部判定 | PASS（覆盖 `#[unsafe(no_mangle)]`、`pub (crate) unsafe trait`、`pub /* c */ unsafe trait`） |
| **R4-F6** | `Cargo.toml` `dep.rename` 与 `#[path = "..."]` 绕过 `auriga-node` 四层隔离 | [arch-check.mjs](../../scripts/arch-check.mjs) 提取 `metadata` 的 `dep.rename` 别名并由 [rust-ast.mjs](../../scripts/rust-ast.mjs) 拦截分层模块内 `#[path = "..."]` | PASS（覆盖 `codex-alias`/`sqlite_db`/`http_fw` 重命名与 `#[path]` 拦截） |
| **R4-F7** | `extractRustPubConstStr` 被 `#[cfg(any())]` / `#[cfg(not(windows))]` 死分支遮蔽且拒尾随注释 | [rust-ast.mjs](../../scripts/rust-ast.mjs) 排除 Windows 死分支、同名冲突置 `null` 并支持前后注释 | PASS（覆盖死分支穿透、冲突防假绿与 `"v1" /* frozen */;`） |
| **R4-F8（Rust）** | Rust 字符串 `\xNN`/`\u{...}`/续行与 `b"..."`/`c"..."` 绕过品牌与 `switch_session` 禁令 | [rust-ast.mjs](../../scripts/rust-ast.mjs) 扩展 `prod-string` 与 `decodeRustStringLiteral` 完整解码 | PASS（覆盖十六进制转义、字节串与行续接） |
| **R4-F9（轻量）** | `validateNoRawNavigatorLocks` 漏检 `const nav = navigator` 直接别名与白名单两步裸调 / `\|\|` 解构 | [arch-check.mjs](../../scripts/arch-check.mjs) 补齐直接别名追踪与白名单局部变量判空守卫校验 | PASS（覆盖 3 类绕过且放行合法 [refresh-lock.ts](../../packages/auriga-client/src/auth/refresh-lock.ts)） |
| **R4-F10** | 桌面漏检 UTF-8 BOM 清单 JSON、`.manifest` 与 `this`/`window`/别名 SW；Web 漏检 `npm:@tauri-apps/` 别名 | [arch-check.mjs](../../scripts/arch-check.mjs) 剥除 BOM、纳入 `.manifest`、扩展 `isSwGlobalTarget` 并检查 `npm:@tauri-apps/` 规格值 | PASS（覆盖全部 6 项桌面与 Web 绕过） |
| **R4-F12** | SW VM 沙箱缺少标准 `caches`/`fetch` 全局对象放行特性守卫劫持 | [arch-check.mjs](../../scripts/arch-check.mjs) 与 [frontend-foundation.test.mjs](../../test/frontend-foundation.test.mjs) 注入 `caches`/`fetch` 桩 | PASS（覆盖特性守卫下的 `/api/` 劫持拦截） |

## 独立架构审查《Auriga 插件 SPI 与节点四层架构审查》9 项缺陷闭环记录

针对独立只读审查报告全部 9 项（3 项 P1 + 5 项 P2 + 1 项 P3）的通用治本修复：

| 编号 | 级别 | 缺陷摘要 | 修复落点 | 回归验证结果 |
| --- | --- | --- | --- | --- |
| **#1** | P1 | Unicode `to_lowercase()` 模拟 NTFS 导致 `K`/`K` 串目录、`ΟΣ`/`οσ` 误杀合法会话 | [auriga-platform/src/lib.rs](../../crates/auriga-platform/src/lib.rs) 改用 Windows 内核文件句柄身份（`CreateFileW` + `GetFileInformationByHandle` 卷序列号与文件索引）裁决磁盘已存在路径，离线路径退回 Windows 原生 `CompareStringOrdinal` | PASS（真机实盘目录与离线单测验证 `K` ≠ `K` 且 `ΟΣ` == `οσ`） |
| **#2** | P1 | `ApprovalEngine::resolve` 允许向 `ToolCall` 提交空 `UserInputReply` 占用终态 | [kernel/approval/mod.rs](../../crates/auriga-node/src/kernel/approval/mod.rs) 新增 `validate_decision_for_scope` 严格按作用域校验决策类型与非空负载，非法决策直接拒收不占终态 | PASS（覆盖 `ToolCall` 拒空回复、`UserInput` 拒空回复与 `Approve`） |
| **#3** | P1 | `createNodeScope` 持有外部可变对象引用，切换节点篡改配置导致旧作用域串地址 | [node-scope.ts](../../packages/auriga-client/src/nodes/node-scope.ts) 构造时复制并 `Object.freeze` 端点快照与缓存前缀 | PASS（单测复用篡改原配置对象验证旧 `NodeScope` 地址与游标零串扰） |
| **#4** | P2 | 直聊 `OwnerKind::Direct` 无可纠偏目标审批可误入阶段 3 流程纠偏并延期常规超时 | [kernel/approval/mod.rs](../../crates/auriga-node/src/kernel/approval/mod.rs) 在 `begin_intervention` 强制要求 `WorkflowGate + WorkflowStep + !intervenable_targets.is_empty()` | PASS（单测验证直聊 `ToolCall` 拒入纠偏且超时立转 `ExpiredDefaultDenied`） |
| **#5** | P2 | `StandardSlots.interactions` 混用工具审批与扩展弹窗，致 Pi 无法在 `Unsupported` 下合法开启扩展 UI | [auriga-plugin-spi/src/lib.rs](../../crates/auriga-plugin-spi/src/lib.rs)、[auriga-harness/src/lib.rs](../../crates/auriga-harness/src/lib.rs)、[auriga-plugin-pi/src/lib.rs](../../crates/plugins/auriga-plugin-pi/src/lib.rs) 与 [types.ts](../../packages/auriga-client/src/protocol/types.ts) 将槽位细分为 `native_approvals` 与 `extension_ui` | PASS（Pi 可信工作区同时诚实报 `Unisolated/Unsupported` 并合法启用 `extension_ui`） |
| **#6** | P2 | 第三环 `OpenExtensions` 缺少定版文档约定的 `input_schema`、非字符串特性值与 `ExtensionEvent` | [auriga-plugin-spi/src/lib.rs](../../crates/auriga-plugin-spi/src/lib.rs)、[auriga-protocol/src/lib.rs](../../crates/auriga-protocol/src/lib.rs) 与 [types.ts](../../packages/auriga-client/src/protocol/types.ts) 补齐 `input_schema`、`ExtensionValue` 与瞬时态 `ExtensionEvent` 双端同构导出 | PASS（Rust 与 TS 双向编译与单测均通过） |
| **#7** | P2 | `auriga-node/src/lib.rs` 若 `pub use gateway::...` 重导出可绕过分层检查 | [arch-check.mjs](../../scripts/arch-check.mjs) 禁止 crate 根重导出 `gateway`/`domains`/`bootstrap` 成员 | PASS（单测验证 `pub use gateway::WebAssetMode` 被立即拦截） |
| **#8** | P2 | `const { navigator: nav } = globalThis` 对象解构改名漏报 Web Locks 与桌面 SW 门禁 | [arch-check.mjs](../../scripts/arch-check.mjs) 在 `collectNavAliases` 补齐 `ObjectBindingPattern` 递归提取 | PASS（单测覆盖 Web Locks 与桌面 `serviceWorker` 双端拦截） |
| **#9** | P3 | 新增合法 `.test.cjs` 会令 `test/arch-boundaries.test.mjs` 发现器自检断言失败 | [arch-boundaries.test.mjs](../../test/arch-boundaries.test.mjs) 同步正则为 `/\.test\.(?:mjs\|js\|cjs)$/i` | PASS（与 `scripts/test.mjs` 完全对齐） |
| **F3** | P2 | 进程内插件 `probe`/`list_native_sessions` 发生 `panic!` 会逃逸宿主且残留 `Ready` 状态 | [auriga-harness/src/lib.rs](../../crates/auriga-harness/src/lib.rs) 以 `catch_unwind` 隔离进程内插件 panic，探活崩溃立即降级 `Degraded` 并阻断后续查询 | PASS（单测覆盖探活与列会话 panic 隔离及降级阻断） |
| **F7** | P2 | Rust 分层检查遗漏单文件模块（`src/kernel.rs`）与同 crate 非 `tests/` 目录（`examples/`、`benches/`、`build.rs`）；同时根治 `rust-ast.mjs` 嵌套 `cfg-test` JSON 体积膨胀 | [arch-check.mjs](../../scripts/arch-check.mjs) 识别 `<layer>.rs`/`<layer>/` 并覆盖非 `tests/` 全部 target；[rust-ast.mjs](../../scripts/rust-ast.mjs) 改用 `cfg-test-spans` 宿主字节区间排除（消除 73MB `ENOBUFS` 风险） | PASS（单测覆盖 `src/kernel.rs` 反向依赖、`use super::*;`、`examples/`/`benches/` 直导内置插件及全部 R1–R4 对抗用例） |
| **F8** | P2 | 非 `gateway/` HTTP/WS 禁令名单遗漏 `http`、`http_body`、`tungstenite`、`axum_core` | [arch-check.mjs](../../scripts/arch-check.mjs) 统一补齐名单并同步 `cratePolicies` 与 `dep.rename` 提取 | PASS（单测覆盖 `http::StatusCode`、`tungstenite::Message` 与重命名别名拦截） |
| **F9** | P2 | `.jsx` 语法错误绕过 `lint.mjs` 且 4 个前端 `tsconfig.json` 遗漏 `.mts`/`.cts` | [lint.mjs](../../scripts/lint.mjs) 新增 TypeScript `checkJsxSyntax` 校验；4 个前端 `tsconfig.json` 补齐 `src/**/*.mts` 与 `src/**/*.cts` | PASS（单测覆盖坏 `.jsx` 报 `TS17002` 与 4 个前端 `tsconfig` 全覆盖） |

## 已执行检查与实测结果

| 检查项 | 命令 | 结果 | 实测摘要 |
| --- | --- | --- | --- |
| 锁文件与工具链检查 | `npm run deps:check` | PASS | 4 个纯净前端 npm workspaces + 8 成员 `Cargo.lock --locked` + `rustc 1.101.0` |
| 格式化检查 | `npm run format` | PASS | 全仓 88 个文本/配置/文档文件 + `cargo fmt --all -- --check` 零差异 |
| Lint 静态检查 | `npm run lint` | PASS | 30 个 JS/TS 文件（含 [rust-ast.mjs](../../scripts/rust-ast.mjs) 与 [auriga-pi-host.mjs](../../crates/plugins/auriga-plugin-pi/host/auriga-pi-host.mjs)）+ `cargo clippy --locked --workspace --all-targets -- -D warnings` 0 警告 |
| 类型检查 | `npm run typecheck` | PASS | 4 个前端 workspace 严格 `tsc --build` + `scripts/`、`test/` 与 `auriga-pi-host`（含 `.cjs`/`.js`/`.mjs`）严格 JS 类型检查通过 |
| 架构边界机检 | `npm run arch:check` | PASS | 8 成员依赖图 + `@ast-grep/cli` Tree-sitter Rust 真 AST（`cfg-test-spans` 线性区间排除）+ `parse5` WHATWG HTML5 标准解析 + TS AST 守卫 + `self === globalThis` + `caches`/`fetch` SW 实测 + 全仓 33 篇文档 / 392 条链接 0 断链（且现行文档旧 4-Crate 口径扫描 `LEGACY_HITS=0`） |
| 密钥扫描 | `npm run secret-scan` | PASS | 74 个项目源码与配置文件无硬编码凭据 |
| 双产物与二进制构建 | `npm run build` | PASS | `apps/web/dist`（纯净 Web/PWA、SW 字节一致与多监听器/`onfetch` 放行、零 Tauri 1/2）+ `apps/desktop/dist`（零 PWA/SW）+ `auriga-node`（`protocol v1, spi 1.0, platform windows \| mode=Headless \| plugins=2`）与 `auriga-desktop` 冒烟通过 |
| 单元测试与契约测试 | `npm test` | PASS | Rust 20 pass / 0 fail（覆盖 8 个 crate 与 `plugin_symmetry_contract`）+ Node 15 pass / 0 fail（合计 35 pass，含全部对抗审查与架构审查 9 项回归用例） |
| 4 组 feature 裁剪实测与幂等校验 | 4 种 feature 组合 `cargo test --locked -p auriga-node` + `npm run verify` + `git diff --check` | PASS | 默认双内置、`--no-default-features`、仅 `builtin-codex`、仅 `builtin-pi` 四组测试全部 PASS；0 空白错误 |

## 未执行项与剩余风险

| 未执行项 | 原因与后续缓解 |
| --- | --- |
| 真实网络网关（Axum）、SQLite WAL、Codex 共享 daemon、Pi SDK 运行时与 Tauri 2 真机联调 | 本次为架构与工程骨架迁移 PR（零外部 crates.io 依赖变动），真实运行态集成与端到端黑盒验收按阶段 1 垂直切片逐步接入并在本目录持续留痕 |
| GitHub Actions 远端 `windows-latest` Runner 实跑 | 需推送分支至远端后确认 CI 工作流执行结果与本地 `npm run verify` 一致 |
