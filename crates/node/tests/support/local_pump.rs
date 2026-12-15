//! 仅在独立本机端点上操作。所有读取均有期限，保留慢读端直至观察到停机结果。
use auriga_node::test_support::HeadlessHost;
use auriga_platform::ipc::{LocalOwnerStream, read_exact_with_timeout};
use auriga_protocol::{
    AccessScope, ClientFrame, ClientKind, CommandOutcome, CommandPayload, CommandResponse,
    DisconnectReason, EmptyCommandParams, HelloFrame, MAX_CONTROL_FRAME_BYTES, ServerFrame,
    codec::encode_frame_bytes,
};
use std::io;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(3);

pub fn hello() -> ClientFrame {
    ClientFrame::Hello {
        hello: HelloFrame::current(ClientKind::LocalAdminCli),
        device_assertion: None,
    }
}

pub fn status(id: &str) -> ClientFrame {
    ClientFrame::Command {
        request_id: id.into(),
        command: CommandPayload::HostStatus(EmptyCommandParams {}),
    }
}

pub fn send(stream: &mut LocalOwnerStream, frame: &ClientFrame) {
    send_bytes(stream, &encode_frame_bytes(frame).unwrap());
}

pub fn send_bytes(stream: &mut LocalOwnerStream, bytes: &[u8]) {
    stream
        .write_client_until(bytes, Instant::now() + WAIT, &AtomicBool::new(false))
        .unwrap();
}

pub fn receive(stream: &mut LocalOwnerStream) -> ServerFrame {
    receive_tail(stream, &[])
}

pub fn receive_tail(stream: &mut LocalOwnerStream, prefix: &[u8]) -> ServerFrame {
    let mut header = [0; 4];
    header[..prefix.len()].copy_from_slice(prefix);
    let stop = AtomicBool::new(false);
    read_exact_with_timeout(stream, &mut header[prefix.len()..], WAIT, &stop).unwrap();
    let len = u32::from_be_bytes(header) as usize;
    assert!((1..=MAX_CONTROL_FRAME_BYTES).contains(&len));
    let mut data = vec![0; len];
    read_exact_with_timeout(stream, &mut data, WAIT, &stop).unwrap();
    serde_json::from_slice(&data).unwrap()
}

pub fn connect(host: &HeadlessHost) -> LocalOwnerStream {
    let mut stream = LocalOwnerStream::connect(host.endpoint()).unwrap();
    send(&mut stream, &hello());
    assert!(
        matches!(receive(&mut stream),ServerFrame::Welcome{welcome} if welcome.granted_scope == AccessScope::LocalAdmin)
    );
    stream
}

pub fn assert_status(frame: &ServerFrame, id: &str) {
    assert!(
        matches!(frame,ServerFrame::CommandResult{request_id,outcome:CommandOutcome::Ok{response:CommandResponse::HostStatus(_)}} if request_id==id)
    );
}

pub fn assert_closed(stream: &mut LocalOwnerStream) {
    match stream.read_with_timeout(&mut [0], WAIT) {
        Ok(Some(0)) => {}
        Err(ref e)
            if matches!(
                e.kind(),
                io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset
            ) => {}
        _ => panic!("通道未关闭或仍有多余字节"),
    }
}

pub fn assert_goodbye(stream: &mut LocalOwnerStream) {
    assert_eq!(
        receive(stream),
        ServerFrame::Goodbye {
            reason: DisconnectReason::HostShutdown
        }
    );
    assert_closed(stream);
}

