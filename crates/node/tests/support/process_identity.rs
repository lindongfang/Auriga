//! 一次启动对应一条记录。夹具和观察者都从系统读取同一平台的创建标识。
use std::io;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Launch {
    pub pid: u32,
    pub created: Option<u64>,
}

impl Launch {
    pub fn new(pid: u32, created: Option<u64>) -> Self {
        assert_ne!(pid, 0, "启动记录缺少有效编号");
        Self {
            pid,
            created: created.filter(|&time| time != 0),
        }
    }
}

/// 旁文件与原日志可能由多个进程交错写入。按编号内的启动顺序匹配，
/// 条数不符时无法确定哪次缺失，保守地将该编号的所有身份视为未知。
pub fn pair_launches(pids: &[u32], identities: &str) -> Vec<Launch> {
    use std::collections::{BTreeMap, VecDeque};
    let mut times = BTreeMap::<u32, VecDeque<Option<u64>>>::new();
    for line in identities.lines() {
        if let Some((pid, time)) = line.split_once(' ')
            && let Ok(pid) = pid.parse()
        {
            times.entry(pid).or_default().push_back(time.parse().ok());
        }
    }
    times.retain(|pid, values| pids.iter().filter(|p| *p == pid).count() == values.len());
    pids.iter()
        .map(|&pid| {
            Launch::new(
                pid,
                times.get_mut(&pid).and_then(VecDeque::pop_front).flatten(),
            )
        })
        .collect()
}

pub fn read_pid_log(path: &std::path::Path) -> Vec<Launch> {
    let raw = match std::fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => panic!("read PID log: {error}"),
    };
    let pids = raw
        .lines()
        .map(|line| line.trim().parse::<u32>().expect("plain PID"))
        .collect::<Vec<_>>();
    let identities =
        std::fs::read_to_string(path.with_added_extension("creation")).unwrap_or_default();
    pair_launches(&pids, &identities)
}

pub struct Snapshot(Vec<(u32, Option<u64>)>);

impl Snapshot {
    pub fn read(launches: &[Launch]) -> io::Result<Self> {
        #[cfg(windows)]
        let result = auriga_platform::process::test_windows_processes(
            &launches.iter().map(|p| p.pid).collect::<Vec<_>>(),
        );
        #[cfg(unix)]
        let result = super::live_os_process_ids()
            .map_err(io::Error::other)
            .and_then(|pids| {
                if !pids.contains(&std::process::id()) {
                    return Err(io::Error::other("process table missing observer"));
                }
                Ok(pids
                    .into_iter()
                    .map(|pid| {
                        let created = if launches.iter().any(|p| p.pid == pid) {
                            auriga_platform::process::test_process_creation(pid)
                        } else {
                            None
                        };
                        (pid, created)
                    })
                    .collect())
            });
        Self::from_sample(result)
    }

    pub fn from_sample(sample: io::Result<Vec<(u32, Option<u64>)>>) -> io::Result<Self> {
        let rows = sample?;
        if rows.is_empty() {
            return Err(io::Error::other("empty process table"));
        }
        Ok(Self(rows))
    }

    pub fn pids(&self) -> impl Iterator<Item = u32> + '_ {
        self.0.iter().map(|p| p.0)
    }

    // 证明启动仍在运行要取得正面身份。缺身份时既不能确认存活，也不能排除残留。
    pub fn confirms(&self, launch: Launch) -> bool {
        matches!(launch.created, Some(time) if time != 0)
            && self.0.contains(&(launch.pid, launch.created))
    }

    pub fn remaining(&self, launches: &[Launch]) -> Vec<u32> {
        launches
            .iter()
            .filter(|launch| {
                self.0.iter().any(|&(pid, now)| {
                    pid == launch.pid
                        && !matches!((launch.created, now),
                    (Some(old), Some(new)) if old != 0 && new != 0 && old != new)
                })
            })
            .map(|p| p.pid)
            .collect()
    }
}

pub fn report(stage: &str, launches: &[Launch]) {
    let known = launches.iter().filter(|p| p.created.is_some()).count();
    eprintln!("{stage} launches={} identities={known}", launches.len());
    assert_eq!(known, launches.len(), "{stage} 缺少启动身份");
}

pub fn assert_identity_controls() {
    let pid = std::process::id();
    let created =
        auriga_platform::process::test_current_process_creation().expect("current creation");
    let current = Launch::new(pid, Some(created));
    let previous = if created == 1 { 2 } else { 1 };
    let prior = Launch::new(pid, Some(previous));
    let unknown = Launch::new(pid, None);
    let live = Snapshot::read(&[current]).expect("system enumeration");
    assert!(live.confirms(current));
    assert!(!live.confirms(prior));
    assert!(!live.confirms(unknown));
    assert!(Snapshot::read(&[current]).unwrap().confirms(current));
    assert_eq!(live.remaining(&[current, prior, unknown]), [pid, pid]);
    assert!(live.remaining(&[prior]).is_empty());
    // 首次与末次都有可能对应仍活跃的记录，不允许按编号去重。
    assert_eq!(live.remaining(&[current, prior]), [pid]);
    assert_eq!(live.remaining(&[prior, current]), [pid]);
    let indistinguishable = Snapshot(vec![(pid, Some(created))]);
    assert_eq!(indistinguishable.remaining(&[current]), [pid]);
    for missing in [None, Some(0)] {
        let incomplete = Snapshot(vec![(pid, missing)]);
        assert!(!incomplete.confirms(unknown));
        assert!(!incomplete.confirms(current));
        assert_eq!(incomplete.remaining(&[prior]), [pid]);
    }
    assert!(
        Snapshot(vec![(pid + 1, None)])
            .remaining(&[unknown])
            .is_empty()
    );
    assert!(Snapshot::from_sample(Err(io::Error::other("enumeration failed"))).is_err());
    let incomplete = pair_launches(&[pid, pid], &format!("{pid} 1"));
    assert_eq!(live.remaining(&incomplete), [pid, pid]);
    let other = pid + 1;
    let recorded = pair_launches(
        &[pid, other, pid],
        &format!("{other} 1\n{pid} {created}\n{pid} {previous}"),
    );
    assert_eq!(recorded, [current, Launch::new(other, Some(1)), prior]);
}
