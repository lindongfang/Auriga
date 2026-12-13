//! 独立驱动开发接口。注册与进程管理由调用方负责。
use std::{future::Future, pin::Pin, sync::Arc};
mod content;
pub use content::*;
mod history;
pub use history::*;
mod capability;
pub use capability::*;
mod model;
mod session;
pub use model::*;
pub use session::*;
pub use tokio::sync::{mpsc, oneshot};

/// 可通过动态驱动对象调用的异步结果。
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 下行受管 Harness 静态协议轨道（物理清退 `Auto` 模糊轨道）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DriverTrack {
    /// 通用标准 ACP（v1/v2）默认引擎轨道。
    #[default]
    StandardAcp,
    /// 厂商原生协议方言轨道。
    Native,
}

/// 原生协议轨道进程生命周期模型。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum NativeLifecycle {
    /// 保守默认语义：1 个活跃控制面会话对应 1 个工作区独占的独立受管进程组，闲置由控制面自然卸载回收。
    #[default]
    SessionProcess,
    /// 节点级长驻共享服务进程模型（如 `CodexAppServerBackend` 多会话复用）。
    SharedServer,
}

/// 注册时的静态身份，不探测模型或启动子进程。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DriverDescriptor {
    pub id: String,
    pub display_name: String,
    pub track: DriverTrack,
    pub lifecycle: NativeLifecycle,
    pub native_session_prefix: Option<&'static str>,
}

/// 由调用方预先限定会话范围的只读能力，驱动不得选择其他会话。
pub trait AttachmentReader: Send + Sync {
    /// # Errors
    /// 未授权、非附件、未知或超过上限必须返回错误，不得截断。
    fn read(&self, id: &str, max_bytes: usize) -> Result<Attachment, DriverError>;
}

/// 经过权限和大小检查的内容，不含源路径。
pub struct Attachment {
    pub media_type: String,
    pub bytes: Vec<u8>,
}

/// 构造独立实例，不能借构造获得节点服务。
pub trait DriverFactory: Send + Sync {
    /// None 保持旧契约，空声明明确拒绝全部可选操作。
    fn capability_declarations(&self) -> Option<DriverCapabilityDeclarations> {
        None
    }
    fn descriptor(&self) -> DriverDescriptor;
    /// # Errors
    /// 配置无效或无法构造时失败，不自动切换驱动。
    fn create(&self) -> Result<Arc<dyn Driver>, DriverError>;
}

/// 每个实例只管理自身会话，关闭时由实现释放资源。
pub trait Driver: Send + Sync {
    fn fork_api(&self) -> Option<&dyn ForkApi> {
        None
    }
    fn list_api(&self) -> Option<&dyn ListApi> {
        None
    }
    fn preview_api(&self) -> Option<&dyn PreviewApi> {
        None
    }
    fn delete_api(&self) -> Option<&dyn DeleteApi> {
        None
    }
    /// 只读报告当前连接明确否定的固定范围，缺省表示没有反证。
    fn contradicts(&self, _capability: Capability) -> bool {
        false
    }
    fn capabilities(&self) -> HarnessCapabilities;
    fn start(
        &self,
        spec: HarnessLaunchSpec,
        overrides: HarnessInitialSessionConfig,
        attachments: Option<Arc<dyn AttachmentReader>>,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, DriverError>>;
    /// 仅报告实际收到的补丁，部分消费不属于此接口。
    fn start_reported(
        &self,
        spec: HarnessLaunchSpec,
        overrides: HarnessInitialSessionConfig,
        attachments: Option<Arc<dyn AttachmentReader>>,
    ) -> BoxFuture<'_, Result<StartedHarnessSession, DriverError>> {
        Box::pin(async move {
            if !overrides.is_empty() {
                return Err(DriverError::CapabilityUnsupported);
            }
            let session = self.start(spec, overrides, attachments).await?;
            Ok(StartedHarnessSession {
                session,
                initial_config_applied: true,
            })
        })
    }
    /// 显式请求下按需握手，不执行目标操作。仅供协商项。
    fn negotiate<'a>(
        &'a self,
        _operation: Capability,
        _spec: &'a HarnessLaunchSpec,
        _native_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<CapabilityObservation, DriverError>> {
        Box::pin(async { Ok(CapabilityObservation::Unknown) })
    }
    fn resume(
        &self,
        _spec: HarnessLaunchSpec,
        _native_session_id: String,
        _attachments: Option<Arc<dyn AttachmentReader>>,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, DriverError>> {
        Box::pin(async { Err(DriverError::CapabilityUnsupported) })
    }
    fn shutdown(&self) -> BoxFuture<'_, ()>;
}

macro_rules! redacted_debug {
    ($($name:ty),+) => {$(
        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(concat!(stringify!($name), "([REDACTED])"))
            }
        }
    )+};
}
pub(crate) use redacted_debug;
