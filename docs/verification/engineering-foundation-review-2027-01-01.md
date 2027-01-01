# Auriga 工程底座与 CI 门禁独立审查

2027-01-01 · L2 · **FAIL，建议暂缓合并。** 原始快照的 8 项本地门禁全部通过，20 个测试通过。独立复核发现 3 项应在合并前修复的问题。在本机运行 CI 同源命令时，门禁漏跑了新增测试、接受并改写了过期的 Cargo 锁文件，也放行了 Windows 下生效的禁止依赖。

本次只新增审查记录。所有负例仅在隔离副本中运行，未改动待审源码、测试、CI 或技能。以下 P1、P2、P3 是本次审查建议的处理顺序。

## 审查目标与证据范围

检验后续阶段 1 切片出现回归时，工程底座能否如 [AGENTS.md](../../AGENTS.md#L28) 和[原验证表](engineering-foundation-2027-01-01.md)所述阻止错误合并。以[路线](../requirements/000-auriga-product-roadmap.md)、[阶段 1 验收表](../requirements/002-direct-session-and-remote-approval.md#L69)、[模块边界](../architecture/auriga-architecture.md#L57)、[Harness 运行时](../architecture/auriga-harness-runtime.md)与 [ADR 004](../decisions/004-architecture-pruning-and-boundaries.md)为准。未把尚未交付的业务切片列为缺陷。

- `main` 与 `chore/engineering-foundation` 的共同基线为 `5830ad4`。审查包含 14 个已跟踪文件的变动和 43 个未跟踪文件。四个隔离工作树分别核对了 87 个源文件的内容，复跑恢复后与主工作区一致。本记录不计入样本。
- [Windows CI](../../.github/workflows/ci.yml#L47) 运行 `npm ci` 后调用[本地同一套八项门禁](../../package.json#L24)。[架构脚本](../../scripts/arch-check.mjs#L164)按清单和源码文本检查 Rust 依赖、`unsafe`、HTTP、双端隔离与协议版本。[构建脚本](../../scripts/build.mjs#L23)分别生成 Web 和桌面产物，再冒烟运行节点与桌面壳。高风险审批、会话数据归属和 Harness 行为仍靠人工复核。
- 本地 60 个技能目录名与 `skills-lock.json` 一致。按 pstack `interrogate` 分成 A 组 Rust、B 组双端、C 组 CI，三路继承同一模型，主审重跑每个候选。A 组 4 项、B 组 5 项、C 组 3 项均复现，各剔除 0 项。B、C 各一项类型检查问题合并为第 8 项，主审补充第 11 项，共 12 项。未进行跨厂商复核。

## P1 · 建议合并前修复

### 1. 新增的失败测试未被执行 · C

[测试入口第 22 行](../../scripts/test.mjs#L22)将原先的自动发现改为两个固定文件。如果作者没有同时更新入口，新增测试文件即使通过类型检查，里面的断言也不会运行。

在临时副本新增 `test/review-new.test.mjs` 后对比两条命令。

```js
import test from 'node:test';
import assert from 'node:assert/strict';
test('review: new regression test', () => assert.fail('test should be discovered'));
```

| 命令 | 实测 |
| --- | --- |
| `npm run verify` | 退出 0，`# tests 7`，`# pass 7`，`# fail 0` |
| `node --test 'test/**/*.test.{js,mjs}'` | 退出 1，`not ok 8 - review: new regression test`，`# fail 1` |

建议将发现范围限定在 `test/`，包含项目支持的测试文件扩展名，避免把 `scripts/test.mjs` 自身当成测试。验收时新增测试文件即可触发失败，无需改运行器。

### 2. Cargo 锁文件会在验证时被改写 · A、主审

[锁检查第 76 行](../../scripts/dependency-check.mjs#L76)的 `--no-deps` 没有解析完整依赖图。[Clippy 第 64 行](../../scripts/lint.mjs#L64)又在锁检查前执行，未带 `--locked`。这使 CI 可以验证一份与提交内容不同的锁文件。

主审单独将副本 `Cargo.lock` 中的包版本从 `0.1.0` 改为 `0.0.9`，不改任何清单。每次比较都从同一旧锁开始。

| 命令 | 实测 |
| --- | --- |
| `cargo metadata --locked --offline --format-version 1` | 退出 101，`cannot update the lock file` |
| `npm run deps:check` | 退出 0，`dependency and lockfile check passed` |
| `npm run verify` | 退出 0，过期文件被重写为原始 `0.1.0` 版本 |

A 组另以第 3 项的清单变更定位改写步骤。`npm run format` 后锁文件字节不变，`npm run lint` 后已变。建议在首次可能写锁之前执行完整的 `cargo metadata --locked --format-version 1`，并给 Clippy、测试、构建和冒烟命令加 `--locked`。过期锁应导致非零退出且文件保持不变。

### 3. Windows 条件依赖不受架构规则约束 · A、主审

[依赖解析器第 22 行](../../scripts/arch-check.mjs#L22)只识别字面量 `[dependencies]`。在 [protocol 清单](../../crates/auriga-protocol/Cargo.toml)的副本追加下列合法配置，即可让要求零内部依赖的协议层依赖平台层。

```toml
[target.'cfg(windows)'.dependencies]
auriga-platform = { path = "../auriga-platform" }
```

A 组运行 `npm run verify` 退出 0。主审另用 `cargo generate-lockfile --offline` 先同步锁文件，`cargo tree --locked --offline -p auriga-protocol` 显示子依赖 `auriga-platform v0.1.0`，`npm run arch:check` 仍退出 0。该问题独立于第 2 项。

建议从 Cargo 元数据读取成员、实际包名及条件依赖，按 [ADR 004](../decisions/004-architecture-pruning-and-boundaries.md)校验直接依赖边。至少保留以上 Windows 条件依赖作为回归测试。

## P2 · 自动化覆盖与模块契约

### 4. Service Worker 回归测试没有执行交付脚本 · B

[架构检查第 120 至 128 行](../../scripts/arch-check.mjs#L120)只找三个字符串。[前端测试第 39 至 41 行](../../test/frontend-foundation.test.mjs#L39)调用 [TS 辅助函数](../../apps/web/src/index.ts#L13)，[实际 SW](../../apps/web/public/sw.js#L8)另写了一份逻辑。

在副本把 SW 第 11 行的 `||` 改为 `&&`，在放行条件之后、监听器结束前加 `event.respondWith(new Response('asset'))` 模拟静态资源处理。`npm run verify` 退出 0，`validateServiceWorkerBypass` 仍返回 `[]`。分别构建原版和变更版，在各自的工作树中用 `node --input-type=module` 运行以下代码。

```js
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
let fetchEvent;
const self = { addEventListener(type, cb) { if (type === 'fetch') fetchEvent = cb; } };
runInNewContext(readFileSync('apps/web/dist/sw.js', 'utf8'), { self, URL, Response });
for (const [method, path] of [['GET', '/api/v1/sessions'], ['POST', '/submit']]) {
  let intercepted = false;
  fetchEvent({ request: { method, url: 'https://example.invalid' + path },
    respondWith() { intercepted = true; } });
  console.log(method, path, 'intercepted:', intercepted);
}
```

原版两次均为 `false`，负例两次均为 `true`。建议在单元测试中直接加载实际监听器，断言这两类请求都不触发 `respondWith`，并在构建时核对发布文件与受测脚本一致。

### 5. 桌面包会接受换名的 PWA 清单 · B

[源码检查](../../scripts/arch-check.mjs#L278)和[产物检查](../../scripts/build.mjs#L44)都只排除两个固定文件名。将 Web 清单复制为 `apps/desktop/public/manifest.json`，在桌面 HTML 的 `head` 中加入 `<link rel="manifest" href="./manifest.json" />`。`npm run verify` 退出 0，产物的 HTML 包含这条引用，清单文件也存在。建议按实际 HTML 引用和输出文件内容校验，加入不同文件名的负例。

### 6. 增量构建保留已删除的静态资源 · B

[构建第 23 至 32 行](../../scripts/build.mjs#L23)只清理 TypeScript 输出，再覆盖复制 `public`。撤销第 5 项的两个临时改动，重新执行 `npm run build` 退出 0，`Test-Path apps/desktop/dist/manifest.json` 仍为 `True`。旧资源可以随下一次本地打包发出。建议从空的受控输出目录构建，并比较连续构建与干净构建的文件清单。

### 7. 新增 Rust 二进制入口缺少强制声明仍能通过 · A

[入口检查第 217 行](../../scripts/arch-check.mjs#L217)只检查 `src/lib.rs` 和 `src/main.rs`。在副本新增 `crates/auriga-node/src/bin/review_probe.rs`，内容仅为 `fn main() {}`。`cargo check --locked --offline --bin review_probe`、`npm run arch:check` 和 `npm run verify` 均退出 0。独立二进制不会继承库入口的 `#![forbid(unsafe_code)]`。建议按 Cargo 返回的 `targets[].src_path` 检查所有适用入口。该负例没有使用任何不安全代码。

### 8. 类型检查遗漏 JS 测试与未导入的 TSX 文件 · B、C

[脚本配置第 13 行](../../tsconfig.scripts.json#L13)只包含 `.mjs`，旧 `jsconfig.json` 覆盖的 `test/**/*.js` 已丢失。[Web 配置第 8 行](../../apps/web/tsconfig.json#L8)及另外三个 workspace 只包含 `src/**/*.ts`。主审将下表两种文件分别放入独立副本，单独运行 `npm run verify`，两次均退出 0。

| 临时输入 | 对照结果 |
| --- | --- |
| `test/review-types.js` 给有 `@type {number}` 注解的变量赋字符串 | 将 `git show HEAD:jsconfig.json` 保存为 `review-old-jsconfig.json`，运行 `node node_modules/typescript/bin/tsc --noEmit -p review-old-jsconfig.json`，退出 2 并报 `TS2322` |
| `apps/web/src/review-b.tsx` 写入 `export const count: number = 'wrong';` | `node node_modules/typescript/bin/tsc --noEmit --skipLibCheck apps/web/src/review-b.tsx` 退出 2 并报 `TS2322` |

建议统一 Lint 与类型检查的文件范围，恢复 JS 测试检查，纳入受支持的 TSX 文件。若当前阶段尚不支持某扩展名，门禁应明确提示。

### 9. npm workspace 版本和锁文件可以不同步 · C

[依赖检查第 65 至 67 行](../../scripts/dependency-check.mjs#L65)只比对 workspace 的依赖字段。仅将 `apps/web/package.json` 的版本改为 `0.1.1`，锁里仍是 `0.1.0`。`npm ci --offline --no-audit --no-fund` 与 `npm run deps:check` 均退出 0。`npm install --package-lock-only --offline --no-audit --no-fund` 只将该锁条目更新为 `0.1.1`。建议逐包对比名称和版本，沿用根包的一致性检查。

### 10. 驱动注册表接受协议无法表达的 ID · A

[注册表](../../crates/auriga-harness/src/lib.rs#L59)只拒绝空白和重复值，[协议解析](../../crates/auriga-protocol/src/lib.rs#L25)限制字符集，原 `crates/auriga-node/src/session/mod.rs`（后随 [ADR 005](../decisions/005-plugin-spi-and-node-kernel.md) 迁至 [kernel/session/mod.rs](../../crates/auriga-node/src/kernel/session/mod.rs)）只接收已解析的 `DriverId`。

在副本 `crates/auriga-node/tests/review_driver.rs` 新增测试，令 `id = "plugin.Acme"`，断言 `DriverRegistry::new().register(id, "Acme").is_err() || DriverId::parse(id).is_ok()`。运行 `cargo test --locked --offline -p auriga-node --test review_driver -- --nocapture` 退出 101，观测到 `register=Ok(())`、`parse=Err(InvalidCharacter('A'))`。当前两个内置 ID 都合法。建议在注册时拒绝无效 ID，并在节点层做两端契约测试，保持 Harness 零协议依赖。

### 11. 局域网降级规则缺少调用点检查 · 主审

[工程规则第 67 至 73 行](../../AGENTS.md#L67)称 `arch:check` 同时保护这条红线。原版[策略选择函数](../../packages/auriga-client/src/index.ts#L33)能选出降级分支。临时在 Web 入口增加 `export function runRefreshTask() { return navigator.locks.request('refresh', () => true); }` 后，`npm run verify` 仍退出 0。用 Node 模拟没有 Web Locks 的宿主。

```powershell
node --input-type=module -e "import {runRefreshTask} from './apps/web/dist/index.js'; Object.defineProperty(globalThis, 'navigator', {value:{}}); runRefreshTask();"
```

负例退出 1，`TypeError: Cannot read properties of undefined (reading 'request')`。建议限定 Web Locks 的调用入口，直接测试 API 缺失时的调用行为。实施前应把文档中的机检范围写清楚。

## P3 · 可单独修复

### 12. API 路径开头的重复斜杠未去除 · B

[URL 构造函数第 43 至 47 行](../../packages/auriga-client/src/index.ts#L43)只清理基础地址尾部。构建后执行下列命令输出 `https://node-a.ts.net/api/v1//sessions`。按函数的规范化约定应为 `/api/v1/sessions`。建议连接前去掉路径开头多余的斜杠，补充零个、一个和多个前导斜杠的用例。

```powershell
node --input-type=module -e "import {buildNodeApiUrl} from './packages/auriga-client/dist/index.js'; console.log(buildNodeApiUrl({nodeId:'node-a',displayName:'Node A',baseUrl:'https://node-a.ts.net///'},'//sessions'))"
```

## 基线与未执行项

| 核对项 | 本机 Windows 结果 |
| --- | --- |
| `node -v`、`npm -v`、`rustc -Vv` | `v22.20.0`、`10.9.3`、`1.101.0 x86_64-pc-windows-msvc` |
| `npm ci --prefer-offline --no-audit --no-fund`、`npm run verify` | 退出 0。原始快照格式检查 68 个文本及配置文件，Lint 15 个文件，类型检查通过，架构检查 35 篇文档、130 条链接，密钥扫描 42 个文件无命中，依赖检查通过 |
| `npm test`、`npm run build`，由 verify 调用 | Rust 13 通过，Node 7 通过。节点输出 `mode=Headless`、`drivers=2`，桌面壳输出 `auriga-desktop 0.1.0 (protocol v1, platform windows)` |
| `cargo metadata --locked --offline --format-version 1`、`git diff --check` | 均退出 0。实际五个包的内部依赖符合约束，无多余业务模块。首次执行使用系统 Cargo 缓存，复跑显式把 `CARGO_TARGET_DIR` 设在各自副本内 |
| 包含本审查记录的副本 | 重跑 `npm run verify` 退出 0，检查 69 个文本及配置文件、36 篇文档、165 条链接，测试数量不变 |
| 检查原样构建目录 | Web 包有 SW 和清单，桌面包没有。两个 HTML 都没有脚本标签，JS 仍含 `@auriga/*` 裸导入。当前只能确认最小编译骨架和静态文件布局 |
| GitHub Actions 实机运行 | `git remote -v` 无输出。未验证远端 Runner 的工具链安装、缓存恢复与网络安装行为 |
| 浏览器、Tauri、真实节点与 Harness 集成 | 依照[原验证范围](engineering-foundation-2027-01-01.md)未执行。SW 通过 Node 模拟事件，未验证浏览器注册、真实局域网、会话、设备审批或 OS 密钥环 |
| 高风险目录 | 复核了工作区中的 CI、平台、Harness、网关及工作区代码。前置人工批准依据原验证记录，未独立核实审批对话。复核最终提交时应确认原有 43 个新增文件都已纳入 |

## 合并前的复验标准

1. 在独立副本逐项运行第 1 至 3 项。每个负例都应令 `npm run verify` 非零退出，且任何检查都不应改写锁文件。
2. 还原负例后全量验证应通过。把负例纳入自动化回归测试，优先补测实际 SW 监听器与最终产物。
3. 单独跟踪远端 CI 和阶段 1 运行态验收。技能复盘未发现需要修改 pstack 技能的通用规则，以上问题应由工程脚本、契约和测试解决。
