//! 手动隔离压测专用计数。仅记录对象标识和长度，默认构建不含测点。
use std::sync::Mutex;

#[derive(Default)]
struct Sample {
    writes: Vec<(String, u64)>,
    decoded: usize,
}

static SAMPLE: Mutex<Option<Sample>> = Mutex::new(None);

/// 开始独立测试区间；进程内只运行一个样本。
pub fn begin() {
    *SAMPLE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Sample::default());
}

pub(crate) fn written(id: &str, bytes: u64) {
    if let Some(s) = SAMPLE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_mut()
    {
        s.writes.push((id.to_owned(), bytes));
    }
}

pub(crate) fn decoded(bytes: usize) {
    if let Some(s) = SAMPLE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_mut()
    {
        s.decoded += bytes;
    }
}

/// 各次物理对象写入长度和区间累计解压字节。
#[must_use]
pub fn finish() -> (Vec<(String, u64)>, usize) {
    let s = SAMPLE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take()
        .unwrap_or_default();
    (s.writes, s.decoded)
}
