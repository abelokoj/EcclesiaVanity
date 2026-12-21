//! Authenticated vault encryption (Argon2id + AES-256-GCM), encrypted vault backups
//! (`*.evault.json`), and standard Ethereum Web3 Secret Storage V3 compatibility export.
//!
//! Security rationale:
//! - Primary at-rest vault encryption and `.evault.json` backups use Argon2id (64 MiB, t=3, p=4)
//!   with AES-256-GCM authenticated encryption, preserving ~128-bit post-quantum security against
//!   Grover's algorithm (aligned with NSA CNSA 2.0 symmetric-key guidance).
//! - Standard Ethereum Web3 Secret Storage V3 (`keystore-*.json`) uses `aes-128-ctr` +
//!   `pbkdf2-hmac-sha256` (`c=262144`) strictly as mandated by the Ethereum V3 specification for
//!   interoperability with MetaMask, Geth, and Foundry `cast`.

use std::fmt;

use aes::Aes128;
use aes_gcm::{
    Aes256Gcm, Nonce,
    aead::{Aead, KeyInit, Payload},
};
use argon2::{Algorithm, Argon2, Params, Version};
use ctr::cipher::{KeyIvInit, StreamCipher};
use ecclesia_vanity_core::Wallet;
use pbkdf2::pbkdf2_hmac;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use tiny_keccak::{Hasher, Keccak};
use zeroize::Zeroizing;

use crate::{error::StoreError, vault::StoredWallet};

const ENC_V1_PREFIX: &str = "enc:v1:";
const BACKUP_AAD: &str = "ecclesia-vanity:backup:v1";

/// Production PBKDF2 iteration count for Ethereum Web3 Secret Storage V3 exports.
pub const WEB3_V3_PBKDF2_ITERATIONS: u32 = 262_144;
/// Minimum accepted Argon2id memory cost in KiB when unlocking vaults or restoring backups (`1 MiB`).
pub const MIN_ARGON2_M_COST_KIB: u32 = 1_024;
/// Maximum accepted Argon2id memory cost in KiB when unlocking vaults or restoring backups (`1 GiB`).
pub const MAX_ARGON2_M_COST_KIB: u32 = 1_048_576;
/// Minimum accepted Argon2id iteration count.
pub const MIN_ARGON2_T_COST: u32 = 1;
/// Maximum accepted Argon2id iteration count (guards against crafted-file CPU hang DoS).
pub const MAX_ARGON2_T_COST: u32 = 32;
/// Minimum accepted Argon2id parallelism lanes.
pub const MIN_ARGON2_P_COST: u32 = 1;
/// Maximum accepted Argon2id parallelism lanes.
pub const MAX_ARGON2_P_COST: u32 = 16;
/// Minimum accepted PBKDF2 iteration count when decrypting Web3 Keystore V3 files.
pub const MIN_WEB3_V3_PBKDF2_ITERATIONS: u32 = 1;
/// Maximum accepted PBKDF2 iteration count when decrypting Web3 Keystore V3 files (`5,000,000`).
pub const MAX_WEB3_V3_PBKDF2_ITERATIONS: u32 = 5_000_000;

/// Argon2id key-derivation work parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KdfParams {
    /// Memory cost in KiB (`65_536` = 64 MiB for production).
    pub m_cost_kib: u32,
    /// Time cost (iterations).
    pub t_cost: u32,
    /// Degree of parallelism (lanes).
    pub p_cost: u32,
}

impl KdfParams {
    /// Production Argon2id parameters: 64 MiB RAM, 3 iterations, 4 lanes.
    pub const PRODUCTION: Self = Self {
        m_cost_kib: 65_536,
        t_cost: 3,
        p_cost: 4,
    };

    /// Lightweight Argon2id parameters for fast automated unit tests only.
    pub const FAST_TEST: Self = Self {
        m_cost_kib: 1_024,
        t_cost: 1,
        p_cost: 1,
    };

