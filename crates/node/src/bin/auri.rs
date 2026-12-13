//! auri 管理命令入口。
fn main() -> std::process::ExitCode {
    auriga_node::run_cli(std::env::args().skip(1))
}
