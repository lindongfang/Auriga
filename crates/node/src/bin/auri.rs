//! auri 管理命令入口。命令分派、进程信号与日志只在二进制编译。
#[cfg(not(test))]
#[path = "../app/mod.rs"]
mod app;
#[cfg(not(test))]
#[path = "../domain/mod.rs"]
mod domain;
#[cfg(not(test))]
#[path = "../ingress/mod.rs"]
mod ingress;
#[cfg(not(test))]
#[path = "../internal.rs"]
mod internal;
#[cfg(not(test))]
#[cfg_attr(
    feature = "test-support",
    expect(dead_code, reason = "测试特性下内存控制库只由库的集成夹具使用")
)]
#[path = "../ports/mod.rs"]
mod ports;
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
    #[cfg(windows)]
    let Ok(_installation) = auriga_platform::installation::guard_current_image() else {
        eprintln!("auri: 安装维护尚未完成或无法确认安装状态。");
        return std::process::ExitCode::from(1);
    };
    cli::run_cli(std::env::args().skip(1))
}