    /// Validates that Argon2id parameters fall within safe resource bounds to prevent OOM or CPU
    /// exhaustion when parsing untrusted backup or vault files.
    pub fn validate_bounds(self) -> Result<(), StoreError> {
        if !(MIN_ARGON2_M_COST_KIB..=MAX_ARGON2_M_COST_KIB).contains(&self.m_cost_kib) {
            return Err(StoreError::Crypto(format!(
                "Argon2id m_cost_kib {} outside safe bounds ({MIN_ARGON2_M_COST_KIB}..={MAX_ARGON2_M_COST_KIB})",
                self.m_cost_kib
            )));
        }
        if !(MIN_ARGON2_T_COST..=MAX_ARGON2_T_COST).contains(&self.t_cost) {
            return Err(StoreError::Crypto(format!(
                "Argon2id t_cost {} outside safe bounds ({MIN_ARGON2_T_COST}..={MAX_ARGON2_T_COST})",
                self.t_cost
            )));
        }
        if !(MIN_ARGON2_P_COST..=MAX_ARGON2_P_COST).contains(&self.p_cost) {
            return Err(StoreError::Crypto(format!(
                "Argon2id p_cost {} outside safe bounds ({MIN_ARGON2_P_COST}..={MAX_ARGON2_P_COST})",
                self.p_cost
            )));
        }
        Ok(())
    }

    /// Derives a 256-bit key using Argon2id v0x13, wrapped in [`Zeroizing`].
    pub fn derive_key(
        self,
        password: &str,
        salt: &[u8; 32],
    ) -> Result<Zeroizing<[u8; 32]>, StoreError> {
        if password.is_empty() {
            return Err(StoreError::Crypto(
                "vault password must not be empty".to_owned(),
            ));
        }
        self.validate_bounds()?;
        let params = Params::new(self.m_cost_kib, self.t_cost, self.p_cost, Some(32))
            .map_err(|e| StoreError::Crypto(format!("invalid Argon2id params: {e}")))?;
        let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
        let mut key = Zeroizing::new([0u8; 32]);
        argon2
            .hash_password_into(password.as_bytes(), salt, key.as_mut())
            .map_err(|e| StoreError::Crypto(format!("Argon2id key derivation failed: {e}")))?;
        Ok(key)
    }
}

/// Active AES-256-GCM cipher key held in zeroized RAM while an encrypted vault is unlocked.
pub struct VaultCipher {
    key: Zeroizing<[u8; 32]>,
}

impl Clone for VaultCipher {
    fn clone(&self) -> Self {
        Self {
            key: Zeroizing::new(*self.key),
        }
    }
}

impl fmt::Debug for VaultCipher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VaultCipher")
            .field("key", &"<redacted-256bit>")
            .finish()
    }
}

impl VaultCipher {
    /// Derives a [`VaultCipher`] from a user password, 32-byte salt, and Argon2id [`KdfParams`].
    pub fn derive(password: &str, salt: &[u8; 32], params: KdfParams) -> Result<Self, StoreError> {
        let key = params.derive_key(password, salt)?;
        Ok(Self { key })
    }

    /// Returns `true` if `value` uses the authenticated `enc:v1:` ciphertext envelope.
    #[must_use]
    pub fn is_ciphertext(value: &str) -> bool {
        value.starts_with(ENC_V1_PREFIX)
    }

