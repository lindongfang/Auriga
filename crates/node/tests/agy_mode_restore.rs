//! #559 独立样本，不在设置和恢复之间列举或预览。运行条件见实机指南。
mod support;

use auriga_harness_protocol::{
    AcpDiscoveredSessionConfig, AcpLaunchConfig, SessionLoadParams, SessionNewParams,
    SessionPromptParams, SessionResumeParams, SessionSetModeParams, connect_acp,
};
use auriga_node::test_support::harness::{
    HarnessLaunchSpec, HarnessPort, HarnessStreamEvent, SessionOptionPatch,
};
use auriga_node::test_support::harness_adapter::{
    HarnessCommandSpec, HarnessRegistryConfig, HostHarnessAdapter,
};
use auriga_platform::{
    env::LoginEnvSnapshot,
    process::{ManagedProcessRegistry, ManagedProcessSpec},
};
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use support::{TempTestDir, live_os_process_ids};

type Check<T = ()> = Result<T, &'static str>;
const LIMIT: Duration = Duration::from_secs(90);
const QUESTION: &str = "Without using tools, reply with only OK.";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Route {
    Resume,
    Load,
    Host,
}

struct Sample {
    tmp: TempTestDir,
    command: HarnessCommandSpec,
    login: LoginEnvSnapshot,
    registry: Arc<ManagedProcessRegistry>,
    cwd: String,
    history: bool,
    route: Route,
}

fn isolated(tmp: &TempTestDir) -> Check<LoginEnvSnapshot> {
    let mut vars = std::collections::BTreeMap::new();
    for key in [
        "PATH",
        "SystemRoot",
        "WINDIR",
        "ComSpec",
        "PATHEXT",
        "SystemDrive",
        "PROCESSOR_ARCHITECTURE",
        "LANG",
        "LC_ALL",
    ] {
        if let Ok(v) = env::var(key) {
            vars.insert(key.to_owned(), v);
        }
    }
    for key in [
        "HOME",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "TEMP",
        "TMP",
        "TMPDIR",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_CACHE_HOME",
        "XDG_STATE_HOME",
    ] {
        let path = tmp.sub(match key {
            "USERPROFILE" => "HOME",
            "TMP" | "TMPDIR" => "TEMP",
            _ => key,
        });
        fs::create_dir_all(&path).map_err(|_| "profile")?;
        vars.insert(key.to_owned(), path.to_string_lossy().into_owned());
    }
    Ok(LoginEnvSnapshot::from_filtered_map(vars))
}

fn class(value: Option<&str>) -> &'static str {
    match value {
        None => "missing",
        Some("plan") => "plan",
        Some("default") => "default",

        Some(_) => "other",
    }
}

impl Sample {
    fn new(program: &Path, route: Route, history: bool) -> Check<Self> {
        let tmp = TempTestDir::new("agy559");
        let login = if history && program.is_absolute() {
            LoginEnvSnapshot::from_filtered_map(env::vars().collect())
        } else {
            isolated(&tmp)?
        };
        let ws = tmp.sub("workspace");
        fs::create_dir(&ws).map_err(|_| "workspace")?;
        let node = env::split_paths(&env::var_os("PATH").ok_or("PATH")?)
            .filter(|p| p.is_absolute())
            .map(|p| p.join(if cfg!(windows) { "node.exe" } else { "node" }))
            .find(|p| p.is_file())
            .ok_or("node required")?;
        let relay = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/agy_mode_restore/relay.mjs");
        let command = HarnessCommandSpec {
            program: node,
            fixed_prefix_args: vec![
                relay.into(),
                tmp.sub("events").into(),
                program.into(),
                if history { "1" } else { "0" }.into(),
            ],
            args: vec!["acp".into()],
            ..Default::default()
        };
        Ok(Self {
            tmp,
            command,
            login,
            registry: ManagedProcessRegistry::new(),
            cwd: ws.to_string_lossy().into_owned(),
            history,
            route,
        })
    }

