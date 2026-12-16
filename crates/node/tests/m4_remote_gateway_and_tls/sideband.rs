//! IVL-003。两条旁路共用同一种交接顺序、真实展示库及受控 ACP 实收断言。
use super::*;
use rusqlite::{Connection, OpenFlags};

#[path = "wire.rs"]
mod wire;
use wire::{Control, Wire};

const WAIT: Duration = Duration::from_secs(10);
const BEFORE: Image = Image("ivl-before-00001", b"\x89PNG\r\n\x1a\nbefore");
const AFTER: Image = Image("ivl-after-000001", b"\x89PNG\r\n\x1a\nafter");
const VACANT: Image = Image("ivl-vacant-00001", b"\x89PNG\r\n\x1a\nnew-vacant");
const REUSED: Image = Image("ivl-reused-00001", b"\x89PNG\r\n\x1a\nnew-reused");
const SPARE: Image = Image("ivl-spare-000001", b"\x89PNG\r\n\x1a\nspare");
const OLD: &[u8] = b"\x89PNG\r\n\x1a\nold-upload";

#[derive(Clone, Copy)]
struct Image(&'static str, &'static [u8]);

impl Image {
    fn absent(self, host: &HeadlessHost) {
        let db = reader(host);
        let count: i64 = db
            .query_row(
                "SELECT (SELECT COUNT(*) FROM blobs WHERE blob_id=?1)
                      + (SELECT COUNT(*) FROM session_blob_refs WHERE blob_id=?1)",
                [self.0],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
        assert!(
            !blob_file_path(&host.paths().blobs_dir, self.0)
                .unwrap()
                .exists()
        );
    }

    fn check(self, host: &HeadlessHost, owner: &str, until: Option<i64>, root: Option<&str>) {
        let Self(id, bytes) = self;
        let db = reader(host);
        let (valid, refs): (bool, i64) = db
            .query_row(
                "SELECT owner_client_id=?2 AND media_type='image/png'
                    AND byte_len=?3 AND sha256_hex=?4 AND is_ephemeral=?5
                    AND expires_at_ms IS ?6 AND root_session_id IS ?7
                    AND (?7 IS NULL OR EXISTS (SELECT 1 FROM session_blob_refs
                        WHERE blob_id=?1 AND root_session_id=?7)),
                    (SELECT COUNT(*) FROM session_blob_refs WHERE blob_id=?1)
                 FROM blobs WHERE blob_id=?1",
                rusqlite::params![
                    id,
                    owner,
                    i64::try_from(bytes.len()).unwrap(),
                    sha256_hex(bytes),
                    root.is_none(),
                    until,
                    root
                ],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("附件记录缺失");
        assert!(valid, "附件归属、摘要、期限或引用不符");
        assert_eq!(refs, i64::from(root.is_some()));
        let path = blob_file_path(&host.paths().blobs_dir, id).unwrap();
        assert!(fs::read(path).unwrap() == bytes, "附件文件内容不符");
    }
}

fn reader(host: &HeadlessHost) -> Connection {
    Connection::open_with_flags(
        &host.paths().transcript_db,
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap()
}

fn start(tmp: &TempTestDir, namespace: &str) -> HeadlessHost {
    let mut cfg = new_host_config(build_test_paths(tmp), namespace);
    cfg.trusted_desktop_executables = Some(vec![std::env::current_exe().unwrap()]);
    cfg.harness_registry = mock_harness_registry(BTreeMap::from([
        (
            "AURIGA_MOCK_PROMPT_CAPS_JSON".into(),
            r#"{"image":true}"#.into(),
        ),
        (
            "AURIGA_MOCK_CAPTURED_PROMPTS_FILE".into(),
            tmp.sub("received").to_string_lossy().into_owned(),
        ),
    ]));
    fs::create_dir(tmp.sub("workspace")).unwrap();
    HeadlessHost::start(cfg).expect("start isolated host")
}

async fn claim_once(
    control: &mut Control,
    tmp: &TempTestDir,
    batch: &str,
    images: [Image; 2],
) -> String {
    let create = CommandPayload::SessionCreate(SessionCreateParams {
        workspace_path: tmp.sub("workspace").to_string_lossy().into_owned(),
        harness_id: "mock".into(),
        title: None,
        model: None,
        permission_mode: None,
        use_worktree: None,
        base_branch: None,
        new_branch: None,
        session_options: BTreeMap::new(),
    });
    let CommandOutcome::Ok {
        response: CommandResponse::SessionCreate(created),
    } = control.command(&format!("create-{batch}"), create).await
    else {
        panic!("session creation failed");
    };
    let sid = created.session_id;
    let prompt = CommandPayload::SessionPrompt(SessionPromptParams {
        session_id: sid.clone(),
        text: batch.into(),
        attachment_blob_ids: images.map(|image| image.0.to_owned()).into(),
        effort: None,
        turn_options: BTreeMap::new(),
    });
    control
        .send(&ClientFrame::Subscribe {
            subscription_id: batch.into(),
            target: SubscriptionTarget::CursorStream {
                stream_id: sid.clone(),
                resume_cursor: None,
            },
        })
        .await;
    control
        .send(&ClientFrame::Command {
            request_id: batch.into(),
            command: prompt.clone(),
        })
        .await;
    let (mut accepted, mut ended) = (false, false);
    while !accepted || !ended {
        match control.receive().await {
            ServerFrame::CommandResult {
                request_id,
                outcome:
                    CommandOutcome::Ok {
                        response: CommandResponse::SessionPrompt(result),
                    },
            } => {
                assert!(!accepted && request_id == batch && result.session_id == sid);
                accepted = true;
            }
            ServerFrame::StreamDelta {
                subscription_id,
                frame,
            } if subscription_id == batch => {
                ended |= frame.delta.item_key.ends_with(":turn_end");
            }
            _ => panic!("expected prompt result and completed turn"),
        }
    }
    // 新请求号确保检查第二次认领本身，不能靠复用原回执通过。
    assert!(matches!(
        control.command(&format!("again-{batch}"), prompt).await,
        CommandOutcome::Err {
            category: ContractErrorCategory::InvalidRequest,
            ..
        }
    ));
    sid
}

fn check_delivery(tmp: &TempTestDir) {
    let raw = fs::read_to_string(tmp.sub("received")).expect("mock ACP received no prompts");
    let mut prompts = raw.lines();
    for (batch, images) in [("first", [BEFORE, AFTER]), ("next", [VACANT, REUSED])] {
        let msg: serde_json::Value =
            serde_json::from_str(prompts.next().expect("missing prompt")).unwrap();
        assert!(
            msg["method"] == "session/prompt",
            "期望受控驱动收到会话发言"
        );
        let blocks = msg["params"]["prompt"].as_array().unwrap();
        assert_eq!(blocks.len(), 3);
        assert!(blocks[0]["type"] == "text" && blocks[0]["text"] == batch);
        for (block, image) in blocks[1..].iter().zip(images) {
            assert!(block["type"] == "image" && block["mimeType"] == "image/png");
            assert!(
                block["data"] == STANDARD.encode(image.1),
                "驱动收到的图片字节不符"
            );
        }
    }
    assert!(prompts.next().is_none(), "attachment delivered twice");
}

async fn exercise(tmp: &TempTestDir, host: &HeadlessHost, mut wire: Wire) {
    let owner = wire.owner();
    let count = || {
        host.connection_registry()
            .active_client_connection_count(owner)
    };
    assert_eq!(count().await, 0);
    let before = wire.stage(host, BEFORE).await;
    assert_eq!(count().await, 0);
    let mut first = wire.connect(host).await;
    wire.stage(host, AFTER).await;
    assert_eq!(count().await, 1);
    BEFORE.check(host, owner, Some(before), None);
    let first_root = claim_once(&mut first, tmp, "first", [BEFORE, AFTER]).await;
    wire.stage(host, SPARE).await;

    // 两个旧请求同时停在首个正文字节之前。旧组清理返回后再重连。
    let vacant = wire.pause(host, VACANT.0).await;
    let reused = wire.pause(host, REUSED.0).await;
    first.disconnect(host).await;
    assert_eq!(count().await, 0);
    SPARE.absent(host);
    for image in [BEFORE, AFTER] {
        image.check(host, owner, None, Some(&first_root));
    }

    let mut next = wire.connect(host).await;
    assert_eq!(count().await, 1);
    // 无同名项时也必须拒绝旧正文。另一个标识由新连接先写，旧正文不得覆盖。
    vacant.reject_late_body().await;
    VACANT.absent(host);
    let fresh = wire.stage(host, REUSED).await;
    reused.reject_late_body().await;
    REUSED.check(host, owner, Some(fresh), None);
    wire.stage(host, VACANT).await;
    let next_root = claim_once(&mut next, tmp, "next", [VACANT, REUSED]).await;
    wire.stage(host, SPARE).await;
    next.disconnect(host).await;
    assert_eq!(count().await, 0);
    SPARE.absent(host);
    for (root, images) in [
        (&first_root, [BEFORE, AFTER]),
        (&next_root, [VACANT, REUSED]),
    ] {
        for image in images {
            image.check(host, owner, None, Some(root));
        }
    }
}

async fn run(tmp: &TempTestDir, host: HeadlessHost, wire: Wire) {
    let result = tokio::time::timeout(WAIT * 3, exercise(tmp, &host, wire)).await;
    Arc::new(host).shutdown_with_timeout(WAIT).await.unwrap();
    result.expect("旁路交接超时");
    // 宿主与受控进程已排空，迟到的额外投递也会计入。
    check_delivery(tmp);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ivl_003_ipc_early_upload_and_delayed_body_across_reconnect() {
    let tmp = TempTestDir::new_private("ivl-ipc");
    let host = start(&tmp, "ivl-ipc");
    run(&tmp, host, Wire::Ipc).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ivl_003_https_early_upload_and_delayed_body_across_reconnect() {
    let tmp = TempTestDir::new_private("ivl-https");
    let host = start(&tmp, "ivl-https");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let wire = Wire::https(&mut owner).await;
    run(&tmp, host, wire).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ivl_003_https_replace_same_device_authorization_before_body_commit() {
    let tmp = TempTestDir::new_private("ivl-repair");
    let host = start(&tmp, "ivl-repair");
    let prepared = tokio::time::timeout(WAIT, async {
        let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
        let mut wire = Wire::https(&mut owner).await;
        // 已收到 100 Continue，授权更新期间不关闭网关或重建宿主。
        let pending = wire.pause(&host, BEFORE.0).await;
        BEFORE.absent(&host);
        wire.replace_authorization(&mut owner).await;
        pending.reject_replaced_authorization().await;
        BEFORE.absent(&host);
        wire
    })
    .await;
    let Ok(wire) = prepared else {
        Arc::new(host).shutdown_with_timeout(WAIT).await.unwrap();
        panic!("重配对期间的旧请求未结束");
    };
    // 新授权先复用同一图片标识，再走两批认领、断开、重连与实际交付。
    run(&tmp, host, wire).await;
}
