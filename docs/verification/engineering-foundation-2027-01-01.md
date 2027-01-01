# 工程底座、Vibe Coding 护栏与 CI 门禁验证记录

日期为 2027-01-01。
结论：`PARTIAL`（首轮实现及三轮独立审查——[首轮 12 项](engineering-foundation-review-2027-01-01.md)、[二轮 10 项](engineering-foundation-recheck-2027-01-01.md)、[三轮 5 项（零新 P1）](engineering-foundation-third-review-2027-01-01.md)——共 27 项意见均已完成修复、干净隔离沙箱逐项复验与主工作区连续两次 `npm run verify` 幂等通过，合计 23 个自动化测试通过；远端 GitHub Actions 实机运行因仓库尚未配置远端暂未执行）。

## 任务范围与高风险审批

- 任务等级：L2（跨模块工程底座、安全护栏与 CI 门禁升级）。
- 分支基线：从本地 `main`（`5830ad4`）切出独立分支 `chore/engineering-foundation`。
- 高风险目录审批：修改 [.github/workflows/ci.yml](../../.github/workflows/ci.yml) 及创建/加固 `crates/auriga-platform/`、`crates/auriga-harness/`、`crates/auriga-node/src/{gateway,workspace}/` 均已在执行前获得人工明确批准。

## 落地内容摘要

1. **Rust Workspace 最小可编译骨架**：[Cargo.toml](../../Cargo.toml) + [Cargo.lock](../../Cargo.lock)，包含 `auriga-protocol`、`auriga-platform`（唯一允许 `#[cfg(windows)]` OS FFI，内置相对路径防 `..` 与 NTFS ADS 初筛）、`auriga-harness`（驱动 ID 字符集校验与协议严格对齐）、`auriga-node`（阶段 1 四模块 `gateway/`、`session/`、`store/`、`workspace/` 及两端 `DriverId` 契约集成测试，不预建阶段 2/3 空壳）与 `apps/desktop/src-tauri`；除 `auriga-platform` 外全部 Cargo target 入口强制 `#![forbid(unsafe_code)]`。
2. **npm workspaces 双前端最小骨架**：[package.json](../../package.json) + [tsconfig.json](../../tsconfig.json) 串联 `packages/auriga-client`（含 URL 斜杠归一与唯一受控 `withTokenRefreshLock` 封装）、`packages/auriga-ui`、`apps/web`（纯净 Web/PWA，含 `sw.js` 第一行放行 `/api/` 与非 GET 护栏）及 `apps/desktop`（独立无 PWA/SW 产物）；各包 `tsBuildInfoFile` 统一收口于 `./dist/tsconfig.tsbuildinfo` 避免清空 `dist/` 后残留幽灵增量缓存；已清理旧占位文件 `src/index.js`、`test/index.test.js`、`jsconfig.json`。
3. **统一本地/CI 门禁与架构边界机检**：以 `deps:check` 置首串联全部 8 项门禁（所有 Cargo 步骤统一强制 `--locked`），升级 [arch-check.mjs](../../scripts/arch-check.mjs) 改用 `cargo metadata --locked` 校验含平台条件依赖的真实依赖图与全非 platform target `#![forbid(unsafe_code)]`、以 `node:vm` 实测真实 `sw.js` 放行行为、拦截桌面任意换名 PWA 清单及 `<link rel="manifest">`、禁止在受控封装外裸调 `navigator.locks`、核验协议版本同步与全仓 Markdown 断链。
4. **Vibe Coding 规范与 Windows CI 升级**：更新 [AGENTS.md](../../AGENTS.md)（明确区分“已由 `arch:check`/`build` 自动化机检”与“运行期/人工复核”红线）、[README.md](../../README.md) 与 [.github/workflows/ci.yml](../../.github/workflows/ci.yml)（切换 `windows-latest`，锁定 Node `22.20.0` + Rust `1.101.0`，共享单一入口 `npm run verify`）。

## 独立审查（12 项）闭环与隔离沙箱负例复验

保留 [engineering-foundation-review-2027-01-01.md](engineering-foundation-review-2027-01-01.md) 原文不变作为历史审计快照。针对其检出的 12 项意见（P1 3 项、P2 8 项、P3 1 项），全部完成修复并按“合并前的复验标准”在独立干净副本（跳过 `node_modules`/`dist`/`target`/`*.tsbuildinfo`，单独 `CARGO_TARGET_DIR`，先执行 `npm ci --prefer-offline --no-audit --no-fund`）中逐项注入负例实测：

