//! 宿主工作区沙箱只读文件检视、按需受管 Git 变更统计与自适应内联加 `ws-*` 短期 Blob 旁路集成测试（`DAEM-030`–`DAEM-032`）。

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use auriga_node::test_support::blob::{BlobLeasePort, StagedBlobInfo};
use auriga_node::test_support::blob_read::{BlobReadOutcome, read_blob_range_from_dir};
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::logging::{RotatingLogConfig, init_host_logging};
use auriga_node::test_support::probe_harness::ProbeHarnessPort;
use auriga_node::test_support::workspace::{
    HostCreateDirectoryError, WorkspaceFilesListRequest, WorkspaceFsPort as _,
    WorkspaceReadFileRequest,
};
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig, HostWorkspaceFsAdapter};
use auriga_platform::ipc::LocalOwnerStream;
use auriga_platform::process::ManagedProcessRegistry;
use auriga_protocol::codec::{encode_frame_bytes, read_frame, write_frame};
use auriga_protocol::{
    AccessScope, BlobLeaseReleaseParams, ClientFrame, ClientKind, CommandOutcome, CommandPayload,
    CommandResponse, ContractErrorCategory, HelloFrame, HostCreateDirectoryParams,
    HostListDirectoriesParams, MAX_CONTROL_FRAME_BYTES, ServerFrame, SessionCreateParams,
    SessionListParams, SessionPromptParams, WORKSPACE_READ_FILE_INLINE_MAX_BYTES,
    WORKSPACE_READ_FILE_MAX_BYTES, WorkspaceFileChangeKind, WorkspaceFilesListParams,
    WorkspaceReadFileParams,
};
use auriga_transcript_store::blob_file_path;

use support::{
    AcceptMatchingTestJws, InProcessProtocolClient, TempTestDir, admit_remote_client_grant,
    assert_dir_zero_secret_occurrences,
};

fn build_isolated_paths(root: &TempTestDir) -> HostPaths {
    let data_dir = root.sub("data");
    let log_dir = root.sub("logs");
    HostPaths::from_data_dir(data_dir, log_dir).expect("from_data_dir")
}

fn run_git(repo: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(repo)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
        .expect("spawn git for test fixture");
    assert!(
        output.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
}

fn init_local_git_repo(repo: &Path) {
    fs::create_dir_all(repo).expect("create repo dir");
    run_git(repo, &["init"]);
    run_git(repo, &["config", "user.name", "Auriga Test"]);
    run_git(
        repo,
        &["config", "user.email", "auriga-test@example.invalid"],
    );
    // 禁用测试临时仓库的 CRLF 转换与路径转义，保证字节长度与 UTF-8 路径跨平台一致。
    run_git(repo, &["config", "core.autocrlf", "false"]);
    run_git(repo, &["config", "core.quotepath", "false"]);
}

async fn create_workspace_session(
    client: &mut InProcessProtocolClient,
    workspace: &Path,
) -> String {
    let resp = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: workspace.to_string_lossy().into_owned(),
            harness_id: "codex".to_owned(),
            title: None,
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await;
    match resp {
        Ok(CommandResponse::SessionCreate(created)) => created.session_id,
        other => panic!("SessionCreate 失败：{other:?}"),
    }
}

#[derive(Clone, Copy)]
enum FakeGitMode<'a> {
    DumpThenHang(&'a Path),
    Flood,
}

fn compile_fake_git_binary(dir: &Path, name: &str, mode: FakeGitMode<'_>) -> PathBuf {
    let src = dir.join(format!("{name}.rs"));
    let exe_name = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };
    let bin = dir.join(exe_name);
    let body = match mode {
        FakeGitMode::DumpThenHang(dump_path) => {
            let escaped = dump_path.to_string_lossy().escape_default().to_string();
            format!(
                r#"
use std::time::Duration;

fn main() {{
    let info = format!(
        "GIT_OPTIONAL_LOCKS={{}}\nGIT_TERMINAL_PROMPT={{}}\nLC_ALL={{}}\n",
        std::env::var("GIT_OPTIONAL_LOCKS").unwrap_or_default(),
        std::env::var("GIT_TERMINAL_PROMPT").unwrap_or_default(),
        std::env::var("LC_ALL").unwrap_or_default(),
    );
    if !std::path::Path::new("{escaped}").exists() {{
        std::fs::write("{escaped}", info).unwrap();
        std::process::exit(1);
    }}
    std::thread::sleep(Duration::from_secs(30));
}}
"#
            )
        }
        FakeGitMode::Flood => r#"
use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "rev-parse") {
        let cwd = std::env::current_dir().unwrap();
        println!("{}", cwd.display());
        println!();
        return;
    }
    assert!(args.iter().any(|a|a=="status"));
    let mut out = std::io::stdout().lock();
    let line = b"?? flooded_file_entry.txt\0";
    const LIMIT:usize=4*1024*1024;
    let mut bytes=line.repeat((LIMIT-4)/line.len());
    bytes.extend_from_slice(b"?? ");
    bytes.resize(LIMIT-1,b'z');
    bytes.push(0);
    out.write_all(&bytes).unwrap();
    out.flush().unwrap();
    let marker=std::env::current_exe().unwrap().with_extension("limit");
    std::fs::write(marker,b"ready").unwrap();
    out.write_all(b"x").unwrap();
    out.flush().unwrap();
    std::thread::sleep(std::time::Duration::from_secs(15));
}
"#
        .to_owned(),
    };
    fs::write(&src, body).expect("write fake_git.rs");
    let rustc = option_env!("RUSTC").unwrap_or("rustc");
    let out = Command::new(rustc)
        .arg("--edition")
        .arg("2021")
        .arg(&src)
        .arg("-o")
        .arg(&bin)
        .output()
        .expect("run rustc for fake git");
    assert!(
        out.status.success(),
        "rustc 编译 {name} 失败：{}",
        String::from_utf8_lossy(&out.stderr)
    );
    bin
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn daem_030_sandbox_traversal_junction_binary_size_and_rbac() {
    let tmp = TempTestDir::new("daem030-sandbox");
    let paths = build_isolated_paths(&tmp);
    let workspace = tmp.sub("workspace_alpha");
    let outside_dir = tmp.sub("outside_secret_dir");
    fs::create_dir_all(workspace.join("src")).expect("create src");
    fs::create_dir_all(workspace.join("inside_target")).expect("create inside_target");
    fs::create_dir_all(workspace.join(".git/hooks")).expect("create fake .git");
    fs::create_dir_all(&outside_dir).expect("create outside_dir");

    fs::write(workspace.join("src/lib.rs"), "pub fn ok() -> u32 { 42 }\n").expect("write lib.rs");
    fs::write(
        workspace.join("inside_target/ok.txt"),
        "inside junction ok\n",
    )
    .expect("write inside ok");
    fs::write(
        workspace.join(".git/config"),
        "[core]\n\trepositoryformatversion = 0\n",
    )
    .expect("write .git/config");
    fs::write(
        workspace.join(".git/hooks/pre-commit"),
        "#!/bin/sh\necho secret\n",
    )
    .expect("write .git hook");

    let outside_secret = tmp.sub("outside_secret.txt");
    fs::write(&outside_secret, "AURIGA_B07_OUTSIDE_SECRET_FILE").expect("write outside secret");
    fs::write(
        outside_dir.join("leak.txt"),
        "AURIGA_B07_OUTSIDE_JUNCTION_LEAK",
    )
    .expect("write outside junction leak");

    // 边界体积文件：恰好 512 KiB、512 KiB + 1（尾带哨兵）、以及 1 MiB。
    let exact_max = "x".repeat(usize::try_from(WORKSPACE_READ_FILE_MAX_BYTES).expect("u64->usize"));
    fs::write(workspace.join("exact_512k.txt"), &exact_max).expect("write exact 512k");

    let mut over_max =
        vec![b'a'; usize::try_from(WORKSPACE_READ_FILE_MAX_BYTES).expect("u64->usize") + 1];
    let tail_sentinel = b"AURIGA_B07_OVERLIMIT_TAIL_SENTINEL";
    let start_pos = over_max.len() - tail_sentinel.len();
    over_max[start_pos..].copy_from_slice(tail_sentinel);
    fs::write(workspace.join("over_512k.txt"), &over_max).expect("write over 512k");

    let big_1m = vec![b'z'; 1024 * 1024];
    fs::write(workspace.join("huge_1m.txt"), &big_1m).expect("write 1m");

    // 二进制与非 UTF-8 文件。
    let mut nul_bin = b"header_text".to_vec();
    nul_bin.push(0);
    nul_bin.extend_from_slice(b"tail_binary");
    fs::write(workspace.join("bin_nul.dat"), &nul_bin).expect("write nul_bin");
    fs::write(workspace.join("bad_utf8.dat"), [0xFF_u8, 0xFE_u8, 0xFD_u8]).expect("write bad utf8");

    // 构造 OS 链接逃逸用例（Windows 使用无需管理员权限的 Junction；Unix 使用 symlink）。
    #[cfg(windows)]
    {
        let out_j = workspace.join("ext_junction");
        let status = Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &out_j.to_string_lossy(),
                &outside_dir.to_string_lossy(),
            ])
            .status()
            .expect("run mklink /J outside");
        assert!(
            status.success(),
            "Windows mklink /J 创建外部 Junction 必须成功"
        );

        let in_j = workspace.join("in_junction");
        let status_in = Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &in_j.to_string_lossy(),
                &workspace.join("inside_target").to_string_lossy(),
            ])
            .status()
            .expect("run mklink /J inside");
        assert!(
            status_in.success(),
            "Windows mklink /J 创建内部 Junction 必须成功"
        );
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside_dir, workspace.join("ext_junction"))
            .expect("unix symlink outside dir");
        std::os::unix::fs::symlink(&outside_secret, workspace.join("ext_file_link.txt"))
            .expect("unix symlink outside file");
        std::os::unix::fs::symlink(
            outside_dir.join("does_not_exist.txt"),
            workspace.join("dangling_link.txt"),
        )
        .expect("unix dangling symlink");
        std::os::unix::fs::symlink(
            workspace.join("inside_target"),
            workspace.join("in_junction"),
        )
        .expect("unix symlink inside dir");
    }

    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.trusted_desktop_executables = Some(Vec::new());
    cfg.probe_harness = Some(Arc::new(ProbeHarnessPort::new()));
    let host = HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start host");

    let mut owner_client = InProcessProtocolClient::connect_local_owner(&host).await;
    let remote_grant = admit_remote_client_grant(&host, "dev-b07-client");
    let mut remote_client = InProcessProtocolClient::connect_pre_authorized(
        &host,
        remote_grant,
        ClientKind::RemoteSessionClient,
        AccessScope::RemoteClient,
    )
    .await;

    // 建一个 Notifier 预授权连接验证越权拦截。
    let notifier_grant = {
        let trust = host.trust_gate();
        let local = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &auriga_node::test_support::LocalPeerEvidence::InProcessChannel,
            )
            .expect("local admin");
        let admin = local.admin_token().expect("admin token");
        trust
            .approve_pairing(
                admin,
                auriga_node::test_support::PairedDevice {
                    device_id: "dev-b07-notifier".to_owned(),
                    kind: auriga_node::test_support::PairedDeviceKind::Notifier {
                        notifier_scope_id: 7,
                    },
                    public_key: vec![9, 8, 7],
                },
            )
            .expect("approve notifier");
        trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteNotifierRelay),
                &auriga_protocol::DeviceAssertion {
                    device_id: "dev-b07-notifier".to_owned(),
                    compact_jws: "valid-test-jws".to_owned(),
                },
            )
            .expect("admit notifier")
    };
    let mut notifier_client = InProcessProtocolClient::connect_pre_authorized(
        &host,
        notifier_grant,
        ClientKind::RemoteNotifierRelay,
        AccessScope::RemoteNotifier,
    )
    .await;

    let sid = create_workspace_session(&mut owner_client, &workspace).await;

    // 1. 四角色权限矩阵：RemoteClient 成功；RemoteNotifier 与 LocalAdmin（经真实本机 IPC）被拒 Unauthorized。
    let remote_list = remote_client
        .send_command(CommandPayload::WorkspaceFilesList(
            WorkspaceFilesListParams {
                session_id: sid.clone(),
                changed_only: false,
                path_prefix: None,
            },
        ))
        .await;
    assert!(matches!(
        remote_list,
        Ok(CommandResponse::WorkspaceFilesList(_))
    ));

    let notifier_err = notifier_client
        .send_command(CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
            session_id: sid.clone(),
            path: "src/lib.rs".to_owned(),
            include_base: false,
        }))
        .await;
    assert!(matches!(
        notifier_err,
        Err((ContractErrorCategory::Unauthorized, _))
    ));

    let endpoint = host.endpoint().clone();
    let sid_for_ipc = sid.clone();
    tokio::task::spawn_blocking(move || {
        let mut stream = LocalOwnerStream::connect(&endpoint).expect("connect IPC");
        write_frame(
            &mut stream,
            &ClientFrame::Hello {
                hello: HelloFrame::current(ClientKind::LocalAdminCli),
                device_assertion: None,
            },
        )
        .expect("write hello");
        let _welcome = read_frame::<_, ServerFrame>(&mut stream).expect("read welcome");
        write_frame(
            &mut stream,
            &ClientFrame::Command {
                request_id: "admin-ws-list".to_owned(),
                command: CommandPayload::WorkspaceFilesList(WorkspaceFilesListParams {
                    session_id: sid_for_ipc.clone(),
                    changed_only: false,
                    path_prefix: None,
                }),
            },
        )
        .expect("write admin list");
        let list_res = read_frame::<_, ServerFrame>(&mut stream).expect("read admin list");
        assert!(matches!(
            list_res,
            ServerFrame::CommandResult {
                outcome: CommandOutcome::Err {
                    category: ContractErrorCategory::Unauthorized,
                    ..
                },
                ..
            }
        ));
        write_frame(
            &mut stream,
            &ClientFrame::Command {
                request_id: "admin-ws-read".to_owned(),
                command: CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
                    session_id: sid_for_ipc,
                    path: "src/lib.rs".to_owned(),
                    include_base: false,
                }),
            },
        )
        .expect("write admin read");
        let read_res = read_frame::<_, ServerFrame>(&mut stream).expect("read admin read");
        assert!(matches!(
            read_res,
            ServerFrame::CommandResult {
                outcome: CommandOutcome::Err {
                    category: ContractErrorCategory::Unauthorized,
                    ..
                },
                ..
            }
        ));
    })
    .await
    .expect("IPC check");

    // 2. 路径穿越、绝对路径、盘符、空/控制字符、NTFS ADS、.git 及外部 Junction/软链逃逸拦截。
    let mut bad_paths = vec![
        String::new(),
        ".".to_owned(),
        "../outside_secret.txt".to_owned(),
        "src/../../outside_secret.txt".to_owned(),
        "/etc/passwd".to_owned(),
        r"\outside_secret.txt".to_owned(),
        r"C:\secret.txt".to_owned(),
        "bad\0path.txt".to_owned(),
        "bad\npath.txt".to_owned(),
        ".git/config".to_owned(),
        ".GIT/hooks/pre-commit".to_owned(),
        "sub/.git/index".to_owned(),
        "nonexistent_without_head.txt".to_owned(),
        "ext_junction/leak.txt".to_owned(),
        "ext_junction/nonexistent_probe.txt".to_owned(),
    ];
    #[cfg(windows)]
    bad_paths.push("src/lib.rs:secret_stream".to_owned());
    #[cfg(unix)]
    {
        bad_paths.push("ext_file_link.txt".to_owned());
        bad_paths.push("dangling_link.txt".to_owned());
    }

    for bad in bad_paths {
        let res = owner_client
            .send_command(CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
                session_id: sid.clone(),
                path: bad.clone(),
                include_base: true,
            }))
            .await;
        assert!(
            matches!(res, Err((ContractErrorCategory::InvalidRequest, _))),
            "非法或逃逸路径 {bad:?} 必须被拦截为 InvalidRequest，实际：{res:?}",
        );
    }

    // 校验文件列表不沿外部 Junction/软链展开，也不暴露 .git。
    let list_ok = match owner_client
        .send_command(CommandPayload::WorkspaceFilesList(
            WorkspaceFilesListParams {
                session_id: sid.clone(),
                changed_only: false,
                path_prefix: None,
            },
        ))
        .await
    {
        Ok(CommandResponse::WorkspaceFilesList(res)) => res,
        other => panic!("WorkspaceFilesList 失败：{other:?}"),
    };
    let paths_only: Vec<&str> = list_ok.files.iter().map(|f| f.path.as_str()).collect();
    assert!(!paths_only.iter().any(|p| p.contains("leak.txt")));
    assert!(!paths_only.iter().any(|p| p.contains(".git")));
    assert!(paths_only.contains(&"src/lib.rs"));

    // 工作区内部合法 Junction/软链文件允许只读读取。
    let inside_j = owner_client
        .send_command(CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
            session_id: sid.clone(),
            path: "in_junction/ok.txt".to_owned(),
            include_base: false,
        }))
        .await;
    match inside_j {
        Ok(CommandResponse::WorkspaceReadFile(res)) => {
            assert_eq!(res.content.as_deref(), Some("inside junction ok\n"));
        }
        other => panic!("工作区内部合法链接文件读取应成功：{other:?}"),
    }

    // 3. 512 KiB 精确边界放行、超 512 KiB（512 KiB + 1 与 1 MiB）零分配返回真实 byte_len 并设 exceedsSizeLimit。
    match owner_client
        .send_command(CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
            session_id: sid.clone(),
            path: "exact_512k.txt".to_owned(),
            include_base: false,
        }))
        .await
    {
        Ok(CommandResponse::WorkspaceReadFile(res)) => {
            assert!(!res.exceeds_size_limit);
            assert!(!res.is_binary);
            assert_eq!(res.byte_len, WORKSPACE_READ_FILE_MAX_BYTES);
            assert!(res.content.is_none());
            assert!(res.content_blob_id.is_some());
        }
        other => panic!("exact_512k 应走 Blob 旁路成功：{other:?}"),
    }

    for (path, expected_len) in [
        ("over_512k.txt", WORKSPACE_READ_FILE_MAX_BYTES + 1),
        ("huge_1m.txt", 1024 * 1024),
    ] {
        match owner_client
            .send_command(CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
                session_id: sid.clone(),
                path: path.to_owned(),
                include_base: false,
            }))
            .await
        {
            Ok(CommandResponse::WorkspaceReadFile(res)) => {
                assert!(res.exceeds_size_limit, "{path} 必须标记超限");
                assert!(!res.is_binary);
                assert_eq!(res.byte_len, expected_len);
                assert!(res.content.is_none());
                assert!(res.content_blob_id.is_none());
            }
            other => panic!("{path} 超限返回异常：{other:?}"),
        }
    }

    // 4. 含 NUL 与非法 UTF-8 返回 isBinary: true 且零正文泄漏。
    for bin_path in ["bin_nul.dat", "bad_utf8.dat"] {
        match owner_client
            .send_command(CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
                session_id: sid.clone(),
                path: bin_path.to_owned(),
                include_base: false,
            }))
            .await
        {
            Ok(CommandResponse::WorkspaceReadFile(res)) => {
                assert!(res.is_binary, "{bin_path} 必须标记二进制");
                assert!(!res.exceeds_size_limit);
                assert!(res.content.is_none());
                assert!(res.content_blob_id.is_none());
            }
            other => panic!("{bin_path} 二进制检测异常：{other:?}"),
        }
    }

    // 验证 HEAD 基线侧为二进制时同样安全标记 isBinary: true。
    let git_repo = tmp.sub("git_base_bin");
    init_local_git_repo(&git_repo);
    fs::write(git_repo.join("mutate.dat"), [0_u8, 1, 2, 3]).expect("write bin head");
    run_git(&git_repo, &["add", "."]);
    run_git(&git_repo, &["commit", "-m", "bin head"]);
    fs::write(git_repo.join("mutate.dat"), "now valid utf8 text\n").expect("overwrite utf8");
    let git_sid = create_workspace_session(&mut owner_client, &git_repo).await;
    match owner_client
        .send_command(CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
            session_id: git_sid,
            path: "mutate.dat".to_owned(),
            include_base: true,
        }))
        .await
    {
        Ok(CommandResponse::WorkspaceReadFile(res)) => {
            assert!(res.is_binary, "基线为二进制时必须安全标记 isBinary: true");
            assert!(res.content.is_none());
            assert!(res.base_content.is_none());
        }
        other => panic!("基线二进制检测异常：{other:?}"),
    }

    // 不存在会话验证。
    let missing = owner_client
        .send_command(CommandPayload::WorkspaceFilesList(
            WorkspaceFilesListParams {
                session_id: "sess-does-not-exist".to_owned(),
                changed_only: false,
                path_prefix: None,
            },
        ))
        .await;
    assert!(matches!(
        missing,
        Err((ContractErrorCategory::InvalidRequest, _))
    ));

    drop(owner_client);
    drop(remote_client);
    drop(notifier_client);
    host.shutdown().await;
}

