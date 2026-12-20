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
}
