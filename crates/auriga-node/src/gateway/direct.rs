use super::{
    access::{Access, Error, FORBIDDEN, INVALID, Node, Result, now, secret},
    http_api::bearer,
};
use crate::{
    domains::direct::open_spec,
    kernel::{
        approval::Pending,
        session::{Operation, SessionOwnerHook},
        store::{
            Workspace,
            direct::{Action, Receipt, RequestKey, TurnChange},
        },
        workspace,
    },
};
use auriga_plugin_spi::{
    PluginError, TurnInput, WorkspaceSecurityContext, WorkspaceTrustLevel, direct::Sink,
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

#[cfg(test)]
mod tests;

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

    fn sink(&self, id: String, epoch: i64) -> Sink {
        let domain = Arc::downgrade(&self.direct);
        let handle = tokio::runtime::Handle::current();
        let access = Arc::downgrade(&self.access);
        let timeout = self.policy.approval_timeout;
        Arc::new(move |event| {
            let Some(access) = access.upgrade() else {
                return;
            };
            let (domain, notice, idle_driver) = {
                let Ok(mut a) = access.lock() else { return };
                let (notice, driver) = match a.db.on_event(&id, epoch, event, now() + timeout) {
                    Ok(Some(TurnChange::Finished(notice, driver))) => (Some(notice), driver),
                    Ok(Some(TurnChange::BackgroundEnded(driver))) => (None, driver),
                    Ok(None) => return,
                    Err(err) => {
                        eprintln!("无法记录会话事件 {err}");
                        return;
                    }
                };
                let Some(domain) = domain.upgrade() else {
                    return;
                };
                let viewed = domain.session_service().runtime().viewed(&id);
                let idle = !viewed && !a.db.running(&id);
                (domain, notice, idle.then_some(driver))
            };
            let id = id.clone();
            handle.spawn_blocking(move || {
                let gate = domain.session_service().gate(&id);
                let Ok(_guard) = gate.lock() else { return };
                let idle = idle_driver.filter(|_| {
                    access.lock().is_ok_and(|a| {
                        !a.db.running(&id)
                            && a.db
                                .session(&id)
                                .is_ok_and(|s| s.is_some_and(|s| s.lease_epoch == epoch))
                    })
                });
                match notice {
                    Some(notice) if domain.owner_kind() == notice.owner_kind => {
                        domain.on_turn_finished(&notice, idle.as_ref());
                    }
                    None if let Some(driver) = idle => domain.release_if_unviewed(&id, &driver),
                    _ => {}
                }
            });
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

fn replay(a: &Access, key: &RequestKey) -> Result<Option<Receipt>> {
    let previous = a.db.receipt(key)?;
    match previous.as_ref().map(|r| r.outcome.as_str()) {
        Some("dispatching") => Err(CONFLICT),
        Some("undelivered") => Err(Error::Rejected(StatusCode::BAD_GATEWAY)),
        _ => Ok(previous),
    }
}

fn execute(node: &Node, token: &str, key: &RequestKey, cmd: Command) -> Result<Receipt> {
    let (device, pending) = {
        let a = node.lock()?;
        let grant = a.authenticate(token)?;
        if let Some(previous) = replay(&a, key)? {
            return Ok(previous);
        }
        let pending = match &cmd {
            Command::Approvals { approval_id, .. } => {
                Some(a.db.approval(approval_id).ok_or(CONFLICT)?)
            }
            _ => None,
        };
        (grant.device_id, pending)
    };
    let id = match &cmd {
        Command::Sessions {
            workspace_id,
            driver_id,
            native_ref,
        } => {
            let w = node.workspace(workspace_id)?;
            let driver = node.direct.probe(driver_id, &w).map_err(unavailable)?;
            let s = driver
                .draft(secret::<16>()?, &node.node_id, &w, native_ref.clone())
                .map_err(unavailable)?
                .ok_or(FORBIDDEN)?;
            let mut a = node.lock()?;
            a.authenticate(token)?;
            if let Some(receipt) = replay(&a, key)? {
                return Ok(receipt);
            }
            return Ok(a.db.accept(key, &s.session_id, 0, Action::Create(&s))?);
        }
        Command::Approvals { .. } => pending.as_ref().ok_or(CONFLICT)?.session_id.clone(),
        Command::Interrupt { session_id, .. }
        | Command::Steer { session_id, .. }
        | Command::Turns { session_id, .. }
        | Command::Close { session_id, .. } => session_id.clone(),
    };
    let gate = node.direct.session_service().gate(&id);
    let _guard = gate.lock().map_err(|_| CONFLICT)?;
    let session = {
        let a = node.lock()?;
        a.authenticate(token)?;
        if let Some(receipt) = replay(&a, key)? {
            return Ok(receipt);
        }
        a.db.session(&id)?.ok_or(FORBIDDEN)?
    };
    let dispatch = |epoch, plugin: &auriga_harness::GuardedPlugin, operation: Operation| {
        let runtime = plugin.direct().map_err(unavailable)?;
        let receipt = {
            let mut a = node.lock()?;
            a.authenticate(token)?;
            operation.accept(&mut a.db, key, &id, epoch, plugin)?
        };
        let result = operation.send(runtime, &id, || node.sink(id.clone(), receipt.lease_epoch));
        node.lock()?
            .db
            .delivered(key, result.as_ref().ok().map(|_| receipt.outcome.as_str()))?;
        result.map_err(unavailable)?;
        Ok(receipt)
    };
    if let Command::Interrupt { lease_epoch, .. } = &cmd {
        let plugin = node.lock()?.db.active_driver(&id, *lease_epoch)?;
        return dispatch(*lease_epoch, &plugin, Operation::Interrupt);
    }
    let w = node.workspace(&session.workspace_id)?;
    let driver = node
        .direct
        .probe(&session.driver_id, &w)
        .map_err(unavailable)?;
    let (epoch, operation) = match cmd {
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
            let config_patch = driver.config_patch(config).ok_or(INVALID)?;
            let input = TurnInput {
                turn_id: secret::<16>()?,
                idempotency_key: hex::encode(key.hash),
                text,
                skills,
                attachments,
                config_patch,
            };
            (
                lease_epoch,
                Operation::Start {
                    spec: open_spec(w, session.native_ref),
                    input,
                },
            )
        }
        Command::Close { lease_epoch, .. } => (lease_epoch, Operation::Close),
        Command::Steer {
            lease_epoch, text, ..
        } => {
            if text.trim().is_empty() {
                return Err(INVALID);
            }
            (lease_epoch, Operation::Steer(text))
        }
        Command::Approvals {
            decision,
            value,
            lease_epoch,
            ..
        } => {
            let pending = pending.ok_or(CONFLICT)?;
            let decision = pending.response(&decision, value, now());
            (
                lease_epoch,
                Operation::Respond {
                    pending,
                    decision,
                    device,
                },
            )
        }
        Command::Sessions { .. } | Command::Interrupt { .. } => unreachable!(),
    };
    dispatch(epoch, &driver.guarded, operation)
}

fn expire(node: &Node, p: Pending) -> Result<()> {
    let gate = node.direct.session_service().gate(&p.session_id);
    let _guard = match gate.try_lock() {
        Ok(guard) => guard,
        Err(std::sync::TryLockError::WouldBlock) => return Ok(()),
        Err(std::sync::TryLockError::Poisoned(_)) => return Err(CONFLICT),
    };
    let driver = {
        let mut a = node.lock()?;
        let driver = a.db.active_driver(&p.session_id, p.lease_epoch)?;
        a.db.timeout(&p)?;
        driver
    };
    p.deliver(
        driver.direct().map_err(unavailable)?,
        crate::kernel::approval::NativeDecision::Timeout,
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
    let gate = node.direct.session_service().gate(&id);
    let _guard = gate.lock().map_err(|_| CONFLICT)?;
    let (session, running) = {
        let a = node.lock()?;
        (a.db.session(&id)?.ok_or(FORBIDDEN)?, a.db.running(&id))
    };
    let w = node.workspace(&session.workspace_id)?;
    let driver = node
        .direct
        .probe(&session.driver_id, &w)
        .map_err(unavailable)?;
    let rt = node.direct.session_service().runtime();
    if rt.attach_viewer(&id) && !running && session.native_ref.is_some() {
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
    let gate = node.direct.session_service().gate(&id);
    let _guard = gate.lock().map_err(|_| CONFLICT)?;
    let release = {
        let a = node.lock()?;
        node.direct.session_service().runtime().detach_viewer(&id) && !a.db.running(&id)
    };
    if release {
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