#[test]
fn daem_031_managed_git_stats_non_git_fallback_heavy_skip_and_bounded_frame() {
    let tmp = TempTestDir::new("daem031-git-budget");
    let registry = ManagedProcessRegistry::new();
    let noop_blob = Arc::new(auriga_node::test_support::blob::NoopBlobLeasePort);
    let adapter = HostWorkspaceFsAdapter::new(Arc::clone(&registry), noop_blob);

    // 1. 真实临时 Git 仓库（保留原有 +4/-1 覆盖）：Modified(+4/-1)、Added(中文空格)、Deleted、重命名、二进制变更、重型目录、pathPrefix 段边界。
    let repo = tmp.sub("repo_main");
    init_local_git_repo(&repo);
    fs::create_dir_all(repo.join("src")).expect("src");
    fs::create_dir_all(repo.join("src_other")).expect("src_other");
    fs::create_dir_all(repo.join("docs")).expect("docs");
    fs::create_dir_all(repo.join("assets")).expect("assets");
    fs::write(repo.join("src/lib.rs"), "line1\nline2\nline3\n").expect("lib.rs");
    fs::write(repo.join("src/old_name.rs"), "fn old() {}\n").expect("old_name");
    fs::write(repo.join("src_other/keep.rs"), "pub fn keep() {}\n").expect("src_other");
    fs::write(repo.join("docs/old.md"), "to delete\n").expect("old.md");
    fs::write(repo.join("assets/logo.bin"), [0_u8, 1, 2, 3]).expect("logo.bin");
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "initial"]);

    // 制造变更：Modified (+4/-1)、Added（未跟踪中文空格）、Deleted、Rename、二进制更新、以及重型构建目录。
    fs::write(
        repo.join("src/lib.rs"),
        "line1\nchanged2\nadded_a\nadded_b\nadded_c\nline3\n",
    )
    .expect("modify lib.rs");
    fs::write(repo.join("src/新增 文件.rs"), "pub fn zh() {}\n").expect("zh file");
    fs::remove_file(repo.join("docs/old.md")).expect("delete old.md");
    run_git(&repo, &["mv", "src/old_name.rs", "src/new_name.rs"]);
    fs::write(repo.join("assets/logo.bin"), [0_u8, 9, 8, 7, 6]).expect("modify bin");

    fs::create_dir_all(repo.join("node_modules/pkg")).expect("nm");
    fs::write(
        repo.join("node_modules/pkg/index.js"),
        "module.exports = 1;\n",
    )
    .expect("nm js");
    fs::create_dir_all(repo.join("target/debug")).expect("target");
    fs::write(repo.join("target/debug/out.bin"), "build artifact").expect("target out");
    fs::create_dir_all(repo.join("dist")).expect("dist");
    fs::write(repo.join("dist/app.js"), "console.log(1);").expect("dist js");

    let repo_canon = repo.canonicalize().expect("canon repo");
    let list_all = adapter
        .list_files(&WorkspaceFilesListRequest {
            session_id: "s-git".to_owned(),
            canonical_workspace_path: repo_canon.to_string_lossy().into_owned(),
            changed_only: false,
            path_prefix: None,
        })
        .expect("list_all");
    assert_eq!(list_all.changes_available, Some(true));
    assert!(!list_all.truncated);

    let find = |p: &str| list_all.files.iter().find(|e| e.path == p).cloned();
    let lib_entry = find("src/lib.rs").expect("src/lib.rs present");
    assert_eq!(
        lib_entry.change_kind,
        Some(WorkspaceFileChangeKind::Modified)
    );
    assert_eq!(lib_entry.additions, Some(4));
    assert_eq!(lib_entry.deletions, Some(1));

    let zh_entry = find("src/新增 文件.rs").expect("zh file present");
    assert_eq!(zh_entry.change_kind, Some(WorkspaceFileChangeKind::Added));

    let del_entry = find("docs/old.md").expect("deleted file present");
    assert_eq!(
        del_entry.change_kind,
        Some(WorkspaceFileChangeKind::Deleted)
    );

    let ren_entry = find("src/new_name.rs").expect("renamed file present");
    assert_eq!(ren_entry.change_kind, Some(WorkspaceFileChangeKind::Added));

    let bin_entry = find("assets/logo.bin").expect("binary changed file present");
    assert_eq!(
        bin_entry.change_kind,
        Some(WorkspaceFileChangeKind::Modified)
    );
    assert_eq!(bin_entry.additions, None);
    assert_eq!(bin_entry.deletions, None);

    assert!(find("src_other/keep.rs").is_some());
    assert!(
        !list_all
            .files
            .iter()
            .any(|e| e.path.starts_with("node_modules/")
                || e.path.starts_with("target/")
                || e.path.starts_with("dist/")
                || e.path.contains(".git"))
    );

    // 验证 changedOnly + pathPrefix("src") 段边界匹配（绝不命中 src_other/keep.rs）。
    let list_src_changed = adapter
        .list_files(&WorkspaceFilesListRequest {
            session_id: "s-git".to_owned(),
            canonical_workspace_path: repo_canon.to_string_lossy().into_owned(),
            changed_only: true,
            path_prefix: Some("src".to_owned()),
        })
        .expect("list_src_changed");
    assert!(!list_src_changed.files.is_empty());
    assert!(
        list_src_changed
            .files
            .iter()
            .all(|e| e.path.starts_with("src/") && e.change_kind.is_some())
    );
    assert!(
        !list_src_changed
            .files
            .iter()
            .any(|e| e.path.starts_with("src_other/"))
    );

    // 1b. DAEM-031 验收正文精确 +3/-1 独立真实临时 Git 仓库样本（含中文/空格路径、段边界与控制帧预算验证）。
    let repo_exact = tmp.sub("repo_exact_3_1");
    init_local_git_repo(&repo_exact);
    fs::create_dir_all(repo_exact.join("src")).expect("exact src");
    fs::create_dir_all(repo_exact.join("src_other")).expect("exact src_other");
    fs::create_dir_all(repo_exact.join("docs")).expect("exact docs");
    fs::write(repo_exact.join("src/lib.rs"), "line1\nline2\nline3\n").expect("exact lib.rs");
    fs::write(repo_exact.join("src_other/keep.rs"), "pub fn keep() {}\n").expect("exact src_other");
    fs::write(repo_exact.join("docs/old.md"), "to delete\n").expect("exact old.md");
    run_git(&repo_exact, &["add", "."]);
    run_git(&repo_exact, &["commit", "-m", "initial exact 3-1"]);

    // 精确删 1 行（line2）、增 3 行（changed2/added_a/added_b）=> +3/-1。
    fs::write(
        repo_exact.join("src/lib.rs"),
        "line1\nchanged2\nadded_a\nadded_b\nline3\n",
    )
    .expect("exact modify +3/-1");
    fs::write(repo_exact.join("src/新增 文件.rs"), "pub fn zh() {}\n").expect("exact zh file");
    fs::remove_file(repo_exact.join("docs/old.md")).expect("exact delete old.md");

    let repo_exact_canon = repo_exact.canonicalize().expect("canon exact repo");
    let exact_res = adapter
        .list_files(&WorkspaceFilesListRequest {
            session_id: "s-git-exact".to_owned(),
            canonical_workspace_path: repo_exact_canon.to_string_lossy().into_owned(),
            changed_only: false,
            path_prefix: None,
        })
        .expect("exact list_files");
    assert_eq!(exact_res.changes_available, Some(true));
    assert!(!exact_res.truncated);
    let exact_lib = exact_res
        .files
        .iter()
        .find(|e| e.path == "src/lib.rs")
        .expect("exact src/lib.rs");
    assert_eq!(
        exact_lib.change_kind,
        Some(WorkspaceFileChangeKind::Modified)
    );
    assert_eq!(exact_lib.additions, Some(3), "精确样本必须为 +3");
    assert_eq!(exact_lib.deletions, Some(1), "精确样本必须为 -1");
    assert_eq!(
        exact_res
            .files
            .iter()
            .find(|e| e.path == "src/新增 文件.rs")
            .and_then(|e| e.change_kind),
        Some(WorkspaceFileChangeKind::Added)
    );
    assert_eq!(
        exact_res
            .files
            .iter()
            .find(|e| e.path == "docs/old.md")
            .and_then(|e| e.change_kind),
        Some(WorkspaceFileChangeKind::Deleted)
    );
    let exact_src = adapter
        .list_files(&WorkspaceFilesListRequest {
            session_id: "s-git-exact".to_owned(),
            canonical_workspace_path: repo_exact_canon.to_string_lossy().into_owned(),
            changed_only: true,
            path_prefix: Some("src".to_owned()),
        })
        .expect("exact src changed");
    assert_eq!(exact_src.files.len(), 2);
    assert!(
        exact_src
            .files
            .iter()
            .all(|e| e.path.starts_with("src/") && !e.path.starts_with("src_other/"))
    );
    let exact_frame = auriga_protocol::codec::encode_frame_bytes(&ServerFrame::CommandResult {
        request_id: "req-daem031-exact".to_owned(),
        outcome: auriga_protocol::CommandOutcome::Ok {
            response: auriga_protocol::CommandResponse::WorkspaceFilesList(exact_res),
        },
    })
    .expect("encode exact frame");
    assert!(
        exact_frame.len() < auriga_protocol::MAX_CONTROL_FRAME_BYTES,
        "编码控制帧必须严格小于 256 KiB 上限"
    );

    // 2. 子目录工作区映射（packages/core/）校验 status 与 diff --numstat 同步裁剪。
    let monorepo = tmp.sub("monorepo");
    init_local_git_repo(&monorepo);
    let sub_ws = monorepo.join("packages/core");
    fs::create_dir_all(sub_ws.join("src")).expect("sub src");
    fs::create_dir_all(monorepo.join("other")).expect("other");
    fs::write(sub_ws.join("src/mod.rs"), "pub fn a() {}\n").expect("sub mod");
    fs::write(monorepo.join("other/root.rs"), "pub fn b() {}\n").expect("other root");
    run_git(&monorepo, &["add", "."]);
    run_git(&monorepo, &["commit", "-m", "mono init"]);
    fs::write(
        sub_ws.join("src/mod.rs"),
        "pub fn a() {}\npub fn added() {}\n",
    )
    .expect("mod change");
    fs::write(monorepo.join("other/root.rs"), "pub fn b_mod() {}\n").expect("other change");

    let sub_list = adapter
        .list_files(&WorkspaceFilesListRequest {
            session_id: "s-mono".to_owned(),
            canonical_workspace_path: sub_ws.to_string_lossy().into_owned(),
            changed_only: true,
            path_prefix: None,
        })
        .expect("sub_list");
    assert_eq!(sub_list.files.len(), 1);
    assert_eq!(sub_list.files[0].path, "src/mod.rs");
    assert_eq!(
        sub_list.files[0].change_kind,
        Some(WorkspaceFileChangeKind::Modified)
    );
    assert_eq!(sub_list.files[0].additions, Some(1));
    assert_eq!(sub_list.files[0].deletions, Some(0));

    // 3. 无 HEAD 空 Git 仓库安全保留 Added 未跟踪文件。
    let empty_git = tmp.sub("empty_git");
    init_local_git_repo(&empty_git);
    fs::write(empty_git.join("first.txt"), "hello\n").expect("first.txt");
    let empty_res = adapter
        .list_files(&WorkspaceFilesListRequest {
            session_id: "s-empty".to_owned(),
            canonical_workspace_path: empty_git.to_string_lossy().into_owned(),
            changed_only: true,
            path_prefix: None,
        })
        .expect("empty_git");
    assert_eq!(empty_res.files.len(), 1);
    assert_eq!(empty_res.files[0].path, "first.txt");
    assert_eq!(
        empty_res.files[0].change_kind,
        Some(WorkspaceFileChangeKind::Added)
    );

    // 4. 非 Git 目录安全降级 + 深度限制（> 16 层跳过）+ changedOnly: true 空返回。
    let plain_dir = tmp.sub("plain_dir");
    fs::create_dir_all(plain_dir.join("node_modules/x")).expect("plain nm");
    fs::write(plain_dir.join("node_modules/x/a.js"), "1").expect("plain nm js");
    fs::write(plain_dir.join("top.txt"), "top").expect("top.txt");
    let mut deep = plain_dir.clone();
    for idx in 0..18 {
        deep = deep.join(format!("d{idx}"));
    }
    fs::create_dir_all(&deep).expect("deep dir");
    fs::write(deep.join("too_deep.txt"), "hidden").expect("too deep");

    let plain_all = adapter
        .list_files(&WorkspaceFilesListRequest {
            session_id: "s-plain".to_owned(),
            canonical_workspace_path: plain_dir.to_string_lossy().into_owned(),
            changed_only: false,
            path_prefix: None,
        })
        .expect("plain_all");
    assert!(plain_all.files.iter().any(|e| e.path == "top.txt"));
    assert!(
        !plain_all
            .files
            .iter()
            .any(|e| e.path.ends_with("too_deep.txt"))
    );
    assert!(
        !plain_all
            .files
            .iter()
            .any(|e| e.path.contains("node_modules"))
    );

    let plain_changed = adapter
        .list_files(&WorkspaceFilesListRequest {
            session_id: "s-plain".to_owned(),
            canonical_workspace_path: plain_dir.to_string_lossy().into_owned(),
            changed_only: true,
            path_prefix: None,
        })
        .expect("plain_changed");
    assert!(plain_changed.files.is_empty());
    assert_eq!(plain_changed.changes_available, Some(false));
    assert!(!plain_changed.truncated);

    // 5. 超预算大仓库（2,600 背景文件 + 变更文件）：优先 100% 保留变更文件并置 truncated: true，帧体积 < 256 KiB。
    let huge_repo = tmp.sub("huge_repo");
    init_local_git_repo(&huge_repo);
    fs::create_dir_all(huge_repo.join("bg")).expect("bg");
    for i in 0..2_600_usize {
        fs::write(huge_repo.join(format!("bg/file_{i:04}.txt")), "0").expect("write bg");
    }
    fs::write(huge_repo.join("bg/committed_mod.txt"), "before\n").expect("mod before");
    run_git(&huge_repo, &["add", "."]);
    run_git(&huge_repo, &["commit", "-m", "huge base"]);
    fs::write(huge_repo.join("bg/committed_mod.txt"), "after\nline2\n").expect("mod after");
    fs::write(huge_repo.join("zzz_added.txt"), "new\n").expect("added");

    let huge_res = adapter
        .list_files(&WorkspaceFilesListRequest {
            session_id: "s-huge".to_owned(),
            canonical_workspace_path: huge_repo.to_string_lossy().into_owned(),
            changed_only: false,
            path_prefix: None,
        })
        .expect("huge_res");
    assert!(huge_res.truncated);
    assert_eq!(huge_res.files.len(), 2_500);
    assert!(huge_res.total_count.is_some_and(|n| n >= 2_602));
    assert!(
        huge_res
            .files
            .iter()
            .any(|e| e.path == "bg/committed_mod.txt")
    );
    assert!(huge_res.files.iter().any(|e| e.path == "zzz_added.txt"));

    let encoded_huge = encode_frame_bytes(&ServerFrame::CommandResult {
        request_id: "req-huge".to_owned(),
        outcome: CommandOutcome::Ok {
            response: CommandResponse::WorkspaceFilesList(huge_res),
        },
    })
    .expect("encode huge frame");
    assert!(
        encoded_huge.len() < MAX_CONTROL_FRAME_BYTES,
        "工作区列表控制帧字节 {} 必须低于 256 KiB 硬上限",
        encoded_huge.len()
    );

    // 6. 受管 Git 子进程环境注入、超时强杀与超 4 MiB 输出强杀安全降级。
    let fake_git_dir = tmp.sub("fake_git_bin");
    fs::create_dir_all(&fake_git_dir).expect("fake git dir");
    let dump_file = tmp.sub("git_env_dump.txt");
    let fake_git_hang = compile_fake_git_binary(
        &fake_git_dir,
        "fake_git_hang",
        FakeGitMode::DumpThenHang(&dump_file),
    );
    let fake_git_flood =
        compile_fake_git_binary(&fake_git_dir, "fake_git_flood", FakeGitMode::Flood);

    // 首次单独核对环境。短截止可能在进程进入 main 前触发，不能依赖该次启动写入哨兵。
    let hang_adapter = HostWorkspaceFsAdapter::new(
        Arc::clone(&registry),
        Arc::new(auriga_node::test_support::blob::NoopBlobLeasePort),
    )
    .with_git_executable_override(&fake_git_hang);
    let request = WorkspaceFilesListRequest {
        session_id: "s-hang".to_owned(),
        canonical_workspace_path: repo_canon.to_string_lossy().into_owned(),
        changed_only: false,
        path_prefix: None,
    };
    let probe = hang_adapter.list_files(&request).expect("非零退出应降级");
    assert_eq!(probe.changes_available, Some(false));
    let dumped = fs::read_to_string(&dump_file).expect("read env dump");
    assert!(dumped.contains("GIT_OPTIONAL_LOCKS=0"));
    assert!(dumped.contains("GIT_TERMINAL_PROMPT=0"));
    assert!(dumped.contains("LC_ALL=C"));

    // 第二次使用同一程序挂起，检查截止确实生效且没有提前返回。
    let deadline = Duration::from_millis(120);
    let hang_adapter = hang_adapter.with_git_timeout(deadline);
    let t0 = Instant::now();
    let hang_res = hang_adapter
        .list_files(&request)
        .expect("超时必须安全降级而非错误崩溃");
    assert!(
        (deadline..Duration::from_secs(4)).contains(&t0.elapsed()),
        "超时回收必须在有界时间内返回：{:?}",
        t0.elapsed()
    );
    assert_eq!(hang_res.changes_available, Some(false));
    assert!(hang_res.files.iter().any(|e| e.path == "src/lib.rs"));

    // (b) 验证输出超 4 MiB 时立即强杀关闭管道并安全降级。
    let flood_adapter = HostWorkspaceFsAdapter::new(
        Arc::clone(&registry),
        Arc::new(auriga_node::test_support::blob::NoopBlobLeasePort),
    )
    .with_git_executable_override(&fake_git_flood)
    .with_git_timeout(Duration::from_secs(5));
    let t1 = Instant::now();
    let flood_res = flood_adapter
        .list_files(&WorkspaceFilesListRequest {
            session_id: "s-flood".to_owned(),
            canonical_workspace_path: repo_canon.to_string_lossy().into_owned(),
            changed_only: false,
            path_prefix: None,
        })
        .expect("超大输出必须安全降级");
    assert!(t1.elapsed() < Duration::from_secs(4));
    assert_eq!(
        fs::read(fake_git_flood.with_extension("limit")).unwrap(),
        b"ready"
    );
    assert_eq!(flood_res.changes_available, Some(false));
    assert!(flood_res.files.iter().any(|e| e.path == "src/lib.rs"));
}

