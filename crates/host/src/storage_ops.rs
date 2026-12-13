//! 宿主存储治理策略解析、有界外部原生目录扫描、只读账单汇聚与控制面存储维护适配器。
//!
//! - 解析 `<data_dir>/auriga.toml` `[storage]` 节并执行全字段边界钳制与防溢出换算；
//! - 使用显式栈 DFS 与 `symlink_metadata` 对已知外部 Harness 原生目录（`codex` / `pi`）
//!   进行有界只读扫描（跳过全部符号链接、深度上限 `16`、条目上限 `10_000`）；
//! - 计算纯提示性软水位告警（绝不自动淘汰主对话或任何历史会话）；
//! - 提供在线 [`HostStorageMaintenanceAdapter`]（实现 [`StorageMaintenancePort`]）与
//!   离线只读统计 / 持独占锁冷态瘦身入口。

use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use auriga_control_plane::ports::control_store::ControlStore;
use auriga_control_plane::ports::snapshot::StorageMaintenancePort;
use auriga_platform::HostPaths;
use auriga_platform::fs::available_disk_space_bytes;
use auriga_platform::lock::DirectoryLock;
use auriga_protocol::{
    ContractErrorCategory, NativeHarnessStorageRef, StorageCompactColdParams,
    StorageCompactColdResult, StorageSoftWarning, StorageSoftWarningKind, StorageStatsResult,
};
use auriga_transcript_store::{
    ColdCompactionReport, ColdCompactionRequest, DEFAULT_COLD_COMPACT_MIN_INLINE_BYTES,
    MIN_COLD_COMPACT_MIN_INLINE_BYTES, TranscriptError, TranscriptStorageStats, TranscriptStore,
    TranscriptStoreConfig,
};
use rusqlite::{Connection, OpenFlags};

use crate::DEFAULT_CONFIG_FILE;
use crate::control_store::{ControlStoreConfig, SqliteControlStore};
use crate::harness_adapter::RegistrationError;
use crate::logging::redact_sensitive_text;

/// 已知外部 Harness 原生目录遍历最大目录深度上限。
pub const MAX_SCAN_DEPTH: usize = 16;

/// 已知外部 Harness 原生目录遍历单目录最大条目数上限。
pub const MAX_SCAN_ENTRIES: usize = 10_000;

/// 1 GiB 字节常量（用于软水位 GiB → Bytes 防溢出换算）。
pub const ONE_GIB_BYTES: u64 = 1024 * 1024 * 1024;

const MAX_RETENTION_DAYS: u32 = 3650;
const MIN_AUTO_COMPACT_INTERVAL_SECONDS: u64 = 60;
const MAX_VACUUM_PAGES_LIMIT: u32 = 4096;
const MILLIS_PER_DAY: i64 = 86_400_000;

/// `<data_dir>/auriga.toml` `[storage]` 节存储维护与软水位配置。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StorageOpsConfig {
    /// 是否启用后台空闲期自动冷态折叠（默认 `false`）。
    pub auto_compact_enabled: bool,
    /// 已归档主会话触发后台自动折叠的最小归档留存天数（默认 `30`，范围 `0..=3650`）。
    pub auto_compact_archived_after_days: u32,
    /// 已完结子代理触发后台自动折叠的最小完结留存天数（默认 `7`，范围 `0..=3650`）。
    pub auto_compact_subagent_after_days: u32,
    /// 后台自动折叠调度周期秒数（默认 `21_600` 即 6 小时，下限 `60`）。
    pub auto_compact_interval_seconds: u64,
    /// 单轮折叠后允许执行的增量真空回收最大页数（默认 `256`，范围 `1..=4096`）。
    pub auto_compact_max_vacuum_pages: u32,
    /// 行内过程条目触发冷态折叠的最小字节阈值（默认 `1024`，下限 `256`）。
    pub cold_compact_min_inline_bytes: usize,
    /// Auriga 托管总占用软水位告警阈值（GiB；默认 `10`，`0` 表示关闭）。
    pub soft_limit_gib: u64,
    /// 数据目录所在磁盘可用余量低空间软水位告警阈值（GiB；默认 `5`，`0` 表示关闭）。
    pub low_disk_gib: u64,
}

impl Default for StorageOpsConfig {
    fn default() -> Self {
        Self {
            auto_compact_enabled: false,
            auto_compact_archived_after_days: 30,
            auto_compact_subagent_after_days: 7,
            auto_compact_interval_seconds: 21_600,
            auto_compact_max_vacuum_pages: 256,
            cold_compact_min_inline_bytes: DEFAULT_COLD_COMPACT_MIN_INLINE_BYTES,
            soft_limit_gib: 10,
            low_disk_gib: 5,
        }
    }
}

