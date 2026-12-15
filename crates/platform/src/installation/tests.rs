use super::*;

#[test]
fn known_layout_and_names_only() {
    for image in ["auri.exe", "AURI-DESKTOP.EXE"] {
        for version in ["0.0.1", "0.1.0", "255.255.65535"] {
            let path = format!(r"C:\User\Programs\Auriga\{version}\{image}");
            assert_eq!(local_root(Path::new(&path)), Some(Path::new(r"C:\User")));
        }
    }
    for path in [
        r"C:\User\Programs\Auriga\0.1\auri.exe",
        r"C:\User\Programs\Auriga\0.1.0.0\auri.exe",
        r"C:\User\Programs\Auriga\0.1.65536\auri.exe",
        r"C:\User\Programs\Auriga\256.0.0\auri.exe",
        r"C:\User\Programs\Auriga\0..1\auri.exe",
        r"C:\User\Programs\Auriga\0.1.0\other.exe",
        r"C:\User\Programs\Other\0.1.0\auri.exe",
        r"C:\User\Other\Auriga\0.1.0\auri.exe",
        r"C:\User\bin\auri-desktop.exe",
    ] {
        assert!(local_root(Path::new(path)).is_none());
    }
}

#[test]
fn image_and_maintenance_exclude_each_other_across_versions() {
    let root = std::env::temp_dir().join(format!(
        "auriga-install-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).expect("fresh test directory");
    let programs = root.join("Programs");
    let product = programs.join("Auriga");
    let maintenance = root.join(MAINTENANCE);
    let isolated = root.join("auri.exe");
    fs::write(&isolated, b"independent").unwrap();
    for (version, name) in [("0.0.1", "auri.exe"), ("0.1.0", "auri-desktop.exe")] {
        let dir = product.join(version);
        fs::create_dir_all(&dir).unwrap();
        let image = dir.join(name);
        fs::write(&image, b"test").unwrap();
        let guard = acquire(&image).expect("first entry");
        let second = acquire(&image).expect("concurrent read");
        let write = || OpenOptions::new().write(true).open(&image);
        fs::create_dir(&maintenance).unwrap();
        assert!(acquire(&image).is_err());
        drop(acquire(&isolated).expect("independent copy"));
        drop(second);
        assert_eq!(
            write().expect_err("read-only share").raw_os_error(),
            Some(32)
        );
        drop(guard);
        drop(write().expect("no application running"));
        fs::remove_dir(&maintenance).unwrap();
        fs::write(&maintenance, b"unknown").unwrap();
        assert!(acquire(&image).is_err());
        fs::remove_file(&maintenance).unwrap();
        drop(acquire(&image).expect("reopen"));
        assert_eq!(fs::read(&image).unwrap(), b"test");
        fs::remove_file(image).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    fs::remove_file(isolated).unwrap();
    fs::remove_dir(product).unwrap();
    fs::remove_dir(programs).unwrap();
    fs::remove_dir(root).unwrap();
}
