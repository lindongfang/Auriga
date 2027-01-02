# V0.1 会话底座加固验证

2027-01-01，Windows x64，L3。基线 `9a0b777`，分支 `refactor/v01-session-kernel`。本次按[需求 002](../requirements/002-direct-session-and-remote-approval.md#验收表)检查直聊回合、审批、中断和恢复，设计见 [ADR 006](../decisions/006-direct-session-lifecycle.md)。用户已在编码前批准调整网关中直聊操作的调用和接线。

## 复跑

在分支根目录使用 Node.js 22.20.0、npm 10.9.3、Rust 1.101.0。真实驱动和浏览器的环境要求见[阶段 1 验收](phase-one-v01.md#复跑)。

```powershell
$env:CARGO_TARGET_DIR = Join-Path (Get-Location) 'target'
$env:CARGO_BUILD_BUILD_DIR = $env:CARGO_TARGET_DIR
npm ci --offline
cargo test --locked -p auriga-node --lib
npm run verify
npm run test:integration
npm run test:renewal
npm run test:renewal -- --smoke
```

续签测试依赖客户端构建产物。首次单独运行缺少 `packages/auriga-client/dist/index.js`，运行 `npm run build` 后重试。

## 回归证据

| 情景 | 操作与判据 | 结果 |
| --- | --- | --- |
| 原生请求重复到达 | 批准、拒绝、超时、撤回后重放同一原生请求。当前回合没有新卡或额外控制事件，下一回合可复用请求 ID。 | PASS。修复前 `resolved_interactions_stay_closed_until_the_next_turn` 在批准分支失败。 |
| 事务回滚 | 在测试库让控制事件写入失败。首次登记不留下卡片，完成失败时保留原卡片和活动回合。重试成功后只产生一次结束通知。 | PASS。迟到的旧终态对新回合无效。 |
| 并发重复发送 | 两个同键请求同时等待同一会话。测试驱动在启动函数返回前同步报告完成。 | PASS。两个回执均为第 1 轮，下一次发送进入第 2 轮。 |
| 超时拒绝隔离 | 占住会话锁，检查过期任务能返回且未删除待办。切到下一回合后重放旧超时。 | PASS。过期任务不占线程等锁，旧请求返回 409，新审批仍可独立处理。 |
| 最后一个观察者离开 | 让最后一位观察者在回合完成后、后台回调前退出。 | PASS。驱动只收到一次释放监听请求。 |

永久用例位于[控制存储](../../crates/auriga-node/src/kernel/store/direct.rs)和[网关接线测试](../../crates/auriga-node/src/gateway/direct/tests.rs)。另在隔离副本做了两组故障复核。

- 限制 Tokio 阻塞池为 3 个线程，保持一张过期审批卡所在会话的锁 1.3 秒。首轮实现使其他会话的操作超时。改为遇忙留待下一次扫描后，同一探针输出 `waiters=0, unrelated=Ok(Ok(1))`。该配置仅用于复现争用。
- 在不启用内置驱动的副本中运行 `cargo test --locked -p auriga-node --lib --no-default-features -- --test-threads=1`。含两个额外观察者探针的 29 项测试全部通过。旧回合清理没有停止新回合、其他会话或尚有人查看的监听。

## 门禁与集成

- 改动前 `cargo test --locked -p auriga-node --lib` 通过 21 项，`node crates/auriga-node/tests/phase-one.mjs` 返回 0。加固后节点库通过 27 项。
- `npm run verify` 在独立审查前和修正后均返回 0。最终依赖、格式、Lint、类型、架构、密钥、构建和测试全部通过。Rust 52 项、Node.js 41 项，没有失败或跳过。
- `cargo test --locked -p auriga-node --lib --no-default-features` 在最终代码上通过 27 项。另用默认配置的节点库测试程序运行 `gateway::direct::tests --test-threads=3`，连续 10 轮每轮 3 项均通过。
- `npm run test:integration` 在修正前后均返回 0，输出 `Passed 7 integration runs`。真实 Codex、Pi、双节点重启、事件回放、HTTPS、HTTP 和 Edge 桌面到手机视口的审批交接均通过。
- `npm run test:renewal` 在本分支的中间构建上运行超过 15 分钟，返回 0，输出 `PASS 93 ordered pulses, 1 socket, 1 renewals`。同一连接完成一次续签，93 条消息按序到达，旧访问凭据返回 401。
- 此后调整了超时调度、监听清理和节点装配，未改动鉴权。最终构建复跑 `npm run test:renewal -- --smoke`，输出 `PASS 3 ordered pulses, 1 socket, 0 renewals`。短测没有跨过凭据有效期，未在最终构建上重复 15 分钟长测。

## 限制与合并

本轮未重做物理手机、Tailscale 和 PWA 安装验证，已有真机结论见[上次记录](phase-one-v01.md#真机复验)。模型请求使用回环服务，未评估付费模型延迟。审批超时遇到长时间占用会话锁的驱动时会延后送达，过期后仍不能批准。

未变更鉴权、HTTP 和 WebSocket 接口、数据库结构、驱动、CI 或部署。同一模型的独立只读审查在修正后未发现阻断项。合并前仍须人工复核 [gateway](../../crates/auriga-node/src/gateway/) 最终差异。