impl StorageOpsConfig {
    /// 按架构安全与防溢出规则钳制全部存储治理参数边界。
    #[must_use]
    pub fn clamped(self) -> Self {
        Self {
            auto_compact_enabled: self.auto_compact_enabled,
            auto_compact_archived_after_days: self
                .auto_compact_archived_after_days
                .min(MAX_RETENTION_DAYS),
            auto_compact_subagent_after_days: self
                .auto_compact_subagent_after_days
                .min(MAX_RETENTION_DAYS),
            auto_compact_interval_seconds: self
                .auto_compact_interval_seconds
                .max(MIN_AUTO_COMPACT_INTERVAL_SECONDS),
            auto_compact_max_vacuum_pages: self
                .auto_compact_max_vacuum_pages
                .clamp(1, MAX_VACUUM_PAGES_LIMIT),
            cold_compact_min_inline_bytes: self
                .cold_compact_min_inline_bytes
                .max(MIN_COLD_COMPACT_MIN_INLINE_BYTES),
            soft_limit_gib: self.soft_limit_gib,
            low_disk_gib: self.low_disk_gib,
        }
    }
}

/// 从 `<data_dir>/auriga.toml` 读取并解析 `[storage]` 节配置；文件缺失或读取失败时返回安全默认值。
#[must_use]
pub fn load_storage_ops_config(data_dir: &Path) -> StorageOpsConfig {
    let config_path = data_dir.join(DEFAULT_CONFIG_FILE);
    let Ok(raw_cfg) = fs::read_to_string(config_path) else {
        return StorageOpsConfig::default();
    };
    parse_auriga_toml_storage_config(&raw_cfg)
}

/// 解析 `auriga.toml` 文本中的 `[storage]` 节配置并执行边界钳制（兼容 `[security]`/`[remote]` 等共存节）。
#[must_use]
pub fn parse_auriga_toml_storage_config(content: &str) -> StorageOpsConfig {
    let mut cfg = StorageOpsConfig::default();
    let mut in_storage_section = false;

    for raw_line in content.lines() {
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let section = line[1..line.len() - 1].trim();
            in_storage_section = section == "storage";
            continue;
        }
        if !in_storage_section {
            continue;
        }
        let Some((raw_key, raw_val)) = line.split_once('=') else {
            continue;
        };
        let key = raw_key.trim();
        let val = raw_val.trim();
        match key {
            "auto_compact_enabled" => {
                if let Some(parsed) = parse_toml_bool(val) {
                    cfg.auto_compact_enabled = parsed;
                }
            }
            "auto_compact_archived_after_days" => {
                if let Some(parsed) = parse_toml_u32(val) {
                    cfg.auto_compact_archived_after_days = parsed;
                }
            }
            "auto_compact_subagent_after_days" => {
                if let Some(parsed) = parse_toml_u32(val) {
                    cfg.auto_compact_subagent_after_days = parsed;
                }
            }
            "auto_compact_interval_seconds" => {
                if let Some(parsed) = parse_toml_u64(val) {
                    cfg.auto_compact_interval_seconds = parsed;
                }
            }
            "auto_compact_max_vacuum_pages" => {
                if let Some(parsed) = parse_toml_u32(val) {
                    cfg.auto_compact_max_vacuum_pages = parsed;
                }
            }
            "cold_compact_min_inline_bytes" => {
                if let Some(parsed) = parse_toml_usize(val) {
                    cfg.cold_compact_min_inline_bytes = parsed;
                }
            }
            "soft_limit_gib" => {
                if let Some(parsed) = parse_toml_u64(val) {
                    cfg.soft_limit_gib = parsed;
                }
            }
            "low_disk_gib" => {
                if let Some(parsed) = parse_toml_u64(val) {
                    cfg.low_disk_gib = parsed;
                }
            }
            _ => {}
        }
    }

    cfg.clamped()
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double {
            if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            }
            continue;
        }
        match ch {
            '"' => in_double = true,
            '\'' => in_single = true,
            '#' => return &line[..idx],
            _ => {}
        }
    }
    line
}