    /// Encrypts a UTF-8 field using AES-256-GCM with a fresh 96-bit CSPRNG nonce and bound AAD.
    pub fn encrypt_field(&self, aad: &str, plaintext: &str) -> Result<String, StoreError> {
        let mut nonce_bytes = [0u8; 12];
        fill_random(&mut nonce_bytes)?;
        let cipher = Aes256Gcm::new_from_slice(&*self.key)
            .map_err(|e| StoreError::Crypto(format!("AES-256-GCM init error: {e}")))?;
        let ct = cipher
            .encrypt(
                &Nonce::from(nonce_bytes),
                Payload {
                    msg: plaintext.as_bytes(),
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|e| StoreError::Crypto(format!("AES-256-GCM encrypt failed: {e}")))?;
        Ok(format!(
            "{ENC_V1_PREFIX}{}:{}",
            hex::encode(nonce_bytes),
            hex::encode(ct)
        ))
    }

    /// Authenticates and decrypts an `enc:v1:` AES-256-GCM field using the exact bound AAD.
    pub fn decrypt_field(&self, aad: &str, encoded: &str) -> Result<String, StoreError> {
        let rest = encoded.strip_prefix(ENC_V1_PREFIX).ok_or_else(|| {
            StoreError::Crypto("ciphertext missing enc:v1 envelope prefix".to_owned())
        })?;
        let (nonce_hex, ct_hex) = rest
            .split_once(':')
            .ok_or_else(|| StoreError::Crypto("malformed enc:v1 ciphertext envelope".to_owned()))?;
        let mut nonce_bytes = [0u8; 12];
        hex::decode_to_slice(nonce_hex, &mut nonce_bytes)
            .map_err(|_| StoreError::Crypto("invalid AES-GCM nonce hex".to_owned()))?;
        let ct = hex::decode(ct_hex)
            .map_err(|_| StoreError::Crypto("invalid AES-GCM ciphertext hex".to_owned()))?;

        let cipher = Aes256Gcm::new_from_slice(&*self.key)
            .map_err(|e| StoreError::Crypto(format!("AES-256-GCM init error: {e}")))?;
        let pt = Zeroizing::new(
            cipher
                .decrypt(
                    &Nonce::from(nonce_bytes),
                    Payload {
                        msg: &ct,
                        aad: aad.as_bytes(),
                    },
                )
                .map_err(|_| {
                    StoreError::Crypto(
                        "decryption failed: wrong password or tampered ciphertext".to_owned(),
                    )
                })?,
        );
        String::from_utf8(pt.to_vec())
            .map_err(|_| StoreError::Crypto("decrypted plaintext is not valid UTF-8".to_owned()))
    }
}

/// Argon2id parameters serialized inside an [`EncryptedVaultBackup`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupKdfMeta {
    /// Memory cost in KiB.
    pub m_cost_kib: u32,
    /// Time cost (iterations).
    pub t_cost: u32,
    /// Parallelism lanes.
    pub p_cost: u32,
    /// Lowercase hex 32-byte salt.
    pub salt_hex: String,
}

/// Versioned, post-quantum-aligned encrypted backup envelope (`*.evault.json`) using
/// Argon2id + AES-256-GCM.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncryptedVaultBackup {
    /// Format identifier (`"ecclesia-vanity-vault"`).
    pub format: String,
    /// Schema version (`1`).
    pub version: u32,
    /// AEAD cipher name (`"aes-256-gcm"`).
    pub cipher: String,
    /// Key derivation algorithm (`"argon2id"`).
    pub kdf: String,
    /// Argon2id parameters and 256-bit salt.
    pub kdf_params: BackupKdfMeta,
    /// 96-bit AES-GCM nonce in hex.
    pub nonce_hex: String,
    /// Authenticated associated data bound to the ciphertext.
    pub aad: String,
    /// Hex-encoded AES-256-GCM ciphertext + 128-bit Poly/GHASH authentication tag.
    pub ciphertext_hex: String,
    /// Number of wallet records sealed inside this backup.
    pub wallet_count: usize,
}

/// Encrypts a slice of [`StoredWallet`] records into a formatted `.evault.json` backup string
/// using production Argon2id (64 MiB, t=3, p=4) + AES-256-GCM.
pub fn encrypt_backup_json(wallets: &[StoredWallet], password: &str) -> Result<String, StoreError> {
    encrypt_backup_json_with_params(wallets, password, KdfParams::PRODUCTION)
}

/// Encrypts a slice of [`StoredWallet`] records into a formatted `.evault.json` backup string
/// with explicit Argon2id [`KdfParams`].
pub fn encrypt_backup_json_with_params(
    wallets: &[StoredWallet],
    password: &str,
    params: KdfParams,
) -> Result<String, StoreError> {
    let mut salt = [0u8; 32];
    fill_random(&mut salt)?;
    let mut nonce_bytes = [0u8; 12];
    fill_random(&mut nonce_bytes)?;

    let key = params.derive_key(password, &salt)?;
    let plaintext = Zeroizing::new(serde_json::to_vec(wallets)?);
    let cipher = Aes256Gcm::new_from_slice(&*key)
        .map_err(|e| StoreError::Crypto(format!("AES-256-GCM init error: {e}")))?;
    let ct = cipher
        .encrypt(
            &Nonce::from(nonce_bytes),
            Payload {
                msg: &plaintext,
                aad: BACKUP_AAD.as_bytes(),
            },
        )
        .map_err(|e| StoreError::Crypto(format!("backup encryption failed: {e}")))?;

    let envelope = EncryptedVaultBackup {
        format: "ecclesia-vanity-vault".to_owned(),
        version: 1,
        cipher: "aes-256-gcm".to_owned(),
        kdf: "argon2id".to_owned(),
        kdf_params: BackupKdfMeta {
            m_cost_kib: params.m_cost_kib,
            t_cost: params.t_cost,
            p_cost: params.p_cost,
            salt_hex: hex::encode(salt),
        },
        nonce_hex: hex::encode(nonce_bytes),
        aad: BACKUP_AAD.to_owned(),
        ciphertext_hex: hex::encode(ct),
        wallet_count: wallets.len(),
    };
    Ok(serde_json::to_string_pretty(&envelope)?)
}

