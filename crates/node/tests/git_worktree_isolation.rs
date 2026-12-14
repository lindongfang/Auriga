//! `B-04` 无 Shell Git Worktree 隔离创建、原生 Fork、跨重启持久、兄弟共享守卫
//! 与 Windows 句柄先排空后清理端到端集成验收（覆盖 `PLAT-024`、`SESS-027`、`SESS-028`）。
#![allow(clippy::too_many_lines, clippy::similar_names)]

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use auriga_node::test_support::control_port::ControlStore;
use auriga_node::test_support::harness_adapter::{HarnessCommandSpec, HarnessRegistryConfig};
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::session_hub::SessionResourcePolicy;
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig};
use auriga_protocol::{
    CommandPayload, CommandResponse, ContractErrorCategory, ExternalSessionsListParams,
    ServerFrame, SessionArchiveParams, SessionCreateParams, SessionDeleteHardParams,
    SessionForkParams, SessionListParams, SessionPromptParams, SessionSummary,
};
use auriga_workspace::worktree::{GitWorktreeExecOptions, resolve_git_executable};

use support::{
    AcceptMatchingTestJws, InProcessProtocolClient, TempTestDir, find_mock_acp_exe,
    live_os_process_ids,
};

fn find_mock_codex_exe() -> PathBuf {
    let cur = std::env::current_exe().expect("current_exe");
    let deps_dir = cur.parent().expect("deps_dir");
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;

    for entry in fs::read_dir(deps_dir).expect("read deps_dir").flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !name_str.starts_with("mock_codex_app_server-") {
            continue;
        }
        #[cfg(windows)]
        let valid_ext = path.extension().and_then(|e| e.to_str()) == Some("exe");
        #[cfg(not(windows))]
        let valid_ext = path.extension().is_none();
        if !valid_ext {
            continue;
        }
        let mtime = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        if best.as_ref().is_none_or(|(t, _)| mtime > *t) {
            best = Some((mtime, path));
        }
    }

    best.map(|(_, p)| p)
        .expect("未找到 mock_codex_app_server 测试二进制")
}