    fn events(&self) -> Check<Vec<Value>> {
        let s = fs::read_to_string(self.tmp.sub("events")).map_err(|_| "no events")?;
        if s.contains("SECRET_SENTINEL") {
            return Err("redaction failed");
        }
        s.lines()
            .map(|line| serde_json::from_str(line).map_err(|_| "partial event"))
            .collect()
    }

    fn safe(&self, observed: Option<&str>) -> Check {
        let events = self.events()?;
        let raw = events
            .iter()
            .find(|e| e["event"] == "new")
            .ok_or("no new")?;
        if raw["safe"] != true
            || observed != Some("default")
            || raw["mode"] != class(observed)
            || events.iter().any(|e| e["event"] == "update")
        {
            return Err("unsafe or ambiguous sample");
        }
        Ok(())
    }

    fn capture(&self) -> Check<Vec<u32>> {
        let mut pids = live_os_process_ids().map_err(|err| {
            eprintln!("agy_mode_restore capture process enumeration failed: {err}");
            "process enumeration"
        })?;
        pids.retain(|&pid| self.registry.is_pid_managed(pid));
        if pids.len() < 2 {
            return Err("relay or peer missing");
        }
        Ok(pids)
    }

    fn inspect_exit(
        &self,
        phase: &'static str,
        pids: Check<Vec<u32>>,
        closed_err: Option<&str>,
        op_ok: bool,
    ) -> Check {
        let live_res = live_os_process_ids();
        let pids_err = pids.as_ref().err().copied();
        let observed_pids = pids.as_ref().ok().cloned().unwrap_or_default();
        let managed_observed: Vec<u32> = observed_pids
            .iter()
            .copied()
            .filter(|&pid| self.registry.is_pid_managed(pid))
            .collect();
        let (live_observed, live_managed, enum_err) = match &live_res {
            Ok(live) => {
                let lo: Vec<u32> = observed_pids
                    .iter()
                    .copied()
                    .filter(|pid| live.contains(pid))
                    .collect();
                let lm: Vec<u32> = live
                    .iter()
                    .copied()
                    .filter(|&pid| self.registry.is_pid_managed(pid))
                    .collect();
                (lo, lm, None)
            }
            Err(err) => (Vec::new(), Vec::new(), Some(err.as_str())),
        };
        let survived =
            !managed_observed.is_empty() || !live_observed.is_empty() || !live_managed.is_empty();
        if closed_err.is_some() || pids_err.is_some() || enum_err.is_some() || survived {
            eprintln!(
                "AGYMR-001 phase={phase} route={:?} closed_err={closed_err:?} pids_err={pids_err:?} observed_pids={observed_pids:?} managed_observed={managed_observed:?} live_observed={live_observed:?} live_managed={live_managed:?} enum_err={enum_err:?} op_ok={op_ok}",
                self.route
            );
        }
        if let Some(err) = closed_err {
            return Err(if phase == "direct" {
                let _ = err;
                "direct shutdown"
            } else {
                let _ = err;
                "host shutdown"
            });
        }
        if enum_err.is_some() {
            return Err("process enumeration");
        }
        let pids = pids?;
        if survived {
            return Err("process survived");
        }
        println!("shutdown observed={} remaining=0", pids.len());
        Ok(())
    }

