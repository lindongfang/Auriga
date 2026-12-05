//! `WatchTopic::AttentionDigest` 定长填充、AAD 绑定与 RFC 9180 HPKE 端到端加密。
//!
//! 密码学套件固定为：
//! - KEM: `DHKEM(P-256, HKDF-SHA256)`（`DhP256HkdfSha256`）
//! - KDF: `HKDF-SHA256`
//! - AEAD: `ChaCha20Poly1305`
//! - Mode: HPKE Base Mode（`OpModeS::Base` / `OpModeR::Base`），`info = b"auriga-attention-digest-hpke-v1"`
//! - Plaintext: 固定 `256` 字节 `[u16_be(json_len) | json | 0x00*]`
//! - Ciphertext: 恒定 `337` 字节（`65B enc || 256B ct || 16B Poly1305 tag`），`URL_SAFE_NO_PAD` 编码为 `450` 字符。

use auriga_contract::{
    AttentionDigestEnvelope, AttentionDigestPlaintext, AttentionUrgency, ContractErrorCategory,
};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hpke::{
    Deserializable as _, Kem as KemTrait, OpModeR, OpModeS, Serializable as _,
    aead::ChaCha20Poly1305, kdf::HkdfSha256, kem::DhP256HkdfSha256, single_shot_open,
    single_shot_seal,
};
use zeroize::Zeroizing;

use crate::domain::trust::decode_and_validate_p256_hpke_public_key_b64;

/// 定长明文填充尺寸（字节）。
pub const ATTENTION_DIGEST_PADDED_BYTES: usize = 256;

/// 除去 2 字节大端长度前缀后的 JSON 最大可用字节数。
pub const ATTENTION_DIGEST_MAX_JSON_BYTES: usize = ATTENTION_DIGEST_PADDED_BYTES - 2;

/// RFC 9180 HPKE `info` 上下文标签。
pub const ATTENTION_DIGEST_HPKE_INFO: &[u8] = b"auriga-attention-digest-hpke-v1";

/// 长度定界 AAD 域分隔前缀（含 `\0` 终结符）。
pub const ATTENTION_DIGEST_AAD_DOMAIN: &[u8] = b"auriga-attention-digest-aad-v1\0";

/// P-256 HPKE 封装密文头（`enc`）固定长度。
const HPKE_P256_ENCAPPED_KEY_BYTES: usize = 65;

/// Poly1305 AEAD 认证标签固定长度。
const CHACHA20_POLY1305_TAG_BYTES: usize = 16;

/// 外层二进制密文总字节数（`65 + 256 + 16 = 337`）。
pub const ATTENTION_DIGEST_CIPHERTEXT_RAW_BYTES: usize =
    HPKE_P256_ENCAPPED_KEY_BYTES + ATTENTION_DIGEST_PADDED_BYTES + CHACHA20_POLY1305_TAG_BYTES;

/// 外层 `URL_SAFE_NO_PAD` `Base64URL` 字符串固定长度（`450` 字符）。
pub const ATTENTION_DIGEST_CIPHERTEXT_B64_CHARS: usize = 450;

/// 构建绑定外层路由元数据的长度定界 AAD。
///
/// 格式：`"auriga-attention-digest-aad-v1\0" || len32_be(node_id) || len32_be(push_target_id) || revision.to_be_bytes() || len32_be(urgency_wire)`。
///
/// # Errors
///
/// 当 `urgency` 为 [`AttentionUrgency::Unknown`] 或输入字段过长时返回 [`ContractErrorCategory::InvalidRequest`]。
pub fn build_attention_digest_aad(
    node_id: &str,
    push_target_id: &str,
    revision: u64,
    urgency: AttentionUrgency,
) -> Result<Vec<u8>, ContractErrorCategory> {
    let urgency_wire = match urgency {
        AttentionUrgency::Alert => "alert",
        AttentionUrgency::Silent => "silent",
        AttentionUrgency::Unknown => return Err(ContractErrorCategory::InvalidRequest),
    };
    let mut aad = Vec::with_capacity(
        ATTENTION_DIGEST_AAD_DOMAIN.len()
            + 4
            + node_id.len()
            + 4
            + push_target_id.len()
            + 8
            + 4
            + urgency_wire.len(),
    );
    aad.extend_from_slice(ATTENTION_DIGEST_AAD_DOMAIN);
    append_len_prefixed(&mut aad, node_id.as_bytes())?;
    append_len_prefixed(&mut aad, push_target_id.as_bytes())?;
    aad.extend_from_slice(&revision.to_be_bytes());
    append_len_prefixed(&mut aad, urgency_wire.as_bytes())?;
    Ok(aad)
}