/// 包装 `BlobLeasePort` 用于单测验证：第 `fail_on_call` 次 `stage_ephemeral_blob` 注入失败，核验原子回滚。
struct FailSecondStageBlobPort {
    inner: Arc<dyn BlobLeasePort>,
    calls: std::sync::atomic::AtomicUsize,
}

impl BlobLeasePort for FailSecondStageBlobPort {
    fn stage_ephemeral_blob(
        &self,
        blob_id: &str,
        owner_client_id: &str,
        media_type: &str,
        bytes: &[u8],
        expires_at_ms: i64,
    ) -> Result<StagedBlobInfo, ContractErrorCategory> {
        let n = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if n == 1 {
            return Err(ContractErrorCategory::InternalUnavailable);
        }
        self.inner
            .stage_ephemeral_blob(blob_id, owner_client_id, media_type, bytes, expires_at_ms)
    }

    fn claim_for_session(
        &self,
        blob_ids: &[String],
        root_session_id: &str,
        owner_client_id: &str,
        now_ms: i64,
    ) -> Result<Vec<StagedBlobInfo>, ContractErrorCategory> {
        self.inner
            .claim_for_session(blob_ids, root_session_id, owner_client_id, now_ms)
    }

    fn claim_for_input(
        &self,
        blob_ids: &[String],
        root_session_id: &str,
        owner_client_id: &str,
        permit: auriga_node::test_support::blob::InputClaim,
    ) -> Result<Vec<StagedBlobInfo>, ContractErrorCategory> {
        self.inner
            .claim_for_input(blob_ids, root_session_id, owner_client_id, permit)
    }

