use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use auriga_platform::job::ManagedJob;
use auriga_plugin_spi::{
    EphemeralStreamEvent, ExtensionEvent, PLUGIN_SPI_VERSION, PluginError,
    direct::{DriverEvent, Finish, Sink},
    framing::{DEFAULT_MAX_FRAME_BYTES, LfFrameDecoder},
};
use serde::Deserialize;
use serde_json::{Value, json};

const HOST: &[u8] = include_bytes!("../host/auriga-pi-host.mjs");
// Win32 命令行长度有限。将内嵌模块作为定长前缀发送，绑定 Job 前不加载 SDK。
const BOOTSTRAP: &str = r#"
import {readSync} from 'node:fs';
const src = Buffer.alloc(Number(process.argv[1]));
for (let pos = 0; pos < src.length;) {
  const n = readSync(0, src, pos, src.length - pos);
  if (!n) process.exit(1);
  pos += n;
}
const host = await import('data:text/javascript;base64,' + src.toString('base64'));
await host.serve().catch(e => {console.error(String(e));process.exit(1)});
"#;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum WireEvent {
    Bound {
        native: String,
    },
    Text {
        text: String,
    },
    Thinking {
        text: String,
    },
    Tool {
        text: String,
    },
    Usage {
        input: u64,
        output: u64,
    },
    Interaction {
        request_id: String,
        kind: String,
        title: String,
        options: Vec<String>,
        detail: Value,
        expires_at: i64,
    },
    Dismiss {
        timed_out: bool,
        request_id: String,
    },
    External,
    Diverged {
        text: String,
    },
    Extension {
        name: String,
        detail: Value,
    },
    Finished {
        cancelled: bool,
        error: Option<String>,
    },
}

