# Auriga 工程底座第三次独立审查

2027-01-01 · L2 · **上轮 10 项复验通过，未发现新 P1。** 本地可继续推进阶段 1。建议优先补齐双端 HTML 入口检查和 Web 静态脚本的 Web Locks 检查。远端 CI 和真实运行时尚未验证。

本次核对[二轮报告](engineering-foundation-recheck-2027-01-01.md)与[修复记录](engineering-foundation-2027-01-01.md)，复跑原样本并检查相邻场景。下列 2 项 P2 和 3 项 P3 都在隔离副本中用临时改动复现。原样快照的两个入口均存在，未观察到当前页面裸调 Web Locks。

## 优先补齐的两项检查

### P2 · 缺少任一端的 HTML 入口仍能完成构建

主审分别临时移走 `apps/desktop/public/index.html` 和 `apps/web/public/index.html`，每次只移走一端，运行 `npm run verify` 后用 `Test-Path` 检查对应的 `dist/index.html`。

| 样本 | 全量门禁 | 入口文件 |
| --- | --- | --- |
| 缺桌面入口 | 退出 0，Node 9 项通过 | `apps/desktop/dist/index.html` 不存在 |
| 缺 Web 入口 | 退出 0，Node 9 项通过 | `apps/web/dist/index.html` 不存在 |
| 恢复后运行 `npm run build` | 退出 0 | 两端均存在 |