fn parse_toml_bool(val: &str) -> Option<bool> {
    match val {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn clean_toml_uint_digits(val: &str) -> Option<String> {
    if val.is_empty() {
        return None;
    }
    let cleaned = val.replace('_', "");
    if cleaned.is_empty() || !cleaned.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(cleaned)
}

fn parse_toml_u32(val: &str) -> Option<u32> {
    clean_toml_uint_digits(val)?.parse::<u32>().ok()
}

fn parse_toml_u64(val: &str) -> Option<u64> {
    clean_toml_uint_digits(val)?.parse::<u64>().ok()
}

fn parse_toml_usize(val: &str) -> Option<usize> {
    clean_toml_uint_digits(val)?.parse::<usize>().ok()
}

/// 纯函数计算软水位提示性告警（绝不自动触发淘汰）。
#[must_use]
pub fn compute_soft_warnings(
    auriga_managed_total_bytes: u64,
    disk_available_bytes: Option<u64>,
    soft_limit_gib: u64,
    low_disk_gib: u64,
) -> Vec<StorageSoftWarning> {
    let mut warnings = Vec::new();
    if soft_limit_gib > 0 {
        let threshold_bytes = soft_limit_gib.saturating_mul(ONE_GIB_BYTES);
        if auriga_managed_total_bytes > threshold_bytes {
            warnings.push(StorageSoftWarning {
                kind: StorageSoftWarningKind::SnapshotExceedsSoftLimit,
                threshold_bytes,
                actual_bytes: auriga_managed_total_bytes,
                message: format!(
                    "Auriga 托管存储占用 ({auriga_managed_total_bytes} B) 已超过软水位阈值 ({soft_limit_gib} GiB)，仅作提示，可按需手动执行冷态瘦身"
                ),
            });
        }
    }
    if low_disk_gib > 0 {
        let threshold_bytes = low_disk_gib.saturating_mul(ONE_GIB_BYTES);
        if let Some(avail) = disk_available_bytes
            && avail < threshold_bytes
        {
            warnings.push(StorageSoftWarning {
                kind: StorageSoftWarningKind::DiskLowSpace,
                threshold_bytes,
                actual_bytes: avail,
                message: format!(
                    "数据目录所在磁盘可用空间 ({avail} B) 低于告警阈值 ({low_disk_gib} GiB)，仅作提示，不会自动删减历史对话"
                ),
            });
        }
    }
    warnings
}

/// 使用显式栈 DFS 对目标目录执行有界只读大小与文件数统计。
///
/// 安全约束：
/// - 仅使用 [`fs::symlink_metadata`]，遇符号链接或目录联接点一律跳过不跟随；
/// - 达到 `max_depth` 或 `max_entries` 上限时立即停止展开并置 `truncated = true`；
/// - 单个条目缺失或权限不足时静默跳过，绝不中断账单生成。
#[must_use]
pub fn scan_dir_bounded(root: &Path, max_depth: usize, max_entries: usize) -> (u64, u64, bool) {
    let Ok(root_meta) = fs::symlink_metadata(root) else {
        return (0, 0, false);
    };
    if root_meta.file_type().is_symlink() {
        return (0, 0, false);
    }
    if root_meta.is_file() {
        return (root_meta.len(), 1, false);
    }
    if !root_meta.is_dir() {
        return (0, 0, false);
    }

    let mut total_bytes = 0_u64;
    let mut file_count = 0_u64;
    let mut entries_seen = 0_usize;
    let mut truncated = false;
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];

    while let Some((dir, depth)) = stack.pop() {
        let Ok(read_dir) = fs::read_dir(&dir) else {
            continue;
        };
        for entry_res in read_dir {
            let Ok(entry) = entry_res else {
                continue;
            };
            entries_seen = entries_seen.saturating_add(1);
            if entries_seen > max_entries {
                truncated = true;
                return (total_bytes, file_count, truncated);
            }

            let entry_path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&entry_path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_file() {
                total_bytes = total_bytes.saturating_add(meta.len());
                file_count = file_count.saturating_add(1);
            } else if meta.is_dir() {
                let next_depth = depth.saturating_add(1);
                if next_depth > max_depth {
                    truncated = true;
                } else {
                    stack.push((entry_path, next_depth));
                }
            }
        }
    }

    (total_bytes, file_count, truncated)
}

fn resolve_user_home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let raw = env::var_os("USERPROFILE").or_else(|| env::var_os("HOME"));
    #[cfg(not(windows))]
    let raw = env::var_os("HOME");

    raw.and_then(|val| {
        let s = val.to_string_lossy();
        if s.trim().is_empty() {
            None
        } else {
            Some(PathBuf::from(val))
        }
    })
}

fn resolve_env_override_dir(var_name: &str) -> Option<PathBuf> {
    env::var_os(var_name).and_then(|val| {
        let s = val.to_string_lossy();
        if s.trim().is_empty() {
            None
        } else {
            Some(PathBuf::from(val))
        }
    })
}

/// 由内置驱动描述符元数据动态采集外部 Harness 原生目录的只读有界参考体积。
///
/// # Errors
///
/// 内置驱动目录装配失败时返回注册错误，避免漏计原生目录。
pub fn collect_native_harness_storage_refs()
-> Result<Vec<NativeHarnessStorageRef>, RegistrationError> {
    let descriptors = crate::harness_adapter::drivers::builtin_catalog_descriptors()?;
    let home = resolve_user_home_dir();
    let owned_entries: Vec<(String, Option<PathBuf>)> = descriptors
        .iter()
        .filter_map(|desc| {
            let (env_var, subdir) = desc.native_storage_dir_spec()?;
            let dir =
                resolve_env_override_dir(env_var).or_else(|| home.as_ref().map(|h| h.join(subdir)));
            Some((desc.harness_id().to_owned(), dir))
        })
        .collect();
    let borrowed: Vec<(&str, Option<PathBuf>)> = owned_entries
        .iter()
        .map(|(id, dir)| (id.as_str(), dir.clone()))
        .collect();

    Ok(collect_native_harness_storage_refs_for(&borrowed))
}

