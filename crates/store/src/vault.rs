//! Bundled SQLite3 WAL vault persistence, forensic page scrubbing, Argon2id + AES-256-GCM
//! field-level encryption, and CSV / JSON / `.evault.json` / Web3 Keystore V3 export.

use std::{fs, path::Path};

use ecclesia_vanity_core::Wallet;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::{
    crypto::{
        KdfParams, VaultCipher, encrypt_backup_json_with_params, encrypt_web3_v3_json, fill_random,
    },
    error::StoreError,
};

const META_ENC_VERSION: &str = "enc_version";
const META_KDF_SALT: &str = "kdf_salt";
const META_KDF_M_COST: &str = "kdf_m_cost";
const META_KDF_T_COST: &str = "kdf_t_cost";
const META_KDF_P_COST: &str = "kdf_p_cost";
const META_VERIFIER: &str = "verifier";
const VERIFIER_AAD: &str = "vault:meta:verifier";
const VERIFIER_PLAINTEXT: &str = "ecclesia-vault-verifier-v1";

/// A persisted wallet row stored in the local SQLite vault.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredWallet {
    /// SQLite primary key identifier.
    pub id: i64,
    /// Verified wallet record.
    pub wallet: Wallet,
    /// UTC ISO-8601 creation timestamp.
    pub created_at: String,
}

/// Applies cross-platform restrictive file permissions to sensitive vault or export files.
///
/// - Unix (Linux, macOS, Android, iOS): sets owner-only read/write mode `0o600`.
/// - Windows: sets `FILE_ATTRIBUTE_NOT_CONTENT_INDEXED` so Windows Search skips indexing the file.
pub fn restrict_file_permissions(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }

    #[cfg(windows)]
    {
        windows_fs::mark_not_content_indexed(path);
    }

    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
    }
}

#[cfg(windows)]
#[deny(unsafe_op_in_unsafe_fn)]
mod windows_fs {
    use std::{os::windows::ffi::OsStrExt, path::Path};

    const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
    const FILE_ATTRIBUTE_NOT_CONTENT_INDEXED: u32 = 0x0000_2000;

    unsafe extern "system" {
        fn GetFileAttributesW(lp_file_name: *const u16) -> u32;
        fn SetFileAttributesW(lp_file_name: *const u16, dw_file_attributes: u32) -> i32;
    }

    pub(super) fn mark_not_content_indexed(path: &Path) {
        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: `wide` is a valid NUL-terminated UTF-16 path buffer passed to standard Win32 APIs.
        unsafe {
            let attrs = GetFileAttributesW(wide.as_ptr());
            if attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_NOT_CONTENT_INDEXED) == 0
            {
                let _ =
                    SetFileAttributesW(wide.as_ptr(), attrs | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED);
            }
        }
    }
}

/// Thread-confined SQLite3 vault store configured in WAL mode with `PRAGMA secure_delete = ON`.
pub struct VaultStore {
    conn: Connection,
}