impl From<WireEvent> for DriverEvent {
    fn from(value: WireEvent) -> Self {
        match value {
            WireEvent::Bound { native } => Self::Bound(native),
            WireEvent::Text { text } => Self::Stream(EphemeralStreamEvent::TextDelta(text)),
            WireEvent::Thinking { text } => {
                Self::Stream(EphemeralStreamEvent::ReasoningDelta(text))
            }
            WireEvent::Tool { text } => Self::Stream(EphemeralStreamEvent::ToolOutputChunk(text)),
            WireEvent::Usage { input, output } => Self::Usage { input, output },
            WireEvent::Interaction {
                request_id,
                kind,
                title,
                options,
                detail,
                expires_at,
            } => Self::Interaction {
                request_id,
                kind,
                title,
                options,
                detail_json: detail.to_string(),
                expires_at: Some(expires_at),
            },
            WireEvent::Dismiss {
                request_id,
                timed_out,
            } => {
                if timed_out {
                    Self::TimedOut(request_id)
                } else {
                    Self::Dismiss(request_id)
                }
            }
            WireEvent::External => Self::ExternalUpdated,
            WireEvent::Diverged { text } => Self::Diverged(text),
            WireEvent::Extension { name, detail } => Self::Extension(ExtensionEvent {
                namespace: "pi".into(),
                summary: name.clone(),
                event_type: name,
                payload_json: detail.to_string(),
                display_hint: None,
            }),
            WireEvent::Finished { cancelled, error } => Self::Finished(if cancelled {
                Finish::Cancelled
            } else if let Some(error) = error {
                Finish::Failed(error)
            } else {
                Finish::Completed
            }),
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Frame {
    HistoryChunk {
        id: u64,
        offset: usize,
        chunk: String,
    },
    Answer {
        id: u64,
        result: Value,
    },
    Failure {
        id: u64,
        error: String,
    },
    Event {
        session: String,
        turn: String,
        event: WireEvent,
    },
}

type Response = Result<Value, PluginError>;

enum Packet {
    Chunk { offset: usize, chunk: String },
    End(Response),
}

// 调用方负责拼接与解码，避免在路由锁内解析大历史。分片不重置请求期限。
fn receive(command: &str, rx: mpsc::Receiver<Packet>) -> Response {
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut history = String::new();
    loop {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or_else(|| PluginError::Runtime(format!("Pi {command}: 请求超时")))?;
        let packet = rx
            .recv_timeout(remaining)
            .map_err(|e| PluginError::Runtime(format!("Pi {command}: {e}")))?;
        match packet {
            Packet::Chunk { offset, chunk } => {
                if command != "history" || offset != history.len() || chunk.is_empty() {
                    return Err(PluginError::InvalidFrame("Pi 历史分片错位".into()));
                }
                history.push_str(&chunk);
            }
            Packet::End(Ok(size)) if command == "history" => {
                if size.as_u64() != Some(history.len() as u64) {
                    return Err(PluginError::InvalidFrame("Pi 历史分片不完整".into()));
                }
                return serde_json::from_str(&history)
                    .map_err(|e| PluginError::InvalidFrame(e.to_string()));
            }
            Packet::End(result) => return result,
        }
    }
}

#[derive(Default)]
struct Routes {
    next_id: u64,
    requests: HashMap<u64, mpsc::Sender<Packet>>,
    turns: HashMap<String, (String, Sink)>,
    observers: HashMap<String, Sink>,
    ended: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Routes {
    fn deliver(&mut self, frame: Frame) -> Option<(Sink, DriverEvent)> {
        match frame {
            Frame::HistoryChunk { id, offset, chunk } => {
                let _ = self
                    .requests
                    .get(&id)?
                    .send(Packet::Chunk { offset, chunk });
            }
            Frame::Answer { id, result } => {
                let _ = self.requests.remove(&id)?.send(Packet::End(Ok(result)));
            }
            Frame::Failure { id, error } => {
                let _ = self
                    .requests
                    .remove(&id)?
                    .send(Packet::End(Err(PluginError::Runtime(error))));
            }
            Frame::Event {
                session,
                turn,
                event,
            } => {
                if matches!(event, WireEvent::External) {
                    return Some((self.observers.get(&session)?.clone(), event.into()));
                }
                let (active, sink) = self.turns.get(&session)?;
                if active != &turn {
                    return None;
                }
                let sink = sink.clone();
                if matches!(event, WireEvent::Finished { .. }) {
                    self.turns.remove(&session);
                }
                return Some((sink, event.into()));
            }
        }
        None
    }
}

type Dispatch = (Sink, DriverEvent);

fn consume(
    mut stdout: ChildStdout,
    routes: Arc<Mutex<Routes>>,
    events: mpsc::SyncSender<Dispatch>,
) {
    let mut decoder = LfFrameDecoder::new(DEFAULT_MAX_FRAME_BYTES);
    let mut bytes = [0; 8192];
    'read: while let Ok(n) = stdout.read(&mut bytes) {
        if n == 0 {
            break;
        }
        for result in decoder.push_bytes(&bytes[..n]) {
            let Ok(line) = result else {
                break 'read;
            };
            let Ok(frame) = serde_json::from_str(&line) else {
                break 'read;
            };
            let dispatch = lock(&routes).deliver(frame);
            if let Some(item) = dispatch
                && events.send(item).is_err()
            {
                break 'read;
            }
        }
    }
    let turns = {
        let mut state = lock(&routes);
        state.ended = true;
        state.requests.clear();
        state.observers.clear();
        std::mem::take(&mut state.turns)
    };
    for (_, sink) in turns.into_values() {
        let _ = events.send((
            sink,
            DriverEvent::Finished(Finish::Failed("Pi 宿主异常断开".into())),
        ));
    }
}

pub(super) struct Host {
    stdin: Mutex<ChildStdin>,
    child: Child,
    _job: ManagedJob,
    routes: Arc<Mutex<Routes>>,
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Host {
    fn launch() -> Result<Self, PluginError> {
        let io_error = |e| PluginError::Runtime(format!("Pi 宿主启动失败: {e}"));
        let mut child = Command::new("node")
            .creation_flags(0x08000000)
            .args([
                "--input-type=module",
                "-e",
                BOOTSTRAP,
                &HOST.len().to_string(),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(io_error)?;
        let job = ManagedJob::attach(&child).map_err(|e| {
            let _ = child.kill();
            let _ = child.wait();
            io_error(e)
        })?;
        let mut stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");
        stdin.write_all(HOST).map_err(io_error)?;
        let routes = Arc::new(Mutex::new(Routes::default()));
        let reader = routes.clone();
        let (events, outputs) = mpsc::sync_channel::<Dispatch>(128);
        thread::Builder::new()
            .name("pi-sinks".into())
            .spawn(move || {
                for (sink, event) in outputs {
                    sink(event);
                }
            })
            .map_err(io_error)?;
        thread::Builder::new()
            .name("pi-events".into())
            .spawn(move || consume(stdout, reader, events))
            .map_err(io_error)?;
        let host = Self {
            stdin: Mutex::new(stdin),
            child,
            _job: job,
            routes,
        };
        let hello = host.request("hello", json!({}))?;
        if hello["spiVersion"] != PLUGIN_SPI_VERSION || hello["runtime"] != "node-pi-sdk-host" {
            return Err(PluginError::Runtime("Pi 宿主 SPI 不兼容".into()));
        }
        Ok(host)
    }

    pub(super) fn request(&self, command: &str, mut params: Value) -> Response {
        let (tx, rx) = mpsc::channel();
        let id = {
            let mut routes = lock(&self.routes);
            if routes.ended {
                return Err(PluginError::Runtime("Pi 宿主已退出".into()));
            }
            routes.next_id += 1;
            let id = routes.next_id;
            routes.requests.insert(id, tx);
            id
        };
        params["id"] = json!(id);
        params["command"] = json!(command);
        let mut bytes = params.to_string().into_bytes();
        let result = if bytes.len() > DEFAULT_MAX_FRAME_BYTES {
            Err(PluginError::InvalidFrame("Pi 请求超过单帧上限".into()))
        } else {
            bytes.push(b'\n');
            lock(&self.stdin)
                .write_all(&bytes)
                .map_err(|e| PluginError::Runtime(e.to_string()))
        };
        let result = result.and_then(|()| receive(command, rx));
        if result.is_err() {
            lock(&self.routes).requests.remove(&id);
        }
        result
    }

    pub(super) fn observe(&self, id: &str, params: Value, sink: Sink) -> Result<(), PluginError> {
        self.request("observe", params)?;
        lock(&self.routes).observers.insert(id.into(), sink);
        Ok(())
    }

    pub(super) fn start(
        &self,
        id: &str,
        turn: String,
        params: Value,
        sink: Sink,
    ) -> Result<(), PluginError> {
        {
            let mut routes = lock(&self.routes);
            if routes.turns.contains_key(id) {
                return Err(PluginError::Runtime("Pi 会话仍在运行".into()));
            }
            routes.turns.insert(id.into(), (turn, sink.clone()));
        }
        if let Err(e) = self.request("start", params) {
            lock(&self.routes).turns.remove(id);
            return Err(e);
        }
        lock(&self.routes).observers.insert(id.into(), sink);
        Ok(())
    }

    pub(super) fn close(&self, id: &str) -> Result<(), PluginError> {
        self.request("close", json!({"session":id}))?;
        lock(&self.routes).observers.remove(id);
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Runtime(Mutex<Option<Arc<Host>>>);

impl std::fmt::Debug for Runtime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PiRuntime")
            .field("resident", &lock(&self.0).is_some())
            .finish()
    }
}

impl Runtime {
    pub(super) fn unobserve(&self, id: &str) -> Result<(), PluginError> {
        let host = lock(&self.0).clone();
        if let Some(host) = host
            && !lock(&host.routes).ended
        {
            host.request("unobserve", json!({"session":id}))?;
            lock(&host.routes).observers.remove(id);
        }
        Ok(())
    }

    pub(super) fn host(&self) -> Result<Arc<Host>, PluginError> {
        let mut hosted = lock(&self.0);
        if let Some(host) = hosted.as_ref()
            && !lock(&host.routes).ended
        {
            return Ok(host.clone());
        }
        *hosted = None;
        let host = Arc::new(Host::launch()?);
        *hosted = Some(host.clone());
        Ok(host)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_rejects_misaligned_and_truncated_responses() {
        for (offset, bytes) in [(1, 2), (0, 3)] {
            let (tx, rx) = mpsc::channel();
            tx.send(Packet::Chunk {
                offset,
                chunk: "[]".into(),
            })
            .unwrap();
            tx.send(Packet::End(Ok(json!(bytes)))).unwrap();
            assert!(matches!(
                receive("history", rx),
                Err(PluginError::InvalidFrame(_))
            ));
        }
    }
}
