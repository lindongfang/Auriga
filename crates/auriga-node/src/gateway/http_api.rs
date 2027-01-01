use super::access::{DENIED, FORBIDDEN, INVALID, Node, Result};
use super::origin::single;
use crate::kernel::store::{Credentials, REFRESH_TTL_SECS, Workspace};
use crate::kernel::workspace::authorized_root;
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};

pub(super) fn bearer(headers: &HeaderMap) -> Result<String> {
    single(headers, "authorization")
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|v| !v.is_empty() && v.len() <= 512)
        .map(str::to_owned)
        .ok_or(DENIED)
}

pub(super) async fn identity(State(node): State<Node>) -> Json<Value> {
    Json(json!({ "node_id": &*node.node_id }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pair {
    code: String,
    device_name: String,
}

pub(super) async fn pair(
    State(node): State<Node>,
    headers: HeaderMap,
    Json(body): Json<Pair>,
) -> Result<Response> {
    let name = body.device_name.trim();
    if name.is_empty() || name.chars().count() > 32 || name.chars().any(char::is_control) {
        return Err(INVALID);
    }
    let issued = node
        .run(move |a| a.pair(&body.code, body.device_name.trim()))
        .await?;
    credentials(&node, issued, node.origins.cookie_mode(&headers))
}

fn credentials(node: &Node, issued: Credentials, cookie: bool) -> Result<Response> {
    let mut data = json!({
        "node_id": &*node.node_id,
        "device_id": issued.device_id,
        "access_token": issued.access_token,
        "expires_at": issued.expires_at
    });
    if !cookie {
        data["refresh_token"] = Value::String(issued.refresh_token);
        return Ok(Json(data).into_response());
    }
    let value = format!(
        "__Host-auriga-{}={}; Max-Age={REFRESH_TTL_SECS}; Path=/; HttpOnly; Secure; SameSite=Strict",
        node.node_id, issued.refresh_token
    );
    let mut response = Json(data).into_response();
    response.headers_mut().insert(
        header::SET_COOKIE,
        value.parse().map_err(anyhow::Error::from)?,
    );
    Ok(response)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Renewal {
    refresh_token: Option<String>,
}

pub(super) async fn refresh(
    State(node): State<Node>,
    headers: HeaderMap,
    Json(body): Json<Renewal>,
) -> Result<Response> {
    let cookie = node.origins.cookie_mode(&headers);
    let token = if cookie {
        if body.refresh_token.is_some() {
            return Err(DENIED);
        }
        let key = format!("__Host-auriga-{}=", node.node_id);
        single(&headers, "cookie")
            .ok_or(DENIED)?
            .split(';')
            .find_map(|pair| pair.trim().strip_prefix(&key))
            .ok_or(DENIED)?
            .to_owned()
    } else {
        body.refresh_token.ok_or(DENIED)?
    };
    let issued = node.run(move |a| a.refresh(&token)).await?;
    credentials(&node, issued, cookie)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TicketRequest {
    node_id: String,
}

pub(super) async fn ticket(
    State(node): State<Node>,
    headers: HeaderMap,
    Json(body): Json<TicketRequest>,
) -> Result<Json<Value>> {
    let token = bearer(&headers)?;
    if body.node_id != *node.node_id {
        return Err(FORBIDDEN);
    }
    let key = node.run(move |a| a.issue_ticket(&token)).await?;
    Ok(Json(json!({ "ticket": key })))
}

fn summary(root: Workspace) -> Value {
    json!({ "workspace_id": root.workspace_id, "name": root.name })
}

async fn authorized(node: &Node, headers: &HeaderMap) -> Result<Vec<Workspace>> {
    let token = bearer(headers)?;
    node.run(move |a| {
        a.authenticate(&token)?;
        Ok(a.db
            .workspaces()?
            .into_iter()
            .filter(|w| authorized_root(&w.root))
            .collect())
    })
    .await
}

pub(super) async fn snapshot(State(node): State<Node>, headers: HeaderMap) -> Result<Json<Value>> {
    let token = bearer(&headers)?;
    node.run(move |a| {
        a.authenticate(&token)?;
        let roots: Vec<_> =
            a.db.workspaces()?
                .into_iter()
                .filter(|w| authorized_root(&w.root))
                .collect();
        let allowed = roots.iter().map(|w| w.workspace_id.clone()).collect();
        let (sessions, approvals) = a.db.snapshot(&allowed, super::access::now())?;
        let roots: Vec<_> = roots.into_iter().map(summary).collect();
        Ok(Json(json!({
            "node_id":a.db.node_id(),
            "cursor":super::socket::cursor_json(&a.db.events().cursor()),
            "workspaces":roots,"sessions":sessions,"approvals":approvals
        })))
    })
    .await
}

pub(super) async fn workspaces(
    State(node): State<Node>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let list: Vec<_> = authorized(&node, &headers)
        .await?
        .into_iter()
        .map(summary)
        .collect();
    Ok(Json(json!({ "workspaces": list })))
}

pub(super) async fn workspace(
    State(node): State<Node>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>> {
    let root = authorized(&node, &headers)
        .await?
        .into_iter()
        .find(|root| root.workspace_id == id)
        .ok_or(FORBIDDEN)?;
    Ok(Json(summary(root)))
}