/// Authenticates and decrypts an `.evault.json` backup back into [`StoredWallet`] records.
pub fn decrypt_backup_json(json: &str, password: &str) -> Result<Vec<StoredWallet>, StoreError> {
    let env: EncryptedVaultBackup = serde_json::from_str(json)?;
    if env.format != "ecclesia-vanity-vault" || env.version != 1 {
        return Err(StoreError::Crypto(format!(
            "unsupported backup format `{}` v{}",
            env.format, env.version
        )));
    }
    if env.cipher != "aes-256-gcm" || env.kdf != "argon2id" {
        return Err(StoreError::Crypto(format!(
            "unsupported cipher/kdf `{}/{}`",
            env.cipher, env.kdf
        )));
    }

    let mut salt = [0u8; 32];
    hex::decode_to_slice(&env.kdf_params.salt_hex, &mut salt)
        .map_err(|_| StoreError::Crypto("invalid backup salt hex".to_owned()))?;
    let mut nonce_bytes = [0u8; 12];
    hex::decode_to_slice(&env.nonce_hex, &mut nonce_bytes)
        .map_err(|_| StoreError::Crypto("invalid backup nonce hex".to_owned()))?;
    let ct = hex::decode(&env.ciphertext_hex)
        .map_err(|_| StoreError::Crypto("invalid backup ciphertext hex".to_owned()))?;

    let params = KdfParams {
        m_cost_kib: env.kdf_params.m_cost_kib,
        t_cost: env.kdf_params.t_cost,
        p_cost: env.kdf_params.p_cost,
    };
    let key = params.derive_key(password, &salt)?;
    let cipher = Aes256Gcm::new_from_slice(&*key)
        .map_err(|e| StoreError::Crypto(format!("AES-256-GCM init error: {e}")))?;
    let pt = Zeroizing::new(
        cipher
            .decrypt(
                &Nonce::from(nonce_bytes),
                Payload {
                    msg: &ct,
                    aad: env.aad.as_bytes(),
                },
            )
            .map_err(|_| {
                StoreError::Crypto(
                    "backup decryption failed: wrong password or corrupted file".to_owned(),
                )
            })?,
    );
    let wallets: Vec<StoredWallet> = serde_json::from_slice(&pt)?;
    Ok(wallets)
}

/// Cipher parameters inside an Ethereum Web3 Secret Storage V3 keystore.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Web3CipherParams {
    /// 128-bit initialization vector in lowercase hex.
    pub iv: String,
}

/// PBKDF2 parameters inside an Ethereum Web3 Secret Storage V3 keystore.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Web3KdfParams {
    /// PBKDF2 iteration count (`262144` standard).
    pub c: u32,
    /// Derived key byte length (`32`).
    pub dklen: u32,
    /// PRF identifier (`"hmac-sha256"`).
    pub prf: String,
    /// 32-byte salt in lowercase hex.
    pub salt: String,
}

/// Crypto block inside an Ethereum Web3 Secret Storage V3 keystore.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Web3CryptoBlock {
    /// Cipher name (`"aes-128-ctr"` per Ethereum V3 specification).
    pub cipher: String,
    /// Cipher parameters (`iv`).
    pub cipherparams: Web3CipherParams,
    /// Encrypted 32-byte secp256k1 private key in hex.
    pub ciphertext: String,
    /// Key derivation function (`"pbkdf2"`).
    pub kdf: String,
    /// PBKDF2 parameters.
    pub kdfparams: Web3KdfParams,
    /// Keccak-256 MAC over `derived_key[16..32] || ciphertext`.
    pub mac: String,
}

/// Standard Ethereum Web3 Secret Storage V3 JSON keystore (`keystore-*.json`) compatible with
/// MetaMask, Geth, and Foundry `cast wallet import`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Web3KeystoreV3 {
    /// Lowercase 40-char Ethereum address without `0x`.
    pub address: String,
    /// Crypto payload block.
    pub crypto: Web3CryptoBlock,
    /// Random UUID v4 identifier.
    pub id: String,
    /// Keystore format version (`3`).
    pub version: u32,
}

