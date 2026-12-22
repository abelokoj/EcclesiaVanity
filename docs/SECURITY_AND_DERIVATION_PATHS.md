# Security, Quantum Resistance & HD Derivation Path Guide

This guide explains the cryptographic architecture, post-quantum threat model, Profanity-immunity guarantee, BIP-32/BIP-44 HD derivation path trade-offs, and cross-platform privacy protections built into **Ecclesia Vanity**. For our vulnerability disclosure policy, full controls inventory, and threat-model boundaries, also see [SECURITY.md](../SECURITY.md).

---

## Quick Recommendation

| Use Case | Recommended Mode & Path | Recommended Extras |
| :--- | :--- | :--- |
| **Long-Term Post-Quantum-Ready Vanity Vault** | **Mode 3 (`CREATE2` Salt)** smart account or **24-word BIP-39** (`m/44'/60'/0'/0/0`) | Encrypted SQLite Vault (Argon2id + AES-256-GCM) + strong BIP-39 passphrase + Extra Entropy |
| **Everyday & Hardware Wallets (Best Overall EOA)** | `m/44'/60'/0'/0/0` (**Standard BIP-44 ETH**) | 24-word (256-bit) seed + strong **BIP-39 passphrase** |
| **Multiple Isolated Accounts on One Seed** | `m/44'/60'/0'/0/0`, `m/44'/60'/1'/0/0`, ... (**Ledger Live** pattern) | Increment the hardened account index (`0'`, `1'`, `2'`) |
| **Air-Gapped Custom Signer / Paranoid Vault** | `m/44'/60'/0'/0'/0'` (**All-Hardened Vault**) | Strong **BIP-39 passphrase** + **explicitly back up the exact path** + **Memory-Only** mode |

> **Important:** Every HD derivation path produces a 256-bit `secp256k1` private key with identical brute-force cryptographic strength. Path differences govern **extended-key leak isolation**, **cross-network separation**, and **future wallet recoverability**.

---

## Quantum Resistance & Post-Quantum Threat Model

Ecclesia Vanity's cryptographic choices are explicitly evaluated against both major quantum algorithms:

- **Grover's Algorithm** (quadratic speedup on unstructured search / symmetric keys & hashes: reduces $n$-bit key strength to roughly $n/2$ bits).
- **Shor's Algorithm** (polynomial-time break of discrete-logarithm / elliptic-curve cryptography such as `secp256k1` once a public key is exposed).

### Layer-by-Layer Post-Quantum Breakdown

