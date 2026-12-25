//! 嵌入节点与命令行必须走同一个有序停机流程。
mod support;
use auriga_node::{Node, NodeConfig};
use auriga_protocol::{ClientFrame, ClientKind, HelloFrame, ServerFrame};
use std::time::Duration;
use support::TempTestDir;

fn start(root: &TempTestDir) -> Node {
    Node::start(NodeConfig::new(root.sub("data"), root.sub("logs")).expect("config"))
        .expect("start")
}

#[tokio::test]
async fn desk_017_cancel_wait_keeps_shutdown_owner() {
    let root = TempTestDir::new("cancel-shutdown");
    let node = start(&root);
    let (tx, mut rx) = node.open_in_process_channel();
    tx.send(ClientFrame::Hello {
        hello: HelloFrame::current(ClientKind::LocalWorkbench),
        device_assertion: None,
    })
    .await
    .expect("hello");
    assert!(matches!(rx.recv().await, Some(ServerFrame::Welcome { .. })));
    {
        let mut wait = std::pin::pin!(node.shutdown());
        std::future::poll_fn(|cx| {
            assert!(wait.as_mut().poll(cx).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
    }
    tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(frame) = rx.recv().await {
            assert!(matches!(frame, ServerFrame::Goodbye { .. }));
        }
        tx.closed().await;
    })
    .await
    .expect("old channel closed");
    let restarted = restart(&root).await;
    restarted.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn desk_017_admin_stop_releases_embedded_directory() {
    let root = TempTestDir::new("admin-shutdown");
    let node = start(&root);
    let data = root.sub("data");
    let result = tokio::task::spawn_blocking(move || {
        std::process::Command::new(env!("CARGO_BIN_EXE_auri"))
            .args(["stop", "--data-dir"])
            .arg(data)
            .output()
    })
    .await
    .expect("join")
    .expect("stop");
    assert!(result.status.success());
    let restarted = restart(&root).await;
    assert_eq!(node.node_id(), restarted.node_id());
    assert!(node.open_in_process_channel().0.is_closed());
    node.shutdown().await;
    restarted.shutdown().await;
}

async fn restart(root: &TempTestDir) -> Node {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(n) =
                Node::start(NodeConfig::new(root.sub("data"), root.sub("logs")).expect("config"))
            {
                break n;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("drained and unlocked")
}

#[tokio::test]
async fn desk_017_shutdown_with_full_reply_queue() {
    use auriga_protocol::{SubscriptionTarget, WatchTopic};
    let root = TempTestDir::new("backpressure");
    let node = start(&root);
    let (tx, mut rx) = node.open_in_process_channel();
    tx.send(ClientFrame::Hello {
        hello: HelloFrame::current(ClientKind::LocalWorkbench),
        device_assertion: None,
    })
    .await
    .expect("hello");
    assert!(matches!(rx.recv().await, Some(ServerFrame::Welcome { .. })));
    // 空 ID 必定产生拒绝帧。保留接收端但不读取，直到下一次回复阻塞。
    tokio::time::timeout(Duration::from_secs(5), async {
        for _ in 0..=rx.max_capacity() {
            tx.send(ClientFrame::Subscribe {
                subscription_id: String::new(),
                target: SubscriptionTarget::Watch {
                    topic: WatchTopic::SessionsSummary,
                },
            })
            .await
            .expect("subscribe");
            while tx.capacity() < tx.max_capacity() {
                tokio::task::yield_now().await;
            }
        }
    })
    .await
    .expect("requests consumed");
    assert_eq!(rx.len(), rx.max_capacity());
    node.shutdown().await;
    assert!(tx.is_closed(), "old ingress still accepts frames");
    restart(&root).await.shutdown().await;
}

#[tokio::test]
async fn hintg_015_full_embedded_queue_delivers_one_goodbye_when_reading_resumes() {
    use auriga_protocol::{
        ContractErrorCategory, DisconnectReason, SubscriptionTarget, WatchTopic,
    };
    let root = TempTestDir::new("hintg-embedded");
    let node = start(&root);
    let (tx, mut rx) = node.open_in_process_channel();
    tx.send(ClientFrame::Hello {
        hello: HelloFrame::current(ClientKind::LocalWorkbench),
        device_assertion: None,
    })
    .await
    .unwrap();
    assert!(matches!(rx.recv().await, Some(ServerFrame::Welcome { .. })));
    assert_eq!(rx.max_capacity(), 64);
    tokio::time::timeout(Duration::from_secs(5),async{
        for n in 1..=65 {
            tx.send(ClientFrame::Subscribe {subscription_id:" ".repeat(n),target:SubscriptionTarget::Watch{topic:WatchTopic::SessionsSummary}}).await.unwrap();
            while tx.capacity()!=tx.max_capacity(){tokio::task::yield_now().await;}
        }
        assert_eq!(rx.len(),64);
        // 第 65 件已被取走，尚未进入满队列。先启动关闭，再恢复接收。
        let mut closing=std::pin::pin!(node.shutdown());
        let closed=tokio::time::timeout(Duration::from_millis(100),&mut closing).await.is_ok();
        for n in 1..=64 {
            assert!(matches!(rx.recv().await, Some(ServerFrame::SubscriptionRejected{subscription_id,category:ContractErrorCategory::InvalidRequest,..}) if subscription_id==" ".repeat(n)));
        }
        let next=rx.recv().await;
        if !closed {closing.await;}
        assert_eq!(next,Some(ServerFrame::Goodbye{reason:DisconnectReason::HostShutdown}));
        assert_eq!(rx.recv().await,None);
        assert!(tx.is_closed());
    }).await.expect("恢复可写时未收齐有序尾帧与告别");
    restart(&root).await.shutdown().await;
}
