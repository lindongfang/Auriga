use super::{
    access::{Access, Error, FORBIDDEN, INVALID, Node, Result, now, secret},
    http_api::bearer,
};
use crate::{
    domains::direct::{Driver, open_spec},
    kernel::{
        store::{
            Workspace,
            direct::{Action, Pending, Receipt, RequestKey, Session},
        },
        workspace,
    },
};
use auriga_plugin_spi::{
    ConfigFieldPatch, PluginError, TurnInput, WorkspaceSecurityContext, WorkspaceTrustLevel,
    direct::{DriverEvent, Finish, Sink},
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, OriginalUri, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    sync::{Arc, MutexGuard},
    time::Duration,
};

pub(super) fn routes() -> Router<Node> {
    let mut router = Router::new();
    for path in ["drivers", "catalog", "history", "diff", "files"] {
        router = router.route(&format!("/api/v1/{path}"), get(read));
    }
    for path in [
        "sessions",
        "turns",
        "interrupt",
        "steer",
        "close",
        "approvals",
    ] {
        router = router.route(
            &format!("/api/v1/{path}"),
            post(command).layer(DefaultBodyLimit::max(256 * 1024)),
        );
    }
    router
}

const CONFLICT: Error = Error::Rejected(StatusCode::CONFLICT);

fn unavailable(_err: PluginError) -> Error {
    Error::Rejected(StatusCode::BAD_GATEWAY)
}

fn context(w: Workspace, trusted: bool) -> Result<WorkspaceSecurityContext> {
    let root = w.root.to_str().ok_or(FORBIDDEN)?.to_string();
    Ok(WorkspaceSecurityContext {
        workspace_id: w.workspace_id,
        canonical_cli_root: root.clone(),
        allowed_cwd_roots: vec![root],
        trust_level: if trusted {
            WorkspaceTrustLevel::Trusted
        } else {
            WorkspaceTrustLevel::Untrusted
        },
        worktree_id: None,
    })
}

