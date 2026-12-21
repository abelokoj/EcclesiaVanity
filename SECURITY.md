# Security Policy & Architecture

**Ecclesia Vanity** generates and handles sensitive cryptographic material (BIP-39 recovery phrases, passphrases, `secp256k1` private keys, and deterministic `CREATE2` salts). This document defines our vulnerability disclosure process, complete security control inventory, post-quantum threat model, cross-platform OS hardening guarantees, and explicit threat-model boundaries.

For the detailed HD derivation path comparison, regex engine matrix, and offline cross-verification commands, see [docs/SECURITY_AND_DERIVATION_PATHS.md](docs/SECURITY_AND_DERIVATION_PATHS.md).

---

## Supported Versions

| Version | Supported | Security Updates |
| :--- | :---: | :--- |
| `0.1.x` (`main`) | Yes | Active maintenance and immediate security fixes |

---

## Reporting a Vulnerability

**Do not open a public GitHub issue for suspected security vulnerabilities.**

Please report security findings privately through GitHub's **Security -> Advisories -> Report a vulnerability** (Private Vulnerability Reporting) tab on this repository.

### What to Include
- Affected crate, file path, platform (Windows, macOS, Linux, Android, iOS), and build version
- Clear technical reproduction steps, proof-of-concept input, or cryptographic analysis
- Estimated severity and potential impact (key leakage, entropy weakness, ciphertext downgrade, clipboard/memory disclosure, build/installer issue)

### Response Targets
- **Initial acknowledgment:** within 48 hours
- **Triage & severity assessment:** within 5 business days
- **Fix & coordinated disclosure:** prioritized immediately for critical cryptographic or key-exposure bugs, with credit to the reporter unless anonymity is requested

---

## Security Controls Inventory