impl VaultStore {
    /// Opens or creates a SQLite vault at `path`, creating parent directories as needed and
    /// tightening OS permissions / search-indexer exclusions on the database file.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        let store = Self { conn };
        store.configure_and_migrate()?;
        restrict_file_permissions(path);
        Ok(store)
    }

    /// Opens an ephemeral in-memory SQLite vault (intended for tests).
    pub fn open_in_memory() -> Result<Self, StoreError> {
        let conn = Connection::open_in_memory()?;
        let store = Self { conn };
        store.configure_and_migrate()?;
        Ok(store)
    }

    fn configure_and_migrate(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA busy_timeout = 5000;
            PRAGMA foreign_keys = ON;
            PRAGMA secure_delete = ON;

            CREATE TABLE IF NOT EXISTS vault_meta (
                key   TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS wallets (
                id               INTEGER PRIMARY KEY AUTOINCREMENT,
                address          TEXT NOT NULL UNIQUE,
                checksum_address TEXT NOT NULL,
                private_key      TEXT NOT NULL,
                mnemonic         TEXT,
                passphrase       TEXT,
                hd_path          TEXT,
                bits             INTEGER NOT NULL DEFAULT 0,
                created_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
            );

            CREATE INDEX IF NOT EXISTS idx_wallets_created_at
                ON wallets(created_at DESC, id DESC);
            ",
        )?;
        Ok(())
    }

    /// Returns `true` if this vault has Argon2id + AES-256-GCM encryption enabled at rest.
    pub fn is_encrypted(&self) -> Result<bool, StoreError> {
        let ver: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM vault_meta WHERE key = ?1",
                params![META_ENC_VERSION],
                |row| row.get(0),
            )
            .optional()?;
        Ok(ver.as_deref() == Some("1"))
    }

    /// Enables Argon2id (64 MiB, t=3, p=4) + AES-256-GCM encryption on this vault, encrypting any
    /// existing plaintext rows in one atomic transaction and scrubbing freed SQLite pages/WAL.
    pub fn enable_encryption(&mut self, password: &str) -> Result<VaultCipher, StoreError> {
        self.enable_encryption_with_params(password, KdfParams::PRODUCTION)
    }

    /// Enables Argon2id + AES-256-GCM encryption with explicit [`KdfParams`] (intended for tests).
    pub fn enable_encryption_with_params(
        &mut self,
        password: &str,
        params_kdf: KdfParams,
    ) -> Result<VaultCipher, StoreError> {
        if self.is_encrypted()? {
            return Err(StoreError::Crypto(
                "vault encryption is already enabled".to_owned(),
            ));
        }

        let mut salt = [0u8; 32];
        fill_random(&mut salt)?;
        let cipher = VaultCipher::derive(password, &salt, params_kdf)?;
        let verifier = cipher.encrypt_field(VERIFIER_AAD, VERIFIER_PLAINTEXT)?;

        let existing = self.list_all_raw()?;

        let tx = self.conn.transaction()?;
        {
            let mut update_stmt = tx.prepare(
                "UPDATE wallets
                 SET private_key = ?1, mnemonic = ?2, passphrase = ?3
                 WHERE id = ?4",
            )?;
            for row in &existing {
                let enc_pk = encrypt_row_field(
                    &cipher,
                    &row.wallet.address,
                    "private_key",
                    &row.wallet.private_key,
                )?;
                let enc_mn = match &row.wallet.mnemonic {
                    Some(m) => Some(encrypt_row_field(
                        &cipher,
                        &row.wallet.address,
                        "mnemonic",
                        m,
                    )?),
                    None => None,
                };
                let enc_pass = match &row.wallet.passphrase {
                    Some(p) => Some(encrypt_row_field(
                        &cipher,
                        &row.wallet.address,
                        "passphrase",
                        p,
                    )?),
                    None => None,
                };
                update_stmt.execute(params![enc_pk, enc_mn, enc_pass, row.id])?;
            }

            let meta_entries = [
                (META_ENC_VERSION, "1".to_owned()),
                (META_KDF_SALT, hex::encode(salt)),
                (META_KDF_M_COST, params_kdf.m_cost_kib.to_string()),
                (META_KDF_T_COST, params_kdf.t_cost.to_string()),
                (META_KDF_P_COST, params_kdf.p_cost.to_string()),
                (META_VERIFIER, verifier),
            ];
            let mut meta_stmt =
                tx.prepare("INSERT OR REPLACE INTO vault_meta (key, value) VALUES (?1, ?2)")?;
            for (k, v) in meta_entries {
                meta_stmt.execute(params![k, v])?;
            }
        }
        tx.commit()?;

        // Scrub freed plaintext B-tree pages and truncate WAL frames immediately.
        self.scrub_deleted_space()?;
        Ok(cipher)
    }

    /// Unlocks an encrypted vault with `password`, returning a zeroized [`VaultCipher`] on success.
    pub fn unlock(&self, password: &str) -> Result<VaultCipher, StoreError> {
        if !self.is_encrypted()? {
            return Err(StoreError::Crypto(
                "vault is not encrypted; enable encryption first".to_owned(),
            ));
        }

        let salt_hex = self.read_meta_required(META_KDF_SALT)?;
        let m_cost: u32 = self
            .read_meta_required(META_KDF_M_COST)?
            .parse()
            .map_err(|_| StoreError::Crypto("corrupted kdf_m_cost metadata".to_owned()))?;
        let t_cost: u32 = self
            .read_meta_required(META_KDF_T_COST)?
            .parse()
            .map_err(|_| StoreError::Crypto("corrupted kdf_t_cost metadata".to_owned()))?;
        let p_cost: u32 = self
            .read_meta_required(META_KDF_P_COST)?
            .parse()
            .map_err(|_| StoreError::Crypto("corrupted kdf_p_cost metadata".to_owned()))?;
        let verifier = self.read_meta_required(META_VERIFIER)?;

        let mut salt = [0u8; 32];
        hex::decode_to_slice(&salt_hex, &mut salt)
            .map_err(|_| StoreError::Crypto("corrupted kdf_salt metadata".to_owned()))?;

        let kdf = KdfParams {
            m_cost_kib: m_cost,
            t_cost,
            p_cost,
        };
        let cipher = VaultCipher::derive(password, &salt, kdf)?;
        let checked = cipher.decrypt_field(VERIFIER_AAD, &verifier)?;
        if checked != VERIFIER_PLAINTEXT {
            return Err(StoreError::Crypto(
                "vault password verification failed".to_owned(),
            ));
        }
        Ok(cipher)
    }

    fn read_meta_required(&self, key: &str) -> Result<String, StoreError> {
        self.conn
            .query_row(
                "SELECT value FROM vault_meta WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| StoreError::Crypto(format!("missing vault_meta key `{key}`")))
    }

    /// Truncates the SQLite WAL journal and runs `VACUUM` with `secure_delete = ON` to purge
    /// deleted secrets from database freelist pages and WAL frames.
    pub fn scrub_deleted_space(&self) -> Result<(), StoreError> {
        self.conn
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM;")?;
        Ok(())
    }

    /// Inserts a single wallet (ignoring duplicate addresses) into an unencrypted vault.
    pub fn insert_wallet(&self, wallet: &Wallet) -> Result<i64, StoreError> {
        self.insert_wallet_with_cipher(wallet, None)
    }

    /// Inserts a single wallet, automatically encrypting sensitive columns with `cipher` when the
    /// vault has at-rest encryption enabled. Returns [`StoreError::VaultLocked`] if encrypted and
    /// `cipher` is `None`.
    pub fn insert_wallet_with_cipher(
        &self,
        wallet: &Wallet,
        cipher: Option<&VaultCipher>,
    ) -> Result<i64, StoreError> {
        let encrypted = self.is_encrypted()?;
        let (pk, mn, pass) = if encrypted {
            let c = cipher.ok_or(StoreError::VaultLocked)?;
            let enc_pk = encrypt_row_field(c, &wallet.address, "private_key", &wallet.private_key)?;
            let enc_mn = match &wallet.mnemonic {
                Some(m) => Some(encrypt_row_field(c, &wallet.address, "mnemonic", m)?),
                None => None,
            };
            let enc_pass = match &wallet.passphrase {
                Some(p) => Some(encrypt_row_field(c, &wallet.address, "passphrase", p)?),
                None => None,
            };
            (enc_pk, enc_mn, enc_pass)
        } else {
            (
                wallet.private_key.clone(),
                wallet.mnemonic.clone(),
                wallet.passphrase.clone(),
            )
        };

        self.conn.execute(
            "INSERT OR IGNORE INTO wallets
                (address, checksum_address, private_key, mnemonic, passphrase, hd_path, bits)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                wallet.address,
                wallet.checksum_address,
                pk,
                mn,
                pass,
                wallet.hd_path,
                i64::from(wallet.bits),
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Inserts a batch of wallets inside one atomic SQLite transaction, returning rows inserted.
    pub fn insert_batch(&mut self, wallets: &[Wallet]) -> Result<usize, StoreError> {
        self.insert_batch_with_cipher(wallets, None)
    }

    /// Inserts a batch of wallets inside one atomic SQLite transaction, encrypting sensitive fields
    /// when vault encryption is enabled.
    pub fn insert_batch_with_cipher(
        &mut self,
        wallets: &[Wallet],
        cipher: Option<&VaultCipher>,
    ) -> Result<usize, StoreError> {
        if wallets.is_empty() {
            return Ok(0);
        }
        let encrypted = self.is_encrypted()?;
        if encrypted && cipher.is_none() {
            return Err(StoreError::VaultLocked);
        }
        let tx = self.conn.transaction()?;
        let mut inserted = 0usize;
        {
            let mut stmt = tx.prepare(
                "INSERT OR IGNORE INTO wallets
                    (address, checksum_address, private_key, mnemonic, passphrase, hd_path, bits)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            for wallet in wallets {
                let (pk, mn, pass) = if let (true, Some(c)) = (encrypted, cipher) {
                    let enc_pk =
                        encrypt_row_field(c, &wallet.address, "private_key", &wallet.private_key)?;
                    let enc_mn = match &wallet.mnemonic {
                        Some(m) => Some(encrypt_row_field(c, &wallet.address, "mnemonic", m)?),
                        None => None,
                    };
                    let enc_pass = match &wallet.passphrase {
                        Some(p) => Some(encrypt_row_field(c, &wallet.address, "passphrase", p)?),
                        None => None,
                    };
                    (enc_pk, enc_mn, enc_pass)
                } else {
                    (
                        wallet.private_key.clone(),
                        wallet.mnemonic.clone(),
                        wallet.passphrase.clone(),
                    )
                };
                let changed = stmt.execute(params![
                    wallet.address,
                    wallet.checksum_address,
                    pk,
                    mn,
                    pass,
                    wallet.hd_path,
                    i64::from(wallet.bits),
                ])?;
                inserted += changed;
            }
        }
        tx.commit()?;
        Ok(inserted)
    }

    /// Returns the total number of stored wallets in the vault.
    pub fn count(&self) -> Result<u64, StoreError> {
        let total: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM wallets", [], |row| row.get(0))?;
        Ok(total.max(0) as u64)
    }

    /// Lists the most recently stored wallets from an unencrypted vault.
    pub fn list_recent(
        &self,
        query: Option<&str>,
        limit: usize,
    ) -> Result<Vec<StoredWallet>, StoreError> {
        self.list_recent_with_cipher(query, limit, None)
    }

    /// Lists the most recently stored wallets, decrypting rows with `cipher` when encrypted and
    /// optionally filtering by a case-insensitive query across address, passphrase, or HD path.
    pub fn list_recent_with_cipher(
        &self,
        query: Option<&str>,
        limit: usize,
        cipher: Option<&VaultCipher>,
    ) -> Result<Vec<StoredWallet>, StoreError> {
        let encrypted = self.is_encrypted()?;
        let cap = limit.max(1);
        let q = query.map(str::trim).filter(|s| !s.is_empty());

        if encrypted {
            let c = cipher.ok_or(StoreError::VaultLocked)?;
            let raw_rows = if q.is_some() {
                self.list_all_raw()?
            } else {
                self.list_recent_raw(cap)?
            };
            let needle = q.map(str::to_lowercase);
            let mut out = Vec::with_capacity(raw_rows.len().min(cap));
            for row in raw_rows {
                let decrypted = decrypt_stored_wallet(row, c)?;
                if let Some(ref term) = needle {
                    let hit = decrypted.wallet.address.to_lowercase().contains(term)
                        || decrypted
                            .wallet
                            .checksum_address
                            .to_lowercase()
                            .contains(term)
                        || decrypted
                            .wallet
                            .passphrase
                            .as_deref()
                            .unwrap_or("")
                            .to_lowercase()
                            .contains(term)
                        || decrypted
                            .wallet
                            .hd_path
                            .as_deref()
                            .unwrap_or("")
                            .to_lowercase()
                            .contains(term);
                    if !hit {
                        continue;
                    }
                }
                out.push(decrypted);
                if out.len() >= cap {
                    break;
                }
            }
            return Ok(out);
        }

        let capped = cap as i64;
        let mut rows_out = Vec::new();
        if let Some(term) = q {
            let pattern = format!("%{}%", term.to_lowercase());
            let mut stmt = self.conn.prepare(
                "SELECT id, address, checksum_address, private_key, mnemonic, passphrase, hd_path, bits, created_at
                 FROM wallets
                 WHERE LOWER(address) LIKE ?1
                    OR LOWER(COALESCE(passphrase, '')) LIKE ?1
                    OR LOWER(COALESCE(hd_path, '')) LIKE ?1
                 ORDER BY id DESC
                 LIMIT ?2",
            )?;
            let iter = stmt.query_map(params![pattern, capped], map_stored_wallet)?;
            for item in iter {
                rows_out.push(item?);
            }
        } else {
            return self.list_recent_raw(cap);
        }
        Ok(rows_out)
    }

    /// Deletes a stored wallet by row id and immediately scrubs freed pages/WAL space.
    pub fn delete_by_id(&self, id: i64) -> Result<bool, StoreError> {
        let removed = self
            .conn
            .execute("DELETE FROM wallets WHERE id = ?1", params![id])?;
        if removed > 0 {
            self.scrub_deleted_space()?;
        }
        Ok(removed > 0)
    }

    /// Removes every wallet from the vault and immediately scrubs freed pages/WAL space.
    pub fn clear_all(&self) -> Result<usize, StoreError> {
        let removed = self.conn.execute("DELETE FROM wallets", [])?;
        if removed > 0 {
            self.scrub_deleted_space()?;
        }
        Ok(removed)
    }

    /// Exports all stored wallets (newest first) to a UTF-8 CSV file (unencrypted vault).
    pub fn export_csv(&self, path: impl AsRef<Path>) -> Result<usize, StoreError> {
        self.export_csv_with_cipher(path, None)
    }

    /// Exports all stored wallets (newest first) to a UTF-8 CSV file, decrypting with `cipher`
    /// if the vault is encrypted, and applying restrictive OS file permissions.
    pub fn export_csv_with_cipher(
        &self,
        path: impl AsRef<Path>,
        cipher: Option<&VaultCipher>,
    ) -> Result<usize, StoreError> {
        let path = path.as_ref();
        let rows = self.list_all_decrypted(cipher)?;
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let mut writer = csv::Writer::from_path(path)?;
        writer.write_record([
            "id",
            "address",
            "checksum_address",
            "private_key",
            "mnemonic",
            "passphrase",
            "hd_path",
            "bits",
            "created_at",
        ])?;
        for row in &rows {
            writer.write_record([
                row.id.to_string(),
                row.wallet.address.clone(),
                row.wallet.checksum_address.clone(),
                row.wallet.private_key.clone(),
                row.wallet.mnemonic.clone().unwrap_or_default(),
                row.wallet.passphrase.clone().unwrap_or_default(),
                row.wallet.hd_path.clone().unwrap_or_default(),
                row.wallet.bits.to_string(),
                row.created_at.clone(),
            ])?;
        }
        writer.flush()?;
        restrict_file_permissions(path);
        Ok(rows.len())
    }

    /// Exports all stored wallets (newest first) to a formatted JSON file (unencrypted vault).
    pub fn export_json(&self, path: impl AsRef<Path>) -> Result<usize, StoreError> {
        self.export_json_with_cipher(path, None)
    }

    /// Exports all stored wallets (newest first) to a formatted JSON file, decrypting with
    /// `cipher` if the vault is encrypted, and applying restrictive OS file permissions.
    pub fn export_json_with_cipher(
        &self,
        path: impl AsRef<Path>,
        cipher: Option<&VaultCipher>,
    ) -> Result<usize, StoreError> {
        let path = path.as_ref();
        let rows = self.list_all_decrypted(cipher)?;
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let payload = serde_json::to_string_pretty(&rows)?;
        fs::write(path, payload)?;
        restrict_file_permissions(path);
        Ok(rows.len())
    }

    /// Exports all stored wallets into a post-quantum-aligned Argon2id + AES-256-GCM encrypted
    /// backup (`*.evault.json`) with restrictive OS file permissions.
    pub fn export_encrypted_backup(
        &self,
        path: impl AsRef<Path>,
        backup_password: &str,
        cipher: Option<&VaultCipher>,
    ) -> Result<usize, StoreError> {
        self.export_encrypted_backup_with_params(
            path,
            backup_password,
            cipher,
            KdfParams::PRODUCTION,
        )
    }

    /// Exports all stored wallets into an `.evault.json` backup with explicit Argon2id parameters.
    pub fn export_encrypted_backup_with_params(
        &self,
        path: impl AsRef<Path>,
        backup_password: &str,
        cipher: Option<&VaultCipher>,
        params_kdf: KdfParams,
    ) -> Result<usize, StoreError> {
        let path = path.as_ref();
        let rows = self.list_all_decrypted(cipher)?;
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let payload = encrypt_backup_json_with_params(&rows, backup_password, params_kdf)?;
        fs::write(path, payload)?;
        restrict_file_permissions(path);
        Ok(rows.len())
    }

    /// Exports a single EOA wallet private key to an Ethereum Web3 Secret Storage V3 keystore file
    /// (`keystore-*.json`) compatible with MetaMask, Geth, and Foundry `cast`.
    pub fn export_wallet_web3_v3(
        wallet: &Wallet,
        path: impl AsRef<Path>,
        password: &str,
    ) -> Result<(), StoreError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let json = encrypt_web3_v3_json(wallet, password)?;
        fs::write(path, json)?;
        restrict_file_permissions(path);
        Ok(())
    }

    fn list_all_decrypted(
        &self,
        cipher: Option<&VaultCipher>,
    ) -> Result<Vec<StoredWallet>, StoreError> {
        let encrypted = self.is_encrypted()?;
        let rows = self.list_all_raw()?;
        if !encrypted {
            return Ok(rows);
        }
        let c = cipher.ok_or(StoreError::VaultLocked)?;
        rows.into_iter()
            .map(|r| decrypt_stored_wallet(r, c))
            .collect()
    }

    fn list_recent_raw(&self, limit: usize) -> Result<Vec<StoredWallet>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, address, checksum_address, private_key, mnemonic, passphrase, hd_path, bits, created_at
             FROM wallets
             ORDER BY id DESC
             LIMIT ?1",
        )?;
        let iter = stmt.query_map(params![limit as i64], map_stored_wallet)?;
        let mut rows_out = Vec::new();
        for item in iter {
            rows_out.push(item?);
        }
        Ok(rows_out)
    }

    fn list_all_raw(&self) -> Result<Vec<StoredWallet>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, address, checksum_address, private_key, mnemonic, passphrase, hd_path, bits, created_at
             FROM wallets
             ORDER BY id DESC",
        )?;
        let iter = stmt.query_map([], map_stored_wallet)?;
        let mut rows_out = Vec::new();
        for item in iter {
            rows_out.push(item?);
        }
        Ok(rows_out)
    }
}