fn dual_mock_registry(codex_env: BTreeMap<String, String>) -> HarnessRegistryConfig {
    let mut cfg = HarnessRegistryConfig::new();
    let mut full_codex_env = codex_env;
    full_codex_env.insert("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned());
    cfg.register(
        "codex",
        HarnessCommandSpec {
            program: find_mock_codex_exe(),
            args: Vec::new(),
            env_overrides: full_codex_env,
            ..HarnessCommandSpec::default()
        },
    );

    let mut acp_env = BTreeMap::new();
    acp_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    cfg.register(
        "mock",
        HarnessCommandSpec {
            program: find_mock_acp_exe(),
            args: Vec::new(),
            env_overrides: acp_env,
            ..HarnessCommandSpec::default()
        },
    );
    cfg
}

fn run_git_checked(cwd: &Path, args: &[&str]) -> String {
    let git_exe = resolve_git_executable(&GitWorktreeExecOptions::default().base_env)
        .expect("系统测试环境必须包含可用 git");
    let out = Command::new(git_exe)
        .current_dir(cwd)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("LC_ALL", "C")
        .args(args)
        .output()
        .expect("spawn git");
    assert!(
        out.status.success(),
        "git {:?} failed: stdout={}, stderr={}",
        args,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn init_real_git_repo(repo_dir: &Path) {
    fs::create_dir_all(repo_dir).expect("create repo_dir");
    run_git_checked(repo_dir, &["init"]);
    run_git_checked(repo_dir, &["checkout", "-B", "main"]);
    run_git_checked(repo_dir, &["config", "user.name", "AurigaTest"]);
    run_git_checked(repo_dir, &["config", "user.email", "auriga@example.com"]);
    run_git_checked(repo_dir, &["config", "commit.gpgsign", "false"]);
    run_git_checked(repo_dir, &["config", "core.autocrlf", "false"]);
    fs::write(repo_dir.join("README.md"), b"# auriga b04 test\n").expect("write README");
    run_git_checked(repo_dir, &["add", "README.md"]);
    run_git_checked(repo_dir, &["commit", "-m", "initial commit"]);
}

fn start_host(data_dir: &Path, log_dir: &Path, registry: HarnessRegistryConfig) -> HeadlessHost {
    let paths = HostPaths::from_data_dir(data_dir, log_dir).expect("host paths");
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.harness_registry = registry;
    cfg.policy = SessionResourcePolicy::default();
    cfg.harness_request_timeout = Duration::from_secs(15);
    cfg.bind_local_ipc = false;
    HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start HeadlessHost")
}

async fn wait_turn_done(client: &mut InProcessProtocolClient, sub_id: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        assert!(!rem.is_zero(), "等待 {sub_id} 回合结束超时");
        if let Some(frame) = client.next_frame(rem).await {
            match frame {
                ServerFrame::StreamDelta {
                    subscription_id,
                    frame: df,
                } if subscription_id == sub_id && df.delta.item_key.ends_with(":turn_end") => {
                    return;
                }
                ServerFrame::StreamReset {
                    subscription_id, ..
                }
                | ServerFrame::StreamLagged {
                    subscription_id, ..
                } if subscription_id == sub_id => {
                    panic!("会话流异常中断：{subscription_id}");
                }
                _ => {}
            }
        }
    }
}

fn current_managed_pids(host: &HeadlessHost) -> Vec<u32> {
    live_os_process_ids()
        .expect("live_os_process_ids")
        .into_iter()
        .filter(|&pid| host.process_registry().is_pid_managed(pid))
        .collect()
}

fn resolve_session_workspace_dir(host: &HeadlessHost, session_id: &str) -> PathBuf {
    let rec = host
        .control_store()
        .get_session(session_id)
        .expect("get_session")
        .expect("session record exists");
    let ws = host
        .control_store()
        .get_workspace(&rec.workspace_id)
        .expect("get_workspace")
        .expect("workspace record exists");
    PathBuf::from(ws.canonical_path)
}

async fn fetch_session_summary(client: &mut InProcessProtocolClient, sid: &str) -> SessionSummary {
    let CommandResponse::SessionList(list) = client
        .send_command(CommandPayload::SessionList(SessionListParams {
            include_archived: true,
        }))
        .await
        .expect("session_list")
    else {
        panic!("expected SessionList");
    };
    list.sessions
        .into_iter()
        .find(|s| s.session_id == sid)
        .expect("session summary exists")
}

#[tokio::test]
async fn sess_027_git_worktree_create_auto_branch_fork_conflict_and_restart_persistence() {
    let temp = TempTestDir::new("b04-sess025");
    let repo_dir = temp.sub("repo");
    let data_dir = temp.sub("data");
    let log_dir = temp.sub("logs");
    init_real_git_repo(&repo_dir);

    let host = start_host(&data_dir, &log_dir, dual_mock_registry(BTreeMap::new()));
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    // 1. 显式分支创建隔离 Git Worktree，主仓库维持在 main 分支不受切换。
    let CommandResponse::SessionCreate(explicit_wt) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: repo_dir.to_string_lossy().into_owned(),
            harness_id: "codex".to_owned(),
            title: Some("Explicit WT".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: Some(true),
            base_branch: Some("main".to_owned()),
            new_branch: Some("feat/b04-main".to_owned()),
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create explicit worktree session")
    else {
        panic!("expected SessionCreate");
    };
    let wt1_sum = fetch_session_summary(&mut client, &explicit_wt.session_id).await;
    assert!(wt1_sum.is_worktree);
    assert_eq!(wt1_sum.git_branch.as_deref(), Some("feat/b04-main"));
    let wt1_path = resolve_session_workspace_dir(&host, &explicit_wt.session_id);
    assert!(wt1_path.exists() && wt1_path.join("README.md").exists());
    assert_ne!(
        auriga_platform::paths::canonicalize_workspace_path(&wt1_path).expect("canon wt1"),
        auriga_platform::paths::canonicalize_workspace_path(&repo_dir).expect("canon repo")
    );
    let main_branch = run_git_checked(&repo_dir, &["rev-parse", "--abbrev-ref", "HEAD"]);
    assert_eq!(main_branch.trim(), "main");

    // 2. 缺省 new_branch 自动生成安全分支名 auriga/wt-* 并隔离到独立目录。
    let CommandResponse::SessionCreate(auto_wt) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: repo_dir.to_string_lossy().into_owned(),
            harness_id: "codex".to_owned(),
            title: Some("Auto WT".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: Some(true),
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create auto-branch worktree session")
    else {
        panic!("expected SessionCreate");
    };
    let auto_sum = fetch_session_summary(&mut client, &auto_wt.session_id).await;
    assert!(auto_sum.is_worktree);
    let auto_branch = auto_sum.git_branch.clone().expect("auto git branch");
    assert!(auto_branch.starts_with("auriga/wt-"), "{auto_branch}");
    let auto_path = resolve_session_workspace_dir(&host, &auto_wt.session_id);
    assert_ne!(auto_path, wt1_path);

    // 3. 发送一回合提示以绑定 native_session_id 后，执行带 Worktree 隔离的原生 Fork。
    assert!(
        client
            .subscribe_cursor("sub-explicit", &explicit_wt.session_id, None)
            .await
            .is_none()
    );
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: explicit_wt.session_id.clone(),
            text: "bind native thread".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt explicit_wt");
    wait_turn_done(&mut client, "sub-explicit").await;

    let CommandResponse::SessionFork(fork_wt) = client
        .send_command(CommandPayload::SessionFork(SessionForkParams {
            session_id: explicit_wt.session_id.clone(),
            use_worktree: Some(true),
            base_branch: Some("feat/b04-main".to_owned()),
            new_branch: Some("feat/b04-fork".to_owned()),
        }))
        .await
        .expect("fork session into new worktree")
    else {
        panic!("expected SessionFork");
    };
    assert_ne!(fork_wt.forked_session_id, explicit_wt.session_id);

    // 4. 分支冲突拦截返回 InvalidRequest，既有会话及磁盘 Worktree 完好。
    let dup_err = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: repo_dir.to_string_lossy().into_owned(),
            harness_id: "codex".to_owned(),
            title: None,
            model: None,
            permission_mode: None,
            use_worktree: Some(true),
            base_branch: Some("main".to_owned()),
            new_branch: Some("feat/b04-main".to_owned()),
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect_err("duplicate branch must fail");
    assert_eq!(dup_err.0, ContractErrorCategory::InvalidRequest);
    assert!(wt1_path.exists());

    // 5. 校验 SessionList 脱敏展示路径与字段映射，并在宿主重启后验证持久保真。
    let data_dir_str = data_dir.to_string_lossy().into_owned();
    let CommandResponse::SessionList(before_restart) = client
        .send_command(CommandPayload::SessionList(SessionListParams {
            include_archived: true,
        }))
        .await
        .expect("list sessions before restart")
    else {
        panic!("expected SessionList");
    };
    assert_eq!(before_restart.sessions.len(), 3);
    for summary in &before_restart.sessions {
        assert!(summary.is_worktree);
        assert!(!summary.worktree_cleaned);
        let wp = summary
            .worktree_path
            .as_deref()
            .expect("worktree_path present");
        assert!(wp.starts_with("worktrees/"), "{wp}");
        assert!(!wp.contains(&data_dir_str), "必须隐匿宿主绝对 data_dir");
    }

    drop(client);
    host.shutdown().await;

    let reopened = start_host(&data_dir, &log_dir, dual_mock_registry(BTreeMap::new()));
    let mut client2 = InProcessProtocolClient::connect_local_owner(&reopened).await;
    let CommandResponse::SessionList(after_restart) = client2
        .send_command(CommandPayload::SessionList(SessionListParams {
            include_archived: true,
        }))
        .await
        .expect("list sessions after restart")
    else {
        panic!("expected SessionList");
    };
    assert_eq!(after_restart.sessions.len(), before_restart.sessions.len());
    for (after, before) in after_restart
        .sessions
        .iter()
        .zip(before_restart.sessions.iter())
    {
        assert_eq!(after.session_id, before.session_id);
        assert_eq!(after.workspace_path, before.workspace_path);
        assert_eq!(after.harness_id, before.harness_id);
        assert_eq!(after.title, before.title);
        assert_eq!(after.archived, before.archived);
        assert_eq!(after.git_branch, before.git_branch);
        assert_eq!(after.is_worktree, before.is_worktree);
        assert_eq!(after.worktree_path, before.worktree_path);
        assert_eq!(after.worktree_cleaned, before.worktree_cleaned);
    }
    drop(client2);
    reopened.shutdown().await;
}

#[tokio::test]
async fn sess_028_plat_024_worktree_default_preserve_sibling_guard_and_windows_handle_drain_remove()
{
    let temp = TempTestDir::new("b04-sess026");
    let repo_dir = temp.sub("repo");
    let data_dir = temp.sub("data");
    let log_dir = temp.sub("logs");
    init_real_git_repo(&repo_dir);

    let host = start_host(&data_dir, &log_dir, dual_mock_registry(BTreeMap::new()));
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    // A. 普通非 Worktree 主仓库会话即使传 cleanup_worktree: true 也绝不能误删主仓库。
    let CommandResponse::SessionCreate(plain) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: repo_dir.to_string_lossy().into_owned(),
            harness_id: "mock".to_owned(),
            title: Some("Plain Root".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: Some(false),
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create plain session")
    else {
        panic!("expected SessionCreate");
    };
    let plain_sum = fetch_session_summary(&mut client, &plain.session_id).await;
    assert!(!plain_sum.is_worktree);
    assert_eq!(plain_sum.git_branch.as_deref(), Some("main"));
    client
        .send_command(CommandPayload::SessionArchive(SessionArchiveParams {
            session_id: plain.session_id.clone(),
            archived: true,
            cleanup_worktree: true,
        }))
        .await
        .expect("archive plain with cleanup flag succeeds safely");
    client
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: plain.session_id,
            cleanup_worktree: true,
        }))
        .await
        .expect("hard delete plain with cleanup flag succeeds safely");
    assert!(repo_dir.join("README.md").exists(), "主仓库绝不能被误删");

    // B. 默认 cleanup_worktree == false 保留磁盘目录；共享兄弟会话阻止清理 Worktree。
    let CommandResponse::SessionCreate(wt_arch) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: repo_dir.to_string_lossy().into_owned(),
            harness_id: "codex".to_owned(),
            title: Some("WT Archive".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: Some(true),
            base_branch: Some("main".to_owned()),
            new_branch: Some("feat/b04-arch".to_owned()),
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create wt_arch")
    else {
        panic!("expected SessionCreate");
    };
    let wt_arch_dir = resolve_session_workspace_dir(&host, &wt_arch.session_id);
    let wt_arch_ws = wt_arch_dir.to_string_lossy().into_owned();
    assert!(
        client
            .subscribe_cursor("sub-arch", &wt_arch.session_id, None)
            .await
            .is_none()
    );
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: wt_arch.session_id.clone(),
            text: "turn 1".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt wt_arch");
    wait_turn_done(&mut client, "sub-arch").await;

    client
        .send_command(CommandPayload::SessionArchive(SessionArchiveParams {
            session_id: wt_arch.session_id.clone(),
            archived: true,
            cleanup_worktree: false,
        }))
        .await
        .expect("default archive preserves worktree");
    assert!(wt_arch_dir.exists());
    client
        .send_command(CommandPayload::SessionArchive(SessionArchiveParams {
            session_id: wt_arch.session_id.clone(),
            archived: false,
            cleanup_worktree: false,
        }))
        .await
        .expect("unarchive wt_arch");

    let CommandResponse::SessionFork(sibling) = client
        .send_command(CommandPayload::SessionFork(SessionForkParams {
            session_id: wt_arch.session_id.clone(),
            use_worktree: Some(false),
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("plain fork sibling on same worktree")
    else {
        panic!("expected SessionFork");
    };
    let sib_arch_err = client
        .send_command(CommandPayload::SessionArchive(SessionArchiveParams {
            session_id: wt_arch.session_id.clone(),
            archived: true,
            cleanup_worktree: true,
        }))
        .await
        .expect_err("sibling session must block cleanup on archive");
    assert_eq!(sib_arch_err.0, ContractErrorCategory::InvalidRequest);
    let sib_del_err = client
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: wt_arch.session_id.clone(),
            cleanup_worktree: true,
        }))
        .await
        .expect_err("sibling session must block cleanup on delete");
    assert_eq!(sib_del_err.0, ContractErrorCategory::InvalidRequest);
    assert!(wt_arch_dir.exists());

    client
        .send_command(CommandPayload::SessionArchive(SessionArchiveParams {
            session_id: sibling.forked_session_id.clone(),
            archived: true,
            cleanup_worktree: false,
        }))
        .await
        .expect("archive sibling");
    client
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: sibling.forked_session_id,
            cleanup_worktree: false,
        }))
        .await
        .expect("delete sibling");

    // C. 在 Worktree cwd 下验证 codex 共享守护复用与 mock 即用即关，
    // 并验证归档 cleanup_worktree == true 通过 thread/unsubscribe 与中立空目录在共享守护继续存活下秒删目录。
    client
        .send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                workspace_path: wt_arch_ws.clone(),
                harness_id: "codex".to_owned(),
                cursor: None,
            },
        ))
        .await
        .expect("reuse shared codex daemon on wt_arch");
    client
        .send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                workspace_path: wt_arch_ws,
                harness_id: "mock".to_owned(),
                cursor: None,
            },
        ))
        .await
        .expect("run singleflight mock external list on wt_arch");

    let shared_pids = current_managed_pids(&host);
    assert_eq!(
        shared_pids.len(),
        1,
        "共享守护模式下全节点应仅保留唯一 codex 守护 PID（mock 即用即关）：{shared_pids:?}"
    );
    let shared_pid = shared_pids[0];

    client
        .send_command(CommandPayload::SessionArchive(SessionArchiveParams {
            session_id: wt_arch.session_id.clone(),
            archived: true,
            cleanup_worktree: true,
        }))
        .await
        .expect("archive with cleanup_worktree removes worktree while shared daemon stays alive");

    let live_after_arch = live_os_process_ids().expect("live pids after archive");
    assert!(
        live_after_arch.contains(&shared_pid),
        "Worktree 归档卸载后共享守护进程 PID={shared_pid} 必须继续保持存活"
    );
    assert_eq!(
        current_managed_pids(&host),
        vec![shared_pid],
        "归档后共享守护 PID 不得被关闭或重建"
    );
    assert!(
        !wt_arch_dir.exists(),
        "经 thread/unsubscribe 与中立空目录隔离后受管 Worktree 目录必须彻底清除"
    );
    let wt_list_after_arch = run_git_checked(&repo_dir, &["worktree", "list", "--porcelain"]);
    assert!(!wt_list_after_arch.contains("feat/b04-arch"));

    let CommandResponse::SessionList(list_after_arch) = client
        .send_command(CommandPayload::SessionList(SessionListParams {
            include_archived: true,
        }))
        .await
        .expect("list after archive cleanup")
    else {
        panic!("expected SessionList");
    };
    let archived_summary = list_after_arch
        .sessions
        .iter()
        .find(|s| s.session_id == wt_arch.session_id)
        .expect("archived summary");
    assert!(archived_summary.archived);
    assert!(archived_summary.worktree_cleaned);

    // D. 新建 Worktree 会话复用同一共享守护并直接硬删除，验证共享守护持续存活且 Worktree 秒删，最终停机归零。
    let CommandResponse::SessionCreate(wt_hard) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: repo_dir.to_string_lossy().into_owned(),
            harness_id: "codex".to_owned(),
            title: Some("WT Hard".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: Some(true),
            base_branch: Some("main".to_owned()),
            new_branch: Some("feat/b04-hard".to_owned()),
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create wt_hard")
    else {
        panic!("expected SessionCreate");
    };
    let wt_hard_dir = resolve_session_workspace_dir(&host, &wt_hard.session_id);
    let wt_hard_ws = wt_hard_dir.to_string_lossy().into_owned();
    assert!(
        client
            .subscribe_cursor("sub-hard", &wt_hard.session_id, None)
            .await
            .is_none()
    );
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: wt_hard.session_id.clone(),
            text: "turn hard".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt wt_hard");
    wait_turn_done(&mut client, "sub-hard").await;

    client
        .send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                workspace_path: wt_hard_ws.clone(),
                harness_id: "codex".to_owned(),
                cursor: None,
            },
        ))
        .await
        .expect("warm CodexReadWarmer on wt_hard");
    client
        .send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                workspace_path: wt_hard_ws,
                harness_id: "mock".to_owned(),
                cursor: None,
            },
        ))
        .await
        .expect("warm ExternalReadWarmer on wt_hard");

    let hard_pids = current_managed_pids(&host);
    assert_eq!(
        hard_pids,
        vec![shared_pid],
        "新建 Worktree 会话必须继续复用同一共享守护 PID"
    );

    client
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: wt_hard.session_id.clone(),
            cleanup_worktree: true,
        }))
        .await
        .expect("hard delete with cleanup removes worktree while shared daemon stays alive");

    let live_after_hard = live_os_process_ids().expect("live pids after hard delete");
    assert!(
        live_after_hard.contains(&shared_pid),
        "硬删除卸载后共享守护进程 PID={shared_pid} 必须继续保持存活"
    );
    assert!(!wt_hard_dir.exists());
    let wt_list_after_hard = run_git_checked(&repo_dir, &["worktree", "list", "--porcelain"]);
    assert!(!wt_list_after_hard.contains("feat/b04-hard"));

    drop(client);
    host.shutdown().await;
    assert!(
        current_managed_pids(&host).is_empty(),
        "HeadlessHost::shutdown() 后共享守护必须从注册表归零"
    );
    let live_after_shutdown = live_os_process_ids().expect("live pids after shutdown");
    assert!(
        !live_after_shutdown.contains(&shared_pid),
        "HeadlessHost::shutdown() 后共享守护 PID={shared_pid} 必须彻底退出"
    );
}

