//! Bundled SQLite3 WAL vault persistence and CSV/JSON export for matched wallets.

use std::{fs, path::Path};

use ecclesia_vanity_core::Wallet;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use crate::error::StoreError;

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

/// Thread-confined SQLite3 vault store configured in WAL mode.
pub struct VaultStore {
    conn: Connection,
}

impl VaultStore {
    /// Opens or creates a SQLite vault at `path`, creating parent directories as needed.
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

    /// Inserts a single wallet (ignoring duplicate addresses) and returns its row id.
    pub fn insert_wallet(&self, wallet: &Wallet) -> Result<i64, StoreError> {
        self.conn.execute(
            "INSERT OR IGNORE INTO wallets
                (address, checksum_address, private_key, mnemonic, passphrase, hd_path, bits)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                wallet.address,
                wallet.checksum_address,
                wallet.private_key,
                wallet.mnemonic,
                wallet.passphrase,
                wallet.hd_path,
                i64::from(wallet.bits),
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Inserts a batch of wallets inside one atomic SQLite transaction, returning rows inserted.
    pub fn insert_batch(&mut self, wallets: &[Wallet]) -> Result<usize, StoreError> {
        if wallets.is_empty() {
            return Ok(0);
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
                let changed = stmt.execute(params![
                    wallet.address,
                    wallet.checksum_address,
                    wallet.private_key,
                    wallet.mnemonic,
                    wallet.passphrase,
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

    /// Lists the most recently stored wallets, optionally filtered by a case-insensitive query
    /// matching address, passphrase, or HD path.
    pub fn list_recent(
        &self,
        query: Option<&str>,
        limit: usize,
    ) -> Result<Vec<StoredWallet>, StoreError> {
        let capped = (limit.max(1)) as i64;
        let q = query.map(str::trim).filter(|s| !s.is_empty());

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
            let mut stmt = self.conn.prepare(
                "SELECT id, address, checksum_address, private_key, mnemonic, passphrase, hd_path, bits, created_at
                 FROM wallets
                 ORDER BY id DESC
                 LIMIT ?1",
            )?;
            let iter = stmt.query_map(params![capped], map_stored_wallet)?;
            for item in iter {
                rows_out.push(item?);
            }
        }
        Ok(rows_out)
    }

    /// Deletes a stored wallet by row id, returning `true` if a row was removed.
    pub fn delete_by_id(&self, id: i64) -> Result<bool, StoreError> {
        let removed = self
            .conn
            .execute("DELETE FROM wallets WHERE id = ?1", params![id])?;
        Ok(removed > 0)
    }

    /// Removes every wallet from the vault, returning the number of deleted rows.
    pub fn clear_all(&self) -> Result<usize, StoreError> {
        let removed = self.conn.execute("DELETE FROM wallets", [])?;
        Ok(removed)
    }

    /// Exports all stored wallets (newest first) to a UTF-8 CSV file.
    pub fn export_csv(&self, path: impl AsRef<Path>) -> Result<usize, StoreError> {
        let rows = self.list_all_ordered()?;
        if let Some(parent) = path.as_ref().parent()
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
        Ok(rows.len())
    }

    /// Exports all stored wallets (newest first) to a formatted JSON file.
    pub fn export_json(&self, path: impl AsRef<Path>) -> Result<usize, StoreError> {
        let rows = self.list_all_ordered()?;
        if let Some(parent) = path.as_ref().parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let payload = serde_json::to_string_pretty(&rows)?;
        fs::write(path, payload)?;
        Ok(rows.len())
    }

    fn list_all_ordered(&self) -> Result<Vec<StoredWallet>, StoreError> {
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
}
