//! Bundled SQLite3 WAL vault persistence, forensic page scrubbing, Argon2id + AES-256-GCM
//! field-level encryption, and CSV / JSON / `.evault.json` / Web3 Keystore V3 export.

use std::{
    ffi::OsString,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use ecclesia_vanity_core::{Wallet, format_eip55_address, inspect_private_key_hex, parse_hex_20};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{
    crypto::{
        KdfParams, VaultCipher, decrypt_backup_json, encrypt_backup_json_with_params,
        encrypt_web3_v3_json, fill_random,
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

/// Summary returned after restoring an encrypted `.evault.json` backup into a [`VaultStore`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackupRestoreReport {
    /// Total wallet rows decrypted from the backup file.
    pub total_in_backup: usize,
    /// Number of newly inserted wallet rows.
    pub inserted: usize,
    /// Number of backup wallets already present in the vault (deduplicated by address).
    pub skipped_duplicates: usize,
}

/// Details for one damaged or tampered encrypted row skipped during resilient loading or export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorruptedRowReport {
    /// SQLite row ID of the unreadable record.
    pub id: i64,
    /// Stored address string recorded on disk (unverified).
    pub stored_address: String,
    /// Reason why decryption or integrity verification rejected this row.
    pub reason: String,
}

/// Outcome returned by [`VaultStore::list_recent_resilient`].
#[derive(Debug, Clone)]
pub struct VaultLoadReport {
    /// Successfully decrypted and verified wallets.
    pub wallets: Vec<StoredWallet>,
    /// Damaged rows skipped instead of blocking access to the rest of the vault.
    pub corrupted: Vec<CorruptedRowReport>,
}

/// Outcome returned by resilient vault exports (`export_*_resilient`).
#[derive(Debug, Clone)]
pub struct VaultExportReport {
    /// Number of verified wallets written to the destination file.
    pub exported: usize,
    /// Damaged rows skipped so intact wallets remain recoverable.
    pub corrupted: Vec<CorruptedRowReport>,
}

/// Ensures `dir` exists, setting owner-only permissions (`0o700`) on Unix when creating new
/// directories.
fn ensure_private_parent_dir(path: &Path) -> std::io::Result<()> {
    let Some(parent) = path.parent() else {
        return Ok(());
    };
    if parent.as_os_str().is_empty() || parent.exists() {
        return Ok(());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(parent)
    }
}

/// Returns a sibling SQLite sidecar path (`<db_path><suffix>`, e.g. `-wal` or `-shm`).
fn sidecar_path(db_path: &Path, suffix: &str) -> PathBuf {
    let mut os = OsString::from(db_path.as_os_str());
    os.push(suffix);
    PathBuf::from(os)
}

/// Pre-creates a sensitive file with owner-only `0o600` permissions on Unix before SQLite opens it
/// so `-wal` and `-shm` sidecar files are never created with group/world-readable umask bits.
#[cfg(unix)]
fn precreate_private_file(path: &Path) {
    use std::os::unix::fs::OpenOptionsExt;
    let _ = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .mode(0o600)
        .open(path);
    restrict_file_permissions(path);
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

/// Tightens permissions and search-indexer exclusions on the SQLite database plus its `-wal` and
/// `-shm` sidecar files whenever they exist on disk.
pub(crate) fn restrict_vault_sidecars(db_path: &Path) {
    restrict_file_permissions(db_path);
    for suffix in ["-wal", "-shm"] {
        let p = sidecar_path(db_path, suffix);
        if p.exists() {
            restrict_file_permissions(&p);
        }
    }
}

/// Atomically writes `bytes` to `path` using a CSPRNG-randomized sibling temporary file created
/// exclusively (`O_CREAT | O_EXCL` / `CREATE_NEW`, preventing planted-symlink hijacking), with
/// owner-only (`0o600`) Unix permissions BEFORE a single sensitive byte is written and
/// `FILE_ATTRIBUTE_NOT_CONTENT_INDEXED` on Windows.
pub fn write_sensitive_file_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    ensure_private_parent_dir(path)?;

    let mut last_err = None;
    let mut created: Option<(PathBuf, fs::File)> = None;
    for _ in 0..8 {
        let mut nonce = [0u8; 16];
        getrandom::fill(&mut nonce)
            .map_err(|e| std::io::Error::other(format!("OS CSPRNG failed: {e}")))?;
        let suffix = format!(".{}.tmp", hex::encode(nonce));
        let candidate = sidecar_path(path, &suffix);

        #[cfg(unix)]
        let open_res = {
            use std::os::unix::fs::OpenOptionsExt;
            fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(&candidate)
        };
        #[cfg(not(unix))]
        let open_res = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&candidate);

        match open_res {
            Ok(file) => {
                created = Some((candidate, file));
                break;
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                last_err = Some(err);
                continue;
            }
            Err(err) => return Err(err),
        }
    }

    let (tmp, mut file) = created.ok_or_else(|| {
        last_err.unwrap_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "failed to allocate unique temporary export file",
            )
        })
    })?;

    #[cfg(windows)]
    windows_fs::mark_not_content_indexed(&tmp);

    if let Err(err) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    drop(file);

    if let Err(rename_err) = fs::rename(&tmp, path) {
        // On Windows, `rename` can fail if `path` already exists; replace without following links.
        #[cfg(windows)]
        {
            if path.exists() {
                let _ = fs::remove_file(path);
            }
            if let Err(second_err) = fs::rename(&tmp, path) {
                let _ = fs::remove_file(&tmp);
                return Err(second_err);
            }
            let _ = rename_err;
        }
        #[cfg(not(windows))]
        {
            let _ = fs::remove_file(&tmp);
            return Err(rename_err);
        }
    }
    restrict_file_permissions(path);
    Ok(())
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
    db_path: Option<PathBuf>,
}

