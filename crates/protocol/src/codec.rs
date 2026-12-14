//! 纯同步长度前缀协议帧编解码器（共享通道统一帧线格式：`[4 字节大端长度][UTF-8 JSON]`）。
//!
//! 本模块在读入 4 字节大端长度头后、分配任何载荷缓冲区之前，先行强制校验单帧尺寸属于
//! `1..=MAX_CONTROL_FRAME_BYTES`（`262_144` 字节）范围，阻断恶意或损坏长度头诱导的大内存分配。

use std::fmt;
use std::io::{self, Read, Write};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::MAX_CONTROL_FRAME_BYTES;

/// 长度前缀帧编解码失败错误。
#[derive(Debug)]
pub enum FrameCodecError {
    /// 帧长度为 `0`（空帧不允许在控制通道传输）。
    EmptyFrame,
    /// 帧长度超过 [`MAX_CONTROL_FRAME_BYTES`] 硬上限（`262_144` 字节）。
    FrameTooLarge {
        /// 声明或序列化得到的帧字节数。
        size: usize,
        /// 允许的最大帧字节数。
        limit: usize,
    },
    /// 底层读写流 I/O 错误。
    Io(io::Error),
    /// JSON 序列化或反序列化失败。
    Json(serde_json::Error),
}

impl fmt::Display for FrameCodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyFrame => write!(f, "协议帧长度不得为 0"),
            Self::FrameTooLarge { size, limit } => {
                write!(f, "协议帧字节长度（{size}）超出硬上限（{limit}）")
            }
            Self::Io(err) => write!(f, "协议帧流读写失败：{err}"),
            Self::Json(err) => write!(f, "协议帧 JSON 编解码失败：{err}"),
        }
    }
}

impl std::error::Error for FrameCodecError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Json(err) => Some(err),
            Self::EmptyFrame | Self::FrameTooLarge { .. } => None,
        }
    }
}

const HEADER_BYTES: usize = size_of::<u32>();

/// 测量 JSON 片段，不分配载荷缓冲区。
/// # Errors
/// 无法序列化时报告编码错误。
pub fn encoded_payload_len<T: Serialize>(value: &T) -> Result<usize, FrameCodecError> {
    #[derive(Default)]
    struct Counter(usize);
    impl Write for Counter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0 = self
                .0
                .checked_add(buf.len())
                .ok_or_else(|| io::Error::other("长度溢出"))?;
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut bytes = Counter::default();
    serde_json::to_writer(&mut bytes, value).map_err(FrameCodecError::Json)?;
    Ok(bytes.0)
}

/// 含长度头的完整线长。允许测量待裁剪的超限候选，发送时仍由编码器强制限长。
/// # Errors
/// 不能编码或长度溢出。
pub fn encoded_frame_len<T: Serialize>(value: &T) -> Result<usize, FrameCodecError> {
    encoded_payload_len(value)?
        .checked_add(HEADER_BYTES)
        .ok_or(FrameCodecError::FrameTooLarge {
            size: usize::MAX,
            limit: MAX_CONTROL_FRAME_BYTES,
        })
}

/// 将任意协议帧序列化并封装为带 4 字节大端长度头的完整字节切片。
///
/// # Errors
///
/// - JSON 序列化失败时返回 [`FrameCodecError::Json`]；
/// - 序列化载荷为空或超出 [`MAX_CONTROL_FRAME_BYTES`] 时返回对应尺寸错误。
pub fn encode_frame_bytes<T: Serialize>(frame: &T) -> Result<Vec<u8>, FrameCodecError> {
    let payload = serde_json::to_vec(frame).map_err(FrameCodecError::Json)?;
    let len = payload.len();
    if len == 0 {
        return Err(FrameCodecError::EmptyFrame);
    }
    if len > MAX_CONTROL_FRAME_BYTES {
        return Err(FrameCodecError::FrameTooLarge {
            size: len,
            limit: MAX_CONTROL_FRAME_BYTES,
        });
    }
    let len_u32 = u32::try_from(len).map_err(|_| FrameCodecError::FrameTooLarge {
        size: len,
        limit: MAX_CONTROL_FRAME_BYTES,
    })?;

    let mut out = Vec::with_capacity(HEADER_BYTES + len);
    out.extend_from_slice(&len_u32.to_be_bytes());
    out.extend_from_slice(&payload);
    Ok(out)
}

/// 将协议帧按长度前缀格式写入同步写入流并刷新。
///
/// # Errors
///
/// 序列化、尺寸校验或底层写入失败时返回 [`FrameCodecError`]。
pub fn write_frame<W: Write, T: Serialize>(
    writer: &mut W,
    frame: &T,
) -> Result<(), FrameCodecError> {
    let bytes = encode_frame_bytes(frame)?;
    writer.write_all(&bytes).map_err(FrameCodecError::Io)?;
    writer.flush().map_err(FrameCodecError::Io)?;
    Ok(())
}