#[tokio::test]
async fn issue359_host_session_create_surfaces_granular_error_messages() {
    let temp = TempTestDir::new("issue359-host-err");
    let repo_dir = temp.sub("repo");
    let non_git_dir = temp.sub("plain-dir");
    let file_path = temp.sub("plain-file.txt");
    let missing_dir = temp.sub("missing-dir");
    let data_dir = temp.sub("data");
    let log_dir = temp.sub("logs");
    init_real_git_repo(&repo_dir);
    fs::create_dir_all(&non_git_dir).expect("mkdir plain-dir");
    fs::write(&file_path, b"not-a-directory").expect("write plain-file");

    let host = start_host(&data_dir, &log_dir, dual_mock_registry(BTreeMap::new()));
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    let cases = [
        (
            missing_dir.to_string_lossy().into_owned(),
            None,
            None,
            None,
            "目标工作区目录不存在",
        ),
        (
            file_path.to_string_lossy().into_owned(),
            None,
            None,
            None,
            "目标工作区路径不是有效目录",
        ),
        (
            non_git_dir.to_string_lossy().into_owned(),
            Some(true),
            None,
            Some("feat/non-git".to_owned()),
            "不是有效的 Git 仓库",
        ),
        (
            repo_dir.to_string_lossy().into_owned(),
            Some(true),
            Some("nonexistent-base-branch".to_owned()),
            Some("feat/missing-base".to_owned()),
            "基准分支不存在",
        ),
        (
            repo_dir.to_string_lossy().into_owned(),
            Some(true),
            Some("main".to_owned()),
            Some("main".to_owned()),
            "目标分支已存在",
        ),
    ];

    for (idx, (ws_path, use_wt, base_branch, new_branch, expected_substr)) in
        cases.into_iter().enumerate()
    {
        let (cat, msg) = client
            .send_command(CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: ws_path.clone(),
                harness_id: "codex".to_owned(),
                title: Some(format!("err-case-{idx}")),
                model: None,
                permission_mode: None,
                use_worktree: use_wt,
                base_branch,
                new_branch,
                session_options: std::collections::BTreeMap::new(),
            }))
            .await
            .expect_err("expected session_create failure");
        assert_eq!(cat, ContractErrorCategory::InvalidRequest);
        assert_ne!(msg, "创建会话失败");
        assert!(
            msg.contains(expected_substr),
            "case {idx} message `{msg}` must contain `{expected_substr}`"
        );
        assert!(
            !msg.contains(&ws_path),
            "case {idx} message `{msg}` must not leak physical path `{ws_path}`"
        );
    }

    drop(client);
    host.shutdown().await;
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn wgit_fork_compensation_and_missing_binding_restart() {
    use auriga_node::test_support::login_env::LoginEnvProvider;
    use auriga_platform::env::LoginEnvSnapshot;
    use auriga_workspace::worktree::compute_managed_worktree_path;
    let tmp = TempTestDir::new("wgit-fork");
    let repo = tmp.sub("repo");
    init_real_git_repo(&repo);
    let data = tmp.sub("data");
    let logs = tmp.sub("logs");
    let root = data.join("worktrees");
    let bin = tmp.sub("proxy");
    fs::create_dir_all(&bin).unwrap();
    let proxy = bin.join(format!("git{}", std::env::consts::EXE_SUFFIX));
    let source = bin.join("proxy.rs");
    fs::write(&source, include_str!("support/wgit_proxy.rs")).unwrap();
    assert!(
        std::process::Command::new("rustc")
            .arg(source)
            .arg("-o")
            .arg(&proxy)
            .status()
            .unwrap()
            .success()
    );
    fs::write(
        bin.join("real"),
        resolve_git_executable(&BTreeMap::new())
            .unwrap()
            .to_string_lossy()
            .as_bytes(),
    )
    .unwrap();
    let new_host = || {
        let mut cfg =
            HeadlessHostConfig::for_paths(HostPaths::from_data_dir(&data, &logs).unwrap()).unwrap();
        cfg.keyvault_prefer_hardware = false;
        cfg.bind_local_ipc = false;
        cfg.harness_registry =
            dual_mock_registry([("AURIGA_MOCK_FORK_FAILURE".into(), "1".into())].into());
        cfg.login_env_provider = Some(std::sync::Arc::new(LoginEnvProvider::ready(
            LoginEnvSnapshot::from_filtered_map(
                [("PATH".into(), bin.to_string_lossy().into_owned())].into(),
            ),
        )));
        HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws)).unwrap()
    };
    let host = new_host();
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let create = |name: &str| {
        CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: repo.to_string_lossy().into_owned(),
            harness_id: "codex".into(),
            title: None,
            model: None,
            permission_mode: None,
            use_worktree: Some(true),
            base_branch: None,
            new_branch: Some(name.into()),
            session_options: BTreeMap::new(),
        })
    };
    let mut other = InProcessProtocolClient::connect_local_owner(&host).await;
    let (first, second) = tokio::join!(
        client.send_command(create("primary")),
        other.send_command(create("secondary"))
    );
    let CommandResponse::SessionCreate(one) = first.unwrap() else {
        panic!()
    };
    let CommandResponse::SessionCreate(two) = second.unwrap() else {
        panic!()
    };
    assert!(bin.join("add-primary").is_file() && bin.join("add-secondary").is_file());
    assert!(!bin.join("overlap").exists());
    let first = resolve_session_workspace_dir(&host, &one.session_id);
    let second = resolve_session_workspace_dir(&host, &two.session_id);
    eprintln!("WGIT-AT-08 expected negative case: incomplete registration");
    let (category, message) = client.send_command(create("incomplete")).await.unwrap_err();
    assert_eq!(category, ContractErrorCategory::InternalUnavailable);
    assert_eq!(message, "工作树创建结果未确认，未自动清理目标目录");
    assert!(bin.join("incomplete-checked").is_file());
    assert!(!bin.join("duplicate-add").exists());
    let incomplete = compute_managed_worktree_path(&root, &repo, "incomplete")
        .unwrap()
        .0;
    assert!(incomplete.join(".git").is_file());
    assert!(!bin.join(incomplete.file_name().unwrap()).exists());
    fs::write(first.join("sentinel"), "one").unwrap();
    fs::write(second.join("sentinel"), "two").unwrap();
    assert!(
        client
            .subscribe_cursor("wgit", &one.session_id, None)
            .await
            .is_none()
    );
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: one.session_id.clone(),
            text: "bind".into(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: BTreeMap::new(),
        }))
        .await
        .unwrap();
    wait_turn_done(&mut client, "wgit").await;
    for name in ["ok", "blocked", "lost"] {
        let path = compute_managed_worktree_path(&root, &repo, name).unwrap().0;
        if name == "lost" {
            fs::write(bin.join("lose"), path.to_string_lossy().as_bytes()).unwrap();
        }
        let (_, message) = client
            .send_command(CommandPayload::SessionFork(SessionForkParams {
                session_id: one.session_id.clone(),
                use_worktree: Some(true),
                base_branch: Some("main".into()),
                new_branch: Some(name.into()),
            }))
            .await
            .unwrap_err();
        assert_eq!(message.contains("补偿未完成"), name != "ok");
        assert!(
            !message.contains("diagnostic-sentinel") && !message.contains(repo.to_str().unwrap())
        );
        assert_eq!(bin.join(path.file_name().unwrap()).exists(), name != "lost");
        assert_eq!(path.exists(), name != "ok");
        assert_eq!(
            run_git_checked(&repo, &["worktree", "list", "--porcelain"])
                .contains(&format!("branch refs/heads/{name}")),
            name != "ok"
        );
    }
    assert_eq!(fs::read(first.join("sentinel")).unwrap(), b"one");
    assert_eq!(fs::read(second.join("sentinel")).unwrap(), b"two");
    assert!(run_git_checked(&repo, &["status", "--porcelain"]).is_empty());
    fs::remove_dir_all(first).unwrap();
    fs::remove_dir_all(second).unwrap();
    let mut current = host;
    for pass in 0..2 {
        if pass == 1 {
            current = new_host();
            client = InProcessProtocolClient::connect_local_owner(&current).await;
        }
        assert!(
            client
                .send_command(CommandPayload::SessionArchive(SessionArchiveParams {
                    session_id: one.session_id.clone(),
                    archived: true,
                    cleanup_worktree: true
                }))
                .await
                .is_err()
        );
        assert!(
            client
                .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                    session_id: two.session_id.clone(),
                    cleanup_worktree: true
                }))
                .await
                .is_err()
        );
        assert_eq!(
            current.control_store().deletion_pending(&two.session_id),
            Some(false),
            "工作树清理失败不得留下重启后会继续执行的硬删除意图"
        );
        for id in [&one.session_id, &two.session_id] {
            assert!(
                !fetch_session_summary(&mut client, id)
                    .await
                    .worktree_cleaned
            );
        }
        current.shutdown().await;
    }
}