fn encrypt_row_field(
    cipher: &VaultCipher,
    address: &str,
    field: &str,
    value: &str,
) -> Result<String, StoreError> {
    let aad = format!("wallet:{address}:{field}");
    cipher.encrypt_field(&aad, value)
}

fn decrypt_row_field(
    cipher: &VaultCipher,
    address: &str,
    field: &str,
    value: &str,
) -> Result<String, StoreError> {
    let aad = format!("wallet:{address}:{field}");
    cipher.decrypt_field(&aad, value)
}

fn decrypt_stored_wallet(
    mut row: StoredWallet,
    cipher: &VaultCipher,
) -> Result<StoredWallet, StoreError> {
    let addr = row.wallet.address.clone();
    row.wallet.private_key =
        decrypt_row_field(cipher, &addr, "private_key", &row.wallet.private_key)?;
    row.wallet.mnemonic = match row.wallet.mnemonic.as_deref() {
        Some(m) => Some(decrypt_row_field(cipher, &addr, "mnemonic", m)?),
        None => None,
    };
    row.wallet.passphrase = match row.wallet.passphrase.as_deref() {
        Some(p) => Some(decrypt_row_field(cipher, &addr, "passphrase", p)?),
        None => None,
    };
    Ok(row)
}

fn map_stored_wallet(row: &rusqlite::Row<'_>) -> rusqlite::Result<StoredWallet> {
    let bits_i64: i64 = row.get(7)?;
    Ok(StoredWallet {
        id: row.get(0)?,
        wallet: Wallet {
            address: row.get(1)?,
            checksum_address: row.get(2)?,
            private_key: row.get(3)?,
            mnemonic: row.get(4)?,
            passphrase: row.get(5)?,
            hd_path: row.get(6)?,
            bits: u16::try_from(bits_i64).unwrap_or(0),
        },
        created_at: row.get(8)?,
    })
}

