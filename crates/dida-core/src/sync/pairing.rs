use std::sync::Mutex;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::Utc;
use qrcode::{render::svg, render::unicode, QrCode};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::db::DidaDb;
use crate::error::{DidaError, Result};
use crate::sync::crypto::{
    constant_time_eq, generate_random_hex, hash_token_sha256, EncryptedEnvelope, VaultCrypto,
    VaultKey,
};

pub const MAX_PAIRING_ATTEMPTS: u32 = 5;
pub const DEFAULT_PAIRING_TTL_MS: i64 = 5 * 60 * 1000;
pub const PAIR_AAD: &str = "lan:pair";
pub const PAIR_REQ_AAD: &str = "lan:pair:req";
pub const PAIR_RESP_AAD_PREFIX: &str = "lan:pair:resp:";
const MANUAL_PAIRING_KDF_ROUNDS: u32 = 100_000;

pub fn pair_resp_aad(client_nonce: &str) -> String {
    format!("{PAIR_RESP_AAD_PREFIX}{client_nonce}")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairedDevice {
    pub device_id: String,
    pub device_name: String,
    pub platform: String,
    pub paired_at: i64,
    pub last_seen_at: Option<i64>,
    pub last_sync_seq: i64,
    pub revoked_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingSessionPublic {
    pub session_id: String,
    pub code_6: String,
    pub host_device_id: String,
    pub host_name: String,
    pub host_addresses: Vec<String>,
    pub port: u16,
    pub expires_at_ms: i64,
    pub qr_payload: String,
    pub qr_svg: String,
    pub qr_ascii: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingRedeemInner {
    pub device_id: String,
    pub device_name: String,
    pub platform: String,
    pub client_nonce: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairingRedeemRequest {
    pub uses_secret: bool,
    pub encrypted_request: EncryptedEnvelope,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairingRedeemResponse {
    pub host_device_id: String,
    pub encrypted_bundle: EncryptedEnvelope,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct PairingBundle {
    pub device_token: String,
    pub vault_key_b64: String,
    pub host_device_id: String,
}

impl std::fmt::Debug for PairingBundle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairingBundle")
            .field("device_token", &"[REDACTED]")
            .field("vault_key_b64", &"[REDACTED]")
            .field("host_device_id", &self.host_device_id)
            .finish()
    }
}

pub fn derive_pairing_key(host_device_id: &str, code_6: &str, secret: Option<&str>) -> VaultKey {
    match secret {
        Some(s) => {
            let mut hasher = Sha256::new();
            hasher.update(b"didalike-pair-v1:");
            hasher.update(host_device_id.as_bytes());
            hasher.update(b":");
            hasher.update(code_6.as_bytes());
            hasher.update(b":");
            hasher.update(s.as_bytes());
            let digest = hasher.finalize();
            let mut bytes = [0u8; 32];
            bytes.copy_from_slice(&digest);
            VaultKey::from_bytes(bytes)
        }
        None => {
            let mut salt_hasher = Sha256::new();
            salt_hasher.update(b"didalike-pair-v1-manual-salt:");
            salt_hasher.update(host_device_id.as_bytes());
            let salt = salt_hasher.finalize();

            let mut init = Sha256::new();
            init.update(b"didalike-pair-v1-manual:");
            init.update(host_device_id.as_bytes());
            init.update(b":");
            init.update(code_6.as_bytes());
            let mut state: [u8; 32] = init.finalize().into();

            for round in 0..MANUAL_PAIRING_KDF_ROUNDS {
                let mut hasher = Sha256::new();
                hasher.update(state);
                hasher.update(salt);
                hasher.update(round.to_be_bytes());
                state = hasher.finalize().into();
            }
            VaultKey::from_bytes(state)
        }
    }
}

pub struct DeviceRegistry;

impl DeviceRegistry {
    pub fn list_devices(db: &DidaDb, include_revoked: bool) -> Result<Vec<PairedDevice>> {
        let conn = db.conn();
        let sql = if include_revoked {
            "SELECT device_id, device_name, platform, paired_at, last_seen_at, last_sync_seq, revoked_at
             FROM sync_paired_devices
             ORDER BY paired_at ASC, device_id ASC"
        } else {
            "SELECT device_id, device_name, platform, paired_at, last_seen_at, last_sync_seq, revoked_at
             FROM sync_paired_devices
             WHERE revoked_at IS NULL
             ORDER BY paired_at ASC, device_id ASC"
        };
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt
            .query_map([], map_paired_device)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn revoke_device(db: &DidaDb, device_id: &str) -> Result<bool> {
        let now = Utc::now().timestamp_millis();
        // Device-local table: never emits sync_ops or advances HLC.
        let changed = db.conn().execute(
            "UPDATE sync_paired_devices
             SET revoked_at = ?2
             WHERE device_id = ?1 AND revoked_at IS NULL",
            params![device_id, now],
        )?;
        Ok(changed > 0)
    }

    pub fn verify_device(db: &DidaDb, device_id: &str, token: &str) -> Result<PairedDevice> {
        let trimmed_id = device_id.trim();
        let trimmed_token = token.trim();
        if trimmed_id.is_empty() || trimmed_token.is_empty() {
            return Err(DidaError::Unauthorized("missing device credentials".into()));
        }

        let row: Option<(PairedDevice, String)> = db
            .conn()
            .query_row(
                "SELECT device_id, device_name, platform, paired_at, last_seen_at, last_sync_seq, revoked_at, token_hash
                 FROM sync_paired_devices
                 WHERE device_id = ?1",
                [trimmed_id],
                |r| {
                    Ok((
                        map_paired_device(r)?,
                        r.get::<_, String>(7)?,
                    ))
                },
            )
            .optional()?;

        let Some((device, stored_hash)) = row else {
            return Err(DidaError::Unauthorized("unknown paired device".into()));
        };
        if device.revoked_at.is_some() {
            return Err(DidaError::Unauthorized("paired device has been revoked".into()));
        }

        let computed = hash_token_sha256(trimmed_token);
        if !constant_time_eq(computed.as_bytes(), stored_hash.as_bytes()) {
            return Err(DidaError::Unauthorized("invalid device token".into()));
        }
        Ok(device)
    }

    pub fn touch_device_seen(db: &DidaDb, device_id: &str, last_sync_seq: i64) -> Result<()> {
        let now = Utc::now().timestamp_millis();
        // Device-local table: never emits sync_ops or advances HLC.
        db.conn().execute(
            "UPDATE sync_paired_devices
             SET last_seen_at = ?2,
                 last_sync_seq = MAX(last_sync_seq, ?3)
             WHERE device_id = ?1",
            params![device_id, now, last_sync_seq],
        )?;
        Ok(())
    }

    pub fn is_device_active(db: &DidaDb, device_id: &str) -> Result<bool> {
        let active: Option<bool> = db
            .conn()
            .query_row(
                "SELECT revoked_at IS NULL FROM sync_paired_devices WHERE device_id = ?1",
                [device_id],
                |r| r.get::<_, i64>(0).map(|v| v != 0),
            )
            .optional()?;
        Ok(active.unwrap_or(false))
    }
}

struct ActivePairingSession {
    public: PairingSessionPublic,
    qr_pair_key: VaultKey,
    manual_pair_key: VaultKey,
    failed_attempts: u32,
}

pub struct PairingManager {
    session: Mutex<Option<ActivePairingSession>>,
}

impl Default for PairingManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PairingManager {
    pub fn new() -> Self {
        Self {
            session: Mutex::new(None),
        }
    }

    pub fn start_session(
        &self,
        host_device_id: &str,
        host_name: &str,
        host_addresses: Vec<String>,
        port: u16,
        ttl_ms: i64,
    ) -> Result<PairingSessionPublic> {
        if host_device_id.trim().is_empty() {
            return Err(DidaError::Validation("host_device_id cannot be empty".into()));
        }
        let ttl = if ttl_ms > 0 {
            ttl_ms
        } else {
            DEFAULT_PAIRING_TTL_MS
        };
        let addrs = if host_addresses.is_empty() {
            vec!["127.0.0.1".to_string()]
        } else {
            host_addresses
        };
        let first_ip = addrs[0].as_str();
        let session_id = generate_random_hex(12)?;
        let code_6 = generate_6digit_code()?;
        let mut secret_bytes = [0u8; 16];
        getrandom::fill(&mut secret_bytes)
            .map_err(|e| DidaError::Sync(format!("csprng error: {e}")))?;
        let secret_b64 = URL_SAFE_NO_PAD.encode(secret_bytes);
        let expires_at_ms = Utc::now().timestamp_millis() + ttl;

        let qr_payload = format!(
            "didalike://pair?v=1&host={}&port={port}&code={code_6}&secret={secret_b64}&hid={}&name={}",
            percent_encode(first_ip),
            percent_encode(host_device_id),
            percent_encode(host_name),
        );

        let qr = QrCode::new(qr_payload.as_bytes())
            .map_err(|e| DidaError::Sync(format!("failed to encode pairing QR: {e}")))?;
        let qr_svg = qr.render::<svg::Color>().min_dimensions(200, 200).build();
        let qr_ascii = qr.render::<unicode::Dense1x2>().build();

        let qr_pair_key = derive_pairing_key(host_device_id, &code_6, Some(&secret_b64));
        let manual_pair_key = derive_pairing_key(host_device_id, &code_6, None);

        let public = PairingSessionPublic {
            session_id,
            code_6,
            host_device_id: host_device_id.to_string(),
            host_name: host_name.to_string(),
            host_addresses: addrs,
            port,
            expires_at_ms,
            qr_payload,
            qr_svg,
            qr_ascii,
        };

        let mut guard = self.session.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some(ActivePairingSession {
            public: public.clone(),
            qr_pair_key,
            manual_pair_key,
            failed_attempts: 0,
        });
        Ok(public)
    }

    pub fn active_session(&self) -> Option<PairingSessionPublic> {
        let mut guard = self.session.lock().unwrap_or_else(|e| e.into_inner());
        let now = Utc::now().timestamp_millis();
        if let Some(active) = guard.as_ref() {
            if now > active.public.expires_at_ms {
                *guard = None;
                return None;
            }
            return Some(active.public.clone());
        }
        None
    }

    pub fn cancel_session(&self) {
        let mut guard = self.session.lock().unwrap_or_else(|e| e.into_inner());
        *guard = None;
    }

    pub fn redeem_pairing(
        &self,
        db: &DidaDb,
        req: PairingRedeemRequest,
    ) -> Result<PairingRedeemResponse> {
        let mut guard = self.session.lock().unwrap_or_else(|e| e.into_inner());
        let now = Utc::now().timestamp_millis();

        let Some(active) = guard.as_mut() else {
            return Err(DidaError::Unauthorized("no active pairing session".into()));
        };
        if now > active.public.expires_at_ms {
            *guard = None;
            return Err(DidaError::Unauthorized("pairing session expired".into()));
        }

        let pair_key = if req.uses_secret {
            &active.qr_pair_key
        } else {
            &active.manual_pair_key
        };

        let inner = match VaultCrypto::decrypt_json::<PairingRedeemInner>(
            pair_key,
            PAIR_REQ_AAD,
            &req.encrypted_request,
        ) {
            Ok(inner)
                if !inner.device_id.trim().is_empty()
                    && !inner.client_nonce.trim().is_empty() =>
            {
                inner
            }
            _ => {
                active.failed_attempts += 1;
                if active.failed_attempts >= MAX_PAIRING_ATTEMPTS {
                    *guard = None;
                    return Err(DidaError::Unauthorized(
                        "pairing session locked after maximum failed attempts".into(),
                    ));
                }
                return Err(DidaError::Unauthorized(
                    "invalid pairing code or secret".into(),
                ));
            }
        };

        let device_id = inner.device_id.trim();
        let client_nonce = inner.client_nonce.trim();
        let device_name = if inner.device_name.trim().is_empty() {
            "Unknown Device"
        } else {
            inner.device_name.trim()
        };
        let platform = if inner.platform.trim().is_empty() {
            "unknown"
        } else {
            inner.platform.trim()
        };

        let host_device_id = active.public.host_device_id.clone();
        let vault_key = VaultCrypto::ensure_vault_key(db)?;
        let device_token = generate_random_hex(32)?;
        let token_hash = hash_token_sha256(&device_token);

        let bundle = PairingBundle {
            device_token,
            vault_key_b64: vault_key.to_base64(),
            host_device_id: host_device_id.clone(),
        };
        let resp_aad = pair_resp_aad(client_nonce);
        let encrypted_bundle = VaultCrypto::encrypt_json(pair_key, &resp_aad, &bundle)?;

        // Device-local table: never emits sync_ops or advances HLC.
        db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO sync_paired_devices
                 (device_id, device_name, platform, token_hash, paired_at, last_seen_at, last_sync_seq, revoked_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5, 0, NULL)
                 ON CONFLICT(device_id) DO UPDATE SET
                     device_name = excluded.device_name,
                     platform = excluded.platform,
                     token_hash = excluded.token_hash,
                     paired_at = excluded.paired_at,
                     last_seen_at = excluded.last_seen_at,
                     last_sync_seq = 0,
                     revoked_at = NULL",
                params![device_id, device_name, platform, token_hash, now],
            )?;
            Ok(())
        })?;

        // Single-use session: consume immediately on successful pairing.
        *guard = None;

        Ok(PairingRedeemResponse {
            host_device_id,
            encrypted_bundle,
        })
    }
}

fn map_paired_device(row: &rusqlite::Row<'_>) -> rusqlite::Result<PairedDevice> {
    Ok(PairedDevice {
        device_id: row.get(0)?,
        device_name: row.get(1)?,
        platform: row.get(2)?,
        paired_at: row.get(3)?,
        last_seen_at: row.get(4)?,
        last_sync_seq: row.get(5)?,
        revoked_at: row.get(6)?,
    })
}

fn generate_6digit_code() -> Result<String> {
    const LIMIT: u32 = 4_294_000_000;
    loop {
        let mut buf = [0u8; 4];
        getrandom::fill(&mut buf).map_err(|e| DidaError::Sync(format!("csprng error: {e}")))?;
        let val = u32::from_be_bytes(buf);
        if val < LIMIT {
            return Ok(format!("{:06}", val % 1_000_000));
        }
    }
}

fn percent_encode(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0f) as usize] as char);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::crypto::VaultCrypto;

    fn make_encrypted_redeem(
        host_device_id: &str,
        code_6: &str,
        secret: Option<&str>,
        device_id: &str,
        device_name: &str,
        platform: &str,
        client_nonce: &str,
    ) -> PairingRedeemRequest {
        let pair_key = derive_pairing_key(host_device_id, code_6, secret);
        let inner = PairingRedeemInner {
            device_id: device_id.to_string(),
            device_name: device_name.to_string(),
            platform: platform.to_string(),
            client_nonce: client_nonce.to_string(),
        };
        let encrypted_request = VaultCrypto::encrypt_json(&pair_key, PAIR_REQ_AAD, &inner).unwrap();
        PairingRedeemRequest {
            uses_secret: secret.is_some(),
            encrypted_request,
        }
    }

    #[test]
    fn pairing_generates_valid_6digit_code_and_qr_svg_and_locks_out_after_5_failed_attempts() {
        let db = DidaDb::open_in_memory().unwrap();
        let mgr = PairingManager::new();
        let session = mgr
            .start_session(
                db.device_id(),
                "Desktop Host",
                vec!["192.168.1.20".into()],
                18442,
                DEFAULT_PAIRING_TTL_MS,
            )
            .unwrap();

        assert_eq!(session.code_6.len(), 6);
        assert!(session.code_6.bytes().all(|b| b.is_ascii_digit()));
        assert!(session.qr_payload.starts_with("didalike://pair?v=1&"));
        assert!(session.qr_payload.contains("host=192.168.1.20"));
        assert!(session.qr_payload.contains("port=18442"));
        assert!(session
            .qr_payload
            .contains(&format!("code={}", session.code_6)));
        assert!(session.qr_payload.contains("secret="));
        assert!(session
            .qr_payload
            .contains(&format!("hid={}", db.device_id())));
        assert!(session.qr_svg.contains("<svg"));
        assert!(session.qr_svg.contains("</svg>"));
        assert!(!session.qr_ascii.is_empty());
        assert!(mgr.active_session().is_some());

        let wrong_code = if session.code_6 == "000000" {
            "111111"
        } else {
            "000000"
        };
        let wrong_key = derive_pairing_key(db.device_id(), wrong_code, None);

        for attempt in 1..=5 {
            let inner = PairingRedeemInner {
                device_id: format!("attacker-{attempt}"),
                device_name: "Attacker".into(),
                platform: "android".into(),
                client_nonce: format!("nonce-{attempt}"),
            };
            let req = PairingRedeemRequest {
                uses_secret: false,
                encrypted_request: VaultCrypto::encrypt_json(&wrong_key, PAIR_REQ_AAD, &inner)
                    .unwrap(),
            };
            let err = mgr.redeem_pairing(&db, req).unwrap_err();
            assert!(
                matches!(err, DidaError::Unauthorized(_)),
                "attempt {attempt} should fail unauthorized, got {err:?}"
            );
        }

        // Session MUST be locked & cleared after 5 failed attempts.
        assert!(mgr.active_session().is_none());
        let valid_after_lock = make_encrypted_redeem(
            db.device_id(),
            &session.code_6,
            None,
            "legit-phone",
            "Phone",
            "android",
            "nonce-legit",
        );
        let err = mgr.redeem_pairing(&db, valid_after_lock).unwrap_err();
        assert!(matches!(err, DidaError::Unauthorized(_)));
        assert!(DeviceRegistry::list_devices(&db, true).unwrap().is_empty());
    }

    #[test]
    fn pairing_is_single_use_and_transfers_vault_key_and_device_token_encrypted() {
        let db = DidaDb::open_in_memory().unwrap();
        let hlc_before = db.current_hlc();
        let vault_key = VaultCrypto::ensure_vault_key(&db).unwrap();
        let mgr = PairingManager::new();

        // Test 1: QR path (with secret)
        let s1 = mgr
            .start_session(
                db.device_id(),
                "Workstation",
                vec!["127.0.0.1".into()],
                19000,
                DEFAULT_PAIRING_TTL_MS,
            )
            .unwrap();
        let secret = s1
            .qr_payload
            .split('&')
            .find_map(|p| p.strip_prefix("secret="))
            .unwrap()
            .to_string();
        assert!(!secret.is_empty());

        let nonce1 = generate_random_hex(16).unwrap();
        let req1 = make_encrypted_redeem(
            db.device_id(),
            &s1.code_6,
            Some(&secret),
            "phone-1",
            "Pixel",
            "android",
            &nonce1,
        );

        // Plaintext code_6, secret, and device metadata must NOT appear inside serialized request.
        let req1_json = serde_json::to_string(&req1).unwrap();
        assert!(!req1_json.contains(&s1.code_6));
        assert!(!req1_json.contains(&secret));
        assert!(!req1_json.contains("phone-1"));
        assert!(!req1_json.contains(&nonce1));

        let resp = mgr.redeem_pairing(&db, req1).unwrap();
        let expected_resp_aad = pair_resp_aad(&nonce1);
        assert_eq!(resp.host_device_id, db.device_id());
        assert_eq!(resp.encrypted_bundle.aad, expected_resp_aad);

        // Plaintext secret material must NOT appear inside serialized response.
        let resp_json = serde_json::to_string(&resp).unwrap();
        assert!(!resp_json.contains(&vault_key.to_base64()));

        // Decrypt with correct QR-derived key & nonce-bound AAD succeeds.
        let pair_key = derive_pairing_key(db.device_id(), &s1.code_6, Some(&secret));
        let bundle: PairingBundle =
            VaultCrypto::decrypt_json(&pair_key, &expected_resp_aad, &resp.encrypted_bundle)
                .unwrap();
        assert_eq!(bundle.host_device_id, db.device_id());
        assert_eq!(
            VaultKey::from_base64(&bundle.vault_key_b64).unwrap(),
            vault_key
        );
        assert_eq!(bundle.device_token.len(), 64);
        assert!(!resp_json.contains(&bundle.device_token));

        // Decrypt with empty secret (manual key) or wrong nonce AAD MUST fail.
        let wrong_key = derive_pairing_key(db.device_id(), &s1.code_6, None);
        assert!(
            VaultCrypto::decrypt_json::<PairingBundle>(
                &wrong_key,
                &expected_resp_aad,
                &resp.encrypted_bundle
            )
            .is_err()
        );
        assert!(
            VaultCrypto::decrypt_json::<PairingBundle>(
                &pair_key,
                &pair_resp_aad("wrong-nonce"),
                &resp.encrypted_bundle
            )
            .is_err()
        );

        // Single-use: second redeem with exact same valid credentials MUST fail.
        assert!(mgr.active_session().is_none());
        let replay_req = make_encrypted_redeem(
            db.device_id(),
            &s1.code_6,
            Some(&secret),
            "phone-2",
            "Other",
            "ios",
            "nonce-replay",
        );
        let replay = mgr.redeem_pairing(&db, replay_req);
        assert!(matches!(replay, Err(DidaError::Unauthorized(_))));

        // Device registry stores hashed token only & never emits sync_ops or advances HLC.
        let stored_hash: String = db
            .conn()
            .query_row(
                "SELECT token_hash FROM sync_paired_devices WHERE device_id = 'phone-1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_ne!(stored_hash, bundle.device_token);
        let verified = DeviceRegistry::verify_device(&db, "phone-1", &bundle.device_token).unwrap();
        assert_eq!(verified.device_name, "Pixel");
        assert_eq!(DeviceRegistry::list_devices(&db, false).unwrap().len(), 1);
        DeviceRegistry::touch_device_seen(&db, "phone-1", 42).unwrap();
        assert_eq!(
            DeviceRegistry::list_devices(&db, false).unwrap()[0].last_sync_seq,
            42
        );

        // Test 2: manual 6-digit path (no secret)
        let s2 = mgr
            .start_session(
                db.device_id(),
                "Workstation",
                vec!["127.0.0.1".into()],
                19000,
                DEFAULT_PAIRING_TTL_MS,
            )
            .unwrap();
        let nonce2 = generate_random_hex(16).unwrap();
        let req2 = make_encrypted_redeem(
            db.device_id(),
            &s2.code_6,
            None,
            "tablet-1",
            "iPad",
            "ios",
            &nonce2,
        );
        let req2_json = serde_json::to_string(&req2).unwrap();
        assert!(!req2_json.contains(&s2.code_6));

        let resp2 = mgr.redeem_pairing(&db, req2).unwrap();
        let manual_key = derive_pairing_key(db.device_id(), &s2.code_6, None);
        let bundle2: PairingBundle = VaultCrypto::decrypt_json(
            &manual_key,
            &pair_resp_aad(&nonce2),
            &resp2.encrypted_bundle,
        )
        .unwrap();
        assert_eq!(
            VaultKey::from_base64(&bundle2.vault_key_b64).unwrap(),
            vault_key
        );

        // Revoke hides from active list and fails verify_device.
        assert!(DeviceRegistry::revoke_device(&db, "phone-1").unwrap());
        assert!(!DeviceRegistry::revoke_device(&db, "phone-1").unwrap());
        assert_eq!(DeviceRegistry::list_devices(&db, false).unwrap().len(), 1);
        assert_eq!(DeviceRegistry::list_devices(&db, true).unwrap().len(), 2);
        assert!(matches!(
            DeviceRegistry::verify_device(&db, "phone-1", &bundle.device_token),
            Err(DidaError::Unauthorized(_))
        ));

        // Zero sync_ops and unchanged HLC.
        assert_eq!(db.current_hlc(), hlc_before);
        let op_count: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(op_count, 0);
    }
}
