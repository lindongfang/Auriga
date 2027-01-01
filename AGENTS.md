# AGENTS.md

## 项目边界

- 只在仓库根目录 `D:\Project\Auriga` 内工作。
- 禁止直接修改或推送 `main`。
- 每个任务使用独立分支或 Git worktree。
- 一个 PR 只处理一个需求或 Issue。
- 仓库已完成三阶段产品需求、架构设计与 Monorepo 工程底座；功能开发严格按阶段 1（V0.1）垂直切片递增推进，不提前创建阶段 2/3 空壳代码。

## 权威文档入口

编码或修改架构前，必须以以下定版文档为单一事实源：

- 三阶段产品路线：[docs/requirements/000-auriga-product-roadmap.md](docs/requirements/000-auriga-product-roadmap.md)
- 阶段 1 需求与验收表：[docs/requirements/002-direct-session-and-remote-approval.md](docs/requirements/002-direct-session-and-remote-approval.md)
- 总架构与模块边界：[docs/architecture/auriga-architecture.md](docs/architecture/auriga-architecture.md)
- Harness 运行时与三环插件模型：[docs/architecture/auriga-harness-runtime.md](docs/architecture/auriga-harness-runtime.md)
- 架构裁剪与关键边界决策：[docs/decisions/004-architecture-pruning-and-boundaries.md](docs/decisions/004-architecture-pruning-and-boundaries.md)
- 统一插件 SPI 与节点四层底架决策：[docs/decisions/005-plugin-spi-and-node-kernel.md](docs/decisions/005-plugin-spi-and-node-kernel.md)

## 固定运行时

- Node.js `22.20.x`、npm `10.9.x`、`package-lock.json`（lockfile v3，以 `package.json` 的 `engines` 字段为准）
- Rust `1.101.x`（`x86_64-pc-windows-msvc`，edition 2024，`rust-version = "1.101.0"`）与 `Cargo.lock`
- 首版后台节点与 CI 运行平台：Windows（`windows-latest`）

## 标准命令

| 检查项 | 命令 | 覆盖范围 |
| --- | --- | --- |
| 依赖和锁文件检查 | `npm run deps:check` | 动态发现全部 npm workspaces 并校验 `package-lock.json`（含 `name`/`version`/`peerDependencies`）、`Cargo.lock` 完整依赖图（`--locked`）与 `rustc` 版本基线 |
| 格式化检查 | `npm run format` | 全仓文本/配置/文档格式检查（含 `crates/` 配置）+ `cargo fmt --all -- --check` |
| Lint | `npm run lint` | JS/TS 语法与禁令检查 + `cargo clippy --locked --workspace --all-targets -- -D warnings` |
| 类型检查 | `npm run typecheck` | 校验全部含 `tsconfig.json` 的 workspace 均纳入根 `references`，执行全量严格 `tsc --build`（含 `.ts`/`.tsx`）+ `scripts/`/`test/`（`.mjs`/`.js`）JS 类型检查 |
| 架构边界机检 | `npm run arch:check` | `cargo metadata --locked` 8 成员真实依赖图、全非 platform target `#![forbid(unsafe_code)]`、`auriga-node` 四层双向隔离（仅 `gateway/` 用 HTTP、仅 `kernel/store/` 用 `rusqlite`、仅 `bootstrap/plugins.rs` 导内置插件）、Harness 安全/缓存禁令、前端零品牌硬编码与零 Tauri/桌面零 PWA、多 SW 监听器 VM 实测、TypeScript AST 禁裸调 `navigator.locks`、阶段 1 零二三期空壳、协议与 SPI 双版本同步、高风险目录与全仓 Markdown 断链 |
| 密钥扫描 | `npm run secret-scan` | 扫描 `crates/`、`packages/`、`apps/`、`scripts/`、`test/`、`.github/` 硬编码凭据 |
| 单元测试 | `npm test` | `cargo test --locked --workspace` + 自动发现 `test/**/*.test.{mjs,js}`（`node --test`） |
| 集成测试或端到端测试 | 待阶段 1 垂直切片接入后启用 | 当前尚未接入真实运行态服务，未执行项记录于 `docs/verification/` |
| 构建 | `npm run build` | 先清空输出目录，防 `public/` 覆盖编译入口，构建 `apps/web/dist`、`apps/desktop/dist`（含 SW 字节一致/多监听器 VM 自检与桌面零 PWA 内容自检）与 Rust workspace `--locked` 二进制冒烟检查 |
| 全量门禁 | `npm run verify` | 以 `deps:check` 置首、先 `build` 后 `test` 顺序执行上述全部 8 项检查（任意 Cargo 步骤均带 `--locked`，连续执行幂等） |

本地命令和 CI（[.github/workflows/ci.yml](.github/workflows/ci.yml)）共享 `package.json` 中的脚本定义。没有执行的检查必须在 `docs/verification/` 记录为未执行及其风险。

## 必须遵循的工作流

1. 先判断任务等级 L1、L2 或 L3。
2. L1 可以使用 Issue 或 PR 描述替代独立需求文件，并跳过 ADR 和 G2。
3. L2、L3 必须读取 `docs/requirements/` 下的需求文件和 `docs/decisions/` 下的设计记录。
4. 确认任务只有一个目标结果，并且已有适用的验收表。
5. 在独立分支或 worktree 中工作。
6. 实现完成后必须运行 `npm run verify`，并将命令、输出、跳过的检查和原因记录到 `docs/verification/`。
7. L2、L3 合并前执行独立的只读审查（如 `interrogate`）。L1 至少完成 PR 检查清单。

## 高风险目录

