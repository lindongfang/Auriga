#![forbid(unsafe_code)]

//! `auriga-node` 独立后台节点进程入口。

use auriga_node::gateway::{GatewayConfig, WebAssetMode};
use auriga_node::node_identity;
use auriga_node::session::SessionService;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|arg| arg == "--version") {
        println!("{}", node_identity());
        return;
    }

    let no_web = args.iter().any(|arg| arg == "--no-web");
    let config = GatewayConfig::for_mode(if no_web {
        WebAssetMode::Headless
    } else {
        WebAssetMode::EmbeddedOrDir
    });

    if args.iter().any(|arg| arg == "--health-check") {
        let service = SessionService::with_builtin_drivers();
        println!(
            "{} | mode={:?} | drivers={}",
            node_identity(),
            config.web_mode,
            service.registered_driver_count()
        );
        return;
    }

    println!(
        "{} 工程底座已就绪（阶段 1 运行时将在后续垂直切片接入，当前支持 --version / --health-check / --no-web）。",
        node_identity()
    );
}