/// 基于显式路径列表执行有界原生目录扫描（便于并发单测隔离环境）。
#[must_use]
pub fn collect_native_harness_storage_refs_for(
    entries: &[(&str, Option<PathBuf>)],
) -> Vec<NativeHarnessStorageRef> {
    entries
        .iter()
        .map(|(harness_id, maybe_path)| {
            if let Some(path) = maybe_path {
                let (byte_len, file_count, truncated) =
                    scan_dir_bounded(path, MAX_SCAN_DEPTH, MAX_SCAN_ENTRIES);
                NativeHarnessStorageRef {
                    harness_id: (*harness_id).to_owned(),
                    display_path: Some(path.to_string_lossy().into_owned()),
                    byte_len,
                    file_count,
                    truncated,
                }
            } else {
                NativeHarnessStorageRef {
                    harness_id: (*harness_id).to_owned(),
                    display_path: None,
                    byte_len: 0,
                    file_count: 0,
                    truncated: false,
                }
            }
        })
        .collect()
}

fn file_len_or_zero(path: &Path) -> u64 {
    fs::metadata(path).map_or(0, |m| m.len())
}

fn wal_sidecar_path(db_path: &Path) -> PathBuf {
    let mut os = db_path.as_os_str().to_os_string();
    os.push("-wal");
    PathBuf::from(os)
}

fn current_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_i64, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn assemble_storage_stats_result(
    paths: &HostPaths,
    policy: &StorageOpsConfig,
    ts_stats: TranscriptStorageStats,
    native_dir_overrides: Option<&[(String, PathBuf)]>,
) -> Result<StorageStatsResult, RegistrationError> {
    let control_db_bytes = file_len_or_zero(&paths.control_db)
        .saturating_add(file_len_or_zero(&wal_sidecar_path(&paths.control_db)));
    let auriga_managed_total_bytes = control_db_bytes
        .saturating_add(ts_stats.transcript_db_bytes)
        .saturating_add(ts_stats.transcript_wal_bytes)
        .saturating_add(ts_stats.blobs_total_bytes);
    let disk_available_bytes = available_disk_space_bytes(&paths.data_dir).ok();
    let native_harness_dirs = if let Some(overrides) = native_dir_overrides {
        let pairs: Vec<(&str, Option<PathBuf>)> = overrides
            .iter()
            .map(|(id, path)| (id.as_str(), Some(path.clone())))
            .collect();
        collect_native_harness_storage_refs_for(&pairs)
    } else {
        collect_native_harness_storage_refs()?
    };
    let soft_warnings = compute_soft_warnings(
        auriga_managed_total_bytes,
        disk_available_bytes,
        policy.soft_limit_gib,
        policy.low_disk_gib,
    );

    Ok(StorageStatsResult {
        control_db_bytes,
        transcript_db_bytes: ts_stats.transcript_db_bytes,
        transcript_wal_bytes: ts_stats.transcript_wal_bytes,
        transcript_used_bytes: ts_stats.transcript_used_bytes,
        transcript_freelist_bytes: ts_stats.transcript_freelist_bytes,
        transcript_freelist_pages: ts_stats.transcript_freelist_pages,
        transcript_page_count: ts_stats.transcript_page_count,
        transcript_page_size: ts_stats.transcript_page_size,
        subagent_events_bytes: ts_stats.subagent_events_bytes,
        subagent_share_bps: ts_stats.subagent_share_bps,
        blobs_total_bytes: ts_stats.blobs_total_bytes,
        blobs_attachments_bytes: ts_stats.blobs_attachments_bytes,
        blobs_inline_media_bytes: ts_stats.blobs_inline_media_bytes,
        blobs_offloaded_text_bytes: ts_stats.blobs_offloaded_text_bytes,
        blobs_ephemeral_bytes: ts_stats.blobs_ephemeral_bytes,
        auriga_managed_total_bytes,
        disk_available_bytes,
        native_harness_dirs,
        soft_warnings,
        eligible_archived_sessions: ts_stats.eligible_archived_sessions,
        eligible_settled_subagents: ts_stats.eligible_settled_subagents,
        already_compacted_items: ts_stats.already_compacted_items,
        auto_compact_enabled: policy.auto_compact_enabled,
    })
}

