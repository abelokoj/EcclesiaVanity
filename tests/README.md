# Integration and Verification Suite

Workspace integration tests live alongside their respective crates so `cargo test --workspace` and `cargo xtask verify` exercise every layer in one pass:

- `crates/core`: BIP-39 12/24-word derivation, UTF-8 NFKD passphrase equivalence, precomputed-midstate PBKDF2-HMAC-SHA512, BIP-44 Ethereum HD derivation, Montgomery-batched secp256k1 CPU search, vanity pattern matching, and difficulty estimation.
- `crates/gpu`: Dynamic OpenCL device discovery, Mode 1 (BIP-39 + passphrase) and Mode 2 (direct private key) kernel verification against `ecclesia-vanity-core`, and multi-GPU execution.
- `crates/store`: SQLite WAL vault schema initialization, batched inserts, filtering, deletion, passphrase file parsing, and CSV/JSON export.
- `crates/cli`: End-to-end CLI argument parsing, dry-run execution, and vault persistence.
- `crates/app`: Desktop state transitions, difficulty formatting, masking/reveal behavior, and NSH view smoke checks.
- `crates/xtask`: Command parsing and workspace verification helpers.
