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

pub(super) struct Owner {
    node: String,
    pub(super) tx: Sender<ClientFrame>,
    pub(super) rx: Receiver<ServerFrame>,
    pub(super) seq: u32,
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
            seq: 0,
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
        self.seq += 1;
        self.change(&format!("status-{}", self.seq), name, Op::Status, None)
            .await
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
    static BLOCK: AtomicU32 = AtomicU32::new(1);
    let mut o = Owner::handshake(
        host.node_id(),
        host.open_in_process_channel(),
        ClientKind::LocalWorkbench,
        feature,
    )
    .await;
    o.seq = BLOCK.fetch_add(1, Ordering::Relaxed) * 100_000;
    o
}
