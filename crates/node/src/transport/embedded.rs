//! 嵌入端只取得未握手的协议通道。停机后拒绝创建连接。
use auriga_protocol::{ClientFrame, ServerFrame};
use tokio::sync::mpsc;

type Channel = (mpsc::Sender<ClientFrame>, mpsc::Receiver<ServerFrame>);

pub(in crate::internal) fn open(stopping: bool, connect: impl FnOnce() -> Channel) -> Channel {
    if stopping {
        let (tx, _) = mpsc::channel(1);
        let (_, rx) = mpsc::channel(1);
        return (tx, rx);
    }
    connect()
}
