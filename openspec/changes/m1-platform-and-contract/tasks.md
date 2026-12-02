# Tasks

## 1. WP1：三平台系统原语 Crate 与工作区依赖登记

- [x] 1.1 WP1 初始化 `crates/platform`（包名 `auriga-platform`），接入 `Cargo.toml` 7-Crate 工作区并配置最小依赖（`getrandom`、`windows-sys`、`libc`），同步登记 `docs/dependencies.md`、`commitlint.config.mjs`（新增 `"platform"` scope），并扩展 `crates/host/tests/workspace_dependency_rules.rs`（去掉 `--no-deps`、保持 `--offline` 校验 7-Crate 方向、禁 `auriga-platform`/`auriga-contract` 引入 `tokio`/`rusqlite`/`tracing`、禁非 `auriga-platform` 直接依赖 `windows-sys`/`libc`）；完成判据：`cargo test -p auriga-host --test workspace_dependency_rules` 全绿。
- [x] 1.2 WP1 实现 `auriga-platform` 目录解析、macOS 云同步排除标记（`exclude_from_cloud_backup`）、物理路径规范化（`canonicalize_workspace_path`）与非特权用户校验（`ensure_non_root_user`，含拦截 `S-1-5-18`/`S-1-5-19`/`S-1-5-20`），并补齐对应单测；完成判据：`PLAT-001`、`PLAT-002`、`PLAT-003` 相关单测通过。
- [x] 1.3 WP1 实现非阻塞数据目录独占锁与伴随元数据读写（`DirectoryLock`）及操作系统安全随机启动标识生成（`generate_host_boot_id`），并补齐跨进程争锁测试；完成判据：`PLAT-004`、`PLAT-005` 通过且锁释放后可正常重抢。
- [x] 1.4 WP1 实现无 Shell 受管子进程组拉起（Windows `CreateProcessW` + `CREATE_SUSPENDED` 绑定 Job Object，Unix `pre_exec` + `FD_CLOEXEC` 存活探测管道）、环境变量线索自动剥离、受管进程树实时查询（`ManagedProcessRegistry::is_pid_managed`）与子孙进程确定性回收（含 `SIGKILL` 后有限 `EOF` 兜底），并补齐并发与子孙进程回收集成测试；完成判据：`PLAT-006`、`PLAT-007` 通过且进程组回收后无孤儿进程残留。
- [x] 1.5 WP1 实现 Unix 登录 Shell 安全采样（Linux `/usr/bin/env -0`、macOS `/usr/bin/awk` 与哨兵标记过滤）与超时强杀（Windows 回退过滤）及脱敏 `PathProbeSummary`，同步更新 `docs/architecture/platform.md` 第 18 行采样命令说明并补齐正常采样（含多行环境变量值）与阻塞超时测试；完成判据：`PLAT-008`、`PLAT-009` 通过且敏感环境变量值零泄漏。
- [x] 1.6 WP1 实现短路径本机 Owner 通道（`LocalOwnerEndpoint` / `LocalOwnerListener` / `LocalOwnerStream`）与对端操作系统用户/受管进程树核验拦截，补齐深层路径与受管子进程拒绝集成测试；完成判据：`PLAT-010`、`PLAT-011` 通过且 Unix 路径长度严格 `< 104` 字节。

## 2. WP2：统一协议帧层、强类型指令与安全枚举失败关闭

