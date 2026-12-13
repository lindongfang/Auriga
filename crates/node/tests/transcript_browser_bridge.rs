//! 仅供 Playwright 启动。无监听端口，单一受控驱动，传递真实 Owner 通道的帧。
mod support;
use auriga_client::host_paths::HostPaths;
use auriga_node::test_support::{
    HeadlessHost, HeadlessHostConfig,
    harness_adapter::{HarnessCommandSpec, HarnessRegistryConfig},
    login_env::LoginEnvProvider,
};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_protocol::codec::{encode_frame_bytes, read_frame};
use auriga_protocol::{AccessScope, ClientFrame, ClientKind, HelloFrame, ServerFrame};
use serde_json::json;
use std::{
    collections::BTreeMap,
    io::{self, BufRead, Write},
    sync::Arc,
    time::Duration,
};
use support::TempTestDir;
use tokio::sync::mpsc;

fn emit(value: &serde_json::Value) {
    let mut out = io::stdout().lock();
    serde_json::to_writer(&mut out, value).expect("encode");
    writeln!(&mut out).expect("output");
    out.flush().expect("flush");
}

fn start(tmp: &TempTestDir) -> HeadlessHost {
    let paths = HostPaths::from_data_dir(tmp.sub("data"), tmp.sub("logs")).expect("paths");
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("config");
    cfg.bind_local_ipc = false;
    cfg.keyvault_prefer_hardware = false;
    cfg.allow_linux_keyfile_fallback = true;
    cfg.keyvault_isolated_namespace = Some(format!("browser-{}", std::process::id()));
    cfg.trusted_desktop_executables = Some(vec![]);
    cfg.login_env_provider = Some(Arc::new(LoginEnvProvider::ready(
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
    )));
    cfg.harness_registry = HarnessRegistryConfig::new();
    let driver = support::find_mock_codex_exe();
    assert_eq!(
        driver,
        std::path::PathBuf::from(std::env::var_os("AURIGA_BROWSER_DRIVER").expect("driver"))
    );
    cfg.harness_registry.register(
        "codex",
        HarnessCommandSpec {
            program: driver,
            env_overrides: BTreeMap::from([
                ("AURIGA_HOST_TEST_MOCK_CODEX".into(), "1".into()),
                ("AURIGA_MOCK_CODEX_MODE".into(), "browser_transcript".into()),
                (
                    "AURIGA_BROWSER_GATE".into(),
                    tmp.sub("gate").to_string_lossy().into_owned(),
                ),
            ]),
            ..HarnessCommandSpec::default()
        },
    );
    HeadlessHost::start(cfg).expect("host")
}

fn install_observers() {
    auriga_control_plane::ingress::session::CANDIDATE_OBSERVER
        .set(|id, seq, bytes| {
            use sha2::{Digest, Sha256};
            let key = format!("{:x}", Sha256::digest(id.as_bytes()));
            emit(&json!({"candidate":{"key":key,"seq":seq,"bytes":bytes}}));
        })
        .expect("one observer");
    auriga_control_plane::ports::snapshot::PENDING_OBSERVER
        .set(|| emit(&json!({"pending":true})))
        .expect("one observer");
}

fn pause_writer(host: &HeadlessHost, gate: std::path::PathBuf) {
    let store = host.transcript_store().expect("store");
    store.set_block_writer_for_test(true);
    let start = std::time::Instant::now();

    let attempts = std::sync::atomic::AtomicUsize::new(0);
    host.set_history_delivery_hook(Some(Arc::new(move || {
        let second = attempts.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 1;
        emit(&json!({"attempt":start.elapsed().as_millis()}));
        // 首次 Pending 已退避，第二次读的是写入仍暂停时的旧水位。
        // 仅成功组延迟此次返回，等两个独立提交均完成后再允许第三次真实查询。
        if second && gate.join("ordered").exists() {
            while !gate.join("committed").exists() && start.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    })));
}

#[tokio::main(flavor = "multi_thread", worker_threads = 4)]
async fn main() {
    if std::env::var_os("AURIGA_BROWSER_DRIVER").is_none() {
        return;
    }
    let tmp = TempTestDir::new("transcript-browser");
    std::fs::create_dir_all(tmp.sub("workspace")).expect("workspace");
    std::fs::create_dir_all(tmp.sub("gate")).expect("gate");
    install_observers();
    let host = start(&tmp);
    let (lines, mut input) = mpsc::channel(32);
    std::thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            if lines.blocking_send(line).is_err() {
                break;
            }
        }
    });
    emit(&json!({"workspace":tmp.sub("workspace"),"gate":tmp.sub("gate")}));
    while let Some(op) = input.recv().await {
        if op == "stop" || op == "disconnect" {
            break;
        }
        assert_eq!(op, "connect");
        let (tx, mut rx) = host.open_in_process_channel();
        tx.send(ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::LocalWorkbench),
            device_assertion: None,
        })
        .await
        .expect("hello");
        let Some(ServerFrame::Welcome { welcome }) = rx.recv().await else {
            panic!("welcome")
        };
        assert_eq!(welcome.granted_scope, AccessScope::LocalOwner);
        emit(&json!({"welcome":welcome}));
        loop {
            tokio::select! {
                msg = input.recv()=> {
                    let Some(raw)=msg else {break};
                    if raw=="disconnect"{break;}
                    if raw=="pause"{
                        pause_writer(&host, tmp.sub("gate"));
                        continue;
                    }
                    if raw=="release" || raw=="gap" {
                        let store=host.transcript_store().expect("store");
                        if raw=="gap" {store.inject_fail_next_write_for_test();}
                        store.set_block_writer_for_test(false);
                        if tmp.sub("gate").join("ordered").exists(){
                            assert!(host.wait_for_snapshot_writer(Duration::from_secs(2)));
                            std::fs::write(tmp.sub("gate").join("committed"),[]).expect("release pending");
                        }
                        continue;
                    }
                    if raw=="flush"{
                        emit(&json!({"flushed":host.wait_for_snapshot_writer(Duration::from_secs(10))}));
                        continue;
                    }
                    let frame:ClientFrame=serde_json::from_str(&raw).expect("client frame");
                    let encoded=encode_frame_bytes(&frame).expect("client frame size");
                    let decoded=read_frame(&mut io::Cursor::new(encoded)).expect("client codec");
                    tx.send(decoded).await.expect("send");
                }
                frame=rx.recv()=>{
                    let Some(frame)=frame else {break};
                    let Ok(encoded)=encode_frame_bytes(&frame) else {
                        // 尺寸不合规时只报告类型与长度，保持宿主可清理，绝不绕过编码直送。
                        let val=json!(frame);
                        let kind=val["type"].as_str().unwrap_or("unknown");
                        let bytes=serde_json::to_vec(&frame).expect("size").len();
                        emit(&json!({"wireFailure":{"kind":kind,"bytes":bytes}}));
                        continue;
                    };
                    let decoded:ServerFrame=read_frame(&mut io::Cursor::new(encoded)).expect("server codec");
                    emit(&json!({"frame":decoded}));
                }
            }
        }
        host.transcript_store()
            .expect("store")
            .set_block_writer_for_test(false);
        host.set_history_delivery_hook(None);
        drop(tx);
        drop(rx);
        emit(&json!({"disconnected":true}));
    }
    host.shutdown().await;
}
