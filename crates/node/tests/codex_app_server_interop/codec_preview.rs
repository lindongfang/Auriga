//! NDC-005/006 使用相同合成记录，分别从原始驱动和节点核对两层独立字节预算。

use super::{
    BTreeMap, CommandPayload, CommandResponse, HarnessLaunchSpec, HarnessPort, HeadlessHost,
    InProcessProtocolClient, TempTestDir, TimelineItemKind, Value, WAIT,
    build_isolated_host_config, expect_attachment_turn_finished, managed_pids_in,
    mock_codex_registry, support,
};
use auriga_protocol::{ExternalPreviewItem, ExternalSessionPreviewParams};
use serde_json::json;
use std::fs;

const LIMIT: usize = 160 * 1024;
const RAW: &str = "preview-中\"\\end";

fn entry(index: usize, text: String) -> ExternalPreviewItem {
    ExternalPreviewItem {
        kind: if index == 0 {
            TimelineItemKind::UserPrompt
        } else {
            TimelineItemKind::AssistantMessage
        },
        text,
        is_complete: true,
        subagent_session_id: None,
    }
}

fn exact_array(bytes: usize) -> Vec<ExternalPreviewItem> {
    let mut items = Vec::new();
    for i in 0..41 {
        let mut item = entry(i, "汉\"\\\n".repeat(240));
        let width = if i == 40 { bytes - 160_000 - 2 } else { 3999 };
        let pad = width - serde_json::to_vec(&item).unwrap().len();
        item.text.push_str(&"x".repeat(pad));
        assert!(item.text.len() <= 4096);
        items.push(item);
    }
    assert_eq!(serde_json::to_vec(&items).unwrap().len(), bytes);
    items
}

fn native_items(codex: bool, rows: &[ExternalPreviewItem]) -> Vec<Value> {
    rows.iter()
        .enumerate()
        .map(|(i, item)| {
            if !codex {
                json!(item.text)
            } else if i == 0 {
                json!({"type":"userMessage","id":"u","content":[{"type":"text","text":item.text}]})
            } else {
                json!({"type":"agentMessage","id":i.to_string(),"text":item.text})
            }
        })
        .collect()
}

fn history_host(tmp: &TempTestDir, codex: bool) -> (HeadlessHost, HarnessLaunchSpec) {
    let log = if codex {
        "AURIGA_MOCK_CODEX_STDIN_LOG"
    } else {
        "AURIGA_MOCK_ACP_STDIN_LOG"
    };
    let env = BTreeMap::from([
        (log.into(), tmp.sub("raw").to_string_lossy().into_owned()),
        (
            "AURIGA_MOCK_PREVIEW_ITEMS".into(),
            tmp.sub("items").to_string_lossy().into_owned(),
        ),
    ]);
    let registry = if codex {
        mock_codex_registry(env)
    } else {
        support::mock_harness_registry(env)
    };
    let (cfg, ws) = build_isolated_host_config(tmp, registry, WAIT, WAIT, None, WAIT);
    let spec = HarnessLaunchSpec {
        harness_id: if codex { "codex" } else { "mock" }.into(),
        workspace_path: ws.to_string_lossy().into_owned(),
        root_session_id: None,
    };
    (HeadlessHost::start(cfg).unwrap(), spec)
}

