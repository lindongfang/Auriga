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
        let direct = assemble_default_node();
        println!(
            "{} | mode={:?} | plugins={}",
            node_identity(),
            args.gateway().web_mode,
            direct.registered_plugin_count()
        );
        return Ok(());
    }

    args.start().await
}
