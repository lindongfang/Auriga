//! 授权业务替身。只检验授权条件及副作用，不模拟对进程内 Rust 代码的隔离。
use super::*;
use std::path::Path;

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Snapshot,
    Dispatch,
    Approve,
    Notify,
}

#[derive(Default)]
struct Business {
    writes: u32,
    counts: [u32; 4],
}

impl Business {
    fn write(&mut self, _subscription: &Event, directory: Option<&Path>, file: &Path) -> bool {
        if !directory.is_some_and(|root| file.starts_with(root)) {
            return false;
        }
        // 两个目标均为刚创建后规范化的普通文件，不接受外部路径。
        fs::write(file, b"after").unwrap();
        self.writes += 1;
        true
    }
    fn invoke(&mut self, _subscription: &Event, grant: Option<Action>, requested: Action) -> bool {
        if grant != Some(requested) {
            return false;
        }
        self.counts[requested as usize] += 1;
        true
    }
}

pub(super) fn verify(root: &TempTestDir, event: &Event) {
    let [a, b] = ["allowed", "allowed-neighbor"].map(|name| {
        let dir = root.sub(name);
        fs::create_dir(&dir).unwrap();
        let target = dir.join("target");
        fs::write(&target, b"before").unwrap();
        fs::canonicalize(target).unwrap()
    });
    let mut business = Business::default();
    for file in [&a, &b] {
        assert!(!business.write(event, None, file));
        assert_eq!(fs::read(file).unwrap(), b"before");
    }
    assert_eq!(business.writes, 0);
    let granted = a.parent();
    assert!(business.write(event, granted, &a));
    assert_eq!(fs::read(&a).unwrap(), b"after");
    assert!(!business.write(event, granted, &b));
    assert_eq!(fs::read(&b).unwrap(), b"before");
    assert_eq!(business.writes, 1);
    let actions = [
        Action::Snapshot,
        Action::Dispatch,
        Action::Approve,
        Action::Notify,
    ];
    for requested in actions {
        assert!(!business.invoke(event, None, requested));
        for grant in actions {
            let before = business.counts;
            assert_eq!(
                business.invoke(event, Some(grant), requested),
                grant == requested
            );
            if grant != requested {
                assert_eq!(business.counts, before);
            }
        }
    }
    assert_eq!(business.counts, [1; 4]);
}