fn append_len_prefixed(dst: &mut Vec<u8>, field: &[u8]) -> Result<(), ContractErrorCategory> {
    let len = u32::try_from(field.len()).map_err(|_| ContractErrorCategory::InvalidRequest)?;
    dst.extend_from_slice(&len.to_be_bytes());
    dst.extend_from_slice(field);
    Ok(())
}

/// 将 [`AttentionDigestPlaintext`] 确定性裁剪并封装为定长 `256` 字节零填充明文块（`Zeroizing`）。
///
/// 超出 `254` 字节时按确定性优先级循环缩减：`sessionIds` 末尾 → `pendingApprovalIds` 末尾，
/// 完整保留核心计数与生成时间戳。
///
/// # Errors
///
/// 即使清空全部可选列表后 JSON 仍超 `254` 字节或序列化异常时返回 [`ContractErrorCategory::InternalUnavailable`]。
pub fn encode_padded_digest_plaintext(
    plaintext: &AttentionDigestPlaintext,
) -> Result<Zeroizing<[u8; ATTENTION_DIGEST_PADDED_BYTES]>, ContractErrorCategory> {
    let mut trimmed = plaintext.clone();
    let json_bytes = loop {
        let candidate = Zeroizing::new(
            serde_json::to_vec(&trimmed).map_err(|_| ContractErrorCategory::InternalUnavailable)?,
        );
        if candidate.len() <= ATTENTION_DIGEST_MAX_JSON_BYTES {
            break candidate;
        }
        if !trimmed.session_ids.is_empty() {
            trimmed.session_ids.pop();
        } else if !trimmed.pending_approval_ids.is_empty() {
            trimmed.pending_approval_ids.pop();
        } else {
            return Err(ContractErrorCategory::InternalUnavailable);
        }
    };

    if json_bytes.is_empty() || json_bytes.len() > ATTENTION_DIGEST_MAX_JSON_BYTES {
        return Err(ContractErrorCategory::InternalUnavailable);
    }
    let json_len_u16 =
        u16::try_from(json_bytes.len()).map_err(|_| ContractErrorCategory::InternalUnavailable)?;

    let mut padded = Zeroizing::new([0_u8; ATTENTION_DIGEST_PADDED_BYTES]);
    padded[..2].copy_from_slice(&json_len_u16.to_be_bytes());
    padded[2..2 + json_bytes.len()].copy_from_slice(&json_bytes);
    Ok(padded)
}

