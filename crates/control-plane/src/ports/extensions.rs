//! 扩展授权和投递的最小持久化端口。
use super::control_store::PersistentIdempotencyEntry;
use auriga_protocol::{ContractErrorCategory as Error, ExtensionKind};
#[derive(Clone, Default)]
pub struct Policy {
    pub enabled: bool,
    pub revision: i64,
    pub grants: Vec<(ExtensionKind, i64)>,
    pub pending: u32,
    pub failures: u32,
}
pub trait ExtensionStore: Send + Sync {
    /// # Errors
    /// 无法确认授权时不得分发。
    fn load(&self, id: &str) -> Result<Policy, Error>;
    /// # Errors
    /// 授权与成功结果必须在同一事务提交。
    fn save(
        &self,
        id: &str,
        policy: &Policy,
        entry: PersistentIdempotencyEntry,
    ) -> Result<(u32, u32), Error>;
    /// # Errors
    /// 入队失败时不承诺交付，不中止会话。
    fn enqueue(
        &self,
        event: String,
        kind: ExtensionKind,
        targets: Vec<(String, i64)>,
    ) -> Result<(), Error>;
}