type Aes128Ctr = ctr::Ctr128BE<Aes128>;

/// Exports a single EOA [`Wallet`] private key into standard Ethereum Web3 Secret Storage V3 JSON
/// (`aes-128-ctr` + `pbkdf2-hmac-sha256` with `262_144` iterations).
///
/// Rejects Mode 3 `CREATE2` salt records because they are deterministic contract deployment salts
/// rather than secp256k1 private keys.
pub fn encrypt_web3_v3_json(wallet: &Wallet, password: &str) -> Result<String, StoreError> {
    encrypt_web3_v3_json_with_iterations(wallet, password, WEB3_V3_PBKDF2_ITERATIONS)
}

/// Exports a single EOA [`Wallet`] private key into standard Ethereum Web3 Secret Storage V3 JSON
/// with an explicit PBKDF2 iteration count.
pub fn encrypt_web3_v3_json_with_iterations(
    wallet: &Wallet,
    password: &str,
    iterations: u32,
) -> Result<String, StoreError> {
    if wallet.is_create2() {
        return Err(StoreError::Crypto(
            "CREATE2 deployment salts are not EOA private keys and cannot be exported as Web3 Keystore V3".to_owned(),
        ));
    }
    if password.is_empty() {
        return Err(StoreError::Crypto(
            "keystore password must not be empty".to_owned(),
        ));
    }

    let mut privkey = Zeroizing::new([0u8; 32]);
    let pk_hex = wallet
        .private_key
        .trim()
        .strip_prefix("0x")
        .unwrap_or(wallet.private_key.trim());
    hex::decode_to_slice(pk_hex, privkey.as_mut())
        .map_err(|_| StoreError::Crypto("wallet private key is not 32-byte hex".to_owned()))?;

    let mut salt = [0u8; 32];
    let mut iv = [0u8; 16];
    let mut uuid_bytes = [0u8; 16];
    fill_random(&mut salt)?;
    fill_random(&mut iv)?;
    fill_random(&mut uuid_bytes)?;

    let mut dk = Zeroizing::new([0u8; 32]);
    pbkdf2_hmac::<Sha256>(password.as_bytes(), &salt, iterations.max(1), dk.as_mut());

    let mut ct = *privkey;
    let mut cipher = Aes128Ctr::new_from_slices(&dk[..16], &iv)
        .map_err(|e| StoreError::Crypto(format!("aes-128-ctr init failed: {e}")))?;
    cipher.apply_keystream(&mut ct);

    let mac = web3_v3_mac(&dk[16..32], &ct);

    let addr_clean = wallet
        .address
        .trim()
        .strip_prefix("0x")
        .or_else(|| wallet.address.trim().strip_prefix("0X"))
        .unwrap_or(wallet.address.trim())
        .to_ascii_lowercase();

    let ks = Web3KeystoreV3 {
        address: addr_clean,
        crypto: Web3CryptoBlock {
            cipher: "aes-128-ctr".to_owned(),
            cipherparams: Web3CipherParams {
                iv: hex::encode(iv),
            },
            ciphertext: hex::encode(ct),
            kdf: "pbkdf2".to_owned(),
            kdfparams: Web3KdfParams {
                c: iterations.max(1),
                dklen: 32,
                prf: "hmac-sha256".to_owned(),
                salt: hex::encode(salt),
            },
            mac: hex::encode(mac),
        },
        id: format_uuid_v4(&uuid_bytes),
        version: 3,
    };

    Ok(serde_json::to_string_pretty(&ks)?)
}