// 只订阅当前宿主的阶段计数，测试发送的合成帧和字节对照留在客户端。
use std::thread::ThreadId;
type Sample = (Instant, ThreadId, &'static str, usize, usize);

pub struct Trace {
    rx: tokio::sync::broadcast::Receiver<Sample>,
    pub events: Vec<Sample>,
}

impl Trace {
    pub fn new(host: &HeadlessHost) -> Self {
        Self {
            rx: host.connection_registry().observe_frames(),
            events: Vec::new(),
        }
    }

    pub async fn through(&mut self, done: impl Fn(Sample) -> bool) -> Sample {
        tokio::time::timeout(WAIT, async {
            loop {
                let event = self.rx.recv().await.expect("阶段证据缺失");
                self.events.push(event);
                if done(event) {
                    return event;
                }
            }
        })
        .await
        .unwrap_or_else(|_| {
            panic!(
                "缺少预期阶段，已观察 {} 条，最后一条 {:?}",
                self.events.len(),
                self.events.last()
            )
        })
    }

    pub fn drain(&mut self) {
        loop {
            match self.rx.try_recv() {
                Ok(event) => self.events.push(event),
                Err(tokio::sync::broadcast::error::TryRecvError::Empty) => return,
                Err(tokio::sync::broadcast::error::TryRecvError::Lagged(n)) => {
                    panic!("缺少 {n} 条阶段计数")
                }
                Err(tokio::sync::broadcast::error::TryRecvError::Closed) => {
                    panic!("观察通道提前关闭")
                }
            }
        }
    }
}

const OUT: usize = 256;
const IN: usize = 64;

pub struct Stalled {
    pub stream: LocalOwnerStream,
    pub trace: Trace,
    pub thread: ThreadId,
    queued: Vec<u8>,
    delayed: Vec<u8>,
}

fn rejection(id: String) -> Vec<u8> {
    encode_frame_bytes(&ServerFrame::CommandResult {
        request_id: id,
        outcome: CommandOutcome::Err {
            category: auriga_protocol::ContractErrorCategory::InvalidRequest,
            message: "requestId 不能为空".into(),
        },
    })
    .unwrap()
}

fn expect_bytes(stream: &mut LocalOwnerStream, expected: &[u8]) {
    let mut actual = vec![0; expected.len()];
    read_exact_with_timeout(stream, &mut actual, WAIT, &AtomicBool::new(false)).unwrap();
    assert!(
        actual == expected,
        "尾帧内容、顺序或偏移不匹配，首个差异 {:?}",
        actual.iter().zip(expected).position(|(a, b)| a != b)
    );
}

impl Stalled {
    pub async fn fill(host: &HeadlessHost) -> Self {
        let mut stream = connect(host);
        let mut trace = Trace::new(host);
        // 空白请求号由入口按序拒绝并回显，保证可生成接近帧上限的确定回复。
        let mut queued = Vec::new();
        let mut lead = 0;
        let (thread, offset) = loop {
            assert!(lead < 16, "管道仍可无阻塞写入，未形成部分写入对照");
            let id = " ".repeat(240 * 1024 + lead);
            lead += 1;
            send(&mut stream, &status(&id));
            queued.extend(rejection(id));
            let (_, thread, _, len, _) = trace
                .through(|(_, _, s, n, _)| s == "taken" && n > 240 * 1024)
                .await;
            let (_, _, kind, n, _) = trace
                .through(|(_, tid, s, n, _)| {
                    tid == thread && (s == "blocked" || s == "write" && n == len)
                })
                .await;
            if kind == "blocked" {
                if n != 0 {
                    break (thread, n);
                }
                // 有的平台恰好在两帧间写满。释放一个分块以确认当前帧有非零偏移。
                expect_bytes(&mut stream, &queued[..32768]);
                queued.drain(..32768);
                let (_, _, _, n, _) = trace
                    .through(|(_, tid, s, n, _)| tid == thread && s == "blocked" && n > 0)
                    .await;
                break (thread, n);
            }
        };

        let mut delayed = Vec::new();
        let mut requests = Vec::new();
        for i in 1..=OUT + 1 + IN + 1 {
            let id = " ".repeat(i);
            requests.extend(encode_frame_bytes(&status(&id)).unwrap());
            if i <= OUT {
                queued.extend(rejection(id));
            } else {
                delayed.extend(rejection(id));
            }
        }
        send_bytes(&mut stream, &requests);
        let mut full = false;
        let mut attempted = false;
        let mut delivered = 0;
        let target = OUT + 1 + IN + 1;
        tokio::time::timeout(WAIT,async{
            loop {
                let e=trace.rx.recv().await.unwrap();
                trace.events.push(e);
                let (_,tid,stage,a,b)=e;
                if stage=="dispatch"&&a==OUT&&b==0{attempted=true;}
                if tid!=thread{continue;}
                if stage=="input"{
                    delivered+=1;
                    full=a==0&&b==1;
                }
                if attempted&&full&&delivered==target&&stage=="blocked"&&a==offset&&b==OUT {break;}
            }
        }).await.unwrap_or_else(|_|panic!("未达到双向背压 input={delivered}/{target} pending={full} dispatch={attempted} offset={offset} last={:?}",trace.events.last()));
        assert_eq!(
            trace
                .events
                .iter()
                .filter(|(_, _, s, _, _)| *s == "dispatch")
                .count(),
            lead + OUT + 1
        );
        eprintln!(
            "HINTG-015 filled offset={offset} leading={lead} queued={OUT} blocked_send={attempted} incoming={} pending={full} frozen_bytes={}",
            delivered - OUT - 2,
            queued.len()
        );
        Self {
            stream,
            trace,
            thread,
            queued,
            delayed,
        }
    }

    pub fn resume(&mut self, closing: bool) {
        expect_bytes(&mut self.stream, &self.queued);
        if closing {
            assert_goodbye(&mut self.stream);
        } else {
            expect_bytes(&mut self.stream, &self.delayed);
            send(&mut self.stream, &status("again"));
            assert_status(&receive(&mut self.stream), "again");
        }
    }

    pub async fn closed(&mut self, goodbye: bool) -> Duration {
        let id = self.thread;
        let end = self
            .trace
            .through(|(_, tid, s, _, _)| tid == id && s == "closed")
            .await
            .0;
        let events = &self.trace.events;
        let start = events.iter().find(|e| e.2 == "shutdown").unwrap().0;
        let elapsed = end.duration_since(start);
        let slot = events
            .iter()
            .find(|e| e.2 == "slot" && e.3 == OUT && e.4 == 0);
        let sent = events
            .iter()
            .find(|e| e.2 == "goodbye" && e.3 == OUT && e.4 == 0);
        let writes = events
            .iter()
            .filter(|e| e.1 == id && e.2 == "write")
            .collect::<Vec<_>>();
        let last = writes.last().unwrap();
        // 持续背压及短暂恢复后再次阻塞的组也不能在截止后补写。
        assert!(last.0.saturating_duration_since(start) <= Duration::from_millis(500));
        if goodbye {
            assert!(slot.is_some());
            assert!(sent.is_some());
            assert_eq!(last.3, last.4);
        } else {
            assert!(slot.is_none() && sent.is_none());
            assert!(elapsed >= Duration::from_millis(500));
        }
        eprintln!(
            "HINTG-015 closed_us={} slot_us={:?} queued_us={:?} last_complete={} last_write_us={:?} goodbye={goodbye}",
            elapsed.as_micros(),
            slot.map(|e| e.0.duration_since(start).as_micros()),
            sent.map(|e| e.0.duration_since(start).as_micros()),
            last.3 == last.4,
            last.0.checked_duration_since(start).map(|d| d.as_micros())
        );
        elapsed
    }
}