    async fn direct(&self, id: Option<&str>) -> Check<(String, Option<String>)> {
        let mut spec = ManagedProcessSpec::new(&self.command.program);
        spec.args = self.command.effective_args();
        spec.cwd = Some(self.cwd.clone().into());
        spec.base_env = self.login.as_env_map().clone();
        spec.inherit_parent_env = false;
        let mut cfg = AcpLaunchConfig::new(spec);
        cfg.request_timeout = LIMIT;
        let (conn, mut updates) = connect_acp(self.registry.clone(), cfg)
            .await
            .map_err(|_| "direct init")?;
        let drain = tokio::spawn(async move { while updates.recv().await.is_some() {} });
        let pids = self.capture();
        let result = async {
            let info = conn.negotiated_info();
            let cwd = self.cwd.clone();
            let extra = std::collections::BTreeMap::new();
            if let Some(id) = id {
                let session_id = id.to_owned();
                let restored = match self.route {
                    Route::Resume if info.supports_resume_session => {
                        conn.session_resume(&SessionResumeParams {
                            session_id,
                            cwd,
                            extra,
                        })
                        .await
                    }
                    Route::Load if info.supports_load_session => {
                        conn.session_load(&SessionLoadParams {
                            session_id,
                            cwd,
                            extra,
                        })
                        .await
                    }
                    _ => return Err("method not advertised"),
                }
                .map_err(|_| "direct restore")?;
                let config = AcpDiscoveredSessionConfig::from_session_extra(&restored.extra);
                return Ok((
                    restored.session_id.unwrap_or_else(|| id.to_owned()),
                    config.default_mode,
                ));
            }
            let new = conn
                .session_new(&SessionNewParams {
                    cwd,
                    mcp_servers: None,
                    extra,
                })
                .await
                .map_err(|_| "direct new")?;
            let config = AcpDiscoveredSessionConfig::from_session_extra(&new.extra);
            self.safe(config.default_mode.as_deref())?;
            let session_id = new.session_id;
            conn.session_set_mode(&SessionSetModeParams {
                session_id: session_id.clone(),
                mode_id: "plan".into(),
                extra: std::collections::BTreeMap::new(),
            })
            .await
            .map_err(|_| "direct set")?;
            if self.history {
                let text = serde_json::value::to_raw_value(&json!({"type":"text","text":QUESTION}))
                    .map_err(|_| "prompt")?;
                conn.session_prompt(&SessionPromptParams {
                    session_id: session_id.clone(),
                    prompt: vec![text],
                    extra: std::collections::BTreeMap::new(),
                })
                .await
                .map_err(|_| "direct turn")?;
            }
            Ok((session_id, config.default_mode))
        };
        // 合成挂起对端用于验证在途取消，取消后仍走真实连接的统一关闭路径。
        let deadline = if self.command.fixed_prefix_args[2] == "fixture-hang" {
            Duration::from_secs(2)
        } else {
            LIMIT
        };
        let result = tokio::time::timeout(deadline, result).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        let closed = conn.shutdown().await;
        drain.abort();
        let _ = drain.await;
        let closed_diag = closed.as_ref().err().map(|err| format!("{err:?}"));
        self.inspect_exit(
            "direct",
            pids,
            closed_diag.as_deref(),
            matches!(result, Ok(Ok(_))),
        )?;
        result.map_err(|_| "direct timeout")?
    }

    async fn host(
        &self,
        adapter: &HostHarnessAdapter,
        id: Option<&str>,
    ) -> Check<(String, Option<String>)> {
        let spec = HarnessLaunchSpec {
            harness_id: "agy".into(),
            workspace_path: self.cwd.clone(),
            root_session_id: Some("matrix-root".into()),
        };
        let mut session = match id {
            Some(id) => adapter.resume_session(spec, id.to_owned()).await,
            None => adapter.start_session(spec).await,
        }
        .map_err(|_| "host open")?;
        let pids = self.capture();
        let result = tokio::time::timeout(LIMIT, async {
            let sid = session.native_session_id.clone().ok_or("host id")?;
            let mode = session.initial_permission_mode.clone();
            if id.is_none() {
                self.safe(mode.as_deref())?;
                if !session.session_capabilities.as_ref().is_some_and(|c| {
                    c.permission_modes
                        .iter()
                        .any(|m| m.id == "plan" && !m.dangerous)
                }) {
                    return Err("plan not safe");
                }
                session
                    .handle
                    .set_session_config(&SessionOptionPatch {
                        permission_mode: Some("plan".into()),
                        ..Default::default()
                    })
                    .await
                    .map_err(|_| "host set")?;
                if self.history {
                    session
                        .handle
                        .prompt(QUESTION, &[])
                        .await
                        .map_err(|_| "host prompt")?;
                    loop {
                        match session.events.recv().await {
                            Some(HarnessStreamEvent::TurnFinished { stop_reason })
                                if stop_reason == "end_turn" =>
                            {
                                break;
                            }

                            Some(
                                HarnessStreamEvent::PermissionRequested(_)
                                | HarnessStreamEvent::ElicitationRequested(_)
                                | HarnessStreamEvent::Failed { .. }
                                | HarnessStreamEvent::TurnFinished { .. },
                            )
                            | None => return Err("host turn"),
                            _ => {}
                        }
                    }
                }
            }
            Ok((sid, mode))
        })
        .await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        let closed = session.handle.shutdown().await;
        drop(session);
        let closed_diag = closed.as_ref().err().map(|err| format!("{err:?}"));
        self.inspect_exit(
            "host",
            pids,
            closed_diag.as_deref(),
            matches!(result, Ok(Ok(_))),
        )?;
        result.map_err(|_| "host timeout")?
    }

