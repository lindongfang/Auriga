//! 通过未握手的节点通道协商只读扩展命令。
use auriga_node::test_support::HeadlessHost;
use auriga_protocol::{
    ClientFrame, ClientKind, CommandOutcome, CommandPayload, CommandResponse, ExtensionCommand,
    ExtensionKind as K, ExtensionOp as Op, ExtensionStatus, FEATURE_READ_ONLY_EXTENSIONS_V1,
    HelloFrame, ServerFrame,
};
use std::{
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};
use tokio::sync::mpsc::{Receiver, Sender};

pub(super) fn query_id(name: &str) -> String {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    let seq = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("{name}-query-{seq}")
}

#[test]
#[should_panic(expected = "DREG duplicate ordinary status key")]
fn dreg_005_detects_reset_ordinary_query_sequence() {
    remember_query("reset-check", "status-1");
    remember_query("reset-check", "status-1");
}

type Queries = std::collections::BTreeSet<(String, String)>;

fn remember_query(node: &str, id: &str) {
    // 此夹具的普通查询全部属于 local:owner。节点重启不清除已发号。
    static SEEN: std::sync::Mutex<Queries> = std::sync::Mutex::new(Queries::new());
    let fresh = SEEN.lock().unwrap().insert((node.into(), id.into()));
    assert!(fresh, "DREG duplicate ordinary status key");
}

pub(super) struct Owner {
    node: String,
    pub(super) tx: Sender<ClientFrame>,
    pub(super) rx: Receiver<ServerFrame>,
}
impl Owner {
    pub(super) async fn handshake(
        node_id: &str,
        (tx, mut rx): (Sender<ClientFrame>, Receiver<ServerFrame>),
        kind: ClientKind,
        feature: bool,
    ) -> Self {
        let mut hello = HelloFrame::current(kind);
        if feature {
            hello.features.push(FEATURE_READ_ONLY_EXTENSIONS_V1.into());
        }
        tx.send(ClientFrame::Hello {
            hello,
            device_assertion: None,
        })
        .await
        .unwrap();
        let Some(ServerFrame::Welcome { welcome }) =
            tokio::time::timeout(Duration::from_secs(12), rx.recv())
                .await
                .unwrap()
        else {
            panic!("welcome")
        };
        assert_eq!(
            welcome
                .accepted_features
                .iter()
                .any(|f| f == FEATURE_READ_ONLY_EXTENSIONS_V1),
            feature
        );
        assert_eq!(
            welcome.granted_scope,
            auriga_protocol::AccessScope::LocalOwner
        );
        assert!(welcome.node_id.eq(&node_id), "unexpected node identity");
        Self {
            node: node_id.into(),
            tx,
            rx,
        }
    }
    pub(super) async fn send(&mut self, id: &str, command: CommandPayload) -> CommandOutcome {
        self.tx
            .send(ClientFrame::Command {
                request_id: id.into(),
                command,
            })
            .await
            .unwrap();
        let Some(ServerFrame::CommandResult {
            request_id,
            outcome,
        }) = tokio::time::timeout(Duration::from_secs(12), self.rx.recv())
            .await
            .unwrap()
        else {
            panic!("response")
        };
        assert_eq!(request_id, id);
        outcome
    }
    pub(super) fn op(&self, name: &str, operation: Op, kind: Option<K>) -> CommandPayload {
        CommandPayload::ReadOnlyExtension(ExtensionCommand {
            extension_id: name.into(),
            operation,
            kind,
            node_id: self.node.clone(),
        })
    }
    pub(super) async fn change(
        &mut self,
        key: &str,
        name: &str,
        op: Op,
        kind: Option<K>,
    ) -> ExtensionStatus {
        let command = self.op(name, op, kind);
        let result = self.send(key, command).await;
        let CommandOutcome::Ok {
            response: CommandResponse::ReadOnlyExtension(status),
        } = result
        else {
            panic!("extension command failed {key}")
        };
        status
    }
    pub(super) async fn status(&mut self, name: &str) -> ExtensionStatus {
        let key = query_id("status");
        let reply = self.change(&key, name, Op::Status, None).await;
        remember_query(&self.node, &key);
        reply
    }
    pub(super) async fn wait(&mut self, name: &str, count: u32) {
        tokio::time::timeout(Duration::from_secs(12), async {
            loop {
                let s = self.status(name).await;
                assert_eq!(s.enqueue_errors, 0);
                assert!(s.received <= count, "unexpected delivery");
                if s.received == count && s.pending == 0 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap();
    }
}

pub(super) async fn owner(host: &HeadlessHost, feature: bool) -> Owner {
    Owner::handshake(
        host.node_id(),
        host.open_in_process_channel(),
        ClientKind::LocalWorkbench,
        feature,
    )
    .await
}