| 审查项 | 修复落点 | 干净沙箱负例实测结果 |
| --- | --- | --- |
| P1 #1 新增失败测试漏跑 | [test.mjs](../../scripts/test.mjs) 自动递归发现 `test/**/*.test.{mjs,js}` | `npm run verify` 退出 `1`，明确运行并报告新增 `review: new regression test`（`caught_in_test=true`） |
| P1 #2 过期 `Cargo.lock` 被改写且 `--no-deps` 漏查 | [package.json](../../package.json) 将 `deps:check` 置首；[dependency-check.mjs](../../scripts/dependency-check.mjs) 改用完整 `cargo metadata --locked`；`lint`/`test`/`build`/`arch:check` 全加 `--locked` | `verify_exit=1`、`lint_exit=1`，两次运行后过期 `Cargo.lock` SHA-256 均逐字节不变（`unchanged=true`） |
| P1 #3 Windows 条件依赖绕过架构检查 | [arch-check.mjs](../../scripts/arch-check.mjs) 改为直接读取 `cargo metadata --locked` 完整依赖图 | 注入 `[target.'cfg(windows)'.dependencies]` 后未同步锁 `exit=1`；`cargo generate-lockfile --offline` 同步后 `npm run verify` 仍在 `arch:check` 退出 `1`（`caught_in_arch=true`） |
| P2 #4 SW 未执行交付脚本 | [arch-check.mjs](../../scripts/arch-check.mjs)、[build.mjs](../../scripts/build.mjs) 与 [frontend-foundation.test.mjs](../../test/frontend-foundation.test.mjs) 以 `node:vm` 实测真实 `sw.js`，构建核验字节一致 | 将 `\|\|` 改为 `&&` 并加 `respondWith` 后 `arch:check` 退出 `1`（`caught=true`） |
| P2 #5 桌面换名 PWA 清单 | [arch-check.mjs](../../scripts/arch-check.mjs) 与 [build.mjs](../../scripts/build.mjs) 扫描桌面任意 `manifest`/`sw` 文件与 HTML `<link rel="manifest">` | 新增 `apps/desktop/public/manifest.json` 触发 `arch:check` 退出 `1` |
| P2 #6 增量构建残留旧静态资源 | [build.mjs](../../scripts/build.mjs) 构建前强制清空全部 `dist/` 目录 | 预埋旧 `apps/desktop/dist/manifest.json` 后重跑 `npm run build` 退出 `0` 且旧文件被清除（`stale_removed=true`） |
| P2 #7 新增 `src/bin/*.rs` 漏查 `forbid(unsafe_code)` | [arch-check.mjs](../../scripts/arch-check.mjs) 枚举 `cargo metadata` 中全部非 platform `targets[].src_path` | 新增无声明 `crates/auriga-node/src/bin/review_probe.rs` 触发 `arch:check` 退出 `1`（`caught=true`） |
| P2 #8 类型检查遗漏 `.js` 测试与 `.tsx` | [tsconfig.scripts.json](../../tsconfig.scripts.json) 纳入 `test/**/*.js`；4 个前端 `tsconfig.json` 纳入 `src/**/*.tsx` 且 [tsconfig.base.json](../../tsconfig.base.json) 配 `"jsx": "preserve"` | 注入类型错误 `test/review-types.js` 退出 `2`、注入 `apps/web/src/review-b.tsx` 退出 `1` |
| P2 #9 workspace 版本与锁漂移 | [dependency-check.mjs](../../scripts/dependency-check.mjs) 逐包校验 workspace `name`/`version` 与依赖 | 仅改 `apps/web/package.json` 版本为 `0.1.1` 触发 `deps:check` 退出 `1`（`caught=true`） |
| P2 #10 驱动注册表接受非法 ID | [auriga-harness/src/lib.rs](../../crates/auriga-harness/src/lib.rs) 统一字符集校验并新增原 `crates/auriga-node/tests/driver_id_contract.rs`（后随 [ADR 005](../decisions/005-plugin-spi-and-node-kernel.md) 升级为 [plugin_symmetry_contract.rs](../../crates/auriga-node/tests/plugin_symmetry_contract.rs)）契约集成测试 | 纳入 `cargo test --locked --workspace`，双向验证 `plugin.Acme` 等 9 个样本一致 |
| P2 #11 缺 `navigator.locks` 调用点检查且文档过宽 | [auriga-client/src/index.ts](../../packages/auriga-client/src/index.ts) 提供唯一 `withTokenRefreshLock`；[arch-check.mjs](../../scripts/arch-check.mjs) 禁止其余文件任何形式访问 `navigator.locks`；[AGENTS.md](../../AGENTS.md) 明确区分机检与人工红线 | 注入 `(navigator as any).locks.request(...)` 触发 `arch:check` 退出 `1`（`caught=true`）；Node 模拟缺失 `navigator.locks` 实测降级零异常 |
| P3 #12 `buildNodeApiUrl` 重复前导斜杠 | [auriga-client/src/index.ts](../../packages/auriga-client/src/index.ts) 改用 `replace(/^\/+/, '')` | 纳入 [frontend-foundation.test.mjs](../../test/frontend-foundation.test.mjs) 覆盖 0/1/多斜杠用例 |
| 还原全部负例 | 隔离副本删除全部负例后重跑 `npm run verify` | `SANDBOX_NPM_CI: exit=0`、`RESTORED_CLEAN_VERIFY: exit=0` |