| Layer in Ecclesia Vanity | Algorithm / Construction | Classical Security | Post-Quantum (Grover / Shor) | Notes & Guidance |
| :--- | :--- | :--- | :--- | :--- |
| **At-Rest SQLite Vault & `.evault.json` Backups** | **Argon2id** (`64 MiB, t=3, p=4`) + **AES-256-GCM** (per-field AAD, 96-bit CSPRNG nonces) | 256-bit | **~128-bit PQ (CNSA 2.0 aligned)** | Primary storage and backup format. Memory-hard Argon2id adds heavy quantum circuit overhead on top of AES-256. |
| **Extra User Entropy Mixing** | OS CSPRNG + **HKDF-SHA512** (RFC 5869) | 512-bit hash | **~256-bit PQ preimage** | Domain-separated SHA-512 mixing; output entropy is strictly `>= H(OS CSPRNG)` even for low-entropy user text. |
| **BIP-39 Seed Phrase Length** | **24 words (256-bit)** vs 12 words (128-bit) | 256-bit / 128-bit | **~128-bit PQ (24w)** / ~64-bit PQ (12w) | Prefer **24 words (256-bit)** plus a strong BIP-39 passphrase for long-horizon cold storage. |
| **Web3 Keystore V3 Export (`keystore-*.json`)** | `aes-128-ctr` + `pbkdf2-hmac-sha256` (`c=262,144`) + Keccak-256 MAC | 128-bit | **~64-bit PQ (legacy spec)** | Provided **strictly for interoperability** with MetaMask, Geth, and Foundry `cast`. See section below. |
| **EOA Signing Key (`secp256k1`)** | ECDSA over `secp256k1` + Keccak-256 address | 128-bit | **Vulnerable to Shor once pubkey is on-chain** | Unspent EOAs expose only `keccak256(pubkey)[12..32]` (~80-bit Grover preimage). Once an EOA sends an outgoing tx, its public key is public on-chain. |
| **Mode 3: `CREATE2` Smart Account Vanity** | [EIP-1014](https://eips.ethereum.org/EIPS/eip-1014) `keccak256(0xff \|\| deployer \|\| salt \|\| init_code_hash)[12..32]` | 160-bit address | **Post-Quantum Upgradable** | **No elliptic-curve public key is bound to the address.** Upgradable smart accounts (ERC-4337 / EIP-7702) can migrate signers in-place to NIST [FIPS 204 (ML-DSA)](https://csrc.nist.gov/pubs/fips/204/final) or [FIPS 205 (SLH-DSA)](https://csrc.nist.gov/pubs/fips/205/final) while keeping the exact vanity address forever. |

### Why Web3 Keystore V3 Uses `aes-128-ctr` Instead of `aes-256`

The official [Ethereum Web3 Secret Storage V3 specification](https://ethereum.org/developers/docs/data-structures-and-encoding/web3-secret-storage/) defines `"cipher": "aes-128-ctr"` as its standard cipher. Mainstream Ethereum wallets and CLI tools (MetaMask, Geth, Foundry `cast wallet import`) validate the cipher string strictly and **reject** non-standard `"aes-256-ctr"` V3 files.

To balance ecosystem compatibility with post-quantum security:
1. **Primary Storage & Backups (`vault.db` and `*.evault.json`)** always use **Argon2id (`64 MiB, t=3, p=4`) + AES-256-GCM** with authenticated per-row/field AAD (`~128`-bit PQ security, aligned with [NSA CNSA 2.0](https://media.defense.gov/2022/Sep/07/2003071834/-1/-1/0/CSA_CNSA_2.0_ALGORITHMS_.PDF)).
2. **Per-Wallet Web3 Keystore V3 (`keystore-*.json`)** is offered as an optional, explicitly labeled interoperability export (`aes-128-ctr`, `pbkdf2-hmac-sha256` at `262,144` iterations, constant-time Keccak-256 MAC verification via `subtle::ConstantTimeEq`).

---

## Why Mode 2 Is Provably Immune to the 2022 Profanity Vulnerability

In September 2022, security researchers at 1inch disclosed a critical vulnerability in the legacy GPU vanity generator **Profanity** ([1inch disclosure](https://blog.1inch.io/a-vulnerability-disclosed-in-profanity-an-ethereum-vanity-address-tool/)) that led to over \$160M in drained wallets:

- **How Profanity failed:** Profanity seeded a single `mt19937_64` Mersenne Twister PRNG using a **32-bit** seed (`std::random_device` 32-bit output), collapsing the entire starting keyspace to only $2^{32} \approx 4.29 \times 10^9$ initial private keys. Because Profanity then stepped public keys linearly from that single low-entropy seed, anyone seeing a Profanity public key on-chain could invert the group addition and recover the private key in seconds on consumer GPUs.
- **Why Ecclesia Vanity Mode 2 is provably immune:**
  1. **Independent 256-bit OS CSPRNG per lane:** Every single OpenCL GPU work-item (`16,384` to `262,144` independent lanes) and every CPU worker thread draws its **own independent 256-bit base scalar directly from the OS CSPRNG** (`getrandom`: `BCryptGenRandom` on Windows, `getrandom(2)` on Linux/Android, `SecRandomCopyBytes`/`arc4random_buf` on macOS/iOS).
  2. **Optional HKDF-SHA512 Extra User Entropy:** When the user supplies extra entropy (dice rolls, hardware noise, hex), every CSPRNG draw is extracted and expanded through **HKDF-SHA512** with a fresh 256-bit OS salt, strictly preserving full 256-bit unpredictability.
  3. **Uniform distribution preserved under small additive offset:** Advancing a uniform 256-bit scalar $k_0 \in [1, n-1]$ by a small counter $t \ll 2^{64}$ produces $k = k_0 + t \pmod n$, which remains computationally indistinguishable from a fresh uniform sample over the full ~256-bit `secp256k1` scalar group. Knowing a public key reveals zero information about $k_0$, because $k_0$ was drawn from a $2^{256}$ space rather than a $2^{32}$ space.
  4. **Independent CPU verification:** Every GPU candidate hit is re-derived independently on the CPU via `ecclesia-vanity-core` (`k256` + `tiny-keccak`) before being shown or persisted.

---

## HD Derivation Path Comparison

| Preset | Path | Hardened Levels | Popular Compatible Wallets | Security & Recovery Notes |
| :--- | :--- | :--- | :--- | :--- |
| **Standard BIP-44 (ETH)** | `m/44'/60'/0'/0/0` | First 3 (`44'/60'/0'`) | MetaMask, Rabby, Trust Wallet, Coinbase Wallet, Trezor, Ledger Live (Account #1), Phantom, Rainbow, Frame, Exodus | **Best balance of security and recoverability.** Universally scanned by Ethereum wallets. Ideal when using one vanity address per seed phrase. |
| **BIP-44 Index #2 (ETH)** | `m/44'/60'/0'/0/1` | First 3 (`44'/60'/0'`) | MetaMask, Rabby, Trezor, Rainbow (2nd derived address) | Shares the same non-hardened account branch (`m/44'/60'/0'/0`) as Index #1. Safe if you never expose the account `xpub`, but less isolated than incrementing the hardened account index. |
| **Ledger Legacy / MEW** | `m/44'/60'/0'/0` | First 3 (`44'/60'/0'`) | Ledger (Legacy), MyEtherWallet (MEW), MyCrypto, KeepKey | Older 4-level path that omits the BIP-44 change level. Use only when matching legacy hardware/MEW setups. |
| **Ledger Live Account #2** | `m/44'/60'/1'/0/0` | First 3 (`44'/60'/1'`) | Ledger Live (Account #2+) | Increments the **hardened** account segment (`1'`), cleanly isolating Account #2 from Account #1 (`0'`). |
| **All-Hardened Vault** | `m/44'/60'/0'/0'/0'` | **All 5** | Air-gapped vaults and hardened custom signers | **Cryptographically most resilient against `xpub` escalation**, but mainstream wallets do not scan this path by default. You must record the exact path with your backup. |
| **Ethereum Classic (ETC)** | `m/44'/61'/0'/0/0` | First 3 (`44'/61'/0'`) | Trezor (ETC), Ledger (ETC), Emerald Wallet | Uses SLIP-0044 coin type `61` for Ethereum Classic separation. Not stronger cryptographically; meant for ETC networks. |
| **Testnet (SLIP-44 Coin 1)** | `m/44'/1'/0'/0/0` | First 3 (`44'/1'/0'`) | Foundry / Cast, Hardhat, Anvil, Trezor Testnet | Uses SLIP-0044 coin type `1` to keep test keys separate from mainnet funds. Do not use for mainnet production vaults. |
| **Custom HD Path** | User-defined | User-defined | Custom signers / institutional policies | Use only to match an explicit signer policy, and always archive the exact path alongside your seed. |

### Why Hardened (`'`) vs. Non-Hardened Derivation Matters

Under [BIP-32](https://github.com/bitcoin/bips/blob/master/bip-0032.mediawiki), if an attacker obtains **both** a parent extended public key (`xpub`) at a non-hardened branch and any single non-hardened child private key beneath it, they can algebraically recover the parent extended private key (`xprv`) and derive every sibling key. Hardening (`'`) mixes the parent private key into HMAC-SHA512, closing this vector completely.

- **Use a BIP-39 Passphrase Instead of "Secret Paths":** Do not rely on an obscure `Custom HD Path` as a password. A [BIP-39](https://github.com/bitcoin/bips/blob/master/bip-0039.mediawiki) passphrase (NFKD normalized, mixed through 2,048 rounds of PBKDF2-HMAC-SHA512) provides genuine cryptographic root-seed protection and remains recoverable on standard `m/44'/60'/0'/0/0` hardware wallets.

---

## Regex Engines, Pattern Examples & Case-Sensitive EIP-55 Matching

Ecclesia Vanity supports comma-separated multi-pair Prefix/Suffix rules, `contains` rules, optional **Case-sensitive EIP-55 prefix / suffix / contains** (requiring exact EIP-55 uppercase/lowercase letters, multiplying expected difficulty by $2^{\text{letters}}$ for `a-f` hex characters), and multi-regex patterns (match **ANY** with OR or **ALL** with AND) across three selectable engines:

| Engine Mode | Crate / Backend | Capabilities | Performance |
| :--- | :--- | :--- | :--- |
| **RE2 (Fast)** | Rust `regex` (linear-time finite automaton) | Guaranteed `O(n)` matching, immune to catastrophic backtracking (ReDoS). No backreferences or lookarounds. | Fastest; best default for vanity grinding. |
| **PCRE (`\1`)** | `fancy-regex` (`backtrack_limit = 100,000`) | Supports backreferences (`\1`-`\9`), lookahead (`(?=...)`, `(?!...)`), and lookbehind (`(?<=...)`, `(?<!...)`). | Fast for typical patterns; evaluated on CPU after GPU pre-filtering. |
| **Oniguruma** | `fancy-regex` (`oniguruma_mode = true`) | Ruby / TextMate syntax: character-class intersection (`&&`), atomic groups (`(?>...)`), named backreferences (`\k<name>`), POSIX classes (`[[:digit:]]`), and lookarounds. | Evaluated on CPU after GPU pre-filtering. |

> **Prefix `0x` & GPU Acceleration Tip:** Patterns containing `0x` (e.g. `^0x0000.*cafe$`) match against the 42-character `0x`-prefixed address; patterns without `0x` (e.g. `^0000.*cafe$`) match against the 40-character hex body directly. Anchored literal hex prefixes (`^0xdead...`) and suffixes (`...cafe$`) are automatically extracted as GPU pre-filter hints. When writing advanced PCRE/Oniguruma patterns without fixed hex anchors, add a Prefix/Suffix filter above so the GPU still narrows candidates at full speed.

### RE2 (Fast) Examples

| Goal | Pattern | Example Matching Address |
| :--- | :--- | :--- |
| Starts with `0x0000` and ends with `cafe` (GPU-hinted) | `^0x0000.*cafe$` | `0x0000a1b2c3d4e5f60718293a4b5c6d7e8f90cafe` |
| Starts with any of several vanity words | `^0x(dead\|beef\|cafe\|c0de)` | `0xdead1234567890abcdef1234567890abcdef1234` |
| Leading run of at least 5 zeros | `^0x0{5,}` | `0x000008a9b0c1d2e3f4a5b6c7d8e9f0123456789a` |
| First 6 hex characters are decimal digits only (`0-9`) | `^0x[0-9]{6}` | `0x420690abcdef1234567890abcdef1234567890ab` |
| Exact EIP-55 uppercase prefix (**Case-sensitive EIP-55** ON) | `^0xDeadBeef` | `0xDeadBeef...` (exact mixed-case checksum) |
| First 4 characters are uppercase EIP-55 letters (**Case-sensitive** ON) | `^0x[A-F]{4}` | `0xCAFE1234...` (uppercase `A-F` checksum only) |

### PCRE (`\1`) Examples

| Goal | Pattern | Example Matching Address |
| :--- | :--- | :--- |
| Matching 4-char bookend (starts and ends with the same 4 hex chars) | `^0x([0-9a-f]{4}).*\1$` | `0x1337aabbccddeeff001122334455667788991337` |
| Any single hex nibble repeated 6 times consecutively | `([0-9a-f])\1{5}` | `0x1234567890aaaaaa1234567890abcdef12345678` |
| 6-character palindromic prefix (`abccba`) | `^0x([0-9a-f])([0-9a-f])([0-9a-f])\3\2\1` | `0xabccba1234567890abcdef1234567890abcdef12` |
| Exactly 3 leading zeros (negative lookahead: 4th char is not `0`) | `^0x000(?!0)` | `0x000f1234567890abcdef1234567890abcdef1234` |
| Contains both `dead` and `cafe` in any order (positive lookaheads) | `^(?=.*dead)(?=.*cafe)` | `0x1111cafe22223333444455556666dead77778888` |
| Ends with `cafe` immediately preceded by `00` (lookbehind) | `(?<=00)cafe$` | `0x1234567890abcdef1234567890abcdef1200cafe` |

### Oniguruma Examples

| Goal | Pattern | Example Matching Address |
| :--- | :--- | :--- |
| Character-class intersection `&&` (`a-f` letters excluding `b` and `d`) | `^0x[a-f&&[^bd]]{6}` | `0xacefae1234567890abcdef1234567890abcdef12` |
| Named capture group & named backreference (`\k<tag>`) | `^0x(?<tag>[0-9a-f]{4}).*\k<tag>$` | `0xc0de11223344556677889900aabbccddeeffc0de` |
| Atomic group `(?>...)` (4+ leading zeros followed by two letters) | `^0x(?>0{4,})[a-f]{2}` | `0x0000af1234567890abcdef1234567890abcdef12` |
| POSIX digit class `[[:digit:]]` mirrored at start and end | `^0x([[:digit:]]{4}).*\1$` | `0x2026aabbccddeeff001122334455667788992026` |
| Repeated 2-letter hex pair followed by 4 digits (lookahead) | `^0x([a-f]{2})\1(?=[0-9]{4})` | `0xabab1234cdef0123456789abcdef0123456789ab` |

---

## Cross-Platform Defense-in-Depth Hardening Matrix

Ecclesia Vanity is engineered as a cross-platform Rust + Native Shell (`nsh`) application with platform-native security primitives and clean fallbacks everywhere:

| Defense Layer | Windows | macOS | Linux | Android / iOS |
| :--- | :--- | :--- | :--- | :--- |
| **Encrypted Vault at Rest** | Argon2id + AES-256-GCM (`vault.db` + `.evault.json`) | Identical | Identical | Identical |
| **Forensic SQLite Scrubbing** | `PRAGMA secure_delete = ON` + `wal_checkpoint(TRUNCATE); VACUUM;` on delete/clear/migrate | Identical | Identical | Identical |
| **File Permissions / Index Exclusion** | `FILE_ATTRIBUTE_NOT_CONTENT_INDEXED` (excluded from Windows Search) | Owner-only `0o700` dir / `0o600` files pre-created before writing | Owner-only `0o700` dir / `0o600` files pre-created before writing | Owner-only `0o700` dir / `0o600` files |
| **Default Storage Policy** | `Memory-Only` (RAM) until vault encryption is enabled | Identical | Identical | Identical |
| **RAM & GPU VRAM Zeroization** | `Zeroizing` crypto buffers + OpenCL VRAM zero-overwrite + `LOAD_LIBRARY_SEARCH_SYSTEM32` ICD loading (GUI layout strings remain in heap until Lock/exit) | `Zeroizing` crypto buffers + OpenCL VRAM zero-overwrite | `Zeroizing` crypto buffers + OpenCL VRAM zero-overwrite | `Zeroizing` crypto buffers |
| **Crash / Core-Dump Suppression** | Best-effort `SetErrorMode` + `WerSetFlags(NOHEAP \| NO_UI)` (Windows `LocalDumps` registry overrides still apply) | `setrlimit(RLIMIT_CORE, 0)` + release `ptrace(PT_DENY_ATTACH)` | `prctl(PR_SET_DUMPABLE, 0)` + `setrlimit(RLIMIT_CORE, 0)` | `prctl`/`setrlimit` (Android), `setrlimit`+`ptrace` (iOS) |
| **Sensitive Clipboard Exclusion** | `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory=0`, `CanUploadToCloudClipboard=0` + SHA-256-checked auto-clear | `NSPasteboard` `ConcealedType` + `TransientType` + `AutoGeneratedType` + SHA-256-checked auto-clear | No universal history-exclusion tag; SHA-256-checked auto-clear + Sectioned copy (`P1..PN` deterrent) | SHA-256-checked auto-clear + Sectioned copy (`P1..PN` deterrent) |
| **Screen-Capture Privacy Shield** | `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` (reduces accidental captures) | Best-effort `NSWindowSharingNone` (bypassable by macOS 15.4+ `ScreenCaptureKit`; labeled **Shield Best-Effort**) | Not available (**Shield N/A**); rely on secret masking, auto-mask on blur, and `Ctrl+L` | Platform secure-surface + Auto-Mask on Blur |
| **Global Keyboard Shortcuts** | `Ctrl+Enter`, `Ctrl+L` (Lock), `Ctrl+,` (Settings), `Esc` | `Cmd+Enter`, `Cmd+L`, `Cmd+,`, `Esc` | `Ctrl+Enter`, `Ctrl+L`, `Ctrl+,`, `Esc` | Touch controls |

---

## Independent Offline Verification

Never trust a single binary blindly before sending significant funds to a newly generated address:

1. **Built-in Offline Wallet Inspector:** Switch to the **Inspector** tab inside Ecclesia Vanity, paste any generated 12/24-word mnemonic (plus optional passphrase and HD path) or 64-hex private key, and click **Verify Offline** to validate the BIP-39 SHA-256 checksum and inspect 5 sequential derived accounts with zero disk writes.
2. **External Cross-Check with Foundry `cast` (Offline):**
   - Verify a BIP-39 mnemonic + path + passphrase using [Foundry `cast wallet address`](https://book.getfoundry.sh/reference/cast/cast-wallet-address):
     ```bash
     cast wallet address --mnemonic "<12 or 24 words>" --mnemonic-derivation-path "m/44'/60'/0'/0/0" --mnemonic-passphrase "<optional passphrase>"
     ```
   - Verify a Mode 2 direct private key:
     ```bash
     cast wallet address --private-key 0x<64-hex-private-key>
     ```
   - Verify a Mode 3 `CREATE2` address:
     ```bash
     cast create2 --deployer 0x<deployer> --salt 0x<64-hex-salt> --init-code-hash 0x<64-hex-init-code-hash>
     ```

---

## Authoritative Standards & References

- **BIP-32 (Hierarchical Deterministic Wallets):** https://github.com/bitcoin/bips/blob/master/bip-0032.mediawiki
- **BIP-39 (Mnemonic Code & Passphrases):** https://github.com/bitcoin/bips/blob/master/bip-0039.mediawiki
- **BIP-44 (Multi-Account Hierarchy for Deterministic Wallets):** https://github.com/bitcoin/bips/blob/master/bip-0044.mediawiki
- **SLIP-0044 (Registered Coin Types for BIP-0044):** https://github.com/satoshilabs/slips/blob/master/slip-0044.md
- **EIP-55 (Mixed-Case Checksum Address Encoding):** https://eips.ethereum.org/EIPS/eip-55
- **EIP-1014 (Skinny `CREATE2` Deterministic Deployment):** https://eips.ethereum.org/EIPS/eip-1014
- **Ethereum Web3 Secret Storage V3 Specification:** https://ethereum.org/developers/docs/data-structures-and-encoding/web3-secret-storage/
- **Argon2 Memory-Hard Function (RFC 9106):** https://www.rfc-editor.org/rfc/rfc9106.html
- **HKDF Extract-and-Expand Key Derivation (RFC 5869):** https://www.rfc-editor.org/rfc/rfc5869.html
- **NIST FIPS 204 (ML-DSA Post-Quantum Digital Signatures):** https://csrc.nist.gov/pubs/fips/204/final
- **NIST FIPS 205 (SLH-DSA Stateless Hash-Based Signatures):** https://csrc.nist.gov/pubs/fips/205/final
- **NSA CNSA 2.0 Post-Quantum Algorithm Guidance:** https://media.defense.gov/2022/Sep/07/2003071834/-1/-1/0/CSA_CNSA_2.0_ALGORITHMS_.PDF
- **1inch 2022 Profanity Vulnerability Post-Mortem:** https://blog.1inch.io/a-vulnerability-disclosed-in-profanity-an-ethereum-vanity-address-tool/
- **Microsoft Sensitive Clipboard Formats (`Win+V` & Cloud Exclusion):** https://learn.microsoft.com/en-us/windows/win32/dataxchg/clipboard-formats
- **macOS 15.4+ `NSWindowSharingNone` / `ScreenCaptureKit` Limitations:** https://developer.apple.com/forums/thread/792152, https://github.com/tauri-apps/tauri/issues/14200, https://github.com/electron/electron/issues/48258
- **RustSec Advisory `RUSTSEC-2026-0387` (`crypto-bigint` timing variability):** https://rustsec.org/advisories/RUSTSEC-2026-0387
- **SQLite `PRAGMA secure_delete` Documentation:** https://www.sqlite.org/pragma.html#pragma_secure_delete
- **Foundry `cast wallet address` Offline Verification:** https://book.getfoundry.sh/reference/cast/cast-wallet-address
