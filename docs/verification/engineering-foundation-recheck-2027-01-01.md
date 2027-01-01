# Auriga 工程底座第二次独立审查

2027-01-01 · L2 · **PARTIAL，建议先修复两项 P1 再合并。**

[首轮报告](engineering-foundation-review-2027-01-01.md)的 12 组原始复现用例均已达到预期。原样快照的八项门禁通过，Rust 14 项、Node 9 项测试通过。扩展复验发现 2 项 P1、5 项 P2 和 3 项 P3。合并前应优先防止前端入口被静态文件覆盖，以及协议层依赖其他内部包。以下问题均由隔离副本中的临时改动触发。原样代码没有这两处冲突。

## 建议合并前修复

### P1 · 静态资源会覆盖已通过测试的入口，连续验证结果不同

[全量命令](../../package.json#L24)先测试再构建。[构建脚本](../../scripts/build.mjs#L59)重新编译后，将两个 `public` 目录直接复制到同端的 `dist`，没有检查目标是否与编译产物重名。构建检查通过时，实际发布的 JS 可以与刚通过测试的模块完全不同。

在临时副本执行以下命令。两次全量验证之间不修改源文件。

```powershell
npm run build
Set-Content -LiteralPath apps/web/public/index.js -Value "export const title = 'Auriga';"
npm run verify
npm run verify
```

- 第一次退出 0，Node 9 项通过。`apps/web/dist/index.js` 与新静态文件逐字节相同。此时直接运行 `node --test test/frontend-foundation.test.mjs` 退出 1。
- 第二次全量验证退出 1，报 `does not provide an export named 'bootstrapWebApp'`。撤去临时文件并重建后，4 个前端测试全部通过。

建议复制前拒绝同名冲突，让测试加载最终构建产物。验收时用同一份输入连续运行两次，冲突样本两次都应在构建阶段失败并指出具体路径，干净副本两次都应通过。

### P1 · Cargo 识别了内部成员，架构规则仍按包名前缀判断

[架构检查第 65 行](../../scripts/arch-check.mjs#L65)以 `auriga-` 前缀识别内部依赖，[第 90 至 93 行](../../scripts/arch-check.mjs#L90)跳过无对应策略的成员。这与[协议层零内部依赖](../architecture/auriga-architecture.md#L66)的约束不一致。

A 组与主审均在副本中增加 workspace 成员 `crates/control-types`，库入口含 `#![forbid(unsafe_code)]` 和 `pub type NodeSequence = u64;`。在协议包的 `[dependencies]` 加入 `control-types = { path = "../control-types" }`，令 `NodeCursor.node_sequence` 使用该类型。

| 命令 | 实测 |
| --- | --- |
| `cargo generate-lockfile --offline` | 退出 0，锁与新图同步 |
| `cargo metadata --locked --offline --format-version 1` | `workspace_members` 包含 `control-types` |
| `cargo tree --locked --offline -p auriga-protocol` | 显示直接子依赖 `control-types v0.1.0` |
| `npm run arch:check`、`npm run verify` | 均退出 0，未报告禁止的内部依赖 |

建议以 Cargo 的成员 ID 和目标包身份识别内部依赖，保留对条件依赖与改名依赖的覆盖。对未配置策略的新成员给出明确诊断。无需为实验中的包添加产品代码。

## 其他已复现的问题

### P2 · 前端行为与产物检查

1. **多个 SW 监听器只检查最后一个。** [架构检查](../../scripts/arch-check.mjs#L189)与[单元测试](../../test/frontend-foundation.test.mjs#L98)把每个 `fetch` 回调写入同一个变量。B 组与主审在原 SW 前增加一个对 GET 调用 `event.respondWith(new Response('asset'))` 的监听器。`npm run verify` 退出 0。用 `node:vm` 加载实际 `dist/sw.js`，保留并按注册顺序运行两个回调，得到 `GET /api/v1/sessions intercepted=true`。应验证所有回调，或显式限制为单个监听器。
2. **桌面清单识别同时漏报和误报。** [检查器](../../scripts/arch-check.mjs#L255)依赖文件名和 HTML 引用。将 Web 清单原样复制为 `apps/desktop/public/app.json`，不加 HTML 引用，`npm run verify` 退出 0，桌面产物含字节相同的清单。只含 `files` 映射的普通资源索引 `asset-manifest.json` 则让 `npm run arch:check` 退出 1。应结合内容判断并分别覆盖两个样本。实验确认的是打包行为，未观察到桌面端启用 PWA。
3. **Web Locks 检查依赖换行位置。** [匹配规则](../../scripts/arch-check.mjs#L300)不跨行。B 组与主审将上次第 11 项的 `navigator.locks.request('refresh', () => true)` 仅在 `navigator` 后换行，`npm run verify` 退出 0。用 Node 在 `navigator = {}` 的环境运行编译后函数，出现 `TypeError: Cannot read properties of undefined (reading 'request')`。建议用 TypeScript 语法树检查成员访问并保留受控入口。原版封装的降级测试通过。

### P2 · npm 工程覆盖范围

4. **新增 workspace 不会自动进入锁和类型检查。** [npm 声明](../../package.json#L7)使用通配符，[锁检查](../../scripts/dependency-check.mjs#L78)和[TS 项目引用](../../tsconfig.json#L3)固定四个目录。C 组在副本增加 `packages/auriga-review` 和独立 tsconfig，先对版本 `0.1.0` 生成锁，再改为 `0.1.1`，在源码中给 number 赋字符串。`npm ci --offline --no-audit --no-fund` 退出 0，`npm pkg get version --workspaces` 列出 5 个包，`npm run verify` 仍报告 4 个包并退出 0。单跑 `node node_modules/typescript/bin/tsc --noEmit --incremental --tsBuildInfoFile target/review.tsbuildinfo -p packages/auriga-review` 报 `TS2322`。建议对照 npm 实际成员核对检查范围，遗漏时直接失败。
5. **现有包的 peer 声明可与锁不同步。** [校验字段](../../scripts/dependency-check.mjs#L26)缺少 `peerDependencies`。C 组仅向 UI 包添加 `"peerDependencies": {"typescript":"^5.9.3"}`，复用已安装的 TypeScript。`npm ci --offline --no-audit --no-fund` 和 `npm run deps:check` 均退出 0，锁中该字段为 `undefined`。`npm install --package-lock-only --offline --no-audit --no-fund` 后才出现对应条目。建议把该字段纳入一致性检查。

### P3 · 误报与格式检查

| 位置 | 临时样本和复验结果 | 建议 |
| --- | --- | --- |
| [测试发现断言](../../test/arch-boundaries.test.mjs#L165) | C 组新增 `test/scripts/format.test.js`，主审用同路径的 `.mjs` 重验。单独 `node --test` 退出 0，`npm test` 中该用例通过，但守卫因路径含 `scripts` 退出 1 | 按测试根目录和文件后缀断言 |
| [HTTP 检查](../../scripts/arch-check.mjs#L431) | A 组仅在 `session/mod.rs` 追加注释 `// Keep axum::Router in the gateway module.`，`cargo check --locked --offline -p auriga-node` 退出 0，`npm run arch:check` 误报 HTTP 依赖并退出 1 | 忽略注释和字符串，检查真实引用 |
| [格式检查根目录](../../scripts/format-check.mjs#L6) | A 组给协议包 `Cargo.toml` 第 3 行追加两个空格，`npm run format` 仍退出 0，报告 69 个文件 | 将 `crates/` 下配置纳入文本检查 |

## 上轮 12 项逐项复验

下表只记录[原始样本](engineering-foundation-review-2027-01-01.md)的结果。预期拒绝的样本以非零退出为通过条件。上文的扩展样本说明了自动检查的实际覆盖范围。

| 原编号 | 主审复跑结果 |
| --- | --- |
| 1 新失败测试 | `npm run verify` 退出 1，`not ok 10 - review: new regression test`，9 通过 1 失败 |
| 2 过期 Cargo 锁 | `deps:check`、`verify`、`lint` 均退出 1，每次锁文件字节不变 |
| 3 Windows 条件依赖 | 同步锁后 `arch:check` 与 `verify` 均退出 1，指出 `auriga-platform`，改名的开发依赖也被拒绝 |
| 4 错误 SW 条件 | 将逻辑或改为逻辑与并加入静态响应，`verify`、`build` 均退出 1，指出 GET API 与 POST 请求被拦截 |
| 5 桌面 manifest.json 与 HTML 引用 | `verify`、`build` 均退出 1，分别指出清单及 HTML |
| 6 构建残留 | 撤去静态清单后 `npm run build` 退出 0，旧文件由存在变为不存在 |
| 7 独立 Rust 入口 | 无声明的额外 bin 让 `arch:check` 和 `verify` 退出 1，独立测试入口也被识别 |
| 8 JS 与 TSX | 两个错类型样本单独运行 `npm run typecheck` 分别退出 2 和 1，均报 `TS2322` |
| 9 Web 包版本 | `npm ci` 退出 0，`deps:check` 退出 1，指出 `0.1.1` 与 `0.1.0` 不一致 |
| 10 驱动 ID | `cargo test --locked --offline -p auriga-node --test driver_id_contract` 的 9 组样本通过。另用 `cargo test --locked --offline -p auriga-node --test review_driver -- --nocapture` 执行首轮临时样本，`plugin.Acme` 的注册与解析均返回错误 |
| 11 Web Locks 单行调用 | `verify` 退出 1。无锁环境使用 `broadcast+server-grace`，安全环境模拟锁名为 `auriga:refresh:node-a` |
| 12 URL 归一 | 构建后直接调用 `buildNodeApiUrl`，0 至 3 个前导斜杠均得到 `/api/v1/sessions` |

## 范围、复核方式与限制

- 以 `chore/engineering-foundation` 相对 `main` 的 `5830ad4` 工作区为准。纳入 14 个已跟踪文件变动和 45 个未跟踪文件。四份隔离副本的 89 个原始文件均已核对哈希。只新增本复审记录，保留[原验证记录](engineering-foundation-2027-01-01.md)及首轮报告。
- 按 [AGENTS.md](../../AGENTS.md#L65)、[阶段 1 需求](../requirements/002-direct-session-and-remote-approval.md#L69)和 [ADR 004](../decisions/004-architecture-pruning-and-boundaries.md)审查工程底座。pstack 三路独立审查同用一个模型。A 组 Rust、B 组前端、C 组 CI 各报告 3 项扩展发现，主审逐项复跑，各剔除 0 项，另补充静态文件覆盖问题。优先级为本轮建议。
- Windows 本地使用 Node 22.20.0、npm 10.9.3、Rust 1.101.0 MSVC，各副本使用独立 `CARGO_TARGET_DIR`。`npm ci --prefer-offline --no-audit --no-fund`、`npm run verify`、`git diff --check`、`cargo metadata --locked --offline --format-version 1` 在原样快照上均退出 0。格式检查 69 个文件，Lint 15 个文件，类型和依赖检查通过，架构检查 36 篇文档及 186 条链接，扫描 43 个文件无命中。构建冒烟输出 `mode=Headless`、`drivers=2` 和 `auriga-desktop 0.1.0`。
- 还原实验后，在包含本复审记录的副本重新安装依赖。连续两次 `npm run verify` 均退出 0，均检查 37 篇文档、208 条链接。构建后直接运行 `node --test test/frontend-foundation.test.mjs`，4 项全部通过。
- `git remote -v` 无输出，未实跑 GitHub Actions。未进行跨厂商复核。SW 和 Web Locks 使用 Node 模拟，未验证浏览器注册、Tauri、真实会话和审批。阶段 1 端到端验收仍待运行时接入。