    fn release_ephemeral(
        &self,
        blob_id: &str,
        owner_client_id: &str,
    ) -> Result<(), ContractErrorCategory> {
        self.inner.release_ephemeral(blob_id, owner_client_id)
    }

    fn release_owner_leases(&self, owner_client_id: &str) -> Result<usize, ContractErrorCategory> {
        self.inner.release_owner_leases(owner_client_id)
    }

    fn purge_expired(&self, now_ms: i64) -> Result<usize, ContractErrorCategory> {
        self.inner.purge_expired(now_ms)
    }

    fn put_session_readonly_blob(
        &self,
        blob_id: &str,
        root_session_id: &str,
        media_type: &str,
        bytes: &[u8],
    ) -> Result<StagedBlobInfo, ContractErrorCategory> {
        self.inner
            .put_session_readonly_blob(blob_id, root_session_id, media_type, bytes)
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn daem_032_adaptive_inline_vs_ws_blob_shared_read_isolation_gc_and_zero_log_leak() {
    let tmp = TempTestDir::new("daem032-blob-gc");
    let paths = build_isolated_paths(&tmp);
    fs::create_dir_all(&paths.log_dir).expect("create log dir");

    // 尽量提前初始化一次全局轮转日志捕获器（若进程内其他测试已安装全局订阅器，同时额外校验实际落盘目录与直接构造的轮转日志）。
    let log_guard = init_host_logging(
        RotatingLogConfig {
            dir: paths.log_dir.clone(),
            file_name: "auriga.log".to_owned(),
            max_file_bytes: 512,
            retention_days: 7,
            max_rotated_files: 6,
        },
        false,
        Some("debug"),
    );

    let workspace = tmp.sub("AURIGA_B07_SECRET_WORKSPACE_DIR");
    init_local_git_repo(&workspace);

    let secret_inline = "AURIGA_B07_INLINE_SECRET_112233";
    let secret_curr_blob = "AURIGA_B07_CURRENT_BLOB_SECRET_445566";
    let secret_base_blob = "AURIGA_B07_BASE_BLOB_SECRET_778899";
    let secret_rel_path = "src/AURIGA_B07_SECRET_FILE_PATH.rs";

    fs::create_dir_all(workspace.join("src")).expect("src");
    fs::write(
        workspace.join("src/small.rs"),
        format!("pub const S: &str = \"{secret_inline}\";\n"),
    )
    .expect("write small.rs");

    let exact_128k = "a".repeat(WORKSPACE_READ_FILE_INLINE_MAX_BYTES);
    fs::write(workspace.join("exact_128k.txt"), &exact_128k).expect("write exact 128k");

    let over_128k = "b".repeat(WORKSPACE_READ_FILE_INLINE_MAX_BYTES + 1);
    fs::write(workspace.join("over_128k.txt"), &over_128k).expect("write over 128k");

    // 高 JSON 转义膨胀文本：原始仅 120 KiB（< 128 KiB），但全为双引号，JSON 转义后 > 240 KiB。
    let escaped_120k = "\"".repeat(120 * 1024);
    fs::write(workspace.join("escaped_120k.txt"), &escaped_120k).expect("write escaped 120k");

    let mut base_220k = format!("// {secret_base_blob}\n");
    base_220k.push_str(&"B".repeat(220 * 1024 - base_220k.len()));
    fs::write(workspace.join(secret_rel_path), &base_220k).expect("write base 220k");

    let del_small_base = "small deleted head content\n";
    fs::write(workspace.join("deleted_small.txt"), del_small_base).expect("del small");
    let del_large_base = "D".repeat(160 * 1024);
    fs::write(workspace.join("deleted_large.txt"), &del_large_base).expect("del large");

    run_git(&workspace, &["add", "."]);
    run_git(&workspace, &["commit", "-m", "base commit"]);

    let mut curr_220k = format!("// {secret_curr_blob}\n");
    curr_220k.push_str(&"C".repeat(220 * 1024 - curr_220k.len()));
    fs::write(workspace.join(secret_rel_path), &curr_220k).expect("write curr 220k");
    fs::remove_file(workspace.join("deleted_small.txt")).expect("remove del_small");
    fs::remove_file(workspace.join("deleted_large.txt")).expect("remove del_large");

    // 启动真实 HeadlessHost（配置极短后台 purge 周期以验证真实 GC，并保持独立目录隔离）。
    let mut cfg = HeadlessHostConfig::for_paths(paths.clone()).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.trusted_desktop_executables = Some(Vec::new());
    cfg.ephemeral_blob_purge_interval = Duration::from_millis(25);
    cfg.probe_harness = Some(Arc::new(ProbeHarnessPort::new()));

    let host = HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start host");

    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create_workspace_session(&mut client, &workspace).await;

    // 1. 小文件与恰好 131,072 字节边界内联返回，零 ws-* 落盘。
    let small_res = match client
        .send_command(CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
            session_id: sid.clone(),
            path: "src/small.rs".to_owned(),
            include_base: true,
        }))
        .await
    {
        Ok(CommandResponse::WorkspaceReadFile(r)) => r,
        other => panic!("small.rs 读取失败：{other:?}"),
    };
    assert!(
        small_res
            .content
            .as_deref()
            .is_some_and(|s| s.contains(secret_inline))
    );
    assert!(small_res.content_blob_id.is_none());
    assert!(small_res.base_content_blob_id.is_none());