## 第二轮独立审查（10 项扩展问题）闭环与隔离沙箱复验

保留 [engineering-foundation-recheck-2027-01-01.md](engineering-foundation-recheck-2027-01-01.md) 原文不变作为独立审计快照。上轮 12 项已全部复验通过；本轮扩展复验检出的 10 项（2 项 P1、5 项 P2、3 项 P3）全部完成根因修复，并在干净隔离沙箱（先 `npm ci --prefer-offline --no-audit --no-fund`，独立 `CARGO_TARGET_DIR`）逐项实测通过：

| 审查项 | 根因修复落点 | 干净沙箱实测结果 |
| --- | --- | --- |
| P1-1 `public/` 覆盖编译入口致连续 `verify` 结果不同 | [build.mjs](../../scripts/build.mjs) 复制前拒绝任何与编译输出同名文件；[package.json](../../package.json) 调整 `verify` 为先 `build` 后 `test` | 注入 `apps/web/public/index.js` 后连续两次 `npm run verify` 均退出 `1` 且报出冲突路径（`run1_exit=1 run2_exit=1 both_caught=true`） |
| P1-2 Cargo 内部成员靠 `auriga-` 前缀判断且跳过未配置新成员 | [arch-check.mjs](../../scripts/arch-check.mjs) 改为以 `cargo metadata` 真实 `workspace_members` ID 与工作区路径识别内部依赖，未配置策略的新成员直接报错 | 新增 `crates/control-types` 并让 `auriga-protocol` 依赖、同步锁后 `arch:check` 退出 `1`，同时报出越层依赖与未配置新成员（`caught_dep=true caught_unconfigured=true`） |
| P2-1 多个 SW `fetch` 监听器只检查最后一个 | [arch-check.mjs](../../scripts/arch-check.mjs) 与 [frontend-foundation.test.mjs](../../test/frontend-foundation.test.mjs) 改为数组收集并按序执行全部监听器 | 在原 SW 前插入拦截 `GET` 的监听器后 `arch:check` 退出 `1`（`caught=true`） |
| P2-2 桌面 PWA 清单识别漏报 `app.json` 且误报 `asset-manifest.json` | [arch-check.mjs](../../scripts/arch-check.mjs) 新增 `isWebAppManifestJson` 按 W3C Web App Manifest 内容特征判定，配合 `.webmanifest` 与 HTML `<link rel="manifest">` | 改名 `apps/desktop/public/app.json` 触发 `arch:check` 退出 `1`，普通资源索引 `asset-manifest.json` 退出 `0`（零误报） |
| P2-3 `navigator.locks` 跨行绕过单行正则 | [arch-check.mjs](../../scripts/arch-check.mjs) 改为基于已锁定 `typescript` 的官方 AST (`ts.createSourceFile`) 检查跨行/括号/断言/下标/解构访问 | 注入跨行 `(navigator as any)\n  .locks.request(...)` 后 `arch:check` 退出 `1`（`caught=true`） |
| P2-4 新增 npm workspace 未自动纳入锁与 TS references | [dependency-check.mjs](../../scripts/dependency-check.mjs) 动态展开 `package.json` `workspaces` 通配符；[typecheck.mjs](../../scripts/typecheck.mjs) 与 [arch-check.mjs](../../scripts/arch-check.mjs) 校验全部含 `tsconfig.json` 的 workspace 均纳入根 `references` | 新增 `packages/auriga-review` 后 `deps:check`、`typecheck`、`arch:check` 均退出 `1` |
| P2-5 `deps:check` 漏查 `peerDependencies` | [dependency-check.mjs](../../scripts/dependency-check.mjs) 纳入 `peerDependencies` 与 `peerDependenciesMeta` 校验 | 向 `packages/auriga-ui` 追加未锁 `peerDependencies` 后 `deps:check` 退出 `1`（`caught=true`） |
| P3-1 测试发现自测误杀 `test/scripts/*.test.{js,mjs}` | [arch-boundaries.test.mjs](../../test/arch-boundaries.test.mjs) 改为按 `test/` 根目录前缀与 `.test.(mjs\|js)` 后缀断言 | 新增 `test/scripts/format.test.mjs` 后 `npm test` 退出 `0` 且 `# pass 10` |
| P3-2 非 `gateway/` HTTP 检查误报 Rust 注释 | [arch-check.mjs](../../scripts/arch-check.mjs) 抽出 `stripRustCommentsAndStrings` 供 `unsafe` 与 HTTP 检查共用 | 在 `session/mod.rs` 添加 `// Keep axum::Router in the gateway module.` 后 `arch:check` 退出 `0` |
| P3-3 `format-check.mjs` 遗漏 `crates/` 配置文件 | [format-check.mjs](../../scripts/format-check.mjs) 将 `crates` 加入扫描根目录 | 在 `crates/auriga-protocol/Cargo.toml` 追加行尾空格后 `npm run format` 退出 `1`（`caught=true`） |
| 还原后连续幂等校验 | 删除全部临时样本后在干净沙箱连续执行两次 `npm run verify` | `RESTORED_CLEAN_VERIFY_TWICE: run1=0 run2=0` |

