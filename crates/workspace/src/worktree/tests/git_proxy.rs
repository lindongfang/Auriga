use std::{
    env, fs,
    io::{Read, Write},
    path::PathBuf,
    process::{exit, Command},
    time::Duration,
};

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    let bin = env::current_exe().unwrap().parent().unwrap().to_owned();
    let mode = env::var("CASE").unwrap_or_default();
    let repo = PathBuf::from(env::var_os("REPO").unwrap());
    let wt = PathBuf::from(env::var_os("WT").unwrap());
    let arg: Vec<_> = args.iter().map(String::as_str).collect();
    let check = || {
        assert_eq!(
            env::current_dir().unwrap().canonicalize().unwrap(),
            repo.canonicalize().unwrap()
        );
        for k in ["GIT_TERMINAL_PROMPT", "GIT_OPTIONAL_LOCKS"] {
            assert_eq!(env::var(k).unwrap(), "0");
        }
        assert!(env::var_os("AURIGA_OWNER_CHANNEL").is_none());
        assert_eq!(std::io::stdin().read(&mut [0]).unwrap(), 0);
    };
    check();
    let name = match arg.as_slice() {
        ["-c", "core.quotepath=false", "rev-parse", "--show-toplevel", "--show-prefix"] => "probe",
        ["-c", "core.quotepath=false", "status", "--porcelain=v1", "-z", "-uall", "--", "."] => {
            "status"
        }
        ["-c", "core.quotepath=false", "diff", "--numstat", "-z", "HEAD", "--", "."] => "diff",
        ["-c", "core.quotepath=false", "show", "HEAD:README.md"] => "show",
        ["rev-parse", "--is-inside-work-tree" | "--show-toplevel" | "--git-common-dir"] => "root",
        ["rev-parse", "--abbrev-ref", "HEAD"] => "branch",
        ["for-each-ref", "--format=%(refname:short)", "refs/heads"] => "refs",
        ["show-ref", "--verify", "--quiet", "refs/heads/replace"] => "conflict",
        ["rev-parse", "--verify", "--quiet", "HEAD^{commit}"] => "base",
        ["worktree", "add", "-b", "replace", "--", path, "HEAD"] if PathBuf::from(path) == wt => {
            "add"
        }
        ["worktree", "list", "--porcelain", "-z"] => "list",
        ["worktree", "remove", "--force", "--", path] if PathBuf::from(path) == wt => "remove",
        ["worktree", "prune", "--dry-run"] => "prune",
        _ => panic!("unexpected invocation"),
    };
    writeln!(
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(bin.join("received"))
            .unwrap(),
        "{name}"
    )
    .unwrap();
    let extra = usize::from(mode.ends_with("over"));
    match (name, mode.as_str()) {
        ("probe", "probe-error") | ("status", "nonzero") | ("diff", "diff-error") => exit(1),
        ("probe", "default" | "timeout") => {
            println!("{}\n", repo.display());
            return;
        }
        ("status", "default") | ("list", "default") => {
            fs::write(bin.join(name), std::process::id().to_string()).unwrap();
            std::thread::sleep(Duration::from_secs(50));
            return;
        }
        ("status", "timeout") => {
            std::thread::sleep(Duration::from_secs(10));
            return;
        }
        ("status", "missing-nul") => {
            print!(" M README.md\0?? missing");
            return;
        }
        ("status", "rename") => {
            print!(" M README.md\0R  missing\0");
            return;
        }
        ("status", "status-limit" | "status-over") => {
            let mut data = b" M README.md\0".to_vec();
            data.extend_from_slice(b"?? target/");
            data.resize(4_194_303, b'x');
            data.push(0);
            if extra > 0 {
                data.push(b'x')
            }
            std::io::stdout().write_all(&data).unwrap();
            return;
        }
        ("diff", "diff-limit" | "diff-over") => {
            let mut data = b"7\t2\tREADME.md\0-\t-\ttarget/".to_vec();
            data.resize(4_194_303, b'x');
            data.push(0);
            if extra > 0 {
                data.push(b'x')
            }
            std::io::stdout().write_all(&data).unwrap();
            return;
        }
        ("show", "show-limit" | "show-over") => {
            std::io::stdout()
                .write_all(&vec![b'x'; 524_288 + extra])
                .unwrap();
            return;
        }
        ("list", "list-absent") if wt.exists() => {
            let output = Command::new(env::var_os("REAL_GIT").unwrap())
                .args(&args)
                .output()
                .unwrap();
            assert!(output.status.success());
            let end = output
                .stdout
                .windows(2)
                .position(|pair| pair == b"\0\0")
                .unwrap()
                + 2;
            assert!(end < output.stdout.len());
            std::io::stdout().write_all(&output.stdout[..end]).unwrap();
            return;
        }
        ("list", "list-error") if wt.exists() => exit(2),
        ("list", "list-short") if wt.exists() => {
            print!("worktree incomplete\0");
            return;
        }
        ("list", "list-over") if wt.exists() => {
            std::io::stdout().write_all(&vec![b'x'; 1_048_577]).unwrap();
            return;
        }
        _ => {}
    }
    let status = Command::new(env::var_os("REAL_GIT").unwrap())
        .args(&args)
        .status()
        .unwrap();
    if name == "add" && status.success() {
        fs::write(wt.join("sentinel"), b"safe").unwrap();
        match mode.as_str() {
            "add-error" => exit(3),
            "second" => std::io::stderr().write_all(&vec![b'e'; 1_048_577]).unwrap(),
            "add-over" => std::io::stdout().write_all(&vec![b'x'; 1_048_577]).unwrap(),
            "pointer-error" => {
                fs::rename(wt.join(".git"), wt.join("saved")).unwrap();
            }
            _ => {}
        }
    }
    exit(status.code().unwrap());
}
