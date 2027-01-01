#![forbid(unsafe_code)]

//! `auriga-node` 独立后台节点进程入口。

use auriga_node::bootstrap::assemble_default_node;
use auriga_node::gateway::{GatewayConfig, WebAssetMode};
use auriga_node::node_identity;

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
        let app = assemble_default_node("boot-health-check");
        println!(
            "{} | mode={:?} | plugins={}",
            node_identity(),
            config.web_mode,
            app.direct.registered_plugin_count()
        );
        return;
    }

    println!(
        "{} 工程底座已就绪（阶段 1 运行时将在后续垂直切片接入，当前支持 --version / --health-check / --no-web）。",
        node_identity()
    );
}
