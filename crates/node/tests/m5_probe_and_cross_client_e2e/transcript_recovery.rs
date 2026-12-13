//! TSREF-007：同一条记录从实际宿主进入客户端，再经过回退、重启与撤权。
use super::{
    AccessScope, ApprovalDecideParams, Arc, ClientFrame, ClientKind, CommandPayload,
    CommandResponse, DeviceApproveParams, DeviceRevokeParams, Duration,
    ExternalSessionPreviewParams, ExternalSessionsListParams, HarnessRegistryConfig, HeadlessHost,
    HeadlessHostConfig, HostPaths, InProcessProtocolClient, PROBE_TRIGGER_LAG,
    PROBE_TRIGGER_SUBAGENT_APPROVAL, PermissionDecisionInput, ProbeHarnessPort, RemoteEnableParams,
    RemotePeerRole, ServerFrame, SessionCreateParams, SessionHistoryPageParams, SessionListParams,
    SessionPromptParams, SigningKey, SocketAddr, StreamResumeCursor, SubscriptionCloseReason,
    SubscriptionTarget, TcpStream, TempTestDir, TlsStream, WebSocketStream,
    WorkspaceReadFileParams, WsEndpoint, connect_authenticated_ws, current_unix_secs,
    generate_p256_device_material, http_get_blob_with_auth, sign_device_es256_jws,
    wait_ws_turn_complete_and_collect_items, ws_recv_server_frame, ws_send_command,
    ws_send_command_collecting, ws_send_frame,
};
use auriga_node::test_support::ControlStore;
use auriga_protocol::{SessionCreatedResult, SessionRevertParams, TimelineGeneration};
use auriga_transcript_store::store::FailureStage;
use serde_json::json;
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
};

type Socket = WebSocketStream<TlsStream<TcpStream>>;
const DEVICE: &str = "tsref007-client";
const WAIT: Duration = Duration::from_secs(6);

