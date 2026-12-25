//! NDC-001..003：用独立的原生信封和受管端实收帧校验输入边界。

use super::{
    Arc, AttachmentAccessGuard, BTreeMap, CommandPayload, CommandResponse, ContractErrorCategory,
    Duration, HarnessLaunchSpec, HarnessPort, HeadlessHost, HostHarnessAdapter,
    InProcessProtocolClient, Instant, LoginEnvSnapshot, ManagedProcessRegistry,
    OpenedHarnessSession, PathBuf, ServerFrame, SessionCancelParams, SessionHistoryPageParams,
    SessionListParams, TempTestDir, TimelineItemKind, Value, WAIT, attachment_png,
    attachment_wire_path, attachment_wire_request, build_isolated_host_config,
    create_codex_session, expect_attachment_turn_finished, mock_codex_registry,
    release_attachment_gate, send_text_prompt, staged_attachments_dir_for_harness,
    start_attachment_turn, support, wait_for_attachment_removal,
};
use auriga_harness_api::DriverError as Fault;
use auriga_harness_protocol::AcpPromptCapabilities;
use auriga_harness_runtime::harness_adapter::{
    drivers::{
        acp::dialect::build_prompt_blocks_with_attachments,
        codex::attachments::build_codex_turn_inputs_with_attachments,
    },
    kernel::attachments::{BlobPromptBudget, StagedAttachmentManager},
};
use auriga_node::test_support::harness::SessionOptionPatch;
use auriga_protocol::UserPromptStatus;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::sync::atomic::{AtomicUsize, Ordering};

const THREAD: &str = "codex-raw-root-1";
const BLOB: &str = "0005190000000041";
const BUDGET: usize = 1024;

struct FileGuard {
    path: PathBuf,
    mime: &'static str,
    reads: AtomicUsize,
}

impl FileGuard {
    fn new(dir: &TempTestDir, content: &[u8], mime: &'static str) -> Arc<Self> {
        let path = dir.sub("fixture.bin");
        std::fs::write(&path, content).unwrap();
        Arc::new(Self {
            path,
            mime,
            reads: AtomicUsize::new(0),
        })
    }
}

impl AttachmentAccessGuard for FileGuard {
    fn open(
        &self,
        root: &str,
        id: &str,
    ) -> Result<(PathBuf, std::fs::File, u64, &'static str), Fault> {
        if !self.verify_claimed_attachment(root, id)? {
            return Err(Fault::InvalidRequest);
        }
        self.reads.fetch_add(1, Ordering::SeqCst);
        let file = std::fs::File::open(&self.path).unwrap();
        let len = file.metadata().unwrap().len();
        // 仅用来构造短 URI。真实字节来自已在临时目录打开的文件。
        let uri_path = if cfg!(windows) {
            r"C:\ndc.txt"
        } else {
            "/ndc.txt"
        };
        Ok((PathBuf::from(uri_path), file, len, self.mime))
    }

    fn verify_claimed_attachment(&self, root: &str, id: &str) -> Result<bool, Fault> {
        Ok(root == "A" && id == BLOB)
    }
}

fn budget(max: usize) -> BlobPromptBudget {
    BlobPromptBudget {
        max_outgoing_frame_bytes: max,
        ..BlobPromptBudget::ACP_DEFAULT
    }
}

fn text_block(text: &str) -> String {
    serde_json::json!({"type":"text","text":text}).to_string()
}

fn start_frame(input: &str, options: &str) -> String {
    format!(
        r#"{{"id":{},"method":"turn/start","params":{{"threadId":"{THREAD}","input":[{input}]{options}}}}}"#,
        u64::MAX
    )
}

fn steer_frame(turn: &str, text: &str) -> String {
    format!(
        r#"{{"id":{},"method":"turn/steer","params":{{"threadId":"{THREAD}","expectedTurnId":{},"input":[{}]}}}}"#,
        u64::MAX,
        serde_json::to_string(turn).unwrap(),
        text_block(text)
    )
}

fn png() -> Vec<u8> {
    let mut data = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec();
    data.resize(480, 78);
    data
}