impl Node {
    fn lock(&self) -> Result<MutexGuard<'_, Access>> {
        self.access
            .lock()
            .map_err(|_| Error::Rejected(StatusCode::SERVICE_UNAVAILABLE))
    }

    fn registered(&self, id: &str) -> Result<Workspace> {
        self.lock()?
            .db
            .workspaces()?
            .into_iter()
            .find(|w| w.workspace_id == id)
            .ok_or(FORBIDDEN)
    }

    fn workspace(&self, id: &str) -> Result<WorkspaceSecurityContext> {
        let w = self.registered(id)?;
        if !workspace::authorized_root(&w.root) {
            return Err(FORBIDDEN);
        }
        let trusted = self.policy.trusted.contains(&w.root);
        context(w, trusted)
    }

    fn gate(&self, id: &str) -> Result<Arc<std::sync::Mutex<()>>> {
        Ok(Self::gate_in(&mut *self.lock()?, id))
    }

    fn gate_in(a: &mut Access, id: &str) -> Arc<std::sync::Mutex<()>> {
        a.gates.retain(|_, v| v.strong_count() > 0);
        if let Some(gate) = a.gates.get(id).and_then(|weak| weak.upgrade()) {
            return gate;
        }
        let gate = Arc::new(std::sync::Mutex::new(()));
        a.gates.insert(id.into(), Arc::downgrade(&gate));
        gate
    }

    fn sink(&self, id: String, epoch: i64) -> Sink {
        let domain = Arc::downgrade(&self.direct);
        let handle = tokio::runtime::Handle::current();
        let access = Arc::downgrade(&self.access);
        let timeout = self.policy.approval_timeout;
        Arc::new(move |event| {
            let Some(access) = access.upgrade() else {
                return;
            };
            if let Ok(mut a) = access.lock() {
                let finished = matches!(event, DriverEvent::Finished(_));
                if let Err(err) = a.db.on_event(&id, epoch, event, now() + timeout) {
                    eprintln!("无法记录会话事件 {err}");
                } else if finished
                    && a.active.get(&id).is_some_and(|(n, _)| *n == epoch)
                    && let Some((_, plugin)) = a.active.remove(&id)
                {
                    let gate = Self::gate_in(&mut a, &id);
                    let id = id.clone();
                    let domain = domain.clone();
                    let access = access.clone();
                    handle.spawn_blocking(move || {
                        let Ok(_guard) = gate.lock() else { return };
                        if let Some(domain) = domain.upgrade()
                            && !domain.session_service().runtime().viewed(&id)
                            && access.lock().is_ok_and(|a| !a.active.contains_key(&id))
                            && let Ok(driver) = plugin.direct()
                        {
                            let _ = driver.unobserve(&id);
                        }
                    });
                }
            }
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lookup {
    workspace_id: Option<String>,
    driver_id: Option<String>,
    session_id: Option<String>,
}

async fn read(
    State(node): State<Node>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Query(query): Query<Lookup>,
) -> Result<Json<Value>> {
    let token = bearer(&headers)?;
    tokio::task::spawn_blocking(move || {
        node.lock()?.authenticate(&token)?;
        let value = read_blocking(&node, uri.path(), query)?;
        node.lock()?.authenticate(&token)?;
        Ok(Json(value))
    })
    .await
    .map_err(anyhow::Error::from)?
}

fn read_blocking(node: &Node, path: &str, query: Lookup) -> Result<Value> {
    if path == "/api/v1/history" {
        let id = query.session_id.ok_or(INVALID)?;
        let session = node.lock()?.db.session(&id)?.ok_or(FORBIDDEN)?;
        let registered = node.registered(&session.workspace_id)?;
        let w = if workspace::missing_root(&registered.root) {
            context(registered, false)?
        } else {
            node.workspace(&session.workspace_id)?
        };
        if session.native_ref.is_none() {
            return Ok(json!({"entries":[]}));
        }
        let driver = node
            .direct
            .probe(&session.driver_id, &w)
            .map_err(unavailable)?;
        let runtime = driver.guarded.direct().map_err(unavailable)?;
        let spec = open_spec(w, session.native_ref);
        let entries: Vec<_> = runtime
            .history(&spec)
            .map_err(unavailable)?
            .into_iter()
            .map(|e| json!({"role":e.role,"text":e.text}))
            .collect();
        return Ok(json!({"entries":entries}));
    }
    let w = node.workspace(query.workspace_id.as_deref().ok_or(INVALID)?)?;
    let root = std::path::Path::new(&w.canonical_cli_root);
    match path {
        "/api/v1/drivers" => {
            let drivers: Vec<_> = node
                .direct
                .session_service()
                .runtime()
                .list_manifests()
                .into_iter()
                .filter_map(|m| {
                    node.direct
                        .probe(m.driver_id.as_str(), &w)
                        .ok()
                        .map(|d| d.describe())
                })
                .collect();
            Ok(json!({"drivers":drivers}))
        }
        "/api/v1/catalog" => {
            let driver = node
                .direct
                .probe(query.driver_id.as_deref().ok_or(INVALID)?, &w)
                .map_err(unavailable)?;
            let catalog = driver
                .guarded
                .direct()
                .map_err(unavailable)?
                .catalog(&w)
                .map_err(unavailable)?;
            let sessions: Vec<_> = driver
                .guarded
                .list_native_sessions(&w)
                .map_err(unavailable)?
                .into_iter()
                .map(|s| json!({"native_ref":s.native_ref,"title":s.title}))
                .collect();
            Ok(json!({"models":catalog.models,"skills":catalog.skills,"native_sessions":sessions}))
        }
        "/api/v1/diff" => Ok(json!({"diff":workspace::diff(root).map_err(|_|INVALID)?})),
        "/api/v1/files" => Ok(json!({"files":workspace::files(root)?})),
        _ => Err(INVALID),
    }
}

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    Sessions {
        workspace_id: String,
        driver_id: String,
        native_ref: Option<String>,
    },
    Turns {
        session_id: String,
        lease_epoch: i64,
        text: String,
        #[serde(default)]
        skills: Vec<String>,
        #[serde(default)]
        attachments: Vec<String>,
        #[serde(default)]
        config: BTreeMap<String, Option<String>>,
    },
    Interrupt {
        session_id: String,
        lease_epoch: i64,
    },
    Steer {
        session_id: String,
        lease_epoch: i64,
        text: String,
    },
    Close {
        session_id: String,
        lease_epoch: i64,
    },
    Approvals {
        approval_id: String,
        lease_epoch: i64,
        decision: String,
        value: Option<String>,
    },
}

async fn command(
    State(node): State<Node>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Json(mut data): Json<Value>,
) -> Result<Json<Receipt>> {
    let token = bearer(&headers)?;
    let body = data.as_object_mut().ok_or(INVALID)?;
    let key = body.remove("idempotency_key").ok_or(INVALID)?;
    let key = key
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= 256)
        .ok_or(INVALID)?;
    let operation = uri.path().strip_prefix("/api/v1/").ok_or(INVALID)?;
    body.insert("operation".into(), json!(operation));
    let fingerprint = Sha256::digest(data.to_string().as_bytes()).into();
    let hash = Sha256::digest(key.as_bytes()).into();
    let command = serde_json::from_value(data).map_err(|_| INVALID)?;
    tokio::task::spawn_blocking(move || {
        execute(&node, &token, &RequestKey { hash, fingerprint }, command).map(Json)
    })
    .await
    .map_err(anyhow::Error::from)?
}

fn draft(
    node: &Node,
    w: &WorkspaceSecurityContext,
    driver: &Driver,
    native: Option<String>,
) -> Result<Session> {
    if let Some(id) = &native
        && !driver
            .guarded
            .list_native_sessions(w)
            .map_err(unavailable)?
            .iter()
            .any(|s| s.native_ref == *id)
    {
        return Err(FORBIDDEN);
    }
    let id = secret::<16>()?;
    Ok(Session {
        session_id: id.clone(),
        node_id: node.node_id.to_string(),
        owner_kind: "direct".into(),
        owner_id: id,
        workspace_id: w.workspace_id.clone(),
        driver_id: driver.caps.driver_id.as_str().into(),
        native_ref: native,
        lease_epoch: 0,
        state: "idle".into(),
        input_tokens: 0,
        output_tokens: 0,
        capabilities: driver.describe(),
    })
}

fn execute(node: &Node, token: &str, key: &RequestKey, cmd: Command) -> Result<Receipt> {
    let device = {
        let a = node.lock()?;
        let grant = a.authenticate(token)?;
        if let Some(previous) = a.db.receipt(key)? {
            return match previous.outcome.as_str() {
                "dispatching" => Err(CONFLICT),
                "undelivered" => Err(Error::Rejected(StatusCode::BAD_GATEWAY)),
                _ => Ok(previous),
            };
        }
        grant.device_id
    };
    let mut pending = None;
    let id = match &cmd {
        Command::Sessions {
            workspace_id,
            driver_id,
            native_ref,
        } => {
            let w = node.workspace(workspace_id)?;
            let driver = node.direct.probe(driver_id, &w).map_err(unavailable)?;
            let s = draft(node, &w, &driver, native_ref.clone())?;
            let mut a = node.lock()?;
            a.authenticate(token)?;
            if let Some(receipt) = a.db.receipt(key)? {
                return Ok(receipt);
            }
            return Ok(a.db.accept(key, &s.session_id, 0, Action::Create(&s))?);
        }
        Command::Approvals { approval_id, .. } => {
            let p = node.lock()?.db.approval(approval_id).ok_or(CONFLICT)?;
            let id = p.session_id.clone();
            pending = Some(p);
            id
        }
        Command::Interrupt { session_id, .. }
        | Command::Steer { session_id, .. }
        | Command::Turns { session_id, .. }
        | Command::Close { session_id, .. } => session_id.clone(),
    };
    let gate = node.gate(&id)?;
    let _guard = gate.lock().map_err(|_| CONFLICT)?;
    let session = node.lock()?.db.session(&id)?.ok_or(FORBIDDEN)?;
    let accept = |epoch, action| {
        let mut a = node.lock()?;
        a.authenticate(token)?;
        if a.db.receipt(key)?.is_some() {
            return Err(CONFLICT);
        }
        Ok(a.db.accept(key, &id, epoch, action)?)
    };
    let dispatch = |receipt: Receipt, result: std::result::Result<(), PluginError>| {
        node.lock()?
            .db
            .delivered(key, result.as_ref().ok().map(|_| receipt.outcome.as_str()))?;
        result.map_err(unavailable)?;
        Ok(receipt)
    };
    // A running command must remain cancellable even after its directory disappears.
    if let Command::Interrupt { lease_epoch, .. } = &cmd {
        let (epoch, plugin) = node.lock()?.active.get(&id).cloned().ok_or(CONFLICT)?;
        if epoch != *lease_epoch {
            return Err(CONFLICT);
        }
        let runtime = plugin.direct().map_err(unavailable)?;
        let receipt = accept(epoch, Action::Interrupt)?;
        return dispatch(receipt, runtime.interrupt(&id));
    }
    let w = node.workspace(&session.workspace_id)?;
    let driver = node
        .direct
        .probe(&session.driver_id, &w)
        .map_err(unavailable)?;
    let runtime = driver.guarded.direct().map_err(unavailable)?;
    let (receipt, result) = match cmd {
        Command::Turns {
            lease_epoch,
            text,
            skills,
            attachments,
            config,
            ..
        } => {
            if (text.trim().is_empty() && !config.contains_key("action"))
                || text.contains('\0')
                || skills.len() > 16
                || attachments.len() > 32
                || skills.iter().any(|name| {
                    name.is_empty()
                        || name.len() > 128
                        || name.chars().any(|c| c.is_whitespace() || c.is_control())
                })
            {
                return Err(INVALID);
            }
            for path in &attachments {
                workspace::checked_file(w.canonical_cli_root.as_ref(), path)
                    .map_err(|_| FORBIDDEN)?;
            }
            let schema = driver.describe();
            let mut config_patch = BTreeMap::new();
            for (k, v) in config {
                let allowed = if k == "action" {
                    schema["actions"]
                        .as_array()
                        .is_some_and(|list| list.contains(&json!(v)))
                } else {
                    schema["config_keys"]
                        .as_array()
                        .is_some_and(|list| list.contains(&json!(k)))
                };
                if !allowed
                    || v.as_ref()
                        .is_some_and(|v| v.len() > 256 || v.chars().any(char::is_control))
                {
                    return Err(INVALID);
                }
                config_patch.insert(k, v.map_or(ConfigFieldPatch::Clear, ConfigFieldPatch::Set));
            }
            auriga_harness::GuardedPlugin::validate_config_patch(&driver.caps, &config_patch)
                .map_err(|_| INVALID)?;
            let input = TurnInput {
                turn_id: secret::<16>()?,
                idempotency_key: hex::encode(key.hash),
                text,
                skills,
                attachments,
                config_patch,
            };
            let receipt = accept(lease_epoch, Action::Start(&input.turn_id))?;
            node.lock()?
                .active
                .insert(id.clone(), (receipt.lease_epoch, driver.guarded.clone()));
            let sink = node.sink(id.clone(), receipt.lease_epoch);
            let spec = open_spec(w, session.native_ref);
            let result = runtime.start(&id, spec, input, sink.clone());
            if result.is_err() {
                sink(DriverEvent::Finished(Finish::Failed(
                    "无法启动回合，请检查本机驱动和模型配置".into(),
                )))
            }
            (receipt, result)
        }
        Command::Close { lease_epoch, .. } => {
            let receipt = accept(lease_epoch, Action::Close)?;
            (receipt, runtime.close(&id))
        }
        Command::Steer {
            lease_epoch, text, ..
        } => {
            if text.trim().is_empty() {
                return Err(INVALID);
            }
            let receipt = accept(lease_epoch, Action::Steer)?;
            (receipt, runtime.steer(&id, &text))
        }
        Command::Approvals {
            decision,
            value,
            lease_epoch,
            ..
        } => {
            let p = pending.as_ref().ok_or(CONFLICT)?;
            let (outcome, response) = p.response(&decision, value, now());
            let receipt = accept(lease_epoch, Action::Decide(p, outcome, &device))?;
            (receipt, runtime.respond(&id, &p.request_id, response))
        }
        Command::Sessions { .. } | Command::Interrupt { .. } => unreachable!(),
    };
    dispatch(receipt, result)
}

fn expire(node: &Node, p: Pending) -> Result<()> {
    let driver = {
        let mut a = node.lock()?;
        let (epoch, driver) = a.active.get(&p.session_id).cloned().ok_or(CONFLICT)?;
        if epoch != p.lease_epoch {
            return Err(CONFLICT);
        }
        a.db.timeout(&p)?;
        driver
    };
    let runtime = driver.direct().map_err(unavailable)?;
    runtime
        .respond(
            &p.session_id,
            &p.request_id,
            auriga_plugin_spi::direct::Reply::Deny,
        )
        .map_err(unavailable)
}

pub(super) fn schedule_expiry(node: Node) {
    tokio::spawn(async move {
        let mut ticks = tokio::time::interval(Duration::from_millis(250));
        loop {
            ticks.tick().await;
            let Ok(items) = node.run(|a| Ok(a.db.expired(now()))).await else {
                continue;
            };
            for p in items {
                let n = node.clone();
                tokio::task::spawn_blocking(move || {
                    if let Err(e) = expire(&n, p) {
                        eprintln!("超时交互无法投递 {e:?}");
                    }
                });
            }
        }
    });
}
type View = (String, auriga_harness::GuardedPlugin);

fn attach(node: &Node, id: String) -> Result<View> {
    let gate = node.gate(&id)?;
    let _guard = gate.lock().map_err(|_| CONFLICT)?;
    let session = node.lock()?.db.session(&id)?.ok_or(FORBIDDEN)?;
    let w = node.workspace(&session.workspace_id)?;
    let driver = node
        .direct
        .probe(&session.driver_id, &w)
        .map_err(unavailable)?;
    let rt = node.direct.session_service().runtime();
    if rt.attach_viewer(&id) && !session.busy() && session.native_ref.is_some() {
        let spec = open_spec(w, session.native_ref);
        let sink = node.sink(id.clone(), session.lease_epoch);
        if let Err(err) = driver
            .guarded
            .direct()
            .and_then(|plugin| plugin.observe(&id, &spec, sink))
        {
            rt.detach_viewer(&id);
            return Err(unavailable(err));
        }
    }
    Ok((id, driver.guarded))
}

fn detach(node: &Node, (id, plugin): View) -> Result<()> {
    let gate = node.gate(&id)?;
    let _guard = gate.lock().map_err(|_| CONFLICT)?;
    if node.direct.session_service().runtime().detach_viewer(&id)
        && !node.lock()?.active.contains_key(&id)
    {
        plugin
            .direct()
            .and_then(|runtime| runtime.unobserve(&id))
            .map_err(unavailable)?;
    }
    Ok(())
}

pub(super) fn viewer(node: Node) -> tokio::sync::watch::Sender<Option<String>> {
    let (tx, mut rx) = tokio::sync::watch::channel(None);
    tokio::spawn(async move {
        let mut current: Option<View> = None;
        loop {
            let closed = rx.changed().await.is_err();
            let selected = if closed {
                None
            } else {
                rx.borrow_and_update().clone()
            };
            if current.as_ref().map(|v| &v.0) != selected.as_ref() {
                let n = node.clone();
                current = tokio::task::spawn_blocking(move || {
                    if let Some(v) = current {
                        let _ = detach(&n, v);
                    }
                    selected.and_then(|id| attach(&n, id).ok())
                })
                .await
                .unwrap_or_default();
            }
            if closed {
                break;
            }
        }
    });
    tx
}
