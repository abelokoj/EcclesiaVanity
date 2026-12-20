//! Bundled SQLite WAL vault persistence, passphrase file loading, and export helpers.

pub mod error;
pub mod passphrases;
pub mod vault;

pub use error::StoreError;
pub use passphrases::{collect_passphrases, load_passphrases_from_file};
pub use vault::{StoredWallet, VaultStore};
