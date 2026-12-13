//! auri 管理命令入口。命令分派、进程信号与日志只在二进制编译。
#[cfg(not(test))]
#[path = "../internal.rs"]
mod internal;
#[cfg(test)]
pub use auriga_node::test_support::*;
#[cfg(not(test))]
pub use internal::*;
#[cfg(not(test))]
#[path = "../management.rs"]
mod management;
#[cfg(not(test))]
pub use management::*;
#[path = "../cli.rs"]
mod cli;
fn main() -> std::process::ExitCode {
    cli::run_cli(std::env::args().skip(1))
}
