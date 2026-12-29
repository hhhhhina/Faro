use base64::{engine::general_purpose::STANDARD as B64_STANDARD, Engine as _};
use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    ChaCha20Poly1305, Key, Nonce,
};
use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::db::DidaDb;
use crate::error::{DidaError, Result};
use crate::sync::webdav::{
    WEBDAV_EXCLUDED_SEQS_META_KEY, WEBDAV_INGESTED_CHUNKS_META_KEY, WEBDAV_PEER_ID,
};

pub const SYNC_VAULT_KEY_META_KEY: &str = "sync_vault_key";
const ENVELOPE_VERSION: u8 = 1;
const NONCE_LEN: usize = 12;
const KEY_LEN: usize = 32;
const CHECKSUM_LEN: usize = 2;
const RECOVERY_PREFIX: &str = "DIDA1";
const RECOVERY_B32_LEN: usize = 55;
const BASE32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

#[derive(Clone, PartialEq, Eq)]
pub struct VaultKey([u8; KEY_LEN]);

impl Drop for VaultKey {
    fn drop(&mut self) {
        for byte in &mut self.0 {
            // SAFETY: `byte` is a valid, aligned, mutable reference to an element of `self.0`.
            unsafe {
                std::ptr::write_volatile(byte, 0);
            }
        }
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    }
}

impl std::fmt::Debug for VaultKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "VaultKey([REDACTED; fp={}])", self.fingerprint())
    }
}

impl VaultKey {
    pub fn generate() -> Result<Self> {
        let mut bytes = [0u8; KEY_LEN];
        getrandom::fill(&mut bytes).map_err(|e| DidaError::Sync(format!("csprng error: {e}")))?;
        Ok(Self(bytes))
    }

