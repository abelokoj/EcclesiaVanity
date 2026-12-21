//! Bundled SQLite WAL vault persistence, Argon2id + AES-256-GCM encryption, and export helpers.

pub mod crypto;
pub mod error;
pub mod passphrases;
pub mod vault;

pub use crypto::{
    EncryptedVaultBackup, KdfParams, VaultCipher, Web3KeystoreV3, decrypt_backup_json,
    decrypt_web3_v3_json, encrypt_backup_json, encrypt_backup_json_with_params,
    encrypt_web3_v3_json, encrypt_web3_v3_json_with_iterations,
};
pub use error::StoreError;
pub use passphrases::{collect_passphrases, load_passphrases_from_file};
pub use vault::{StoredWallet, VaultStore, restrict_file_permissions};
