import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { copyFileSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('../../', import.meta.url))
const temporaryRoot = realpathSync(tmpdir())
const temp = mkdtempSync(join(temporaryRoot, 'auriga-harness-'))
const consumers = [
  ['independent', ['harness-api'], 'harness-api/examples/independent.rs'],
  ['protocol', ['harness-protocol']],
  ['registered', ['harness-api', 'harness-runtime'], 'harness-runtime/examples/registered.rs'],
  ['legacy', ['harness-api', 'harness-runtime']],
]

// 仅此工作区外样本保留对旧实例入口的直接调用。
const legacy = `#![deny(deprecated)]
use auriga_harness_api::*;
use auriga_harness_runtime::harness_adapter::{
    DriverPluginRegistry, drivers::acp::AcpBackend, spi::HarnessDriverBackend,
};
use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};

struct Example;
static CREATED: AtomicUsize = AtomicUsize::new(0);
impl DriverFactory for Example {
    fn descriptor(&self) -> DriverDescriptor {
        DriverDescriptor {
            id: "legacy".into(), display_name: "Legacy".into(), track: DriverTrack::Native,
            lifecycle: NativeLifecycle::default(), native_session_prefix: Some("legacy:"),
        }
    }
    fn create(&self) -> Result<Arc<dyn Driver>, DriverError> {
        CREATED.fetch_add(1, Ordering::SeqCst);
        Ok(Arc::new(Example))
    }
}
impl Driver for Example {
    fn capabilities(&self) -> HarnessCapabilities {
        HarnessCapabilities { driver_track: DriverTrack::Native, ..Default::default() }
    }
    fn start(&self, _: HarnessLaunchSpec, _: HarnessInitialSessionConfig, _: Option<Arc<dyn AttachmentReader>>)
        -> BoxFuture<'_, Result<OpenedHarnessSession, DriverError>> { panic!("unexpected start") }
    fn shutdown(&self) -> BoxFuture<'_, ()> { Box::pin(async {}) }
}
fn previous(backend: &dyn HarnessDriverBackend) -> Result<Arc<dyn Driver>, DriverError> {
    backend.independent_driver()
}
fn main() {
    let mut registry = DriverPluginRegistry::new().unwrap();
    registry.register_factory(Arc::new(Example)).unwrap();
    registry.register_alias("old", "legacy").unwrap();
    let backend = registry.backend_for("legacy").unwrap();
    assert_eq!(CREATED.load(Ordering::SeqCst), 0);
    let first = previous(backend.as_ref()).unwrap();
    let second = previous(registry.backend_for("old").unwrap().as_ref()).unwrap();
    assert!(Arc::ptr_eq(&first, &second));
    assert_eq!(CREATED.load(Ordering::SeqCst), 1);
    let acp = AcpBackend::new(Default::default());
    assert!(matches!(previous(&acp), Err(DriverError::CapabilityUnsupported)));
    println!("legacy calls=2 created=1 same=true acp=unsupported");
}
`

