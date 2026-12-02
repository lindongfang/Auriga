//! 两级有界命令幂等、最小审计、归档与硬删除及一致性备份恢复边界。

use std::collections::{HashMap, VecDeque};

use auriga_contract::{CommandOutcome, ContractErrorCategory};

/// 命令幂等记录的存储持久级别。
///
/// 由宿主按指令类型静态确定，不出现在线上协议中，客户端无法声明或降级（见 ADR-0008）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommandDurability {
    /// 涉及 `control.db` 持久状态或向 Harness 派发外部副作用：幂等记录与业务变更在同一 `control.db` 事务内写入。
    Persistent,
    /// 权威仅在运行期内存且重启归零的瞬态协调指令（如临时上传槽位释放、环境快照刷新）：在内存有界 LRU 中去重。
    Ephemeral,
}

/// 一致性备份包默认是否仅打包 `control.db` 而排除体积较大的展示快照库（`transcript.db` 与 `blobs/`，见 ADR-0016、ADR-0017）。
pub const BACKUP_EXCLUDES_TRANSCRIPT_DB: bool = true;

/// 单客户端运行期瞬态命令（[`CommandDurability::Ephemeral`]）内存有界幂等窗口默认容量。
pub const DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY: usize = 128;

/// 有界命令幂等记录查询结果。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum IdempotencyLookup {
    /// 该 `request_id` 首次出现，允许继续执行。
    Fresh,
    /// 同键同参数重复请求：直接重放先前的命令结果。
    Replay(CommandOutcome),
    /// 同键但载荷摘要不匹配：违反幂等契约，必须拒绝。
    Conflict,
}

#[derive(Clone, Debug)]
struct CachedCommandEntry {
    fingerprint: String,
    outcome: CommandOutcome,
}

/// 单个连接作用域内的有界内存命令幂等窗口（按插入/更新顺序淘汰最旧键）。
#[derive(Debug)]
pub struct ConnectionIdempotencyWindow {
    capacity: usize,
    order: VecDeque<String>,
    entries: HashMap<String, CachedCommandEntry>,
}

impl Default for ConnectionIdempotencyWindow {
    fn default() -> Self {
        Self::new(DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY)
    }
}

impl ConnectionIdempotencyWindow {
    /// 以指定最大容量构造有界幂等缓存（至少为 1）。
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            order: VecDeque::new(),
            entries: HashMap::new(),
        }
    }

    /// 检查给定 `request_id` 与载荷指纹的幂等状态。
    #[must_use]
    pub fn check(&self, request_id: &str, fingerprint: &str) -> IdempotencyLookup {
        match self.entries.get(request_id) {
            None => IdempotencyLookup::Fresh,
            Some(entry) if entry.fingerprint == fingerprint => {
                IdempotencyLookup::Replay(entry.outcome.clone())
            }
            Some(_) => IdempotencyLookup::Conflict,
        }
    }

    /// 登记 `request_id` 的载荷指纹并占位/写入执行结果（超容淘汰最旧记录）。
    pub fn record(&mut self, request_id: &str, fingerprint: String, outcome: CommandOutcome) {
        if self.entries.contains_key(request_id) {
            self.entries.insert(
                request_id.to_owned(),
                CachedCommandEntry {
                    fingerprint,
                    outcome,
                },
            );
            return;
        }
        while self.entries.len() >= self.capacity {
            if let Some(evicted) = self.order.pop_front() {
                self.entries.remove(&evicted);
            } else {
                break;
            }
        }
        self.order.push_back(request_id.to_owned());
        self.entries.insert(
            request_id.to_owned(),
            CachedCommandEntry {
                fingerprint,
                outcome,
            },
        );
    }

    /// 若此前仅作占位或需保留冲突错误，构造标准冲突错误响应。
    #[must_use]
    pub fn conflict_outcome() -> CommandOutcome {
        CommandOutcome::Err {
            category: ContractErrorCategory::InvalidRequest,
            message: "同一 requestId 使用了不同的指令参数".to_owned(),
        }
    }
}
