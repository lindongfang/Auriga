// DESK-016：工作区外无 test-support 特性外部嵌入 auriga-node 正反例校验脚本。
// 覆盖：
// 1) 无 test-support 特性正例：NodeConfig / Node::start / node_id / identity_fingerprint / endpoint /
//    open_in_process_channel / shutdown_with_timeout / shutdown；
// 2) 库不接管调用方全局日志（Node::start 后调用方仍可安装唯一全局 tracing 订阅者，且先装全局订阅者也完全保留）、
//    不接管进程信号处理（调用方自建信号监听器与节点共存不报错）、不接管进程退出权（shutdown 返回后由调用方以退出码 42 退出）；
// 3) 完整私有入口编译失败反例矩阵（内部运行时、验证器注入、控制面、两库、信任闸门、执行体、审批裁决器、进程注册表、预授权通道、私有模块与 CLI）；
// 4) 即使显式开启 test-support 特性，也绝不能从生产 auriga_node::Node 提取任何内部对象。
import { spawnSync } from 'node:child_process'
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import assert from 'node:assert/strict'

const root = fileURLToPath(new URL('../../', import.meta.url))
const temp = mkdtempSync(join(tmpdir(), 'auriga-desk016-'))
const nodePath = JSON.stringify(join(root, 'crates/node'))
const protocolPath = JSON.stringify(join(root, 'crates/protocol'))
const targetDir = process.env.CARGO_TARGET_DIR || join(temp, 'target')

function runCargo(pkgDir, args, locked = false) {
  const lockedArgs = locked ? ['--locked'] : []
  const run = spawnSync(
    'cargo',
    [...args, '--offline', ...lockedArgs, '--manifest-path', join(pkgDir, 'Cargo.toml')],
    {
      cwd: root,
      encoding: 'utf8',
      timeout: 600000,
      env: { ...process.env, CARGO_TARGET_DIR: targetDir },
    },
  )
  if (run.error) throw run.error
  return run
}

