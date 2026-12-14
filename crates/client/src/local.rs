//! 本机有界长度帧。
use crate::Connected;
pub use auriga_platform::ipc::{LocalOwnerEndpoint, LocalOwnerStream};
use auriga_protocol::{
    ClientFrame, ClientKind, HelloFrame, MAX_CONTROL_FRAME_BYTES, ServerFrame,
    codec::encode_frame_bytes,
};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

/// # Errors
/// 非本机身份、超时或授权不符时关闭连接。
pub fn handshake(
    mut stream: LocalOwnerStream,
    kind: ClientKind,
    expected_node: Option<&str>,
    timeout: Duration,
) -> Result<Connected<LocalOwnerStream>, String> {
    let end = Instant::now().checked_add(timeout).ok_or("期限无效")?;
    if !kind.is_local_only() || timeout.is_zero() {
        return Err("本机握手参数无效".into());
    }
    write_until(
        &mut stream,
        &ClientFrame::Hello {
            hello: if kind == ClientKind::LocalWorkbench {
                HelloFrame {
                    features: vec![auriga_protocol::FEATURE_READ_ONLY_EXTENSIONS_V1.to_owned()],
                    ..HelloFrame::current(kind)
                }
            } else {
                HelloFrame::current(kind)
            },
            device_assertion: None,
        },
        end,
        &AtomicBool::new(false),
    )?;
    let Some(ServerFrame::Welcome { welcome }) = read_frame(
        |buf, t| {
            stream
                .read_with_timeout(buf, t)
                .map_err(|_| "本机通道读取失败")
        },
        end,
        end,
        &AtomicBool::new(false),
    )
    .map_err(|e| e.message().to_owned())?
    else {
        return Err("本机宿主未接受握手".into());
    };
    Connected::verify(stream, welcome, kind, expected_node)
}
/// # Errors
/// 取消、截断、超长、解析失败或半帧超时时须丢弃连接。
pub fn read_server_frame_poll(
    stream: &mut LocalOwnerStream,
    timeout: Duration,
    stop: &AtomicBool,
) -> Result<Option<ServerFrame>, String> {
    poll(stream, timeout, stop).map_err(|e| e.message().to_owned())
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ReadFailure {
    Closed(&'static str),
    Protocol(&'static str),
}

impl From<&'static str> for ReadFailure {
    fn from(reason: &'static str) -> Self {
        Self::Closed(reason)
    }
}

impl ReadFailure {
    fn message(&self) -> &'static str {
        match self {
            Self::Closed(reason) | Self::Protocol(reason) => reason,
        }
    }
}

pub(crate) fn poll(
    stream: &mut LocalOwnerStream,
    timeout: Duration,
    stop: &AtomicBool,
) -> Result<Option<ServerFrame>, ReadFailure> {
    let now = Instant::now();
    let idle = now.checked_add(timeout).ok_or("期限无效")?;
    read_frame(
        |buf, t| {
            stream
                .read_with_timeout(buf, t)
                .map_err(|_| "本机通道读取失败")
        },
        idle,
        idle.checked_add(Duration::from_secs(5)).ok_or("期限无效")?,
        stop,
    )
}

pub(crate) fn read_frame(
    mut read: impl FnMut(&mut [u8], Duration) -> Result<Option<usize>, &'static str>,
    idle: Instant,
    end: Instant,
    stop: &AtomicBool,
) -> Result<Option<ServerFrame>, ReadFailure> {
    let mut started = false;
    let mut fill = |mut bytes: &mut [u8]| -> Result<bool, ReadFailure> {
        while !bytes.is_empty() {
            if stop.load(Ordering::Acquire) {
                return Err("已取消".into());
            }
            let now = Instant::now();
            if now >= end {
                return Err("读取控制帧超时".into());
            }
            if !started && now >= idle {
                return Ok(false);
            }
            let limit = if started { end } else { idle };
            if let Some(n) = read(
                bytes,
                limit
                    .saturating_duration_since(now)
                    .min(Duration::from_millis(50)),
            )? {
                if n == 0 {
                    return Err("本机通道已关闭 (EOF)".into());
                }
                started = true;
                bytes = &mut bytes[n..];
            }
        }
        if Instant::now() >= end || stop.load(Ordering::Acquire) {
            return Err("控制帧超时或取消".into());
        }
        Ok(true)
    };
    let mut hdr = [0; 4];
    if !fill(&mut hdr)? {
        return Ok(None);
    }
    let len = u32::from_be_bytes(hdr) as usize;
    if !(1..=MAX_CONTROL_FRAME_BYTES).contains(&len) {
        return Err(ReadFailure::Protocol("非法服务端帧长度"));
    }
    let mut payload = vec![0; len];
    fill(&mut payload)?;
    serde_json::from_slice(&payload)
        .map(Some)
        .map_err(|_| ReadFailure::Protocol("非法服务端控制帧"))
}
/// # Errors
/// 帧编码或写入失败时须丢弃连接。
pub fn write_client_frame(
    stream: &mut LocalOwnerStream,
    frame: &ClientFrame,
) -> Result<(), String> {
    write_until(
        stream,
        frame,
        Instant::now() + Duration::from_secs(5),
        &AtomicBool::new(false),
    )
}
pub(crate) fn write_until(
    stream: &mut LocalOwnerStream,
    frame: &ClientFrame,
    end: Instant,
    stop: &AtomicBool,
) -> Result<(), String> {
    let bytes = encode_frame_bytes(frame).map_err(|_| "编码失败")?;
    stream
        .write_client_until(&bytes, end, stop)
        .map_err(|_| "控制帧写入失败或超时".into())
}
