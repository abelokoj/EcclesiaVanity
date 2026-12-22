//! Error types for SQLite vault persistence, passphrase file loading, and export routines.

use thiserror::Error;

/// Errors returned by vault database and file I/O operations.
#[derive(Debug, Error)]
pub enum StoreError {
    /// Underlying SQLite error from `rusqlite`.
    #[error("SQLite vault error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    /// Filesystem I/O error.
    #[error("file I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// CSV serialization error.
    #[error("CSV export error: {0}")]
    Csv(#[from] csv::Error),

    /// JSON serialization error.
    #[error("JSON export error: {0}")]
    Json(#[from] serde_json::Error),

    /// Cryptographic encryption, decryption, KDF, or authentication error.
    #[error("vault cryptography error: {0}")]
    Crypto(String),

    /// Attempted to read or write an encrypted vault while locked.
    #[error("vault is locked; unlock with your vault master password first")]
    VaultLocked,

    /// Caller supplied a vault encryption cipher, but the database on disk is no longer encrypted
    /// (for example after an external `--reset-vault`), so writing would silently persist plaintext.
    #[error(
        "vault encryption state changed (expected encrypted vault, found unencrypted database); refusing to write plaintext keys"
    )]
    VaultEncryptionMismatch,
}