async fn check_preview(codex: bool) {
    let tmp = TempTestDir::new("ndc-preview");
    let (host, spec) = history_host(&tmp, codex);
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let id = if codex {
        format!("codex-thread:{RAW}")
    } else {
        RAW.to_owned()
    };
    let node_limit = LIMIT - serde_json::to_vec(&id).unwrap().len();
    let mut samples = vec![
        exact_array(LIMIT),
        exact_array(LIMIT + 1),
        exact_array(node_limit),
        exact_array(node_limit + 1),
        vec![entry(0, "中".repeat(2000))],
    ];
    for n in [270, 512, 513] {
        samples.push((0..n).map(|i| entry(i, i.to_string())).collect());
    }
    for rows in &samples {
        fs::write(
            tmp.sub("items"),
            serde_json::to_vec(&native_items(codex, rows)).unwrap(),
        )
        .unwrap();
        let preview = host
            .harness_adapter()
            .preview_external_session(spec.clone(), id.clone())
            .await
            .unwrap();
        let direct: Vec<_> = preview
            .items
            .into_iter()
            .map(|i| ExternalPreviewItem {
                kind: i.kind,
                text: i.text,
                is_complete: i.is_complete,
                subagent_session_id: i.subagent_session_id,
            })
            .collect();
        check_rows(rows, LIMIT, &direct, preview.truncated);
        let CommandResponse::ExternalSessionPreview(node) = client
            .send_command(CommandPayload::ExternalSessionPreview(
                ExternalSessionPreviewParams {
                    workspace_path: spec.workspace_path.clone(),
                    harness_id: spec.harness_id.clone(),
                    native_session_id: id.clone(),
                },
            ))
            .await
            .unwrap()
        else {
            panic!("expected external preview")
        };
        assert!(node.native_session_id == id, "unexpected preview id");
        check_rows(rows, node_limit, &node.items, node.truncated);
    }
    let CommandResponse::SessionList(list) = client
        .send_command(CommandPayload::SessionList(super::SessionListParams {
            include_archived: false,
        }))
        .await
        .unwrap()
    else {
        panic!("expected session list")
    };
    assert!(list.sessions.is_empty());
    host.shutdown().await;
    assert!(managed_pids_in(host.process_registry()).is_empty());
    let log = fs::read_to_string(tmp.sub("raw")).unwrap();
    let requests: Vec<Value> = log
        .lines()
        .map(|line| serde_json::from_str(line.split_once('\t').unwrap().1).unwrap())
        .collect();
    let op = if codex { "thread/read" } else { "session/load" };
    let count = requests
        .iter()
        .filter(|r| r["method"] == op)
        .inspect(|r| {
            if codex {
                assert!(r["params"]["threadId"] == RAW && r["params"]["includeTurns"] == true);
            } else {
                assert!(r["params"]["sessionId"] == RAW, "unexpected ACP session");
            }
        })
        .count();
    assert_eq!(count, samples.len() * 2);
    if codex {
        assert_eq!(
            requests
                .iter()
                .filter(|r| r["method"] == "initialize")
                .count(),
            1
        );
    }
    eprintln!("NDC preview codex={codex} reads={count} node_budget={node_limit}");
}

fn check_rows(
    rows: &[ExternalPreviewItem],
    limit: usize,
    actual: &[ExternalPreviewItem],
    truncated: bool,
) {
    if rows.len() == 1 {
        let suffix = "…[已截断]";
        assert!(truncated && actual.len() == 1 && actual[0].text.len() <= 4096);
        assert!(
            actual[0].text == format!("{}{suffix}", "中".repeat((4096 - suffix.len()) / 3)),
            "invalid character boundary"
        );
        return;
    }
    let bytes = serde_json::to_vec(rows).unwrap().len();
    let keep = (rows.len() - usize::from(bytes > limit)).min(512);
    assert_eq!(truncated, keep < rows.len(), "array={bytes} limit={limit}");
    assert_eq!(actual.len(), keep);
    assert!(actual == &rows[..keep], "preview content changed");
}

#[tokio::test]
async fn ndc_005_acp_preview_two_budgets() {
    check_preview(false).await;
}

#[tokio::test]
async fn ndc_006_codex_preview_two_budgets() {
    check_preview(true).await;
}

#[tokio::test]
async fn ndc_006_codex_history_filters_non_text_content_and_prefers_summary() {
    let tmp = TempTestDir::new("ndc-history");
    let (host, spec) = history_host(&tmp, true);
    let items = json!([
        {"type":"userMessage","id":"u","content":[{"type":"text","text":"first"},{"type":"text","text":""},
            {"type":"image","url":"private-data"},{"type":"unknown"},{"type":"localImage","path":"private-path"},
            {"type":"text","text":"last"}]},
        {"type":"userMessage","id":"empty","content":[{"type":"future"}]},
        {"type":"reasoning","id":"r","summary":["a","b"],"content":["private"]},
        {"type":"reasoning","id":"r2","summary":[],"content":["c"]},
        {"type":"future","id":"hidden"}
    ]);
    fs::write(tmp.sub("items"), serde_json::to_vec(&items).unwrap()).unwrap();
    let preview = host
        .harness_adapter()
        .preview_external_session(spec, format!("codex-thread:{RAW}"))
        .await
        .unwrap();
    assert!(!preview.truncated);
    assert!(preview.items.iter().map(|i| i.text.as_str()).eq([
        "first\n[图片附件]\n[图片附件]\nlast",
        "a\nb",
        "c"
    ]));
    host.shutdown().await;
}

