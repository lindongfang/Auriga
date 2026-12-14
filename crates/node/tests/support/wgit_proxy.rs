use std::{
    env, fs,
    path::Path,
    process::{Command, exit},
};

#[cfg(windows)]
fn wait_for(path: &Path) -> bool {
    use std::time::{Duration, Instant};
    let start = Instant::now();
    while !path.exists() && start.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(5));
    }
    path.exists()
}

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    let bin = env::current_exe().unwrap().parent().unwrap().to_owned();
    let real = fs::read_to_string(bin.join("real")).unwrap();
    let git = || {
        Command::new(&real)
            .args(&args)
            .status()
            .unwrap()
            .code()
            .unwrap()
    };
    let pair = (&*args[0], args.get(1).map_or("", String::as_str));
    if pair == ("worktree", "add")
        && matches!(args[3].as_str(), "primary" | "secondary" | "incomplete")
    {
        let marker = bin.join(format!("add-{}", args[3]));
        if let Err(error) = fs::File::create_new(marker) {
            fs::write(bin.join("duplicate-add"), "").unwrap();
            panic!("unexpected repeated add: {:?}", error.kind());
        }
    }
    // 单独制造登记截断，确认节点诊断不回传给客户端，也不会重做 add。
    if pair == ("worktree", "list")
        && bin.join("add-incomplete").exists()
        && !bin.join("incomplete-checked").exists()
    {
        fs::File::create_new(bin.join("incomplete-checked")).unwrap();
        print!("worktree diagnostic-sentinel\0");
        return;
    }
    if pair == ("worktree", "remove") {
        let name = Path::new(&args[4]).file_name().unwrap().to_str().unwrap();
        fs::write(bin.join(name), "attempted").unwrap();
        if name.starts_with("blocked-") {
            eprintln!("diagnostic-sentinel");
            exit(1);
        }
    }
    if pair == ("worktree", "list") && bin.join("lose").exists() {
        let path = fs::read_to_string(bin.join("lose")).unwrap();
        let path = Path::new(&path);
        if path.join(".git").is_file() {
            let count = bin.join("verified");
            if count.exists() {
                fs::remove_file(path.join(".git")).unwrap();
            } else {
                fs::write(count, "").unwrap();
            }
        }
    }
    if pair == ("worktree", "add") && matches!(args[3].as_str(), "primary" | "secondary") {
        let status = git();
        if status != 0 {
            exit(status);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let active = bin.join("active");
            let held = bin.join("held");
            if fs::File::create_new(&active).is_ok() {
                // 若另一条 add 也已写完，保持本树的 HEAD 独占，直至另一条确认查询返回。
                if wait_for(&bin.join("overlap")) {
                    let wt = Path::new(&args[5]);
                    let pointer = fs::read_to_string(wt.join(".git")).unwrap();
                    let admin = wt.join(pointer.trim_end().strip_prefix("gitdir: ").unwrap());
                    let _lock = fs::OpenOptions::new()
                        .read(true)
                        .share_mode(0)
                        .open(admin.join("HEAD"))
                        .unwrap();
                    fs::write(&held, "").unwrap();
                    assert!(wait_for(&bin.join("listed")));
                }
                fs::write(bin.join("done"), "").unwrap();
            } else if !bin.join("done").exists() {
                fs::write(bin.join("overlap"), "").unwrap();
                assert!(wait_for(&held));
            }
        }
        return;
    }
    let status = git();
    if pair == ("worktree", "list") && bin.join("held").exists() {
        fs::write(bin.join("listed"), "").unwrap();
    }
    exit(status)
}