- `.github/workflows/` CI、发布与门禁配置
- `crates/auriga-platform/` 唯一允许 `unsafe` / OS FFI、进程树隔离、AF_UNIX IPC 守卫、路径守卫与 OS 密钥存储
- `crates/auriga-plugin-spi/` 统一 Harness 插件纯契约与严格 LF 线协议切帧边界
- `crates/auriga-harness/` 通用插件宿主运行时、安全守卫与外部插件信任/环境变量边界
- `crates/plugins/` 内置官方插件（`auriga-plugin-codex`、`auriga-plugin-pi` 及私有 `host/` Pi SDK 宿主）
- `crates/auriga-node/src/gateway/` 设备配对、双凭证鉴权、CORS/`Origin` 校验与 WebSocket 边界
- `crates/auriga-node/src/kernel/workspace/` 授权工作区白名单、路径防逃逸与 Git/Worktree 执行边界
- `crates/auriga-node/migrations/` 数据库 Schema 变更与数据迁移（阶段 1 接入 SQLite 时启用）

高风险目录的改动必须在编码前获得人工批准，并在合并前复核最终 Diff。

## 架构不可变红线

### 已由 `npm run arch:check` / `npm run build` 自动化机检的红线

- **依赖方向**：`auriga-platform` 与 `auriga-plugin-spi` 零内部依赖（且 `auriga-plugin-spi`、`auriga-protocol` 零 `tokio`）；`auriga-protocol` 仅允许依赖 `auriga-plugin-spi`；`auriga-harness`、`auriga-plugin-codex`、`auriga-plugin-pi` 仅允许依赖 `auriga-plugin-spi` 与 `auriga-platform`（三者互不依赖，严禁依赖 `auriga-protocol`、SQLite 或 HTTP 框架，含 `[target.'cfg(...)'.dependencies]` 条件依赖）；`auriga-node` 仅 `bootstrap/plugins.rs` 允许导入内置插件 crate，仅 `gateway/` 允许依赖 HTTP/WebSocket 框架，仅 `kernel/store/` 允许引用 `rusqlite`，`kernel/` 严禁反向依赖 `domains/`/`gateway/`/`bootstrap/`；前端 4 个纯净 npm workspaces 严禁依赖或导入 `@tauri-apps/*`（`apps/desktop` 除外）或 `crates/plugins/`，严禁对内置 `DriverId` 编写条件硬编码分支；`apps/desktop` 严禁包含任何 PWA manifest（含换名清单与 `<link rel="manifest">`）或 Service Worker。
- **`unsafe` 单点收口**：除 `crates/auriga-platform` 外，其余所有 Rust crate 的全部 Cargo target 入口（含 `lib`、`main`、`src/bin/*.rs`、`tests/*.rs` 等）必须保持 `#![forbid(unsafe_code)]` 且全目录零 `unsafe`。
- **Web/PWA、缓存与降级底线**：`apps/web/public/sw.js`（及其发布产物）经 VM 实测必须直接放行 `/api/` 与非 GET 请求；前端仅允许通过 `packages/auriga-client/src/auth/refresh-lock.ts` 的受控封装做 Web Locks 特征检测，其余模块严禁裸调 `navigator.locks`；`auriga-plugin-spi` 严禁引入 `system_prompt` 注入字段，Pi 插件与节点源码严禁调用 `switch_session`。

### 运行期集成测试与代码评审守卫红线

- **数据三层所有权**：会话正文、Prompt 历史与流式 delta 权威留在所属节点 Harness 原生存储中，严禁复制到 `node.db`（由阶段 1 存储集成测试与人工复核验证）。
- **Harness 原生姿态与安全底线**：严禁为无沙箱/无审批的 Harness 伪造安全能力声明；Pi 纯只读历史回看严禁调 `SessionManager.open()`；Pi 列会话必须按规范化 `cwd` 过滤；不信任工作区强制覆写 Pi 全局默认 `sessionDir` 且 `noExtensions: true`（由阶段 1 Harness 集成测试与人工复核验证）。

## 禁止事项

- 禁止删除、弱化、跳过或忽略测试来让检查变绿（亦禁止插入 `@ts-ignore`、`@ts-nocheck`、`eslint-disable` 绕过检查）。
- 禁止把 stub、placeholder 或局部验证通过汇报为完成。
- 未经人工批准禁止扩大 CI、权限边界或部署配置的改动范围。
- 未经明确批准和回滚方案，禁止执行破坏性数据操作。
- 禁止强制推送或直接合并到 `main`。

## pstack 技能触发

- 需求含糊时使用 `in-your-own-words`，再使用 `sharpen`。
- 需要理解已有子系统时使用 `how`。
- 需要追溯历史设计时使用 `why`。
- 跨模块改动时使用 `architect`。
- 长任务或无人值守任务使用 `show-me-your-work`。
- Agent 重复犯错时使用 `correct`。
- 无法重复验证应用行为时使用 `create-verification-skill`。
- 连续失败 2 到 3 轮或上下文过长时使用 `recall`，然后重新使用 `how` 或 `architect`。
- 完成实现后使用 `interrogate` 和按需使用 `blast-radius`。
- 任务结束时使用 `reflect`。

## 当前工程状态

- pstack 技能由 `skills-lock.json` 固定，当前环境已安装到 `.agents/skills/`。如果目录不存在，先运行 `npx skills install`。
- 仓库已具备 Rust 7+1 Crate 统一插件 SPI + 节点四层底架骨架、严格 4 个纯净前端 npm workspaces 与全量本地/CI 门禁；业务实现将从阶段 1（[002-direct-session-and-remote-approval.md](docs/requirements/002-direct-session-and-remote-approval.md)）垂直切片开始。
