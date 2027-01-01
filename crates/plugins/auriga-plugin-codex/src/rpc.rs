use std::io::BufReader;
use std::net::Shutdown;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Instant;

use auriga_platform::ipc::LocalStream;
use auriga_plugin_spi::PluginError;
use serde_json::{Value, json};

use crate::socket::{self, TIMEOUT};

pub type Result<T> = std::result::Result<T, PluginError>;

pub fn failed(error: impl std::fmt::Display) -> PluginError {
    PluginError::Runtime(format!("Codex: {error}"))
}

fn result(reply: Value) -> Result<Value> {
    if let Some(error) = reply.get("error") {
        let detail = error["message"].as_str().unwrap_or("unknown daemon error");
        return Err(
            if error["code"] == -32600
                && ["writer", "lock", "in use"]
                    .iter()
                    .any(|token| detail.contains(token))
            {
                failed(format!(
                    "{detail}。请确认终端连接共享 daemon，关闭独占写入的实例后重试。"
                ))
            } else {
                failed(detail)
            },
        );
    }
    reply
        .get("result")
        .cloned()
        .ok_or_else(|| failed("missing result"))
}

pub struct Writer(Mutex<LocalStream>);

impl Writer {
    pub fn send(&self, message: Value) -> Result<()> {
        socket::send(
            &mut *self.0.lock().unwrap(),
            1,
            message.to_string().as_bytes(),
        )
        .map_err(failed)
    }
}

pub struct Client {
    reader: BufReader<LocalStream>,
    writer: Arc<Writer>,
    next_id: u64,
    early: Vec<Value>,
}

impl Client {
    pub fn connect() -> Result<Self> {
        let (reader, stream) = socket::open().map_err(failed)?;
        let mut client = Self {
            reader,
            writer: Arc::new(Writer(Mutex::new(stream))),
            next_id: 0,
            early: Vec::new(),
        };
        let info = json!({
            "clientInfo": {"name":"auriga","title":"Auriga","version":env!("CARGO_PKG_VERSION")},
            "capabilities": {
                "experimentalApi": true,
                "requiredHumanApproval": true,
                "requestAttestation": false
            }
        });
        client.call("initialize", info)?;
        client.writer.send(json!({"method":"initialized"}))?;
        Ok(client)
    }

    pub fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.next_id += 1;
        let mut request = json!({"method":method,"id":self.next_id});
        if !params.is_null() {
            request["params"] = params;
        }
        self.writer.send(request)?;
        let deadline = Instant::now() + TIMEOUT;
        while Instant::now() < deadline {
            let message = socket::read(&mut self.reader, &self.writer.0).map_err(failed)?;
            if message.get("method").is_none() && message["id"] == self.next_id {
                return result(message);
            }
            if matches!(
                method,
                "turn/start" | "review/start" | "thread/compact/start"
            ) && message.get("method").is_some()
            {
                if self.early.len() >= 256 {
                    return Err(failed("turn/start acknowledgement delayed"));
                }
                self.early.push(message);
            }
        }
        Err(failed(format!("{method} timed out")))
    }

    pub fn await_compaction(&mut self, thread_id: &str) -> Result<Value> {
        let started =
            |msg: &Value| msg["method"] == "turn/started" && msg["params"]["threadId"] == thread_id;
        if let Some(msg) = self.early.iter().find(|msg| started(msg)) {
            return Ok(msg["params"].clone());
        }
        let deadline = Instant::now() + TIMEOUT;
        while Instant::now() < deadline && self.early.len() < 256 {
            let msg = socket::read(&mut self.reader, &self.writer.0).map_err(failed)?;
            if started(&msg) {
                return Ok(msg["params"].clone());
            }
            self.early.push(msg);
        }
        Err(failed("compact turn not confirmed"))
    }

    pub fn listen(
        mut self,
        mut receive: impl FnMut(Result<Value>, &Writer) + Send + 'static,
    ) -> Result<Control> {
        self.reader
            .get_ref()
            .set_read_timeout(None)
            .map_err(failed)?;
        let (ack, replies) = mpsc::sync_channel(1);
        let control = Control {
            writer: self.writer.clone(),
            next_id: self.next_id,
            replies,
        };
        thread::Builder::new()
            .name("codex-events".into())
            .spawn(move || {
                for msg in self.early {
                    receive(Ok(msg), &self.writer);
                }
                loop {
                    match socket::read(&mut self.reader, &self.writer.0) {
                        Ok(msg) if msg.get("method").is_some() => receive(Ok(msg), &self.writer),
                        Ok(msg) => {
                            if ack.try_send(msg).is_err() {
                                receive(Err(failed("unexpected daemon response")), &self.writer);
                                break;
                            }
                        }
                        Err(error) => {
                            receive(Err(failed(error)), &self.writer);
                            break;
                        }
                    }
                }
            })
            .map_err(failed)?;
        Ok(control)
    }
}

pub struct Control {
    writer: Arc<Writer>,
    next_id: u64,
    replies: mpsc::Receiver<Value>,
}

impl Control {
    pub fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.next_id += 1;
        self.writer
            .send(json!({"id":self.next_id,"method":method,"params":params}))?;
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let message = self
                .replies
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|_| failed(format!("{method} 未确认，请检查共享 daemon 状态")))?;
            if message["id"] == self.next_id {
                return result(message);
            }
        }
    }

    pub fn send(&self, message: Value) -> Result<()> {
        self.writer.send(message)
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        let _ = self.writer.0.lock().unwrap().shutdown(Shutdown::Both);
    }
}