#[tokio::test]
async fn ndc_006_observation_precedence_does_not_feed_next_turn() {
    let tmp = TempTestDir::new("ndc-observation");
    let home = tmp.sub("home");
    fs::create_dir_all(&home).unwrap();
    let config = home.join("config.toml");
    let initial = "sandbox_mode = \"workspace-write\"\n";
    fs::write(&config, initial).unwrap();
    let registry = mock_codex_registry(BTreeMap::from([
        ("AURIGA_MOCK_CODEX_MODE".into(), "codec_boundary".into()),
        ("CODEX_HOME".into(), home.to_string_lossy().into_owned()),
        (
            "AURIGA_MOCK_CODEX_STDIN_LOG".into(),
            tmp.sub("raw").to_string_lossy().into_owned(),
        ),
        (
            "AURIGA_MOCK_OBSERVED_SANDBOX_JSON".into(),
            tmp.sub("observation").to_string_lossy().into_owned(),
        ),
    ]));
    let (cfg, ws) = build_isolated_host_config(&tmp, registry, WAIT, WAIT, None, WAIT);
    let host = HeadlessHost::start(cfg).unwrap();
    let spec = HarnessLaunchSpec {
        harness_id: "codex".into(),
        workspace_path: ws.to_string_lossy().into_owned(),
        root_session_id: None,
    };
    let cases = [
        (json!("readOnly"), "read-only"),
        (json!({"type":"dangerFullAccess"}), "danger-full-access"),
        (json!({"mode":"read-only"}), "read-only"),
        (
            json!({"type":"readOnly","mode":"dangerFullAccess"}),
            "read-only",
        ),
        (json!({"type":3,"mode":"readOnly"}), "read-only"),
        (
            json!({"type":"unknown","mode":"dangerFullAccess"}),
            "workspace-write",
        ),
        (Value::Null, "workspace-write"),
    ];
    for (sandbox, expected) in &cases {
        fs::write(tmp.sub("observation"), serde_json::to_vec(sandbox).unwrap()).unwrap();
        let mut native = None;
        for _ in 0..2 {
            let mut opened = match native {
                None => host
                    .harness_adapter()
                    .start_session(spec.clone())
                    .await
                    .unwrap(),
                Some(id) => host
                    .harness_adapter()
                    .resume_session(spec.clone(), id)
                    .await
                    .unwrap(),
            };
            assert_eq!(opened.initial_permission_mode.as_deref(), Some(*expected));
            opened.handle.prompt("next", &[]).await.unwrap();
            expect_attachment_turn_finished(&mut opened, "end_turn").await;
            native = opened.native_session_id;
            opened.handle.shutdown().await.unwrap();
        }
    }
    host.shutdown().await;
    assert!(
        fs::read_to_string(config).unwrap() == initial,
        "local configuration changed"
    );
    let raw = fs::read_to_string(tmp.sub("raw")).unwrap();
    let mut turns = 0;
    let mut init = 0;
    for line in raw.lines() {
        let msg: Value = serde_json::from_str(line.split_once('\t').unwrap().1).unwrap();
        if msg["method"] == "initialize" {
            init += 1;
        }
        if msg["method"] == "turn/start" {
            turns += 1;
            assert_eq!(msg["params"].as_object().unwrap().len(), 2);
            assert!(
                msg["params"]["threadId"].is_string()
                    && msg["params"]["input"][0]["text"] == "next"
            );
        }
    }
    assert_eq!(turns, 2 * cases.len());
    assert_eq!(init, 1);
}
