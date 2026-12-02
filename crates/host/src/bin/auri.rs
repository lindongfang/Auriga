//! `auri` —— Auriga 命令行控制与无头宿主入口。

use std::{env, process::ExitCode};

use auriga_host::{CLI_NAME, DEFAULT_CONFIG_FILE, format_cli_version};

/// CLI 解析后的动作意图。
#[derive(Clone, Debug, Eq, PartialEq)]
enum CliAction {
    /// 输出版本信息。
    PrintVersion,
    /// 输出帮助文档。
    PrintHelp,
    /// 缺少参数。
    MissingCommand,
    /// 已规划但尚未从 `v2` 分支迁入实现的子命令。
    UnimplementedSubcommand(String),
    /// 不属于管理与应急命令组的未知命令（CLI 不提供会话交互）。
    UnknownCommand(String),
    /// 未知选项。
    UnknownFlag(String),
}

/// 解析命令行参数列表（跳过 argv[0]）。
fn parse_args<I, S>(args: I) -> CliAction
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let collected: Vec<String> = args.into_iter().map(|s| s.as_ref().to_owned()).collect();
    let Some(first) = collected.first() else {
        return CliAction::MissingCommand;
    };

    match first.as_str() {
        "-V" | "--version" | "version" => CliAction::PrintVersion,
        "-h" | "--help" | "help" => CliAction::PrintHelp,
        "daemon" | "status" | "stop" | "device" | "remote" | "backup" | "doctor" => {
            CliAction::UnimplementedSubcommand(first.clone())
        }
        other if other.starts_with('-') => CliAction::UnknownFlag(other.to_owned()),
        other => CliAction::UnknownCommand(other.to_owned()),
    }
}

fn help_text() -> String {
    format!(
        "{version}\n\
         Auriga — 面向个人使用的跨平台单节点 Harness 控制面（桌面工作台 + 本机 Owner 通道 + 免配证书纯协议远程网关）\n\n\
         用法:\n  \
           {CLI_NAME} [选项] <命令>\n\n\
         规划命令组（仅限管理与应急，随里程碑落地；会话交互请使用桌面工作台或已配对远程客户端）:\n  \
           daemon    启动无头守护宿主（默认读取 {DEFAULT_CONFIG_FILE}）\n  \
           status    通过本机 Owner 通道查询运行中宿主状态（兼容桌面宿主与无头宿主）\n  \
           stop      请求运行中宿主按确定性顺序收敛子进程组与双轨存储后退出\n  \
           device    本机配对发起、配对 SPKI 指纹审批（含客户端与推送中继）、受信设备查看与应急撤销\n  \
           remote    远程网关开启、关闭与状态查看（支撑无图形界面服务器部署）\n  \
           backup    宿主核心控制面（control.db）一致性备份及隔离恢复校验\n  \
           doctor    本机环境与宿主运行状态诊断\n\n\
         选项:\n  \
           -h, --help       显示帮助信息\n  \
           -V, --version    显示版本信息",
        version = format_cli_version(),
    )
}

fn main() -> ExitCode {
    match parse_args(env::args().skip(1)) {
        CliAction::PrintVersion => {
            println!("{}", format_cli_version());
            ExitCode::SUCCESS
        }
        CliAction::PrintHelp => {
            println!("{}", help_text());
            ExitCode::SUCCESS
        }
        CliAction::MissingCommand => {
            eprintln!("{}", help_text());
            ExitCode::from(2)
        }
        CliAction::UnknownFlag(flag) => {
            eprintln!("{CLI_NAME}: 未知选项 '{flag}'（使用 '{CLI_NAME} --help' 查看用法）");
            ExitCode::from(2)
        }
        CliAction::UnknownCommand(cmd) => {
            eprintln!(
                "{CLI_NAME}: 未知命令 '{cmd}'。{CLI_NAME} 只提供管理与应急命令，会话交互请使用桌面工作台或已配对远程客户端（使用 '{CLI_NAME} --help' 查看用法）。"
            );
            ExitCode::from(2)
        }
        CliAction::UnimplementedSubcommand(cmd) => {
            eprintln!(
                "{CLI_NAME}: 子命令 '{cmd}' 当前处于架构骨架基线阶段，尚未从 v2 分支同步业务实现。"
            );
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_version_and_help_flags() {
        assert_eq!(parse_args(["--version"]), CliAction::PrintVersion);
        assert_eq!(parse_args(["-V"]), CliAction::PrintVersion);
        assert_eq!(parse_args(["--help"]), CliAction::PrintHelp);
        assert_eq!(parse_args(["-h"]), CliAction::PrintHelp);
    }

    #[test]
    fn reports_unimplemented_subcommands_explicitly() {
        assert_eq!(
            parse_args(["daemon", "start"]),
            CliAction::UnimplementedSubcommand("daemon".to_owned())
        );
        assert_eq!(parse_args::<[&str; 0], &str>([]), CliAction::MissingCommand);
        assert_eq!(
            parse_args(["--unknown"]),
            CliAction::UnknownFlag("--unknown".to_owned())
        );
    }

    #[test]
    fn exposes_only_management_and_emergency_command_groups() {
        for cmd in [
            "daemon", "status", "stop", "device", "remote", "backup", "doctor",
        ] {
            assert_eq!(
                parse_args([cmd]),
                CliAction::UnimplementedSubcommand(cmd.to_owned())
            );
        }
        // 会话交互不属于 CLI 职责（ADR-0004），按未知命令拒绝。
        for cmd in ["session", "prompt", "approve"] {
            assert_eq!(parse_args([cmd]), CliAction::UnknownCommand(cmd.to_owned()));
        }
        assert!(help_text().contains("仅限管理与应急"));
    }
}
