//! 本机有界长度帧。
use crate::Connected;
pub use auriga_platform::ipc::{LocalOwnerEndpoint, LocalOwnerStream};
use auriga_protocol::{
    ClientFrame, ClientKind, HelloFrame, MAX_CONTROL_FRAME_BYTES, ServerFrame,
    codec::encode_frame_bytes,
};
use std::{
    io::Write,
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
    write_client_frame(
        &mut stream,
        &ClientFrame::Hello {
            hello: HelloFrame::current(kind),
            device_assertion: None,
        },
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
    )?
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
) -> Result<Option<ServerFrame>, String> {
    let mut started = false;
    let mut fill = |mut bytes: &mut [u8]| -> Result<bool, String> {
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
        return Err("非法服务端帧长度".into());
    }
    let mut payload = vec![0; len];
    fill(&mut payload)?;
    serde_json::from_slice(&payload)
        .map(Some)
        .map_err(|_| "非法服务端控制帧".into())
}
/// # Errors
/// 帧编码或写入失败时须丢弃连接。
pub fn write_client_frame(
    stream: &mut LocalOwnerStream,
    frame: &ClientFrame,
) -> Result<(), String> {
    let bytes = encode_frame_bytes(frame).map_err(|err| format!("编码控制帧失败：{err}"))?;
    stream
        .write_all(&bytes)
        .map_err(|err| format!("发送控制帧失败：{err}"))?;
    stream
        .flush()
        .map_err(|err| format!("刷新控制流失败：{err}"))?;
    Ok(())
}