[构建脚本](../../scripts/build.mjs#L126)要求 Web 的 SW 和清单存在，并[检查桌面端的 PWA 内容](../../scripts/build.mjs#L156)。前端测试直接加载 JS，无法发现页面入口丢失。建议在复制完成后断言两个 `dist/index.html` 均为普通文件，并分别用缺失样本验证构建会失败且指出缺失路径。

### P2 · 页面直接加载的静态脚本未受 Web Locks 检查

B 组与主审在 `apps/web/public/index.html` 增加 `<script src="./refresh.js"></script>`，同目录的 `refresh.js` 只写入 `navigator.locks.request('refresh', () => true)`。执行 `npm run verify` 退出 0，Node 9 项通过，产物 HTML 仍引用该脚本。在 `node:vm` 中以 `{ navigator: {}, isSecureContext: false }` 运行实际的 `dist/refresh.js`，得到 `TypeError: Cannot read properties of undefined (reading 'request')`。

[前端源码收集](../../scripts/arch-check.mjs#L782)只遍历 `src`，[汇总检查](../../scripts/arch-check.mjs#L817)也没有加入静态脚本。[Web 产物扫描](../../scripts/build.mjs#L147)只对 JS 检查 Tauri 引用。建议把会随页面发布的 `public/*.js`、`*.mjs` 及其子目录脚本纳入已有语法树检查，保留客户端受控封装的例外。验收时，新增样本应报出 `refresh.js`，原有降级测试应继续通过。

## P3 · 独立测试依赖旧产物，另有两项配置误报

| 位置与发现方 | 复现与实际结果 | 建议 |
| --- | --- | --- |
| B 组 · [独立测试](../../scripts/test.mjs#L52)与[产物断言](../../test/frontend-foundation.test.mjs#L139) | 先构建，再给 `apps/web/public/sw.js` 追加一行注释。单跑 `npm test` 退出 1，8 通过、1 失败，提示旧产物与源文件字节不一致。只需重新构建，同一份源码即通过 9 项 | 独立测试刷新静态产物，或将产物断言放入必跑的构建后检查。保留源码及产物行为验证。`verify` 先构建，未受影响 |
| C 组 · [锁条目名称](../../scripts/dependency-check.mjs#L51) | `npm init -w packages/auriga-review --yes --offline --no-audit --no-fund` 后执行 `npm install --package-lock-only --offline --no-audit --no-fund` 及 `npm ci --offline --no-audit --no-fund` 均成功。npm 为该同名非作用域包省略 `name`，链接指向正确目录，`npm run deps:check` 退出 1，显示 `undefined@1.0.0` | 名称省略时结合包目录及 workspace 链接确认身份。继续校验版本，拒绝指向其他包的链接 |
| C 组 · [引用检查](../../scripts/typecheck.mjs#L28)和[架构检查](../../scripts/arch-check.mjs#L760) | 根引用由 `./apps/web` 改为 `./apps/web/tsconfig.json`。`node node_modules/typescript/bin/tsc --build tsconfig.json --force --verbose` 实际编译 Web 并退出 0，`npm run typecheck` 和 `npm run arch:check` 均退出 1，误报缺失引用 | 两处共享路径解析逻辑，按实际配置文件路径比较。继续拒绝遗漏的项目 |

## 二轮 10 项逐项复验

下表以二轮原始样本为准。需要拒绝的样本必须以非零状态退出并给出对应诊断。主审在还原的隔离副本中复跑了三个小组的样本。

| 二轮编号 | 本轮结果 |
| --- | --- |
| P1-1 静态覆盖入口 | 分别加入 Web、桌面 `public/index.js`。每端连续两次 `npm run verify` 均退出 1，指出源和目标路径。4 次均未覆盖编译结果 |
| P1-2 无前缀 Rust 成员 | 新增 `control-types` 并令协议层依赖它。同步锁后 `cargo tree` 确认有直接依赖。`arch:check` 与 `verify` 均退出 1，报告禁止的内部依赖和新成员缺失策略 |
| P2-1 多个 SW 监听器 | 新增第一个拦截 GET 的监听器，`verify` 和 `build` 均退出 1，指出 `fetch listener #1` |
| P2-2 桌面清单 | Web 清单换名为 `app.json` 后 `verify` 与 `build` 均退出 1。普通 `asset-manifest.json` 通过 `verify` 且进入产物 |
| P2-3 源码跨行 Web Locks | 在 `apps/web/src/index.ts` 的 `navigator` 后换行，`verify` 退出 1，提示使用 `withTokenRefreshLock` |
| P2-4 新增 npm workspace | 第五个包版本漂移时 `verify` 退出 1。同步锁后识别 5 个包，缺引用时两项守卫均拒绝。补引用后报 `TS2322`，修正类型后 5 包通过 |
| P2-5 同级依赖 | UI 增加未同步的 `peerDependencies` 后 `deps:check` 退出 1，重新生成锁后退出 0 |
| P3-1 测试发现 | 新增 `test/scripts/format.test.js` 后 `npm test` 发现并通过 10 项 Node 测试 |
| P3-2 Rust 注释 | 在会话模块注释中提及 `axum::Router`，`cargo check --locked --offline -p auriga-node` 和 `arch:check` 均退出 0 |
| P3-3 配置格式 | 协议包 `Cargo.toml` 第 3 行追加两个空格，`npm run format` 退出 1，指出 `trailing whitespace` |

## 复核范围与证据

- 审查 `chore/engineering-foundation` 在 `5830ad4` 上的未提交变更，含已跟踪变动 14 项、未跟踪文件 46 个。依据 [AGENTS.md](../../AGENTS.md)、[阶段 1 验收表](../requirements/002-direct-session-and-remote-approval.md)与 [ADR 004](../decisions/004-architecture-pruning-and-boundaries.md)审查工程底座。保留[首轮报告](engineering-foundation-review-2027-01-01.md)和二轮原文。本轮另抽查了过期 Cargo 锁、条件与改名依赖。
- Windows MSVC，Node 22.20.0、npm 10.9.3、Rust 1.101.0。四份隔离副本分别使用独立 `CARGO_TARGET_DIR`。pstack 三路审查使用同一模型。A 组 Rust 新增 0 项，B 组前端与 C 组工程检查各新增 2 项，三组各剔除 0 项。主审补充 HTML 入口检查。
- 原样副本执行 `npm ci --prefer-offline --no-audit --no-fund` 和连续两次 `npm run verify`，均退出 0。每轮通过 8 项门禁，Rust 14 项、Node 9 项测试全部通过。双端共 14 个产物文件，两次 SHA-256 均一致。
- 原样副本检查 4 个 npm 工作区、74 个文本及配置文件、15 个 JS/TS 文件、37 篇文档及 224 条链接。扫描 43 个项目文件无命中。二进制冒烟输出 `mode=Headless`、`drivers=2`、`auriga-desktop 0.1.0`。另跑 `node --test test/frontend-foundation.test.mjs` 通过 4 项，`git diff --check` 及 `cargo metadata --locked --offline --format-version 1` 均退出 0。
- `git remote -v` 无输出，未触发 GitHub Actions，远端 Windows Runner 与缓存行为待验证。Web 行为使用 Node 模拟，未验证真实浏览器注册和局域网降级。Tauri、会话和审批运行时尚未接入，未跑阶段 1 端到端测试。