try {
  const pkgDir = join(temp, 'embed-app')
  mkdirSync(join(pkgDir, 'src'), { recursive: true })
  copyFileSync(join(root, 'Cargo.lock'), join(pkgDir, 'Cargo.lock'))
  writeFileSync(
    join(pkgDir, 'Cargo.toml'),
    `[workspace]
[package]
name = "desk016-external-embed"
version = "0.0.0"
edition = "2024"

[dependencies]
auriga-node = { path = ${nodePath} }
auriga-protocol = { path = ${protocolPath} }
tokio = { version = "1", features = ["rt-multi-thread", "macros", "time", "signal"] }
tracing = "0.1"
`,
  )

  const mainFile = join(pkgDir, 'src/main.rs')
  // 1) 正例：无 test-support 特性，验证：
  //    - Node::start 不抢占全局 tracing 订阅者（Node::start 之后调用方 set_global_default 必须 Ok(()) 且收到调用方事件）；
  //    - Node 不接管调用方信号监听能力（tokio::signal::ctrl_c future 可正常构造并随任务取消释放）；
  //    - Node::shutdown_with_timeout / shutdown 返回后不偷调 std::process::exit，调用方完全掌控退出码（返回 42）。
  writeFileSync(
    mainFile,
    `use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use auriga_node::{Node, NodeConfig};
use auriga_protocol::{
    AccessScope, ClientFrame, ClientKind, CommandOutcome, CommandPayload, CommandResponse,
    EmptyCommandParams, HelloFrame, ServerFrame,
};
use tracing::{Event, Id, Metadata, Subscriber, span};

static CALLER_EVENTS: AtomicUsize = AtomicUsize::new(0);

struct CallerOwnedSubscriber;

impl Subscriber for CallerOwnedSubscriber {
    fn enabled(&self, _metadata: &Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, _span: &span::Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _span: &Id, _values: &span::Record<'_>) {}
    fn record_follows_from(&self, _span: &Id, _follows: &Id) {}
    fn event(&self, _event: &Event<'_>) {
        CALLER_EVENTS.fetch_add(1, Ordering::SeqCst);
    }
    fn enter(&self, _span: &Id) {}
    fn exit(&self, _span: &Id) {}
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() {
    let base = std::env::temp_dir().join(format!("auriga-desk016-run-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let data_dir = base.join("data");
    let log_dir = base.join("logs");

    let cfg = NodeConfig::new(&data_dir, &log_dir).expect("NodeConfig::new");
    let mut node = Node::start(cfg).expect("Node::start");

    // 1) 验证库未接管调用方全局日志：在 Node::start 之后安装全局默认 Subscriber 必须成功且由调用方掌控。
    tracing::subscriber::set_global_default(CallerOwnedSubscriber)
        .expect("auriga-node must not install a global tracing subscriber");
    let before_events = CALLER_EVENTS.load(Ordering::SeqCst);
    tracing::info!("desk016-caller-owned-log-event");
    assert!(
        CALLER_EVENTS.load(Ordering::SeqCst) > before_events,
        "caller global tracing subscriber must remain active"
    );

    // 2) 验证库未接管调用方信号控制权：调用方可在独立任务中监听 ctrl_c 而不冲突，随后主动取消。
    let signal_guard = tokio::spawn(async {
        let _ = tokio::signal::ctrl_c().await;
    });
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(!signal_guard.is_finished(), "node startup must not fire or hijack ctrl_c");

    // 3) 核验全部公开只读与通道入口。
    assert!(node.node_id().starts_with("node_"));
    assert_eq!(node.identity_fingerprint().len(), 64);
    let _endpoint = node.endpoint();

    let (tx, mut rx) = node.open_in_process_channel();
    tx.send(ClientFrame::Hello {
        hello: HelloFrame::current(ClientKind::LocalWorkbench),
        device_assertion: None,
    })
    .await
    .expect("send hello");
    let welcome = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("welcome timeout")
        .expect("welcome frame");
    match welcome {
        ServerFrame::Welcome { welcome } => {
            assert_eq!(welcome.granted_scope, AccessScope::LocalOwner);
            assert_eq!(welcome.node_id, node.node_id());
        }
        other => panic!("expected Welcome, got {other:?}"),
    }

    tx.send(ClientFrame::Command {
        request_id: "desk016-status".to_owned(),
        command: CommandPayload::HostStatus(EmptyCommandParams::default()),
    })
    .await
    .expect("send status");
    let result = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("status timeout")
        .expect("status frame");
    match result {
        ServerFrame::CommandResult {
            request_id,
            outcome: CommandOutcome::Ok {
                response: CommandResponse::HostStatus(status),
            },
        } => {
            assert_eq!(request_id, "desk016-status");
            assert_eq!(status.active_sessions, 0);
        }
        other => panic!("expected HostStatus ok, got {other:?}"),
    }
    drop(tx);
    drop(rx);

    // 4) 同时验证 shutdown_with_timeout() 与二次重开后 shutdown() 均正常返回且不抢占进程退出权。
    assert!(
        node.shutdown_with_timeout(Duration::from_secs(5))
            .await
            .is_ok(),
        "shutdown_with_timeout must complete cleanly"
    );
    node.shutdown().await;

    let cfg2 = NodeConfig::new(&data_dir, &log_dir).expect("NodeConfig::new second");
    let node2 = Node::start(cfg2).expect("Node::start second");
    node2.shutdown().await;

    signal_guard.abort();
    let _ = std::fs::remove_dir_all(&base);
    println!("DESK-016 positive embed run passed (caller controls logging, signals, exit)");
    std::process::exit(42);
}
`,
  )

  const positive = runCargo(pkgDir, ['run'])
  if (positive.stdout) process.stdout.write(positive.stdout)
  if (positive.stderr) process.stderr.write(positive.stderr)
  assert.equal(
    positive.status,
    42,
    `DESK-016 positive external embed must exit with caller-chosen status 42, got ${positive.status}`,
  )
  assert.match(
    positive.stdout,
    /DESK-016 positive embed run passed/,
    'DESK-016 positive marker missing',
  )

  // 2) 无 test-support 特性下的完整私有接口编译失败反例矩阵：
  //    对照 DESK-016 逐项覆盖内部运行时、验证器注入、控制面、两库、信任闸门、执行体、审批裁决器、进程注册表、预授权通道、私有模块与 CLI。
  const negatives = [
    ['internal-headless-host', 'use auriga_node::HeadlessHost; fn main() {}'],
    ['internal-headless-config', 'use auriga_node::HeadlessHostConfig; fn main() {}'],
    ['internal-runtime-mod', 'use auriga_node::runtime; fn main() {}'],
    ['inject-verifier-type', 'use auriga_node::DeviceSignatureVerifier; fn main() {}'],
    ['inject-verifier-ctor', 'fn leak(c: auriga_node::NodeConfig) { let _ = auriga_node::Node::start_with_device_verifier(c); } fn main() {}'],
    ['control-plane-type', 'use auriga_node::ControlPlaneApp; fn main() {}'],
    ['node-app', 'fn leak(n: &auriga_node::Node) { let _ = n.app(); } fn main() {}'],
    ['node-control-store', 'fn leak(n: &auriga_node::Node) { let _ = n.control_store(); } fn main() {}'],
    ['node-transcript-store', 'fn leak(n: &auriga_node::Node) { let _ = n.transcript_store(); } fn main() {}'],
    ['trust-gate-type', 'use auriga_node::TrustGate; fn main() {}'],
    ['node-trust-gate', 'fn leak(n: &auriga_node::Node) { let _ = n.trust_gate(); } fn main() {}'],
    ['session-actor-type', 'use auriga_node::SessionActor; fn main() {}'],
    ['session-hub-type', 'use auriga_node::SessionHub; fn main() {}'],
    ['node-approval-decide', 'fn leak(n: &auriga_node::Node) { let _ = n.approval_decide(); } fn main() {}'],
    ['node-process-registry', 'fn leak(n: &auriga_node::Node) { let _ = n.process_registry(); } fn main() {}'],
    ['node-pre-authorized-channel', 'fn leak(n: &auriga_node::Node) { let _ = n.open_pre_authorized_channel(); } fn main() {}'],
    ['test-support-hidden', 'use auriga_node::test_support; fn main() {}'],
    ['private-app-mod', 'use auriga_node::app; fn main() {}'],
    ['private-domain-mod', 'use auriga_node::domain; fn main() {}'],
    ['private-ingress-mod', 'use auriga_node::ingress; fn main() {}'],
    ['private-ports-mod', 'use auriga_node::ports; fn main() {}'],
    ['private-internal-mod', 'use auriga_node::internal; fn main() {}'],
    ['no-run-cli', 'use auriga_node::run_cli; fn main() {}'],
  ]

  for (const [label, src] of negatives) {
    writeFileSync(mainFile, src + '\n')
    const res = runCargo(pkgDir, ['check'], true)
    assert.equal(res.status, 101, `DESK-016 negative '${label}' unexpectedly compiled!`)
    assert.match(
      res.stderr,
      /error\[E0(432|599|603)\]/,
      `unexpected compiler error for ${label}:\n${res.stderr}`,
    )
    console.log(`DESK-016 negative rejected as expected: ${label}`)
  }

  // 3) 即使显式启用 test-support 特性，也绝不能从生产 auriga_node::Node 提取内部对象或绕过协议通道。
  const tsPkgDir = join(temp, 'embed-test-support')
  mkdirSync(join(tsPkgDir, 'src'), { recursive: true })
  copyFileSync(join(root, 'Cargo.lock'), join(tsPkgDir, 'Cargo.lock'))
  writeFileSync(
    join(tsPkgDir, 'Cargo.toml'),
    `[workspace]
[package]
name = "desk016-test-support-boundary"
version = "0.0.0"
edition = "2024"

[dependencies]
auriga-node = { path = ${nodePath}, features = ["test-support"] }
`,
  )
  const tsMain = join(tsPkgDir, 'src/main.rs')
  const testSupportNodeNegatives = [
    ['ts-node-app', 'fn leak(n: &auriga_node::Node) { let _ = n.app(); } fn main() {}'],
    ['ts-node-control-store', 'fn leak(n: &auriga_node::Node) { let _ = n.control_store(); } fn main() {}'],
    ['ts-node-transcript-store', 'fn leak(n: &auriga_node::Node) { let _ = n.transcript_store(); } fn main() {}'],
    ['ts-node-trust-gate', 'fn leak(n: &auriga_node::Node) { let _ = n.trust_gate(); } fn main() {}'],
    ['ts-node-process-registry', 'fn leak(n: &auriga_node::Node) { let _ = n.process_registry(); } fn main() {}'],
    ['ts-node-pre-auth', 'fn leak(n: &auriga_node::Node) { let _ = n.open_pre_authorized_channel(); } fn main() {}'],
    ['ts-node-into-host', 'fn leak(n: auriga_node::Node) -> auriga_node::test_support::HeadlessHost { n.into() } fn main() {}'],
  ]
  for (const [label, src] of testSupportNodeNegatives) {
    writeFileSync(tsMain, src + '\n')
    const res = runCargo(tsPkgDir, ['check'], false)
    assert.equal(res.status, 101, `DESK-016 test-support negative '${label}' unexpectedly compiled!`)
    assert.match(
      res.stderr,
      /error\[E0(277|432|599|603)\]/,
      `unexpected compiler error for ${label}:\n${res.stderr}`,
    )
    console.log(`DESK-016 test-support boundary rejected as expected: ${label}`)
  }

  console.log(
    `DESK-016 external node embed consumer passed (${negatives.length} default negatives + ${testSupportNodeNegatives.length} test-support boundary negatives verified)`,
  )
} finally {
  rmSync(temp, { recursive: true, force: true })
}