const protocol = `use auriga_harness_protocol::{
    SessionPromptParams, TurnStartParams, SessionSetModeResult, ModelListParams,
    CodexMultiplexClient, CodexNotificationObserver, CodexRoutedNotification,
    CodexRoutedNotificationObserver, CodexServerNotification, CodexThreadRouteConfig,
    ThreadStartParams, ThreadResumeParams, DriverError, CodexAppServerLaunchConfig,
    CodexAppServerCodec, CodexAppServerConnection, CodexReceivedNotification, WireEnvelopeCodec,
    connect_codex_app_server, connect_codex_app_server_with_unknown_frames,
};
use std::sync::Arc;
use tokio::sync::mpsc::Receiver;

fn launch(cfg: CodexAppServerLaunchConfig) -> CodexAppServerLaunchConfig {
    CodexAppServerLaunchConfig {
        spec: cfg.spec, request_timeout: cfg.request_timeout,
        shutdown_grace_timeout: cfg.shutdown_grace_timeout, shutdown_force_timeout: cfg.shutdown_force_timeout,
        event_channel_capacity: 16, approval_handler: None, approval_router: None, user_input_handler: None,
        user_input_router: None, notification_observer: None, thread_established_observer: None,
        unknown_reverse_request_observer: None, client_version: cfg.client_version, experimental_api: false,
    }
}

fn single<T, R, F>(_: fn(R, CodexAppServerLaunchConfig) -> F)
where F: std::future::Future<Output=Result<(CodexAppServerConnection, Receiver<T>), DriverError>> {}

fn read_single(n: &CodexReceivedNotification) {
    let _: &CodexServerNotification = n.notification();
    let _: Option<&[u8]> = n.unknown_frame();
}

fn legacy(n: CodexServerNotification) {
    use CodexServerNotification::*;
    match n {
        Unknown { method, thread_id } => { let _ = Unknown { method, thread_id }; }
        TurnStarted { .. } | TurnCompleted { .. } | ItemStarted { .. } | ItemCompleted { .. }
        | AgentMessageDelta { .. } | PlanDelta { .. } | ReasoningTextDelta { .. }
        | ReasoningSummaryTextDelta { .. } | CommandExecutionOutputDelta { .. }
        | FileChangeOutputDelta { .. } | FileChangePatchUpdated { .. } | TurnDiffUpdated { .. }
        | TurnPlanUpdated { .. } | ThreadTokenUsageUpdated { .. } | ThreadReverted { .. }
        | ServerRequestResolved { .. } | Error { .. } => {}
    }
}

async fn routes(client: &CodexMultiplexClient, start: &ThreadStartParams, resume: &ThreadResumeParams)
    -> Result<(), DriverError> {
    let legacy: CodexNotificationObserver = Arc::new(|_: &CodexServerNotification| {});
    let mut config = CodexThreadRouteConfig {
        event_channel_capacity: 16, approval_handler: None, approval_router: None,
        user_input_handler: None, user_input_router: None, notification_observer: Some(legacy),
        thread_established_observer: None, unknown_reverse_request_observer: None,
    };
    let (_, _, _): (_, _, Receiver<CodexServerNotification>) = client.thread_start(start, config.clone()).await?;
    let (_, _, _): (_, _, Receiver<CodexServerNotification>) = client.thread_resume(resume, config.clone()).await?;
    config.notification_observer = None;
    let observer: CodexRoutedNotificationObserver = Arc::new(|r| {
        let _: &CodexServerNotification = r.notification();
        let _: Option<&[String]> = r.confirmed_receivers();
    });
    let (_, h, mut rx): (_, _, Receiver<CodexRoutedNotification>) =
        client.thread_start_routed(start, config.clone(), Some(observer)).await?;
    if let Some(n) = rx.recv().await { assert!(h.matches_notification(&n)); }
    let (_, _, _): (_, _, Receiver<CodexRoutedNotification>) =
        client.thread_resume_routed(resume, config.clone(), None).await?;
    let read: CodexRoutedNotificationObserver = Arc::new(|r| { let _: Option<&[u8]> = r.unknown_frame(); });
    let (_, _, mut frames): (_, _, Receiver<CodexRoutedNotification>) =
        client.thread_start_with_unknown_frames(start, config.clone(), Some(read)).await?;
    if let Some(item) = frames.recv().await { let _: Option<&[u8]> = item.unknown_frame(); }
    let (_, _, _): (_, _, Receiver<CodexRoutedNotification>) =
        client.thread_resume_with_unknown_frames(resume, config, None).await?;
    Ok(())
}

fn consumer<T: Clone + Eq + std::fmt::Debug>(value: T) {
    let _ = format!("{value:?} {value:#?}");
    assert!(value == value.clone());
}

fn main() {
    let _ = (routes, launch, legacy, read_single);
    let _ = CodexAppServerCodec::parse_line(b"{}");
    single::<CodexServerNotification, _, _>(connect_codex_app_server);
    single::<CodexReceivedNotification, _, _>(connect_codex_app_server_with_unknown_frames);
    consumer(SessionPromptParams {
        session_id: "session".into(), prompt: vec![], extra: Default::default(),
    });
    consumer(TurnStartParams {
        thread_id: "thread".into(), input: vec![], cwd: None, effort: None, model: None,
        approval_policy: None, sandbox_policy: None, extra: Default::default(),
    });
    consumer(SessionSetModeResult::default());
    consumer(ModelListParams::default());
}
`

