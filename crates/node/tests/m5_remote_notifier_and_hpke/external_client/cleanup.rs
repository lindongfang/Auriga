//! 模拟观察器卡住、进程退出后另一端仍持有写端，以及结束后的异常输出。
use super::*;
use std::io::PipeWriter;

#[test]
fn npkg_observer_replaced_root_is_not_deleted() {
    let outer = TempTestDir::new_private("npkg-root-identity");
    let path = outer.sub("isolated");
    fs::create_dir(&path).unwrap();
    let root = Root::from(TempTestDir { path: path.clone() });
    assert!(root.unchanged());
    let original = outer.sub("original");
    fs::rename(&path, &original).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(!root.unchanged());
    drop(root);
    assert!(path.is_dir() && original.is_dir());
}

fn synthetic(root: &Root, mut command: Command) -> (Observer<'_>, PipeWriter) {
    let (reader, writer) = std::io::pipe().unwrap();
    let process = command
        .stdout(writer.try_clone().unwrap())
        .spawn()
        .expect("synthetic observer");
    let remote = Observer {
        root,
        process,
        stdout: Some(fs::File::from(OwnedPipe::from(reader))),
        bytes: Vec::new(),
        finished: false,
    };
    (remote, writer)
}

fn exited(root: &Root) -> (Observer<'_>, PipeWriter) {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--list", "--exact", "no-such-test"]);
    let (mut remote, writer) = synthetic(root, command);
    assert!(
        direct::wait_until(&mut remote.process, Instant::now() + EXIT_LIMIT)
            .unwrap()
            .success()
    );
    // 丢掉测试运行器的固定输出后，仍有一份写端留在本测试内。
    remote.read().unwrap();
    remote.bytes.clear();
    (remote, writer)
}

#[tokio::test]
async fn npkg_observer_open_pipe_after_exit_retains_root() {
    let outer = TempTestDir::new_private("npkg-held-pipe");
    let path = outer.sub("isolated");
    fs::create_dir(&path).unwrap();
    let root = Root::from(TempTestDir { path: path.clone() });
    let (mut remote, mut writer) = exited(&root);
    writer.write_all(b"final\r\n").unwrap();
    assert_eq!(remote.next().await, "final");
    let start = Instant::now();
    let finish = remote.finish_until(start + Duration::from_millis(50)).await;
    assert_eq!(finish, Err("observer pipe still open"));
    drop(remote);
    drop(root);
    assert!(start.elapsed() < Duration::from_secs(3));
    assert!(path.is_dir());
    drop(writer);
}

#[tokio::test]
async fn npkg_observer_trailing_or_oversized_output_fails() {
    let root = Root::from(TempTestDir::new_private("npkg-trailing-output"));
    let (mut remote, mut writer) = exited(&root);
    writer.write_all(b"final\nextra\n").unwrap();
    drop(writer);
    assert_eq!(remote.next().await, "final");
    assert_eq!(
        remote.finish_until(Instant::now() + EXIT_LIMIT).await,
        Err("unexpected trailing observer output")
    );
    drop(remote);

    let (mut remote, mut writer) = exited(&root);
    remote.bytes.resize(8192, b'a');
    writer.write_all(b"x").unwrap();
    drop(writer);
    assert!(remote.read().is_err());
    drop(remote);
    let path = root.path.clone();
    drop(root);
    assert!(!path.exists());
}

#[tokio::test]
async fn npkg_observer_cancelled_during_read_reaps_child() {
    use support::process_identity::{Launch, Snapshot};
    let root = Root::from(TempTestDir::new_private("npkg-cancel-observer"));
    let (mut remote, writer) = synthetic(&root, direct::delayed_child());
    drop(writer);
    let pid = remote.process.id();
    let launch = Launch::new(pid, auriga_platform::process::test_process_creation(pid));
    let start = Instant::now();
    let work = async move {
        // 忽略测试运行器的启动输出，等待合成子进程结束。
        loop {
            let _ = remote.next().await;
        }
    };
    assert!(
        tokio::time::timeout(Duration::from_millis(50), work)
            .await
            .is_err()
    );
    assert!(start.elapsed() < Duration::from_secs(3));
    assert!(
        Snapshot::read(&[launch])
            .unwrap()
            .remaining(&[launch])
            .is_empty()
    );
    let path = root.path.clone();
    drop(root);
    assert!(!path.exists());
}