/// Verifies the Keccak-256 MAC in constant time and decrypts an Ethereum Web3 Secret Storage V3
/// keystore JSON back into a zeroized 32-byte secp256k1 private key.
pub fn decrypt_web3_v3_json(json: &str, password: &str) -> Result<Zeroizing<[u8; 32]>, StoreError> {
    let ks: Web3KeystoreV3 = serde_json::from_str(json)?;
    if ks.version != 3 {
        return Err(StoreError::Crypto(format!(
            "unsupported Web3 keystore version {}",
            ks.version
        )));
    }
    if ks.crypto.cipher != "aes-128-ctr"
        || ks.crypto.kdf != "pbkdf2"
        || ks.crypto.kdfparams.prf != "hmac-sha256"
        || ks.crypto.kdfparams.dklen != 32
    {
        return Err(StoreError::Crypto(
            "unsupported Web3 V3 cipher or KDF parameters".to_owned(),
        ));
    }
    if !(MIN_WEB3_V3_PBKDF2_ITERATIONS..=MAX_WEB3_V3_PBKDF2_ITERATIONS)
        .contains(&ks.crypto.kdfparams.c)
    {
        return Err(StoreError::Crypto(format!(
            "Web3 V3 PBKDF2 iteration count {} outside safe bounds ({MIN_WEB3_V3_PBKDF2_ITERATIONS}..={MAX_WEB3_V3_PBKDF2_ITERATIONS})",
            ks.crypto.kdfparams.c
        )));
    }

    let salt = hex::decode(&ks.crypto.kdfparams.salt)
        .map_err(|_| StoreError::Crypto("invalid V3 salt hex".to_owned()))?;
    let mut iv = [0u8; 16];
    hex::decode_to_slice(&ks.crypto.cipherparams.iv, &mut iv)
        .map_err(|_| StoreError::Crypto("invalid V3 iv hex".to_owned()))?;
    let ct = hex::decode(&ks.crypto.ciphertext)
        .map_err(|_| StoreError::Crypto("invalid V3 ciphertext hex".to_owned()))?;
    if ct.len() != 32 {
        return Err(StoreError::Crypto(
            "V3 ciphertext must be 32 bytes".to_owned(),
        ));
    }
    let mut expected_mac = [0u8; 32];
    hex::decode_to_slice(&ks.crypto.mac, &mut expected_mac)
        .map_err(|_| StoreError::Crypto("invalid V3 mac hex".to_owned()))?;

    let mut dk = Zeroizing::new([0u8; 32]);
    pbkdf2_hmac::<Sha256>(
        password.as_bytes(),
        &salt,
        ks.crypto.kdfparams.c.max(1),
        dk.as_mut(),
    );

    let computed_mac = web3_v3_mac(&dk[16..32], &ct);
    if !bool::from(computed_mac.ct_eq(&expected_mac)) {
        return Err(StoreError::Crypto(
            "Web3 Keystore V3 MAC mismatch: wrong password or corrupted file".to_owned(),
        ));
    }

    let mut pt = Zeroizing::new([0u8; 32]);
    pt.copy_from_slice(&ct);
    let mut cipher = Aes128Ctr::new_from_slices(&dk[..16], &iv)
        .map_err(|e| StoreError::Crypto(format!("aes-128-ctr init failed: {e}")))?;
    cipher.apply_keystream(pt.as_mut());
    Ok(pt)
}

pub(crate) fn fill_random(out: &mut [u8]) -> Result<(), StoreError> {
    getrandom::fill(out)
        .map_err(|e| StoreError::Crypto(format!("OS CSPRNG failure during encryption: {e}")))
}

fn web3_v3_mac(dk_hi: &[u8], ciphertext: &[u8]) -> [u8; 32] {
    let mut hasher = Keccak::v256();
    hasher.update(dk_hi);
    hasher.update(ciphertext);
    let mut out = [0u8; 32];
    hasher.finalize(&mut out);
    out
}

fn format_uuid_v4(raw: &[u8; 16]) -> String {
    let mut b = *raw;
    b[6] = (b[6] & 0x0F) | 0x40; // version 4
    b[8] = (b[8] & 0x3F) | 0x80; // RFC 4122 variant
    format!(
        "{}-{}-{}-{}-{}",
        hex::encode(&b[0..4]),
        hex::encode(&b[4..6]),
        hex::encode(&b[6..8]),
        hex::encode(&b[8..10]),
        hex::encode(&b[10..16]),
    )
}

#[cfg(test)]
mod tests {
    use ecclesia_vanity_core::{DerivationPath, derive_create2_wallet, derive_wallet_from_entropy};

    use super::*;

