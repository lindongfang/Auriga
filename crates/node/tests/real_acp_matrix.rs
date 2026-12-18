//! #529 真实 ACP 版本矩阵。只输出计数、布尔和固定分类，复跑条件见实机指南。
mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use auriga_harness_protocol::{
    AcpDiscoveredSessionConfig, AcpLaunchConfig, SessionNewParams, connect_acp,
};
use auriga_node::test_support::harness::{
    ExternalPreviewEntry, HarnessConnectionHealth, HarnessLaunchSpec, HarnessPort,
    HarnessStreamEvent, OpenedHarnessSession, SessionOptionPatch,
};
#[path = "support/harness_audit/mod.rs"]
mod harness_audit;
use auriga_node::test_support::harness_adapter::drivers::codex::decode_codex_native_id;
use auriga_node::test_support::harness_adapter::{HarnessRegistryConfig, HostHarnessAdapter};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec};
use auriga_protocol::{
    ContractErrorCategory, DeltaMergeMode, DriverTrackWire, HarnessConfigUpdateParams,
    HarnessIntegrationSource, TimelineItemKind,
};
use auriga_transcript_store::{TranscriptStore, TranscriptStoreConfig};
use base64::Engine as _;
use harness_audit::Audit;
use support::{TempTestDir, live_os_process_ids};

const RPC_TIMEOUT: Duration = Duration::from_secs(45);
const ROOT: &str = "matrix-root";
const IMAGE: &str = "ab52900000000001";
// 64 × 64 RGB 单色 PNG。题面与文件名均不包含答案。
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAIAAAAlC+aJAAAAb0lEQVR4nO3PAQkAAAyEwO9feoshgnABdNvJ8QUNyPEFDcjxBQ3I8QUNyPEFDcjxBQ3I8QUNyPEFDcjxBQ3I8QUNyPEFDcjxBQ3I8QUNyPEFDcjxBQ3I8QUNyPEFDcjxBQ3I8QUNyPEFDcjxBQ2oPcf88OIhvJ6vAAAAAElFTkSuQmCC";

type Check<T = ()> = Result<T, &'static str>;

fn enabled(key: &str) -> bool {
    std::env::var(key).as_deref() == Ok("1")
}

fn test_login(tmp: &TempTestDir) -> LoginEnvSnapshot {
    if enabled("AURIGA_MATRIX_TEST_LOGIN") {
        // 仅由已隔离的独立测试账号显式选择，沿用其原生登录环境。
        return LoginEnvSnapshot::from_filtered_map(std::env::vars().collect());
    }
    isolated_login(tmp, false)
}

fn isolated_login(tmp: &TempTestDir, codex_cache: bool) -> LoginEnvSnapshot {
    let mut vars = BTreeMap::new();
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
        if let Ok(value) = std::env::var(key) {
            vars.insert(key.to_owned(), value);
        }
    }
    for key in [
        "HOME",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_CACHE_HOME",
        "XDG_STATE_HOME",
        "TEMP",
        "TMP",
        "TMPDIR",
    ] {
        let dir = tmp.sub(match key {
            "USERPROFILE" => "HOME",
            "TMP" | "TMPDIR" => "TEMP",
            _ => key,
        });
        std::fs::create_dir_all(&dir).expect("isolated profile");
        vars.insert(key.to_owned(), dir.to_string_lossy().into_owned());
    }
    if codex_cache {
        // 独立的空白工具目录只交给无登录缓存测试。不可读取外部同名配置。
        let home = tmp.sub("CODEX_HOME");
        std::fs::create_dir(&home).expect("fresh Codex cache test home");
        vars.insert(
            "CODEX_HOME".into(),
            home.to_str().expect("UTF-8 profile").to_owned(),
        );
    }
    LoginEnvSnapshot::from_filtered_map(vars)
}

fn managed(registry: &ManagedProcessRegistry) -> Check<Vec<u32>> {
    let mut pids = live_os_process_ids().map_err(|_| "process enumeration failed")?;
    pids.retain(|&pid| registry.is_pid_managed(pid));
    if pids.is_empty() {
        return Err("no live managed process observed");
    }
    Ok(pids)
}

fn exited(registry: &ManagedProcessRegistry, before: Check<Vec<u32>>) -> Check {
    let before = before?;
    let live = live_os_process_ids().map_err(|_| "process enumeration failed")?;
    if live
        .iter()
        .any(|pid| before.contains(pid) || registry.is_pid_managed(*pid))
    {
        return Err("managed process survived shutdown");
    }
    println!("shutdown observed={} remaining=0", before.len());
    Ok(())
}

