use std::io::{self, Read};
use std::path::Path;
use std::time::{Duration, Instant};

use auriga_contract::codec::{read_frame, write_frame};
use auriga_contract::{
    ClientFrame, ClientKind, CommandOutcome, CommandPayload, CommandResponse, ServerFrame,
    WelcomeFrame,
};
use auriga_platform::ipc::{LocalOwnerEndpoint, LocalOwnerStream};

pub mod blob_io;
pub mod blob_protocol;
pub mod peer;

pub type ProbeResult<T> = Result<T, Box<dyn std::error::Error>>;

pub const START_BUDGET: Duration = Duration::from_secs(1);
const RPC_BUDGET: Duration = Duration::from_secs(5);

pub struct DeadlineReader<'a> {
    pub stream: &'a mut LocalOwnerStream,
    pub deadline: Instant,
}

impl Read for DeadlineReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.stream
            .read_with_timeout(buf, remaining)?
            .ok_or_else(|| io::ErrorKind::TimedOut.into())
    }
}

pub fn send_hello(stream: &mut LocalOwnerStream) -> ProbeResult<()> {
    write_frame(
        stream,
        &ClientFrame::Hello {
            hello: auriga_contract::HelloFrame::current(ClientKind::LocalWorkbench),
            device_assertion: None,
        },
    )?;
    Ok(())
}

pub fn hello(stream: &mut LocalOwnerStream, deadline: Instant) -> ProbeResult<WelcomeFrame> {
    send_hello(stream)?;
    match read_frame(&mut DeadlineReader { stream, deadline })? {
        ServerFrame::Welcome { welcome } => Ok(welcome),
        _ => Err("the first server frame was not Welcome".into()),
    }
}

pub fn command(
    stream: &mut LocalOwnerStream,
    command: CommandPayload,
) -> ProbeResult<CommandResponse> {
    static REQUEST_SEQUENCE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let sequence = REQUEST_SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let request_id = format!("s1-{}-{sequence}", std::process::id());
    write_frame(
        stream,
        &ClientFrame::Command {
            request_id: request_id.clone(),
            command,
        },
    )?;
    let mut reader = DeadlineReader {
        stream,
        deadline: Instant::now() + RPC_BUDGET,
    };
    loop {
        match read_frame(&mut reader)? {
            ServerFrame::CommandResult {
                request_id: id,
                outcome,
            } if id == request_id => {
                return match outcome {
                    CommandOutcome::Ok { response } => Ok(response),
                    CommandOutcome::Err { category, .. } => {
                        Err(format!("daemon command: {category:?}").into())
                    }
                };
            }
            ServerFrame::Goodbye { reason } => {
                return Err(format!("daemon disconnected: {reason:?}").into());
            }
            _ => {}
        }
    }
}

pub fn connect(data: &Path) -> ProbeResult<LocalOwnerStream> {
    Ok(LocalOwnerStream::connect(
        &LocalOwnerEndpoint::for_data_dir(data)?,
    )?)
}

pub fn ms(elapsed: Duration) -> f64 {
    elapsed.as_secs_f64() * 1_000.0
}