fn map_compaction_report(report: ColdCompactionReport) -> StorageCompactColdResult {
    StorageCompactColdResult {
        compacted_items: report.compacted_items,
        compacted_sessions: report.compacted_sessions,
        compacted_subagents: report.compacted_subagents,
        freed_logical_bytes: report.freed_logical_bytes,
        freed_blob_bytes: report.freed_blob_bytes,
        freed_blob_files: report.freed_blob_files,
        skipped_active_sessions: report.skipped_active_sessions,
        vacuum_reclaimed_pages: report.vacuum_reclaimed_pages,
    }
}

fn map_transcript_error(err: &TranscriptError) -> ContractErrorCategory {
    match err {
        TranscriptError::InvalidArgument { .. } | TranscriptError::InvalidBlobId => {
            ContractErrorCategory::InvalidRequest
        }
        _ => ContractErrorCategory::InternalUnavailable,
    }
}

fn read_archived_session_ids_readonly(control_db: &Path) -> Vec<String> {
    let Ok(meta) = fs::metadata(control_db) else {
        return Vec::new();
    };
    if meta.len() == 0 {
        return Vec::new();
    }
    let Ok(conn) = Connection::open_with_flags(
        control_db,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return Vec::new();
    };
    let _ = conn.busy_timeout(Duration::ZERO);
    let Ok(mut stmt) = conn.prepare("SELECT session_id FROM sessions WHERE archived != 0") else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(0)) else {
        return Vec::new();
    };
    rows.filter_map(Result::ok).collect()
}

/// 在线无头宿主存储维护适配器（实现控制面 [`StorageMaintenancePort`]）。
pub struct HostStorageMaintenanceAdapter {
    paths: HostPaths,
    transcript_store: Option<Arc<TranscriptStore>>,
    policy: StorageOpsConfig,
    native_harness_dir_overrides: Option<Vec<(String, PathBuf)>>,
}

impl HostStorageMaintenanceAdapter {
    /// 基于宿主路径、可选 [`TranscriptStore`] 及存储治理策略构造适配器。
    #[must_use]
    pub fn new(
        paths: HostPaths,
        transcript_store: Option<Arc<TranscriptStore>>,
        policy: StorageOpsConfig,
    ) -> Self {
        Self {
            paths,
            transcript_store,
            policy: policy.clamped(),
            native_harness_dir_overrides: None,
        }
    }

    /// 注入隔离的外部 Harness 原生目录路径覆写（供测试隔离环境，避免触碰用户真实原生目录）。
    #[must_use]
    pub fn with_native_harness_dir_overrides(mut self, overrides: Vec<(String, PathBuf)>) -> Self {
        self.native_harness_dir_overrides = Some(overrides);
        self
    }
}

impl StorageMaintenancePort for HostStorageMaintenanceAdapter {
    fn query_storage_stats(
        &self,
        archived_session_ids: &[String],
    ) -> Result<StorageStatsResult, ContractErrorCategory> {
        let now_ms = current_unix_ms();
        let subagent_cutoff_ms = Some(now_ms);
        let ts_stats = match &self.transcript_store {
            Some(store) => store
                .storage_stats(
                    archived_session_ids,
                    subagent_cutoff_ms,
                    self.policy.cold_compact_min_inline_bytes,
                )
                .map_err(|err| map_transcript_error(&err))?,
            None => TranscriptStore::query_storage_stats_readonly(
                &self.paths.transcript_db,
                archived_session_ids,
                subagent_cutoff_ms,
                self.policy.cold_compact_min_inline_bytes,
            )
            .unwrap_or_default(),
        };
        assemble_storage_stats_result(
            &self.paths,
            &self.policy,
            ts_stats,
            self.native_harness_dir_overrides.as_deref(),
        )
        .map_err(|_| ContractErrorCategory::InternalUnavailable)
    }

    fn compact_cold_history(
        &self,
        archived_session_ids: &[String],
        params: StorageCompactColdParams,
    ) -> Result<StorageCompactColdResult, ContractErrorCategory> {
        let Some(store) = &self.transcript_store else {
            return Err(ContractErrorCategory::InternalUnavailable);
        };
        let now_ms = current_unix_ms();
        let subagent_days = params.subagent_min_age_days.unwrap_or(0);
        let subagent_age_ms = i64::from(subagent_days).saturating_mul(MILLIS_PER_DAY);
        let subagent_cutoff_ms = Some(now_ms.saturating_sub(subagent_age_ms));

        let report = store
            .compact_cold_history(ColdCompactionRequest {
                archived_session_ids: archived_session_ids.to_vec(),
                subagent_cutoff_ms,
                min_inline_bytes: self.policy.cold_compact_min_inline_bytes,
                max_vacuum_pages: self.policy.auto_compact_max_vacuum_pages,
                now_ms,
            })
            .map_err(|err| map_transcript_error(&err))?;

        Ok(map_compaction_report(report))
    }
}