    async fn phase(
        &self,
        adapter: &HostHarnessAdapter,
        id: Option<&str>,
    ) -> Check<(String, Option<String>)> {
        if self.route == Route::Host {
            self.host(adapter, id).await
        } else {
            self.direct(id).await
        }
    }

    async fn compare(&self, adapter: &HostHarnessAdapter) -> Check {
        let (sid, initial) = self.phase(adapter, None).await?;
        let events = self.events()?;
        if !events.iter().any(|e| e["event"] == "set")
            || (self.history
                && !events
                    .iter()
                    .any(|e| e["event"] == "prompt" && e["ok"] == true))
        {
            return Err("setting or turn not confirmed");
        }
        let last = |key: &str| {
            events
                .iter()
                .rev()
                .filter(|e| e["event"] == "update" || e["event"] == "set")
                .filter_map(|e| e[key].as_str())
                .find(|s| *s != "missing")
                .unwrap_or("unknown")
        };
        println!(
            "before_close mode={} config={}",
            last("mode"),
            last("config")
        );
        let (restored, mode) = self.phase(adapter, Some(&sid)).await?;
        if sid.is_empty() || restored != sid {
            return Err("unexpected id");
        }
        let events = self.events()?;
        let response = events
            .iter()
            .find(|e| e["event"] == "resume" || e["event"] == "load")
            .ok_or("missing restore response")?;
        let observed = class(mode.as_deref());
        let raw_matches = match observed {
            "default" | "plan" => Some(response["mode"] == observed),
            _ => None,
        };
        println!(
            "same_id=true initial={} observed={} equals_initial={} matches_plan={} raw_matches={raw_matches:?}",
            class(initial.as_deref()),
            observed,
            mode == initial,
            observed == "plan"
        );
        let requests: Vec<_> = events
            .iter()
            .filter(|e| e["event"] == "request")
            .map(|e| e["op"].as_str().unwrap_or("unknown"))
            .collect();
        let mut expected = vec!["init", "new", "set"];
        if self.history {
            expected.push("prompt");
        }
        expected.push("init");
        match self.route {
            Route::Load => expected.push("load"),
            Route::Resume => expected.push("resume"),
            Route::Host => {
                if events.iter().any(|e| e["fallback"] == true) {
                    expected.push("resume");
                }
                expected.push(if response["event"] == "resume" {
                    "resume"
                } else {
                    "load"
                });
            }
        }
        if requests != expected
            || events.iter().any(|e| e["event"] == "failed")
            || response["same"] != true
        {
            return Err("wire mismatch");
        }
        if response["agree"] != true || response["config"] != observed || raw_matches != Some(true)
        {
            return Err("ambiguous response or projection mismatch");
        }
        Ok(())
    }

    async fn run(&self) -> Check {
        let mut config = HarnessRegistryConfig::new();
        config.register("agy", self.command.clone());
        let adapter = HostHarnessAdapter::with_env_and_timeout(
            self.registry.clone(),
            config,
            self.login.clone(),
            LIMIT,
        )
        .map_err(|_| "adapter")?
        .with_data_dir(&self.tmp.sub("data"))
        .expect("valid config");
        let result = self.compare(&adapter).await;
        adapter.shutdown().await;
        if let Ok(events) = self.events() {
            for event in events {
                println!("{event}");
            }
        }
        result
    }
}