## 第三轮独立审查（2 项 P2 + 3 项 P3，零新 P1）闭环与隔离沙箱复验

保留 [engineering-foundation-third-review-2027-01-01.md](engineering-foundation-third-review-2027-01-01.md) 原文不变作为独立审计快照。二轮 10 项全部复验通过、Rust 组零新发现；本轮 5 项全部完成修复并在干净隔离沙箱（`npm ci --prefer-offline` + 独立 `CARGO_TARGET_DIR`）逐项实测通过：

| 审查项 | 修复落点 | 干净沙箱实测结果 |
| --- | --- | --- |
| P2-1 缺任一端 HTML 入口仍完成构建 | [build.mjs](../../scripts/build.mjs) 断言 `apps/web/dist/index.html` 与 `apps/desktop/dist/index.html` 均为存在的普通文件 | 分别移除桌面/Web HTML 后 `npm run build` 均退出 `1` 且报出缺失路径（`desk_exit=1 desk_msg=true web_exit=1 web_msg=true`） |
| P2-2 `apps/*/public/*.js` 静态脚本未受 Web Locks AST 检查 | [arch-check.mjs](../../scripts/arch-check.mjs) 纳入各包 `public/` 下 `.js`/`.mjs` 脚本；[build.mjs](../../scripts/build.mjs) 对双端 `dist/` 发布脚本同步运行 `validateNoRawNavigatorLocks` | 新增 `apps/web/public/refresh.js` 裸调 `navigator.locks` 后 `arch:check` 与 `build` 均退出 `1` 且报出 `refresh.js` |
| P3-1 改完 `sw.js` 单跑 `npm test` 因旧 `dist/sw.js` 误失败 | [frontend-foundation.test.mjs](../../test/frontend-foundation.test.mjs) 专注测试源码 `apps/web/public/sw.js` 多监听器行为；产物字节一致与行为校验收口于必跑的 `npm run build` | 先 `build` 再给 `sw.js` 追加注释后单跑 `npm test` 退出 `0` |
| P3-2 npm 省略同名非作用域 workspace `name` 致 `deps:check` 误报 | [dependency-check.mjs](../../scripts/dependency-check.mjs) 兼容 lockfile v3 同名省略规则并校验 `node_modules/<name>` workspace link 指向正确目录，继续严查版本与依赖 | `npm init -w packages/auriga-review --yes --offline` 同步锁后 `deps:check` 退出 `0`，版本漂移至 `1.0.1` 仍退出 `1` |
| P3-3 根 `tsconfig.json` 写 `./apps/web/tsconfig.json` 误报缺失引用 | [dependency-check.mjs](../../scripts/dependency-check.mjs) 导出共享 `findMissingWorkspaceTsconfigReferences` 按真实配置文件路径比对，由 [typecheck.mjs](../../scripts/typecheck.mjs) 与 [arch-check.mjs](../../scripts/arch-check.mjs) 共用 | 改为 `./apps/web/tsconfig.json` 后 `typecheck` 与 `arch:check` 均退出 `0` |
| 还原后连续幂等校验 | 删除全部临时样本后连续执行两次 `npm run verify` | `RESTORED_CLEAN_VERIFY_TWICE: run1=0 run2=0` |