/// 离线纯只读采集节点存储拆解账单与软水位（零建库、零写 `-wal`/`-shm` 副作用）。
///
/// # Errors
///
/// 当内置驱动目录装配失败或 `transcript.db` 版本过高、结构损坏时返回脱敏错误说明。
/// 若数据库文件尚不存在，则安全返回全零快照统计并附带卷余量与软水位提示。
pub fn collect_storage_stats_readonly(
    paths: &HostPaths,
    policy: &StorageOpsConfig,
) -> Result<StorageStatsResult, String> {
    let clamped = policy.clamped();
    let archived_ids = read_archived_session_ids_readonly(&paths.control_db);
    let subagent_cutoff_ms = Some(current_unix_ms());
    let ts_stats = TranscriptStore::query_storage_stats_readonly(
        &paths.transcript_db,
        &archived_ids,
        subagent_cutoff_ms,
        clamped.cold_compact_min_inline_bytes,
    )
    .map_err(|err| redact_sensitive_text(&format!("只读读取展示快照存储账单失败：{err}")))?;

    assemble_storage_stats_result(paths, &clamped, ts_stats, None)
        .map_err(|err| format!("驱动目录装配失败：{err}"))
}

/// 离线无守护状态下抢占目录独占锁并执行无损 L1 冷态过程折叠，完成后有序关库并释放锁。
///
/// # Errors
///
/// - 当 `host.lock` 已被其他宿主进程持有时立即报错拒执行；
/// - 当打开或维护 `control.db` / `transcript.db` 失败时返回脱敏错误说明。
pub fn compact_offline_locked(
    paths: &HostPaths,
    params: StorageCompactColdParams,
) -> Result<StorageCompactColdResult, String> {
    let dir_lock = DirectoryLock::try_acquire(&paths.lock_file, Some("auri-storage-compact"))
        .map_err(|_| {
            "目标数据目录当前正被其他活跃宿主持有独占锁且本机通道不可达，拒绝离线并发写库"
                .to_owned()
        })?;

    let transcript_exists = fs::metadata(&paths.transcript_db).is_ok_and(|m| m.len() > 0);
    if !transcript_exists {
        drop(dir_lock);
        return Ok(StorageCompactColdResult::default());
    }

    let policy = load_storage_ops_config(&paths.data_dir);
    let now_ms = current_unix_ms();

    let archived_ids = if fs::metadata(&paths.control_db).is_ok_and(|m| m.len() > 0) {
        let control_store =
            SqliteControlStore::open(&paths.control_db, ControlStoreConfig::default()).map_err(
                |err| redact_sensitive_text(&format!("离线打开控制面数据库失败：{err}")),
            )?;
        let archived_days = params.archived_min_age_days.unwrap_or(0);
        let archived_cutoff_ms = if archived_days == 0 {
            None
        } else {
            let age_ms = i64::from(archived_days).saturating_mul(MILLIS_PER_DAY);
            Some(now_ms.saturating_sub(age_ms))
        };
        let sessions_res = control_store.list_sessions(true);
        let _ = control_store.shutdown();
        let sessions = sessions_res.map_err(|err| {
            redact_sensitive_text(&format!("离线读取控制面归档会话列表失败：{err}"))
        })?;
        sessions
            .into_iter()
            .filter(|record| {
                record.archived
                    && archived_cutoff_ms.is_none_or(|cutoff| record.updated_at_ms <= cutoff)
            })
            .map(|record| record.session_id)
            .collect()
    } else {
        Vec::new()
    };

    let transcript_store = TranscriptStore::open(
        &paths.transcript_db,
        &paths.blobs_dir,
        TranscriptStoreConfig::default(),
    )
    .map_err(|err| redact_sensitive_text(&format!("离线打开展示快照库失败：{err}")))?;

    let subagent_days = params.subagent_min_age_days.unwrap_or(0);
    let subagent_age_ms = i64::from(subagent_days).saturating_mul(MILLIS_PER_DAY);
    let subagent_cutoff_ms = Some(now_ms.saturating_sub(subagent_age_ms));

    let compact_res = transcript_store.compact_cold_history(ColdCompactionRequest {
        archived_session_ids: archived_ids,
        subagent_cutoff_ms,
        min_inline_bytes: policy.cold_compact_min_inline_bytes,
        max_vacuum_pages: policy.auto_compact_max_vacuum_pages,
        now_ms,
    });
    let _ = transcript_store.shutdown();
    drop(dir_lock);

    let report = compact_res
        .map_err(|err| redact_sensitive_text(&format!("离线执行 L1 冷态折叠失败：{err}")))?;
    Ok(map_compaction_report(report))
}

