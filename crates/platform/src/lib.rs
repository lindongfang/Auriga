//! Auriga 三平台（Windows / macOS / Linux）底层系统原语封装边界。
//!
//! 本 Crate 严格保持**零工作区依赖**、**零异步运行时耦合**，并集中收口全仓所有 `unsafe`
//! 系统调用与句柄/文件描述符生命周期守卫：
//! - `paths`：标准应用数据与日志目录解析、macOS 云同步排除、工作区物理路径规范化与非特权账户校验；
//! - `random`：基于操作系统密码学安全随机源的宿主启动标识；
//! - `lock`：非阻塞数据目录文件独占锁与伴随运行态元数据管理；
//! - `process`：无 Shell 受管子进程组拉起、环境变量线索自动剥离、受管进程树查询与确定性回收；
//! - `env`：跨平台登录环境 `PATH` 安全快照采集与脱敏探测摘要；
//! - `cmd_shim`：Windows 两阶段可执行发现与受限 npm `.cmd` shim 无 Shell 静态解析；
//! - `fs`：跨平台只读共享删除打开原语与可用磁盘空间探测；
//! - `ipc`：短路径本机 Owner 通道（Windows 命名管道 / Unix 短路径 UDS）与对端用户、进程树及可执行路径核验；
//! - `keyvault`：跨三平台节点与设备 P-256 密钥保管、SPKI 指纹与权威 `nodeId` 派生、硬件优先回退及 `zeroize` 内存清零；
//! - `browser`：Web 地址语法检查及无 Shell 系统浏览器调用；
//! - `net_watch`：跨三平台零新外部依赖的同步网络接口与路由变动只读监听器；

pub mod browser;
pub mod clipboard;
pub mod cmd_shim;
#[cfg(windows)]
pub mod dialog;
pub mod env;
pub mod error;
pub mod fs;
#[cfg(windows)]
pub mod installation;
pub mod ipc;
pub mod keyvault;
pub mod lock;
pub mod net_watch;
pub mod operation;
pub mod paths;
pub mod process;
pub mod random;
pub mod rotation;
#[cfg(feature = "test-support")]
pub mod test_support;

pub use error::PlatformError;
pub use fs::{available_disk_space_bytes, open_readonly_share_delete};
pub use net_watch::{NetworkChangeSink, NetworkChangeWatcher};
pub use process::{ProcessResourceMetrics, sample_process_metrics, spawn_detached_daemon};

pub mod redaction;
