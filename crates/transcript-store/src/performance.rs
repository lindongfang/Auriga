//! 手动隔离压测专用计数。仅记录批次计数、对象标识和长度，默认构建不含测点。
use std::sync::Mutex;

#[derive(Default)]
struct Sample {
    writes: Vec<(String, u64)>,
    decoded: usize,
    batches: usize,
    commits: usize,
    opened: usize,
    rolled_back: usize,
    confirmed: usize,
    maintenance: usize,
    receipts: [usize; 2],
    trace: Vec<Batch>,
    since: Option<std::time::Instant>,
}

static SAMPLE: Mutex<Option<Sample>> = Mutex::new(None);

/// 开始独立测试区间；进程内只运行一个样本。
pub fn begin() {
    *SAMPLE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Sample {
        since: Some(std::time::Instant::now()),
        ..Sample::default()
    });
}

pub(crate) fn written(id: &str, bytes: u64) {
    with_sample(|s| s.writes.push((id.to_owned(), bytes)));
}

pub(crate) fn decoded(bytes: usize) {
    with_sample(|s| s.decoded += bytes);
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

pub(crate) fn batch_started() {
    with_sample(|s| s.batches += 1);
}

pub(crate) fn batch_committed() {
    with_sample(|s| s.commits += 1);
}

/// 非空增量批次与实际提交成功的增量事务，不含维护或缺口登记事务。
#[must_use]
pub fn batch_counts() -> (usize, usize) {
    SAMPLE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .map_or((0, 0), |s| (s.batches, s.commits))
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Batch {
    pub cause: &'static str,
    pub events: usize,
    pub first_us: u128,
    pub flush_us: u128,
    pub done_us: u128,
}

fn with_sample(f: impl FnOnce(&mut Sample)) {
    if let Some(s) = SAMPLE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_mut()
    {
        f(s);
    }
}

pub(crate) fn batch_opened() {
    with_sample(|s| s.opened += 1);
}
pub(crate) fn batch_rolled_back() {
    with_sample(|s| s.rolled_back += 1);
}
pub(crate) fn confirmed() {
    with_sample(|s| s.confirmed += 1);
}
pub(crate) fn maintenance_commit() {
    with_sample(|s| s.maintenance += 1);
}

pub(crate) fn record_batch(
    cause: &'static str,
    events: usize,
    first: std::time::Instant,
    flush: std::time::Instant,
) {
    with_sample(|s| {
        if let Some(start) = s.since {
            s.trace.push(Batch {
                cause,
                events,
                first_us: first.saturating_duration_since(start).as_micros(),
                flush_us: flush.saturating_duration_since(start).as_micros(),
                done_us: start.elapsed().as_micros(),
            });
        }
    });
}

/// 仅用于隔离进程，记录增量事务开启、提交、回滚、原文复验与缺口事务提交。
#[must_use]
pub fn transactions() -> [usize; 5] {
    let mut out = [0; 5];
    with_sample(|s| {
        out = [
            s.opened,
            s.commits,
            s.rolled_back,
            s.confirmed,
            s.maintenance,
        ];
    });
    out
}

/// 当前采样区间内已结束的非空批次，时间相对 begin。
#[must_use]
pub fn batch_trace() -> Vec<Batch> {
    let mut out = Vec::new();
    with_sample(|s| out.clone_from(&s.trace));
    out
}

pub(crate) fn receipt(ok: bool) {
    with_sample(|s| s.receipts[usize::from(!ok)] += 1);
}

/// 事务结束后实际确认成功与失败的写入回执数。
#[must_use]
pub fn receipt_counts() -> [usize; 2] {
    let mut counts = [0; 2];
    with_sample(|s| counts = s.receipts);
    counts
}