/// 筛选用于后台周期冷态折叠的超期已归档根会话 ID 列表（供宿主调度循环共用）。
#[must_use]
pub fn filter_expired_archived_sessions(
    control_store: &SqliteControlStore,
    archived_after_days: u32,
    now_ms: i64,
) -> Option<Vec<String>> {
    let sessions = control_store.list_sessions(true).ok()?;
    let cutoff_ms = if archived_after_days == 0 {
        None
    } else {
        let age_ms = i64::from(archived_after_days).saturating_mul(MILLIS_PER_DAY);
        Some(now_ms.saturating_sub(age_ms))
    };
    let mut ids = Vec::new();
    let mut seen = HashSet::new();
    for rec in sessions {
        if rec.archived
            && cutoff_ms.is_none_or(|cutoff| rec.updated_at_ms <= cutoff)
            && seen.insert(rec.session_id.clone())
        {
            ids.push(rec.session_id);
        }
    }
    Some(ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(tag: &str) -> Self {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let dir = env::temp_dir().join(format!(
                "auriga-storage-ops-{tag}-{}-{stamp}",
                std::process::id()
            ));
            fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
            Self(dir)
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn toml_storage_config_parses_defaults_mixed_sections_and_clamps_bounds() {
        let dir = TempDirGuard::new("toml-parse");
        // 1. 缺失配置文件时返回默认配置
        assert_eq!(
            load_storage_ops_config(&dir.0),
            StorageOpsConfig {
                auto_compact_enabled: false,
                auto_compact_archived_after_days: 30,
                auto_compact_subagent_after_days: 7,
                auto_compact_interval_seconds: 21_600,
                auto_compact_max_vacuum_pages: 256,
                cold_compact_min_inline_bytes: 1024,
                soft_limit_gib: 10,
                low_disk_gib: 5,
            }
        );

        // 2. 仅包含 [security] 节时忽略其他节键
        let only_security = "
[security]
allow_linux_keyfile_fallback = true
auto_compact_enabled = true
soft_limit_gib = 999
";
        assert_eq!(
            parse_auriga_toml_storage_config(only_security),
            StorageOpsConfig::default()
        );

        // 3. 混合多节正常解析
        let valid = "
[security]
allow_linux_keyfile_fallback = false

[storage]
auto_compact_enabled = true # 显式开启
auto_compact_archived_after_days = 15
auto_compact_subagent_after_days = 3
auto_compact_interval_seconds = 3_600
auto_compact_max_vacuum_pages = 512
cold_compact_min_inline_bytes = 2048
soft_limit_gib = 25
low_disk_gib = 8

[remote]
listen = \"127.0.0.1:0\"
";
        assert_eq!(
            parse_auriga_toml_storage_config(valid),
            StorageOpsConfig {
                auto_compact_enabled: true,
                auto_compact_archived_after_days: 15,
                auto_compact_subagent_after_days: 3,
                auto_compact_interval_seconds: 3600,
                auto_compact_max_vacuum_pages: 512,
                cold_compact_min_inline_bytes: 2048,
                soft_limit_gib: 25,
                low_disk_gib: 8,
            }
        );

        // 4. 极端越界值钳制校验（含 0 禁用软水位）
        let clamped_input = "
[storage]
auto_compact_enabled = true
auto_compact_archived_after_days = 99999
auto_compact_subagent_after_days = 5000
auto_compact_interval_seconds = 5
auto_compact_max_vacuum_pages = 999999
cold_compact_min_inline_bytes = 10
soft_limit_gib = 0
low_disk_gib = 0
";
        assert_eq!(
            parse_auriga_toml_storage_config(clamped_input),
            StorageOpsConfig {
                auto_compact_enabled: true,
                auto_compact_archived_after_days: 3650,
                auto_compact_subagent_after_days: 3650,
                auto_compact_interval_seconds: 60,
                auto_compact_max_vacuum_pages: 4096,
                cold_compact_min_inline_bytes: 256,
                soft_limit_gib: 0,
                low_disk_gib: 0,
            }
        );

        // vacuum_pages = 0 应钳制到 1
        assert_eq!(
            parse_auriga_toml_storage_config("[storage]\nauto_compact_max_vacuum_pages = 0\n")
                .auto_compact_max_vacuum_pages,
            1
        );
    }

    #[test]
    fn compute_soft_warnings_validates_exact_numerical_boundaries_and_overflow_safety() {
        let ten_gib = 10_u64 * ONE_GIB_BYTES;
        let five_gib = 5_u64 * ONE_GIB_BYTES;

        // 1. 恰好等于阈值不触发 SnapshotExceedsSoftLimit（严格 >）也不触发 DiskLowSpace（严格 <）
        assert!(compute_soft_warnings(ten_gib, Some(five_gib), 10, 5).is_empty());

        // 2. 超出 1 字节 / 低于 1 字节触发对应告警
        let both = compute_soft_warnings(ten_gib + 1, Some(five_gib - 1), 10, 5);
        assert_eq!(both.len(), 2);
        assert_eq!(
            both[0].kind,
            StorageSoftWarningKind::SnapshotExceedsSoftLimit
        );
        assert_eq!(both[0].threshold_bytes, ten_gib);
        assert_eq!(both[0].actual_bytes, ten_gib + 1);
        assert_eq!(both[1].kind, StorageSoftWarningKind::DiskLowSpace);
        assert_eq!(both[1].threshold_bytes, five_gib);
        assert_eq!(both[1].actual_bytes, five_gib - 1);

        // 3. 设为 0 关闭对应软水位，磁盘余量 None 不误报 DiskLowSpace
        assert!(compute_soft_warnings(u64::MAX, None, 0, 5).is_empty());
        assert!(compute_soft_warnings(ten_gib + 1, Some(0), 0, 0).is_empty());

        // 4. 极大 GiB 阈值（如 u64::MAX）防溢出不 panic
        let huge = compute_soft_warnings(1024, Some(1024), u64::MAX, 1_000_000);
        assert_eq!(huge.len(), 1);
        assert_eq!(huge[0].kind, StorageSoftWarningKind::DiskLowSpace);
        assert_eq!(huge[0].threshold_bytes, 1_000_000 * ONE_GIB_BYTES);
    }

    #[test]
    fn scan_dir_bounded_enforces_depth_and_entry_limits_and_skips_missing() {
        let tmp = TempDirGuard::new("scan-bounds");

        // 不存在目录安全返回 0
        assert_eq!(
            scan_dir_bounded(&tmp.0.join("missing"), MAX_SCAN_DEPTH, MAX_SCAN_ENTRIES),
            (0, 0, false)
        );

        // 深度超过 16 触发截断
        let deep_root = tmp.0.join("deep");
        let mut cursor = deep_root.clone();
        for level in 1..=20 {
            cursor = cursor.join(format!("d{level}"));
        }
        fs::create_dir_all(&cursor).unwrap_or_else(|e| panic!("{e}"));
        fs::write(cursor.join("leaf.bin"), b"12345").unwrap_or_else(|e| panic!("{e}"));
        let (deep_bytes, deep_files, deep_truncated) =
            scan_dir_bounded(&deep_root, MAX_SCAN_DEPTH, MAX_SCAN_ENTRIES);
        assert!(deep_truncated, "超过 16 层深度的目录必须置 truncated=true");
        assert_eq!(deep_bytes, 0);
        assert_eq!(deep_files, 0);

        // 恰好 16 层子目录内文件完整计入且不截断
        let exact_root = tmp.0.join("exact");
        let mut exact_cursor = exact_root.clone();
        for level in 1..=16 {
            exact_cursor = exact_cursor.join(format!("e{level}"));
        }
        fs::create_dir_all(&exact_cursor).unwrap_or_else(|e| panic!("{e}"));
        fs::write(exact_cursor.join("ok.bin"), b"abcdef").unwrap_or_else(|e| panic!("{e}"));
        let (exact_bytes, exact_files, exact_truncated) =
            scan_dir_bounded(&exact_root, MAX_SCAN_DEPTH, MAX_SCAN_ENTRIES);
        assert!(!exact_truncated);
        assert_eq!(exact_bytes, 6);
        assert_eq!(exact_files, 1);

        // 条目上限截断验证（使用小上限并在另一组测真实 10_001 条）
        let many_root = tmp.0.join("many");
        fs::create_dir_all(&many_root).unwrap_or_else(|e| panic!("{e}"));
        for idx in 0..25 {
            fs::write(many_root.join(format!("f-{idx}.txt")), b"x")
                .unwrap_or_else(|e| panic!("{e}"));
        }
        let (b_many, c_many, t_many) = scan_dir_bounded(&many_root, MAX_SCAN_DEPTH, 10);
        assert!(t_many);
        assert_eq!(c_many, 10);
        assert_eq!(b_many, 10);
    }

    #[test]
    fn builtin_catalog_descriptors_drive_native_storage_dir_specs() {
        let descriptors = crate::harness_adapter::drivers::builtin_catalog_descriptors()
            .expect("valid builtin catalog");
        let specs: Vec<(&str, (&str, &str))> = descriptors
            .iter()
            .filter_map(|d| d.native_storage_dir_spec().map(|s| (d.harness_id(), s)))
            .collect();
        // 注意：按注册表与目录顺序精确衍生，不再在 storage_ops 中硬编码厂商清单。
        assert_eq!(specs.len(), 2);
        assert_eq!(specs[0].1, ("CODEX_HOME", ".codex"));
        assert_eq!(specs[1], ("pi", ("PI_CODING_AGENT_DIR", ".pi")));
    }
}
