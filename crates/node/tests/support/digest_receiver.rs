//! 仅供测试接收端检查通知密文，生产节点不持有接收私钥。
use super::hpke_digest::{
    ATTENTION_DIGEST_CIPHERTEXT_RAW_BYTES, ATTENTION_DIGEST_HPKE_INFO,
    ATTENTION_DIGEST_MAX_JSON_BYTES, ATTENTION_DIGEST_PADDED_BYTES, build_attention_digest_aad,
};
use auriga_protocol::{AttentionDigestEnvelope, AttentionDigestPlaintext, ContractErrorCategory};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use hpke::{
    Deserializable as _, Kem as KemTrait, OpModeR, aead::ChaCha20Poly1305, kdf::HkdfSha256,
    kem::DhP256HkdfSha256, single_shot_open,
};
use zeroize::Zeroizing;
const HPKE_P256_ENCAPPED_KEY_BYTES: usize = 65;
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