/// 对明文进行 256B 定长填充、AAD 绑定并使用已校验的 65 字节未压缩 P-256 SEC1 HPKE 公钥执行 Base Mode 加密封装。
///
/// # Errors
///
/// - `urgency == AttentionUrgency::Unknown` 或 SEC1 公钥字节非法返回 [`ContractErrorCategory::InvalidRequest`]；
/// - 底层 HPKE 加密封装异常返回 [`ContractErrorCategory::InternalUnavailable`]。
pub fn seal_attention_digest_envelope_sec1(
    node_id: &str,
    push_target_id: &str,
    hpke_public_key_sec1: &[u8],
    revision: u64,
    urgency: AttentionUrgency,
    plaintext: &AttentionDigestPlaintext,
) -> Result<AttentionDigestEnvelope, ContractErrorCategory> {
    if hpke_public_key_sec1.len() != HPKE_P256_ENCAPPED_KEY_BYTES || hpke_public_key_sec1[0] != 0x04
    {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    let aad = build_attention_digest_aad(node_id, push_target_id, revision, urgency)?;
    let pk_recip = <DhP256HkdfSha256 as KemTrait>::PublicKey::from_bytes(hpke_public_key_sec1)
        .map_err(|_| ContractErrorCategory::InvalidRequest)?;

    let padded = encode_padded_digest_plaintext(plaintext)?;
    let (encapped_key, ct) = single_shot_seal::<ChaCha20Poly1305, HkdfSha256, DhP256HkdfSha256>(
        &OpModeS::Base,
        &pk_recip,
        ATTENTION_DIGEST_HPKE_INFO,
        &*padded,
        &aad,
    )
    .map_err(|_| ContractErrorCategory::InternalUnavailable)?;

    let enc_bytes = encapped_key.to_bytes();
    if enc_bytes.len() != HPKE_P256_ENCAPPED_KEY_BYTES
        || ct.len() != ATTENTION_DIGEST_PADDED_BYTES + CHACHA20_POLY1305_TAG_BYTES
    {
        return Err(ContractErrorCategory::InternalUnavailable);
    }
    let mut sealed = Vec::with_capacity(ATTENTION_DIGEST_CIPHERTEXT_RAW_BYTES);
    sealed.extend_from_slice(&enc_bytes);
    sealed.extend_from_slice(&ct);
    let ciphertext = URL_SAFE_NO_PAD.encode(&sealed);
    if ciphertext.len() != ATTENTION_DIGEST_CIPHERTEXT_B64_CHARS {
        return Err(ContractErrorCategory::InternalUnavailable);
    }

    Ok(AttentionDigestEnvelope {
        push_target_id: push_target_id.to_owned(),
        notification_id: format!("att:{push_target_id}:{revision}"),
        revision,
        urgency,
        ciphertext,
    })
}

/// 对明文进行 256B 定长填充、AAD 绑定并使用标准 Base64 编码的未压缩 P-256 HPKE 公钥执行加密封装。
///
/// # Errors
///
/// - `urgency == AttentionUrgency::Unknown` 或公钥不合法返回 [`ContractErrorCategory::InvalidRequest`]；
/// - 底层 HPKE 加密封装异常返回 [`ContractErrorCategory::InternalUnavailable`]。
pub fn seal_attention_digest_envelope(
    node_id: &str,
    push_target_id: &str,
    hpke_public_key_b64: &str,
    revision: u64,
    urgency: AttentionUrgency,
    plaintext: &AttentionDigestPlaintext,
) -> Result<AttentionDigestEnvelope, ContractErrorCategory> {
    let (pk_raw, _) = decode_and_validate_p256_hpke_public_key_b64(hpke_public_key_b64)?;
    seal_attention_digest_envelope_sec1(
        node_id,
        push_target_id,
        &pk_raw,
        revision,
        urgency,
        plaintext,
    )
}

/// 接收端校验 AAD、解密 HPKE 密文并严格检查 256B 定长填充结构（供控制面单测与宿主端到端真解密验证共用）。
///
/// # Errors
///
/// 当外层 `urgency == Unknown`、密文长度非法、AEAD 认证失败、填充长度/尾部零填充非法或 JSON 损坏时返回协议错误。
pub fn open_attention_digest_envelope(
    node_id: &str,
    sk_recip: &<DhP256HkdfSha256 as KemTrait>::PrivateKey,
    envelope: &AttentionDigestEnvelope,
) -> Result<AttentionDigestPlaintext, ContractErrorCategory> {
    let aad = build_attention_digest_aad(
        node_id,
        &envelope.push_target_id,
        envelope.revision,
        envelope.urgency,
    )?;
    let raw = URL_SAFE_NO_PAD
        .decode(envelope.ciphertext.as_bytes())
        .map_err(|_| ContractErrorCategory::InvalidRequest)?;
    if raw.len() != ATTENTION_DIGEST_CIPHERTEXT_RAW_BYTES {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    let encapped_key = <DhP256HkdfSha256 as KemTrait>::EncappedKey::from_bytes(
        &raw[..HPKE_P256_ENCAPPED_KEY_BYTES],
    )
    .map_err(|_| ContractErrorCategory::InvalidRequest)?;

    let decrypted = Zeroizing::new(
        single_shot_open::<ChaCha20Poly1305, HkdfSha256, DhP256HkdfSha256>(
            &OpModeR::Base,
            sk_recip,
            &encapped_key,
            ATTENTION_DIGEST_HPKE_INFO,
            &raw[HPKE_P256_ENCAPPED_KEY_BYTES..],
            &aad,
        )
        .map_err(|_| ContractErrorCategory::Unauthorized)?,
    );
    if decrypted.len() != ATTENTION_DIGEST_PADDED_BYTES {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    let json_len = usize::from(u16::from_be_bytes([decrypted[0], decrypted[1]]));
    if json_len == 0 || json_len > ATTENTION_DIGEST_MAX_JSON_BYTES {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    if decrypted[2 + json_len..].iter().any(|&b| b != 0) {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    serde_json::from_slice(&decrypted[2..2 + json_len])
        .map_err(|_| ContractErrorCategory::InvalidRequest)
}

#[cfg(test)]
mod tests {
    use base64::engine::general_purpose::STANDARD;

    use super::*;

    #[test]
    fn hpke_digest_constant_size_trimming_and_aad_tamper_matrix() {
        let (sk_a, pk_a) = DhP256HkdfSha256::derive_keypair(&[0x11_u8; 32]);
        let (sk_b, _pk_b) = DhP256HkdfSha256::derive_keypair(&[0x22_u8; 32]);
        let pk_a_b64 = STANDARD.encode(pk_a.to_bytes());

        // 短明文与超长明文（>254B）必须产出严格一致的 337B / 450 字符密文
        let short_pt = AttentionDigestPlaintext {
            schema_version: 1,
            pending_approval_count: 1,
            failed_run_count: 0,
            pending_approval_ids: vec!["appr-1".to_owned()],
            session_ids: vec!["sess-1".to_owned()],
            generated_at_ms: 1_796_500_000_000,
        };
        let long_pt = AttentionDigestPlaintext {
            schema_version: 1,
            pending_approval_count: 15,
            failed_run_count: 2,
            pending_approval_ids: (0..15)
                .map(|i| format!("approval-very-long-{i:04}"))
                .collect(),
            session_ids: (0..15)
                .map(|i| format!("session-very-long-{i:04}"))
                .collect(),
            generated_at_ms: 1_796_500_000_123,
        };

        let env_short = seal_attention_digest_envelope(
            "node-hpke-1",
            "pt_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            &pk_a_b64,
            1,
            AttentionUrgency::Alert,
            &short_pt,
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
        let env_long = seal_attention_digest_envelope(
            "node-hpke-1",
            "pt_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            &pk_a_b64,
            2,
            AttentionUrgency::Silent,
            &long_pt,
        )
        .unwrap_or_else(|e| panic!("{e:?}"));

        assert_eq!(
            env_short.ciphertext.len(),
            ATTENTION_DIGEST_CIPHERTEXT_B64_CHARS
        );
        assert_eq!(
            env_long.ciphertext.len(),
            ATTENTION_DIGEST_CIPHERTEXT_B64_CHARS
        );
        assert_eq!(
            URL_SAFE_NO_PAD
                .decode(&env_short.ciphertext)
                .unwrap_or_default()
                .len(),
            ATTENTION_DIGEST_CIPHERTEXT_RAW_BYTES
        );
        assert_eq!(
            URL_SAFE_NO_PAD
                .decode(&env_long.ciphertext)
                .unwrap_or_default()
                .len(),
            ATTENTION_DIGEST_CIPHERTEXT_RAW_BYTES
        );

        let dec_short = open_attention_digest_envelope("node-hpke-1", &sk_a, &env_short)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(dec_short, short_pt);

        let dec_long = open_attention_digest_envelope("node-hpke-1", &sk_a, &env_long)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(dec_long.pending_approval_count, 15);
        assert_eq!(dec_long.failed_run_count, 2);
        assert!(serde_json::to_vec(&dec_long).unwrap_or_default().len() <= 254);

        assert_aad_and_key_mismatch_rejected(&sk_a, &sk_b, &pk_a_b64, &short_pt, &env_short);
    }

    fn assert_aad_and_key_mismatch_rejected(
        sk_a: &<DhP256HkdfSha256 as KemTrait>::PrivateKey,
        sk_b: &<DhP256HkdfSha256 as KemTrait>::PrivateKey,
        pk_a_b64: &str,
        short_pt: &AttentionDigestPlaintext,
        env_short: &AttentionDigestEnvelope,
    ) {
        let mut tampered_urgency = env_short.clone();
        tampered_urgency.urgency = AttentionUrgency::Silent;
        assert_eq!(
            open_attention_digest_envelope("node-hpke-1", sk_a, &tampered_urgency).err(),
            Some(ContractErrorCategory::Unauthorized)
        );

        let mut tampered_rev = env_short.clone();
        tampered_rev.revision += 1;
        assert_eq!(
            open_attention_digest_envelope("node-hpke-1", sk_a, &tampered_rev).err(),
            Some(ContractErrorCategory::Unauthorized)
        );

        let mut tampered_pt = env_short.clone();
        tampered_pt.push_target_id = "pt_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_owned();
        assert_eq!(
            open_attention_digest_envelope("node-hpke-1", sk_a, &tampered_pt).err(),
            Some(ContractErrorCategory::Unauthorized)
        );

        assert_eq!(
            open_attention_digest_envelope("node-other", sk_a, env_short).err(),
            Some(ContractErrorCategory::Unauthorized)
        );
        assert_eq!(
            open_attention_digest_envelope("node-hpke-1", sk_b, env_short).err(),
            Some(ContractErrorCategory::Unauthorized)
        );

        assert_eq!(
            seal_attention_digest_envelope(
                "node-hpke-1",
                "pt_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                pk_a_b64,
                3,
                AttentionUrgency::Unknown,
                short_pt,
            )
            .err(),
            Some(ContractErrorCategory::InvalidRequest)
        );
    }
}