    let exact_res = match client
        .send_command(CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
            session_id: sid.clone(),
            path: "exact_128k.txt".to_owned(),
            include_base: false,
        }))
        .await
    {
        Ok(CommandResponse::WorkspaceReadFile(r)) => r,
        other => panic!("exact_128k 读取失败：{other:?}"),
    };
    assert_eq!(exact_res.content.as_deref(), Some(exact_128k.as_str()));
    assert!(exact_res.content_blob_id.is_none());

    // 2. 131,073 字节、高 JSON 转义膨胀 120 KiB 以及双份各 220 KiB（共 440 KiB）自动走 ws-* Blob 旁路。
    let over_res = match client
        .send_command(CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
            session_id: sid.clone(),
            path: "over_128k.txt".to_owned(),
            include_base: false,
        }))
        .await
    {
        Ok(CommandResponse::WorkspaceReadFile(r)) => r,
        other => panic!("over_128k 读取失败：{other:?}"),
    };
    assert!(over_res.content.is_none());
    assert!(
        over_res
            .content_blob_id
            .as_deref()
            .is_some_and(|id| id.starts_with("ws-"))
    );

    let escaped_res = match client
        .send_command(CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
            session_id: sid.clone(),
            path: "escaped_120k.txt".to_owned(),
            include_base: false,
        }))
        .await
    {
        Ok(CommandResponse::WorkspaceReadFile(r)) => r,
        other => panic!("escaped_120k 读取失败：{other:?}"),
    };
    assert!(
        escaped_res.content.is_none(),
        "高 JSON 转义膨胀边界文本必须自动切换 ws-* 旁路防止破 256 KiB 帧上限"
    );
    let escaped_blob_id = escaped_res
        .content_blob_id
        .clone()
        .expect("escaped_120k blob id");
    assert!(escaped_blob_id.starts_with("ws-"));

    let large_diff = match client
        .send_command(CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
            session_id: sid.clone(),
            path: secret_rel_path.to_owned(),
            include_base: true,
        }))
        .await
    {
        Ok(CommandResponse::WorkspaceReadFile(r)) => r,
        other => panic!("large_diff 读取失败：{other:?}"),
    };
    assert!(large_diff.content.is_none());
    assert!(large_diff.base_content.is_none());
    let curr_blob_id = large_diff
        .content_blob_id
        .clone()
        .expect("curr ws-* blob_id");
    let base_blob_id = large_diff
        .base_content_blob_id
        .clone()
        .expect("base ws-* blob_id");
    assert!(curr_blob_id.starts_with("ws-"));
    assert!(base_blob_id.starts_with("ws-"));

    // 实际编码帧远低于 256 KiB 硬上限。
    let encoded_large_diff = encode_frame_bytes(&ServerFrame::CommandResult {
        request_id: "req-large-diff".to_owned(),
        outcome: CommandOutcome::Ok {
            response: CommandResponse::WorkspaceReadFile(large_diff),
        },
    })
    .expect("encode large diff frame");
    assert!(encoded_large_diff.len() < 4 * 1024);

    // 3. 已删除文件 includeBase: true 支持小文本与大文本（空当前文本 Some("") 不写 0 字节 Blob）。
    let del_small_res = match client
        .send_command(CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
            session_id: sid.clone(),
            path: "deleted_small.txt".to_owned(),
            include_base: true,
        }))
        .await
    {
        Ok(CommandResponse::WorkspaceReadFile(r)) => r,
        other => panic!("deleted_small 读取失败：{other:?}"),
    };
    assert_eq!(del_small_res.content.as_deref(), Some(""));
    assert_eq!(del_small_res.base_content.as_deref(), Some(del_small_base));
    assert!(del_small_res.content_blob_id.is_none());
    assert!(del_small_res.base_content_blob_id.is_none());

    let del_large_res = match client
        .send_command(CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
            session_id: sid.clone(),
            path: "deleted_large.txt".to_owned(),
            include_base: true,
        }))
        .await
    {
        Ok(CommandResponse::WorkspaceReadFile(r)) => r,
        other => panic!("deleted_large 读取失败：{other:?}"),
    };
    assert_eq!(del_large_res.content.as_deref(), Some(""));
    assert!(del_large_res.content_blob_id.is_none());
    assert!(del_large_res.base_content.is_none());
    let del_base_blob = del_large_res
        .base_content_blob_id
        .clone()
        .expect("deleted large base blob");
    assert!(del_base_blob.starts_with("ws-"));

    // 4. 共享 Blob 下行读取端点（桌面与远程共用核心）正常读取 ws-*（全量 200 & Range 206），并仍隔离 tz-*。
    match read_blob_range_from_dir(&paths.blobs_dir, &curr_blob_id, None).expect("read curr blob") {
        BlobReadOutcome::Found {
            status,
            content_type,
            body,
            ..
        } => {
            assert_eq!(status, 200);
            assert_eq!(content_type, "text/plain; charset=utf-8");
            assert_eq!(body, curr_220k.as_bytes());
        }
        other => panic!("读取 curr ws-* Blob 失败：{other:?}"),
    }
    match read_blob_range_from_dir(&paths.blobs_dir, &base_blob_id, Some("bytes=0-31"))
        .expect("read base range")
    {
        BlobReadOutcome::Found {
            status,
            content_type,
            content_range,
            body,
        } => {
            assert_eq!(status, 206);
            assert_eq!(content_type, "text/plain; charset=utf-8");
            assert!(
                content_range
                    .as_deref()
                    .is_some_and(|r| r.starts_with("bytes 0-31/"))
            );
            assert_eq!(body, &base_220k.as_bytes()[..32]);
        }
        other => panic!("Range 读取 base ws-* 失败：{other:?}"),
    }
    match read_blob_range_from_dir(&paths.blobs_dir, &escaped_blob_id, None).expect("read escaped")
    {
        BlobReadOutcome::Found { body, .. } => assert_eq!(body, escaped_120k.as_bytes()),
        other => panic!("读取 escaped ws-* 失败：{other:?}"),
    }
    assert_eq!(
        read_blob_range_from_dir(
            &paths.blobs_dir,
            "tz-0123456789abcdef0123456789abcdef",
            None
        )
        .expect("tz check"),
        BlobReadOutcome::NotFound
    );

    // 5. 客户端尝试对 ws-* 进行会话转正或释放被拒绝，且客户端断连清理不误删 ws-*。
    let claim_err = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "attempt hijack ws blob".to_owned(),
            attachment_blob_ids: vec![curr_blob_id.clone()],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await;
    assert!(
        matches!(claim_err, Err((ContractErrorCategory::InvalidRequest, _))),
        "客户端越权认领 ws-* 必须返回 InvalidRequest，实际：{claim_err:?}"
    );
    let rel_err = client
        .send_command(CommandPayload::BlobLeaseRelease(BlobLeaseReleaseParams {
            blob_id: curr_blob_id.clone(),
        }))
        .await;
    assert!(
        matches!(rel_err, Err((ContractErrorCategory::InvalidRequest, _))),
        "客户端越权释放 ws-* 必须返回 InvalidRequest，实际：{rel_err:?}"
    );

    // 同时捕获一个越界错误响应验证公开错误消息本身零泄漏路径金丝雀。
    let traversal_err = client
        .send_command(CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
            session_id: sid.clone(),
            path: "../AURIGA_B07_SECRET_FILE_PATH".to_owned(),
            include_base: false,
        }))
        .await;
    let err_text = match traversal_err {
        Err((ContractErrorCategory::InvalidRequest, msg)) => msg,
        other => panic!("越界路径必须被拒：{other:?}"),
    };
    drop(client);
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(matches!(
        read_blob_range_from_dir(&paths.blobs_dir, &curr_blob_id, None).expect("after disconnect"),
        BlobReadOutcome::Found { .. }
    ));

    // 6. 短 TTL 到期后经宿主周期清理自动 GC 至 NotFound，并校验部分写入失败原子回滚。
    let short_adapter = HostWorkspaceFsAdapter::new(
        Arc::clone(host.process_registry()),
        Arc::clone(host.blob_lease_adapter()) as Arc<dyn BlobLeasePort>,
    )
    .with_ws_blob_ttl(Duration::from_millis(80));
    let workspace_canon = workspace.canonicalize().expect("canon ws");
    let short_res = short_adapter
        .read_file(&WorkspaceReadFileRequest {
            session_id: sid.clone(),
            canonical_workspace_path: workspace_canon.to_string_lossy().into_owned(),
            path: secret_rel_path.to_owned(),
            include_base: false,
        })
        .expect("short ttl read");
    let short_blob = short_res.content_blob_id.expect("short ws blob");
    assert!(matches!(
        read_blob_range_from_dir(&paths.blobs_dir, &short_blob, None).expect("before gc"),
        BlobReadOutcome::Found { .. }
    ));

    // 轮询等待宿主后台 purge_expired 自动清除。
    let gc_deadline = Instant::now() + Duration::from_secs(3);
    let mut gc_cleared = false;
    while Instant::now() < gc_deadline {
        if read_blob_range_from_dir(&paths.blobs_dir, &short_blob, None).expect("poll gc")
            == BlobReadOutcome::NotFound
        {
            gc_cleared = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(gc_cleared, "到期 ws-* Blob 必须被宿主周期 GC 自动回收");
    assert!(
        !blob_file_path(&paths.blobs_dir, &short_blob)
            .expect("blob path")
            .exists()
    );

    // 验证双份写入部分失败时首份 ws-* 立即原子回滚清除。
    let fail_second_port = Arc::new(FailSecondStageBlobPort {
        inner: Arc::clone(host.blob_lease_adapter()) as Arc<dyn BlobLeasePort>,
        calls: std::sync::atomic::AtomicUsize::new(0),
    });
    let rollback_adapter =
        HostWorkspaceFsAdapter::new(Arc::clone(host.process_registry()), fail_second_port);
    let before_ws_files = count_ws_blobs(&paths.blobs_dir);
    let rb_err = rollback_adapter.read_file(&WorkspaceReadFileRequest {
        session_id: sid,
        canonical_workspace_path: workspace_canon.to_string_lossy().into_owned(),
        path: secret_rel_path.to_owned(),
        include_base: true,
    });
    assert_eq!(
        rb_err.err(),
        Some(ContractErrorCategory::InternalUnavailable)
    );
    let after_ws_files = count_ws_blobs(&paths.blobs_dir);
    assert_eq!(
        after_ws_files, before_ws_files,
        "双份写入第二份失败时，第一份 ws-* 必须立即回滚不留孤儿"
    );

    // 7. 停机并关闭轮转日志句柄后扫描日志目录与错误文本，确认零泄露金丝雀路径与三段源码正文。
    host.shutdown().await;
    log_guard.close_and_disable();
    let forbidden = [
        "AURIGA_B07_SECRET_WORKSPACE_DIR",
        "AURIGA_B07_SECRET_FILE_PATH",
        secret_inline,
        secret_curr_blob,
        secret_base_blob,
    ];
    for secret in forbidden {
        assert!(
            !err_text.contains(secret),
            "公开错误消息不得泄漏敏感样本：{secret}"
        );
    }
    assert_dir_zero_secret_occurrences(&paths.log_dir, &forbidden);
}

#[tokio::test]
async fn host_list_directories_supports_local_remote_tilde_and_blocks_notifier_and_file_reads() {
    let temp = TempTestDir::new("host-list-dirs");
    let browse_root = temp.sub("AURIGA_356_SECRET_ROOT");
    let repo_dir = browse_root.join("repo-alpha");
    let wt_dir = browse_root.join("repo-wt");
    let plain_dir = browse_root.join("plain-folder");
    let hidden_dir = browse_root.join(".hidden-folder");
    fs::create_dir_all(repo_dir.join(".git")).expect("create .git dir");
    fs::create_dir_all(&wt_dir).expect("create wt dir");
    fs::write(
        wt_dir.join(".git"),
        "gitdir: ../repo-alpha/.git/worktrees/wt\n",
    )
    .expect("create worktree .git file");
    fs::create_dir_all(&plain_dir).expect("create plain dir");
    fs::create_dir_all(&hidden_dir).expect("create hidden dir");

    let secret_file_body = "AURIGA_356_SECRET_FILE_BODY_MUST_NEVER_BE_READ";
    let secret_file = browse_root.join("secret_notes.txt");
    fs::write(&secret_file, secret_file_body).expect("write secret file");

    let paths = build_isolated_paths(&temp);
    paths.prepare_storage_dirs().expect("prepare storage");
    let log_guard = init_host_logging(
        RotatingLogConfig::for_dir(paths.log_dir.clone()),
        false,
        Some("debug"),
    );

    let mut cfg = HeadlessHostConfig::for_paths(paths.clone()).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.trusted_desktop_executables = Some(Vec::new());
    cfg.probe_harness = Some(Arc::new(ProbeHarnessPort::new()));
    let host = HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start host");

    let mut owner_client = InProcessProtocolClient::connect_local_owner(&host).await;
    let remote_grant = admit_remote_client_grant(&host, "dev-356-client");
    let mut remote_client = InProcessProtocolClient::connect_pre_authorized(
        &host,
        remote_grant,
        ClientKind::RemoteSessionClient,
        AccessScope::RemoteClient,
    )
    .await;

    let notifier_grant = {
        let trust = host.trust_gate();
        let local = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &auriga_node::test_support::LocalPeerEvidence::InProcessChannel,
            )
            .expect("local admin");
        let admin = local.admin_token().expect("admin token");
        trust
            .approve_pairing(
                admin,
                auriga_node::test_support::PairedDevice {
                    device_id: "dev-356-notifier".to_owned(),
                    kind: auriga_node::test_support::PairedDeviceKind::Notifier {
                        notifier_scope_id: 356,
                    },
                    public_key: vec![9, 8, 7],
                },
            )
            .expect("approve notifier");
        trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteNotifierRelay),
                &auriga_protocol::DeviceAssertion {
                    device_id: "dev-356-notifier".to_owned(),
                    compact_jws: "valid-test-jws".to_owned(),
                },
            )
            .expect("admit notifier")
    };
    let mut notifier_client = InProcessProtocolClient::connect_pre_authorized(
        &host,
        notifier_grant,
        ClientKind::RemoteNotifierRelay,
        AccessScope::RemoteNotifier,
    )
    .await;

    // 1. LocalOwner 浏览默认起始目录及目标测试目录
    let default_res = match owner_client
        .send_command(CommandPayload::HostListDirectories(
            HostListDirectoriesParams { path: None },
        ))
        .await
        .expect("default host_list_directories")
    {
        CommandResponse::HostListDirectories(res) => res,
        other => panic!("意外响应：{other:?}"),
    };
    assert!(!default_res.current_path.is_empty());
    assert!(!default_res.roots.is_empty());

    let listed = match owner_client
        .send_command(CommandPayload::HostListDirectories(
            HostListDirectoriesParams {
                path: Some(browse_root.to_string_lossy().into_owned()),
            },
        ))
        .await
        .expect("list browse_root")
    {
        CommandResponse::HostListDirectories(res) => res,
        other => panic!("意外响应：{other:?}"),
    };
    assert!(listed.parent_path.is_some());
    assert!(!listed.truncated);
    let names: Vec<&str> = listed.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(
        names,
        vec!["plain-folder", "repo-alpha", "repo-wt", ".hidden-folder"]
    );
    let git_map: std::collections::HashMap<&str, bool> = listed
        .entries
        .iter()
        .map(|e| (e.name.as_str(), e.is_git_repo))
        .collect();
    assert_eq!(git_map.get("plain-folder"), Some(&false));
    assert_eq!(git_map.get("repo-alpha"), Some(&true));
    assert_eq!(git_map.get("repo-wt"), Some(&true));
    assert_eq!(git_map.get(".hidden-folder"), Some(&false));

    // 2. 验证 `~` 展开在 host_list_directories 与 session_create 均生效
    if let Some(home) = auriga_platform::paths::resolve_user_home_dir() {
        let tilde_sub_name = format!(".auriga-e2e-tilde-{}", std::process::id());
        let tilde_sub_path = home.join(&tilde_sub_name);
        if fs::create_dir(&tilde_sub_path).is_ok() {
            let tilde_arg = format!("~/{tilde_sub_name}");
            let tilde_res = match owner_client
                .send_command(CommandPayload::HostListDirectories(
                    HostListDirectoriesParams {
                        path: Some(tilde_arg.clone()),
                    },
                ))
                .await
                .expect("tilde host_list_directories")
            {
                CommandResponse::HostListDirectories(res) => res,
                other => panic!("意外响应：{other:?}"),
            };
            let expected_canon =
                auriga_platform::paths::canonicalize_workspace_path(&tilde_sub_path)
                    .expect("canon tilde dir");
            assert_eq!(tilde_res.current_path, expected_canon.to_string_lossy());

            let created = match owner_client
                .send_command(CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: tilde_arg,
                    harness_id: "mock".to_owned(),
                    title: Some("Tilde Session".to_owned()),
                    model: None,
                    permission_mode: None,
                    use_worktree: Some(false),
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }))
                .await
                .expect("session_create with tilde")
            {
                CommandResponse::SessionCreate(res) => res,
                other => panic!("意外响应：{other:?}"),
            };
            let listed_sessions = match owner_client
                .send_command(CommandPayload::SessionList(SessionListParams {
                    include_archived: false,
                }))
                .await
                .expect("session_list")
            {
                CommandResponse::SessionList(res) => res,
                other => panic!("意外响应：{other:?}"),
            };
            let created_summary = listed_sessions
                .sessions
                .iter()
                .find(|s| s.session_id == created.session_id)
                .expect("新建会话应出现在 session_list");
            assert_eq!(
                created_summary.workspace_path,
                expected_canon.to_string_lossy()
            );
            let _ = fs::remove_dir(&tilde_sub_path);
        }
    }

    // 3. 非法路径/普通文件/控制字符返回 InvalidRequest
    for bad in [
        browse_root
            .join("does-not-exist")
            .to_string_lossy()
            .into_owned(),
        secret_file.to_string_lossy().into_owned(),
        format!("{}\0bad", browse_root.display()),
    ] {
        let err = owner_client
            .send_command(CommandPayload::HostListDirectories(
                HostListDirectoriesParams { path: Some(bad) },
            ))
            .await;
        assert!(
            matches!(err, Err((ContractErrorCategory::InvalidRequest, _))),
            "非法目录路径必须返回 InvalidRequest：{err:?}"
        );
    }

    // 4. RemoteClient 放行，RemoteNotifier 与 LocalAdmin 被拒 Unauthorized
    let remote_res = remote_client
        .send_command(CommandPayload::HostListDirectories(
            HostListDirectoriesParams {
                path: Some(browse_root.to_string_lossy().into_owned()),
            },
        ))
        .await;
    assert!(
        matches!(remote_res, Ok(CommandResponse::HostListDirectories(_))),
        "RemoteClient 必须允许浏览宿主机目录：{remote_res:?}"
    );

    let notifier_err = notifier_client
        .send_command(CommandPayload::HostListDirectories(
            HostListDirectoriesParams { path: None },
        ))
        .await;
    assert!(
        matches!(notifier_err, Err((ContractErrorCategory::Unauthorized, _))),
        "RemoteNotifier 必须被拒绝浏览宿主机目录：{notifier_err:?}"
    );

    let endpoint = host.endpoint().clone();
    tokio::task::spawn_blocking(move || {
        let mut stream = LocalOwnerStream::connect(&endpoint).expect("connect IPC");
        write_frame(
            &mut stream,
            &ClientFrame::Hello {
                hello: HelloFrame::current(ClientKind::LocalAdminCli),
                device_assertion: None,
            },
        )
        .expect("write hello");
        let _welcome = read_frame::<_, ServerFrame>(&mut stream).expect("read welcome");
        write_frame(
            &mut stream,
            &ClientFrame::Command {
                request_id: "admin-host-list-dirs".to_owned(),
                command: CommandPayload::HostListDirectories(HostListDirectoriesParams {
                    path: None,
                }),
            },
        )
        .expect("write admin list dirs");
        let resp = read_frame::<_, ServerFrame>(&mut stream).expect("read admin list dirs");
        assert!(matches!(
            resp,
            ServerFrame::CommandResult {
                outcome: CommandOutcome::Err {
                    category: ContractErrorCategory::Unauthorized,
                    ..
                },
                ..
            }
        ));
    })
    .await
    .expect("IPC admin check");

    drop(owner_client);
    drop(remote_client);
    drop(notifier_client);
    host.shutdown().await;
    log_guard.close_and_disable();
    assert_dir_zero_secret_occurrences(
        &paths.log_dir,
        &[
            "AURIGA_356_SECRET_ROOT",
            secret_file_body,
            "secret_notes.txt",
        ],
    );
}

