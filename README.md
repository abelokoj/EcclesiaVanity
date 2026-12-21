# Ecclesia Vanity

**Ecclesia Vanity** is a native cross-platform Ethereum vanity wallet generator written in Rust with a [Native Shell (`nsh`)](https://nsh.dev) desktop workbench, headless CLI, zero-SDK dynamic OpenCL GPU acceleration, multi-GPU scheduling, BIP-39 multi-passphrase support, custom BIP-32/BIP-44 HD derivation paths, and a bundled SQLite WAL vault.

## Architecture

Ecclesia Vanity follows a strict workspace crate separation:

```text
EcclesiaVanity/
├── app/                # Native Shell manifest (`nsh.json`) and design tokens (`themes/`)
├── crates/
│   ├── core/           # Pure Rust crypto (BIP-39, NFKD, PBKDF2, BIP-44, secp256k1, Keccak-256) & CPU engine
│   ├── gpu/            # Zero-SDK dynamic OpenCL 1.2+ loader, kernels, multi-GPU runner & CPU hit verification
│   ├── store/          # Bundled SQLite3 WAL vault, passphrase file loader, CSV & JSON exporters
│   ├── cli/            # Headless CLI binary (`ecclesia-vanity-cli`)
│   ├── app/            # Native Shell desktop binary (`ecclesia-vanity`)
│   └── xtask/          # Zero-dependency workspace automation (`cargo xtask verify|audit|build-release|build-installer`)
├── docs/               # Security & HD derivation path documentation
├── platforms/          # Platform runtime and Windows Inno Setup packaging scripts
├── tests/              # Integration verification suite notes
└── vendor/             # Vendoring policy (zero vendored forks required)
```

## Key Capabilities

- **Two Cryptographic Modes**:
  - **Mode 1 (`mnemonic`)**: 12-word (128-bit) or 24-word (256-bit) BIP-39 English mnemonics with UTF-8 NFKD passphrase normalization, single or multi-passphrase rotation (`--passphrase` / `--passphrase-file`), and configurable BIP-32/BIP-44 derivation paths (default `m/44'/60'/0'/0/0`).
  - **Mode 2 (`privkey`)**: Direct 256-bit secp256k1 private keys using per-thread OS CSPRNG base keys, incremental point addition, and Montgomery batch inversion on both CPU and GPU.
- **Zero-SDK Dynamic OpenCL GPU Acceleration**:
  - Loads the host OpenCL ICD dynamically at runtime (`OpenCL.dll` on Windows, `libOpenCL.so.1` on Linux, `OpenCL.framework/OpenCL` on macOS) with no compile-time GPU SDK required.
  - Supports single GPU (`--gpu-device N`), primary auto-select (`--gpu`), and concurrent multi-GPU execution (`--all-gpus`).
  - Independently re-derives and verifies every GPU candidate match on CPU via `ecclesia-vanity-core` before recording or emitting any wallet.
- **Vanity Filtering & Difficulty Estimation**:
  - Supports comma-separated hexadecimal `--prefix` and `--suffix` lists, multiple independent OR `--pair PREFIX:SUFFIX` rules (GPU-accelerated up to 32 pairs), `--contains` (any or `--strict` all), and multi-regex patterns across 3 selectable engines (`RE2` linear-time DFA, `PCRE` backreferences/lookarounds, `Oniguruma`) plus optional case-sensitive [EIP-55](https://eips.ethereum.org/EIPS/eip-55) checksum regex matching.
  - Computes real-time expected attempts and ETA estimates.
- **Local SQLite WAL Vault & Built-in Privacy Protections**:
  - Persists verified matches locally in SQLite3 WAL mode with search, deletion, per-run session separation (`Run #1`, `Run #2`, ...), per-run indexing (`#1..#N`), and CSV/JSON export.
  - **OS Privacy Shield (Prevent Screenshots & Capture)**: Enabled by default on desktop via `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` on Windows 10/11 and `NSWindowSharingNone` on macOS, with instant zero-restart toggle and persisted settings.
  - **Sectioned Out-of-Order Secret Copying & Clipboard Hygiene**: Split seeds or private keys into `3`, `4`, `5`, or `6` parts (`P1..PN`, global default + per-item override) to copy out of order against clipboard monitors, paired with a customizable auto-clear clipboard delay (`1-3600s`, default `30s`), per-item Eye reveal toggles, automatic secret re-masking on window blur, one-click Privacy Lock, redacted `Debug`, and `Zeroize` memory wiping on drop.
- **Tactile Desktop Workbench & Customization**:
  - **6 Curated Themes (3 Dark + 3 Light)**: Graphite, Obsidian, Ruby Forge, Paper, Glacier, and Parchment, with instant UI repainting and automatic Day/Night app icon sync across open windows, Start Menu, Desktop, Pinned Taskbar, and Uninstaller.
  - **4 Live Search Animations**: Page Scanner, 4-row Radar Sweep, Orbital Prism, and Hex Tumbler with user-customizable **Before / Current / After** scan-zone colors (8 adaptive presets or custom `#RRGGBB` hex) and a shrinkable/expandable/collapsible left sidebar.

## GPU vs CPU Speed Characteristics

- **Mode 2 (Direct Private Key)** performs only elliptic curve addition and Keccak-256 per candidate and runs orders of magnitude faster on GPU (hundreds of millions of addresses/second on modern discrete GPUs).
- **Mode 1 (BIP-39 Mnemonic + Passphrase)** requires 2,048 rounds of PBKDF2-HMAC-SHA512 per wallet by specification. Precomputed HMAC-SHA512 midstates and GPU execution still accelerate Mode 1 dramatically over CPU (typically 50x-100x faster on discrete GPUs), though absolute throughput is inherently bounded by PBKDF2 rather than secp256k1.

## Quick Start

### Prerequisites

- Rust `1.97+` (edition 2024; see `rust-toolchain.toml`)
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

# Mode 2 (Direct Private Key) on primary GPU, find 5 addresses starting with 0x00000
cargo run --release -p ecclesia-vanity-cli -- --mode privkey --prefix 0x00000 -n 5 --gpu

# Mode 1 (24-word BIP-39 + multiple passphrases) across all GPUs simultaneously
cargo run --release -p ecclesia-vanity-cli -- --mode mnemonic --bits 256 --passphrase "alpha,beta" --prefix 0x000 -n 5 --all-gpus

# Export vault to CSV or JSON
cargo run --release -p ecclesia-vanity-cli -- -n 0 --export-csv wallets.csv --export-json wallets.json
```

### Verification & Hygiene Audit

```bash
cargo xtask verify
cargo xtask nsh-check
cargo xtask audit
```

## HD Derivation Path Security Guide

Every HD derivation path produces a 256-bit `secp256k1` private key of identical brute-force strength. Choosing between paths is a trade-off between **extended-key leak isolation** ([BIP-32](https://github.com/bitcoin/bips/blob/master/bip-0032.mediawiki)) and **universal wallet recoverability** ([BIP-44](https://github.com/bitcoin/bips/blob/master/bip-0044.mediawiki)):

- **Best Overall (Everyday & Hardware Wallets): `Standard BIP-44 (ETH)` (`m/44'/60'/0'/0/0`) + BIP-39 Passphrase** - Universally supported by MetaMask, Rabby, Trust Wallet, Coinbase Wallet, Trezor, Ledger Live (Account #1), Rainbow, and Frame. For vanity wallets (one primary address per seed, no shared `xpub`), this offers full security with zero risk of forgetting a non-standard path during recovery. Add a strong [BIP-39](https://github.com/bitcoin/bips/blob/master/bip-0039.mediawiki) passphrase for true cryptographic root-seed protection.
- **Cryptographically Most Hardened: `All-Hardened Vault` (`m/44'/60'/0'/0'/0'`)** - Hardening every segment (`'`) eliminates the BIP-32 non-hardened `xpub + child private key -> parent xprv` escalation vector completely. However, mainstream wallets do not scan this path by default, so you **must** back up the exact derivation path alongside your seed.
- **Best Multi-Account Isolation on One Seed: Hardened Account Increments (`m/44'/60'/0'/0/0`, `m/44'/60'/1'/0/0`, ...)** - Follows the Ledger Live pattern so each account sits behind a hardened `'` boundary rather than sharing a non-hardened branch (`.../0/1`).
- **Coin-Type Paths (`m/44'/61'/0'/0/0` ETC, `m/44'/1'/0'/0/0` Testnet)** - Separate networks per [SLIP-0044](https://github.com/satoshilabs/slips/blob/master/slip-0044.md) to avoid cross-network confusion, not stronger cryptography.

For the complete path comparison table, BIP-32 hardened derivation analysis, regex engine comparison, and privacy defense notes, see [docs/SECURITY_AND_DERIVATION_PATHS.md](docs/SECURITY_AND_DERIVATION_PATHS.md).

## Security Notice

Generate and store production keys on a trusted offline machine. Never share mnemonics, passphrases, private keys, or unencrypted vault exports. Do not rely on a custom derivation path as a substitute for a strong BIP-39 passphrase.

## License

MIT License. See [LICENSE](LICENSE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