/// 从同步读取流解出一帧协议对象（先读 4 字节大端长度头，在分配任何载荷缓冲前执行硬上限校验）。
///
/// # Errors
///
/// - 若读入长度头为 `0`，立即返回 [`FrameCodecError::EmptyFrame`]；
/// - 若读入长度头大于 [`MAX_CONTROL_FRAME_BYTES`]，在分配堆内存前立即返回 [`FrameCodecError::FrameTooLarge`]；
/// - 底层读取或 JSON 反序列化失败时返回 [`FrameCodecError::Io`] / [`FrameCodecError::Json`]。
pub fn read_frame<R: Read, T: DeserializeOwned>(reader: &mut R) -> Result<T, FrameCodecError> {
    let mut len_buf = [0_u8; 4];
    reader
        .read_exact(&mut len_buf)
        .map_err(FrameCodecError::Io)?;
    let len = usize::try_from(u32::from_be_bytes(len_buf)).unwrap_or(usize::MAX);
    if len == 0 {
        return Err(FrameCodecError::EmptyFrame);
    }
    if len > MAX_CONTROL_FRAME_BYTES {
        return Err(FrameCodecError::FrameTooLarge {
            size: len,
            limit: MAX_CONTROL_FRAME_BYTES,
        });
    }

    let mut payload = vec![0_u8; len];
    reader
        .read_exact(&mut payload)
        .map_err(FrameCodecError::Io)?;
    serde_json::from_slice(&payload).map_err(FrameCodecError::Json)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;
    use crate::{
        ClientFrame, ClientKind, CommandPayload, DisconnectReason, EmptyCommandParams, HelloFrame,
        ServerFrame,
    };

    #[test]
    fn encodes_and_decodes_frames_up_to_exact_256_kib_limit() {
        let hello = ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::LocalWorkbench),
            device_assertion: None,
        };
        let mut wire = Vec::new();
        assert!(write_frame(&mut wire, &hello).is_ok());
        let decoded: Result<ClientFrame, _> = read_frame(&mut Cursor::new(&wire));
        assert_eq!(decoded.ok(), Some(hello));

        // 构造序列化后长度恰好等于 MAX_CONTROL_FRAME_BYTES (262144) 的合法指令帧。
        let probe = ClientFrame::Command {
            request_id: "max-fit".to_owned(),
            command: CommandPayload::SessionPrompt(crate::SessionPromptParams {
                session_id: "s1".to_owned(),
                text: String::new(),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }),
        };
        let base_len = serde_json::to_vec(&probe).map_or(0, |v| v.len());
        let padding_len = MAX_CONTROL_FRAME_BYTES - base_len;
        let max_frame = ClientFrame::Command {
            request_id: "max-fit".to_owned(),
            command: CommandPayload::SessionPrompt(crate::SessionPromptParams {
                session_id: "s1".to_owned(),
                text: "a".repeat(padding_len),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }),
        };
        let encoded = encode_frame_bytes(&max_frame);
        assert!(encoded.is_ok());
        if let Ok(buf) = encoded {
            assert_eq!(buf.len(), 4 + MAX_CONTROL_FRAME_BYTES);
            let roundtrip: Result<ClientFrame, _> = read_frame(&mut Cursor::new(&buf));
            assert_eq!(roundtrip.ok(), Some(max_frame));
        }

        // 发送侧超出 1 字节必须被拒绝。
        let over_frame = ClientFrame::Command {
            request_id: "max-fit".to_owned(),
            command: CommandPayload::SessionPrompt(crate::SessionPromptParams {
                session_id: "s1".to_owned(),
                text: "a".repeat(padding_len + 1),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }),
        };
        assert!(matches!(
            encode_frame_bytes(&over_frame),
            Err(FrameCodecError::FrameTooLarge { size, limit })
                if size == MAX_CONTROL_FRAME_BYTES + 1 && limit == MAX_CONTROL_FRAME_BYTES
        ));
    }

    #[test]
    fn rejects_zero_and_oversized_length_headers_before_allocating_or_reading_payload() {
        // 仅喂入 4 字节长度头且无任何后续载荷，必须在读载荷前即刻报错（绝不报 UnexpectedEof 或大分配）。
        let zero_header = 0_u32.to_be_bytes();
        let zero_res: Result<ServerFrame, _> = read_frame(&mut Cursor::new(zero_header));
        assert!(matches!(zero_res, Err(FrameCodecError::EmptyFrame)));

        let just_over = u32::try_from(MAX_CONTROL_FRAME_BYTES + 1)
            .unwrap_or(262_145)
            .to_be_bytes();
        let over_res: Result<ServerFrame, _> = read_frame(&mut Cursor::new(just_over));
        assert!(matches!(
            over_res,
            Err(FrameCodecError::FrameTooLarge {
                size: 262_145,
                limit: 262_144
            })
        ));

        let huge_header = u32::MAX.to_be_bytes();
        let huge_res: Result<ServerFrame, _> = read_frame(&mut Cursor::new(huge_header));
        assert!(matches!(
            huge_res,
            Err(FrameCodecError::FrameTooLarge { limit: 262_144, .. })
        ));

        // 确认 EmptyCommandParams 与 Goodbye 也可正常通过编解码器。
        let cmd = ClientFrame::Command {
            request_id: "r-status".to_owned(),
            command: CommandPayload::HostStatus(EmptyCommandParams {}),
        };
        let bytes = encode_frame_bytes(&cmd);
        assert!(bytes.is_ok());

        let bye = ServerFrame::Goodbye {
            reason: DisconnectReason::HostShutdown,
        };
        let bye_bytes = encode_frame_bytes(&bye);
        assert!(bye_bytes.is_ok());
    }
}
