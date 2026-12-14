//! 公共断言只消费会话实测能力和子进程记录。夹具提供输入与预期，不能跳过公共检查。

mod fixtures;
mod wire;
pub(super) use fixtures::{Acp, Codex};
use wire::Transcript;

use std::fs;
use std::io::Write;
use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use auriga_node::test_support::harness::{
    HarnessLaunchSpec, HarnessNativeLifecycle, HarnessPermissionDecision, HarnessPort,
    HarnessSessionHandle, HarnessStreamEvent, OpenedHarnessSession,
};
use auriga_node::test_support::harness_adapter::{HarnessRegistryConfig, HostHarnessAdapter};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::process::ManagedProcessRegistry;
use auriga_protocol::{ContractErrorCategory, DriverTrackWire, HarnessCapabilities};
use futures_util::FutureExt;
use serde_json::Value;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use crate::support::{TempTestDir, live_os_process_ids};

const FIRST: &str = "first";
const NEXT: &str = "after restore";
const OBSERVED: &str = "restored-model";
const UNSUPPORTED: ContractErrorCategory = ContractErrorCategory::CapabilityUnsupported;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Scenario {
    Restore,
    FalseClaim(&'static [&'static str]),
    Approval,
    Cancel,
    Input { formatted: bool, custom: bool },
}

pub(super) struct Profile {
    name: &'static str,
    // 空列表表示当前握手不支持原生恢复。
    restore: &'static [&'static str],
}

type Request = (&'static str, Value);

pub(super) trait Fixture {
    const ID: &'static str;
    const TRACK: DriverTrackWire;
    const LIFECYCLE: HarnessNativeLifecycle;
    const FOREIGN: &'static str;
    const PROFILES: &'static [Profile];
    const ARGS: &'static [&'static str];
    const RESTORED_MODE: &'static str;
    const APPROVAL: Option<Approval>;
    const CANCEL_PROMPT: &'static str;
    const ACTIVE: &'static str;
    const SIBLING_REPLY: &'static str;

    fn setup(tmp: &TempTestDir, scenario: Scenario) -> (HarnessRegistryConfig, LoginEnvSnapshot);
    fn handshake() -> Vec<Request>;
    fn after_open() -> Option<Request> {
        None
    }
    fn release(_native: &str) -> Option<Request> {
        None
    }
    fn launches(tmp: &TempTestDir) -> Vec<(u32, Vec<String>)>;
    fn prepare(_workspace: &Path, _profile: &Profile) {}
    fn create(cwd: &str) -> Request;
    fn prompt(native: &str, text: &str) -> Request;
    fn recovery_params(native: &str, cwd: &str) -> Value;
    fn cancel(native: &str) -> Request;
}

pub(super) struct Approval {
    prompt: &'static str,
    option: &'static str,
    raw_option: &'static str,
    replies: [(u64, &'static str); 2],
    cancel_stop: &'static str,
}

struct Context<'a> {
    tmp: &'a TempTestDir,
    registry: Arc<ManagedProcessRegistry>,
    adapter: HostHarnessAdapter,
    active: Vec<Arc<dyn HarnessSessionHandle>>,
    checked_frames: usize,
}

impl Context<'_> {
    fn launch<F: Fixture>(&self, profile: &Profile) -> HarnessLaunchSpec {
        let workspace = self.tmp.sub(profile.name);
        fs::create_dir_all(&workspace).expect("create workspace");
        F::prepare(&workspace, profile);
        HarnessLaunchSpec {
            harness_id: F::ID.to_owned(),
            workspace_path: workspace.to_string_lossy().into_owned(),
            root_session_id: None,
        }
    }

    async fn open<F: Fixture>(
        &mut self,
        spec: &HarnessLaunchSpec,
        profile: &Profile,
    ) -> OpenedHarnessSession {
        let session = self
            .adapter
            .start_session(spec.clone())
            .await
            .expect("open session");
        self.active.push(Arc::clone(&session.handle));
        check_capabilities::<F>(&session, profile);
        let pid = F::launches(self.tmp).last().expect("missing spawn").0;
        assert!(self.registry.is_pid_managed(pid), "unmanaged fixture");
        session
    }

