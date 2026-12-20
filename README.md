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
│   └── xtask/          # Zero-dependency workspace automation (`cargo xtask verify|audit|build-release`)
├── platforms/          # Platform runtime and packaging notes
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
  - Supports hexadecimal `--prefix`, `--suffix`, `--contains` (any or `--strict` all), and `--regex` (with safe literal hint extraction for GPU pre-filtering).
  - Computes real-time expected attempts and ETA estimates.
- **Local SQLite WAL Vault & Safe Secret Handling**:
  - Persists verified matches locally in SQLite3 WAL mode with search, deletion, and CSV/JSON export.
  - Desktop UI masks mnemonics and private keys by default with an explicit reveal toggle and one-click clipboard copy; `Wallet` wipes sensitive memory on drop and redacts secrets in `Debug`.

## GPU vs CPU Speed Characteristics

- **Mode 2 (Direct Private Key)** performs only elliptic curve addition and Keccak-256 per candidate and runs orders of magnitude faster on GPU (hundreds of millions of addresses/second on modern discrete GPUs).
- **Mode 1 (BIP-39 Mnemonic + Passphrase)** requires 2,048 rounds of PBKDF2-HMAC-SHA512 per wallet by specification. Precomputed HMAC-SHA512 midstates and GPU execution still accelerate Mode 1 dramatically over CPU (typically 50x-100x faster on discrete GPUs), though absolute throughput is inherently bounded by PBKDF2 rather than secp256k1.

## Quick Start

### Prerequisites

- Rust `1.97+` (edition 2024; see `rust-toolchain.toml`)
- Optional for GPU acceleration: up-to-date NVIDIA, AMD, or Intel OpenCL driver

### Build & Run Desktop App

```bash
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
cargo xtask audit
```

## Security Notice

Generate and store production keys on a trusted offline machine. Never share mnemonics, passphrases, private keys, or unencrypted vault exports.

## License

MIT License. See [LICENSE](LICENSE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
