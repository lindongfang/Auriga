use super::*;
use crate::files::{BoundedFileData, ChangeKind, WorkspaceFiles};

fn test_root(prefix: &str) -> PathBuf {
    canonicalize_workspace_path(&make_temp_dir(prefix)).unwrap()
}

fn fixture(temp: &Path) -> [PathBuf; 2] {
    let dirs = [temp.join("first git"), temp.join("second git")];
    for dir in &dirs {
        fs::create_dir_all(dir).unwrap();
    }
    let exe = build_fake_git_exe(&dirs[0], include_str!("git_proxy.rs"));
    fs::copy(&exe, dirs[1].join(exe.file_name().unwrap())).unwrap();
    dirs
}

fn options(repo: &Path, root: &Path, dirs: [&Path; 2], case: &str) -> GitWorktreeExecOptions {
    let mut opts = real_git_opts();
    let git = resolve_git_executable(&opts.base_env).unwrap();
    let target = compute_managed_worktree_path(root, repo, "replace")
        .unwrap()
        .0;
    for (name, value) in [("REPO", repo), ("WT", &target), ("REAL_GIT", &git)] {
        opts.base_env
            .insert(name.into(), value.to_string_lossy().into_owned());
    }
    opts.base_env.insert(
        "PATH".into(),
        std::env::join_paths(dirs)
            .unwrap()
            .to_string_lossy()
            .into_owned(),
    );
    opts.base_env
        .insert("AURIGA_OWNER_CHANNEL".into(), "must-not-inherit".into());
    opts.base_env.insert("CASE".into(), case.into());
    opts
}

#[test]
fn wgit_creation_confirmation_boundaries() {
    let temp = test_root("confirmation");
    let [a, b] = fixture(&temp);
    for mode in [
        "list-absent",
        "list-error",
        "list-short",
        "list-over",
        "add-error",
        "add-over",
        "pointer-error",
        "first",
        "second",
    ] {
        let repo = temp.join(mode);
        init_real_repo(&repo);
        let root = temp.join("worktrees");
        let (selected, other) = if mode == "second" { (&b, &a) } else { (&a, &b) };
        let opts = options(&repo, &root, [selected, other], mode);
        let target = compute_managed_worktree_path(&root, &repo, "replace")
            .unwrap()
            .0;
        let result = create_git_worktree(&repo, &root, "replace", None, &opts);
        assert_eq!(fs::read(target.join("sentinel")).unwrap(), b"safe");
        let success = matches!(mode, "first" | "second");
        if success {
            assert_eq!(result.unwrap().canonical_worktree_path, target);
            let files = WorkspaceFiles::for_operation(opts.operation.clone())
                .with_environment(opts.base_env.clone());
            let path = repo.to_string_lossy();
            assert!(
                files
                    .list_files(&path, None, false, 2)
                    .unwrap()
                    .changes_available
            );
            assert!(
                files
                    .read_file(&path, "README.md", true)
                    .unwrap()
                    .base
                    .is_some()
            );
            assert!(remove_git_worktree(&root, &target, &opts).unwrap());
        } else {
            assert!(
                matches!(result, Err(WorktreeOpError::CreationUnconfirmed)),
                "{mode}"
            );
            if mode == "pointer-error" {
                fs::rename(target.join("saved"), target.join(".git")).unwrap();
            }
            assert!(registered(&repo, &target, &real_git_opts()).unwrap());
            assert!(target.join("README.md").is_file());
        }
        let record = selected.join("received");
        let log = fs::read_to_string(&record).unwrap();
        assert!(!other.join("received").exists());
        assert_eq!(log.lines().filter(|s| *s == "add").count(), 1);
        assert_eq!(
            log.lines().filter(|s| *s == "remove").count(),
            usize::from(success)
        );
        assert_eq!(
            log.lines().filter(|s| *s == "prune").count(),
            usize::from(success)
        );
        if success {
            for command in [
                "branch", "probe", "status", "diff", "show", "refs", "base", "conflict", "list",
            ] {
                assert!(log.lines().any(|s| s == command), "{command}");
            }
        } else {
            assert_eq!(
                log.lines().filter(|s| *s == "list").count(),
                1 + usize::from(mode.starts_with("list"))
            );
        }
        fs::remove_file(record).unwrap();
    }
    fs::remove_dir_all(temp).unwrap();
}

