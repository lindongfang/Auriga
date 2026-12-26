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
        if !notification.is_unknown_method() {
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
pub(super) const INVALID_ENVELOPES: &[&str] = &[
    r#"{"jsonrpc":null,"method":"future","params":{"threadId":"A"}}"#,
    r#"{"jsonrpc":2.0,"method":"future","params":{"threadId":"A"}}"#,
    r#"{"jsonrpc":{"2.0":null},"method":"future","params":{"threadId":"A"}}"#,
    r#"{"jsonrpc":null,"id":1,"result":{}}"#,
    r#"{"id":null,"method":"future","params":{"threadId":"A"}}"#,
    r#"{"method":"future","params":{"threadId":"A"},"error":null}"#,
    r#"{"method":"future","params":{"threadId":"A"},"result":null}"#,
    r#"{"method":"turn/started","result":null,"params":{"threadId":"A"}}"#,
    r#"{"id":7,"method":null,"result":{}}"#,
    r#"{"id":7,"result":{},"error":null}"#,
    r#"{"id":7,"result":null,"error":{"code":-32601,"message":"absent"}}"#,
    r#"{"id":7,"method":"future","params":{"threadId":"A"},"result":null}"#,
    r#"{"id":7,"method":"future","params":{"threadId":"A"},"error":null}"#,
    r#"{"id":7,"error":[-32601,"absent",null]}"#,
    r#"{"id":7,"error":null}"#,
    r#"{"id":7,"result":null}"#,
    r#"{"id":7,"result":null,"result":{}}"#,
    r#"{"id":7,"method":null,"error":{"code":-32601,"message":"absent"}}"#,
    r#"{"id":70,"method":"future","params":{"threadId":"A"},"result":{}}"#,
    r#"{"id":70,"method":"future","params":{"threadId":"A"},"error":{"code":-1,"message":"err"}}"#,
    r#"{"jsonrpc":"1.0","method":"future","params":{"threadId":"A"}}"#,
];

#[cfg(test)]
mod tests {
    use super::super::protocol::{CodexAppServerCodec, IncomingCodexMessage};
    use super::*;
    use crate::transport::router::WireEnvelopeCodec;

    fn notification() -> CodexServerNotification {
        CodexServerNotification::Unknown {
            method: "hidden-method".into(),
            thread_id: None,
        }
    }

    #[test]
    fn ndc_012_known_method_without_parameters_never_copies_the_frame() {
        let before = frame_counts();
        let (tx, mut rx) = mpsc::channel(1);
        let sender = SingleNotifications::WithUnknownFrames(tx);
        for method in [
            "turn/started",
            "turn/completed",
            "item/started",
            "item/completed",
            "item/agentMessage/delta",
            "item/plan/delta",
            "item/reasoning/textDelta",
            "item/reasoning/summaryTextDelta",
            "item/commandExecution/outputDelta",
            "item/fileChange/outputDelta",
            "item/fileChange/patchUpdated",
            "turn/diff/updated",
            "turn/plan/updated",
            "thread/tokenUsage/updated",
            "thread/reverted",
            "serverRequest/resolved",
            "error",
        ] {
            for suffix in ["", r#","params":null"#] {
                let escaped = method.replace('e', r"\u0065");
                let wire = format!(r#"{{"method":"{escaped}"{suffix}}}"#);
                let IncomingCodexMessage::Notification {
                    method: name,
                    params,
                } = CodexAppServerCodec::parse_line(wire.as_bytes()).unwrap()
                else {
                    panic!("expected notification")
                };
                let n = CodexServerNotification::parse(&name, params.as_deref()).unwrap();
                sender.deliver(n, wire.as_bytes());
                let received = rx.try_recv().unwrap();
                assert!(matches!(
                    received.notification(),
                    CodexServerNotification::Unknown { method: m, thread_id: None } if m == method
                ));
                assert!(received.unknown_frame().is_none());
                assert_eq!(frame_counts(), before);
            }
        }
    }

    #[test]
    fn ndc_012_position_array_cannot_be_a_notification_envelope() {
        let before = frame_counts();
        for raw in [
            r#"[null,null,"future",{"threadId":"A"},null,null]"#,
            r#"  ["2.0",null,"future",null,null,null] "#,
            r#""future""#,
            "23",
            "null",
        ] {
            assert!(matches!(
                CodexAppServerCodec::parse_line(raw.as_bytes()),
                Err(crate::DriverError::InvalidPayload { .. })
            ));
            assert_eq!(frame_counts(), before);
        }
    }

    #[test]
    fn ndc_012_present_fields_cannot_disappear_during_classification() {
        let before = frame_counts();
        for (i, raw) in INVALID_ENVELOPES.iter().enumerate() {
            assert!(
                matches!(
                    CodexAppServerCodec::parse_line(raw.as_bytes()),
                    Err(crate::DriverError::InvalidPayload { .. })
                ),
                "invalid envelope case {i}"
            );
            assert_eq!(frame_counts(), before);
        }
    }

    #[test]
    fn ndc_010_decoded_version_preserves_legal_payloads() {
        for header in ["", r#""jsonrpc":"2.0","#, r#""jsonrpc":"2\u002e0","#] {
            let parse = |body: &str| {
                let wire = format!(r#"{{{header}"ext":null,{body}}}"#);
                CodexAppServerCodec::parse_line(wire.as_bytes()).unwrap()
            };
            assert!(matches!(
                parse(r#""method":"future","params":null"#),
                IncomingCodexMessage::Notification { params: None, .. }
            ));
            assert!(matches!(
                parse(r#""method":"future","params":["A"]"#),
                IncomingCodexMessage::Notification { params: Some(p), .. } if p.get() == r#"["A"]"#
            ));
            assert!(matches!(
                parse(r#""id":7,"result":{"ext":null}"#),
                IncomingCodexMessage::Response { result, .. } if result.get() == r#"{"ext":null}"#
            ));
            assert!(matches!(
                parse(r#""id":7,"error":{"code":-32601,"message":"unsupported","data":null}"#),
                IncomingCodexMessage::ErrorResponse { error, .. } if error.code == -32601
            ));
            assert!(matches!(
                parse(r#""id":7,"method":"future","params":null"#),
                IncomingCodexMessage::ServerRequest { params: None, .. }
            ));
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