fn acp_boundary(image: bool) {
    let dir = TempTestDir::new("ndc-acp-block");
    let text = "q".repeat(480);
    let mime = if image {
        "image/png"
    } else {
        "text/plain; charset=utf-8"
    };
    let data = if image {
        png()
    } else {
        text.as_bytes().to_vec()
    };
    let guard = FileGuard::new(&dir, &data, mime);
    let uri = if cfg!(windows) {
        "file:///C:/ndc.txt"
    } else {
        "file:///ndc.txt"
    };
    let expected = if image {
        serde_json::json!({"type":"image","data":STANDARD.encode(&data),"mimeType":mime})
    } else {
        serde_json::json!({"type":"resource","resource":{"uri":uri,"mimeType":mime,"text":text}})
    }
    .to_string();
    assert!(
        expected.len() + 1
            < if image {
                STANDARD.encode(&data).len() + 64
            } else {
                data.len() + 128
            }
    );
    let input = text_block(" \n汉字\"\\ ");
    let frame = format!(
        r#"{{"jsonrpc":"2.0","id":{},"method":"session/prompt","params":{{"sessionId":"s","prompt":[{input},{expected}]}}}}"#,
        u64::MAX
    );
    let build = |max, link| {
        build_prompt_blocks_with_attachments(
            "s",
            Some("A"),
            " \n汉字\"\\ ",
            &[BLOB.into()],
            Some(guard.as_ref()),
            AcpPromptCapabilities {
                image,
                embedded_context: !image,
                resource_link: link,
            },
            budget(max),
        )
    };
    let wide = build(4096, true).unwrap();
    assert!(wide[0].get() == input && wide[1].get() == expected);
    let exact = build(frame.len(), true).unwrap();
    let fallback = build(frame.len() - 1, true).unwrap();
    let link = serde_json::json!({"type":"resource_link","uri":uri,"name":BLOB,"mimeType":mime,"size":data.len()}).to_string();
    assert!(fallback[1].get() == link, "ACP link mismatch");
    assert!(matches!(
        build(frame.len() - expected.len() + link.len() - 1, true),
        Err(Fault::InvalidRequest)
    ));
    assert!(matches!(
        build(frame.len() - 1, false),
        Err(Fault::CapabilityUnsupported)
    ));
    eprintln!(
        "NDC-002 image={image} budget={} exact_inline={}",
        frame.len(),
        exact[1].get() == expected
    );
    assert!(
        exact[1].get() == expected,
        "exact ACP block prematurely replaced"
    );
    assert!(build(frame.len(), false).is_ok());
}

#[test]
fn ndc_002_acp_image_at_exact_budget() {
    acp_boundary(true);
}

#[test]
fn ndc_002_acp_resource_at_exact_budget() {
    acp_boundary(false);
}

#[test]
fn ndc_003_codex_image_at_exact_budget() {
    let dir = TempTestDir::new("ndc-codex-block");
    let data = png();
    let guard = FileGuard::new(&dir, &data, "image/png");
    let staging = StagedAttachmentManager::for_data_dir(&dir.sub("data"), "codex");
    let expected = serde_json::json!({"type":"image","url":format!("data:image/png;base64,{}",STANDARD.encode(&data))}).to_string();
    assert!(expected.len() + 1 < STANDARD.encode(&data).len() + 64);
    let text = " \n汉字\"\\ ";
    let base = start_frame(&text_block(text), "");
    let limit = base.len() + 1 + expected.len();
    let build = |max| {
        build_codex_turn_inputs_with_attachments(
            THREAD,
            Some("A"),
            text,
            &[BLOB.into()],
            Some(guard.as_ref()),
            &staging,
            budget(max),
        )
    };
    assert!(
        build(4096).unwrap().inputs[1].get() == expected,
        "Codex inline image mismatch"
    );
    let exact = build(limit).unwrap();
    let lower = build(limit - 1).unwrap();
    assert!(lower.inputs[1].get().contains("localImage") && lower.staged_local_images[0].is_file());
    assert!(matches!(build(base.len() + 1), Err(Fault::InvalidRequest)));
    staging.cleanup();
    eprintln!(
        "NDC-003 image budget={limit} exact_inline={}",
        exact.inputs[1].get() == expected
    );
    assert!(
        exact.inputs[1].get() == expected && exact.staged_local_images.is_empty(),
        "exact Codex image prematurely staged"
    );
}

fn adapter(
    tmp: &TempTestDir,
    limit: usize,
    turn: &str,
    guard: Arc<FileGuard>,
) -> HostHarnessAdapter {
    for path in ["workspace", "gates", "data/blobs"] {
        std::fs::create_dir_all(tmp.sub(path)).unwrap();
    }
    let config = mock_codex_registry(BTreeMap::from([
        ("AURIGA_MOCK_CODEX_MODE".into(), "codec_boundary".into()),
        ("AURIGA_MOCK_CODEX_FIRST_TURN".into(), turn.into()),
        (
            "AURIGA_MOCK_CODEX_LOG".into(),
            tmp.sub("wire.jsonl").to_string_lossy().into_owned(),
        ),
        (
            "AURIGA_MOCK_CODEX_STDIN_LOG".into(),
            tmp.sub("raw").to_string_lossy().into_owned(),
        ),
        (
            "AURIGA_MOCK_CODEX_ATTACHMENT_GATES".into(),
            tmp.sub("gates").to_string_lossy().into_owned(),
        ),
    ]));
    HostHarnessAdapter::with_env_and_timeout(
        ManagedProcessRegistry::new(),
        config,
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        Duration::from_secs(3),
    )
    .unwrap()
    .with_attachment_budget(budget(limit))
    .with_attachment_guard(guard)
    .with_blobs_dir(tmp.sub("data/blobs"))
}

