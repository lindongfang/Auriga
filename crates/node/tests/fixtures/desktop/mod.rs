//! NPKG-007/010 外置程序。仅指定名称、原生参数与独占目录说明同时匹配时启用。
//! 读写路径限程序旁的预定义文件。只记录本测试生成的标识和固定枚举。
mod wire;

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, BufRead as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Driver {
    Agy,
    Codex,
}

impl Driver {
    fn tag(self) -> &'static str {
        match self {
            Self::Agy => "agy",
            Self::Codex => "codex",
        }
    }
    fn native_args(self) -> &'static [&'static str] {
        match self {
            Self::Agy => &["acp"],
            Self::Codex => &["app-server", "--stdio"],
        }
    }
}

fn matches_marker(path: &Path, value: &str) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() == value.len() as u64)
        && fs::read_to_string(path).is_ok_and(|text| text == value)
}

fn guide(driver: Driver, args: &[String]) -> Option<(PathBuf, String)> {
    if args != driver.native_args() {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    if exe.file_stem()?.to_str()? != format!("npkg-{}", driver.tag()) {
        return None;
    }
    let file = fs::canonicalize(&exe).ok()?;
    let dir = file.parent()?;
    let nonce = dir.parent()?.file_name()?.to_str()?.strip_prefix("npkg-")?;
    if file.file_name() != exe.file_name()
        || dir.file_name()? != driver.tag()
        || nonce.len() != 32
        || !nonce.bytes().all(|c| c.is_ascii_hexdigit())
        || !matches_marker(
            &dir.join("driver.txt"),
            &format!("v1 {} {nonce}", driver.tag()),
        )
    {
        return None;
    }
    Some((dir.to_owned(), nonce.to_owned()))
}

pub(super) fn run_if_selected(tag: &str, args: &[String]) -> bool {
    let driver = match tag {
        "agy" => Driver::Agy,
        "codex" => Driver::Codex,
        _ => return false,
    };
    let Some((dir, nonce)) = guide(driver, args) else {
        return false;
    };
    let mut state = State::new(driver, dir, nonce);
    if let Err(reason) = state.run() {
        state.record(&json!({"event":"failed","reason":reason}));
        std::process::exit(1);
    }
    true
}

type Result<T> = std::result::Result<T, &'static str>;

struct State {
    driver: Driver,
    dir: PathBuf,
    nonce: String,
    events: File,
    initialized: bool,
    notified: bool,
    counter: u32,
    sessions: BTreeSet<String>,
    active: BTreeMap<String, LiveRequest>,
}

struct LiveRequest {
    label: &'static str,
    turn: String,
    request: Value,
    started: Instant,
    steps: usize,
    approved: bool,
}

impl State {
    fn new(driver: Driver, dir: PathBuf, nonce: String) -> Self {
        let pid = std::process::id();
        #[cfg(windows)]
        let created =
            auriga_platform::process::test_current_process_creation().expect("creation FILETIME");
        #[cfg(unix)]
        let created = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let events = File::create_new(dir.join(format!("events-{pid}-{created}.jsonl")))
            .expect("fresh events");
        let mut state = Self {
            driver,
            dir,
            nonce,
            events,
            initialized: false,
            notified: false,
            counter: 0,
            active: BTreeMap::new(),
            sessions: BTreeSet::new(),
        };
        let clean = std::env::vars_os().all(|(key, _)| {
            let key = key.to_string_lossy().to_ascii_uppercase();
            !key.starts_with("AURIGA_MOCK_")
                && !key.starts_with("AURIGA_HOST_TEST_MOCK_")
                && key != "AURIGA_LOCAL_IPC_ENDPOINT"
        });
        state.record(
            &json!({"event":"launch","driver":driver.tag(),"args":driver.native_args(),
            "pid":pid,"created":created.to_string(),"noTestOverrides":clean}),
        );
        state
    }

    fn record(&mut self, value: &Value) {
        writeln!(self.events, "{value}").expect("event");
        self.events.flush().expect("flush event");
    }

    fn emit(&self, mut value: Value) -> Result<()> {
        if self.driver == Driver::Agy {
            value["jsonrpc"] = json!("2.0");
        }
        let mut out = io::stdout().lock();
        writeln!(out, "{value}")
            .and_then(|()| out.flush())
            .map_err(|_| "stream")
    }

    fn run(&mut self) -> Result<()> {
        let (send, read) = mpsc::sync_channel(8);
        std::thread::spawn(move || {
            for line in io::stdin().lock().lines() {
                if send.send(line).is_err() {
                    return;
                }
            }
        });
        loop {
            let delay = if self.active.is_empty() {
                Duration::from_secs(300)
            } else {
                Duration::from_millis(50)
            };
            match read.recv_timeout(delay) {
                Ok(line) => {
                    let msg: Value =
                        serde_json::from_str(&line.map_err(|_| "read")?).map_err(|_| "json")?;
                    self.handle(&msg)?;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) if self.active.is_empty() => {
                    return Ok(());
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err("unfinished"),
                Err(mpsc::RecvTimeoutError::Timeout) if self.active.is_empty() => {
                    return Err("idle-timeout");
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            self.progress()?;
        }
    }

    fn progress(&mut self) -> Result<()> {
        for native in self.active.keys().cloned().collect::<Vec<_>>() {
            let turn = &self.active[&native];
            if turn.started.elapsed() >= Duration::from_secs(240) {
                return Err("release-timeout");
            }
            let stages: &[&str] = if turn.label == "codex-b" {
                &["closed", "reopened", "sibling-cancelled"]
            } else {
                &["closed", "reopened"]
            };
            let stage = stages.get(turn.steps).copied().unwrap_or("finish");
            let path = self.dir.join(format!("{}-{stage}", turn.label));
            if matches_marker(&path, &self.nonce) {
                if stage == "finish" {
                    if !turn.approved {
                        return Err("approval-required");
                    }
                    self.complete(&native, false)?;
                } else {
                    self.delta(&native, stage)?;
                    self.active.get_mut(&native).expect("live").steps += 1;
                }
            }
        }
        Ok(())
    }

    fn delta(&mut self, native: &str, stage: &str) -> Result<()> {
        let turn = &self.active[native];
        let text = format!("{}-{stage} ", turn.label);
        match self.driver {
            Driver::Agy=>self.emit(json!({"method":"session/update","params":{"sessionId":native,
                "update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}}}))?,
            Driver::Codex=>self.emit(json!({"method":"item/agentMessage/delta","params":{"threadId":native,
                "turnId":turn.turn,"itemId":format!("item-{}",turn.turn),"delta":text}}))?,
        }
        self.record(&json!({"event":"delta","stage":stage,"label":turn.label,"native":native,"turn":turn.turn}));
        Ok(())
    }

    fn complete(&mut self, native: &str, cancel: bool) -> Result<()> {
        let turn = self.active.remove(native).ok_or("no-live-turn")?;
        match self.driver {
            Driver::Agy => {
                let stop = if cancel { "cancelled" } else { "end_turn" };
                self.emit(json!({"id":turn.request,"result":{"stopReason":stop}}))?;
            }
            Driver::Codex => {
                let status = if cancel { "interrupted" } else { "completed" };
                self.emit(json!({"method":"turn/completed","params":{"threadId":native,"turn":{"id":turn.turn,"status":status}}}))?;
            }
        }
        self.record(&json!({"event":"terminal","label":turn.label,"native":native,"turn":turn.turn,"cancel":cancel}));
        Ok(())
    }
}