#[test]
fn wgit_file_limits_and_failures_in_both_views() {
    let temp = test_root("limits");
    let [a, b] = fixture(&temp);
    let repo = temp.join("repo");
    init_real_repo(&repo);
    let path = repo.to_string_lossy();
    let root = temp.join("worktrees");
    fs::write(repo.join("README.md"), "modified").unwrap();
    for mode in [
        "probe-error",
        "nonzero",
        "timeout",
        "missing-nul",
        "rename",
        "status-limit",
        "status-over",
        "diff-error",
        "diff-limit",
        "diff-over",
        "show-limit",
        "show-over",
    ] {
        let opts = options(&repo, &root, [&a, &b], mode);
        let received = a.join("received");
        fs::write(&received, b"").unwrap();
        let files =
            WorkspaceFiles::for_operation(opts.operation.clone()).with_environment(opts.base_env);
        let files = if mode == "timeout" {
            files.with_git(None, Vec::new(), Duration::from_millis(800))
        } else {
            files
        };
        if mode.starts_with("show") {
            let base = files
                .read_file(&path, "README.md", true)
                .unwrap()
                .base
                .unwrap();
            if mode == "show-limit" {
                assert!(matches!(base,BoundedFileData::Bytes(ref v) if v.len()==524_288));
            } else {
                assert!(matches!(
                    base,
                    BoundedFileData::ExceedsLimit {
                        actual_len: 524_289
                    }
                ));
            }
            assert_eq!(
                fs::read_to_string(&received)
                    .unwrap()
                    .lines()
                    .collect::<Vec<_>>(),
                ["probe", "show"]
            );
            continue;
        }
        for changed_only in [false, true] {
            let list = files.list_files(&path, None, changed_only, 4).unwrap();
            let valid = mode.starts_with("diff") || mode == "status-limit";
            let observed = fs::read_to_string(&received).unwrap();
            let expected = if mode == "probe-error" {
                "probe"
            } else if valid {
                "diff"
            } else {
                "status"
            };
            assert_eq!(observed.lines().last(), Some(expected), "{mode}");
            fs::write(&received, b"").unwrap();
            assert_eq!(list.changes_available, valid, "{mode}");
            assert_eq!(list.changed.len(), usize::from(valid), "{mode}");
            if valid {
                let entry = &list.changed[0];
                assert_eq!(entry.path, "README.md");
                assert_eq!(entry.change_kind, Some(ChangeKind::Modified));
                if mode == "diff-limit" {
                    assert_eq!((entry.additions, entry.deletions), (Some(7), Some(2)));
                }
                if matches!(mode, "diff-error" | "diff-over") {
                    assert_eq!((entry.additions, entry.deletions), (None, None));
                }
            } else {
                assert_eq!(
                    list.unchanged.iter().any(|p| p == "README.md"),
                    !changed_only
                );
                assert_eq!(
                    files
                        .read_file(&path, "README.md", false)
                        .unwrap()
                        .current
                        .byte_len(),
                    8
                );
            }
        }
    }
    fs::remove_dir_all(temp).unwrap();
}

fn admin(wt: &Path) -> PathBuf {
    PathBuf::from(
        fs::read_to_string(wt.join(".git"))
            .unwrap()
            .trim()
            .strip_prefix("gitdir: ")
            .unwrap(),
    )
}

fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn visit(root: &Path, dir: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                visit(root, &path, files);
            } else {
                assert!(entry.file_type().unwrap().is_file());
                files.insert(
                    path.strip_prefix(root).unwrap().to_owned(),
                    fs::read(&path).unwrap(),
                );
            }
        }
    }
    let mut files = BTreeMap::new();
    visit(dir, dir, &mut files);
    assert!(!files.is_empty());
    files
}