## 主工作区最终验证结果

执行命令：`npm run verify`（连续两次验证幂等）、`git diff --check`。

| 检查项 | 命令 | 结果 | 实测摘要 |
| --- | --- | --- | --- |
| 锁文件与工具链检查 | `npm run deps:check` | PASS | 动态发现全部 4 个 npm workspaces（含 `name`/`version`/`peerDependencies`）+ `Cargo.lock` 完整图 `--locked` + `rustc 1.101.0` |
| 格式化检查 | `npm run format` | PASS | 全仓 75 个文本/配置/文档文件（含 `crates/` 配置）+ `cargo fmt --all -- --check` 零差异 |
| Lint 静态检查 | `npm run lint` | PASS | 15 个 JS/TS 文件（含禁用绕过注释检查）+ `cargo clippy --locked --workspace --all-targets -- -D warnings` 0 警告 |
| 类型检查 | `npm run typecheck` | PASS | 全部 4 个 workspace `tsconfig.json` references 覆盖校验 + 严格 `tsc --build`（含 `.ts`/`.tsx`）+ `scripts/`/`test/`（`.mjs`/`.js`）通过 |
| 架构边界机检 | `npm run arch:check` | PASS | `cargo metadata --locked` 真实成员依赖图 + 全非 platform target `forbid(unsafe_code)` + TypeScript AST 锁检查（含 `public/` 脚本）+ 多 SW 监听器 VM 实测 + 桌面 PWA 内容识别 + 全仓 38 篇文档 / 250 条链接 0 断链 |
| 密钥扫描 | `npm run secret-scan` | PASS | 43 个项目配置文件与源码文件无硬编码密钥 |
| 双产物与二进制构建 | `npm run build` | PASS | 清空输出目录、拒绝 `public/` 覆盖编译入口并校验双端 `index.html` 入口，产出 `apps/web/dist`（SW 字节一致 + 多监听器 VM 放行 + 静态脚本锁自检、零 Tauri）、`apps/desktop/dist`（零 PWA 内容/SW）与 `--locked` Rust 二进制冒烟通过 |
| 单元测试与契约测试 | `npm test` | PASS | 直接基于最新构建产物执行：Rust 14 pass / 0 fail（含 `driver_id_contract` 集成测试）；Node 自动发现测试 9 pass / 0 fail（合计 23 pass） |
| 空白行检查 | `git diff --check` | PASS | 0 空白冲突 |

## 未执行项与剩余风险

| 未执行项 | 原因与剩余风险 |
| --- | --- |
| GitHub Actions 远端 `windows-latest` 实际触发运行 | 当前仓库未绑定远端 GitHub 仓库；[.github/workflows/ci.yml](../../.github/workflows/ci.yml) 与本地 `npm ci` + `npm run verify` 完全同源，已在干净沙箱完成 `npm ci` 验证，首次推送至 GitHub 后仍需确认远端 Runner 实跑变绿 |
| 阶段 1 运行时集成与端到端测试（Axum/SQLite/Codex/Pi/Tauri 2） | 本次任务仅建立最小可编译工程底座与机检门禁，尚未引入真实网络/数据库/Tauri 运行时依赖，留待阶段 1 垂直切片逐项实现并验收 |
