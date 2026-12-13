//! 桌面附着与原生窗口边界。
pub mod desktop;

pub use auriga_client::logging;
pub use auriga_client::{blob_ingress, keyvault as keyvault_adapter};
pub mod blob_read;
mod paths;
pub use paths::DesktopPaths;
fn validate_blob_id(id: &str) -> Result<(), &'static str> {
    auriga_protocol::sideband::is_valid_blob_id(id)
        .then_some(())
        .ok_or("invalid blob id")
}

/// 显式进程内备选。调用方负责发送首帧，默认附着入口不走此分支。
#[cfg(feature = "in-process")]
#[must_use]
pub fn open_in_process_channel(
    node: &auriga_node::Node,
) -> (
    tokio::sync::mpsc::Sender<auriga_protocol::ClientFrame>,
    tokio::sync::mpsc::Receiver<auriga_protocol::ServerFrame>,
) {
    node.open_in_process_channel()
}