### 1. Cryptographic Entropy & Key Generation
- **OS CSPRNG Foundation:** All entropy and private keys are drawn directly from the host OS cryptographic RNG via `getrandom` (`BCryptGenRandom` on Windows, `getrandom(2)` on Linux/Android, `SecRandomCopyBytes`/`arc4random_buf` on macOS/iOS).
- **Optional Extra User Entropy Mixing (HKDF-SHA512):** Users may supply additional RAM-only entropy (dice rolls, hardware noise, hex) mixed into every OS CSPRNG draw using domain-separated **HKDF-SHA512** ([RFC 5869](https://www.rfc-editor.org/rfc/rfc5869.html)) with a fresh 256-bit OS salt. Output entropy is strictly `>= H(OS CSPRNG)` even if user input is low-entropy, and extra entropy is never written to disk and is wiped immediately on Privacy Lock (`crates/core/src/entropy.rs`).
- **Independent CPU Verification of Every GPU Match:** Every candidate reported by an OpenCL GPU kernel is independently re-derived and verified on the CPU through `ecclesia-vanity-core` (`k256` + `tiny-keccak`) before being displayed or stored (`crates/gpu/src/runner.rs`).

### 2. Provable Immunity to the 2022 Profanity Vulnerability
- In September 2022, researchers disclosed that the legacy GPU vanity tool **Profanity** seeded a single `mt19937_64` PRNG with a 32-bit seed ($2^{32} \approx 4.29 \times 10^9$ initial states), allowing attackers to invert exposed public keys back to private keys in seconds ([1inch post-mortem](https://blog.1inch.io/a-vulnerability-disclosed-in-profanity-an-ethereum-vanity-address-tool/)).
- **Ecclesia Vanity Mode 2 (`Direct Private Key`) is provably immune:**
  - Every OpenCL GPU work-item (`16,384` to `262,144` lanes) and every CPU worker thread draws an **independent full 256-bit base scalar directly from the OS CSPRNG** (+ optional HKDF-SHA512 user entropy).
  - Incremental point addition ($P_{i+1} = P_i + G$) adds only a tiny offset $t \ll 2^{64}$ to that independent 256-bit base scalar $k_0$, preserving a uniform distribution over the full ~256-bit `secp256k1` scalar group with zero seed-space collapse.

### 3. Quantum Resistance & Post-Quantum Readiness
Every cryptographic layer has been evaluated against **Grover's algorithm** (quadratic speedup on symmetric/hash search) and **Shor's algorithm** (polynomial-time break of exposed elliptic-curve public keys):

| Layer | Primitive | Post-Quantum Posture | Rationale |
| :--- | :--- | :--- | :--- |
| **Vault at Rest (`vault.db`) & `.evault.json` Backups** | **Argon2id (`64 MiB, t=3, p=4`) + AES-256-GCM** | **~128-bit PQ security** ([NSA CNSA 2.0](https://media.defense.gov/2022/Sep/07/2003071834/-1/-1/0/CSA_CNSA_2.0_ALGORITHMS_.PDF) aligned) | Primary storage and backup format; per-row/field AAD prevents tampering, row-swapping, and plaintext downgrade (`crates/store/src/crypto.rs`). |
| **Extra User Entropy Mixing** | **HKDF-SHA512** | **~256-bit PQ preimage** | 512-bit CNSA 2.0 hash family (`crates/core/src/entropy.rs`). |
| **BIP-39 Mnemonic Length** | **24 words (256-bit)** vs. 12 words (128-bit) | **~128-bit PQ (24w)** / ~64-bit PQ (12w) | Prefer 24-word seeds plus a strong NFKD-normalized BIP-39 passphrase for long-term storage. |
| **Web3 Keystore V3 Export (`keystore-*.json`)** | `aes-128-ctr` + `pbkdf2-hmac-sha256` (`c=262,144`) + Keccak-256 MAC | **~64-bit PQ (legacy spec ceiling)** | Mandated by the [Ethereum Web3 Secret Storage V3 specification](https://ethereum.org/developers/docs/data-structures-and-encoding/web3-secret-storage/) because MetaMask, Geth, and Foundry reject non-standard `"aes-256-ctr"` V3 files. Offered strictly as a labeled interoperability export with constant-time MAC check (`subtle::ConstantTimeEq`). |
| **EOA Signing (`secp256k1`)** | ECDSA + Keccak-256 address | **Vulnerable to Shor once pubkey is on-chain** | Unspent EOAs expose only `keccak256(pubkey)[12..32]` (~80-bit Grover preimage); first outgoing tx reveals the public key. |
| **Mode 3: `CREATE2` Salt Grinding** | [EIP-1014](https://eips.ethereum.org/EIPS/eip-1014) `keccak256(0xff \|\| deployer \|\| salt \|\| init_code_hash)[12..32]` | **Post-Quantum Upgradable** | Zero elliptic-curve key is bound to the address. Upgradable smart accounts (ERC-4337 / EIP-7702) can migrate signers in-place to NIST [FIPS 204 (ML-DSA)](https://csrc.nist.gov/pubs/fips/204/final) or [FIPS 205 (SLH-DSA)](https://csrc.nist.gov/pubs/fips/205/final) without losing the vanity address (`crates/core/src/create2.rs`). |

### 4. Storage Encryption, Ephemeral Mode & Forensic Hygiene
- **Authenticated Encryption at Rest:** One-click Argon2id (`64 MiB, t=3, p=4`) + AES-256-GCM encryption migrates existing plaintext SQLite rows inside one atomic transaction and scrubs freed B-tree pages immediately (`crates/store/src/vault.rs`). Automated tests verify raw disk bytes of `vault.db` contain zero plaintext keys or passphrases after migration.
- **SQLite Forensic Scrubbing:** Enables [`PRAGMA secure_delete = ON`](https://www.sqlite.org/pragma.html#pragma_secure_delete) on every connection and executes `PRAGMA wal_checkpoint(TRUNCATE); VACUUM;` automatically on single-row delete, two-step **Clear Vault / Confirm Shred Vault**, and encryption migration.
- **Restrictive File Permissions:** Sets owner-only `0o600` permissions on Linux, macOS, Android, and iOS; sets `FILE_ATTRIBUTE_NOT_CONTENT_INDEXED` on Windows so Windows Search does not index vault or export files.
- **Ephemeral `Memory-Only` Mode:** Runs full CPU or GPU vanity generation and displays verified matches purely in RAM without writing any bytes to `vault.db`.

### 5. RAM, GPU VRAM & Cross-Platform OS Hardening
All platform FFI is isolated in dedicated modules compiled with `#![deny(unsafe_op_in_unsafe_fn)]`:
- **RAM & GPU VRAM Zeroization:** Host key/seed/entropy buffers implement `Zeroize` / `ZeroizeOnDrop`, `Wallet` redacts secrets in `Debug`, and an RAII `VramZeroizeGuard` overwrites OpenCL GPU secret buffers (`base_keys`, `points`, `entropies`, `salt_data`) with zeros before releasing device memory (`crates/gpu/src/opencl.rs`, `crates/gpu/src/runner.rs`).
- **Crash & Core-Dump Suppression (`crates/app/src/os_hardening.rs`):**
  - **Windows:** `SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX)` and dynamic `WerSetFlags(WER_FAULT_REPORTING_FLAG_NOHEAP | WER_FAULT_REPORTING_NO_UI)`.
  - **Linux / Android:** `prctl(PR_SET_DUMPABLE, 0)` and `setrlimit(RLIMIT_CORE, 0)`.
  - **macOS / iOS:** `setrlimit(RLIMIT_CORE, 0)` and release-build `ptrace(PT_DENY_ATTACH)`.
- **Sensitive Clipboard Protections (`crates/app/src/os_hardening.rs`):**
  - **Windows:** Writes `CF_UNICODETEXT` alongside [Microsoft sensitive clipboard formats](https://learn.microsoft.com/en-us/windows/win32/dataxchg/clipboard-formats) (`ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory = 0`, `CanUploadToCloudClipboard = 0`) to exclude copied secrets from `Win+V` history and Cloud Clipboard sync.
  - **macOS:** Tags `NSPasteboard` entries with `org.nspasteboard.ConcealedType`, `org.nspasteboard.TransientType`, and `org.nspasteboard.AutoGeneratedType`.
  - **All Platforms (Windows, macOS, Linux, Android, iOS):** Sectioned out-of-order secret copying (`P1..PN`, 3 to 6 parts, global default + per-card override), customizable auto-clear countdown (`1-3600s`, default `30s`), and instant **Clear Clipboard Now**.
- **Screen-Capture Privacy Shield (`crates/app/src/privacy_shield.rs`):**
  - Enabled by default using `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` on Windows 10/11 and `NSWindowSharingNone` on macOS, paired with per-item Eye masking, automatic re-mask on window blur, and one-click `Ctrl/Cmd+L` **Privacy Lock** (masks secrets, locks encrypted vault and zeroizes its key, wipes clipboard and RAM-only password/entropy/inspector inputs, and forces Privacy Shield ON).

### 6. Zero-Network Operation, Verification & Supply Chain
- **100% Local / Air-Gapped Execution:** Ecclesia Vanity makes zero outbound network calls, emits zero telemetry, and builds/tests cleanly with `--offline`.
- **Built-In Offline Wallet Inspector:** Validates 12/24-word BIP-39 mnemonics (wordlist + SHA-256 checksum) across 5 sequential accounts or 64-hex private keys entirely offline in RAM without persisting anything to disk.
- **External Cross-Check:** Users are encouraged to cross-verify high-value addresses offline with independent tooling such as [Foundry `cast wallet address`](https://book.getfoundry.sh/reference/cast/cast-wallet-address) and `cast create2`.
- **Supply Chain Hygiene:** Workspace dependencies are pinned in `Cargo.lock`, audited via `deny.toml` (`cargo deny check`), checked with `cargo clippy --workspace --all-targets -- -D warnings`, and scanned by `cargo xtask audit`.

---

## Threat Model Boundaries (What Software Alone Cannot Guarantee)

No local desktop or mobile application can protect keys against an already-compromised host platform. Specifically, Ecclesia Vanity **cannot** defend against:
- Kernel-level rootkits, hypervisor malware, or privileged memory scrapers with administrator/root privileges
- Hardware keyloggers, compromised OS/BIOS firmware, or a backdoored host OS CSPRNG (partially mitigated by mixing offline dice rolls via **Extra User Entropy / HKDF-SHA512**)
- Physical cameras or shoulder-surfing aimed directly at your monitor when secrets are unmasked
- SSD wear-leveling blocks written prior to enabling vault encryption (for maximum assurance, enable vault encryption **before** generating production keys or use **Memory-Only** mode)

**Recommended High-Value Operational Practice:** Generate production seeds on a dedicated offline / air-gapped machine in **Memory-Only** mode (or an already-encrypted **Argon2id + AES-256-GCM** vault), prefer **24-word seeds + BIP-39 passphrase** or **Mode 3 `CREATE2` upgradable smart accounts**, cross-verify the resulting address offline before sending funds, and transfer keys to a hardware wallet or multisig.

---

## Reproducible Verification Commands

```bash
# Run formatting check, clippy (-D warnings), and full offline test suite (unit + GPU + headless UI)
cargo xtask verify

# Run repository hygiene audit (zero leaks, zero hardcoded local paths)
cargo xtask audit

# Validate Native Shell manifest and UI crate
cargo xtask nsh-check

# Optional: verify dependency advisories and licenses via cargo-deny
cargo deny check
```
