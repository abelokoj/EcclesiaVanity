# Ecclesia Vanity

**Ecclesia Vanity** is a native cross-platform Ethereum vanity address & `CREATE2` salt generator written in Rust with a [Native Shell (`nsh`)](https://nsh.dev) desktop workbench, headless CLI, zero-SDK dynamic OpenCL GPU acceleration, multi-GPU scheduling, Argon2id + AES-256-GCM encrypted SQLite WAL vault, BIP-39 multi-passphrase support, custom BIP-32/BIP-44 HD derivation paths, and built-in offline wallet verification.

## Architecture

Ecclesia Vanity follows a strict workspace crate separation:

```text
EcclesiaVanity/
├── app/                # Native Shell manifest (`nsh.json`) and design tokens (`themes/`)
├── crates/
│   ├── core/           # Pure Rust crypto (BIP-39, NFKD, PBKDF2, BIP-44, secp256k1, Keccak-256, EIP-1014 CREATE2, HKDF-SHA512) & CPU engine
│   ├── gpu/            # Zero-SDK dynamic OpenCL 1.2+ loader, kernels, multi-GPU runner, VRAM zeroization, thermal duty throttle & CPU verification
│   ├── store/          # Bundled SQLite3 WAL vault with PRAGMA secure_delete, Argon2id + AES-256-GCM encryption, `.evault.json`, Web3 V3 & CSV/JSON export
│   ├── cli/            # Headless CLI binary (`ecclesia-vanity-cli`)
│   ├── app/            # Cross-platform Native Shell desktop/mobile UI (`ecclesia-vanity`) + OS process/clipboard hardening
│   └── xtask/          # Zero-dependency workspace automation (`cargo xtask verify|audit|build-release|build-installer`)
├── docs/               # Security, quantum resistance, Profanity immunity & HD derivation path guide
├── platforms/          # Platform runtime and Windows Inno Setup packaging scripts
├── tests/              # Integration verification suite notes
├── vendor/             # Vendoring policy (zero vendored forks required)
├── SECURITY.md         # GitHub security policy, controls inventory & threat-model boundaries
└── THIRD_PARTY_NOTICES.md
```

## Key Capabilities

- **Three Cryptographic Modes**:
  - **Mode 1 (`mnemonic`)**: 12-word (128-bit) or 24-word (256-bit, ~128-bit PQ entropy) BIP-39 English mnemonics with UTF-8 NFKD passphrase normalization, single or multi-passphrase rotation (`--passphrase` / `--passphrase-file`), and configurable BIP-32/BIP-44 derivation paths (default `m/44'/60'/0'/0/0`).
  - **Mode 2 (`privkey`)**: Direct 256-bit `secp256k1` private keys where every GPU lane and CPU thread draws an independent 256-bit OS CSPRNG base key (+ optional HKDF-SHA512 user entropy, re-seeded every $2^{20}$ steps per lane), immune to the 2022 Profanity 32-bit PRNG flaw.
  - **Mode 3 (`create2`)**: [EIP-1014](https://eips.ethereum.org/EIPS/eip-1014) deterministic `CREATE2` salt grinding (`keccak256(0xff || deployer || salt || init_code_hash)[12..32]`) for smart contracts and post-quantum-upgradable smart accounts (ERC-4337 / EIP-7702 signers upgradable to NIST [FIPS 204 ML-DSA](https://csrc.nist.gov/pubs/fips/204/final) / [FIPS 205 SLH-DSA](https://csrc.nist.gov/pubs/fips/205/final) without changing the vanity address).
- **Zero-SDK Dynamic OpenCL GPU Acceleration & Thermal Duty Control**:
  - Loads the host OpenCL ICD dynamically at runtime (`OpenCL.dll` via `LOAD_LIBRARY_SEARCH_SYSTEM32` on Windows, `libOpenCL.so.1` on Linux, `OpenCL.framework/OpenCL` on macOS) with no compile-time GPU SDK required.
  - Supports primary auto-select (`--gpu`), specific GPU (`--gpu-device N`), concurrent multi-GPU (`--all-gpus`), and responsive thermal duty limits (`100% Full`, `75% Cool`, `50% Quiet`).
  - Overwrites sensitive OpenCL VRAM buffers with zeros on teardown and independently re-derives and verifies every GPU candidate match on CPU via `ecclesia-vanity-core`.
- **Advanced Vanity Filtering & Run Storage Policies**:
  - Supports comma-separated hexadecimal `--prefix` and `--suffix` lists, multiple independent OR `--pair PREFIX:SUFFIX` rules (GPU-accelerated up to 32 pairs), `--contains` (any or `--strict` all), optional **Case-sensitive EIP-55** hex matching (`--case-sensitive-hex`), and multi-regex patterns across 3 selectable engines (`RE2` linear-time DFA, `PCRE` backreferences/lookarounds, `Oniguruma`).
  - Defaults to **Memory-Only** (ephemeral RAM-only matches with zero disk writes) until vault encryption is enabled, and supports **Save to Vault** (SQLite WAL) or **Dry-Run** (pure speed benchmark).
- **Post-Quantum-Aligned Encrypted Vault & Cross-Platform Hardening**:
  - **Argon2id (`64 MiB, t=3, p=4`) + AES-256-GCM** at-rest encryption for `vault.db` and `*.evault.json` encrypted backups (~128-bit PQ symmetric security, aligned with [NSA CNSA 2.0](https://media.defense.gov/2022/Sep/07/2003071834/-1/-1/0/CSA_CNSA_2.0_ALGORITHMS_.PDF)) with one-click GUI/CLI backup restore, plus optional compatibility export to standard [Ethereum Web3 Secret Storage V3](https://ethereum.org/developers/docs/data-structures-and-encoding/web3-secret-storage/) (`keystore-*.json`) for MetaMask / Geth / Foundry `cast`.
  - **Forensic Storage Hygiene**: `PRAGMA secure_delete = ON`, automatic `PRAGMA wal_checkpoint(TRUNCATE); VACUUM;` scrubbing on deletes/clears/migrations, `0o700`/`0o600` pre-created Unix permissions, and Windows `FILE_ATTRIBUTE_NOT_CONTENT_INDEXED`.
  - **Cross-Platform OS Privacy & Memory Guards**:
    - Screen-capture Privacy Shield (`SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` on Windows 10/11; best-effort `NSWindowSharingNone` on macOS; explicitly marked **Shield N/A** on Linux).
    - Sensitive clipboard exclusion (Windows `Win+V` / Cloud Clipboard / standard monitor exclusion; macOS `NSPasteboard` `ConcealedType` + `TransientType` + `AutoGeneratedType`), paired with sectioned out-of-order copying (`P1..PN`) and SHA-256-verified auto-clear countdown (`1-3600s`, default `30s`) that never overwrites unrelated user copies.
    - Best-effort crash/core-dump suppression (`SetErrorMode` + `WerSetFlags` on Windows; `PR_SET_DUMPABLE=0` + `RLIMIT_CORE=0` on Linux/Android; `RLIMIT_CORE=0` + release `PT_DENY_ATTACH` on macOS/iOS).
    - Optional RAM-only **Extra User Entropy** mixed via **HKDF-SHA512**, built-in **Offline Wallet Inspector**, and global shortcuts (`Ctrl/Cmd+Enter`, `Ctrl/Cmd+L`, `Ctrl/Cmd+,`, `Ctrl/Cmd+=/- /0`, `Esc`).
- **Tactile Desktop Workbench & Customization**:
  - **4 Live-Switchable Merged Titlebar Layouts** (Designs A, B, C, and Slim-Caption D), **6 Curated Themes (3 Dark + 3 Light)**, **8 Selectable App Icons** with manual Dark/Light artwork picker plus an optional Light/Dark theme auto-switch toggle (off by default), **Overall App UI Scale (%)** and independent **Overall App Font Scale (%)** with custom percentage input (`70%-200%`), **4 Live Search Animations** with custom Before/Current/After scan colors, cursor-draggable sidebar resizing, and named **Saved Runs** for one-click reuse.

## Quick Start

### Prerequisites

- Rust `1.100+` (edition 2024; pinned in `rust-toolchain.toml` to `1.100.1`)
- Optional for GPU acceleration: up-to-date NVIDIA, AMD, or Intel OpenCL driver

### Build & Run Desktop App

```bash
# Run directly with Native Shell CLI (`nsh` 0.10+)
nsh run app

# Or build and run the standalone native desktop binary
cargo run --release -p ecclesia-vanity-app
```

### Build & Run CLI

```bash
# List detected OpenCL GPUs
cargo run --release -p ecclesia-vanity-cli -- --gpu-list

# Mode 2 (Direct Private Key) on primary GPU at 75% thermal duty, find 5 addresses starting with 0x00000
cargo run --release -p ecclesia-vanity-cli -- --mode privkey --prefix 0x00000 -n 5 --gpu --gpu-duty 75

# Mode 1 (24-word BIP-39 + passphrases + extra user entropy via env/file) in ephemeral RAM-only mode
EV_PASSPHRASE="alpha,beta" EV_EXTRA_ENTROPY="dice-415263" cargo run --release -p ecclesia-vanity-cli -- --mode mnemonic --bits 256 --prefix 0x000 -n 3 --memory-only --all-gpus

# Mode 3 (EIP-1014 CREATE2 smart-contract / PQ smart-account salt grinding)
cargo run --release -p ecclesia-vanity-cli -- --mode create2 --deployer 0x4e59b44847b379578588920ca78fbf26c0b4956c --init-code-hash 0x<64-hex-hash> --prefix 0x0000 -n 1

# Unlock an encrypted vault via env var (`EV_VAULT_PASSWORD`), restore a backup, or export cleanly
EV_VAULT_PASSWORD="<master>" EV_BACKUP_PASSWORD="<backup>" cargo run --release -p ecclesia-vanity-cli -- -n 0 --restore-backup backup.evault.json --export-json wallets.json
```

> **Beta Binaries Notice:** Pre-release `0.1.0-beta.x` installers and portable archives are currently unsigned. Verify checksums against `SHA256SUMS.txt` or build from source with `cargo build --release --locked`.

### Verification & Hygiene Audit

```bash
cargo xtask verify
cargo xtask nsh-check
cargo xtask audit
```

## Release & Versioning Convention

Ecclesia Vanity follows [Semantic Versioning 2.0.0](https://semver.org/) paired with an ISO-8601 UTC release date (`YYYY-MM-DD`) everywhere users inspect builds:

- **Git Tag:** `v0.1.0-beta.1` (pure SemVer 2.0.0, URL-safe)
- **GitHub Release Title:** `Ecclesia Vanity v0.1.0-beta.1 (YYYY-MM-DD)`
- **Installer & Asset Filenames:** `EcclesiaVanity-v0.1.0-beta.1-YYYY-MM-DD-<platform>.<ext>` (accompanied by `SHA256SUMS.txt`)
- **In-App Settings & CLI `--version`:** `v0.1.0-beta.1 (YYYY-MM-DD)`

## Security, Quantum Resistance & Derivation Guide

- **[SECURITY.md](SECURITY.md)** - Vulnerability reporting policy, complete security controls inventory (Argon2id + AES-256-GCM vault, HKDF-SHA512 extra entropy, VRAM/RAM zeroization, OS crash-dump & clipboard hardening, Profanity immunity, post-quantum posture), threat-model boundaries, and audit verification commands.
- **[docs/SECURITY_AND_DERIVATION_PATHS.md](docs/SECURITY_AND_DERIVATION_PATHS.md)** - Full post-quantum threat model (Grover's & Shor's algorithms, why Web3 Keystore V3 uses `aes-128-ctr` while Ecclesia Vanity's vault uses Argon2id + AES-256-GCM, and how `CREATE2` smart accounts enable seamless post-quantum signer upgrades), Profanity 32-bit PRNG immunity proof, BIP-32/BIP-44 path comparison table, cross-platform OS hardening matrix, and offline Foundry `cast` verification commands.

## Security Notice

Generate and store production keys on a trusted offline machine. Prefer 24-word seeds (or `CREATE2` smart accounts), enable Argon2id + AES-256-GCM vault encryption (or use **Memory-Only** mode), and verify high-value addresses offline before funding.

## License

MIT License. See [LICENSE](LICENSE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