impl VaultStore {
    /// Opens or creates a SQLite vault at `path`, creating private parent directories (`0o700` on
    /// Unix) and pre-securing the database plus `-wal`/`-shm` sidecars (`0o600` on Unix,
    /// `FILE_ATTRIBUTE_NOT_CONTENT_INDEXED` on Windows).
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref();
        ensure_private_parent_dir(path)?;
        #[cfg(unix)]
        {
            precreate_private_file(path);
            precreate_private_file(&sidecar_path(path, "-wal"));
            precreate_private_file(&sidecar_path(path, "-shm"));
        }
        let conn = Connection::open(path)?;
        let store = Self {
            conn,
            db_path: Some(path.to_path_buf()),
        };
        store.configure_and_migrate()?;
        restrict_vault_sidecars(path);
        Ok(store)
    }

    /// Opens an ephemeral in-memory SQLite vault (intended for tests).
    pub fn open_in_memory() -> Result<Self, StoreError> {
        let conn = Connection::open_in_memory()?;
        let store = Self {
            conn,
            db_path: None,
        };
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
        if let Some(path) = &self.db_path {
            restrict_vault_sidecars(path);
        }
        Ok(())
    }

    /// Inserts a single wallet (ignoring duplicate addresses) into an unencrypted vault.
    pub fn insert_wallet(&self, wallet: &Wallet) -> Result<i64, StoreError> {
        self.insert_wallet_with_cipher(wallet, None)
    }

    /// Inserts a single wallet, automatically encrypting sensitive columns with `cipher` when the
    /// vault has at-rest encryption enabled. Returns [`StoreError::VaultLocked`] if encrypted and
    /// `cipher` is `None`, or [`StoreError::VaultEncryptionMismatch`] if `cipher` is supplied for
    /// a database that is no longer encrypted (e.g. after an external vault reset).
    pub fn insert_wallet_with_cipher(
        &self,
        wallet: &Wallet,
        cipher: Option<&VaultCipher>,
    ) -> Result<i64, StoreError> {
        let encrypted = self.is_encrypted()?;
        if !encrypted && cipher.is_some() {
            return Err(StoreError::VaultEncryptionMismatch);
        }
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
        if !encrypted && cipher.is_some() {
            return Err(StoreError::VaultEncryptionMismatch);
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
    ///
    /// Returns an error immediately if any loaded encrypted row fails decryption or verification;
    /// prefer [`Self::list_recent_resilient`] in UI and recovery paths so one damaged row never
    /// blocks access to intact wallets.
    pub fn list_recent_with_cipher(
        &self,
        query: Option<&str>,
        limit: usize,
        cipher: Option<&VaultCipher>,
    ) -> Result<Vec<StoredWallet>, StoreError> {
        let report = self.list_recent_resilient(query, limit, cipher)?;
        if let Some(bad) = report.corrupted.first() {
            return Err(StoreError::Crypto(format!(
                "row #{} ({}): {}",
                bad.id, bad.stored_address, bad.reason
            )));
        }
        Ok(report.wallets)
    }

    /// Lists the most recently stored wallets while skipping damaged or tampered encrypted rows
    /// instead of blocking the entire vault, reporting every skipped row in
    /// [`VaultLoadReport::corrupted`].
    pub fn list_recent_resilient(
        &self,
        query: Option<&str>,
        limit: usize,
        cipher: Option<&VaultCipher>,
    ) -> Result<VaultLoadReport, StoreError> {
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
            let mut corrupted = Vec::new();
            for row in raw_rows {
                let row_id = row.id;
                let stored_addr = row.wallet.address.clone();
                let decrypted = match decrypt_stored_wallet(row, c) {
                    Ok(w) => w,
                    Err(err) => {
                        corrupted.push(CorruptedRowReport {
                            id: row_id,
                            stored_address: stored_addr,
                            reason: err.to_string(),
                        });
                        continue;
                    }
                };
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
            return Ok(VaultLoadReport {
                wallets: out,
                corrupted,
            });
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
            rows_out = self.list_recent_raw(cap)?;
        }
        Ok(VaultLoadReport {
            wallets: rows_out,
            corrupted: Vec::new(),
        })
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

    /// Permanently resets the vault: deletes all stored wallets, removes at-rest encryption
    /// metadata (`vault_meta`), and scrubs freed SQLite pages and WAL frames via `secure_delete`
    /// and `VACUUM`. Does not require the previous master password, allowing users to wipe old
    /// encrypted items and start fresh cleanly.
    pub fn reset_vault(&mut self) -> Result<usize, StoreError> {
        let tx = self.conn.transaction()?;
        let removed = tx.execute("DELETE FROM wallets", [])?;
        tx.execute("DELETE FROM vault_meta", [])?;
        tx.commit()?;
        self.scrub_deleted_space()?;
        Ok(removed)
    }

    /// Exports all stored wallets (newest first) to a UTF-8 CSV file (unencrypted vault).
    pub fn export_csv(&self, path: impl AsRef<Path>) -> Result<usize, StoreError> {
        self.export_csv_with_cipher(path, None)
    }

    /// Exports all stored wallets (newest first) to a UTF-8 CSV file, decrypting with `cipher`
    /// if the vault is encrypted, and writing atomically with restrictive OS file permissions.
    pub fn export_csv_with_cipher(
        &self,
        path: impl AsRef<Path>,
        cipher: Option<&VaultCipher>,
    ) -> Result<usize, StoreError> {
        let report = self.export_csv_resilient(path, cipher)?;
        Ok(report.exported)
    }

    /// Exports all intact wallets to a UTF-8 CSV file while skipping any damaged encrypted rows
    /// and returning them in [`VaultExportReport::corrupted`].
    pub fn export_csv_resilient(
        &self,
        path: impl AsRef<Path>,
        cipher: Option<&VaultCipher>,
    ) -> Result<VaultExportReport, StoreError> {
        let (rows, corrupted) = self.list_all_decrypted_resilient(cipher)?;
        let exported = export_wallets_csv(path, &rows)?;
        Ok(VaultExportReport {
            exported,
            corrupted,
        })
    }

    /// Exports all stored wallets (newest first) to a formatted JSON file (unencrypted vault).
    pub fn export_json(&self, path: impl AsRef<Path>) -> Result<usize, StoreError> {
        self.export_json_with_cipher(path, None)
    }

    /// Exports all stored wallets (newest first) to a formatted JSON file, decrypting with
    /// `cipher` if the vault is encrypted, and writing atomically with restrictive OS permissions.
    pub fn export_json_with_cipher(
        &self,
        path: impl AsRef<Path>,
        cipher: Option<&VaultCipher>,
    ) -> Result<usize, StoreError> {
        let report = self.export_json_resilient(path, cipher)?;
        Ok(report.exported)
    }

    /// Exports all intact wallets to a formatted JSON file while skipping any damaged encrypted
    /// rows and returning them in [`VaultExportReport::corrupted`].
    pub fn export_json_resilient(
        &self,
        path: impl AsRef<Path>,
        cipher: Option<&VaultCipher>,
    ) -> Result<VaultExportReport, StoreError> {
        let (rows, corrupted) = self.list_all_decrypted_resilient(cipher)?;
        let exported = export_wallets_json(path, &rows)?;
        Ok(VaultExportReport {
            exported,
            corrupted,
        })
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
        let report = self.export_encrypted_backup_resilient_with_params(
            path,
            backup_password,
            cipher,
            params_kdf,
        )?;
        Ok(report.exported)
    }

    /// Exports all intact wallets into an `.evault.json` backup while skipping any damaged rows
    /// and returning them in [`VaultExportReport::corrupted`].
    pub fn export_encrypted_backup_resilient(
        &self,
        path: impl AsRef<Path>,
        backup_password: &str,
        cipher: Option<&VaultCipher>,
    ) -> Result<VaultExportReport, StoreError> {
        self.export_encrypted_backup_resilient_with_params(
            path,
            backup_password,
            cipher,
            KdfParams::PRODUCTION,
        )
    }

    /// Exports all intact wallets into an `.evault.json` backup with explicit Argon2id parameters
    /// while skipping damaged rows so intact keys remain recoverable.
    pub fn export_encrypted_backup_resilient_with_params(
        &self,
        path: impl AsRef<Path>,
        backup_password: &str,
        cipher: Option<&VaultCipher>,
        params_kdf: KdfParams,
    ) -> Result<VaultExportReport, StoreError> {
        let (rows, corrupted) = self.list_all_decrypted_resilient(cipher)?;
        let exported =
            export_wallets_encrypted_backup_with_params(path, &rows, backup_password, params_kdf)?;
        Ok(VaultExportReport {
            exported,
            corrupted,
        })
    }

    /// Decrypts an `.evault.json` encrypted backup (enforcing Argon2id resource bounds),
    /// verifies every EOA wallet's private key against its address, and restores rows into this
    /// vault (re-encrypting with `active_cipher` when vault encryption is enabled).
    pub fn import_encrypted_backup(
        &mut self,
        path: impl AsRef<Path>,
        backup_password: &str,
        active_cipher: Option<&VaultCipher>,
    ) -> Result<BackupRestoreReport, StoreError> {
        let encrypted = self.is_encrypted()?;
        if encrypted && active_cipher.is_none() {
            return Err(StoreError::VaultLocked);
        }
        if !encrypted && active_cipher.is_some() {
            return Err(StoreError::VaultEncryptionMismatch);
        }
        let raw = fs::read_to_string(path.as_ref())?;
        let restored_rows = decrypt_backup_json(&raw, backup_password)?;
        let total_in_backup = restored_rows.len();

        let mut verified = Vec::with_capacity(total_in_backup);
        for mut row in restored_rows {
            verify_and_normalize_wallet(&mut row.wallet)?;
            verified.push(row.wallet);
        }

        let inserted = self.insert_batch_with_cipher(&verified, active_cipher)?;
        if let Some(db) = &self.db_path {
            restrict_vault_sidecars(db);
        }
        Ok(BackupRestoreReport {
            total_in_backup,
            inserted,
            skipped_duplicates: total_in_backup.saturating_sub(inserted),
        })
    }

    /// Exports a single EOA wallet private key to an Ethereum Web3 Secret Storage V3 keystore file
    /// (`keystore-*.json`) compatible with MetaMask, Geth, and Foundry `cast`.
    pub fn export_wallet_web3_v3(
        wallet: &Wallet,
        path: impl AsRef<Path>,
        password: &str,
    ) -> Result<(), StoreError> {
        let path = path.as_ref();
        let json = encrypt_web3_v3_json(wallet, password)?;
        write_sensitive_file_atomic(path, json.as_bytes())?;
        Ok(())
    }

    fn list_all_decrypted_resilient(
        &self,
        cipher: Option<&VaultCipher>,
    ) -> Result<(Vec<StoredWallet>, Vec<CorruptedRowReport>), StoreError> {
        let encrypted = self.is_encrypted()?;
        let rows = self.list_all_raw()?;
        if !encrypted {
            return Ok((rows, Vec::new()));
        }
        let c = cipher.ok_or(StoreError::VaultLocked)?;
        let mut ok_rows = Vec::with_capacity(rows.len());
        let mut corrupted = Vec::new();
        for row in rows {
            let row_id = row.id;
            let stored_addr = row.wallet.address.clone();
            match decrypt_stored_wallet(row, c) {
                Ok(w) => ok_rows.push(w),
                Err(err) => corrupted.push(CorruptedRowReport {
                    id: row_id,
                    stored_address: stored_addr,
                    reason: err.to_string(),
                }),
            }
        }
        Ok((ok_rows, corrupted))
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

/// Exports an arbitrary slice of [`StoredWallet`] records (for example in-memory live matches) to
/// a UTF-8 CSV file atomically with restrictive OS permissions.
pub fn export_wallets_csv(
    path: impl AsRef<Path>,
    rows: &[StoredWallet],
) -> Result<usize, StoreError> {
    let mut buf = Zeroizing::new(Vec::new());
    {
        let mut writer = csv::Writer::from_writer(&mut *buf);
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
        for row in rows {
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
    }
    write_sensitive_file_atomic(path.as_ref(), &buf)?;
    Ok(rows.len())
}

/// Exports an arbitrary slice of [`StoredWallet`] records to a formatted JSON file atomically with
/// restrictive OS permissions.
pub fn export_wallets_json(
    path: impl AsRef<Path>,
    rows: &[StoredWallet],
) -> Result<usize, StoreError> {
    let payload = Zeroizing::new(serde_json::to_vec_pretty(rows)?);
    write_sensitive_file_atomic(path.as_ref(), &payload)?;
    Ok(rows.len())
}

/// Exports an arbitrary slice of [`StoredWallet`] records into an Argon2id + AES-256-GCM encrypted
/// `.evault.json` backup using production KDF parameters.
pub fn export_wallets_encrypted_backup(
    path: impl AsRef<Path>,
    rows: &[StoredWallet],
    backup_password: &str,
) -> Result<usize, StoreError> {
    export_wallets_encrypted_backup_with_params(path, rows, backup_password, KdfParams::PRODUCTION)
}

/// Exports an arbitrary slice of [`StoredWallet`] records into an Argon2id + AES-256-GCM encrypted
/// `.evault.json` backup using explicit Argon2id parameters.
pub fn export_wallets_encrypted_backup_with_params(
    path: impl AsRef<Path>,
    rows: &[StoredWallet],
    backup_password: &str,
    params_kdf: KdfParams,
) -> Result<usize, StoreError> {
    let payload = encrypt_backup_json_with_params(rows, backup_password, params_kdf)?;
    write_sensitive_file_atomic(path.as_ref(), payload.as_bytes())?;
    Ok(rows.len())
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

/// Re-derives and verifies `checksum_address` (and for EOA wallets, verifies the decrypted private
/// key derives the exact AAD-bound `address`) so a tampered SQLite `checksum_address` column can
/// never display a spoofed receive address.
fn verify_and_normalize_wallet(wallet: &mut Wallet) -> Result<(), StoreError> {
    if wallet.is_create2() {
        let raw_addr = parse_hex_20("address", &wallet.address).map_err(|_| {
            StoreError::Crypto("vault integrity error: invalid CREATE2 address bytes".to_owned())
        })?;
        wallet.checksum_address = format_eip55_address(&raw_addr);
        return Ok(());
    }

    let derived = inspect_private_key_hex(&wallet.private_key).map_err(|_| {
        StoreError::Crypto(
            "vault integrity error: decrypted private key is invalid secp256k1 scalar".to_owned(),
        )
    })?;
    if !derived.address.eq_ignore_ascii_case(&wallet.address) {
        return Err(StoreError::Crypto(
            "vault integrity error: stored address does not match decrypted private key".to_owned(),
        ));
    }
    wallet.address = derived.address.clone();
    wallet.checksum_address = derived.checksum_address.clone();
    Ok(())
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
    verify_and_normalize_wallet(&mut row.wallet)?;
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

        // Encrypted backup (.evault.json) + restore + tamper verification + Web3 Keystore V3 roundtrip.
        let mut store = VaultStore::open(&db_path).expect("reopen vault");

        // Regression test (L3): tampering with the unencrypted `checksum_address` column cannot
        // spoof the receive address returned by `list_recent_with_cipher`.
        store
            .conn
            .execute(
                "UPDATE wallets SET checksum_address = '0x000000000000000000000000000000000000dEaD' WHERE address = ?1",
                params![w1.address],
            )
            .expect("tamper checksum_address");
        let after_tamper = store
            .list_recent_with_cipher(Some(&w1.address), 10, Some(&unlocked2))
            .expect("decrypt re-derives true checksum");
        assert_eq!(after_tamper.len(), 1);
        assert_eq!(
            after_tamper[0].wallet.checksum_address, w1.checksum_address,
            "decrypted wallet must re-derive authentic EIP-55 checksum from private key"
        );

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

        // Regression test (L1): clear vault and restore from `.evault.json` into encrypted vault.
        assert_eq!(store.clear_all().expect("clear before restore"), 2);
        assert_eq!(store.count().expect("empty after clear"), 0);
        // Locked restore must fail with VaultLocked.
        assert!(matches!(
            store.import_encrypted_backup(&backup_path, "backup-pw", None),
            Err(StoreError::VaultLocked)
        ));
        let report = store
            .import_encrypted_backup(&backup_path, "backup-pw", Some(&unlocked2))
            .expect("restore backup into unlocked encrypted vault");
        assert_eq!(
            report,
            BackupRestoreReport {
                total_in_backup: 2,
                inserted: 2,
                skipped_duplicates: 0,
            }
        );
        // Restoring the same backup again skips duplicates cleanly.
        let report_dup = store
            .import_encrypted_backup(&backup_path, "backup-pw", Some(&unlocked2))
            .expect("re-restore skips duplicates");
        assert_eq!(report_dup.inserted, 0);
        assert_eq!(report_dup.skipped_duplicates, 2);

        let ks_path = dir.path().join("keystore.json");
        VaultStore::export_wallet_web3_v3(&w1, &ks_path, "ks-pw").expect("v3 export");
        let recovered_pk =
            decrypt_web3_v3_json(&fs::read_to_string(&ks_path).expect("read ks"), "ks-pw")
                .expect("decrypt v3");
        assert_eq!(hex::encode(*recovered_pk), w1.private_key);

        // Resetting an encrypted vault without the old password deletes all saved items, clears
        // encryption metadata, scrubs freed pages, and allows setting a fresh master password.
        let wiped = store.reset_vault().expect("reset encrypted vault");
        assert_eq!(wiped, 2);
        assert!(!store.is_encrypted().expect("unencrypted after reset"));
        assert_eq!(store.count().expect("empty after reset"), 0);
        let new_cipher = store
            .enable_encryption_with_params("brand-new-master-2026", KdfParams::FAST_TEST)
            .expect("re-encrypt after reset");
        store
            .insert_wallet_with_cipher(&w1, Some(&new_cipher))
            .expect("insert after reset");
        assert_eq!(store.count().expect("count after re-encrypt"), 1);
    }

    #[cfg(unix)]
    #[test]
    fn unix_vault_db_wal_shm_and_exports_enforce_owner_only_0600_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().expect("tempdir");
        let nested = dir.path().join("private_vault");
        let db_path = nested.join("vault.db");
        let store = VaultStore::open(&db_path).expect("open unix vault");
        let w1 = derive_wallet_from_entropy(&[2u8; 16], "", &DerivationPath::ethereum_default())
            .expect("w1");
        store.insert_wallet(&w1).expect("insert");

        let dir_mode = fs::metadata(&nested)
            .expect("dir meta")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(dir_mode, 0o700, "vault dir must be 0o700");

        for p in [
            db_path.clone(),
            sidecar_path(&db_path, "-wal"),
            sidecar_path(&db_path, "-shm"),
        ] {
            if p.exists() {
                let mode = fs::metadata(&p).expect("meta").permissions().mode() & 0o777;
                assert_eq!(
                    mode & 0o077,
                    0,
                    "vault file {} leaked group/other permissions: {:o}",
                    p.display(),
                    mode
                );
            }
        }

        let export_path = nested.join("export.json");
        store.export_json(&export_path).expect("export json");
        let export_mode = fs::metadata(&export_path)
            .expect("export meta")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(export_mode & 0o077, 0, "export must be owner-only");
    }

    #[test]
    fn refuses_stale_cipher_after_vault_reset_and_never_writes_plaintext() {
        let mut store = VaultStore::open_in_memory().expect("in-memory vault");
        let w1 = derive_wallet_from_entropy(&[10u8; 16], "", &DerivationPath::ethereum_default())
            .expect("w1");
        let w2 = derive_wallet_from_entropy(&[11u8; 16], "", &DerivationPath::ethereum_default())
            .expect("w2");

        let stale_cipher = store
            .enable_encryption_with_params("initial-master-pw", KdfParams::FAST_TEST)
            .expect("encrypt");
        store
            .insert_wallet_with_cipher(&w1, Some(&stale_cipher))
            .expect("insert w1");

        // Simulate external reset while another writer still holds `stale_cipher` (N7).
        assert_eq!(store.reset_vault().expect("reset"), 1);
        assert!(!store.is_encrypted().expect("unencrypted"));

        assert!(matches!(
            store.insert_wallet_with_cipher(&w2, Some(&stale_cipher)),
            Err(StoreError::VaultEncryptionMismatch)
        ));
        assert!(matches!(
            store.insert_batch_with_cipher(&[w2], Some(&stale_cipher)),
            Err(StoreError::VaultEncryptionMismatch)
        ));
        assert_eq!(
            store.count().expect("count must stay 0"),
            0,
            "stale cipher writer must never insert plaintext rows"
        );
    }

    #[test]
    fn resilient_load_and_export_skip_damaged_encrypted_rows_and_recover_intact_wallets() {
        let mut store = VaultStore::open_in_memory().expect("in-memory vault");
        let cipher = store
            .enable_encryption_with_params("resilient-pw", KdfParams::FAST_TEST)
            .expect("encrypt");

        let mut wallets = Vec::new();
        for i in 1u8..=4 {
            let w = derive_wallet_from_entropy(&[i; 16], "", &DerivationPath::ethereum_default())
                .expect("wallet");
            store
                .insert_wallet_with_cipher(&w, Some(&cipher))
                .expect("insert");
            wallets.push(w);
        }

        // Corrupt row #2's ciphertext on disk (N5).
        store
            .conn
            .execute(
                "UPDATE wallets SET private_key = 'corrupted-not-valid-aead' WHERE address = ?1",
                params![wallets[1].address],
            )
            .expect("corrupt row");

        let loaded = store
            .list_recent_resilient(None, 20, Some(&cipher))
            .expect("resilient list succeeds");
        assert_eq!(loaded.wallets.len(), 3, "3 intact wallets recovered");
        assert_eq!(loaded.corrupted.len(), 1, "1 damaged row reported");
        assert_eq!(loaded.corrupted[0].stored_address, wallets[1].address);

        let dir = tempfile::tempdir().expect("tempdir");
        let csv_rep = store
            .export_csv_resilient(dir.path().join("ok.csv"), Some(&cipher))
            .expect("resilient csv");
        assert_eq!(csv_rep.exported, 3);
        assert_eq!(csv_rep.corrupted.len(), 1);

        let json_rep = store
            .export_json_resilient(dir.path().join("ok.json"), Some(&cipher))
            .expect("resilient json");
        assert_eq!(json_rep.exported, 3);
        assert_eq!(json_rep.corrupted.len(), 1);

        let bak_rep = store
            .export_encrypted_backup_resilient_with_params(
                dir.path().join("ok.evault.json"),
                "bak-pw",
                Some(&cipher),
                KdfParams::FAST_TEST,
            )
            .expect("resilient backup");
        assert_eq!(bak_rep.exported, 3);
        assert_eq!(bak_rep.corrupted.len(), 1);
    }

    #[test]
    fn atomic_sensitive_write_ignores_planted_predictable_tmp_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("export.json");
        let planted_tmp = dir.path().join("export.json.tmp");
        fs::write(&planted_tmp, b"planted-decoy").expect("plant predictable tmp");

        write_sensitive_file_atomic(&target, b"{\"ok\":true}").expect("atomic write");
        assert_eq!(fs::read(&target).expect("read target"), b"{\"ok\":true}");
        assert_eq!(
            fs::read(&planted_tmp).expect("planted tmp untouched"),
            b"planted-decoy",
            "atomic writer must use randomized exclusive temp files, never predictable .tmp (N11)"
        );
    }
}
