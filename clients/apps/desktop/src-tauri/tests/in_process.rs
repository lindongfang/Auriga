//! 显式备选通道与普通节点共用准入。
#![cfg(feature = "in-process")]
#[path = "../../../../../crates/node/tests/support/mod.rs"]
mod support;
use auriga_client::Client;
use auriga_desktop::open_in_process_channel;
use auriga_node::{Node, NodeConfig};
use auriga_protocol::{
    AccessScope, ClientFrame, ClientKind, CommandOutcome, CommandPayload, EmptyCommandParams,
    HelloFrame, ServerFrame,
};
use std::time::Duration;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn desk_018_explicit_channel_requires_own_hello_and_owner_scope() {
    let temp = support::TempTestDir::new("desk018");
    let node = Node::start(NodeConfig::new(temp.sub("data"), temp.sub("logs")).expect("config"))
        .expect("node");
    let mut bad_version = HelloFrame::current(ClientKind::LocalWorkbench);
    bad_version.protocol_version += 1;
    for frame in [
        ClientFrame::Command {
            request_id: "premature".into(),
            command: CommandPayload::HostStatus(EmptyCommandParams {}),
        },
        ClientFrame::Hello {
            hello: bad_version,
            device_assertion: None,
        },
        ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::LocalAdminCli),
            device_assertion: None,
        },
    ] {
        let (tx, mut rx) = open_in_process_channel(&node);
        tx.send(frame).await.expect("input");
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(5), rx.recv())
                .await
                .expect("bounded"),
            Some(ServerFrame::Goodbye { .. }) | None
        ));
    }
    assert!(
        Client::connect_in_process(open_in_process_channel(&node), "different-node")
            .await
            .is_err()
    );
    let mut client = Client::connect_in_process(open_in_process_channel(&node), node.node_id())
        .await
        .expect("authorized");
    assert_eq!(
        client.welcome().expect("welcome").granted_scope,
        AccessScope::LocalOwner
    );
    client
        .command(
            "status".into(),
            CommandPayload::HostStatus(EmptyCommandParams {}),
        )
        .await
        .expect("send");
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(5), client.next())
            .await
            .expect("bounded")
            .expect("status"),
        ServerFrame::CommandResult {
            outcome: CommandOutcome::Ok { .. },
            ..
        }
    ));
    drop(client);
    node.shutdown().await;
}
