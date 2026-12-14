//! 按调用方指定的字节上限与保留规则轮转文件，不安装日志订阅器。
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Rotation {
    /// 文件存放目录。
    pub dir: PathBuf,
    /// 文件名前缀。
    pub file_name: String,
    /// 单文件最大字节上限，写前超过即触发轮转。
    pub max_file_bytes: u64,
    /// 历史归档最长保留天数。
    pub retention_days: u32,
    /// 归档文件保留数量上限。
    pub max_rotated_files: usize,
}

pub struct RotatingFile {
    config: Rotation,
    current_file: Option<File>,
    current_bytes: u64,
    rotation_seq: u64,
    closed: bool,
}
impl RotatingFile {
    #[must_use]
    pub fn new(config: Rotation) -> Self {
        Self {
            config,
            current_file: None,
            current_bytes: 0,
            rotation_seq: 0,
            closed: false,
        }
    }

    /// # Errors
    /// 打开、写入或刷新失败时返回文件系统错误。关闭后忽略迟到写入。
    pub fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.closed {
            return Ok(());
        }
        self.ensure_open()?;
        let count = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        self.rotate_if_needed(count);
        let file = self.ensure_open()?;
        file.write_all(bytes)?;
        file.flush()?;
        self.current_bytes = self.current_bytes.saturating_add(count);
        Ok(())
    }

    /// # Errors
    /// 返回活动文件刷新错误。
    pub fn flush(&mut self) -> io::Result<()> {
        self.current_file.as_mut().map_or(Ok(()), Write::flush)
    }

    pub fn close(&mut self) {
        self.closed = true;
        let _ = self.flush();
        self.current_file.take();
    }
    fn active_path(&self) -> PathBuf {
        self.config.dir.join(&self.config.file_name)
    }

    fn ensure_open(&mut self) -> io::Result<&mut File> {
        if self.current_file.is_none() {
            fs::create_dir_all(&self.config.dir)?;
            let path = self.active_path();
            let file = OpenOptions::new().create(true).append(true).open(&path)?;
            self.current_bytes = file.metadata().map_or(0, |m| m.len());
            self.current_file = Some(file);
        }
        self.current_file
            .as_mut()
            .ok_or_else(|| io::Error::other("文件未打开"))
    }

    fn rotate_if_needed(&mut self, incoming_bytes: u64) {
        let limit = self.config.max_file_bytes.max(1);
        if self.current_bytes > 0 && self.current_bytes.saturating_add(incoming_bytes) > limit {
            self.current_file.take();
            self.rotation_seq = self.rotation_seq.wrapping_add(1);
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let rotated = self.config.dir.join(format!(
                "{}.{ts}.{}",
                self.config.file_name, self.rotation_seq
            ));
            let active = self.active_path();
            if active.exists() {
                let _ = fs::rename(&active, rotated);
            }
            self.current_bytes = 0;
            self.purge_expired_archives();
        }
    }

    pub fn purge_expired_archives(&self) {
        let Ok(entries) = fs::read_dir(&self.config.dir) else {
            return;
        };
        let prefix = format!("{}.", self.config.file_name);
        let cutoff = SystemTime::now()
            .checked_sub(Duration::from_secs(
                u64::from(self.config.retention_days) * 86_400,
            ))
            .unwrap_or(UNIX_EPOCH);

        let mut archives: Vec<(SystemTime, PathBuf)> = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            let Some((stamp, seq)) = name_str
                .strip_prefix(&prefix)
                .and_then(|s| s.split_once('.'))
            else {
                continue;
            };
            if ![stamp, seq].iter().all(|v| {
                !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()) && v.parse::<u64>().is_ok()
            }) || !entry.file_type().is_ok_and(|kind| kind.is_file())
            {
                continue;
            }
            let modified = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::now());
            if modified < cutoff {
                let _ = fs::remove_file(entry.path());
            } else {
                archives.push((modified, entry.path()));
            }
        }
        if archives.len() > self.config.max_rotated_files {
            archives.sort_by_key(|(ts, _)| *ts);
            let drop_count = archives.len() - self.config.max_rotated_files;
            for (_, path) in archives.into_iter().take(drop_count) {
                let _ = fs::remove_file(path);
            }
        }
    }
}