- [x] 2.1 WP2 在 `crates/contract` 落地带 `type` 判别字段的顶层联合 `ClientFrame` / `ServerFrame`、`SubscriptionTarget` / `WatchState` / `TimelineDelta` 及关闭原因枚举，并为全部线上枚举补充 `#[serde(other)] Unknown` 兜底；完成判据：`PROT-001` 与 `PROT-004` 序列化往返与未知枚举兜底单测通过。
- [x] 2.2 WP2 移除旧无约束泛型的 `CommandEnvelope<P>` 与 `WatchFrame<S>`，落地强类型 `CommandPayload`（首批 6 类宿主管控与单会话指令）及 `CommandResponse` / `CommandOutcome`，确保所有内嵌字段严格为 `camelCase`；完成判据：`PROT-003` 单测通过且未知 `action` 在反序列化阶段被拒绝。
- [x] 2.3 WP2 在 `crates/contract/Cargo.toml` 将 `serde_json` 晋升为正常依赖（同步更新 `docs/dependencies.md`），实现纯同步长度前缀编解码器 `codec`（读 4 字节头后、分配缓冲前先校验 `1..=262144` 字节硬上限）；完成判据：`PROT-002` 通过且 `0` / `262145` / `0xFFFF_FFFF` 短包立即返回帧尺寸错误。
- [x] 2.4 WP2 同步更新 `crates/control-plane`、`crates/remote-gateway` 与 `crates/host/src/` 对 `ClientKind::Unknown`、`RemotePeerRole::Unknown` 与 `AccessScope::Unknown` 的失败关闭准入逻辑并补充单测；完成判据：`PROT-005` 及工作区全量 Rust 测试通过，确认 `Unknown` 永不获授任何权限。
- [x] 2.5 WP2 建立 `crates/contract` v1 典型线上 JSON 消息样本集合（含标准帧与含未知字段/未知枚举的前向兼容样本）回归测试，并执行 `AURIGA_UPDATE_TS_BINDINGS=1 cargo test -p auriga-contract` 刷新 `clients/packages/contract-client/src/generated/contract.ts`；完成判据：`PROT-006` 与 `cargo test -p auriga-contract ts_bindings` 全量通过。

## 3. WP3：前端强类型传输端口收紧与负向编译校验

- [x] 3.1 WP3 基于 WP2 刷新的 `clients/packages/contract-client/src/generated/contract.ts`，收紧 `clients/packages/contract-client/src/index.ts` 的 `SessionTransportPort.sendCommand` 与 `subscribeWatch` 强类型映射（按 `KnownWatchTopic` 推导对应 `WatchState`），适配 `clients/apps/desktop-workbench/`，并新增 `clients/tests/tsconfig.json`（`noEmit`）与接入 `clients/package.json` `check` 脚本以运行带 `// @ts-expect-error` 的负向不匹配断言；完成判据：`PROT-007`（`cargo test -p auriga-contract ts_bindings` 与 `npm run check:web`）全绿通过且不污染生产 `dist/`。

## 4. WP4：Rust 供应链依赖合规配置与 CI 门禁

- [x] 4.1 WP4 新增根目录 `deny.toml`（对齐 `docs/dependencies.md` 第 3 节宽松许可证白名单、安全漏洞与 `crates.io` 来源限制）并在 `.github/workflows/ci.yml` 接入 `cargo-deny` 门禁检查，核对文档一致；完成判据：`PLAT-012`（`cargo deny check` 或 CI 配置核验、全仓 `npm run check` 与 `npm run build:rust`）通过。

## 5. WP5：集成验收与独立交付检视

- [ ] 5.1 WP5 锁定本地功能分支干净的受测集成 `commit SHA`（保持本条在受测提交中未勾选），交由不继承开发对话的独立 `tester` 与 `reviewer` 并行完成 `tests.md` 全量实测验收与交付检视；完成判据：全部适用用例通过、阻断问题在新 commit 增量复查闭环、`plan.md` 的 `Verification Results` 与 `Code Review` 更新完毕。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（本节保持普通列表，严禁使用 `- [ ]` 或 `- [x]`）：① 同步增量规范至 `openspec/specs/host-platform/spec.md` 与 `openspec/specs/client-protocol/spec.md` → ② 移动变更目录至 `openspec/changes/archive/YYYY-MM-DD-m1-platform-and-contract/` 并补齐外部相对链接层级，同步更新 `README.md` 的 7-Crate 当前状态描述 → ③ 将新增用例合入主归属 `testing/suites/host-platform/tests.md` 与 `testing/suites/client-protocol/tests.md` 并更新四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 与适用检查校验全绿。