    async fn close(&mut self, session: &OpenedHarnessSession) {
        session.handle.shutdown().await.expect("close session");
        self.active.retain(|h| !Arc::ptr_eq(h, &session.handle));
    }

    fn wire(&self) -> Vec<String> {
        fs::read_to_string(self.tmp.sub("wire"))
            .expect("read wire")
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn check<F: Fixture>(&mut self, expected: &Transcript, first_process: usize) {
        let lines = self.wire();
        expected.check(
            &lines[self.checked_frames..],
            &F::launches(self.tmp)[first_process..],
        );
        self.checked_frames = lines.len();
    }
}

fn check_capabilities<F: Fixture>(session: &OpenedHarnessSession, profile: &Profile) {
    let caps = capabilities(session);
    assert_eq!(caps.driver_track, F::TRACK);
    assert_eq!(
        caps.supports_native_resume,
        !profile.restore.is_empty(),
        "{}",
        profile.name
    );
    assert_eq!(caps.supports_interactive_approval, F::APPROVAL.is_some());
}

fn capabilities(session: &OpenedHarnessSession) -> &HarnessCapabilities {
    session
        .session_capabilities
        .as_ref()
        .expect("missing handshake capabilities")
}

fn native_id(session: &OpenedHarnessSession) -> &str {
    session
        .native_session_id
        .as_deref()
        .filter(|id| !id.is_empty())
        .expect("native session id")
}

async fn event(session: &mut OpenedHarnessSession) -> HarnessStreamEvent {
    let event = session
        .events
        .recv()
        .await
        .expect("session closed before terminal");
    if let HarnessStreamEvent::Failed { category, .. } = event {
        panic!("driver failure {category:?}");
    }
    event
}

async fn finish(session: &mut OpenedHarnessSession, expected: &str) -> String {
    let mut output = String::new();
    loop {
        match event(session).await {
            HarnessStreamEvent::Delta {
                text_delta: Some(text),
                ..
            } => output.push_str(&text),
            HarnessStreamEvent::TurnFinished { stop_reason } => {
                assert!(stop_reason == expected, "unexpected terminal");
                return output;
            }
            HarnessStreamEvent::PermissionRequested(_) => panic!("unexpected approval"),
            _ => {}
        }
    }
}

async fn round_trip(session: &mut OpenedHarnessSession, text: &str) -> String {
    session.handle.prompt(text, &[]).await.expect("submit");
    let output = finish(session, "end_turn").await;
    assert!(!output.is_empty(), "empty turn");
    output
}

#[derive(Debug, PartialEq, Eq)]
enum Recovery {
    Resumed,
    Unsupported,
    Overclaimed,
}

fn compare_recovery(
    declared: bool,
    result: &Result<OpenedHarnessSession, ContractErrorCategory>,
) -> Recovery {
    match (declared, result) {
        (true, Ok(_)) => Recovery::Resumed,
        (false, Err(UNSUPPORTED)) => Recovery::Unsupported,
        (true, Err(UNSUPPORTED)) => Recovery::Overclaimed,
        (false, Ok(_)) => panic!("undeclared recovery succeeded"),
        (_, Err(error)) => panic!("unexpected recovery error {error:?}"),
    }
}

async fn lifecycle<F: Fixture>(
    ctx: &mut Context<'_>,
    profile: &Profile,
    scenario: Scenario,
) -> String {
    let spec = ctx.launch::<F>(profile);
    let cwd = &spec.workspace_path;
    let before = F::launches(ctx.tmp).len();
    let mut session = ctx.open::<F>(&spec, profile).await;
    let id = native_id(&session).to_owned();
    let declared = capabilities(&session).supports_native_resume;
    round_trip(&mut session, FIRST).await;
    ctx.close(&session).await;
    let restored = ctx.adapter.resume_session(spec.clone(), id.clone()).await;
    if let Ok(ref session) = restored {
        ctx.active.push(Arc::clone(&session.handle));
    }
    let result = compare_recovery(declared, &restored);
    assert_eq!(
        result == Recovery::Overclaimed,
        matches!(scenario, Scenario::FalseClaim(_)),
        "recovery mismatch: {result:?}"
    );

    let mut expected = Transcript::new::<F>(cwd);
    expected.send(0, F::prompt(&id, FIRST));
    expected.release::<F>(0, &id);
    let restored_process = expected.next_session::<F>();
    for method in profile.restore {
        expected.send(restored_process, (*method, F::recovery_params(&id, cwd)));
    }
    if let Ok(mut resumed) = restored {
        assert!(
            native_id(&resumed) == id,
            "recovery changed the native session"
        );
        check_capabilities::<F>(&resumed, profile);
        assert!(
            session.initial_model != resumed.initial_model,
            "stale model"
        );
        assert!(
            resumed.initial_model.as_deref() == Some(OBSERVED),
            "missing observed model"
        );
        assert!(
            resumed.initial_permission_mode.as_deref() == Some(F::RESTORED_MODE),
            "missing observed mode"
        );
        let pid = F::launches(ctx.tmp)
            .last()
            .expect("missing restore process")
            .0;
        assert!(
            ctx.registry.is_pid_managed(pid),
            "unmanaged restore process"
        );
        round_trip(&mut resumed, NEXT).await;
        ctx.close(&resumed).await;
        expected.extend(restored_process, F::after_open());
        expected.send(restored_process, F::prompt(&id, NEXT));
        expected.release::<F>(restored_process, &id);
    }
    ctx.check::<F>(&expected, before);
    let launches = F::launches(ctx.tmp);
    match F::LIFECYCLE {
        HarnessNativeLifecycle::SessionProcess => assert_eq!(launches.len(), before + 2),
        HarnessNativeLifecycle::SharedServer => assert_eq!(launches.len(), 1),
    }
    let detail = match result {
        Recovery::Resumed => "resumed zero-override=passed",
        Recovery::Unsupported => "CapabilityUnsupported next-turn=not-run(no native resume)",
        Recovery::Overclaimed => "CapabilityUnsupported mismatch=detected",
    };
    format!("profile={} resume={declared} actual={detail}", profile.name)
}

async fn approval<F: Fixture>(ctx: &mut Context<'_>) -> String {
    let profile = &F::PROFILES[0];
    let spec = ctx.launch::<F>(profile);
    let mut session = ctx.open::<F>(&spec, profile).await;
    if !capabilities(&session).supports_interactive_approval {
        ctx.close(&session).await;
        return "approval=false actual=not-run(not advertised)".into();
    }
    let policy = F::APPROVAL.expect("approval expectations");
    let mut previous = None;
    for cancel in [false, true] {
        session
            .handle
            .prompt(policy.prompt, &[])
            .await
            .expect("trigger approval");
        let request = loop {
            match event(&mut session).await {
                HarnessStreamEvent::PermissionRequested(req) => break req,
                HarnessStreamEvent::TurnFinished { .. } => panic!("missing approval"),
                _ => {}
            }
        };
        assert!(request.subagent_session_id.is_none());
        assert!(!request.approval_id.is_empty() && previous.as_ref() != Some(&request.approval_id));
        previous = Some(request.approval_id);
        let option = request
            .options
            .iter()
            .find(|o| o.option_id == policy.option)
            .expect("approval option");
        assert!(
            option.option_id_raw_json == policy.raw_option,
            "option changed"
        );
        let decision = if cancel {
            HarnessPermissionDecision::Cancelled
        } else {
            HarnessPermissionDecision::Selected {
                option_id_raw_json: option.option_id_raw_json.clone(),
            }
        };
        assert!(request.responder.send(decision).is_ok());
        assert!(request.response_committed.await.expect("missing receipt"));
        finish(
            &mut session,
            if cancel {
                policy.cancel_stop
            } else {
                "end_turn"
            },
        )
        .await;
    }
    ctx.close(&session).await;
    let mut expected = Transcript::new::<F>(&spec.workspace_path);
    for (id, raw) in policy.replies {
        expected.send(0, F::prompt(native_id(&session), policy.prompt));
        expected.reply(id, raw);
    }
    expected.release::<F>(0, native_id(&session));
    ctx.check::<F>(&expected, 0);
    "approval=true actual=selected,cancelled receipts=2".into()
}

async fn cancel<F: Fixture>(ctx: &mut Context<'_>) -> String {
    let profile = &F::PROFILES[0];
    let spec = ctx.launch::<F>(profile);
    let mut a = ctx.open::<F>(&spec, profile).await;
    let mut b = ctx.open::<F>(&spec, profile).await;
    assert!(native_id(&a) != native_id(&b), "session IDs collided");
    let launches = F::launches(ctx.tmp);
    match F::LIFECYCLE {
        HarnessNativeLifecycle::SessionProcess => {
            assert_eq!(launches.len(), 2);
            assert_ne!(launches[0].0, launches[1].0);
        }
        HarnessNativeLifecycle::SharedServer => assert_eq!(launches.len(), 1),
    }
    a.handle
        .prompt(F::CANCEL_PROMPT, &[])
        .await
        .expect("prompt");
    loop {
        match event(&mut a).await {
            HarnessStreamEvent::Delta {
                text_delta: Some(text),
                ..
            } if text.contains(F::ACTIVE) => break,
            HarnessStreamEvent::TurnFinished { .. } => panic!("turn ended before cancel"),
            _ => {}
        }
    }
    a.handle.cancel().await.expect("cancel");
    finish(&mut a, "cancelled").await;
    assert!(b.events.is_empty(), "target events leaked to sibling");
    let reply = round_trip(&mut b, NEXT).await;
    assert!(a.events.is_empty(), "sibling events leaked to target");
    assert!(reply.contains(F::SIBLING_REPLY) && !reply.contains(F::ACTIVE));
    assert!(
        ctx.registry
            .is_pid_managed(launches.last().expect("peer").0)
    );
    ctx.close(&a).await;
    ctx.close(&b).await;
    assert_eq!(F::launches(ctx.tmp).len(), launches.len());
    let mut expected = Transcript::new::<F>(&spec.workspace_path);
    let peer = expected.next_session::<F>();
    expected.send(peer, F::create(&spec.workspace_path));
    expected.extend(peer, F::after_open());
    expected.send(0, F::prompt(native_id(&a), F::CANCEL_PROMPT));
    expected.send(0, F::cancel(native_id(&a)));
    expected.send(peer, F::prompt(native_id(&b), NEXT));
    expected.release::<F>(0, native_id(&a));
    expected.release::<F>(peer, native_id(&b));
    ctx.check::<F>(&expected, 0);
    "actual=cancelled sibling=completed".into()
}

async fn exercise<F: Fixture>(ctx: &mut Context<'_>, scenario: Scenario) -> String {
    assert_eq!(ctx.adapter.capabilities(F::ID).await.driver_track, F::TRACK);
    assert_eq!(ctx.adapter.native_lifecycle(F::ID).await, F::LIFECYCLE);
    match scenario {
        Scenario::Restore => {
            let spec = ctx.launch::<F>(&F::PROFILES[0]);
            assert!(matches!(
                ctx.adapter.resume_session(spec, F::FOREIGN.into()).await,
                Err(UNSUPPORTED)
            ));
            assert!(F::launches(ctx.tmp).is_empty() && !ctx.tmp.sub("wire").exists());
            let mut rows = Vec::new();
            for profile in F::PROFILES {
                rows.push(lifecycle::<F>(ctx, profile, scenario).await);
            }
            rows.join(" | ")
        }
        Scenario::FalseClaim(restore) => {
            lifecycle::<F>(
                ctx,
                &Profile {
                    name: "false-claim",
                    restore,
                },
                scenario,
            )
            .await
        }
        Scenario::Approval => approval::<F>(ctx).await,
        Scenario::Cancel => cancel::<F>(ctx).await,
        Scenario::Input { formatted, custom } => {
            let profile = &F::PROFILES[0];
            let spec = ctx.launch::<F>(profile);
            let mut session = ctx.open::<F>(&spec, profile).await;
            let text = " hdz输入\n\"中文\" ";
            round_trip(&mut session, text).await;
            ctx.close(&session).await;
            let mut expected = Transcript::new::<F>(&spec.workspace_path);
            expected.send(0, F::prompt(native_id(&session), text));
            expected.release::<F>(0, native_id(&session));
            ctx.check::<F>(&expected, 0);
            format!("formatted={formatted} custom={custom} input-bytes=passed")
        }
    }
}

pub(super) async fn run<F: Fixture>(scenario: Scenario) {
    let tmp = TempTestDir::new("conformance");
    let registry = ManagedProcessRegistry::new();
    let stop = CancellationToken::new();
    let (commands, env) = F::setup(&tmp, scenario);
    if matches!(
        scenario,
        Scenario::Input {
            formatted: true,
            ..
        }
    ) {
        let command = commands.get(F::ID).expect("registered command");
        let _ = format!("{command:?} {command:#?} {commands:?} {commands:#?}");
    }
    let adapter = HostHarnessAdapter::with_env_and_timeout(
        Arc::clone(&registry),
        commands,
        env,
        Duration::from_secs(8),
    )
    .expect("fixture adapter")
    .with_shutdown_token(stop.clone())
    .with_blobs_dir(tmp.sub("blobs"));
    let mut ctx = Context {
        tmp: &tmp,
        registry,
        adapter,
        active: Vec::new(),
        checked_frames: 0,
    };

    // 失败和超时也释放会话句柄，先关闭共享后端，最后再释放隔离目录。
    let outcome = AssertUnwindSafe(timeout(
        Duration::from_secs(45),
        exercise::<F>(&mut ctx, scenario),
    ))
    .catch_unwind()
    .await;
    // 超时或断言失败时仍有未关闭句柄。逐个有界排空，不让一个失败中断后续清理。
    for handle in ctx.active.drain(..) {
        let _ = timeout(Duration::from_secs(10), handle.shutdown()).await;
    }
    stop.cancel();
    timeout(Duration::from_secs(15), ctx.adapter.shutdown())
        .await
        .expect("adapter shutdown");
    let launches = F::launches(&tmp);
    let live = live_os_process_ids().expect("OS process list");
    for (pid, args) in &launches {
        assert!(
            !ctx.registry.is_pid_managed(*pid) && !live.contains(pid),
            "fixture still running"
        );
        let expected = if matches!(scenario, Scenario::Input { custom: true, .. }) {
            &["hdzprefix", "", " hdzargument 中文 "][..]
        } else {
            F::ARGS
        };
        assert!(args == expected, "unexpected startup arguments");
    }
    let result = match outcome {
        Ok(result) => result.expect("fixture timeout"),
        Err(panic) => std::panic::resume_unwind(panic),
    };
    assert!(!launches.is_empty(), "no managed processes");
    assert_eq!(
        ctx.wire().len(),
        ctx.checked_frames,
        "unchecked trailing frames"
    );
    // 工作区 CI 默认捕获成功用例的 println，仅将受控摘要写入进程标准输出。
    writeln!(
        std::io::stdout().lock(),
        "[driver-conformance] {} {:?} {:?} {result} argv=passed frames={} reaped={} real=not-run(controlled fixtures only)",
        F::ID, F::TRACK, F::LIFECYCLE, ctx.checked_frames, launches.len()
    ).expect("write report");
}