function cargo(cwd, args, expectedError) {
  const run = spawnSync('cargo', [...args, '--offline', '--manifest-path', join(cwd, 'Cargo.toml')], {
    cwd: root, encoding: 'utf8', timeout: 600000,
    env: { ...process.env, CARGO_TARGET_DIR: join(temp, 'target') },
  })
  if (run.error) throw run.error
  if (expectedError) {
    assert.equal(run.status, 101, 'read-only notification contract was not enforced')
    const codes = [...run.stderr.matchAll(/^error\[(E\d+)\]/gm)].map(match => match[1])
    assert.ok(codes.length > 0 && codes.every(code => code === expectedError), run.stderr)
    return
  }
  assert.equal(run.status, 0, run.stderr)
  return run.stdout
}

try {
  for (const [name, dependencies, example] of consumers) {
    const cwd = join(temp, name)
    mkdirSync(join(cwd, 'src'), { recursive: true })
    const main = join(cwd, 'src/main.rs')
    if (example) copyFileSync(join(root, 'crates', example), main)
    else writeFileSync(main, name === 'legacy' ? legacy : protocol)
    for (const defaults of [true, false]) {
      const paths = dependencies.map(dep => {
        const path = JSON.stringify(join(root, 'crates', dep))
        return `auriga-${dep} = { path = ${path}, default-features = ${defaults} }`
      })
      if (name === 'protocol') {
        paths.push('tokio = { version = "1.45.0", default-features = false, features = ["sync"] }')
        paths.push('serde_json = { version = "1.0.157", default-features = false, features = ["std"] }')
      }
      copyFileSync(join(root, 'Cargo.lock'), join(cwd, 'Cargo.lock'))
      writeFileSync(join(cwd, 'Cargo.toml'), `[workspace]
[package]
name = "probe-${name}"
version = "0.0.0"
edition = "2024"
[dependencies]
${paths.join('\n')}
`)
      cargo(cwd, ['check'])
      const tree = cargo(cwd, ['tree', '-e', 'normal', '--prefix', 'none', '--locked'])
      const actual = new Set([...tree.matchAll(/^auriga-(\S+) /gm)].map(match => match[1]))
      const expected = new Set(dependencies)
      if (name !== 'independent') expected.add('platform')
      if (name === 'registered' || name === 'legacy') expected.add('harness-protocol')
      assert.deepEqual(actual, expected)
      if (name !== 'protocol') {
        const result = cargo(cwd, ['run', '--locked']).trim()
        if (name === 'legacy') {
          assert.equal(result, 'legacy calls=2 created=1 same=true acp=unsupported')
          console.log(result)
        }
        console.log(`executed ${name} default-features=${defaults}`)
      }
      if (name === 'protocol') {
        const rejected = [
          ['E0451', 'fn forge(n: CodexServerNotification) { let _ = CodexRoutedNotification { notification: n, unknown_frame: None, confirmed: None, binding: Arc::new(()) }; }'],
          ['E0596', 'fn change(n: &CodexRoutedNotification) { n.confirmed_receivers().unwrap()[0].clear(); }'],
          ['E0277', 'fn serialize(n: &CodexRoutedNotification) { let _ = serde_json::to_string(n); }'],
          ['E0277', 'fn serialize(n: &CodexReceivedNotification) { let _ = serde_json::to_string(n); }'],
          ['E0594', 'fn change(n: &CodexRoutedNotification) { n.unknown_frame().unwrap()[0] = 0; }'],
          ['E0594', 'fn change(n: &CodexReceivedNotification) { n.unknown_frame().unwrap()[0] = 0; }'],
        ]
        for (const [code, sample] of rejected) {
          writeFileSync(main, `${protocol}\n${sample}\n`)
          cargo(cwd, ['check', '--locked'], code)
        }
        writeFileSync(main, protocol)
        cargo(cwd, ['check', '--locked'])
        console.log(`read-only routed notification rejected ${rejected.length} invalid consumers`)
      }
      console.log(`harness consumer passed ${name} default-features=${defaults}`)
    }
  }
} finally {
  assert.equal(dirname(realpathSync(temp)), temporaryRoot)
  rmSync(temp, { recursive: true, force: true })
}