async fn matrix(history: bool) -> Check {
    let flag = if history { "1" } else { "0" };
    for (key, value) in [("ID", "agy"), ("TEST_LOGIN", flag), ("TURNS", flag)] {
        if env::var(format!("AURIGA_MATRIX_{key}")).as_deref() != Ok(value) {
            return Err("check matrix flags");
        }
    }
    let program = PathBuf::from(env::var_os("AURIGA_MATRIX_CMD").ok_or("missing entry")?);
    if !program.is_absolute()
        || !program.is_file()
        || program.file_name() != Some(if cfg!(windows) { "agy.exe" } else { "agy" }.as_ref())
        || env::var("AURIGA_MATRIX_ARGS").as_deref() != Ok(r#"["acp"]"#)
    {
        return Err("expected absolute agy and acp only");
    }
    let mut result = Ok(());
    for route in [Route::Resume, Route::Load, Route::Host] {
        println!("route={route:?} history={history}");
        let sample = Sample::new(&program, route, history)?;
        let outcome = sample.run().await;
        println!("outcome={outcome:?}");
        result = result.and(outcome);
    }
    result
}

#[tokio::test]
#[ignore = "isolated agy, no prompts"]
async fn agy_empty() -> Check {
    matrix(false).await
}

#[tokio::test]
#[ignore = "dedicated account only, one prompt per sample"]
async fn agy_history() -> Check {
    matrix(true).await
}

#[tokio::test]
async fn controlled() -> Check {
    for (name, route, history, expected, updates) in [
        ("fixture-keep", Route::Resume, true, "plan", 1),
        ("fixture-silent", Route::Load, false, "default", 0),
        ("fixture-fallback", Route::Host, false, "default", 1),
        ("fixture-keep", Route::Host, true, "plan", 1),
    ] {
        let sample = Sample::new(Path::new(name), route, history)?;
        sample.run().await?;
        let events = sample.events()?;
        if name == "fixture-fallback" {
            let sequence: Vec<_> = events
                .iter()
                .filter(|e| e["event"] == "request" || e["event"] == "error")
                .map(|e| {
                    (
                        e["event"].as_str(),
                        e["op"].as_str(),
                        e["fallback"].as_bool(),
                    )
                })
                .collect();
            let request = |op| (Some("request"), Some(op), None);
            assert_eq!(
                sequence,
                [
                    request("init"),
                    request("new"),
                    request("set"),
                    request("init"),
                    request("resume"),
                    (Some("error"), Some("resume"), Some(true)),
                    request("load")
                ]
            );
        }
        assert_eq!(
            events.iter().filter(|e| e["event"] == "update").count(),
            updates
        );
        assert!(
            events
                .iter()
                .any(|e| e["mode"] == expected && e["config"] == expected && e["echoed"] == false)
        );
    }
    Ok(())
}

#[tokio::test]
async fn ambiguous_restore_is_not_agreement() -> Check {
    for (name, expected) in [
        ("fixture-restore-duplicate", "ambiguous"),
        ("fixture-restore-invalid", "invalid"),
    ] {
        let sample = Sample::new(Path::new(name), Route::Resume, false)?;
        assert_eq!(
            sample.run().await,
            Err("ambiguous response or projection mismatch")
        );
        assert!(sample.events()?.iter().any(|e| e["event"] == "resume"
            && e["mode"] == "default"
            && e["config"] == expected
            && e["agree"].is_null()));
    }
    Ok(())
}

#[tokio::test]
async fn unsafe_samples_and_disconnect() -> Check {
    for name in [
        "fixture-conflict",
        "fixture-duplicate",
        "fixture-missing",
        "fixture-break",
        "fixture-hang",
    ] {
        let sample = Sample::new(Path::new(name), Route::Resume, false)?;
        let result = sample.run().await;
        if name == "fixture-hang" {
            assert_eq!(result, Err("direct timeout"));
            assert!(sample.events()?.iter().any(|e| e["op"] == "set"));
        } else if name == "fixture-break" {
            assert_eq!(result, Err("direct set"));
        } else {
            assert_eq!(result, Err("unsafe or ambiguous sample"));
            assert!(!sample.events()?.iter().any(|e| e["op"] == "set"));
        }
    }
    Ok(())
}
