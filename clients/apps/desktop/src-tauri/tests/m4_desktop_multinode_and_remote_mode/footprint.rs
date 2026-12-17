//! IMB-003、IVS-005。真实测试宿主和桌面槽，回环 WSS 与受控驱动。窗口由 Inbox 接收帧。
use super::{
    AttachedClientConfig, AttachedOwnerClient, ClientFrame, CommandOutcome, CommandPayload,
    CommandResponse, DesktopClientSlot, Inbox, RemoteNodeConnectionStatus, RemoteNodePool,
    RemoteNodeSnapshot, SessionPromptParams, SubscriptionTarget, TempTestDir, TimelineItemKind,
    WAIT, build_test_paths, create_session, enable_remote_gateway_on_host, pair, receive_tool_link,
    send, start_test_host, test_pool,
};
use auriga_desktop::desktop::client_config::{
    desktop_client_config_path, load_desktop_client_config,
};
use auriga_node::test_support::{host_paths::HostPaths, logging};
use auriga_protocol::{
    ContractErrorCategory, ServerFrame, SessionCreateParams, SessionHistoryPageParams,
    SessionRenameParams,
};
use rusqlite::{Connection, OpenFlags};
use std::{collections::BTreeMap, fs, path::PathBuf, sync::Arc};

const LOCAL_TITLE: &str = "imb003-title-on-a";
const LOCAL_TEXT: &str = "imb003-prompt-on-a";
const REMOTE_TITLE: &str = "imb003-title-on-b";
const REMOTE_TEXT: &str = "[IVW023_TOOL_LINK]";
const TOOL: &str = "ivw023-tool-0001";
const REJECTED: &str = "IMB003_PRIVATE_TITLE";
const STALE: &str = "IMB003_STALE_TITLE";
const HIDDEN: &[&str] = &[
    LOCAL_TITLE,
    LOCAL_TEXT,
    REMOTE_TITLE,
    REMOTE_TEXT,
    TOOL,
    REJECTED,
    STALE,
    "IMB003_PRIVATE_QUERY",
];

fn clean(bytes: &[u8]) {
    for marker in HIDDEN {
        assert!(
            !bytes.windows(marker.len()).any(|w| w == marker.as_bytes()),
            "synthetic content outside its intended destination"
        );
    }
}

// 配对完成后记录配置与目录清单。其他文件只读取类型和长度，不读取设备密钥。
fn inventory(tmp: &TempTestDir, node: &RemoteNodeSnapshot) -> (BTreeMap<PathBuf, u64>, Vec<u8>) {
    let dir = tmp.sub("client");
    let config = load_desktop_client_config(&dir).expect("saved config");
    assert_eq!(config.remote_nodes.len(), 1);
    let peer = &config.remote_nodes[0];
    assert!(peer.node_id == node.node_id && peer.spki_sha256 == node.spki_sha256);
    let mut files = BTreeMap::new();
    let mut pending = vec![dir.clone()];
    while let Some(current) = pending.pop() {
        for entry in fs::read_dir(current).expect("inspect client directory") {
            let entry = entry.expect("client entry");
            let kind = entry.file_type().expect("file type");
            assert!(
                kind.is_dir() || kind.is_file(),
                "unexpected client link or device"
            );
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            assert!(
                name != "blobs"
                    && !name.starts_with("control.db")
                    && !name.starts_with("transcript.db"),
                "unexpected client database or object directory"
            );
            if kind.is_dir() {
                pending.push(entry.path());
            }
            let size = if kind.is_file() {
                entry.metadata().expect("size").len()
            } else {
                0
            };
            files.insert(entry.path(), size);
        }
    }
    let bytes = fs::read(desktop_client_config_path(&dir)).expect("serialized config");
    assert!(!bytes.is_empty());
    clean(&bytes);
    (files, bytes)
}