async fn open(adapter: &HostHarnessAdapter, tmp: &TempTestDir, root: &str) -> OpenedHarnessSession {
    adapter
        .start_session(HarnessLaunchSpec {
            harness_id: "codex".into(),
            workspace_path: tmp.sub("workspace").to_string_lossy().into_owned(),
            root_session_id: Some(root.into()),
        })
        .await
        .unwrap()
}

// 仅替换真实顶层数值编号，不对参数做解析后重编码。
fn received(tmp: &TempTestDir, method: &str) -> Vec<String> {
    let raw = std::fs::read_to_string(tmp.sub("raw")).unwrap();
    let mut requests = Vec::new();
    for line in raw.lines() {
        let (_, frame) = line.split_once('\t').unwrap();
        let value: Value = serde_json::from_str(frame).unwrap();
        if value["method"] == method {
            let id = value["id"].as_u64().unwrap();
            let prefix = if value["jsonrpc"] == "2.0" {
                r#"{"jsonrpc":"2.0","id":"#
            } else {
                r#"{"id":"#
            };
            let rest = frame.strip_prefix(&format!("{prefix}{id},")).unwrap();
            requests.push(format!("{prefix}{},{rest}", u64::MAX));
        }
    }
    requests
}

// 先核对整组原始字符串，再对实收副本逐项扰动，防止比较器只检查首尾或部分字段。
fn check_requests(
    actual: &[String],
    expected: &[String],
    text: &str,
    attachment: &str,
    target: &str,
) {
    let matches = |frames: &[String]| frames == expected;
    assert!(matches(actual), "unexpected complete request sequence");
    let mut changed = actual.to_vec();
    changed[0] = changed[0].replacen("aaa", "aba", 1);
    assert!(!matches(&changed), "changed byte");
    changed[0] = actual[0].replacen(
        &format!("{text},{attachment}"),
        &format!("{attachment},{text}"),
        1,
    );
    assert!(!matches(&changed), "swapped blocks");
    changed[0] = actual[0].replacen(target, "\"foreign\"", 1);
    assert!(!matches(&changed), "wrong target");
    changed[0] = actual[0].replacen("\"params\":{", "\"params\":{\"model\":\"extra\",", 1);
    assert!(!matches(&changed), "unsolicited option");
    changed[0].clone_from(&actual[0]);
    changed.remove(1);
    assert!(!matches(&changed), "missing middle frame");
    changed.insert(1, actual[1].clone());
    changed.insert(1, actual[1].clone());
    assert!(!matches(&changed), "duplicate frame");
    eprintln!("NDC-014 requests={} mutations=6", actual.len());
}

async fn finished(opened: &mut OpenedHarnessSession) {
    expect_attachment_turn_finished(opened, "end_turn").await;
}

async fn normal(opened: &mut OpenedHarnessSession) {
    opened.handle.prompt("continue", &[]).await.unwrap();
    finished(opened).await;
}

async fn close_pair(
    adapter: &HostHarnessAdapter,
    mut a: OpenedHarnessSession,
    mut b: OpenedHarnessSession,
) {
    normal(&mut a).await;
    normal(&mut b).await;
    a.handle.shutdown().await.unwrap();
    b.handle.shutdown().await.unwrap();
    adapter.shutdown().await;
}

