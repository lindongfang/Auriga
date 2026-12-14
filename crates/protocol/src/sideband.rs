//! 附件与配对旁路的线上结构。
use crate::{PairingRequestStatusWire, RemotePeerRole};
use serde::{Deserialize, Serialize};
/// 2A 短期在线配对提交路径。
pub const PAIR_ROUTE_PATH: &str = "/api/access/v1/pair";
/// 2A 短期在线配对状态轮询前缀。
pub const PAIR_ROUTE_PREFIX: &str = "/api/access/v1/pair/";

/// 远程 `POST /api/access/v1/blobs` 暂存成功返回载荷。
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteBlobStagedOutcome {
    /// 附件标识。
    pub blob_id: String,
    /// 写入字节数。
    pub byte_len: u64,
    /// 临时租约到期 Unix 毫秒时间戳。
    pub expires_at_ms: i64,
}

/// 远程 `POST /api/access/v1/pair` 返回载荷。
#[derive(Clone, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePairingSubmitOutcome {
    /// 分配的待审请求标识。
    pub request_id: String,
    /// 仅限申请端持有的状态轮询令牌。
    pub poll_token: String,
    /// 当前审核状态。
    pub status: PairingRequestStatusWire,
    /// 过期时间戳（Unix 毫秒）。
    pub expires_at_ms: i64,
}

/// 远程 `GET /api/access/v1/pair/<requestId>` 轮询返回载荷。
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePairingPollOutcome {
    /// 请求标识。
    pub request_id: String,
    /// 当前审核状态。
    pub status: PairingRequestStatusWire,
    /// 申请设备标识。
    pub device_id: String,
    /// 申请角色。
    pub role: RemotePeerRole,
    /// 过期时间戳（Unix 毫秒）。
    pub expires_at_ms: i64,
}

impl std::fmt::Debug for RemotePairingSubmitOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemotePairingSubmitOutcome")
            .field("request_id", &self.request_id)
            .field("poll_token", &"[REDACTED]")
            .field("status", &self.status)
            .field("expires_at_ms", &self.expires_at_ms)
            .finish()
    }
}

/// 暂存或已转正的 `Blob` 脱敏元数据摘要。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StagedBlobInfo {
    /// 合法 `Blob` 标识。
    pub blob_id: String,
    /// 暂存归属的权威客户端标识。
    pub owner_client_id: String,
    /// 媒体类型。
    pub media_type: String,
    /// 字节长度。
    pub byte_len: u64,
    /// SHA-256 十六进制摘要。
    pub sha256_hex: String,
    /// 是否仍处于未转正临时态。
    pub is_ephemeral: bool,
    /// 过期时间戳（Unix 毫秒，已转正时为 `None`）。
    pub expires_at_ms: Option<i64>,
    /// 绑定转正后的根主会话标识（未转正时为 `None`）。
    pub root_session_id: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlobIngressRequestMeta {
    pub blob_id: String,
    pub media_type: String,
    pub byte_len: usize,
    #[serde(default = "default_ttl_seconds")]
    pub ttl_seconds: i64,
    // 保留显式反序列化字段以便日志与测试验证，但服务端永远忽略该自报值。
    #[serde(default)]
    #[allow(dead_code)]
    pub owner_client_id: Option<String>,
}

/// 本机旁路元数据与桌面暂存请求省略租约时的默认秒数。
pub const DEFAULT_STAGE_BLOB_TTL_SECONDS: i64 = 600;
/// 旁路 JSON 元数据头部最大允许字节数（先校验再分配）。
pub const MAX_INGRESS_METADATA_BYTES: usize = 4096;

/// 旁路单次读写的默认期限。
pub const DEFAULT_INGRESS_IO_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

const fn default_ttl_seconds() -> i64 {
    DEFAULT_STAGE_BLOB_TTL_SECONDS
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlobIngressResponse {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blob: Option<StagedBlobInfo>,
}

/// 本机旁路只读申请，仅接受合法对象标识和单个 HTTP 区间。
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BlobRangeQuery {
    pub hello: crate::HelloFrame,
    pub blob_id: String,
    pub range: Option<String>,
}

/// 共享 `Blob` 区间读取结果（与传输协议解耦）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub enum BlobReadOutcome {
    /// 读取成功（`200 OK` 或 `206 Partial Content`）。
    Found {
        /// `200` 或 `206`。
        status: u16,
        /// 经魔数探测与安全降级后的 MIME 类型。
        content_type: String,
        /// 仅 `206` 时携带的 `bytes <start>-<end>/<total>`。
        content_range: Option<String>,
        /// 响应正文字节。
        #[serde(skip)]
        body: Vec<u8>,
    },
    /// 非法 `blob_id`（路径穿越或格式错误）。
    InvalidId,
    /// `Blob` 文件不存在。
    NotFound,
    /// `Range` 请求无法满足（含总长度与探测类型用于回送 `416`）。
    RangeNotSatisfiable {
        /// 文件总字节数。
        len: u64,
        /// 探测后的安全 MIME 类型。
        content_type: String,
    },
    /// 未带 `Range` 且文件体积超过 [`MAX_BLOB_RESPONSE_BYTES`]。
    PayloadTooLarge {
        /// 探测后的安全 MIME 类型。
        content_type: String,
    },
}

impl std::fmt::Debug for BlobReadOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("BlobReadOutcome")
            .field(&std::mem::discriminant(self))
            .finish()
    }
}

/// 旁路响应头，正文跟在头之后，不随 JSON 复制。
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlobRangeHeader {
    pub outcome: BlobReadOutcome,
    pub byte_len: usize,
}

/// 旁路单附件默认字节上限。存储实例可另设更低上限。
pub const DEFAULT_MAX_EPHEMERAL_BLOB_BYTES: usize = 16 * 1024 * 1024;

/// 单次附件读取的响应正文上限。更大内容须分段获取。
pub const MAX_BLOB_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

#[must_use]
pub fn is_valid_blob_id(id: &str) -> bool {
    (16..=64).contains(&id.len()) && id.bytes().all(|b| matches!(b,b'a'..=b'z'|b'0'..=b'9'|b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_token_is_wire_only() {
        let outcome = RemotePairingSubmitOutcome {
            request_id: "req".into(),
            poll_token: "synthetic-poll-marker".into(),
            status: PairingRequestStatusWire::Pending,
            expires_at_ms: 42,
        };
        for debug in [format!("{outcome:?}"), format!("{outcome:#?}")] {
            assert!(!debug.contains(&outcome.poll_token));
        }
        let json = serde_json::to_value(&outcome).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"requestId":"req","pollToken":outcome.poll_token,"status":"pending","expiresAtMs":42})
        );
        assert_eq!(
            serde_json::from_value::<RemotePairingSubmitOutcome>(json).unwrap(),
            outcome
        );
    }

    #[test]
    fn blob_defaults_only_apply_to_missing_fields() {
        assert_eq!(DEFAULT_MAX_EPHEMERAL_BLOB_BYTES, 16_777_216);
        let mut meta = serde_json::json!({"blobId":"test","mediaType":"text/plain","byteLen":1});
        let decode = |v| {
            serde_json::from_value::<BlobIngressRequestMeta>(v)
                .unwrap()
                .ttl_seconds
        };
        assert_eq!(decode(meta.clone()), 600);
        for ttl in [0, 60, 3601] {
            meta["ttlSeconds"] = ttl.into();
            assert_eq!(decode(meta.clone()), ttl);
        }
    }
}