#[tokio::test]
async fn host_create_directory_supports_local_remote_tilde_validation_conflict_and_rbac_with_zero_log_leak()
 {
    let temp = TempTestDir::new("host-create-dir");
    let parent_root = temp.sub("AURIGA_388_SECRET_PARENT");
    fs::create_dir_all(&parent_root).expect("create parent_root");
    let existing_file = parent_root.join("existing-file.txt");
    fs::write(&existing_file, "occupied").expect("write existing file");
    let existing_dir = parent_root.join("already-exists");
    fs::create_dir_all(&existing_dir).expect("create existing_dir");

    let paths = build_isolated_paths(&temp);
    paths.prepare_storage_dirs().expect("prepare storage");
    let log_guard = init_host_logging(
        RotatingLogConfig::for_dir(paths.log_dir.clone()),
        false,
        Some("debug"),
    );

    let mut cfg = HeadlessHostConfig::for_paths(paths.clone()).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.trusted_desktop_executables = Some(Vec::new());
    cfg.probe_harness = Some(Arc::new(ProbeHarnessPort::new()));
    let host = HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start host");

    let mut owner_client = InProcessProtocolClient::connect_local_owner(&host).await;
    let remote_grant = admit_remote_client_grant(&host, "dev-388-client");
    let mut remote_client = InProcessProtocolClient::connect_pre_authorized(
        &host,
        remote_grant,
        ClientKind::RemoteSessionClient,
        AccessScope::RemoteClient,
    )
    .await;

    let notifier_grant = {
        let trust = host.trust_gate();
        let local = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &auriga_node::test_support::LocalPeerEvidence::InProcessChannel,
            )
            .expect("local admin");
        let admin = local.admin_token().expect("admin token");
        trust
            .approve_pairing(
                admin,
                auriga_node::test_support::PairedDevice {
                    device_id: "dev-388-notifier".to_owned(),
                    kind: auriga_node::test_support::PairedDeviceKind::Notifier {
                        notifier_scope_id: 388,
                    },
                    public_key: vec![3, 8, 8],
                },
            )
            .expect("approve notifier");
        trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteNotifierRelay),
                &auriga_protocol::DeviceAssertion {
                    device_id: "dev-388-notifier".to_owned(),
                    compact_jws: "valid-test-jws".to_owned(),
                },
            )
            .expect("admit notifier")
    };
    let mut notifier_client = InProcessProtocolClient::connect_pre_authorized(
        &host,
        notifier_grant,
        ClientKind::RemoteNotifierRelay,
        AccessScope::RemoteNotifier,
    )
    .await;

    let parent_canon =
        auriga_platform::paths::canonicalize_workspace_path(&parent_root).expect("canon parent");
    let parent_str = parent_canon.to_string_lossy().into_owned();

    // 1. LocalOwner 创建单层子目录，立即可被 host_list_directories 枚举并可用于 session_create
    let local_name = "AURIGA_388_SECRET_NEWDIR_中文";
    let local_created = match owner_client
        .send_command(CommandPayload::HostCreateDirectory(
            HostCreateDirectoryParams {
                parent_path: parent_str.clone(),
                name: local_name.to_owned(),
            },
        ))
        .await
        .expect("local owner create dir")
    {
        CommandResponse::HostCreateDirectory(res) => res,
        other => panic!("意外响应：{other:?}"),
    };
    assert_eq!(local_created.name, local_name);
    assert_eq!(local_created.parent_path, parent_str);
    assert!(Path::new(&local_created.path).is_dir());

    let listed = match owner_client
        .send_command(CommandPayload::HostListDirectories(
            HostListDirectoriesParams {
                path: Some(parent_str.clone()),
            },
        ))
        .await
        .expect("list after create")
    {
        CommandResponse::HostListDirectories(res) => res,
        other => panic!("意外响应：{other:?}"),
    };
    assert!(listed.entries.iter().any(|e| e.name == local_name));

    let created_session = match owner_client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: local_created.path.clone(),
            harness_id: "mock".to_owned(),
            title: Some("DAEM-037 Created Dir Session".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: Some(false),
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("session_create on newly created dir")
    {
        CommandResponse::SessionCreate(res) => res,
        other => panic!("意外响应：{other:?}"),
    };
    assert!(!created_session.session_id.is_empty());

    // 2. RemoteClient 远程通道创建单层目录成功
    let remote_name = "AURIGA_388_REMOTE_DIR";
    let remote_created = match remote_client
        .send_command(CommandPayload::HostCreateDirectory(
            HostCreateDirectoryParams {
                parent_path: parent_str.clone(),
                name: remote_name.to_owned(),
            },
        ))
        .await
        .expect("remote client create dir")
    {
        CommandResponse::HostCreateDirectory(res) => res,
        other => panic!("意外响应：{other:?}"),
    };
    assert_eq!(remote_created.name, remote_name);
    assert!(Path::new(&remote_created.path).is_dir());

    // 3. `~` 家目录展开下创建单层目录与收尾清理
    if let Some(home) = auriga_platform::paths::resolve_user_home_dir() {
        let tilde_parent_name = format!(".auriga-388-tilde-parent-{}", std::process::id());
        let tilde_parent_path = home.join(&tilde_parent_name);
        if fs::create_dir(&tilde_parent_path).is_ok() {
            let tilde_parent_arg = format!("~/{tilde_parent_name}");
            let tilde_child = "AURIGA_388_TILDE_CHILD";
            let tilde_res = match owner_client
                .send_command(CommandPayload::HostCreateDirectory(
                    HostCreateDirectoryParams {
                        parent_path: tilde_parent_arg,
                        name: tilde_child.to_owned(),
                    },
                ))
                .await
                .expect("create dir under tilde parent")
            {
                CommandResponse::HostCreateDirectory(res) => res,
                other => panic!("意外响应：{other:?}"),
            };
            assert!(Path::new(&tilde_res.path).is_dir());
            let _ = fs::remove_dir_all(&tilde_parent_path);
        }
    }

    // 4. 非法名称、跨平台保留设备名、重名目录、同名文件占位与非法父目录拦截
    let long_name = "x".repeat(256);
    for (bad_name, expected_msg) in [
        (
            "",
            HostCreateDirectoryError::InvalidDirectoryName.public_message(),
        ),
        (
            "   ",
            HostCreateDirectoryError::InvalidDirectoryName.public_message(),
        ),
        (
            ".",
            HostCreateDirectoryError::InvalidDirectoryName.public_message(),
        ),
        (
            "..",
            HostCreateDirectoryError::InvalidDirectoryName.public_message(),
        ),
        (
            "nested/child",
            HostCreateDirectoryError::InvalidDirectoryName.public_message(),
        ),
        (
            r"nested\child",
            HostCreateDirectoryError::InvalidDirectoryName.public_message(),
        ),
        (
            "bad\0name",
            HostCreateDirectoryError::InvalidDirectoryName.public_message(),
        ),
        (
            "bad:ads",
            HostCreateDirectoryError::InvalidDirectoryName.public_message(),
        ),
        (
            "CON",
            HostCreateDirectoryError::InvalidDirectoryName.public_message(),
        ),
        (
            "nul.txt",
            HostCreateDirectoryError::InvalidDirectoryName.public_message(),
        ),
        (
            "COM1",
            HostCreateDirectoryError::InvalidDirectoryName.public_message(),
        ),
        (
            "trailing.",
            HostCreateDirectoryError::InvalidDirectoryName.public_message(),
        ),
        (
            "trailing ",
            HostCreateDirectoryError::InvalidDirectoryName.public_message(),
        ),
        (
            long_name.as_str(),
            HostCreateDirectoryError::InvalidDirectoryName.public_message(),
        ),
        (
            "already-exists",
            HostCreateDirectoryError::AlreadyExists.public_message(),
        ),
        (
            "existing-file.txt",
            HostCreateDirectoryError::AlreadyExists.public_message(),
        ),
    ] {
        let err = owner_client
            .send_command(CommandPayload::HostCreateDirectory(
                HostCreateDirectoryParams {
                    parent_path: parent_str.clone(),
                    name: bad_name.to_owned(),
                },
            ))
            .await;
        match err {
            Err((ContractErrorCategory::InvalidRequest, msg)) => {
                assert_eq!(msg, expected_msg, "错误文案不匹配：{bad_name:?}");
                assert!(!msg.contains("AURIGA_388_SECRET_PARENT"));
                if !matches!(bad_name, "" | "   " | "." | "..") {
                    assert!(
                        !msg.contains(bad_name),
                        "脱敏错误信息不应回显输入名称：{bad_name:?}"
                    );
                }
            }
            other => panic!("非法名/冲突 {bad_name:?} 必须返回 InvalidRequest：{other:?}"),
        }
    }
    assert!(!parent_root.join("nested").exists(), "严禁创建跨层中间目录");

    for bad_parent in [
        parent_root
            .join("does-not-exist")
            .to_string_lossy()
            .into_owned(),
        existing_file.to_string_lossy().into_owned(),
        "   ".to_owned(),
    ] {
        let err = owner_client
            .send_command(CommandPayload::HostCreateDirectory(
                HostCreateDirectoryParams {
                    parent_path: bad_parent.clone(),
                    name: "ok-name".to_owned(),
                },
            ))
            .await;
        match err {
            Err((ContractErrorCategory::InvalidRequest, msg)) => {
                assert_eq!(
                    msg,
                    HostCreateDirectoryError::InvalidParentPath.public_message()
                );
                assert!(!msg.contains("AURIGA_388_SECRET_PARENT"));
            }
            other => panic!("非法父目录 {bad_parent:?} 必须返回 InvalidRequest：{other:?}"),
        }
    }

    // 5. 并发提交同名目录创建（绕过同一 requestId 幂等，使用不同 requestId 并发创建）：至多 1 次成功，其余返回 AlreadyExists
    let mut futs = Vec::new();
    for _ in 0..4 {
        let mut c = InProcessProtocolClient::connect_local_owner(&host).await;
        let p = parent_str.clone();
        futs.push(tokio::spawn(async move {
            c.send_command(CommandPayload::HostCreateDirectory(
                HostCreateDirectoryParams {
                    parent_path: p,
                    name: "concurrent-race-dir".to_owned(),
                },
            ))
            .await
        }));
    }
    let mut ok_count = 0_usize;
    let mut exists_count = 0_usize;
    for handle in futs {
        match handle.await.expect("join concurrent create") {
            Ok(CommandResponse::HostCreateDirectory(_)) => ok_count += 1,
            Err((ContractErrorCategory::InvalidRequest, msg))
                if msg == HostCreateDirectoryError::AlreadyExists.public_message() =>
            {
                exists_count += 1;
            }
            other => panic!("并发创建出现意外结果：{other:?}"),
        }
    }
    assert_eq!(ok_count, 1);
    assert_eq!(exists_count, 3);

    // 6. 非 root Unix 环境下校验只读父目录返回 PermissionDenied
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let readonly_parent = parent_root.join("unix-ro-parent");
        fs::create_dir_all(&readonly_parent).expect("create ro parent");
        fs::set_permissions(&readonly_parent, fs::Permissions::from_mode(0o555))
            .expect("chmod 0555");
        // 通过探针区分普通用户与无视 0o555 权限位的 root 容器环境，避免引入 libc 依赖
        let probe_dir = readonly_parent.join(".ro-probe");
        let ro_enforced = match fs::create_dir(&probe_dir) {
            Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => true,
            Ok(()) => {
                let _ = fs::remove_dir(&probe_dir);
                false
            }
            Err(_) => false,
        };
        if ro_enforced {
            let ro_err = owner_client
                .send_command(CommandPayload::HostCreateDirectory(
                    HostCreateDirectoryParams {
                        parent_path: readonly_parent.to_string_lossy().into_owned(),
                        name: "should-fail".to_owned(),
                    },
                ))
                .await;
            assert!(matches!(
                ro_err,
                Err((ContractErrorCategory::InvalidRequest, msg))
                    if msg == HostCreateDirectoryError::PermissionDenied.public_message()
            ));
        }
        let _ = fs::set_permissions(&readonly_parent, fs::Permissions::from_mode(0o755));
    }

    // 7. RemoteNotifier 与 LocalAdmin 被拒 Unauthorized，且磁盘零创建
    let notifier_target = "AURIGA_388_FORBIDDEN_NOTIFIER";
    let notifier_err = notifier_client
        .send_command(CommandPayload::HostCreateDirectory(
            HostCreateDirectoryParams {
                parent_path: parent_str.clone(),
                name: notifier_target.to_owned(),
            },
        ))
        .await;
    assert!(
        matches!(notifier_err, Err((ContractErrorCategory::Unauthorized, _))),
        "RemoteNotifier 必须被拒绝创建目录：{notifier_err:?}"
    );
    assert!(!parent_root.join(notifier_target).exists());

    let endpoint = host.endpoint().clone();
    let admin_parent = parent_str.clone();
    tokio::task::spawn_blocking(move || {
        let mut stream = LocalOwnerStream::connect(&endpoint).expect("connect IPC");
        write_frame(
            &mut stream,
            &ClientFrame::Hello {
                hello: HelloFrame::current(ClientKind::LocalAdminCli),
                device_assertion: None,
            },
        )
        .expect("write hello");
        let _welcome = read_frame::<_, ServerFrame>(&mut stream).expect("read welcome");
        write_frame(
            &mut stream,
            &ClientFrame::Command {
                request_id: "admin-host-create-dir".to_owned(),
                command: CommandPayload::HostCreateDirectory(HostCreateDirectoryParams {
                    parent_path: admin_parent,
                    name: "AURIGA_388_FORBIDDEN_ADMIN".to_owned(),
                }),
            },
        )
        .expect("write admin create dir");
        let resp = read_frame::<_, ServerFrame>(&mut stream).expect("read admin create dir");
        assert!(matches!(
            resp,
            ServerFrame::CommandResult {
                outcome: CommandOutcome::Err {
                    category: ContractErrorCategory::Unauthorized,
                    ..
                },
                ..
            }
        ));
    })
    .await
    .expect("IPC admin check");
    assert!(!parent_root.join("AURIGA_388_FORBIDDEN_ADMIN").exists());

    drop(owner_client);
    drop(remote_client);
    drop(notifier_client);
    host.shutdown().await;
    log_guard.close_and_disable();
    assert_dir_zero_secret_occurrences(
        &paths.log_dir,
        &[
            "AURIGA_388_SECRET_PARENT",
            "AURIGA_388_SECRET_NEWDIR",
            "AURIGA_388_REMOTE_DIR",
            "AURIGA_388_TILDE_CHILD",
            "AURIGA_388_FORBIDDEN_NOTIFIER",
            "AURIGA_388_FORBIDDEN_ADMIN",
        ],
    );
}