fn check_offline(paths: &HostPaths, id: &str, title: &str, body: &str, other: &str) {
    let open = |path: &std::path::Path| {
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).expect("db")
    };
    let control = open(&paths.control_db);
    let sessions: (u32, u32) = control
        .query_row(
            "SELECT count(*), count(*) FILTER (WHERE session_id=?1 AND title=?2) FROM sessions",
            [id, title],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("control rows");
    assert_eq!(sessions, (1, 1));
    let history = open(&paths.transcript_db);
    let counts: (u32, u32, u32, u32) = history
        .query_row(
            "SELECT count(*), count(*) FILTER (WHERE root_session_id=?1),
             count(*) FILTER (WHERE instr(payload_json, ?2) > 0),
             count(*) FILTER (WHERE instr(payload_json, ?3) > 0) FROM transcript_events",
            [id, body, other],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .expect("transcript rows");
    assert!(counts.0 > 0 && counts.0 == counts.1 && counts.2 == 1 && counts.3 == 0);
    let roots: (u32, u32) = history
        .query_row(
            "SELECT count(*), count(*) FILTER (WHERE root_session_id=?1) FROM transcript_sessions",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("roots");
    assert_eq!(roots, (1, 1));
}

fn page(id: &str) -> CommandPayload {
    CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
        session_id: id.into(),
        generation: None,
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

fn check_history(response: &CommandResponse, id: &str, expected: &str, other: &str) {
    let CommandResponse::SessionHistoryPage(history) = response else {
        panic!("expected a history page");
    };
    assert!(history.session_id == id && !history.has_write_gap);
    assert!(history.generation.is_some() && history.persisted_watermark_seq > 0);
    assert!(history.items.iter().all(|item| !item.text.contains(other)));
    let mut users = history
        .items
        .iter()
        .filter(|it| it.kind == TimelineItemKind::UserPrompt);
    assert!(users.next().is_some_and(|it| it.text == expected));
    assert!(users.next().is_none());
}

async fn remote_create(
    pool: &RemoteNodePool,
    inbox: &mut Inbox,
    node: &RemoteNodeSnapshot,
    work: &std::path::Path,
) -> String {
    let frame = ClientFrame::Command {
        request_id: "create-b".into(),
        command: CommandPayload::SessionCreate(SessionCreateParams {
            session_options: BTreeMap::new(),
            workspace_path: work.display().to_string(),
            harness_id: "mock".into(),
            title: Some(REMOTE_TITLE.into()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }),
    };
    send(pool, node, frame).await;
    let ServerFrame::CommandResult {
        request_id,
        outcome:
            CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(created),
            },
    } = inbox.frame(node).await
    else {
        panic!("remote session was not created");
    };
    assert!(request_id == "create-b" && !created.session_id.is_empty());
    created.session_id
}

fn rename_frame(request_id: &str, id: &str, title: String) -> ClientFrame {
    ClientFrame::Command {
        request_id: request_id.into(),
        command: CommandPayload::SessionRename(SessionRenameParams {
            session_id: id.into(),
            title: Some(title),
        }),
    }
}

async fn check_refusal(
    pool: &RemoteNodePool,
    inbox: &mut Inbox,
    node: &RemoteNodeSnapshot,
    id: &str,
) {
    // 由节点校验含内嵌控制字符的标题，核对真实拒绝回执，再查原题名。
    send(
        pool,
        node,
        rename_frame("reject", id, format!("{REJECTED}\ninvalid")),
    )
    .await;
    let ServerFrame::CommandResult {
        request_id,
        outcome:
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                message,
            },
    } = inbox.frame(node).await
    else {
        panic!("expected invalid title rejection on current connection");
    };
    assert!(request_id == "reject" && !message.is_empty());
    clean(message.as_bytes());
}

async fn remote_history(
    pool: &RemoteNodePool,
    inbox: &mut Inbox,
    node: &RemoteNodeSnapshot,
    id: &str,
    key: &str,
) {
    send(
        pool,
        node,
        ClientFrame::Command {
            request_id: key.into(),
            command: page(id),
        },
    )
    .await;
    let ServerFrame::CommandResult {
        request_id,
        outcome: CommandOutcome::Ok { response },
    } = inbox.frame(node).await
    else {
        panic!("expected remote history");
    };
    assert!(request_id.eq(key));
    check_history(&response, id, REMOTE_TEXT, LOCAL_TEXT);
}

async fn local_turn(slot: &DesktopClientSlot, id: &str) {
    let (tx, mut terminal) = tokio::sync::watch::channel(false);
    let sid = id.to_owned();
    slot.attach_frame_callback_once(Arc::new(move |event| {
        if let ServerFrame::StreamDelta {
            frame,
            subscription_id,
        } = event
            && frame.delta.item_key.ends_with(":turn_end")
        {
            let _ = tx.send_replace(
                subscription_id == "local-stream"
                    && frame.stream_id == sid
                    && frame.delta.is_complete,
            );
        }
    }));
    let client = slot.current();
    client
        .send_frame(ClientFrame::Subscribe {
            subscription_id: "local-stream".into(),
            target: SubscriptionTarget::CursorStream {
                stream_id: id.into(),
                resume_cursor: None,
            },
        })
        .expect("local subscribe");
    let resp = client.send_command(
        CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: id.into(),
            text: LOCAL_TEXT.into(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: BTreeMap::new(),
        }),
        WAIT,
    );
    assert!(matches!(resp, Ok(CommandResponse::SessionPrompt(ack)) if ack.session_id == id));
    tokio::time::timeout(WAIT, terminal.changed())
        .await
        .expect("local terminal")
        .expect("listener");
    assert!(*terminal.borrow());
}

async fn check_nodes(tmp: &TempTestDir) {
    let (local, work_a) = build_test_paths(tmp, "a");
    let (remote, work_b) = build_test_paths(tmp, "b");
    let a = start_test_host(local.clone());
    let b = start_test_host(remote.clone());
    let config = AttachedClientConfig::for_paths(
        auriga_desktop::DesktopPaths::from_data_dir(&local.data_dir, &local.log_dir)
            .expect("desktop root"),
    );
    let client = Arc::new(AttachedOwnerClient::connect_or_spawn(&config, None).expect("attach"));
    let slot = Arc::new(DesktopClientSlot::new(config, client, None));
    let owner = auriga_node::test_support::execute_local_admin_rpc(
        a.endpoint(),
        CommandPayload::HostStatus(auriga_protocol::EmptyCommandParams {}),
        WAIT,
    );
    assert!(matches!(owner, Ok(CommandResponse::HostStatus(status))
        if status.node_id == a.node_id() && status.node_id == slot.current_local_node_id()));
    let namespace = format!("imb003-{}", std::process::id());
    let pool = test_pool(tmp, &namespace, Some(Arc::clone(&slot)));
    let mut inbox = Inbox::attach(&pool);
    let device = pool.desktop_identity_snapshot().0.expect("test identity");
    let (_, address, pin) = enable_remote_gateway_on_host(&b).await;
    let first = pair(&pool, &mut inbox, &b, &address, "B").await;
    assert!(first.node_id != a.node_id() && first.spki_sha256 == pin);
    let baseline = inventory(tmp, &first);

    let aid = create_session(&a, &work_a, LOCAL_TITLE).await;
    let bid = remote_create(&pool, &mut inbox, &first, &work_b).await;
    local_turn(&slot, &aid).await;
    let tool = receive_tool_link(&pool, &first, &mut inbox, &bid).await;
    assert!(tool.eq(TOOL));
    assert!(a.wait_for_snapshot_writer(WAIT) && b.wait_for_snapshot_writer(WAIT));
    let read_local = || {
        let reply = slot
            .current()
            .send_command(page(&aid), WAIT)
            .expect("local history");
        check_history(&reply, &aid, LOCAL_TEXT, REMOTE_TEXT);
    };
    read_local();
    remote_history(&pool, &mut inbox, &first, &bid, "before").await;
    assert!(
        baseline == inventory(tmp, &first),
        "client files changed during the turn"
    );

    pool.disconnect_node(&first.node_id);
    inbox
        .state(&first.node_id, RemoteNodeConnectionStatus::Disconnected)
        .await;
    let previous = slot.current();
    let boot = slot.reconnect().expect("reattach");
    assert!(boot.connected && boot.node_id == a.node_id() && previous.is_disconnected());
    assert!(!Arc::ptr_eq(&previous, &slot.current()));
    let second = pool
        .connect_node_async(&first.node_id)
        .await
        .expect("reconnect");
    for status in [
        RemoteNodeConnectionStatus::Connecting,
        RemoteNodeConnectionStatus::Connected,
    ] {
        let event = inbox.state(&first.node_id, status).await;
        assert_eq!(event.connection_generation, second.connection_generation);
    }
    assert!(second.node_id == first.node_id && second.spki_sha256 == pin);
    assert!(second.connection_generation > first.connection_generation);
    assert!(
        pool.desktop_identity_snapshot()
            .0
            .as_ref()
            .eq(&Some(&device))
    );
    let stale = pool
        .send_frame_for_generation(
            &first.node_id,
            first.connection_generation,
            rename_frame("stale", &bid, STALE.into()),
        )
        .await
        .expect_err("prior generation");
    assert!(stale.eq("未发送：远程连接已更换"));
    clean(stale.as_bytes());
    read_local();
    check_refusal(&pool, &mut inbox, &second, &bid).await;
    inbox
        .check_list(&pool, &second, "after-list", &bid, REMOTE_TITLE)
        .await;
    remote_history(&pool, &mut inbox, &second, &bid, "after").await;
    inbox.assert_drained();
    assert!(
        baseline == inventory(tmp, &second),
        "client files changed on reconnect"
    );

    pool.shutdown();
    slot.close_current();
    a.shutdown().await;
    b.shutdown().await;
    assert!(
        baseline == inventory(tmp, &second),
        "client files changed on shutdown"
    );
    check_offline(&local, &aid, LOCAL_TITLE, LOCAL_TEXT, REMOTE_TEXT);
    check_offline(&remote, &bid, REMOTE_TITLE, REMOTE_TEXT, LOCAL_TEXT);
}

async fn exercise(desktop: bool) {
    let tmp = TempTestDir::new_private("imb003-isolation");
    let logs = tmp.sub("audit");
    fs::create_dir(&logs).expect("private log dir");
    // 每次只安装一套真实全局订阅器。若已有其他订阅器，正向标记将检出日志未写入。
    let close: Box<dyn FnOnce()> = if desktop {
        let writer = auriga_desktop::logging::init_desktop_logging(&logs);
        Box::new(move || drop(writer))
    } else {
        let config = logging::RotatingLogConfig::for_dir(&logs);
        let writer = logging::init_host_logging(config, false, Some("info"));
        Box::new(move || writer.close_and_disable())
    };
    tracing::info!("IMB003_BEGIN https://example.invalid/echo?code=IMB003_PRIVATE_QUERY");
    Box::pin(check_nodes(&tmp)).await;
    tracing::info!("IMB003_END");
    close();
    let mut text = String::new();
    for file in fs::read_dir(&logs).expect("log inventory") {
        let file = file.expect("log entry");
        assert!(file.file_type().expect("log type").is_file());
        let body = fs::read_to_string(file.path()).expect("read log");
        clean(body.as_bytes());
        text.push_str(&body);
    }
    assert!(text.contains("IMB003_BEGIN") && text.contains("IMB003_END"));
    assert!(text.contains("[REDACTED_QUERY]"));
    assert_eq!(text.matches("无头守护宿主已完成五步确定性停机").count(), 2);
    eprintln!("IMB-003 IVS-005 desktop_logger={desktop} nodes=2 reconnects=2 histories=4 roots=2");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "独占全局日志订阅器。单独按全名运行桌面日志入口"]
async fn imb_003_ivs_005_desktop() {
    exercise(true).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "独占全局日志订阅器。单独按全名运行节点日志入口"]
async fn imb_003_ivs_005_node() {
    exercise(false).await;
}