async fn direct_probe(
    registry: &Arc<ManagedProcessRegistry>,
    login: &LoginEnvSnapshot,
    program: &Path,
    args: &[String],
    workspace: &Path,
    inspect_new: bool,
) -> Check {
    let mut spec = ManagedProcessSpec::new(program);
    spec.args = args.iter().map(Into::into).collect();
    spec.cwd = Some(workspace.to_owned());
    spec.base_env = login.as_env_map().clone();
    spec.inherit_parent_env = false;
    let mut cfg = AcpLaunchConfig::new(spec);
    cfg.request_timeout = RPC_TIMEOUT;
    let (conn, _updates) = connect_acp(Arc::clone(registry), cfg)
        .await
        .map_err(|err| {
            println!("initialize failed hint={:?}", err.risk_hint());
            "initialize failed"
        })?;
    let info = conn.negotiated_info();
    let config = AcpDiscoveredSessionConfig::from_initialize(conn.initialize_result());
    println!(
        "initialize protocol={:?} image={} modes={} current={} list={} load={} resume={}",
        info.protocol_generation,
        conn.prompt_capabilities().image,
        config.modes.len(),
        config.default_mode.is_some(),
        info.supports_list_sessions,
        info.supports_load_session,
        info.supports_resume_session
    );
    // 独立实测 session/new 字段形状，不让额外的会话污染宿主的列举和恢复结果。
    let fields = if inspect_new {
        conn.session_new(&SessionNewParams {
            cwd: workspace.to_string_lossy().into_owned(),
            mcp_servers: None,
            extra: BTreeMap::new(),
        })
        .await
        .map_err(|_| "direct session/new failed")
        .and_then(|created| {
            let config = AcpDiscoveredSessionConfig::from_session_extra(&created.extra);
            let options = created.extra.get("configOptions");
            println!(
                "new modes_field={} parsed_modes={} config_options={}",
                created.extra.contains_key("modes"),
                config.modes.len(),
                options.is_some()
            );
            if let Some(raw) = options {
                let rows: Vec<serde_json::Value> = serde_json::from_str(raw.get())
                    .map_err(|_| "unexpected configOptions shape")?;
                for row in rows.iter().filter(|row| row["category"] == "mode") {
                    println!(
                        "config_options mode_choices={:?} current={}",
                        row["options"].as_array().map(Vec::len),
                        row["currentValue"].is_string()
                    );
                }
            }
            Ok(())
        })
    } else {
        Ok(())
    };
    let pids = managed(registry);
    let closed = conn.shutdown().await;
    exited(registry, pids)?;
    closed.map_err(|_| "handshake shutdown failed")?;
    fields
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turn {
    First,
    Image,
    Cancel,
    Continue,
}

impl Turn {
    fn check(self, output: &str, cancel_sent: bool, stop: &str) -> Check {
        let expected = match self {
            Self::First => "OK",
            Self::Continue => "READY",
            Self::Image => "blue",
            Self::Cancel => {
                return (cancel_sent && !output.trim().is_empty() && stop == "cancelled")
                    .then_some(())
                    .ok_or("cancel not confirmed");
            }
        };
        // 有的工具会在首轮前通过助手消息发送启动说明，只验最后一行的独立应答。
        let answer = output.trim().lines().next_back().unwrap_or_default();
        if stop != "end_turn" {
            return Err("unexpected terminal");
        }
        if answer.is_empty() {
            return Err("empty answer");
        }
        answer
            .trim()
            .eq_ignore_ascii_case(expected)
            .then_some(())
            .ok_or("answer mismatch")
    }
}

// 按首次出现的顺序保存各条助手消息，替换只影响同一条目，不能跨条目拼出预期词。
#[derive(Default)]
struct Reply(Vec<(String, String)>);

impl Reply {
    fn update(&mut self, key: String, mode: DeltaMergeMode, chunk: Option<&str>) -> Check {
        let value = if let Some((_, value)) = self.0.iter_mut().find(|(k, _)| k == &key) {
            value
        } else {
            if self.0.len() >= 64 || key.len() > 4096 {
                return Err("unexpected message count or key length");
            }
            self.0.push((key, String::new()));
            &mut self.0.last_mut().expect("inserted message").1
        };
        if mode == DeltaMergeMode::Replace {
            value.clear();
        }
        let chunk = chunk.unwrap_or_default();
        if value.len() + chunk.len() > 4096 {
            return Err("unexpectedly long reply");
        }
        value.push_str(chunk);
        Ok(())
    }

    fn last_text(&self) -> &str {
        self.0
            .iter()
            .rev()
            .map(|(_, text)| text.trim())
            .find(|text| !text.is_empty())
            .unwrap_or_default()
    }
}

async fn turn(session: &mut OpenedHarnessSession, kind: Turn) -> Check {
    observe_turn(session, kind, None).await
}

async fn observe_turn(
    session: &mut OpenedHarnessSession,
    kind: Turn,
    sibling: Option<(&tokio::sync::Notify, &Audit)>,
) -> Check {
    let (text, blobs) = match kind {
        Turn::First => ("Without using tools, reply with only OK.", vec![]),
        Turn::Continue => ("Without using tools, reply with only READY.", vec![]),
        Turn::Image => (
            "Without tools, name the solid color in the image in one English word.",
            vec![IMAGE.to_owned()],
        ),
        Turn::Cancel => (
            "Without tools, count from 1 to 200, one number per line.",
            vec![],
        ),
    };
    let result = tokio::time::timeout(Duration::from_secs(90), async {
        session.handle.prompt(text, &blobs).await.map_err(|err| {
            println!("{kind:?} prompt={err:?}");
            "prompt failed"
        })?;
        let mut reply = Reply::default();
        let mut cancel_sent = false;
        while let Some(event) = session.events.recv().await {
            match event {
                HarnessStreamEvent::Delta {
                    subagent_session_id: None,
                    kind: TimelineItemKind::AssistantMessage,
                    item_key,
                    merge_mode,
                    text_delta,
                    ..
                } => {
                    reply.update(item_key, merge_mode, text_delta.as_deref())?;
                    if kind == Turn::Cancel && !cancel_sent && !reply.last_text().is_empty() {
                        if let Some((signal, audit)) = sibling {
                            signal.notify_one();
                            tokio::time::timeout(Duration::from_secs(10), async {
                                while audit.shared_step() != Some(2) {
                                    tokio::time::sleep(Duration::from_millis(5)).await;
                                }
                            })
                            .await
                            .map_err(|_| "no sibling turn on wire")?;
                        }
                        session
                            .handle
                            .cancel()
                            .await
                            .map_err(|_| "cancel send failed")?;
                        cancel_sent = true;
                    }
                }
                HarnessStreamEvent::TurnFinished { stop_reason } => {
                    kind.check(reply.last_text(), cancel_sent, &stop_reason)?;
                    if cancel_sent
                        && session.handle.connection_health() != HarnessConnectionHealth::Ready
                    {
                        return Err("connection lost during cancel");
                    }
                    return Ok(());
                }
                HarnessStreamEvent::Failed { category, .. } => {
                    println!("{kind:?} error={category:?}");
                    return Err("turn failed");
                }
                HarnessStreamEvent::PermissionRequested(_)
                | HarnessStreamEvent::ElicitationRequested(_)
                | HarnessStreamEvent::Delta {
                    kind: TimelineItemKind::ToolCall,
                    ..
                } => {
                    return Err("unexpected interaction");
                }
                _ => {}
            }
        }
        Err("turn event stream closed")
    })
    .await
    .map_err(|_| "turn observation timeout")
    .and_then(std::convert::identity);
    println!("{kind:?} {result:?}");
    result
}

async fn exercise(session: &mut OpenedHarnessSession, resumed: bool) -> Check {
    let caps = session
        .session_capabilities
        .as_ref()
        .ok_or("session capabilities missing")?;
    let image = caps.supports_image_attachments;
    println!(
        "resumed={resumed} image={image} modes={} current={} list={} preview={} restore={}",
        caps.permission_modes.len(),
        session.initial_permission_mode.is_some(),
        caps.supports_external_sessions,
        caps.supports_external_preview,
        caps.supports_native_resume
    );
    if caps.driver_track != DriverTrackWire::StandardAcp {
        return Err("unexpected driver");
    }
    if let Ok(mode) = std::env::var("AURIGA_MATRIX_MODE") {
        if resumed {
            let matches = session.initial_permission_mode.as_ref() == Some(&mode);
            println!("restored_mode_matches_request={matches}");
            if enabled("AURIGA_MATRIX_AUDIT") && !matches {
                return Err("restored mode mismatch");
            }
        } else {
            if !caps
                .permission_modes
                .iter()
                .any(|m| !m.dangerous && m.id == mode)
                || session.initial_permission_mode.as_ref() == Some(&mode)
            {
                return Err("mode unavailable, dangerous or already selected");
            }
            session
                .handle
                .set_session_config(&SessionOptionPatch {
                    permission_mode: Some(mode),
                    ..SessionOptionPatch::default()
                })
                .await
                .map_err(|err| {
                    println!("set_mode error={:?}", err.category);
                    "set_mode failed"
                })?;
            println!("set_mode accepted");
        }
    }
    if !enabled("AURIGA_MATRIX_TURNS") {
        println!("turns not-run");
        return Ok(());
    }
    // 图片依赖当前连接的能力。可恢复时最后再验，避免识图失败遮蔽历史和续聊结果。
    let restore = caps.supports_native_resume;
    if resumed {
        turn(session, Turn::Continue).await?;
    } else {
        turn(session, Turn::First).await?;
        turn(session, Turn::Cancel).await?;
    }
    if image && (resumed || !restore) {
        turn(session, Turn::Image).await?;
    }
    Ok(())
}

// 所有会话操作先保存结果再关停，不能在取证失败时跳过回收。
async fn close(session: OpenedHarnessSession, registry: &ManagedProcessRegistry) -> Check {
    let pids = managed(registry);
    let closed = session.handle.shutdown().await;
    drop(session);
    exited(registry, pids)?;
    closed.map_err(|_| "session shutdown failed")
}

fn optional<T>(
    name: &str,
    advertised: bool,
    result: Result<T, ContractErrorCategory>,
) -> Check<Option<T>> {
    match result {
        Ok(value) if advertised => Ok(Some(value)),
        Ok(_) => {
            println!("{name} succeeded without declaration");
            Err("capability mismatch")
        }
        Err(ContractErrorCategory::CapabilityUnsupported) if !advertised => {
            println!("{name} CapabilityUnsupported");
            Ok(None)
        }
        Err(err) => {
            println!("{name} advertised={advertised} error={err:?}");
            Err("operation failed")
        }
    }
}

fn first_reply(item: &ExternalPreviewEntry) -> bool {
    item.kind == TimelineItemKind::AssistantMessage
        && item.subagent_session_id.is_none()
        && item
            .text
            .trim()
            .lines()
            .next_back()
            .is_some_and(|line| line.trim().eq_ignore_ascii_case("OK"))
}

async fn lifecycle(audit: &Audit, adapter: &HostHarnessAdapter, spec: HarnessLaunchSpec) -> Check {
    let mut session = adapter.start_session(spec.clone()).await.map_err(|err| {
        println!("new error={err:?}");
        "session/new failed"
    })?;
    let id = session
        .native_session_id
        .clone()
        .filter(|s| !s.trim().is_empty());
    let Some(id) = id else {
        close(session, adapter.process_registry()).await?;
        return Err("missing native session id");
    };
    audit.bind_session(&id);
    let result = exercise(&mut session, false).await;
    let caps = session.session_capabilities.take();
    close(session, adapter.process_registry()).await?;
    result?;
    let caps = caps.ok_or("missing session capabilities")?;
    let list = optional(
        "list",
        caps.supports_external_sessions,
        adapter.list_external_sessions(spec.clone(), None).await,
    )
    .and_then(|page| {
        if let Some(page) = page {
            let found = page
                .sessions
                .iter()
                .any(|item| item.native_session_id == id);
            println!("list matched={found} more={}", page.next_cursor.is_some());
            if !found && enabled("AURIGA_MATRIX_TURNS") {
                return Err("completed session not found on first page");
            }
        }
        Ok(())
    });
    let preview = optional(
        "preview",
        caps.supports_external_preview,
        adapter
            .preview_external_session(spec.clone(), id.clone())
            .await,
    )
    .and_then(|preview| {
        if let Some(preview) = preview {
            let history = preview.items.iter().any(first_reply);
            println!(
                "preview entries={} first_reply={history}",
                preview.items.len()
            );
            if !history && enabled("AURIGA_MATRIX_TURNS") {
                return Err("first reply not found in preview");
            }
        }
        Ok(())
    });
    audit.expect_restore();
    let restored = adapter.resume_session(spec, id.clone()).await;
    let resume = match restored {
        Ok(mut restored) => {
            let same = restored.native_session_id.as_ref() == Some(&id);
            println!("restore same_id={same}");
            let result = if same && caps.supports_native_resume {
                exercise(&mut restored, true).await
            } else {
                Err("unexpected restored session")
            };
            close(restored, adapter.process_registry()).await?;
            result
        }
        Err(err) => optional::<()>("restore", caps.supports_native_resume, Err(err)).map(|_| ()),
    };
    list.and(preview).and(resume)
}

fn entry() -> Check<(PathBuf, Vec<String>)> {
    let program = std::env::var("AURIGA_MATRIX_CMD").map_err(|_| "AURIGA_MATRIX_CMD required")?;
    let path = PathBuf::from(&program);
    if !path.is_absolute()
        || !path.is_file()
        || (cfg!(windows) && !program.to_ascii_lowercase().ends_with(".exe"))
    {
        return Err("expected an absolute native executable");
    }
    let args: Vec<String> = serde_json::from_str(
        &std::env::var("AURIGA_MATRIX_ARGS").map_err(|_| "AURIGA_MATRIX_ARGS required")?,
    )
    .map_err(|_| "expected a JSON string array")?;
    Ok((path, args))
}

#[tokio::test]
#[ignore = "ACPMAT-001 独立核对真实 session/new 的模式字段，仅限隔离环境"]
async fn real_acp_new_fields() -> Check {
    let (path, args) = entry()?;
    let tmp = TempTestDir::new("acp-fields");
    let ws = tmp.sub("workspace");
    std::fs::create_dir_all(&ws).map_err(|_| "cannot isolate workspace")?;
    direct_probe(
        &ManagedProcessRegistry::new(),
        &test_login(&tmp),
        &path,
        &args,
        &ws,
        true,
    )
    .await
}

async fn probe(
    audit: &Audit,
    tmp: &TempTestDir,
    adapter: &HostHarnessAdapter,
    login: &LoginEnvSnapshot,
) -> Check {
    let (path, args) = entry()?;
    let program = path.to_string_lossy().into_owned();
    let id = std::env::var("AURIGA_MATRIX_ID").unwrap_or_else(|_| "matrix-acp".to_owned());
    let (source, removable) = match id.as_str() {
        "agy" | "pi" => (HarnessIntegrationSource::BuiltinPlugin, false),
        "matrix-acp" => (HarnessIntegrationSource::DeclarativeAcp, true),
        _ => return Err("expected agy, pi or matrix-acp"),
    };
    let item = adapter
        .update_harness_config(HarnessConfigUpdateParams {
            harness_id: id.clone(),
            enabled: true,
            custom_program: Some(program.clone()),
            default_permission_mode: None,
            display_name: None,
            custom_args: Some(args.clone()),
            source: Some(source),
        })
        .await
        .map_err(|err| {
            println!("config error={err:?}");
            "configuration rejected"
        })?;
    if item.source != Some(source)
        || item.removable != removable
        || !item.enabled
        || item.custom_program.as_ref() != Some(&program)
        || item.custom_args != args
        || item.capabilities.driver_track != DriverTrackWire::StandardAcp
    {
        return Err("unexpected configuration");
    }
    println!("config source={source:?} removable={removable} track=standard_acp");
    let ws = tmp.sub("workspace");
    std::fs::create_dir_all(&ws).map_err(|_| "cannot isolate workspace")?;
    direct_probe(adapter.process_registry(), login, &path, &args, &ws, false).await?;
    lifecycle(
        audit,
        adapter,
        HarnessLaunchSpec {
            harness_id: id,
            workspace_path: ws.to_string_lossy().into_owned(),
            root_session_id: Some(ROOT.to_owned()),
        },
    )
    .await
}

#[tokio::test]
#[ignore = "ACP-107 真实独立节点缓存，无提示"]
async fn real_capability_cache_matrix() -> Check {
    let id = std::env::var("AURIGA_MATRIX_ID").map_err(|_| "missing driver")?;
    let isolated_codex = id == "codex" && !enabled("AURIGA_MATRIX_TEST_LOGIN");
    let tmp = if isolated_codex {
        TempTestDir::new_private("cache-matrix")
    } else {
        TempTestDir::new("cache-matrix")
    };
    let login = if isolated_codex {
        isolated_login(&tmp, true)
    } else {
        test_login(&tmp)
    };
    let build = |name: &str| -> Check<HostHarnessAdapter> {
        let config = HarnessRegistryConfig::from_env().map_err(|_| "catalog")?;
        HostHarnessAdapter::with_env_and_timeout(
            ManagedProcessRegistry::new(),
            config,
            login.clone(),
            RPC_TIMEOUT,
        )
        .map_err(|_| "adapter")?
        .with_data_dir(&tmp.sub(name))
        .map_err(|_| "data")
    };
    let a = build("one")?;
    let b = build("two")?;
    let audit = Audit::default();
    audit.attach(a.process_registry());
    audit.attach(b.process_registry());
    match id.as_str() {
        "codex" => audit.codex(),
        "pi" => audit.begin(entry()?.1.into_iter().map(Into::into).collect(), false),
        _ => return Err("unsupported driver"),
    }
    audit.bind_environment(login);
    let result = async {
        for (index, node) in [&a, &b].into_iter().enumerate() {
            node.set_acp_capability_probe_failure_cooldown(Duration::ZERO);
            let refresh = || node.refresh_one_for_acceptance(&id);
            tokio::try_join!(refresh(), refresh(), refresh(), refresh()).map_err(|_| "refresh")?;
            refresh().await.map_err(|_| "cache hit")?;
            let caps = node.capabilities(&id).await;
            if (id == "pi" && !caps.supports_native_resume)
                || (id == "codex" && caps.models.is_empty())
            {
                return Err("missing negotiated capabilities");
            }
            if !audit.cache_checkpoint(index + 1) {
                return Err("cache mismatch");
            }
        }
        a.refresh_one_for_acceptance(&id)
            .await
            .map_err(|_| "first cache lost")?;
        audit
            .cache_checkpoint(2)
            .then_some(())
            .ok_or("cross-node invalidation")
    }
    .await;
    a.shutdown().await;
    b.shutdown().await;
    result
}

#[tokio::test]
#[ignore = "ACP-107 授权实机共享守护，包含计费推理"]
async fn real_codex_shared_cancel() -> Check {
    if !enabled("AURIGA_MATRIX_TURNS") || !enabled("AURIGA_MATRIX_TEST_LOGIN") {
        return Err("explicit real turns and login required");
    }
    let tmp = TempTestDir::new("codex-siblings");
    let registry = ManagedProcessRegistry::new();
    let adapter = HostHarnessAdapter::with_env_and_timeout(
        Arc::clone(&registry),
        HarnessRegistryConfig::new(),
        test_login(&tmp),
        RPC_TIMEOUT,
    )
    .map_err(|_| "driver catalog")?
    .with_data_dir(&tmp.sub("data"))
    .expect("valid config");
    let spec = |name: &str| -> Check<HarnessLaunchSpec> {
        let path = tmp.sub(name);
        std::fs::create_dir_all(&path).map_err(|_| "workspace")?;
        Ok(HarnessLaunchSpec {
            harness_id: "codex".into(),
            workspace_path: path.to_string_lossy().into_owned(),
            root_session_id: Some(name.into()),
        })
    };
    let audit = Audit::default();
    audit.attach(&registry);
    audit.codex();
    audit.bind_environment(test_login(&tmp));
    let outcome = async {
        let mut a = adapter
            .start_session(spec("matrix-a")?)
            .await
            .map_err(|_| "start A")?;
        let mut b = adapter
            .start_session(spec("matrix-b")?)
            .await
            .map_err(|_| "start B")?;
        let a_id = decode_codex_native_id(a.native_session_id.as_deref().ok_or("missing A")?);
        let b_id = decode_codex_native_id(b.native_session_id.as_deref().ok_or("missing B")?);
        audit.bind_siblings(a_id, b_id);
        let before = managed(&registry)?;
        let signal = tokio::sync::Notify::new();
        let cancel = observe_turn(&mut a, Turn::Cancel, Some((&signal, &audit)));
        let sibling = async {
            signal.notified().await;
            turn(&mut b, Turn::First).await?;
            if audit.shared_step() != Some(3) {
                return Err("sibling completed before interrupt");
            }
            Ok(())
        };
        tokio::try_join!(cancel, sibling)?;
        a.handle.shutdown().await.map_err(|_| "close A")?;
        drop(a);
        turn(&mut b, Turn::Continue).await?;
        let after = managed(&registry)?;
        if !before.iter().any(|pid| after.contains(pid)) {
            return Err("no shared process survived");
        }
        b.handle.shutdown().await.map_err(|_| "close B")?;
        Ok(after)
    }
    .await;
    adapter.shutdown().await;
    let wire = audit.finish(true);
    println!("wire={wire}");
    exited(&registry, outcome)?;
    wire.then_some(()).ok_or("shared timeline mismatch")
}

async fn native_turns(audit: &Audit, tmp: &TempTestDir, adapter: &HostHarnessAdapter) -> Check {
    let ws = tmp.sub("workspace");
    std::fs::create_dir_all(&ws).map_err(|_| "cannot isolate workspace")?;
    let spec = HarnessLaunchSpec {
        harness_id: "codex".into(),
        workspace_path: ws.to_string_lossy().into_owned(),
        root_session_id: Some(ROOT.to_owned()),
    };
    let mut first = adapter
        .start_session(spec.clone())
        .await
        .map_err(|_| "native start")?;
    let id = first.native_session_id.clone().filter(|id| !id.is_empty());
    if let Some(id) = &id {
        audit.bind_session(decode_codex_native_id(id));
    }
    let result = async {
        turn(&mut first, Turn::First).await?;
        turn(&mut first, Turn::Continue).await
    }
    .await;
    let shut = first.handle.shutdown().await;
    drop(first);
    result?;
    shut.map_err(|_| "native close")?;
    let id = id.ok_or("missing native id")?;
    audit.expect_restore();
    let mut restored = adapter
        .resume_session(spec, id.clone())
        .await
        .map_err(|_| "native resume")?;
    let result = if restored.native_session_id.as_ref() == Some(&id) {
        println!("restore same_id=true");
        turn(&mut restored, Turn::Continue).await
    } else {
        Err("native id changed")
    };
    restored
        .handle
        .shutdown()
        .await
        .map_err(|_| "native restored close")?;
    result
}

#[tokio::test]
#[ignore = "ACP-107 原生实机多轮，需授权登录和计费回合"]
async fn real_codex_resume_matrix() -> Check {
    if !enabled("AURIGA_MATRIX_TURNS") || !enabled("AURIGA_MATRIX_TEST_LOGIN") {
        return Err("explicit real turns and login required");
    }
    run_matrix(true).await
}

#[tokio::test]
#[ignore = "ACPMAT-001/002 需要独立实机环境和显式入口，见实机指南"]
async fn real_acp_matrix() -> Check {
    run_matrix(false).await
}

async fn run_matrix(native: bool) -> Check {
    let tmp = TempTestDir::new("acp-matrix");
    let login = test_login(&tmp);
    let blobs = tmp.sub("blobs");
    let store = TranscriptStore::open(
        tmp.sub("transcript.db"),
        &blobs,
        TranscriptStoreConfig::default(),
    )
    .map_err(|_| "test transcript store")?;
    let png = base64::engine::general_purpose::STANDARD
        .decode(PNG)
        .expect("test PNG");
    store
        .stage_ephemeral_blob(IMAGE, "matrix", "image/png", &png, i64::MAX / 2)
        .map_err(|_| "stage test image")?;
    store
        .claim_for_session(&[IMAGE.to_owned()], ROOT, "matrix", 1000)
        .map_err(|_| "claim test image")?;
    let registry = ManagedProcessRegistry::new();
    let adapter = HostHarnessAdapter::with_env_and_timeout(
        Arc::clone(&registry),
        HarnessRegistryConfig::new(),
        login.clone(),
        RPC_TIMEOUT,
    )
    .map_err(|_| "driver catalog")?
    .with_data_dir(&tmp.sub("data"))
    .expect("valid config")
    .with_blobs_dir(blobs)
    .with_transcript_store(Arc::new(store));
    let audit = Audit::default();
    let enabled_audit = native || enabled("AURIGA_MATRIX_AUDIT");
    if enabled_audit {
        audit.attach(&registry);
        let args = if native {
            None
        } else {
            Some(entry()?.1.into_iter().map(Into::into).collect())
        };
        let mode = if native {
            None
        } else {
            std::env::var("AURIGA_MATRIX_MODE").ok()
        };
        audit.begin_lifecycle(args, mode);
        audit.bind_environment(login.clone());
    }
    let result = if native {
        native_turns(&audit, &tmp, &adapter).await
    } else {
        probe(&audit, &tmp, &adapter, &login).await
    };
    adapter.shutdown().await;
    if enabled_audit {
        let passed = audit.finish(true);
        println!("wire={passed}");
        if result.is_ok() && !passed {
            return Err("real lifecycle wire mismatch");
        }
    }
    if live_os_process_ids()
        .map_err(|_| "process enumeration failed")?
        .iter()
        .any(|&pid| registry.is_pid_managed(pid))
    {
        return Err("managed process still running");
    }
    result
}

#[test]
fn empty_codex_cache_home_is_private_and_scoped_to_its_fixture() {
    let tmp = TempTestDir::new_private("codex-cache-home");
    let home = tmp.sub("CODEX_HOME");
    let other = isolated_login(&tmp, false);
    assert!(!other.as_env_map().contains_key("CODEX_HOME"));
    assert!(!home.exists());
    let snapshot = isolated_login(&tmp, true);
    assert!(
        snapshot
            .as_env_map()
            .get("CODEX_HOME")
            .is_some_and(|value| Path::new(value) == home)
    );
    assert_eq!(std::fs::read_dir(home).expect("empty profile").count(), 0);
}

#[test]
fn reply_keeps_message_boundaries_and_replaces_snapshots() -> Check {
    use DeltaMergeMode::{Append, Replace};
    let mut reply = Reply::default();
    reply.update("a".into(), Append, Some("O"))?;
    reply.update("a".into(), Replace, Some("K"))?;
    assert!(
        Turn::First
            .check(reply.last_text(), false, "end_turn")
            .is_err()
    );
    reply.update("a".into(), Replace, Some("O"))?;
    reply.update("a".into(), Replace, Some("OK"))?;
    Turn::First.check(reply.last_text(), false, "end_turn")?;
    reply.update("a".into(), Replace, Some("O"))?;
    reply.update("b".into(), Append, Some("K"))?;
    assert!(
        Turn::First
            .check(reply.last_text(), false, "end_turn")
            .is_err()
    );
    reply.update("a".into(), Append, Some("K"))?;
    assert_eq!(reply.last_text(), "K");
    reply.update("b".into(), Replace, None)?;
    Turn::First.check(reply.last_text(), false, "end_turn")
}

#[test]
fn turn_evidence_requires_the_expected_terminal_and_output() {
    assert!(Turn::Cancel.check("1", true, "cancelled").is_ok());
    assert!(Turn::Cancel.check("1", true, "end_turn").is_err());
    assert!(Turn::Cancel.check("", false, "cancelled").is_err());
    assert!(Turn::Cancel.check("", true, "cancelled").is_err());
    assert!(Turn::First.check(" ", false, "end_turn").is_err());
    assert!(Turn::First.check("error", false, "end_turn").is_err());
    assert!(Turn::First.check("OK", false, "end_turn").is_ok());
    assert!(Turn::First.check("startup\nOK", false, "end_turn").is_ok());
    assert!(Turn::First.check("OK\nerror", false, "end_turn").is_err());
    assert!(Turn::Continue.check("ok", false, "cancelled").is_err());
    assert!(Turn::Continue.check("OK", false, "end_turn").is_err());
    assert!(Turn::Continue.check("READY", false, "end_turn").is_ok());
    assert!(Turn::Image.check("ok", false, "end_turn").is_err());
    assert!(Turn::Image.check("Blue", false, "end_turn").is_ok());
}

#[test]
fn preview_requires_the_root_reply() {
    let mut item = ExternalPreviewEntry {
        kind: TimelineItemKind::AssistantMessage,
        text: "startup".to_owned(),
        is_complete: true,
        subagent_session_id: None,
    };
    assert!(!first_reply(&item));
    item.text.push_str("\nOK");
    assert!(first_reply(&item));
    item.subagent_session_id = Some("child".to_owned());
    assert!(!first_reply(&item));
    item.subagent_session_id = None;
    item.kind = TimelineItemKind::UserPrompt;
    assert!(!first_reply(&item));
}

#[test]
fn unsupported_is_distinct_from_an_unexpected_failure() {
    let unsupported = Err::<(), _>(ContractErrorCategory::CapabilityUnsupported);
    assert_eq!(optional("list", false, unsupported), Ok(None));
    assert!(optional("list", true, unsupported).is_err());
    assert!(optional("list", false, Ok(())).is_err());
    assert!(
        optional::<()>(
            "list",
            false,
            Err(ContractErrorCategory::InternalUnavailable)
        )
        .is_err()
    );
    assert_eq!(optional("list", true, Ok(())), Ok(Some(())));
}