#[cfg(test)]
mod tests {
    use ecclesia_vanity_core::{DerivationPath, derive_wallet_from_entropy};

    use super::*;
    use crate::crypto::{decrypt_backup_json, decrypt_web3_v3_json};

    #[test]
    fn roundtrips_insert_query_export_and_delete() {
        let mut store = VaultStore::open_in_memory().expect("in-memory vault");
        let w1 = derive_wallet_from_entropy(&[0u8; 16], "", &DerivationPath::ethereum_default())
            .expect("w1");
        let w2 = derive_wallet_from_entropy(
            &[1u8; 32],
            "vault-pass",
            &DerivationPath::ethereum_default(),
        )
        .expect("w2");

        let inserted = store
            .insert_batch(&[w1.clone(), w2.clone()])
            .expect("batch");
        assert_eq!(inserted, 2);
        assert_eq!(store.count().expect("count"), 2);

        // Duplicate address is ignored cleanly.
        assert_eq!(store.insert_batch(&[w1]).expect("dup batch"), 0);
        assert_eq!(store.count().expect("count unchanged"), 2);

        let filtered = store.list_recent(Some("vault-pass"), 10).expect("filter");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].wallet.address, w2.address);
        assert_eq!(filtered[0].wallet.bits, 256);

        let dir = tempfile::tempdir().expect("tempdir");
        let csv_path = dir.path().join("export.csv");
        let json_path = dir.path().join("export.json");
        assert_eq!(store.export_csv(&csv_path).expect("csv export"), 2);
        assert_eq!(store.export_json(&json_path).expect("json export"), 2);

        let csv_content = fs::read_to_string(&csv_path).expect("read csv");
        assert!(csv_content.contains(&w2.address));
        assert!(csv_content.contains("vault-pass"));

        let json_content = fs::read_to_string(&json_path).expect("read json");
        let parsed: Vec<StoredWallet> = serde_json::from_str(&json_content).expect("parse json");
        assert_eq!(parsed.len(), 2);

        assert!(store.delete_by_id(filtered[0].id).expect("delete"));
        assert_eq!(store.count().expect("count after delete"), 1);
        assert_eq!(store.clear_all().expect("clear"), 1);
        assert_eq!(store.count().expect("empty"), 0);
    }

    #[test]
    fn enables_argon2id_aes256gcm_encryption_migrates_rows_and_scrubs_disk_db() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("vault.db");

        let w1 = derive_wallet_from_entropy(
            &[0u8; 16],
            "super-secret-pass",
            &DerivationPath::ethereum_default(),
        )
        .expect("w1");
        let w2 = derive_wallet_from_entropy(
            &[9u8; 32],
            "second-pass",
            &DerivationPath::ethereum_default(),
        )
        .expect("w2");

        let mut store = VaultStore::open(&db_path).expect("open disk vault");
        assert!(!store.is_encrypted().expect("not encrypted yet"));
        store.insert_wallet(&w1).expect("insert plaintext w1");

        // Enable encryption and migrate existing plaintext row.
        let cipher = store
            .enable_encryption_with_params("vault-master-2026!", KdfParams::FAST_TEST)
            .expect("enable encryption");
        assert!(store.is_encrypted().expect("encrypted now"));

        // Locked reads/writes MUST fail with VaultLocked.
        assert!(matches!(
            store.list_recent_with_cipher(None, 10, None),
            Err(StoreError::VaultLocked)
        ));
        assert!(matches!(
            store.insert_wallet_with_cipher(&w2, None),
            Err(StoreError::VaultLocked)
        ));

        // Unlocked insert + query + passphrase search work cleanly.
        store
            .insert_wallet_with_cipher(&w2, Some(&cipher))
            .expect("insert encrypted w2");

        let all = store
            .list_recent_with_cipher(None, 10, Some(&cipher))
            .expect("list unlocked");
        assert_eq!(all.len(), 2);

        let filtered = store
            .list_recent_with_cipher(Some("super-secret"), 10, Some(&cipher))
            .expect("search encrypted passphrase");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].wallet.mnemonic, w1.mnemonic);
        assert_eq!(filtered[0].wallet.private_key, w1.private_key);

        // Wrong password fails unlock; right password succeeds.
        assert!(store.unlock("wrong-password").is_err());
        let unlocked2 = store.unlock("vault-master-2026!").expect("unlock ok");
        let again = store
            .list_recent_with_cipher(None, 10, Some(&unlocked2))
            .expect("read after re-unlock");
        assert_eq!(again.len(), 2);

        // Raw database bytes on disk must NOT contain the plaintext private key or passphrase!
        drop(store);
        let raw_db = fs::read(&db_path).expect("read raw db bytes");
        assert!(
            !raw_db
                .windows(w1.private_key.len())
                .any(|win| win == w1.private_key.as_bytes()),
            "plaintext private key leaked in SQLite file after encryption + VACUUM!"
        );
        assert!(
            !raw_db
                .windows(b"super-secret-pass".len())
                .any(|win| win == b"super-secret-pass"),
            "plaintext passphrase leaked in SQLite file after encryption + VACUUM!"
        );

        // Encrypted backup (.evault.json) + Web3 Keystore V3 export roundtrip.
        let store = VaultStore::open(&db_path).expect("reopen vault");
        let backup_path = dir.path().join("backup.evault.json");
        let n = store
            .export_encrypted_backup_with_params(
                &backup_path,
                "backup-pw",
                Some(&unlocked2),
                KdfParams::FAST_TEST,
            )
            .expect("backup export");
        assert_eq!(n, 2);
        let restored = decrypt_backup_json(
            &fs::read_to_string(&backup_path).expect("read"),
            "backup-pw",
        )
        .expect("decrypt backup");
        assert_eq!(restored.len(), 2);

        let ks_path = dir.path().join("keystore.json");
        VaultStore::export_wallet_web3_v3(&w1, &ks_path, "ks-pw").expect("v3 export");
        let recovered_pk =
            decrypt_web3_v3_json(&fs::read_to_string(&ks_path).expect("read ks"), "ks-pw")
                .expect("decrypt v3");
        assert_eq!(hex::encode(*recovered_pk), w1.private_key);
    }
}
