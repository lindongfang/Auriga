//! 独占临时根及 Windows 长路径样本，记录 UTF-16 单元和 UTF-8 字节。
use std::os::windows::ffi::OsStrExt;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub struct TestRoot(PathBuf);
impl TestRoot {
    pub fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "au8-{:016x}",
            auriga_platform::random::generate_host_boot_id().expect("random root")
        ));
        fs::create_dir(&dir).expect("new isolated root");
        Self(dir)
    }

    pub fn sample(&self, units: usize, wide: bool) -> PathBuf {
        let mut root = self.0.join(format!("r{units}"));
        if wide {
            for _ in 0..4 {
                root.push("星".repeat(98));
            }
        }
        // 长临时目录或非 ASCII 用户名不参与补齐，报告实际命中长度。
        while lengths(&root).0 + 1 < units {
            let left = units - lengths(&root).0 - 1;
            root.push("p".repeat(if left > 110 { 108 } else { left }));
        }
        fs::create_dir_all(&root).expect("sample directory");
        root
    }
}
impl Drop for TestRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn lengths(path: &Path) -> (usize, usize) {
    (
        path.as_os_str().encode_wide().count(),
        path.to_str().expect("Unicode root").len(),
    )
}
