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
- **Ecclesia Vanity Mode 2 (`Direct Private Key`) is immune to the Profanity 32-bit seed flaw:**
  - Every OpenCL GPU work-item (`16,384` to `262,144` lanes) and every CPU worker thread draws an **independent full 256-bit base scalar directly from the OS CSPRNG** (+ optional HKDF-SHA512 user entropy), and re-seeds lanes with fresh 256-bit OS CSPRNG keys every $2^{20}$ steps per lane.
  - Incremental point addition ($P_{i+1} = P_i + G$) adds only a tiny offset $t \ll 2^{64}$ to that independent 256-bit base scalar $k_0$, preserving a uniform distribution over the full ~256-bit `secp256k1` scalar group with zero seed-space collapse.
  - **Shared-GPU caveat:** Mode 2 GPU initialization computes $k_0 \cdot G$ inside the OpenCL kernel using variable-branch double-and-add. Do **not** run high-value production key generation on untrusted multi-tenant or shared cloud GPUs where another tenant may observe GPU power/timing side channels.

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

### 4. Storage Encryption, Ephemeral Default & Forensic Hygiene
- **Ephemeral `Memory-Only` Default With Zero-Drop Guards:** Out of the box, the desktop app defaults to **Memory-Only** mode (matches displayed in RAM with zero bytes written to `vault.db`) whenever vault encryption is not yet enabled, automatically switching to **Vault** mode once you enable **Argon2id + AES-256-GCM** encryption (or when you explicitly select `Vault`). Memory-Only runs pause cleanly at the 500-match RAM buffer limit rather than dropping keys, offer bulk **Save Live to Vault** and direct **Backup Live / Export Live CSV / Export Live JSON** actions, and prompt for explicit confirmation before clearing unsaved matches or closing the window.
- **Authenticated Encryption at Rest, Resilient Recovery & Plaintext Guards:** One-click Argon2id (`64 MiB, t=3, p=4`) + AES-256-GCM encryption (available in both the GUI and CLI via `--encrypt-vault`) migrates existing plaintext SQLite rows inside one atomic transaction and scrubs freed B-tree pages immediately (`crates/store/src/vault.rs`). Vault loads and exports skip any individual damaged encrypted row and report its row ID so a single corrupted record never locks out intact wallets; stale writers refuse to downgrade to plaintext if a vault was reset (`VaultEncryptionMismatch`); and restoring an encrypted `.evault.json` backup into an unencrypted vault requires explicit confirmation in both the GUI and CLI (`--yes` for scripts). Encrypted backups enforce strict KDF parameter bounds (`1 MiB..=1 GiB` Argon2 memory, `t <= 32`, `p <= 16`; `<= 5,000,000` PBKDF2 iterations on Web3 V3) and verify decrypted private keys against their EIP-55 Ethereum addresses on load.
- **SQLite Forensic Scrubbing:** Enables [`PRAGMA secure_delete = ON`](https://www.sqlite.org/pragma.html#pragma_secure_delete) on every connection and executes `PRAGMA wal_checkpoint(TRUNCATE); VACUUM;` automatically on single-row delete (two-step **Delete -> Confirm Delete**), two-step **Clear Vault / Confirm Shred Vault**, CLI `--reset-vault` (requiring typed `RESET` confirmation or `--yes`), and encryption migration.
- **Restrictive File Permissions & Symlink-Safe Atomic Writes:** Pre-creates vault directories (`0o700`), vault files (`.db`, `-wal`, `-shm`), exports, and `settings.json` with owner-only `0o600` permissions on Linux, macOS, Android, and iOS before writing sensitive bytes; writes exports through CSPRNG-randomized sibling temp files opened with `create_new(true)` to block planted `.tmp` symlink attacks; and sets `FILE_ATTRIBUTE_NOT_CONTENT_INDEXED` on Windows so Windows Search does not index vault or export files.

### 5. RAM, GPU VRAM & Cross-Platform OS Hardening
All platform FFI is isolated in dedicated modules compiled with `#![deny(unsafe_op_in_unsafe_fn)]`:
- **RAM & GPU VRAM Zeroization:** Host key/seed/HD/PBKDF2/entropy buffers implement `Zeroize` / `ZeroizeOnDrop`, `Wallet` redacts secrets in `Debug`, and an RAII `VramZeroizeGuard` overwrites OpenCL GPU secret buffers (`base_keys`, `points`, `entropies`, `salt_data`) with zeros before releasing device memory (`crates/gpu/src/opencl.rs`, `crates/gpu/src/runner.rs`). On Windows, `OpenCL.dll` is loaded strictly with `LOAD_LIBRARY_SEARCH_SYSTEM32` to block DLL search-order hijacking.
- **GUI Memory Residency Boundary:** Native desktop UI toolkits hold immutable display strings (`String` / `SharedString`) in reactive state and text layout caches while secrets are rendered on screen. Press **Lock** (`Ctrl/Cmd+L`) to stop active workers, zeroize the in-memory vault cipher, and clear UI state, or use `ecclesia-vanity-cli --no-print-secrets` when minimizing RAM exposure is critical.
- **Best-Effort Crash & Core-Dump Suppression (`crates/app/src/os_hardening.rs`):**
  - **Windows:** `SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX)` and dynamic `WerSetFlags(WER_FAULT_REPORTING_FLAG_NOHEAP | WER_FAULT_REPORTING_NO_UI)` (best-effort; machine-wide `LocalDumps` registry policies can still override WER).
  - **Linux / Android:** `prctl(PR_SET_DUMPABLE, 0)` and `setrlimit(RLIMIT_CORE, 0)`.
  - **macOS / iOS:** `setrlimit(RLIMIT_CORE, 0)` and release-build `ptrace(PT_DENY_ATTACH)`.
- **Sensitive Clipboard Protections (`crates/app/src/os_hardening.rs`):**
  - **Windows:** Writes `CF_UNICODETEXT` alongside [Microsoft sensitive clipboard formats](https://learn.microsoft.com/en-us/windows/win32/dataxchg/clipboard-formats) (`ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory = 0`, `CanUploadToCloudClipboard = 0`) to exclude copied secrets from `Win+V` history and Cloud Clipboard sync.
  - **macOS:** Tags `NSPasteboard` entries with `org.nspasteboard.ConcealedType`, `org.nspasteboard.TransientType`, and `org.nspasteboard.AutoGeneratedType`.
  - **Linux / Android / iOS:** Linux has no universal clipboard history-exclusion hint; rely on the auto-clear countdown and sectioned copy.
  - **All Platforms:** Sectioned out-of-order secret copying (`P1..PN`, 3 to 6 parts) deters naive single-paste regex monitors (persistent clipboard loggers can still capture and reassemble sequential copies). Auto-clear (`1-3600s`, default `30s`) verifies the clipboard's SHA-256 digest before wiping (failing closed to clear if an OS clipboard read returns empty) so unrelated later user copies are never overwritten, and clean app exit wipes any pending copied secret.
- **Screen-Capture Privacy Shield (`crates/app/src/privacy_shield.rs`):**
  - **Windows 10/11:** Enabled by default using `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` (reduces accidental screenshots and screen sharing in standard capture APIs).
  - **macOS (Best-Effort):** Sets `NSWindowSharingNone`, labeled **Shield Best-Effort** in the UI because macOS 15.4+ `ScreenCaptureKit` APIs can bypass `sharingType` restrictions ([Apple Developer Forums #792152](https://developer.apple.com/forums/thread/792152), [Tauri #14200](https://github.com/tauri-apps/tauri/issues/14200), [Electron #48258](https://github.com/electron/electron/issues/48258)).
  - **Linux:** Explicitly marked **Shield N/A** (disabled) because no cross-compositor window capture-exclusion API exists. Rely on secret masking, auto-mask on blur, and `Ctrl+L` **Privacy Lock**.
  - **Privacy Lock (`Ctrl/Cmd+L`):** Immediately force-stops any running search worker (dropping its cloned vault cipher), masks all secrets, locks the encrypted vault and zeroizes its key, wipes clipboard and RAM-only password/entropy/inspector inputs, and re-applies Privacy Shield where supported.

### 6. Offline-First Operation, Signed Self-Updater & Supply Chain
- **Zero Background Network Traffic by Default:** Neither `ecclesia-vanity` nor `ecclesia-vanity-cli` transmits telemetry, analytics, or background requests on startup. `ecclesia-vanity-cli` links zero HTTP or TLS crates. Both build and test cleanly with `--offline`.
- **Opt-In Ed25519-Signed In-App Updater (`crates/app/src/updater.rs`, powered by `nsh-updater`):**
  - **Manual-only by default:** Automatic startup checks default to **OFF** (`auto_check_updates = false`), so a default installation makes zero outbound network calls until the user explicitly clicks **Check for Updates** or opts in under **Settings -> About -> Software Updates**.
  - **Mandatory Ed25519 manifest signature pinning:** Every manifest (`latest.json`) must pass strict Ed25519 verification (`latest.json.sig`) against the pinned release verifying key (`DEFAULT_UPDATER_PUBLIC_KEY` / `ECCLESIA_UPDATER_PUBLIC_KEY`), strict SemVer anti-downgrade checking, HTTPS-only redirects with zero embedded credentials/cookies, and streaming exact-size + SHA-256 verification before `nsh-updater` stages and atomically swaps files (preserving Inno Setup uninstallers on Windows and leaving the running app untouched on any error).
  - **Crypto-safety restart guards:** **Install & Relaunch** refuses to restart while a vanity search is active or while unsaved **Memory-Only** live matches exist (offering **Install on Quit** instead), and performs full vault key zeroization and sensitive clipboard teardown prior to relaunching.
  - **Compile-time air-gapped build (`--no-default-features`):** Auditors and air-gapped operators can compile the desktop binary with `cargo build --release --locked -p ecclesia-vanity-app --no-default-features` to strip `nsh-updater`, `ureq`, and TLS completely out of the executable.
- **Built-In Offline Wallet Inspector:** Canonicalizes pasted whitespace (NFKD + single-space normalization), validates 12/24-word BIP-39 mnemonics (wordlist + SHA-256 checksum) across 5 sequential accounts or 64-hex private keys entirely offline in RAM with masked input by default and zero disk writes.
- **External Cross-Check:** Users are encouraged to cross-verify high-value addresses offline with independent tooling such as [Foundry `cast wallet address`](https://book.getfoundry.sh/reference/cast/cast-wallet-address) and `cast create2`.
- **Supply Chain Hygiene & Tracked Advisories:**
  - Workspace dependencies are pinned in `Cargo.lock`, GitHub Actions workflows are pinned to full 40-character commit SHAs, CI executes `cargo deny check`, `cargo clippy --workspace --all-targets -- -D warnings`, offline air-gap checks (`--no-default-features`), `cargo xtask audit`, and real OpenCL kernel verification via [PoCL](https://portablecl.org/) on Linux (`EV_ALLOW_CPU_OPENCL=1 EV_REQUIRE_GPU=1`).
  - **Tracked Transitive Advisory ([RUSTSEC-2026-0387](https://rustsec.org/advisories/RUSTSEC-2026-0387)):** `k256 0.13.4` currently depends on `elliptic-curve 0.13.8` -> `crypto-bigint 0.5.5`, which has a documented timing-variability advisory resolved in `crypto-bigint >= 0.7.9` ([RustCrypto/crypto-bigint#1365](https://github.com/RustCrypto/crypto-bigint/pull/1365)). Because Ecclesia Vanity is a single-user offline generator exposing no remote signing oracle, this advisory is explicitly documented and scoped in `deny.toml` and will be removed as soon as `k256 0.14` stabilizes.
  - **Beta Release Signing Notice:** Pre-release `0.1.0-beta.x` OS installers and executables do not yet carry commercial Authenticode or Apple Developer notarization certificates. In-app release manifests (`latest.json` + `latest.json.sig`) are signed with our pinned Ed25519 release key; for manual downloads, verify `SHA256SUMS.txt` or build directly from source with `cargo build --release --locked`.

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