#[test]
fn wgit_cross_repository_forgery_and_prunable_neighbor() {
    let temp = test_root("foreign");
    let root = temp.join("worktrees");
    let repo = temp.join("repo");
    let foreign = temp.join("foreign");
    init_real_repo(&repo);
    init_real_repo(&foreign);
    let opts = real_git_opts();
    let create = |r: &Path, branch: &str| {
        create_git_worktree(r, &root, branch, None, &opts)
            .unwrap()
            .canonical_worktree_path
    };
    let target = create(&repo, "target");
    let sibling = create(&repo, "sibling");
    let other = create(&foreign, "target");
    let sibling_admin = admin(&sibling);
    let other_admin = admin(&other);
    let pointer = target.join(".git");
    let back = other_admin.join("gitdir");
    let saved = fs::read(&pointer).unwrap();
    let old_back = fs::read(&back).unwrap();
    fs::write(target.join("sentinel"), b"target").unwrap();
    fs::write(other.join("sentinel"), b"other").unwrap();
    fs::copy(admin(&target).join("gitdir"), &back).unwrap();
    fs::copy(other.join(".git"), &pointer).unwrap();
    // 双向指针和另一仓库的登记均匹配，物理布局仍属于原仓库。
    assert!(registered(&foreign, &target, &opts).unwrap());
    assert!(remove_git_worktree(&root, &target, &opts).is_err());
    assert_eq!(fs::read(target.join("sentinel")).unwrap(), b"target");
    assert_eq!(fs::read(other.join("sentinel")).unwrap(), b"other");
    fs::write(&back, old_back).unwrap();
    fs::write(&pointer, saved).unwrap();
    assert!(registered(&foreign, &other, &opts).unwrap());
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let _blocked = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&pointer)
            .unwrap();
        assert!(remove_git_worktree(&root, &target, &opts).is_err());
        assert!(target.join("sentinel").exists());
    }
    let moved = temp.join("moved");
    fs::rename(&sibling, &moved).unwrap();
    let tree = snapshot(&moved);
    let records = snapshot(&sibling_admin);
    let preview = run_git_args(
        &repo,
        &["worktree", "prune", "--dry-run", "--verbose"],
        &opts,
    )
    .unwrap();
    assert_eq!(preview.exit_code, 0);
    let name = sibling_admin.file_name().unwrap().to_str().unwrap();
    assert!(
        [preview.stdout, preview.stderr]
            .iter()
            .any(|bytes| String::from_utf8_lossy(bytes).contains(name))
    );
    assert!(remove_git_worktree(&root, &target, &opts).unwrap());
    assert!(tree == snapshot(&moved) && records == snapshot(&sibling_admin));
    assert!(registered(&repo, &sibling, &opts).unwrap());
    assert!(
        probe_git_repo(&repo, &opts)
            .unwrap()
            .unwrap()
            .local_branches
            .iter()
            .any(|s| s == "target")
    );
    fs::remove_dir_all(temp).unwrap();
}

#[test]
fn wgit_real_status_in_both_views() {
    let temp = test_root("status");
    let repo = temp.join("repo");
    let new = temp.join("new");
    fs::create_dir_all(&new).unwrap();
    init_real_repo(&repo);
    let files = WorkspaceFiles::new(ManagedProcessRegistry::new());
    fs::write(new.join("pending"), b"new").unwrap();
    for changed_only in [true, false] {
        let plain = files
            .list_files(&new.to_string_lossy(), None, changed_only, 4)
            .unwrap();
        assert!(!plain.changes_available && plain.changed.is_empty());
        let clean = files
            .list_files(&repo.to_string_lossy(), None, changed_only, 4)
            .unwrap();
        assert!(clean.changes_available && clean.changed.is_empty());
    }
    run_real_git(&new, &["init", "-b", "main"]);
    let nested = repo.join("nested");
    fs::create_dir_all(nested.join("src")).unwrap();
    fs::create_dir_all(nested.join("src2")).unwrap();
    for p in ["src/modified", "src/deleted", "src/binary", "src2/out"] {
        fs::write(nested.join(p), b"base\n").unwrap();
    }
    run_real_git(&repo, &["add", "."]);
    run_real_git(&repo, &["commit", "-m", "nested"]);
    fs::remove_file(nested.join("src/deleted")).unwrap();
    fs::write(nested.join("src/binary"), b"\0binary").unwrap();
    for p in ["src/modified", "src/added", "src2/out"] {
        fs::write(nested.join(p), b"new\n").unwrap();
    }
    for changed_only in [true, false] {
        let unborn = files
            .list_files(&new.to_string_lossy(), None, changed_only, 4)
            .unwrap();
        assert!(
            unborn.changes_available
                && unborn.changed.len() == 1
                && unborn.changed[0].change_kind == Some(ChangeKind::Added)
                && unborn.changed[0].additions.is_none()
                && unborn.changed[0].deletions.is_none()
        );
        let list = files
            .list_files(&nested.to_string_lossy(), Some("src"), changed_only, 4)
            .unwrap();
        assert!(list.changes_available && !list.truncated);
        assert_eq!(list.changed.len(), 4);
        for (path, kind) in [
            ("src/added", ChangeKind::Added),
            ("src/modified", ChangeKind::Modified),
            ("src/deleted", ChangeKind::Deleted),
            ("src/binary", ChangeKind::Modified),
        ] {
            let entry = list.changed.iter().find(|f| f.path == path).unwrap();
            assert_eq!(entry.change_kind, Some(kind));
        }
        let binary = list
            .changed
            .iter()
            .find(|f| f.path == "src/binary")
            .unwrap();
        assert!(binary.additions.is_none() && binary.deletions.is_none());
    }
    fs::remove_dir_all(temp).unwrap();
}

