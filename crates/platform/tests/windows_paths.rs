#![cfg(windows)]

use auriga_platform::fs::controlled::{Budget, Directory, DirectoryIdentity, Fault, Kind};
use std::{fs, os::windows::ffi::OsStrExt, path::Path, sync::OnceLock};

fn units(path: &Path) -> usize {
    path.as_os_str().encode_wide().count()
}

fn exercise(root: &Path, other: &Path, expected_units: usize) -> Result<(), Fault> {
    let fallback = OnceLock::new();
    let probe = || Directory::neutral(Some(root), "acp-probe-cwd", &fallback);
    let first = probe()?;
    eprintln!("neutral_ready={} units", units(first.path()));
    let identity = DirectoryIdentity::open(first.path())?;
    let second = Directory::neutral(Some(other), "acp-probe-cwd", &fallback)?;
    assert!(identity.matches(second.path()));
    assert!(identity.matches(&other.join(r"runtime\acp-probe-cwd")));
    assert_eq!(units(first.path()), expected_units + 22);
    assert_eq!(units(second.path()), expected_units + 22);
    assert!(fallback.get().is_none());
    assert!(fs::rename(first.path(), first.path().with_file_name("moved")).is_err());
    let child = first.exclusive("child")?;
    assert_eq!(probe().unwrap_err().kind, Kind::NotEmpty);
    let file = child.copy("proof", &mut &b"proof"[..])?;
    file.verify()?;
    assert_eq!(fs::read(file.path()).unwrap(), b"proof");
    assert!(file.remove(&mut Budget::default())?);
    drop(file);
    child.remove_empty()?;
    drop(child);
    second.check_empty()
}

#[test]
fn windows_neutral_directory_crosses_create_and_open_limits() {
    let temp = std::env::temp_dir().join(format!(
        "br-{:016x}",
        auriga_platform::random::generate_host_boot_id().unwrap()
    ));
    fs::create_dir(&temp).unwrap();
    // TEMP 可能含 8.3 短名。用普通物理根补齐样本，扩展前缀只在构造另一种输入时加入。
    let physical = temp.canonicalize().unwrap();
    let raw = physical.to_str().expect("Unicode test directory");
    let temp = if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        std::path::PathBuf::from(format!(r"\\{unc}"))
    } else {
        std::path::PathBuf::from(raw.strip_prefix(r"\\?\").unwrap_or(raw))
    };
    let mut failures = 0;
    for (target, wide) in [
        (64, false),
        (124, false),
        (152, true),
        (170, true),
        (225, false),
        (226, false),
        (237, false),
        (238, false),
        (239, false),
        (240, false),
        (264, false),
        (282, false),
        (480, true),
        (1060, false),
        (1120, false),
    ] {
        for extended in [false, true] {
            let mut root = temp.join("r");
            if wide {
                for _ in 0..if target == 480 { 7 } else { 1 } {
                    root.push("星".repeat(56));
                }
            }
            while units(&root) + 1 < target {
                let remaining = target - units(&root) - 1;
                root.push("w".repeat(if remaining > 110 { 108 } else { remaining }));
            }
            // 非标准临时目录也报告实测长度，不能把目标长度当成命中。
            fs::create_dir_all(&root).unwrap();
            let canonical = root.canonicalize().unwrap();
            let (a, b) = if extended {
                (&canonical, &root)
            } else {
                (&root, &canonical)
            };
            let result = exercise(a, b, units(&root));
            eprintln!(
                "target={target} extended={extended} units={} bytes={} result={result:?}",
                units(a),
                a.as_os_str().len()
            );
            failures += usize::from(result.is_err());
            fs::remove_dir_all(temp.join("r")).unwrap();
            assert!(!root.try_exists().unwrap());
        }
    }
    fs::remove_dir(&temp).unwrap();
    assert_eq!(failures, 0);
}

#[test]
fn long_directory_keeps_component_and_identity_checks() {
    let temp = Directory::temporary("br-reject").unwrap();
    let parent = temp.directory().exclusive(&"x".repeat(140)).unwrap();
    let child = parent.directory().exclusive(&"y".repeat(140)).unwrap();
    let directory = child.directory();
    assert!(units(directory.path()) > 260);
    for name in [
        "", ".", "..", "a/b", r"a\b", "a:b", "a\0b", "CON", "NUL.txt", "x.", "x ",
    ] {
        assert_eq!(directory.exclusive(name).unwrap_err().kind, Kind::Range);
    }
    directory.check_empty().unwrap();

    let file = child.copy("occupied", &mut &b"original"[..]).unwrap();
    assert!(directory.private("occupied").is_err());
    assert_eq!(fs::read(file.path()).unwrap(), b"original");
    let previous = file.path().with_extension("old");
    fs::rename(file.path(), &previous).unwrap();
    fs::write(file.path(), b"replacement").unwrap();
    assert_eq!(
        file.remove(&mut Budget::default()).unwrap_err().kind,
        Kind::Identity
    );
    assert_eq!(fs::read(file.path()).unwrap(), b"replacement");
    fs::remove_file(file.path()).unwrap();
    fs::rename(previous, file.path()).unwrap();
    assert!(file.remove(&mut Budget::default()).unwrap());
    drop(file);
    child.remove_empty().unwrap();
    drop(child);
    parent.remove_empty().unwrap();
    drop(parent);
    temp.remove_empty().unwrap();
}

#[test]
fn missing_working_directory_preserves_native_error() {
    use auriga_platform::{
        PlatformError,
        process::{ManagedProcessRegistry, ManagedProcessSpec},
    };

    let temp = Directory::temporary("br-spawn").unwrap();
    let mut spec = ManagedProcessSpec::new(std::env::current_exe().unwrap());
    spec.args.push("--list".into());
    let missing = temp.directory().path().join("absent-private-marker");
    let occupied = temp.directory().path().join("file-private-marker");
    fs::write(&occupied, b"preserve").unwrap();
    for cwd in [missing, occupied.clone()] {
        spec.cwd = Some(cwd);
        let err = ManagedProcessRegistry::new()
            .spawn(&spec)
            .expect_err("invalid cwd cannot start");
        assert!(!err.to_string().contains("private-marker"));
        assert!(
            matches!(err, PlatformError::Io {source, ..} if source.raw_os_error() == Some(267))
        );
    }
    assert_eq!(fs::read(&occupied).unwrap(), b"preserve");
    fs::remove_file(occupied).unwrap();
    temp.remove_empty().unwrap();
}
