//! 本机 Owner 帧泵。对端凭据已由运行时交给 ingress。
use auriga_platform::ipc::LocalOwnerStream;
use auriga_protocol::codec::{FrameCodecError, encode_frame_bytes};
use auriga_protocol::{ClientFrame, MAX_CONTROL_FRAME_BYTES, ServerFrame};
use std::io::{self, Write};
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

const RETRY: Duration = Duration::from_millis(5);

struct PumpThread(thread::Thread);

impl Wake for PumpThread {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

pub(in crate::internal) fn pump_local_owner_stream(
    mut stream: LocalOwnerStream,
    in_tx: &mpsc::Sender<ClientFrame>,
    mut out_rx: mpsc::Receiver<ServerFrame>,
    shutdown_deadline: impl Fn() -> Option<Instant>,
    #[cfg(feature = "test-support")] sample_at: impl Fn(Instant, &'static str, usize, usize),
) {
    #[cfg(feature = "test-support")]
    let observe = |stage, a, b| sample_at(Instant::now(), stage, a, b);
    let waker = Waker::from(Arc::new(PumpThread(thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut input = Incoming::default();
    let mut output = None;
    loop {
        let deadline = shutdown_deadline();
        let wait = deadline.map_or(RETRY, |end| {
            #[cfg(feature = "test-support")]
            sample_at(end, "wait_until", 0, 0);
            end.saturating_duration_since(Instant::now()).min(RETRY)
        });
        if wait.is_zero() {
            return;
        }
        // 在尝试读和休眠前登记通知。早到的 unpark 保留一次唤醒，虚假唤醒只会重查状态。
        if output.is_none() {
            match out_rx.poll_recv(&mut cx) {
                Poll::Ready(Some(frame)) => {
                    let Ok(bytes) = encode_frame_bytes(&frame) else {
                        return;
                    };
                    #[cfg(feature = "test-support")]
                    observe("taken", bytes.len(), out_rx.len());
                    output = Some(Outgoing {
                        bytes,
                        written: 0,
                        goodbye: matches!(frame, ServerFrame::Goodbye { .. }),
                    });
                }
                Poll::Ready(None) => return,
                Poll::Pending => {}
            }
        }

        // 取消后仅排空出站。常态每轮只读一段，入站满也给出站机会。
        let read = deadline.is_none() && !in_tx.is_closed();
        let mut progressed = false;
        if read {
            #[cfg(windows)]
            let timeout = Duration::ZERO;
            #[cfg(unix)]
            let timeout = if output.is_none() {
                Duration::from_millis(20)
            } else {
                Duration::ZERO
            };
            #[cfg(feature = "test-support")]
            let retrying = input.pending.is_some();
            let Ok(step) = input.advance(&mut stream, in_tx, timeout) else {
                return;
            };
            #[cfg(feature = "test-support")]
            if step && !retrying {
                input.report_step(in_tx.capacity(), &observe);
            }
            progressed = step;
        }
        if let Some(frame) = output.as_mut() {
            // 编码和读取也消耗收尾时间。写前重新核对原截止点。
            let remaining = shutdown_deadline().map_or(wait, |end| {
                #[cfg(feature = "test-support")]
                sample_at(end, "write_until", 0, 0);
                end.saturating_duration_since(Instant::now()).min(wait)
            });
            if remaining.is_zero() {
                return;
            }
            let pause = if progressed {
                Duration::ZERO
            } else {
                remaining
            };
            let Ok(n) = stream.write_chunk(&frame.bytes[frame.written..], pause) else {
                return;
            };
            frame.written += n;
            #[cfg(feature = "test-support")]
            if n == 0 {
                observe("blocked", frame.written, out_rx.len());
            } else {
                observe("write", frame.written, frame.bytes.len());
            }
            if frame.written == frame.bytes.len() {
                if frame.goodbye {
                    return;
                }
                output = None;
            }
        } else if !progressed && (cfg!(windows) || !read || input.pending.is_some()) {
            #[cfg(feature = "test-support")]
            observe("park", 0, 0);
            thread::park_timeout(wait);
        }
    }
}

struct Outgoing {
    bytes: Vec<u8>,
    written: usize,
    goodbye: bool,
}

#[derive(Default)]
struct Incoming {
    header: [u8; 4],
    body: Vec<u8>,
    // 只计当前段。空 body 表示尚未收齐并校验长度。
    filled: usize,
    pending: Option<ClientFrame>,
}

impl Incoming {
    #[cfg(feature = "test-support")]
    fn report_step(&self, capacity: usize, observe: &impl Fn(&'static str, usize, usize)) {
        if self.body.is_empty() && self.filled == 0 {
            observe("input", capacity, usize::from(self.pending.is_some()));
        } else {
            observe(
                "segment",
                self.filled,
                if self.body.is_empty() {
                    4
                } else {
                    self.body.len()
                },
            );
        }
    }

    fn advance(
        &mut self,
        stream: &mut LocalOwnerStream,
        tx: &mpsc::Sender<ClientFrame>,
        timeout: Duration,
    ) -> io::Result<bool> {
        if let Some(frame) = self.pending.take() {
            return Ok(self.deliver(tx, frame));
        }
        let header = self.body.is_empty();
        let segment: &mut [u8] = if header {
            &mut self.header
        } else {
            &mut self.body
        };
        let Some(n) = stream.read_with_timeout(&mut segment[self.filled..], timeout)? else {
            return Ok(false);
        };
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.filled += n;
        if self.filled == segment.len() {
            self.filled = 0;
            if header {
                let len = u32::from_be_bytes(self.header) as usize;
                if !(1..=MAX_CONTROL_FRAME_BYTES).contains(&len) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                self.body = vec![0; len];
            } else {
                let frame = serde_json::from_slice(&std::mem::take(&mut self.body))
                    .map_err(|_| io::ErrorKind::InvalidData)?;
                self.deliver(tx, frame);
            }
        }
        Ok(true)
    }

    fn deliver(&mut self, tx: &mpsc::Sender<ClientFrame>, frame: ClientFrame) -> bool {
        if let Err(mpsc::error::TrySendError::Full(frame)) = tx.try_send(frame) {
            self.pending = Some(frame);
            return false;
        }
        true
    }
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

#[cfg(test)]
mod tests;
