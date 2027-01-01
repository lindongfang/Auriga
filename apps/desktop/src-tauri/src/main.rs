#![forbid(unsafe_code)]

//! Auriga 桌面壳最小可执行入口骨架。

use auriga_desktop::desktop_shell_identity;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--version") {
        println!("{}", desktop_shell_identity());
        return;
    }
    println!(
        "{} 工程底座已就绪（阶段 1 切片接入 Tauri 2 运行时）。",
        desktop_shell_identity()
    );
}