    pub fn from_bytes(bytes: [u8; KEY_LEN]) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; KEY_LEN] {
        &self.0
    }

    pub fn to_base64(&self) -> String {
        B64_STANDARD.encode(self.0)
    }

    pub fn from_base64(s: &str) -> Result<Self> {
        let decoded = B64_STANDARD
            .decode(s.trim())
            .map_err(|e| DidaError::Validation(format!("invalid vault key base64: {e}")))?;
        let bytes: [u8; KEY_LEN] = decoded
            .try_into()
            .map_err(|_| DidaError::Validation("vault key must be exactly 32 bytes".into()))?;
        Ok(Self(bytes))
    }

    pub fn fingerprint(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(b"dida-vault-fp:");
        hasher.update(self.0);
        let digest = hasher.finalize();
        let hex = hex_encode_upper(&digest[..6]);
        format!("{}-{}-{}", &hex[0..4], &hex[4..8], &hex[8..12])
    }

    pub fn to_recovery_code(&self) -> String {
        let checksum = Sha256::digest(self.0);
        let mut payload = [0u8; KEY_LEN + CHECKSUM_LEN];
        payload[..KEY_LEN].copy_from_slice(&self.0);
        payload[KEY_LEN..].copy_from_slice(&checksum[..CHECKSUM_LEN]);

        let b32 = base32_encode_nopad(&payload);
        let mut out = String::with_capacity(RECOVERY_PREFIX.len() + 1 + b32.len() + b32.len() / 4);
        out.push_str(RECOVERY_PREFIX);
        for (idx, ch) in b32.chars().enumerate() {
            if idx % 4 == 0 {
                out.push('-');
            }
            out.push(ch);
        }
        out
    }

    pub fn from_recovery_code(code: &str) -> Result<Self> {
        let cleaned: String = code
            .chars()
            .filter(|c| !c.is_ascii_whitespace() && *c != '-')
            .map(|c| c.to_ascii_uppercase())
            .collect();

        let b32 = cleaned
            .strip_prefix(RECOVERY_PREFIX)
            .ok_or_else(|| DidaError::Validation("invalid recovery code prefix".into()))?;
        if b32.len() != RECOVERY_B32_LEN {
            return Err(DidaError::Validation(format!(
                "invalid recovery code length: expected {RECOVERY_B32_LEN} base32 chars"
            )));
        }

        let payload = base32_decode_nopad(b32)?;
        if payload.len() != KEY_LEN + CHECKSUM_LEN {
            return Err(DidaError::Validation(
                "invalid decoded recovery code length".into(),
            ));
        }

        let mut key_bytes = [0u8; KEY_LEN];
        key_bytes.copy_from_slice(&payload[..KEY_LEN]);
        let expected_checksum = Sha256::digest(key_bytes);
        if !constant_time_eq(&payload[KEY_LEN..], &expected_checksum[..CHECKSUM_LEN]) {
            return Err(DidaError::Validation(
                "invalid recovery code checksum".into(),
            ));
        }

        Ok(Self(key_bytes))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncryptedEnvelope {
    pub version: u8,
    pub nonce_b64: String,
    pub ciphertext_b64: String,
    pub aad: String,
}

pub struct VaultCrypto;

impl VaultCrypto {
    pub fn ensure_vault_key(db: &DidaDb) -> Result<VaultKey> {
        db.with_immediate_tx(|tx| {
            let existing: Option<String> = tx
                .query_row(
                    "SELECT value FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
                    [SYNC_VAULT_KEY_META_KEY],
                    |row| row.get(0),
                )
                .optional()?;

            if let Some(raw) = existing {
                return VaultKey::from_base64(&raw);
            }

            let generated = VaultKey::generate()?;
            let now = Utc::now().timestamp_millis();
            // Device-local secret: never emit sync_ops or allocate HLC timestamps.
            tx.execute(
                "INSERT INTO app_meta (key, value, created_at, updated_at, deleted_at)
                 VALUES (?1, ?2, ?3, ?3, NULL)
                 ON CONFLICT(key) DO UPDATE SET
                     value = excluded.value,
                     updated_at = excluded.updated_at,
                     deleted_at = NULL",
                params![SYNC_VAULT_KEY_META_KEY, generated.to_base64(), now],
            )?;
            Ok(generated)
        })
    }

    pub fn set_vault_key(db: &DidaDb, key: &VaultKey) -> Result<()> {
        let now = Utc::now().timestamp_millis();
        let encoded = key.to_base64();
        db.with_immediate_tx(|tx| {
            let existing: Option<String> = tx
                .query_row(
                    "SELECT value FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
                    [SYNC_VAULT_KEY_META_KEY],
                    |row| row.get(0),
                )
                .optional()?;

            // Device-local secret: never emit sync_ops or allocate HLC timestamps.
            tx.execute(
                "INSERT INTO app_meta (key, value, created_at, updated_at, deleted_at)
                 VALUES (?1, ?2, ?3, ?3, NULL)
                 ON CONFLICT(key) DO UPDATE SET
                     value = excluded.value,
                     updated_at = excluded.updated_at,
                     deleted_at = NULL",
                params![SYNC_VAULT_KEY_META_KEY, encoded, now],
            )?;

            if existing.as_deref() != Some(encoded.as_str()) {
                // Switching to a different vault key invalidates previous WebDAV chunk/cursor state.
                tx.execute(
                    "DELETE FROM app_meta WHERE key IN (?1, ?2)",
                    params![WEBDAV_INGESTED_CHUNKS_META_KEY, WEBDAV_EXCLUDED_SEQS_META_KEY],
                )?;
                tx.execute(
                    "UPDATE sync_peers
                     SET last_pushed_seq = 0, last_error = NULL
                     WHERE peer_id = ?1",
                    [WEBDAV_PEER_ID],
                )?;
            }
            Ok(())
        })
    }

    pub fn encrypt_bytes(key: &VaultKey, aad: &str, plaintext: &[u8]) -> Result<EncryptedEnvelope> {
        let mut nonce_bytes = [0u8; NONCE_LEN];
        getrandom::fill(&mut nonce_bytes)
            .map_err(|e| DidaError::Sync(format!("csprng error: {e}")))?;

        let cipher = ChaCha20Poly1305::new(Key::from_slice(key.as_bytes()));
        let ciphertext = cipher
            .encrypt(
                Nonce::from_slice(&nonce_bytes),
                Payload {
                    msg: plaintext,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|e| DidaError::Sync(format!("encryption failed: {e}")))?;

        Ok(EncryptedEnvelope {
            version: ENVELOPE_VERSION,
            nonce_b64: B64_STANDARD.encode(nonce_bytes),
            ciphertext_b64: B64_STANDARD.encode(ciphertext),
            aad: aad.to_string(),
        })
    }

    pub fn decrypt_bytes(
        key: &VaultKey,
        expected_aad: &str,
        env: &EncryptedEnvelope,
    ) -> Result<Vec<u8>> {
        if env.version != ENVELOPE_VERSION {
            return Err(DidaError::Sync(format!(
                "unsupported envelope version: {}",
                env.version
            )));
        }
        if env.aad != expected_aad {
            return Err(DidaError::Sync("envelope AAD mismatch".into()));
        }

        let nonce = B64_STANDARD
            .decode(env.nonce_b64.trim())
            .map_err(|e| DidaError::Sync(format!("invalid envelope nonce base64: {e}")))?;
        if nonce.len() != NONCE_LEN {
            return Err(DidaError::Sync(format!(
                "invalid envelope nonce length: expected {NONCE_LEN}, got {}",
                nonce.len()
            )));
        }

        let ciphertext = B64_STANDARD
            .decode(env.ciphertext_b64.trim())
            .map_err(|e| DidaError::Sync(format!("invalid envelope ciphertext base64: {e}")))?;

        let cipher = ChaCha20Poly1305::new(Key::from_slice(key.as_bytes()));
        cipher
            .decrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: &ciphertext,
                    aad: expected_aad.as_bytes(),
                },
            )
            .map_err(|_| {
                DidaError::Sync("decryption failed: authentication tag mismatch".into())
            })
    }

    pub fn encrypt_json<T: Serialize>(
        key: &VaultKey,
        aad: &str,
        value: &T,
    ) -> Result<EncryptedEnvelope> {
        let plaintext = serde_json::to_vec(value)
            .map_err(|e| DidaError::Sync(format!("json serialization failed: {e}")))?;
        Self::encrypt_bytes(key, aad, &plaintext)
    }

    pub fn decrypt_json<T: DeserializeOwned>(
        key: &VaultKey,
        expected_aad: &str,
        env: &EncryptedEnvelope,
    ) -> Result<T> {
        let plaintext = Self::decrypt_bytes(key, expected_aad, env)?;
        serde_json::from_slice(&plaintext)
            .map_err(|e| DidaError::Sync(format!("json deserialization failed: {e}")))
    }
}