#[test]
#[ignore = "WGIT-002: real 5 s / 30 s command deadlines"]
fn wgit_default_deadlines() {
    let temp = test_root("deadline");
    let [a, b] = fixture(&temp);
    let repo = temp.join("repo");
    init_real_repo(&repo);
    let mut opts = options(&repo, &temp.join("root"), [&a, &b], "default");
    let registry = ManagedProcessRegistry::new();
    opts.operation = crate::GitHost::standalone(registry.clone());
    let files = WorkspaceFiles::for_operation(opts.operation.clone())
        .with_environment(opts.base_env.clone());
    let started = Instant::now();
    let listing = files
        .list_files(&repo.to_string_lossy(), None, false, 4)
        .unwrap();
    let elapsed = started.elapsed();
    assert!(!listing.changes_available && listing.unchanged.iter().any(|p| p == "README.md"));
    assert!((Duration::from_secs(5)..Duration::from_secs(9)).contains(&elapsed));
    let started = Instant::now();
    assert!(matches!(
        list_git_worktrees_for_root(&repo, &opts),
        Err(WorktreeOpError::Timeout)
    ));
    let tree_elapsed = started.elapsed();
    assert!((Duration::from_secs(30)..Duration::from_secs(34)).contains(&tree_elapsed));
    for marker in ["status", "list"] {
        let pid = fs::read_to_string(a.join(marker))
            .unwrap()
            .parse::<u32>()
            .unwrap();
        assert_os_pid_dead(pid, "Git deadline left a live process");
        assert!(!registry.is_pid_managed(pid));
    }
    eprintln!("WGIT-002 files_with_probe={elapsed:?} list={tree_elapsed:?}");
    fs::remove_dir_all(temp).unwrap();
}

#[test]
fn wgit_relative_git_pointers() {
    let temp = test_root("relative");
    let repo = temp.join("main repo");
    init_real_repo(&repo);
    run_real_git(&repo, &["config", "worktree.useRelativePaths", "true"]);
    let root = temp.join("worktrees");
    let opts = real_git_opts();
    let target = compute_managed_worktree_path(&root, &repo, "relative")
        .unwrap()
        .0;
    let created = create_git_worktree(&repo, &root, "relative", None, &opts);
    let forward = admin(&target);
    let dir = canonicalize_workspace_path(&resolve_relative_to(&target, &forward)).unwrap();
    let back = fs::read_to_string(dir.join("gitdir")).unwrap();
    assert!(registered(&repo, &target, &opts).unwrap());
    if forward.is_absolute() {
        let help = run_git_args(&repo, &["worktree", "add", "-h"], &opts).unwrap();
        assert!(!help.stdout_string().contains("relative-paths"));
        eprintln!("relative paths not-run on older Git");
    } else {
        assert!(forward.starts_with(".."));
        assert!(Path::new(back.trim_end()).starts_with(".."));
        assert_eq!(
            canonicalize_workspace_path(&dir.join(back.trim_end())).unwrap(),
            target.join(".git")
        );
    }
    assert_eq!(created.unwrap().canonical_worktree_path, target);
    assert_eq!(
        probe_git_repo(&target, &opts)
            .unwrap()
            .unwrap()
            .main_repo_root,
        repo
    );
    assert_pointer_alias_rejected(&temp, &target, &dir);

    assert!(remove_git_worktree(&root, &target, &opts).unwrap());
    assert!(!registered(&repo, &target, &opts).unwrap());
    fs::remove_dir_all(temp).unwrap();
}

