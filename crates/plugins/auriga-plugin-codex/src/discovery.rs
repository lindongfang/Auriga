use auriga_platform::fs_guard::is_same_or_within_root;
use auriga_plugin_spi::direct::{Catalog, HistoryEntry};
use auriga_plugin_spi::{NativeSessionSummary, OpenSessionSpec, WorkspaceSecurityContext};
use serde_json::{Value, json};

use crate::rpc::{Client, Result, failed};

fn pages(
    client: &mut Client,
    method: &str,
    mut params: Value,
    mut visit: impl FnMut(&Value),
) -> Result<()> {
    loop {
        let page = client.call(method, params.clone())?;
        for item in page["data"]
            .as_array()
            .ok_or_else(|| failed("missing page data"))?
        {
            visit(item);
        }
        let Some(cursor) = page["nextCursor"].as_str() else {
            return Ok(());
        };
        if cursor.is_empty() || params["cursor"] == cursor {
            return Err(failed("non-advancing daemon cursor"));
        }
        params["cursor"] = cursor.into();
    }
}

fn eligible(workspace: &WorkspaceSecurityContext, cwd: &str) -> bool {
    workspace
        .allowed_cwd_roots
        .iter()
        .any(|root| is_same_or_within_root(cwd, root) && is_same_or_within_root(root, cwd))
}

pub fn catalog(workspace: &WorkspaceSecurityContext) -> Result<Catalog> {
    let mut client = Client::connect()?;
    let mut catalog = Catalog::default();
    pages(&mut client, "model/list", json!({}), |row| {
        if let Some(name) = row["model"].as_str() {
            catalog.models.push(name.to_owned());
        }
    })?;
    pages(
        &mut client,
        "skills/list",
        json!({"cwds":[workspace.canonical_cli_root]}),
        |row| {
            if !row["cwd"]
                .as_str()
                .is_some_and(|cwd| eligible(workspace, cwd))
            {
                return;
            }
            for skill in row["skills"].as_array().into_iter().flatten() {
                if skill["enabled"] == true
                    && let Some(name) = skill["name"].as_str()
                {
                    catalog.skills.push(name.to_owned());
                }
            }
        },
    )?;
    catalog.skills.sort();
    catalog.skills.dedup();
    Ok(catalog)
}

pub fn sessions(workspace: &WorkspaceSecurityContext) -> Result<Vec<NativeSessionSummary>> {
    let mut client = Client::connect()?;
    let mut sessions = Vec::new();
    pages(
        &mut client,
        "thread/list",
        json!({"cwd":workspace.allowed_cwd_roots,"sourceKinds":["cli","vscode","appServer","exec"]}),
        |row| {
            if let (Some(cwd), Some(id)) = (row["cwd"].as_str(), row["id"].as_str())
                && eligible(workspace, cwd)
            {
                let title = row["name"]
                    .as_str()
                    .or_else(|| row["preview"].as_str())
                    .unwrap_or(id);
                sessions.push(NativeSessionSummary {
                    native_ref: id.to_owned(),
                    normalized_cwd: cwd.to_owned(),
                    title: title.chars().take(120).collect(),
                });
            }
        },
    )?;
    Ok(sessions)
}

pub fn validate(
    thread: &Value,
    workspace: &WorkspaceSecurityContext,
    expected: Option<&str>,
) -> Result<String> {
    let id = thread["id"]
        .as_str()
        .filter(|id| !id.is_empty() && expected.is_none_or(|e| *id == e));
    if let Some(id) = id
        && thread["cwd"]
            .as_str()
            .is_some_and(|cwd| eligible(workspace, cwd))
    {
        Ok(id.to_owned())
    } else {
        Err(failed("原生会话不属于授权工作区"))
    }
}

pub fn check_ref(client: &mut Client, spec: &OpenSessionSpec, id: &str) -> Result<()> {
    let response = client.call("thread/read", json!({"threadId":id,"includeTurns":false}))?;
    validate(&response["thread"], &spec.workspace, Some(id))?;
    Ok(())
}

pub fn history(spec: &OpenSessionSpec) -> Result<Vec<HistoryEntry>> {
    let Some(id) = spec.native_session_ref.as_deref() else {
        return Ok(Vec::new());
    };
    let mut client = Client::connect()?;
    check_ref(&mut client, spec, id)?;
    let mut entries = Vec::new();
    pages(
        &mut client,
        "thread/items/list",
        json!({"threadId":id,"sortDirection":"asc","deferImages":true,"limit":50}),
        |row| {
            if let Some(entry) = entry(&row["item"]) {
                entries.push(entry)
            }
        },
    )?;
    Ok(entries)
}

fn entry(item: &Value) -> Option<HistoryEntry> {
    let (role, text) = match item["type"].as_str()? {
        "userMessage" => (
            "user",
            item["content"]
                .as_array()?
                .iter()
                .filter_map(|input| {
                    input["text"]
                        .as_str()
                        .or_else(|| input["path"].as_str())
                        .or_else(|| input["name"].as_str())
                })
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        "agentMessage" => ("assistant", item["text"].as_str()?.to_owned()),
        "reasoning" => (
            "reasoning",
            item["summary"]
                .as_array()?
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        "commandExecution" => (
            "tool",
            format!(
                "{}\n{}",
                item["command"].as_str()?,
                item["aggregatedOutput"].as_str().unwrap_or_default()
            ),
        ),
        "plan" => ("plan", item["text"].as_str()?.to_owned()),
        _ => ("tool", item.to_string()),
    };
    (!text.is_empty()).then(|| HistoryEntry {
        role: role.into(),
        text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use auriga_plugin_spi::WorkspaceTrustLevel;

    #[test]
    fn reject_foreign_cwd_and_substituted_thread() {
        let root = r"D:\test\one".to_owned();
        let workspace = WorkspaceSecurityContext {
            workspace_id: "w".into(),
            canonical_cli_root: root.clone(),
            allowed_cwd_roots: vec![root],
            trust_level: WorkspaceTrustLevel::Trusted,
            worktree_id: None,
        };
        let mut thread = json!({"id":"ok","cwd":"d:/test/one"});
        assert_eq!(validate(&thread, &workspace, Some("ok")).unwrap(), "ok");
        assert!(validate(&thread, &workspace, Some("other")).is_err());
        for path in ["D:/test/one-2", "D:/test/one/../other", "D:/test/one/sub"] {
            thread["cwd"] = path.into();
            assert!(validate(&thread, &workspace, Some("ok")).is_err());
        }
    }
}
