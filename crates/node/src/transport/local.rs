//! 本机 Owner 帧泵。对端凭据已由运行时交给 ingress。
use auriga_platform::ipc::LocalOwnerStream;
use auriga_protocol::codec::{FrameCodecError, encode_frame_bytes};
use auriga_protocol::{ClientFrame, MAX_CONTROL_FRAME_BYTES, ServerFrame};
use std::io::{Read, Write};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
pub(in crate::internal) fn pump_local_owner_stream(
    mut stream: LocalOwnerStream,
    in_tx: &mpsc::Sender<ClientFrame>,
    mut out_rx: mpsc::Receiver<ServerFrame>,
    cancel: &CancellationToken,
) {
    let mut cancel_deadline: Option<Instant> = None;
    loop {
        let mut channel_disconnected = false;
        let mut goodbye_sent = false;
        loop {
            match out_rx.try_recv() {
                Ok(frame) => {
                    let is_goodbye = matches!(frame, ServerFrame::Goodbye { .. });
                    if write_contract_frame(&mut stream, &frame).is_err() {
                        return;
                    }
                    if is_goodbye {
                        goodbye_sent = true;
                        break;
                    }
                }
                Err(mpsc::error::TryRecvError::Empty) => break,
                Err(mpsc::error::TryRecvError::Disconnected) => {
                    channel_disconnected = true;
                    break;
                }
            }
        }
        if goodbye_sent || channel_disconnected {
            break;
        }
        if cancel.is_cancelled() {
            let deadline =
                cancel_deadline.get_or_insert_with(|| Instant::now() + Duration::from_millis(500));
            if Instant::now() >= *deadline {
                break;
            }
        }
        match read_client_frame_poll(&mut stream, Duration::from_millis(20)) {
            Ok(Some(client_frame)) => {
                if in_tx.blocking_send(client_frame).is_err() {
                    break;
                }
            }
            Ok(None) => {}
            Err(PollReadOutcome::Eof | PollReadOutcome::ProtocolError) => break,
        }
    }
}

enum PollReadOutcome {
    Eof,
    ProtocolError,
}

fn read_client_frame_poll(
    stream: &mut LocalOwnerStream,
    timeout: Duration,
) -> Result<Option<ClientFrame>, PollReadOutcome> {
    let mut first = [0u8; 1];
    match stream.read_with_timeout(&mut first, timeout) {
        Ok(Some(0)) => return Err(PollReadOutcome::Eof),
        Ok(Some(_)) => {}
        Ok(None) => return Ok(None),
        Err(_) => return Err(PollReadOutcome::ProtocolError),
    }

    let mut hdr = [0u8; 4];
    hdr[0] = first[0];
    if stream.read_exact(&mut hdr[1..]).is_err() {
        return Err(PollReadOutcome::ProtocolError);
    }
    let len = usize::try_from(u32::from_be_bytes(hdr)).unwrap_or(usize::MAX);
    // 分配载荷缓冲前严格按契约硬上限检查（防恶意长度头 OOM）。
    if len == 0 || len > MAX_CONTROL_FRAME_BYTES {
        return Err(PollReadOutcome::ProtocolError);
    }
    let mut payload = vec![0u8; len];
    if stream.read_exact(&mut payload).is_err() {
        return Err(PollReadOutcome::ProtocolError);
    }
    serde_json::from_slice::<ClientFrame>(&payload)
        .map(Some)
        .map_err(|_| PollReadOutcome::ProtocolError)
}

pub(in crate::internal) fn write_contract_frame<T: serde::Serialize>(
    stream: &mut LocalOwnerStream,
    frame: &T,
) -> Result<(), FrameCodecError> {
    let bytes = encode_frame_bytes(frame)?;
    stream.write_all(&bytes).map_err(FrameCodecError::Io)?;
    stream.flush().map_err(FrameCodecError::Io)?;
    Ok(())
}