#[tokio::test]
async fn ndc_003_complete_start_frame_keeps_both_sessions() {
    let mut misses = 0;
    for (model, sandbox, effort) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
        (true, true, true),
    ] {
        let tmp = TempTestDir::new("ndc-start");
        let adapter = adapter(
            &tmp,
            BUDGET,
            "turn-1",
            FileGuard::new(&tmp, &png(), "image/png"),
        );
        let mut a = open(&adapter, &tmp, "A").await;
        let b = open(&adapter, &tmp, "B").await;
        if model || sandbox {
            a.handle
                .set_session_config(&SessionOptionPatch {
                    model: model.then(|| "codec-model".into()),
                    permission_mode: sandbox.then(|| "read-only".into()),
                    ..Default::default()
                })
                .await
                .unwrap();
        }
        let mut opts = String::new();
        if effort {
            opts.push_str(r#","effort":"high""#);
        }
        if model {
            opts.push_str(r#","model":"codec-model""#);
        }
        if sandbox {
            opts.push_str(r#","sandboxPolicy":{"type":"readOnly"}"#);
        }
        let strength = effort.then_some("high");
        let mut text = " \n汉字\"\\ ".to_owned();
        text.push_str(&"x".repeat(BUDGET - start_frame(&text_block(&text), &opts).len()));
        let expected = start_frame(&text_block(&text), &opts);
        a.handle
            .prompt_with_effort(&text, &[], strength)
            .await
            .unwrap();
        finished(&mut a).await;
        let over = a
            .handle
            .prompt_with_effort(&format!("{text}x"), &[], strength)
            .await;
        if over.is_ok() {
            finished(&mut a).await;
        }
        close_pair(&adapter, a, b).await;
        let frames = received(&tmp, "turn/start");
        assert!(
            frames[0] == expected && expected.len() == BUDGET,
            "start wire mismatch"
        );
        assert_eq!(received(&tmp, "initialize").len(), 1);
        eprintln!(
            "NDC-003 start budget={BUDGET} over={} received_over={}",
            expected.len() + 1,
            frames.len() - 3
        );
        misses +=
            usize::from(over != Err(ContractErrorCategory::InvalidRequest) || frames.len() != 3);
    }
    assert_eq!(misses, 0, "complete turn/start budget was bypassed");
}

fn raw_turn() -> String {
    format!("  {}\\\"中  ", "r".repeat(200))
}

#[tokio::test]
async fn ndc_003_complete_steer_preserves_identifier_and_active_turn() {
    let tmp = TempTestDir::new("ndc-steer");
    let turn = raw_turn();
    let adapter = adapter(
        &tmp,
        BUDGET,
        &turn,
        FileGuard::new(&tmp, &png(), "image/png"),
    );
    let mut a = open(&adapter, &tmp, "A").await;
    let b = open(&adapter, &tmp, "B").await;
    assert!(
        start_attachment_turn(&mut a, "hold-codec-turn", &[]).await == turn,
        "turn mismatch"
    );
    assert_eq!(
        a.handle.steer("empty", &[], "  ").await,
        Err(ContractErrorCategory::InvalidRequest)
    );
    let text = "y".repeat(BUDGET - steer_frame(&turn, "").len());
    let expected = steer_frame(&turn, &text);
    let ok = a.handle.steer(&text, &[], &turn).await;
    let over = a.handle.steer(&format!("{text}y"), &[], &turn).await;
    let next = a.handle.steer("continue", &[], &turn).await;
    release_attachment_gate(&tmp, "finish", "1");
    finished(&mut a).await;
    close_pair(&adapter, a, b).await;
    let frames = received(&tmp, "turn/steer");
    let preserved = frames[0] == expected && ok.as_ref() == Ok(&turn) && next.as_ref() == Ok(&turn);
    eprintln!(
        "NDC-003 steer budget={BUDGET} over={} received_over={} exact_target={preserved}",
        expected.len() + 1,
        frames.len() - 2
    );
    assert!(
        preserved && frames.len() == 2 && over == Err(ContractErrorCategory::InvalidRequest),
        "steer target or budget mismatch"
    );
}

#[tokio::test]
async fn ndc_003_unknown_steer_receipt_keeps_image_on_exact_turn() {
    let tmp = TempTestDir::new("ndc-retention");
    let turn = raw_turn();
    let data = attachment_png(b'Q');
    let guard = FileGuard::new(&tmp, &data, "image/png");
    let adapter = adapter(&tmp, BUDGET, &turn, Arc::clone(&guard));
    let delay = Duration::from_millis(500);
    adapter.set_staged_attachment_cleanup_delay(delay);
    let mut a = open(&adapter, &tmp, "A").await;
    let b = open(&adapter, &tmp, "B").await;
    assert!(
        start_attachment_turn(&mut a, "hold-codec-turn", &[]).await == turn,
        "turn mismatch"
    );
    let text = "attachment-steer-timeout";
    let result = a.handle.steer(text, &[BLOB.into()], &turn).await;
    assert_eq!(result, Err(ContractErrorCategory::InternalUnavailable));
    let request = attachment_wire_request(&tmp, "turn/steer", text).await;
    let path = attachment_wire_path(&request);
    tokio::time::sleep(delay + Duration::from_millis(150)).await;
    let retained = std::fs::read(&path).is_ok_and(|bytes| bytes == data);
    let release = Instant::now();
    release_attachment_gate(&tmp, "finish", "1");
    finished(&mut a).await;
    wait_for_attachment_removal(&path, WAIT).await;
    let full_grace = release.elapsed() >= delay;
    close_pair(&adapter, a, b).await;
    assert_eq!(guard.reads.load(Ordering::SeqCst), 1);
    assert!(
        std::fs::read(&guard.path).unwrap() == data,
        "original file changed"
    );
    eprintln!("NDC-003 unknown receipt retained={retained} full_grace={full_grace}");
    assert!(
        retained && full_grace,
        "steer image detached from its live turn"
    );
}

#[tokio::test]
async fn ndc_002_acp_wire_preserves_last_block_until_full() {
    for v2 in [false, true] {
        for image in [false, true] {
            check_acp_wire(v2, image).await;
        }
    }
}

async fn check_acp_wire(v2: bool, image: bool) {
    let tmp = TempTestDir::new("ndc-acp-wire");
    let mut env = BTreeMap::from([
        (
            "AURIGA_MOCK_ACP_STDIN_LOG".into(),
            tmp.sub("raw").to_string_lossy().into_owned(),
        ),
        (
            "AURIGA_MOCK_PROMPT_CAPS_JSON".into(),
            r#"{"image":true,"embeddedContext":true,"resourceLink":true}"#.into(),
        ),
    ]);
    if v2 {
        env.insert("AURIGA_MOCK_ACP_V2".into(), "1".into());
    }
    let content = if image { png() } else { vec![b'q'; 480] };
    let mime = if image {
        "image/png"
    } else {
        "text/plain; charset=utf-8"
    };
    let guard = FileGuard::new(&tmp, &content, mime);
    let adapter = HostHarnessAdapter::with_env_and_timeout(
        ManagedProcessRegistry::new(),
        support::mock_harness_registry(env),
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        WAIT,
    )
    .unwrap()
    .with_attachment_budget(budget(BUDGET))
    .with_attachment_guard(guard.clone());
    let ws = tmp.sub("workspace");
    std::fs::create_dir_all(&ws).unwrap();
    let mut a = adapter
        .start_session(HarnessLaunchSpec {
            harness_id: "mock".into(),
            workspace_path: ws.to_string_lossy().into_owned(),
            root_session_id: Some("A".into()),
        })
        .await
        .unwrap();
    let sid = serde_json::to_string(a.native_session_id.as_ref().unwrap()).unwrap();
    let uri = if cfg!(windows) {
        "file:///C:/ndc.txt"
    } else {
        "file:///ndc.txt"
    };
    let inline = if image {
        serde_json::json!({"type":"image","data":STANDARD.encode(&content),"mimeType":mime})
    } else {
        serde_json::json!({"type":"resource","resource":{"uri":uri,"mimeType":mime,"text":"q".repeat(480)}})
    }.to_string();
    let link = serde_json::json!({"type":"resource_link","uri":uri,"name":BLOB,"mimeType":mime,"size":content.len()}).to_string();
    let wire = |text: &str, block: &str| {
        let comma = if block.is_empty() { "" } else { "," };
        format!(
            r#"{{"jsonrpc":"2.0","id":{},"method":"session/prompt","params":{{"sessionId":{sid},"prompt":[{}{comma}{block}]}}}}"#,
            u64::MAX,
            text_block(text)
        )
    };
    let exact = "a".repeat(BUDGET - wire("", &inline).len());
    let over = format!("{exact}a");
    for text in [&exact, &over] {
        a.handle.prompt(text, &[BLOB.into()]).await.unwrap();
        finished(&mut a).await;
    }
    let reject = "a".repeat(BUDGET + 1 - wire("", &link).len());
    assert_eq!(
        a.handle.prompt(&reject, &[BLOB.into()]).await,
        Err(ContractErrorCategory::InvalidRequest)
    );
    assert_eq!(
        a.handle.prompt(&"a".repeat(BUDGET), &[]).await,
        Err(ContractErrorCategory::InvalidRequest)
    );
    normal(&mut a).await;
    a.handle.shutdown().await.unwrap();
    adapter.shutdown().await;
    let frames = received(&tmp, "session/prompt");
    check_requests(
        &frames,
        &[
            wire(&exact, &inline),
            wire(&over, &link),
            wire("continue", ""),
        ],
        &text_block(&exact),
        &inline,
        &sid,
    );
    assert_eq!(guard.reads.load(Ordering::SeqCst), 3);
    assert_eq!(received(&tmp, "initialize").len(), 1);
}

#[tokio::test]
async fn ndc_003_codex_wire_preserves_last_image_until_full() {
    let tmp = TempTestDir::new("ndc-codex-wire");
    let content = png();
    let guard = FileGuard::new(&tmp, &content, "image/png");
    let adapter = adapter(&tmp, BUDGET, "turn-1", guard.clone());
    let mut a = open(&adapter, &tmp, "A").await;
    let b = open(&adapter, &tmp, "B").await;
    let inline = serde_json::json!({"type":"image","url":format!("data:image/png;base64,{}",STANDARD.encode(&content))});
    let wire = |text: &str| start_frame(&format!("{},{inline}", text_block(text)), "");
    let exact = "a".repeat(BUDGET - wire("").len());
    let over = format!("{exact}a");
    for text in [&exact, &over] {
        a.handle.prompt(text, &[BLOB.into()]).await.unwrap();
        finished(&mut a).await;
    }
    let path = attachment_wire_path(&attachment_wire_request(&tmp, "turn/start", &over).await);
    assert!(std::fs::read(&path).is_ok_and(|data| data == content));
    let reject = "a".repeat(BUDGET - 1 - start_frame(&text_block(""), "").len());
    assert_eq!(
        a.handle.prompt(&reject, &[BLOB.into()]).await,
        Err(ContractErrorCategory::InvalidRequest)
    );
    close_pair(&adapter, a, b).await;
    assert!(!path.exists());
    let frames = received(&tmp, "turn/start");
    let staged = serde_json::json!({"type":"localImage","path":path});
    let next = start_frame(&text_block("continue"), "");
    check_requests(
        &frames,
        &[
            wire(&exact),
            start_frame(&format!("{},{staged}", text_block(&over)), ""),
            next.clone(),
            next.replace(THREAD, "codex-raw-root-2"),
        ],
        &text_block(&exact),
        &inline.to_string(),
        &format!("\"{THREAD}\""),
    );
    assert_eq!(guard.reads.load(Ordering::SeqCst), 3);
}

#[test]
fn ndc_003_prepared_prompt_uses_config_at_dequeue_and_discards_unsubmitted_image() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap()
        .block_on(async {
            let tmp = TempTestDir::new("ndc-prepared");
            let content = attachment_png(b'Z');
            let guard = FileGuard::new(&tmp, &content, "image/png");
            let adapter = adapter(&tmp, BUDGET, "turn-1", guard.clone());
            let mut a = open(&adapter, &tmp, "A").await;
            let b = open(&adapter, &tmp, "B").await;
            start_attachment_turn(&mut a, "hold-codec-turn", &[]).await;
            let text = "a".repeat(460);
            let ids = [BLOB.into()];
            let mut pending = a.handle.prompt(&text, &ids);
            // 先提交准备任务。唯一阻塞线程须等准备结果被调用方接收，才能执行下一个任务。
            std::future::poll_fn(|cx| {
                assert!(pending.as_mut().poll(cx).is_pending());
                std::task::Poll::Ready(())
            })
            .await;
            let prepared = tokio::task::spawn_blocking(|| ());
            tokio::select! {
                biased;
                _ = &mut pending => panic!("prompt completed before first turn ended"),
                result = tokio::time::timeout(WAIT, prepared) => result.unwrap().unwrap(),
            }
            let base = staged_attachments_dir_for_harness(&tmp.sub("data"), "codex");
            let dir = std::fs::read_dir(&base)
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .path();
            let path = std::fs::read_dir(&dir)
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .path();
            assert!(std::fs::read(&path).is_ok_and(|data| data == content));
            let model = "\\".repeat(256);
            let opts = format!(r#","model":{}"#, serde_json::to_string(&model).unwrap());
            assert!(start_frame(&text_block(&text), &opts).len() > BUDGET);
            a.handle
                .set_session_config(&SessionOptionPatch {
                    model: Some(model),
                    ..Default::default()
                })
                .await
                .unwrap();
            release_attachment_gate(&tmp, "finish", "1");
            assert_eq!(
                tokio::time::timeout(WAIT, pending).await.unwrap(),
                Err(ContractErrorCategory::InvalidRequest)
            );
            finished(&mut a).await;
            assert!(!path.exists() && std::fs::read_dir(dir).unwrap().next().is_none());
            assert_eq!(guard.reads.load(Ordering::SeqCst), 1);
            assert!(std::fs::read(&guard.path).is_ok_and(|data| data == content));
            close_pair(&adapter, a, b).await;
            let frames = received(&tmp, "turn/start");
            assert_eq!(frames.len(), 3);
            assert!(
                frames[1] == start_frame(&text_block("continue"), &opts),
                "next request lost model"
            );
        });
}

fn queued_host(tmp: &TempTestDir, first_turn: Option<&str>) -> (HeadlessHost, PathBuf) {
    std::fs::create_dir_all(tmp.sub("gates")).unwrap();
    let mut env = BTreeMap::from([
        ("AURIGA_MOCK_CODEX_MODE".into(), "codec_boundary".into()),
        (
            "AURIGA_MOCK_CODEX_STDIN_LOG".into(),
            tmp.sub("raw").to_string_lossy().into_owned(),
        ),
        (
            "AURIGA_MOCK_CODEX_ATTACHMENT_GATES".into(),
            tmp.sub("gates").to_string_lossy().into_owned(),
        ),
    ]);
    if let Some(turn) = first_turn {
        env.insert("AURIGA_MOCK_CODEX_FIRST_TURN".into(), turn.into());
    }
    let registry = mock_codex_registry(env);
    let (cfg, ws) = build_isolated_host_config(tmp, registry, WAIT, WAIT, None, WAIT);
    (HeadlessHost::start(cfg).unwrap(), ws)
}

#[tokio::test]
async fn ndc_003_node_preserves_original_turn_on_steer() {
    let tmp = TempTestDir::new("ndc-node-steer");
    let turn = raw_turn();
    let (host, ws) = queued_host(&tmp, Some(&turn));
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create_codex_session(&mut client, &ws).await;
    send_text_prompt(&mut client, &sid, "hold-codec-turn").await;
    let generation = client.read_summary(&sid).await.generation;
    // 以节点持久化的回合锚点作为可追加的屏障，不直接改写会话状态。
    let anchors = tokio::time::timeout(WAIT, async {
        loop {
            let anchors = host
                .transcript_store()
                .unwrap()
                .list_turn_anchors(&sid, generation)
                .unwrap();
            if !anchors.is_empty() {
                break anchors;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("missing turn anchor");
    let reply = client
        .send_command(CommandPayload::SessionSteer(
            auriga_protocol::SessionSteerParams {
                session_id: sid.clone(),
                text: "continue".into(),
                attachment_blob_ids: Vec::new(),
            },
        ))
        .await;
    release_attachment_gate(&tmp, "finish", "1");
    let (_, _, terminal) = super::collect_until_turn_end(&mut client, &sid, WAIT).await;
    host.shutdown().await;
    assert!(terminal.delta.item_key.ends_with(":turn_end"));
    assert!(anchors.len() == 1 && anchors[0].1 == turn);
    assert_eq!(received(&tmp, "turn/start").len(), 1);
    let frames = received(&tmp, "turn/steer");
    let wire = frames.len() == 1 && frames[0] == steer_frame(&turn, "continue");
    let confirmed = matches!(reply, Ok(CommandResponse::SessionSteer(r)) if r.turn_id == turn);
    assert!(
        wire && confirmed,
        "steer target preserved={wire}, receipt preserved={confirmed}"
    );
    assert!(
        support::live_os_process_ids()
            .unwrap()
            .iter()
            .all(|pid| !host.process_registry().is_pid_managed(*pid))
    );
}

fn assert_private_markers_absent(bytes: &[u8]) {
    let text = String::from_utf8_lossy(bytes);
    assert!(
        !text.contains("ndc-private-"),
        "unexpected private notification content"
    );
}

async fn check_history(client: &mut InProcessProtocolClient, sid: &str) {
    let CommandResponse::SessionHistoryPage(history) = client
        .send_command(CommandPayload::SessionHistoryPage(
            SessionHistoryPageParams {
                session_id: sid.into(),
                continuation: None,
                recovery_id: None,
                recovery_after_seq: None,
                target_seq: None,
                expanded_scopes: None,
                generation: None,
                subagent_session_id: None,
                direction: None,
                cursor_turn: None,
                turns_per_page: Some(10),
            },
        ))
        .await
        .unwrap()
    else {
        panic!("expected history")
    };
    assert_private_markers_absent(&serde_json::to_vec(&history).unwrap());
    let text: String = history
        .items
        .iter()
        .filter(|i| i.kind == TimelineItemKind::AssistantMessage)
        .map(|i| i.text.as_str())
        .collect();
    assert!(
        text == "first-partlast-part",
        "history deltas missing or reordered"
    );
}

#[tokio::test]
async fn ndc_013_builtin_driver_does_not_publish_or_store_unknown_frames() {
    let tmp = TempTestDir::new("ndc-unknown");
    let log = super::install_test_logger(&tmp);
    let start = || {
        let registry = mock_codex_registry(BTreeMap::from([(
            "AURIGA_MOCK_CODEX_MODE".into(),
            "codec_unknown".into(),
        )]));
        let (cfg, ws) = build_isolated_host_config(&tmp, registry, WAIT, WAIT, None, WAIT);
        (HeadlessHost::start(cfg).unwrap(), ws)
    };
    let (host, ws) = start();
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = super::create_codex_session(&mut client, &ws).await;
    send_text_prompt(&mut client, &sid, "show ordered output").await;
    let (stream, _, terminal) = super::collect_until_turn_end(&mut client, &sid, WAIT).await;
    assert!(terminal.delta.item_key.ends_with(":turn_end"));
    assert_private_markers_absent(&serde_json::to_vec(&stream).unwrap());
    let text: String = stream
        .iter()
        .filter(|i| i.delta.kind == TimelineItemKind::AssistantMessage)
        .filter_map(|i| i.delta.text_delta.as_deref())
        .collect();
    assert!(text == "first-partlast-part", "visible stream changed");
    check_history(&mut client, &sid).await;
    drop(client);
    host.shutdown().await;
    drop(host);
    let (second, _) = start();
    let mut reopened = InProcessProtocolClient::connect_local_owner(&second).await;
    check_history(&mut reopened, &sid).await;
    assert!(super::managed_pids_in(second.process_registry()).is_empty());
    drop(reopened);
    second.shutdown().await;
    drop(second);
    drop(log);
    let mut dirs = vec![tmp.sub("data"), tmp.sub("logs")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.is_file() {
                assert_private_markers_absent(&std::fs::read(path).unwrap());
            }
        }
    }
}

#[tokio::test]
async fn ndc_003_node_cancel_retains_queued_prompt_without_sending_it() {
    let tmp = TempTestDir::new("ndc-queued");
    let (host, ws) = queued_host(&tmp, None);
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create_codex_session(&mut client, &ws).await;
    send_text_prompt(&mut client, &sid, "hold-codec-turn").await;
    let queued = "queued-2";
    send_text_prompt(&mut client, &sid, queued).await;
    let CommandResponse::SessionList(list) = client
        .send_command(CommandPayload::SessionList(SessionListParams {
            include_archived: false,
        }))
        .await
        .unwrap()
    else {
        panic!("expected session list")
    };
    assert!(
        list.sessions
            .iter()
            .any(|s| s.session_id == sid && s.is_running && s.queued_inputs == 1)
    );
    client
        .send_command(CommandPayload::SessionCancel(SessionCancelParams {
            session_id: sid.clone(),
        }))
        .await
        .unwrap();
    let cancelled = Some(UserPromptStatus::CancelledQueued);
    let deadline = Instant::now() + WAIT;
    let mut seen = 0;
    let mut terminal = false;
    while seen == 0 || !terminal {
        let Some(frame) = client
            .next_frame(deadline.saturating_duration_since(Instant::now()))
            .await
        else {
            panic!("missing cancellation")
        };
        if let ServerFrame::StreamDelta { frame, .. } = frame
            && frame.stream_id == sid
        {
            if frame.delta.prompt_status == cancelled {
                assert_eq!(frame.delta.kind, TimelineItemKind::UserPrompt);
                assert_eq!(frame.delta.turn_index, 1);
                assert!(
                    frame.delta.is_complete && frame.delta.text_delta.as_deref() == Some(queued)
                );
                seen += 1;
            }
            terminal |= super::is_turn_terminal(&frame.delta);
        }
    }
    assert_eq!(seen, 1);
    let CommandResponse::SessionHistoryPage(history) = client
        .send_command(CommandPayload::SessionHistoryPage(
            SessionHistoryPageParams {
                session_id: sid.clone(),
                continuation: None,
                recovery_id: None,
                recovery_after_seq: None,
                target_seq: None,
                expanded_scopes: None,
                generation: None,
                subagent_session_id: None,
                direction: None,
                cursor_turn: None,
                turns_per_page: Some(10),
            },
        ))
        .await
        .unwrap()
    else {
        panic!("expected history")
    };
    let items: Vec<_> = history
        .items
        .iter()
        .filter(|i| i.prompt_status == cancelled)
        .collect();
    assert_eq!(items.len(), 1);
    let item = items[0];
    assert!(
        item.kind == TimelineItemKind::UserPrompt
            && item.is_complete
            && item.turn_index == 1
            && item.text == queued
    );
    host.shutdown().await;
    assert_eq!(received(&tmp, "turn/start").len(), 1);
    assert_eq!(received(&tmp, "turn/interrupt").len(), 1);
}