struct Host {
    node: HeadlessHost,
    owner: InProcessProtocolClient,
    probe: Arc<ProbeHarnessPort>,
    workspace: String,
}
async fn start(tmp: &TempTestDir, tag: &str) -> Host {
    let paths = HostPaths::from_data_dir(tmp.sub("data"), tmp.sub("logs")).expect("paths");
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("config");
    cfg.keyvault_prefer_hardware = false;
    cfg.allow_linux_keyfile_fallback = true;
    cfg.keyvault_isolated_namespace = Some(format!("tsref007-{tag}-{}", std::process::id()));
    cfg.harness_registry = HarnessRegistryConfig::new();
    cfg.trusted_desktop_executables = Some(vec![]);
    let probe = Arc::new(ProbeHarnessPort::new());
    cfg.probe_harness = Some(probe.clone());
    let node = HeadlessHost::start(cfg).expect("isolated host");
    let owner = InProcessProtocolClient::connect_local_owner(&node).await;
    let workspace = tmp.sub("workspace");
    fs::create_dir_all(&workspace).expect("workspace");
    Host {
        node,
        owner,
        probe,
        workspace: workspace.to_string_lossy().into_owned(),
    }
}
async fn gateway(host: &mut Host) -> (SocketAddr, String) {
    let CommandResponse::RemoteEnable(status) = host
        .owner
        .send_command(CommandPayload::RemoteEnable(RemoteEnableParams::default()))
        .await
        .expect("enable")
    else {
        panic!("gateway")
    };
    (
        status.listen_addr.expect("listen").parse().expect("addr"),
        status.tls_spki_fingerprint.expect("pin"),
    )
}
async fn login(endpoint: &WsEndpoint<'_>, key: &SigningKey, nonce: &str) -> Socket {
    connect_authenticated_ws(
        endpoint,
        key,
        DEVICE,
        ClientKind::RemoteSessionClient,
        vec![],
        AccessScope::RemoteClient,
        nonce,
    )
    .await
    .0
}
fn create(host: &Host) -> CommandPayload {
    CommandPayload::SessionCreate(SessionCreateParams {
        workspace_path: host.workspace.clone(),
        harness_id: "codex".into(),
        title: Some("same-title".into()),
        model: None,
        permission_mode: None,
        use_worktree: None,
        base_branch: None,
        new_branch: None,
        session_options: std::collections::BTreeMap::new(),
    })
}
fn prompt(sid: &str, text: &str) -> CommandPayload {
    CommandPayload::SessionPrompt(SessionPromptParams {
        session_id: sid.into(),
        text: text.into(),
        attachment_blob_ids: vec![],
        effort: None,
        turn_options: std::collections::BTreeMap::new(),
    })
}
fn page(sid: &str, generation: TimelineGeneration) -> CommandPayload {
    CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
        session_id: sid.into(),
        generation: Some(generation),
        subagent_session_id: None,
        direction: None,
        cursor_turn: None,
        turns_per_page: None,
        recovery_after_seq: None,
        target_seq: None,
        expanded_scopes: None,
        continuation: None,
        recovery_id: None,
    })
}
async fn idle(node: &mut Host, sid: &str) {
    tokio::time::timeout(WAIT, async {
        loop {
            let CommandResponse::SessionList(list) = node
                .owner
                .send_command(CommandPayload::SessionList(SessionListParams::default()))
                .await
                .expect("sessions")
            else {
                panic!("sessions")
            };
            let row = list
                .sessions
                .iter()
                .find(|s| s.session_id == sid)
                .expect("session");
            if !row.is_running {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("idle timeout");
    assert!(node.node.wait_for_snapshot_writer(WAIT));
}
fn inventory(host: &Host) -> (usize, i64, i64, Vec<(std::path::PathBuf, u64)>, u64) {
    fn collect(dir: &Path, out: &mut Vec<(std::path::PathBuf, u64)>) {
        for e in fs::read_dir(dir).expect("objects") {
            let e = e.expect("entry");
            if e.file_type().expect("type").is_dir() {
                collect(&e.path(), out);
            } else {
                out.push((e.path(), e.metadata().expect("size").len()));
            }
        }
    }
    let mut files = vec![];
    collect(&host.node.paths().blobs_dir, &mut files);
    files.sort();
    let db = rusqlite::Connection::open_with_flags(
        &host.node.paths().transcript_db,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .expect("transcript");
    let (rows, refs) = db
        .query_row(
            "SELECT (SELECT COUNT(*) FROM transcript_events),
                    (SELECT COUNT(*) FROM session_blob_refs)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("counts");
    (
        host.node
            .control_store()
            .list_sessions(true)
            .expect("records")
            .len(),
        rows,
        refs,
        files,
        host.probe.prompts(),
    )
}
async fn external_preview(host: &Host, ws: &mut Socket) {
    let before = inventory(host);
    let CommandResponse::ExternalSessionsList(list) = ws_send_command(
        ws,
        "external",
        CommandPayload::ExternalSessionsList(ExternalSessionsListParams {
            workspace_path: host.workspace.clone(),
            harness_id: "codex".into(),
            cursor: None,
        }),
    )
    .await
    .expect("list") else {
        panic!("external")
    };
    let id = list
        .sessions
        .first()
        .expect("unmanaged")
        .native_session_id
        .clone();
    let CommandResponse::ExternalSessionPreview(view) = ws_send_command(
        ws,
        "preview",
        CommandPayload::ExternalSessionPreview(ExternalSessionPreviewParams {
            workspace_path: host.workspace.clone(),
            harness_id: "codex".into(),
            native_session_id: id,
        }),
    )
    .await
    .expect("preview") else {
        panic!("preview")
    };
    assert!(!view.items.is_empty());
    assert_eq!(inventory(host), before);
}
async fn subscribe(ws: &mut Socket, id: &str, root: &SessionCreatedResult, seq: Option<u64>) {
    ws_send_frame(
        ws,
        &ClientFrame::Subscribe {
            subscription_id: id.into(),
            target: SubscriptionTarget::CursorStream {
                stream_id: root.session_id.clone(),
                resume_cursor: seq.map(|last_event_seq| StreamResumeCursor {
                    generation: root.generation,
                    last_event_seq,
                }),
            },
        },
    )
    .await;
}
async fn lag(
    endpoint: &WsEndpoint<'_>,
    key: &SigningKey,
    ws: &mut Socket,
    host: &mut Host,
    root: &SessionCreatedResult,
) -> (u64, u64) {
    let sid = &root.session_id;
    subscribe(ws, "live", root, None).await;
    let mut buf = vec![];
    ws_send_command_collecting(
        ws,
        "child",
        prompt(sid, PROBE_TRIGGER_SUBAGENT_APPROVAL),
        &mut buf,
    )
    .await
    .expect("child");
    let (_, frames, approval) = wait_ws_turn_complete_and_collect_items(ws, sid, buf).await;
    let early = frames.first().expect("live").0;
    let mut buf = vec![];
    ws_send_command_collecting(
        ws,
        "approve",
        CommandPayload::ApprovalDecide(ApprovalDecideParams {
            session_id: sid.clone(),
            approval_id: approval.expect("approval"),
            decision: PermissionDecisionInput::Selected {
                option_id: "allow_once".into(),
            },
        }),
        &mut buf,
    )
    .await
    .expect("approve");
    wait_ws_turn_complete_and_collect_items(ws, sid, buf).await;
    idle(host, sid).await;
    ws_send_frame(
        ws,
        &ClientFrame::Unsubscribe {
            subscription_id: "live".into(),
        },
    )
    .await;
    loop {
        if let ServerFrame::SubscriptionClosed {
            reason: SubscriptionCloseReason::Unsubscribed,
            ..
        } = ws_recv_server_frame(ws, WAIT).await.expect("unsubscribe")
        {
            break;
        }
    }
    ws_send_command(ws, "lag", prompt(sid, PROBE_TRIGGER_LAG))
        .await
        .expect("lag");
    idle(host, sid).await;
    ws.close(None).await.expect("disconnect");
    *ws = login(endpoint, key, "tsref007-after-lag").await;
    subscribe(ws, "slow", root, Some(early)).await;
    let mut target = None;
    for _ in 0..8 {
        match ws_recv_server_frame(ws, WAIT).await.expect("lagged") {
            ServerFrame::StreamLagged { notice, .. } => {
                assert_eq!(notice.generation, root.generation);
                target = Some(notice.watermark_event_seq);
            }
            ServerFrame::SubscriptionClosed {
                reason: SubscriptionCloseReason::Lagged,
                ..
            } => return (early, target.expect("target")),
            _ => {}
        }
    }
    panic!("lagged stream not closed")
}

// 子进程只接收受控测试页，通过标准输入输出使用同一签名连接。无文件落地。
async fn project(ws: &mut Socket, request: &serde_json::Value) -> u64 {
    let script = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../clients/tests/integration/transcript-recovery.mjs");
    let mut child = Command::new("node")
        .arg(script)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("node");
    let mut input = child.stdin.take().expect("stdin");
    let output = BufReader::new(child.stdout.take().expect("stdout"));
    writeln!(input, "{request}").expect("init");
    for (index, line) in output.lines().take(64).enumerate() {
        let value: serde_json::Value = serde_json::from_str(&line.expect("line")).expect("command");
        if let Some(boundary) = value["boundary"].as_u64() {
            drop(input);
            assert!(child.wait().expect("client").success());
            return boundary;
        }
        let command = serde_json::from_value(value).expect("wire");
        assert!(matches!(
            command,
            CommandPayload::SessionHistoryPage(_) | CommandPayload::SessionSubagentsList(_)
        ));
        let response = ws_send_command(ws, &format!("page-{index}"), command)
            .await
            .expect("signed page");
        serde_json::to_writer(&mut input, &response).expect("encode");
        writeln!(input).expect("deliver");
    }
    let _ = child.kill();
    let _ = child.wait();
    panic!("client recovery failed")
}
async fn read_range(
    endpoint: &WsEndpoint<'_>,
    key: &SigningKey,
    id: &str,
    range: &str,
    nonce: &str,
) -> (u16, Vec<u8>) {
    let now = current_unix_secs();
    let assertion = sign_device_es256_jws(
        key,
        DEVICE,
        endpoint.node_id,
        endpoint.spki,
        now,
        now + 60,
        nonce,
        "blob",
    );
    http_get_blob_with_auth(
        endpoint.addr,
        endpoint.spki,
        &format!("/api/access/v1/blobs/{id}"),
        DEVICE,
        &assertion,
        Some(range),
    )
    .await
}

#[allow(clippy::too_many_lines)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "TSREF-007 requires Node.js and compiled contract-client. See testing/guides/transcript-store.md"]
async fn tsref_007_two_hosts_signed_recovery() {
    let a = TempTestDir::new("tsref007-a");
    let b = TempTestDir::new("tsref007-b");
    let mut local = start(&a, "a").await;
    let mut remote = start(&b, "b").await;
    assert_ne!(local.node.node_id(), remote.node.node_id());
    let (key, public_key_b64, _) = generate_p256_device_material(52);
    let (addr, spki) = gateway(&mut remote).await;
    let node_id = remote.node.node_id().to_owned();
    let endpoint = WsEndpoint {
        addr,
        spki: &spki,
        node_id: &node_id,
    };
    remote
        .owner
        .send_command(CommandPayload::DeviceApprove(DeviceApproveParams {
            device_id: DEVICE.into(),
            role: RemotePeerRole::Client,
            public_key_b64,
        }))
        .await
        .expect("approve");
    let mut ws = login(&endpoint, &key, "tsref007-first-login").await;
    let CommandResponse::SessionCreate(left) = local
        .owner
        .send_command(create(&local))
        .await
        .expect("local create")
    else {
        panic!("local")
    };
    let _ = local
        .owner
        .subscribe_cursor("local", &left.session_id, None)
        .await;
    local
        .owner
        .send_command(prompt(&left.session_id, "only-local"))
        .await
        .expect("local prompt");
    idle(&mut local, &left.session_id).await;
    loop {
        if let ServerFrame::StreamDelta { frame, .. } =
            local.owner.next_frame(WAIT).await.expect("local live")
            && frame.delta.text_delta.as_deref() == Some("only-local")
        {
            break;
        }
    }
    let local_page = local
        .owner
        .send_command(page(&left.session_id, left.generation))
        .await
        .expect("local page");
    let local_before = inventory(&local);
    let CommandResponse::SessionCreate(root) = ws_send_command(&mut ws, "create", create(&remote))
        .await
        .expect("remote create")
    else {
        panic!("remote")
    };
    let sid = &root.session_id;
    let (applied, target) = lag(&endpoint, &key, &mut ws, &mut remote, &root).await;
    let request = json!({
        "localPage":local_page,"localNode":local.node.node_id(),
        "remoteNode":node_id,"root":sid,"generation":root.generation,
        "applied":applied,"target":target
    });
    let boundary = project(&mut ws, &request).await;
    assert!(boundary >= target);
    subscribe(&mut ws, "renewed", &root, Some(boundary)).await;
    let mut buf = vec![];
    ws_send_command_collecting(&mut ws, "after", prompt(sid, "after-boundary"), &mut buf)
        .await
        .expect("after");
    let (kinds, frames, _) = wait_ws_turn_complete_and_collect_items(&mut ws, sid, buf).await;
    assert!(kinds.contains(&super::TimelineItemKind::AssistantMessage));
    assert!(frames.first().is_some_and(|(n, _)| *n > boundary));
    assert!(frames.windows(2).all(|pair| pair[0].0 < pair[1].0));
    idle(&mut remote, sid).await;
    let CommandResponse::SessionHistoryPage(before) =
        ws_send_command(&mut ws, "before-revert", page(sid, root.generation))
            .await
            .expect("history")
    else {
        panic!("history")
    };
    let cutoff = before
        .items
        .iter()
        .find(|v| v.text == "after-boundary")
        .expect("new turn")
        .turn_index;
    let CommandResponse::SessionRevert(reverted) = ws_send_command(
        &mut ws,
        "revert",
        CommandPayload::SessionRevert(SessionRevertParams {
            session_id: sid.clone(),
            before_turn_index: cutoff,
        }),
    )
    .await
    .expect("revert") else {
        panic!("revert")
    };
    assert_ne!(reverted.generation, root.generation);
    assert!(
        ws_send_command(&mut ws, "stale", page(sid, root.generation))
            .await
            .is_err()
    );
    let CommandResponse::SessionHistoryPage(kept) =
        ws_send_command(&mut ws, "retained", page(sid, reverted.generation))
            .await
            .expect("retained")
    else {
        panic!("history")
    };
    assert!(!kept.has_write_gap);
    assert!(kept.items.iter().all(|v| v.turn_index < cutoff));
    assert_eq!(
        kept.items
            .iter()
            .filter(|v| v.text.starts_with("lag-frame-"))
            .count(),
        560
    );
    remote
        .node
        .transcript_store()
        .expect("store")
        .note_unknown_gap(
            sid,
            reverted.generation.encode_token(),
            FailureStage::AdapterRejected,
        );
    drop(ws);
    remote.node.shutdown().await;
    drop(remote);
    let mut remote = start(&b, "b").await;
    assert_eq!(remote.node.node_id(), node_id);
    let (addr, spki) = gateway(&mut remote).await;
    let endpoint = WsEndpoint {
        addr,
        spki: &spki,
        node_id: &node_id,
    };
    let mut ws = login(&endpoint, &key, "tsref007-login-again").await;
    let CommandResponse::SessionHistoryPage(reopened) =
        ws_send_command(&mut ws, "restart", page(sid, reverted.generation))
            .await
            .expect("restart")
    else {
        panic!("restart")
    };
    assert!(reopened.has_write_gap);
    assert!(kept.items.iter().eq(&reopened.items));
    external_preview(&remote, &mut ws).await;
    assert_eq!(remote.probe.prompts(), 0);
    let body = b"tsref007-range".repeat(20_000);
    fs::write(Path::new(&remote.workspace).join("sample.txt"), &body).expect("isolated file");
    let CommandResponse::WorkspaceReadFile(result) = ws_send_command(
        &mut ws,
        "read",
        CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
            session_id: sid.clone(),
            path: "sample.txt".into(),
            include_base: false,
        }),
    )
    .await
    .expect("workspace read") else {
        panic!("read")
    };
    let id = result.content_blob_id.expect("managed file");
    let (status, first) =
        read_range(&endpoint, &key, &id, "bytes=0-255", "tsref007-range-first").await;
    assert_eq!(status, 206);
    assert_eq!(first, &body[..256]);
    let CommandResponse::DeviceRevoke(revoked) = remote
        .owner
        .send_command(CommandPayload::DeviceRevoke(DeviceRevokeParams {
            device_id: DEVICE.into(),
        }))
        .await
        .expect("revoke")
    else {
        panic!("revoke")
    };
    assert!(revoked.revoked);
    let (status, _) = read_range(
        &endpoint,
        &key,
        &id,
        "bytes=256-511",
        "tsref007-range-revoked",
    )
    .await;
    assert!(matches!(status, 401 | 403), "unexpected response {status}");
    assert_eq!(inventory(&local), local_before);
    assert_eq!(
        local
            .owner
            .send_command(page(&left.session_id, left.generation))
            .await
            .expect("local unchanged"),
        local_page
    );
    remote.node.shutdown().await;
    local.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tsref_009_user_prompt_detail_length_across_storage_boundaries() {
    use auriga_protocol::{HistoryDetailParams, HistoryField, HistoryStatus, TimelineItemKind};
    use base64::{Engine as _, engine::general_purpose::STANDARD};

    let tmp = TempTestDir::new("edit-input-preview");
    let mut host = start(&tmp, "edit").await;
    let CommandResponse::SessionCreate(root) = host
        .owner
        .send_command(create(&host))
        .await
        .expect("create")
    else {
        panic!("session");
    };
    let sid = &root.session_id;
    for size in [4096usize, 4097, 5000, 16384, 16385] {
        // 预览切点落在表情中间。先按字节构造，再通过真实用户输入和查询帧检查线上引用。
        let prefix = format!("{}🌕中文", "a".repeat(1023));
        let body = format!("{prefix}{}", "b".repeat(size - prefix.len()));
        host.owner
            .send_command(prompt(sid, &body))
            .await
            .expect("prompt");
        idle(&mut host, sid).await;
        let CommandResponse::SessionHistoryPage(history) = host
            .owner
            .send_command(page(sid, root.generation))
            .await
            .expect("page")
        else {
            panic!("history");
        };
        assert!(!history.has_write_gap);
        let user = history
            .items
            .iter()
            .rev()
            .find(|i| i.kind == TimelineItemKind::UserPrompt)
            .expect("user prompt");
        assert!(user.is_complete);
        assert_eq!(
            user.payload_raw_bytes,
            (size > 16384).then_some(size as u64)
        );
        if size == 4096 {
            assert!(user.details.is_none());
            assert!(user.text.as_bytes().eq(body.as_bytes()));
            continue;
        }
        if size <= 16384 {
            assert_eq!(user.text.len(), 1023);
            assert!(body.starts_with(&user.text));
        } else {
            // 外置正文的预览由头尾与省略标记组成。
            assert!(
                user.text.len() <= 1024 && user.text.starts_with('a') && user.text.ends_with('b')
            );
        }
        let field = user
            .details
            .as_ref()
            .expect("preview")
            .iter()
            .find(|d| d.field == HistoryField::Message)
            .expect("message");
        assert_eq!(field.status, HistoryStatus::Available);
        assert_eq!(
            field.raw_bytes,
            Some(size as u64),
            "original length at {size}"
        );
        let CommandResponse::HistoryDetail(detail) = host
            .owner
            .send_command(CommandPayload::HistoryDetail(HistoryDetailParams {
                session_id: sid.clone(),
                generation: root.generation,
                subagent_session_id: None,
                item_key: user.item_key.clone(),
                field: field.field,
                revision: field.revision.clone(),
                offset: 0,
            }))
            .await
            .expect("read detail")
        else {
            panic!("detail");
        };
        assert_eq!(detail.status, HistoryStatus::Complete);
        assert_eq!(detail.next_offset, None);
        let bytes = STANDARD.decode(detail.data_base64).expect("base64");
        assert_eq!(bytes.len(), size);
        assert!(bytes.as_slice().eq(body.as_bytes()));
    }
    assert_eq!(host.probe.prompts(), 5);
    host.node.shutdown().await;
}