fn count_ws_blobs(blobs_dir: &Path) -> usize {
    let mut total = 0_usize;
    let mut stack = vec![blobs_dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if p
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("ws-"))
            {
                total += 1;
            }
        }
    }
    total
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn wgit_owner_rejects_git_and_descendants_and_shutdown_drains() {
    use auriga_node::test_support::login_env::LoginEnvProvider;
    use auriga_platform::env::LoginEnvSnapshot;
    let temp = TempTestDir::new("wgit-owner");
    let paths = build_isolated_paths(&temp);
    let bin = temp.sub("bin with spaces");
    fs::create_dir_all(&bin).unwrap();
    let repo = temp.sub("repo");
    init_local_git_repo(&repo);
    fs::write(repo.join("ordinary"), "safe").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "base"]);
    let exe = bin.join(format!("git{}", std::env::consts::EXE_SUFFIX));
    let src = bin.join("fixture.rs");
    fs::write(&src,r#"
 use std::{fs,io::{Read,Write},process::Command,time::Duration};
 fn verify(){
 let endpoint=fs::read_to_string("endpoint").unwrap();
 #[cfg(windows)]
 let mut stream=(0..100).find_map(|_|{let client=fs::OpenOptions::new().read(true).write(true).open(&endpoint);if client.is_err(){std::thread::sleep(Duration::from_millis(5))}client.ok()}).unwrap();
 #[cfg(unix)]
 let mut stream=std::os::unix::net::UnixStream::connect(endpoint).unwrap();
 let _=stream.write_all(&fs::read("hello").unwrap());
 assert!(!matches!(stream.read(&mut [0;4]),Ok(1..)));
 }
 fn main(){
 let args:Vec<_>=std::env::args().skip(1).collect();
 let cwd=std::env::current_dir().unwrap();
 let exe=std::env::current_exe().unwrap();
 std::env::set_current_dir(exe.parent().unwrap()).unwrap();
 if args[0]=="holder" {
    fs::write("holder",std::process::id().to_string()).unwrap();
    assert_eq!(std::io::stdin().read(&mut [0]).unwrap(),0);
    fs::write("leader-exited","yes").unwrap();
    std::thread::sleep(Duration::from_secs(20));return
 }
 if args[0]=="child"{verify();return}
 assert_eq!(std::env::var("GIT_OPTIONAL_LOCKS").unwrap(),"0");
 assert_eq!(std::env::var("GIT_TERMINAL_PROMPT").unwrap(),"0");
 assert_eq!(std::io::stdin().read(&mut [0]).unwrap(),0);
 if args[0]=="rev-parse"||args[0]=="-c"{
 verify();
 assert!(Command::new(&exe).arg("child").status().unwrap().success());
 fs::write(if args[0]=="-c"{"files"}else{"tree"},"denied").unwrap();
 }
 if args[0]=="-c" && args.iter().any(|s|s=="status") && std::path::Path::new("frame-mode").exists(){
    if fs::read_to_string("frame-mode").unwrap()=="error"{std::process::exit(2);}
    for i in 0..20 {print!(" M 多字节\"{i}{}\0","文".repeat(40));}
    return
 }
 if args[0]=="worktree" && args[1]=="add" {
    use std::io::Write;
    fs::OpenOptions::new().append(true).create(true).open("adds").unwrap().write_all(b"x").unwrap();
    while !std::path::Path::new("commit").exists() {std::thread::sleep(Duration::from_millis(5));}
 }
 if args[0]=="-c" && args.iter().any(|v|v=="rev-parse") && std::path::Path::new("pause").exists(){
    let label=fs::read_to_string("pause").unwrap();
    fs::write(&label,std::process::id().to_string()).unwrap();
    while !std::path::Path::new("continue").exists() {std::thread::sleep(Duration::from_millis(5));}
 }
 if std::path::Path::new("block").exists(){
 let _holder=Command::new(&exe).arg("holder").stdin(std::process::Stdio::piped()).spawn().unwrap();
 while !std::path::Path::new("holder").exists(){std::thread::sleep(Duration::from_millis(5));}
 fs::write("running",std::process::id().to_string()).unwrap();
 while !std::path::Path::new("exit-leader").exists(){std::thread::sleep(Duration::from_millis(2));}
 // exit 不执行析构，只有组长退出才关闭 holder 的 stdin 写端。
 std::process::exit(0)
 }
 let git=fs::read_to_string("real").unwrap();
 std::process::exit(Command::new(git).current_dir(cwd).args(args).status().unwrap().code().unwrap())
 }
 "#).unwrap();
    assert!(
        Command::new("rustc")
            .arg(&src)
            .arg("-o")
            .arg(&exe)
            .status()
            .unwrap()
            .success()
    );
    let real =
        auriga_workspace::worktree::resolve_git_executable(&std::collections::BTreeMap::new())
            .unwrap();
    fs::write(bin.join("real"), real.to_string_lossy().as_bytes()).unwrap();
    let mut cfg = HeadlessHostConfig::for_paths(paths.clone()).unwrap();
    cfg.keyvault_prefer_hardware = false;
    cfg.trusted_desktop_executables = Some(vec![std::env::current_exe().unwrap()]);
    cfg.probe_harness = Some(Arc::new(ProbeHarnessPort::new()));
    let env = LoginEnvSnapshot::from_filtered_map(
        [("PATH".into(), bin.to_string_lossy().into_owned())].into(),
    );
    cfg.login_env_provider = Some(Arc::new(LoginEnvProvider::ready(env)));
    let host =
        HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws)).unwrap();
    fs::write(bin.join("endpoint"), host.endpoint().as_display_path()).unwrap();
    let hello = ClientFrame::Hello {
        hello: HelloFrame::current(ClientKind::LocalWorkbench),
        device_assertion: None,
    };
    fs::write(bin.join("hello"), encode_frame_bytes(&hello).unwrap()).unwrap();
    let mut stream = LocalOwnerStream::connect(host.endpoint()).unwrap();
    write_frame(&mut stream, &hello).unwrap();
    assert!(matches!(
        read_frame::<_, ServerFrame>(&mut stream).unwrap(),
        ServerFrame::Welcome { .. }
    ));
    let send = |stream: &mut LocalOwnerStream, id: &str, command| {
        write_frame(
            stream,
            &ClientFrame::Command {
                request_id: id.into(),
                command,
            },
        )
        .unwrap();
    };
    let response =
        |stream: &mut LocalOwnerStream| match read_frame::<_, ServerFrame>(stream).unwrap() {
            ServerFrame::CommandResult {
                outcome: CommandOutcome::Ok { response },
                ..
            } => response,
            other => panic!("unexpected {other:?}"),
        };
    let connect = || {
        let mut other = LocalOwnerStream::connect(host.endpoint()).unwrap();
        write_frame(&mut other, &hello).unwrap();
        assert!(matches!(
            read_frame::<_, ServerFrame>(&mut other).unwrap(),
            ServerFrame::Welcome { .. }
        ));
        other
    };
    let wait_marker = |name: &'static str| {
        let path = bin.join(name);
        async move {
            tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    if let Ok(text) = fs::read_to_string(&path)
                        && !text.is_empty()
                    {
                        break text;
                    }
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .unwrap()
        }
    };
    let mut writer = connect();
    send(
        &mut writer,
        "create",
        CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: repo.to_string_lossy().into_owned(),
            harness_id: "codex".into(),
            title: None,
            model: None,
            permission_mode: None,
            use_worktree: Some(true),
            base_branch: None,
            new_branch: Some("wgit".into()),
            session_options: std::collections::BTreeMap::new(),
        }),
    );
    assert_eq!(wait_marker("adds").await, "x");
    drop(writer);
    tokio::time::sleep(Duration::from_millis(100)).await;
    fs::write(bin.join("commit"), "ok").unwrap();
    let created = tokio::time::timeout(Duration::from_secs(8), async {
        for i in 0..100 {
            send(
                &mut stream,
                &format!("poll-{i}"),
                CommandPayload::SessionList(SessionListParams {
                    include_archived: true,
                }),
            );
            let CommandResponse::SessionList(mut result) = response(&mut stream) else {
                panic!()
            };
            if let Some(summary) = result.sessions.pop() {
                assert!(result.sessions.is_empty());
                return summary;
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        panic!("write did not complete")
    })
    .await
    .unwrap();
    assert_eq!(fs::read(bin.join("adds")).unwrap(), b"x");
    let list = CommandPayload::WorkspaceFilesList(WorkspaceFilesListParams {
        session_id: created.session_id.clone(),
        changed_only: false,
        path_prefix: None,
    });
    send(&mut stream, "list", list.clone());
    let CommandResponse::WorkspaceFilesList(files) = response(&mut stream) else {
        panic!()
    };
    assert_eq!(files.changes_available, Some(true));
    assert!(files.files.iter().any(|f| f.path == "ordinary"));
    assert!(bin.join("files").exists() && bin.join("tree").exists());
    wgit_frame_matrix(&mut stream, &bin, &created.session_id);
    let mut cancelled = connect();
    fs::write(bin.join("pause"), "first").unwrap();
    send(&mut cancelled, "cancelled", list.clone());
    let first = wait_marker("first").await.parse::<u32>().unwrap();
    fs::write(bin.join("pause"), "second").unwrap();
    send(&mut stream, "survives", list.clone());
    let second = wait_marker("second").await.parse::<u32>().unwrap();
    assert!(host.process_registry().is_pid_managed(first));
    drop(cancelled);
    tokio::time::timeout(Duration::from_secs(2), async {
        while host.process_registry().is_pid_managed(first) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(!support::live_os_process_ids().unwrap().contains(&first));
    assert!(host.process_registry().is_pid_managed(second));
    fs::write(bin.join("continue"), "ok").unwrap();
    assert!(
        matches!(response(&mut stream),CommandResponse::WorkspaceFilesList(files) if files.changes_available==Some(true))
    );
    let queued = host.workspace_git_host().enter().unwrap();
    fs::write(bin.join("block"), "").unwrap();
    send(&mut stream, "pending", list);
    let pid = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(pid) = fs::read_to_string(bin.join("running"))
                .ok()
                .and_then(|v| v.parse::<u32>().ok())
            {
                break pid;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(host.process_registry().is_pid_managed(pid));
    let reader = tokio::task::spawn_blocking(move || {
        while let Ok(frame) = read_frame::<_, ServerFrame>(&mut stream) {
            if matches!(frame, ServerFrame::Goodbye { .. }) {
                break;
            }
        }
    });
    let start = Instant::now();
    let holder = wait_marker("holder").await.parse::<u32>().unwrap();
    assert!(host.process_registry().is_pid_managed(holder));
    fs::write(bin.join("exit-leader"), "go").unwrap();
    assert_eq!(wait_marker("leader-exited").await, "yes");
    assert!(host.process_registry().is_pid_managed(holder));
    let shutdown = async {
        tokio::join!(host.shutdown(), async {
            while host.workspace_git_host().enter().is_some() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            fs::remove_file(bin.join("files")).unwrap();
            let files = auriga_workspace::files::WorkspaceFiles::for_operation(queued)
                .with_environment([("PATH".into(), bin.to_string_lossy().into_owned())].into());
            assert!(
                !files
                    .list_files(&repo.to_string_lossy(), None, true, 1)
                    .unwrap()
                    .changes_available
            );
            assert!(!bin.join("files").exists());
        });
    };
    tokio::time::timeout(Duration::from_secs(6), shutdown)
        .await
        .unwrap();
    reader.await.unwrap();
    assert!(!support::live_os_process_ids().unwrap().contains(&holder));
    assert!(start.elapsed() < Duration::from_secs(5));
    assert!(!support::live_os_process_ids().unwrap().contains(&pid));
    assert!(!host.process_registry().is_pid_managed(pid));
    drop(host);
    let mut cfg = HeadlessHostConfig::for_paths(paths).unwrap();
    cfg.keyvault_prefer_hardware = false;
    cfg.probe_harness = Some(Arc::new(ProbeHarnessPort::new()));
    let host =
        HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws)).unwrap();
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    client
        .send_command(CommandPayload::SessionArchive(
            auriga_protocol::SessionArchiveParams {
                session_id: created.session_id,
                archived: true,
                cleanup_worktree: true,
            },
        ))
        .await
        .unwrap();
    host.shutdown().await;
}

fn wgit_frame_matrix(stream: &mut LocalOwnerStream, bin: &Path, sid: &str) {
    use std::io::Write;
    use std::process::Stdio;
    let marker = bin.join("frame-mode");
    for (changed_only, available) in [(true, true), (false, true), (true, false), (false, false)] {
        fs::write(&marker, if available { "ok" } else { "error" }).unwrap();
        let mut id = format!("frame-{changed_only}-{available}");
        for truncated in [false, true] {
            if truncated && !available && changed_only {
                break;
            }
            write_frame(
                stream,
                &ClientFrame::Command {
                    request_id: id.clone(),
                    command: CommandPayload::WorkspaceFilesList(WorkspaceFilesListParams {
                        session_id: sid.into(),
                        changed_only,
                        path_prefix: None,
                    }),
                },
            )
            .unwrap();
            let frame = read_frame::<_, ServerFrame>(stream).unwrap();
            let bytes = encode_frame_bytes(&frame).unwrap();
            assert!(bytes.len() < MAX_CONTROL_FRAME_BYTES);
            let ServerFrame::CommandResult {
                request_id,
                outcome:
                    CommandOutcome::Ok {
                        response: CommandResponse::WorkspaceFilesList(mut list),
                    },
            } = frame
            else {
                panic!("expected list frame")
            };
            assert!(request_id == id, "响应请求标识不匹配");
            assert_eq!(list.changes_available, Some(available));
            assert_eq!(list.truncated, truncated);
            if available && !changed_only && truncated {
                assert_eq!(
                    list.files
                        .iter()
                        .filter(|f| f.change_kind.is_some())
                        .count(),
                    20
                );
            }
            if available {
                assert!(list.files.iter().any(|f| f.path.contains("多字节\"")));
            } else if changed_only {
                assert!(list.files.is_empty());
            }
            if std::env::var_os("AURIGA_TEST_WGIT_CLIENT").is_some() {
                let mut child = Command::new("node")
                    .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../clients"))
                    .args([
                        "tests/workspace-git-frame.mjs",
                        &changed_only.to_string(),
                        &available.to_string(),
                        &truncated.to_string(),
                    ])
                    .stdin(Stdio::piped())
                    .spawn()
                    .unwrap();
                child.stdin.take().unwrap().write_all(&bytes).unwrap();
                assert!(child.wait().unwrap().success());
                eprintln!(
                    "WGIT-005 client changedOnly={changed_only} available={available} truncated={truncated}"
                );
            }
            if !truncated && (available || !changed_only) {
                // 让未裁剪的完整帧恰好达到硬上限。旧字段集仍有少量余量。
                id.push_str(&"a".repeat(MAX_CONTROL_FRAME_BYTES - bytes.len()));
                list.changes_available = None;
                let legacy = ServerFrame::CommandResult {
                    request_id: id.clone(),
                    outcome: CommandOutcome::Ok {
                        response: CommandResponse::WorkspaceFilesList(list),
                    },
                };
                let legacy_len = encode_frame_bytes(&legacy).unwrap().len();
                assert!(
                    (MAX_CONTROL_FRAME_BYTES - 27..MAX_CONTROL_FRAME_BYTES).contains(&legacy_len)
                );
            }
        }
    }
    fs::remove_file(marker).unwrap();
}
