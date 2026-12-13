//! 独立目录中的嵌入示例。仅使用 SDK 和协议，不接入内部测试夹具。
use auriga_client::{
    Client,
    protocol::{
        AccessScope, ClientFrame, ClientKind, CommandOutcome, CommandPayload, CommandResponse,
        HelloFrame, HostListDirectoriesParams, ServerFrame,
    },
};
use auriga_node::{Node, NodeConfig};
use std::time::Duration;

#[tokio::main]
async fn main() {
    let root = std::env::temp_dir().join(format!(
        "auriga-embed-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("embedded node")
            .as_nanos()
    ));
    std::fs::create_dir(&root).expect("embedded node");
    let config = || NodeConfig::new(root.join("data"), root.join("logs")).expect("embedded node");
    let node = Node::start(config()).expect("embedded node");
    assert!(Node::start(config()).is_err());
    let query = || {
        CommandPayload::HostListDirectories(HostListDirectoriesParams {
            path: Some(root.display().to_string()),
        })
    };
    let mut wrong_version = HelloFrame::current(ClientKind::LocalWorkbench);
    wrong_version.protocol_version += 1;
    for frame in [
        ClientFrame::Command {
            request_id: "early".into(),
            command: query(),
        },
        ClientFrame::Hello {
            hello: wrong_version,
            device_assertion: None,
        },
        ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::RemoteSessionClient),
            device_assertion: None,
        },
    ] {
        let (tx, mut rx) = node.open_in_process_channel();
        tx.send(frame).await.expect("embedded node");
        let denied = tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .expect("embedded node");
        assert!(matches!(denied, Some(ServerFrame::Goodbye { .. }) | None));
    }
    let mut client = Client::connect_in_process(node.open_in_process_channel(), node.node_id())
        .await
        .expect("embedded node");
    assert_eq!(
        client.welcome().expect("embedded node").granted_scope,
        AccessScope::LocalOwner
    );
    client
        .command("workspace".into(), query())
        .await
        .expect("embedded node");
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(5), client.next())
            .await
            .expect("embedded node")
            .expect("embedded node"),
        ServerFrame::CommandResult {
            outcome: CommandOutcome::Ok {
                response: CommandResponse::HostListDirectories(_)
            },
            ..
        }
    ));
    drop(client);
    let identity = node.node_id().to_owned();
    node.shutdown().await;
    let restarted = Node::start(config()).expect("embedded node");
    assert_eq!(identity, restarted.node_id());
    restarted.shutdown().await;
    std::fs::remove_dir_all(root).expect("embedded node");
}