fn assert_pointer_alias_rejected(temp: &Path, target: &Path, dir: &Path) {
    let alias = temp.join("alias");
    fs::create_dir(temp.join("ordinary")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("ordinary", &alias).unwrap();
    #[cfg(windows)]
    assert!(
        std::process::Command::new("cmd")
            .current_dir(temp)
            .args(["/D", "/C", "mklink", "/J", "alias", "ordinary"])
            .output()
            .unwrap()
            .status
            .success()
    );
    for (pointer, prefix, destination) in [
        (target.join(".git"), "gitdir: ", dir.to_path_buf()),
        (dir.join("gitdir"), "", target.join(".git")),
    ] {
        let original = fs::read(&pointer).unwrap();
        let via_alias = alias
            .join("..")
            .join(destination.strip_prefix(temp).unwrap());
        assert_eq!(
            canonicalize_workspace_path(&via_alias).unwrap(),
            destination
        );
        fs::write(&pointer, format!("{prefix}{}", via_alias.display())).unwrap();
        assert!(parse_worktree_gitdir_commondir(target).is_err());
        fs::write(pointer, original).unwrap();
    }
    #[cfg(unix)]
    fs::remove_file(alias).unwrap();
    #[cfg(windows)]
    fs::remove_dir(alias).unwrap();
}

#[cfg(windows)]
#[test]
fn wgit_creation_sharing_conflict_only_rechecks_readonly_proof() {
    use std::os::windows::fs::OpenOptionsExt;
    use std::sync::{Arc, Mutex};

    let temp = test_root("sharing");
    let [a, b] = fixture(&temp);
    for (case, expected_attempts) in [
        ("release", 3),
        ("release-forward", 3),
        ("release-common", 3),
        ("persistent", 5),
        ("invalid", 1),
        ("changed", 2),
        ("replaced", 2),
        ("cancel", 2),
    ] {
        let repo = temp.join(case);
        init_real_repo(&repo);
        let root = temp.join("worktrees");
        let target = compute_managed_worktree_path(&root, &repo, "replace")
            .unwrap()
            .0;
        let mut opts = options(&repo, &root, [&a, &b], case);
        let calls = Arc::new(AtomicUsize::new(0));
        let attempts = calls.clone();
        let operation = opts.operation.clone();
        let locked = Mutex::new(None);
        let release = case.starts_with("release");
        opts.before_owner = Some(Arc::new(move |wt| {
            let attempt = attempts.fetch_add(1, Ordering::Relaxed) + 1;
            let dot_git = wt.join(".git");
            let mut guard = locked.lock().unwrap();
            if attempt == 1 {
                if case == "invalid" {
                    fs::write(dot_git, "invalid").unwrap();
                    return;
                }
                let dir = resolve_relative_to(wt, &admin(wt));
                let pointer = match case {
                    "release-forward" => dot_git,
                    "release-common" => dir.join("commondir"),
                    _ => dir.join("gitdir"),
                };
                let file = fs::OpenOptions::new()
                    .read(true)
                    .share_mode(0)
                    .open(&pointer)
                    .unwrap();
                assert_eq!(File::open(&pointer).unwrap_err().raw_os_error(), Some(32));
                *guard = Some(file);
            } else if case != "persistent" && (!release || attempt == 3) {
                *guard = None;
                match case {
                    "changed" => fs::write(dot_git, "invalid").unwrap(),
                    "replaced" => {
                        let moved = wt.with_extension("moved");
                        fs::rename(wt, &moved).unwrap();
                        fs::create_dir(wt).unwrap();
                        fs::copy(moved.join(".git"), dot_git).unwrap();
                        fs::write(wt.join("sentinel"), b"safe").unwrap();
                    }
                    "cancel" => operation.cancel(),
                    _ => {}
                }
            }
        }));
        let result = create_git_worktree(&repo, &root, "replace", None, &opts);
        opts.before_owner = None;
        assert_eq!(calls.load(Ordering::Relaxed), expected_attempts, "{case}");
        if release {
            assert_eq!(result.unwrap().canonical_worktree_path, target);
        } else {
            assert!(
                matches!(result, Err(WorktreeOpError::CreationUnconfirmed)),
                "{case}"
            );
        }
        assert_eq!(fs::read(target.join("sentinel")).unwrap(), b"safe");
        let record = a.join("received");
        let log = fs::read_to_string(&record).unwrap();
        let count = |command: &str| log.lines().filter(|line| *line == command).count();
        assert_eq!(count("add"), 1);
        assert_eq!(count("list"), 1 + usize::from(release));
        assert_eq!(count("remove") + count("prune"), 0);
        fs::remove_file(record).unwrap();
    }
    fs::remove_dir_all(temp).unwrap();
}
