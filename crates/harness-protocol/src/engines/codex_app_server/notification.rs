//! 已通过分帧和协议检查的未知通知。仅显式选择的接收者持有原始帧。

use super::protocol::CodexServerNotification;
use tokio::sync::mpsc;

pub(super) struct UnknownFrame {
    bytes: Box<[u8]>,
    #[cfg(test)]
    counts: std::sync::Arc<FrameCounts>,
}

impl UnknownFrame {
    pub(super) fn capture(notification: &CodexServerNotification, frame: &[u8]) -> Option<Self> {
        if !matches!(notification, CodexServerNotification::Unknown { .. }) {
            return None;
        }
        Some(Self {
            bytes: frame.into(),
            #[cfg(test)]
            counts: FRAME_COUNTS.with(|counts| {
                counts
                    .copied
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                std::sync::Arc::clone(counts)
            }),
        })
    }

    pub(super) fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// 单路显式接收结果。原始字节可能包含敏感信息，不可自动转发或写入诊断。
pub struct CodexReceivedNotification {
    notification: CodexServerNotification,
    unknown_frame: Option<UnknownFrame>,
}

impl CodexReceivedNotification {
    /// 与旧单路入口相同的解析结果。
    #[must_use]
    pub fn notification(&self) -> &CodexServerNotification {
        &self.notification
    }

    /// 仅未知通知提供原始帧，不含 LF 或 CRLF 分隔符，借用期与本次结果相同。
    #[must_use]
    pub fn unknown_frame(&self) -> Option<&[u8]> {
        self.unknown_frame.as_ref().map(UnknownFrame::bytes)
    }
}

impl std::fmt::Debug for CodexReceivedNotification {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CodexReceivedNotification")
            .finish_non_exhaustive()
    }
}

pub(super) enum SingleNotifications {
    Native(mpsc::Sender<CodexServerNotification>),
    WithUnknownFrames(mpsc::Sender<CodexReceivedNotification>),
}

impl SingleNotifications {
    pub(super) fn deliver(&self, notification: CodexServerNotification, frame: &[u8]) {
        // 每条连接只选一种有界通道。接收端已关闭时仍允许原观察器继续工作。
        match self {
            Self::Native(tx) => {
                let _ = tx.blocking_send(notification);
            }
            Self::WithUnknownFrames(tx) if !tx.is_closed() => {
                let unknown_frame = UnknownFrame::capture(&notification, frame);
                let _ = tx.blocking_send(CodexReceivedNotification {
                    notification,
                    unknown_frame,
                });
            }
            Self::WithUnknownFrames(_) => {}
        }
    }
}

#[cfg(test)]
#[derive(Default)]
struct FrameCounts {
    copied: std::sync::atomic::AtomicUsize,
    released: std::sync::atomic::AtomicUsize,
}

#[cfg(test)]
std::thread_local! { static FRAME_COUNTS: std::sync::Arc<FrameCounts> = std::sync::Arc::default(); }

#[cfg(test)]
pub(crate) fn frame_counts() -> (usize, usize) {
    use std::sync::atomic::Ordering::SeqCst;
    FRAME_COUNTS.with(|counts| (counts.copied.load(SeqCst), counts.released.load(SeqCst)))
}

#[cfg(test)]
impl Drop for UnknownFrame {
    fn drop(&mut self) {
        self.counts
            .released
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notification() -> CodexServerNotification {
        CodexServerNotification::Unknown {
            method: "hidden-method".into(),
            thread_id: None,
        }
    }

    #[test]
    fn ndc_013_single_copy_and_release_including_closed_receiver() {
        let bytes = b"hidden-body";
        let (copies, releases) = frame_counts();
        let (tx, mut rx) = mpsc::channel(1);
        SingleNotifications::Native(tx).deliver(notification(), bytes);
        assert!(rx.try_recv().is_ok());
        assert_eq!(frame_counts(), (copies, releases));
        let (tx, mut rx) = mpsc::channel(1);
        let sender = SingleNotifications::WithUnknownFrames(tx);
        sender.deliver(notification(), bytes);
        let item = rx.try_recv().unwrap();
        let debug = format!("{item:?} {item:#?}");
        assert!(!debug.contains("hidden"));
        assert_eq!(item.unknown_frame(), Some(bytes.as_slice()));
        assert_eq!(frame_counts(), (copies + 1, releases));
        sender.deliver(notification(), bytes);
        drop(rx);
        sender.deliver(notification(), bytes);
        assert_eq!(frame_counts(), (copies + 2, releases + 1));
        drop(item);
        assert_eq!(frame_counts(), (copies + 2, releases + 2));
    }
}
