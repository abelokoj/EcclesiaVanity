//! Bundled SQLite WAL vault persistence, Argon2id + AES-256-GCM encryption, and export helpers.

pub mod crypto;
pub mod error;
pub mod passphrases;
pub mod vault;

pub use crypto::{
    EncryptedVaultBackup, KdfParams, MAX_ARGON2_M_COST_KIB, MAX_ARGON2_P_COST, MAX_ARGON2_T_COST,
    MAX_WEB3_V3_PBKDF2_ITERATIONS, MIN_ARGON2_M_COST_KIB, MIN_ARGON2_P_COST, MIN_ARGON2_T_COST,
    MIN_WEB3_V3_PBKDF2_ITERATIONS, VaultCipher, Web3KeystoreV3, decrypt_backup_json,
    decrypt_web3_v3_json, encrypt_backup_json, encrypt_backup_json_with_params,
    encrypt_web3_v3_json, encrypt_web3_v3_json_with_iterations,
};
pub use error::StoreError;
pub use passphrases::{collect_passphrases, load_passphrases_from_file};
pub use vault::{
    BackupRestoreReport, CorruptedRowReport, StoredWallet, VaultExportReport, VaultLoadReport,
    VaultStore, export_wallets_csv, export_wallets_encrypted_backup,
    export_wallets_encrypted_backup_with_params, export_wallets_json, restrict_file_permissions,
    write_sensitive_file_atomic,
};