    #[test]
    fn vault_cipher_roundtrips_and_rejects_wrong_password_or_tampered_aad() {
        let salt = [0x42u8; 32];
        let cipher = VaultCipher::derive("hunter2-ecclesia", &salt, KdfParams::FAST_TEST)
            .expect("derive cipher");
        let aad = "wallet:0x9858effd232b4033e47d90003d41ec34ecaeda94:mnemonic";
        let secret = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

        let ct = cipher.encrypt_field(aad, secret).expect("encrypt");
        assert!(VaultCipher::is_ciphertext(&ct));
        assert!(!ct.contains("abandon"));

        let pt = cipher.decrypt_field(aad, &ct).expect("decrypt");
        assert_eq!(pt, secret);

        // Wrong AAD (e.g., row-swap attack) must fail authentication.
        assert!(cipher.decrypt_field("wallet:0xdead:mnemonic", &ct).is_err());

        // Wrong password must fail authentication.
        let wrong = VaultCipher::derive("wrong-pass", &salt, KdfParams::FAST_TEST).expect("wrong");
        assert!(wrong.decrypt_field(aad, &ct).is_err());

        // Downgrade to raw plaintext must be rejected.
        assert!(cipher.decrypt_field(aad, secret).is_err());
    }

    #[test]
    fn encrypted_backup_roundtrips_with_argon2id_and_aes256gcm() {
        let w = derive_wallet_from_entropy(
            &[7u8; 32],
            "backup-pass",
            &DerivationPath::ethereum_default(),
        )
        .expect("wallet");
        let rows = vec![StoredWallet {
            id: 1,
            wallet: w.clone(),
            created_at: "2026-12-21T00:00:00Z".to_owned(),
        }];

        let json = encrypt_backup_json_with_params(&rows, "master-pq-pass", KdfParams::FAST_TEST)
            .expect("encrypt backup");
        assert!(json.contains("\"aes-256-gcm\""));
        assert!(json.contains("\"argon2id\""));
        assert!(!json.contains(&w.private_key));

        let restored = decrypt_backup_json(&json, "master-pq-pass").expect("decrypt backup");
        assert_eq!(restored, rows);

        assert!(decrypt_backup_json(&json, "bad-pass").is_err());
    }

    #[test]
    fn web3_v3_keystore_roundtrips_and_rejects_create2_salts() {
        let w = derive_wallet_from_entropy(&[0u8; 16], "", &DerivationPath::ethereum_default())
            .expect("wallet");
        let json =
            encrypt_web3_v3_json_with_iterations(&w, "metamask-pass", 2_048).expect("encrypt v3");
        assert!(json.contains("\"aes-128-ctr\""));
        assert!(json.contains("\"version\": 3"));
        assert!(!json.contains(&w.private_key));

        let recovered = decrypt_web3_v3_json(&json, "metamask-pass").expect("decrypt v3");
        assert_eq!(hex::encode(*recovered), w.private_key);
        assert!(decrypt_web3_v3_json(&json, "wrong").is_err());

        // CREATE2 records are deployment salts, not EOA keys, and must be rejected.
        let c2 = derive_create2_wallet(&[0x11u8; 20], &[0x22u8; 32], &[0x33u8; 32]);
        assert!(encrypt_web3_v3_json_with_iterations(&c2, "metamask-pass", 2_048).is_err());

        // Regression test (L1): crafted files with absurd KDF parameters are rejected before
        // allocating memory or burning CPU.
        let mut parsed_ks: Web3KeystoreV3 = serde_json::from_str(&json).expect("parse ks");
        parsed_ks.crypto.kdfparams.c = MAX_WEB3_V3_PBKDF2_ITERATIONS + 1;
        let dos_ks = serde_json::to_string(&parsed_ks).expect("serialize dos ks");
        assert!(decrypt_web3_v3_json(&dos_ks, "metamask-pass").is_err());

        let backup_json = encrypt_backup_json_with_params(
            &[StoredWallet {
                id: 1,
                wallet: w,
                created_at: "2026-12-21T00:00:00Z".to_owned(),
            }],
            "backup-pw",
            KdfParams::FAST_TEST,
        )
        .expect("backup json");
        let mut parsed_bk: EncryptedVaultBackup =
            serde_json::from_str(&backup_json).expect("parse backup");
        parsed_bk.kdf_params.m_cost_kib = u32::MAX;
        let dos_bk = serde_json::to_string(&parsed_bk).expect("serialize dos backup");
        assert!(decrypt_backup_json(&dos_bk, "backup-pw").is_err());
        parsed_bk.kdf_params.m_cost_kib = 65_536;
        parsed_bk.kdf_params.t_cost = MAX_ARGON2_T_COST + 1;
        let dos_bk_t = serde_json::to_string(&parsed_bk).expect("serialize dos backup t");
        assert!(decrypt_backup_json(&dos_bk_t, "backup-pw").is_err());
    }
}
