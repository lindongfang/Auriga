#![forbid(unsafe_code)]

//! `auriga-node` 独立后台节点进程入口。

use auriga_node::bootstrap::{Options, assemble_default_node};
use auriga_node::node_identity;
use clap::Parser;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = Options::parse();
    if args.version {
        println!("{}", node_identity());
        return Ok(());
    }
    if args.health_check {
        let app = assemble_default_node("boot-health-check");
        println!(
            "{} | mode={:?} | plugins={}",
            node_identity(),
            args.gateway().web_mode,
            app.direct.registered_plugin_count()
        );
        return Ok(());
    }

    args.start().await
}