pub fn hash_token_sha256(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    hex_encode_lower(&digest)
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= std::hint::black_box(x ^ y);
    }
    std::hint::black_box(diff) == 0
}

pub fn generate_random_hex(bytes: usize) -> Result<String> {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).map_err(|e| DidaError::Sync(format!("csprng error: {e}")))?;
    Ok(hex_encode_lower(&buf))
}

fn hex_encode_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn hex_encode_upper(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn base32_encode_nopad(data: &[u8]) -> String {
    let mut out = String::with_capacity((data.len() * 8 + 4) / 5);
    let mut buffer: u32 = 0;
    let mut bits_left: u32 = 0;

    for &byte in data {
        buffer = (buffer << 8) | u32::from(byte);
        bits_left += 8;
        while bits_left >= 5 {
            bits_left -= 5;
            let idx = ((buffer >> bits_left) & 0x1f) as usize;
            out.push(BASE32_ALPHABET[idx] as char);
        }
    }
    if bits_left > 0 {
        let idx = ((buffer << (5 - bits_left)) & 0x1f) as usize;
        out.push(BASE32_ALPHABET[idx] as char);
    }
    out
}

fn base32_decode_nopad(input: &str) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 5 / 8);
    let mut buffer: u32 = 0;
    let mut bits_left: u32 = 0;

    for byte in input.bytes() {
        let val: u32 = match byte {
            b'A'..=b'Z' => u32::from(byte - b'A'),
            b'2'..=b'7' => u32::from(byte - b'2' + 26),
            _ => {
                return Err(DidaError::Validation(format!(
                    "invalid base32 character '{}' in recovery code",
                    byte as char
                )));
            }
        };
        buffer = (buffer << 5) | val;
        bits_left += 5;
        if bits_left >= 8 {
            bits_left -= 8;
            out.push(((buffer >> bits_left) & 0xff) as u8);
            buffer &= (1 << bits_left) - 1;
        }
    }
    if bits_left > 0 && buffer != 0 {
        return Err(DidaError::Validation(
            "invalid non-zero padding bits in recovery code".into(),
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::DidaError;
    use serde_json::json;

    #[test]
    fn vault_key_recovery_code_roundtrips_and_rejects_typos() {
        let key = VaultKey::generate().unwrap();
        let code = key.to_recovery_code();
        assert!(code.starts_with("DIDA1-"), "unexpected code prefix: {code}");

        // Exact roundtrip
        let parsed = VaultKey::from_recovery_code(&code).unwrap();
        assert_eq!(parsed.as_bytes(), key.as_bytes());
        assert_eq!(parsed.fingerprint(), key.fingerprint());

        // Fingerprint format: XXXX-XXXX-XXXX (12 uppercase hex chars + 2 dashes)
        let fp = key.fingerprint();
        assert_eq!(fp.len(), 14);
        assert_eq!(fp.as_bytes()[4], b'-');
        assert_eq!(fp.as_bytes()[9], b'-');

        // Base64 roundtrip
        let b64 = key.to_base64();
        assert_eq!(VaultKey::from_base64(&b64).unwrap(), key);

        // Accepts lowercase, spaces, missing dashes
        let relaxed = code.to_lowercase().replace('-', " ");
        assert_eq!(VaultKey::from_recovery_code(&relaxed).unwrap(), key);
        let compact = code.replace('-', "");
        assert_eq!(VaultKey::from_recovery_code(&compact).unwrap(), key);

        // Rejects bad prefix
        let bad_prefix = code.replacen("DIDA1-", "DIDA2-", 1);
        assert!(matches!(
            VaultKey::from_recovery_code(&bad_prefix),
            Err(DidaError::Validation(_))
        ));

        // Rejects truncated code
        let truncated = &code[..code.len() - 1];
        assert!(matches!(
            VaultKey::from_recovery_code(truncated),
            Err(DidaError::Validation(_))
        ));

        // Rejects invalid Base32 character
        let mut bad_char = code.clone();
        bad_char.pop();
        bad_char.push('1');
        assert!(matches!(
            VaultKey::from_recovery_code(&bad_char),
            Err(DidaError::Validation(_))
        ));

        // Rejects single-character checksum typo in valid Base32 alphabet
        let mut flipped = code.into_bytes();
        let last_idx = flipped.len() - 1;
        flipped[last_idx] = if flipped[last_idx] == b'A' { b'B' } else { b'A' };
        let flipped = String::from_utf8(flipped).unwrap();
        assert!(matches!(
            VaultKey::from_recovery_code(&flipped),
            Err(DidaError::Validation(_))
        ));

        // Also reject typo in key payload position
        let mut mid_flipped = parsed.to_recovery_code().into_bytes();
        mid_flipped[7] = if mid_flipped[7] == b'A' { b'B' } else { b'A' };
        let mid_flipped = String::from_utf8(mid_flipped).unwrap();
        assert!(matches!(
            VaultKey::from_recovery_code(&mid_flipped),
            Err(DidaError::Validation(_))
        ));
    }

    #[test]
    fn aead_roundtrip_and_rejects_tampered_ciphertext_wrong_key_or_wrong_aad() {
        let key1 = VaultKey::generate().unwrap();
        let key2 = VaultKey::generate().unwrap();
        let payload = json!({ "op_id": "op-1", "title": "Buy milk" });
        let aad = "dida-sync:v1:webdav-chunk:dev-a:1";

        let env1 = VaultCrypto::encrypt_json(&key1, aad, &payload).unwrap();
        let env2 = VaultCrypto::encrypt_json(&key1, aad, &payload).unwrap();
        assert_eq!(env1.version, 1);
        assert_eq!(env1.aad, aad);
        assert_ne!(env1.nonce_b64, env2.nonce_b64, "nonces must be fresh random");

        let decrypted: serde_json::Value = VaultCrypto::decrypt_json(&key1, aad, &env1).unwrap();
        assert_eq!(decrypted, payload);

        // Wrong key
        assert!(VaultCrypto::decrypt_json::<serde_json::Value>(&key2, aad, &env1).is_err());

        // Wrong expected AAD
        assert!(
            VaultCrypto::decrypt_json::<serde_json::Value>(&key1, "dida-sync:v1:other", &env1)
                .is_err()
        );

        // Unsupported version
        let mut wrong_ver = env1.clone();
        wrong_ver.version = 2;
        assert!(VaultCrypto::decrypt_json::<serde_json::Value>(&key1, aad, &wrong_ver).is_err());

        // Tampered ciphertext (flip one decoded byte cleanly)
        let mut tampered = env1.clone();
        let mut raw_ct = B64_STANDARD.decode(&tampered.ciphertext_b64).unwrap();
        let mid = raw_ct.len() / 2;
        raw_ct[mid] ^= 0x01;
        tampered.ciphertext_b64 = B64_STANDARD.encode(raw_ct);
        assert!(VaultCrypto::decrypt_bytes(&key1, aad, &tampered).is_err());

        // Helpers sanity
        assert_eq!(hash_token_sha256("secret").len(), 64);
        assert_eq!(hash_token_sha256("secret"), hash_token_sha256("secret"));
        assert_ne!(hash_token_sha256("secret"), hash_token_sha256("secret2"));
        assert!(constant_time_eq(b"abcdef", b"abcdef"));
        assert!(!constant_time_eq(b"abcdef", b"abcdeg"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
        let hex = generate_random_hex(16).unwrap();
        assert_eq!(hex.len(), 32);
        assert!(hex.bytes().all(|b| b.is_ascii_hexdigit()));
    }

    #[test]
    fn vault_key_storage_never_emits_sync_ops_or_advances_hlc() {
        let db = DidaDb::open_in_memory().unwrap();
        let hlc_before = db.current_hlc();

        let key1 = VaultCrypto::ensure_vault_key(&db).unwrap();
        let key2 = VaultCrypto::ensure_vault_key(&db).unwrap();
        assert_eq!(key1, key2);

        let replacement = VaultKey::generate().unwrap();
        VaultCrypto::set_vault_key(&db, &replacement).unwrap();
        let loaded = VaultCrypto::ensure_vault_key(&db).unwrap();
        assert_eq!(loaded, replacement);

        assert_eq!(db.current_hlc(), hlc_before);
        let op_count: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(op_count, 0);
        let clock_count: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_field_clocks", [], |r| r.get(0))
            .unwrap();
        assert_eq!(clock_count, 0);

        let stored: String = db
            .conn()
            .query_row(
                "SELECT value FROM app_meta WHERE key = ?1",
                [SYNC_VAULT_KEY_META_KEY],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(stored, replacement.to_base64());
    }
}
