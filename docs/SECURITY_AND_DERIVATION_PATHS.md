# Security & HD Derivation Path Guide

This guide explains the cryptographic and operational security trade-offs between the BIP-32 / BIP-44 HD derivation paths available in **Ecclesia Vanity**, along with best practices for passphrases, regex filtering, and local privacy protections.

## Quick Recommendation

| Use Case | Recommended Path | Recommended Extras |
| :--- | :--- | :--- |
| **Everyday & Hardware Wallets (Best Overall)** | `m/44'/60'/0'/0/0` (**Standard BIP-44 ETH**) | 24-word (or 12-word) seed + strong **BIP-39 passphrase** |
| **Multiple Isolated Accounts on One Seed** | `m/44'/60'/0'/0/0`, `m/44'/60'/1'/0/0`, ... (**Ledger Live** pattern) | Increment the hardened account index (`0'`, `1'`, `2'`) |
| **Air-Gapped Custom Signer / Paranoid Vault** | `m/44'/60'/0'/0'/0'` (**All-Hardened Vault**) | Strong **BIP-39 passphrase** + **explicitly back up the exact path** |

> **Important:** Every derivation path produces a 256-bit `secp256k1` private key with identical brute-force cryptographic strength. The differences between paths are about **extended-key leak isolation**, **cross-network separation**, and **future wallet recoverability**.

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

---

## Why Hardened (`'`) vs. Non-Hardened Derivation Matters

Under [BIP-32](https://github.com/bitcoin/bips/blob/master/bip-0032.mediawiki), each segment in a derivation path is either:

- **Hardened** (marked with `'`, e.g., `44'`, `60'`, `0'`): child key derivation mixes the parent **private key** directly into HMAC-SHA512.
- **Non-hardened** (no `'`, e.g., `/0/0`, `/0/1`): child key derivation mixes the parent **public key**, which allows watch-only wallets to derive addresses from an extended public key (`xpub`).

### The Non-Hardened Escalation Property

If an attacker obtains **both**:
1. A parent extended public key (`xpub`) at a non-hardened branch (for example, `m/44'/60'/0'`), **and**
2. Any single non-hardened child private key derived under that `xpub` (for example, `m/44'/60'/0'/0/1`),

then the attacker can algebraically recover the parent extended private key (`xprv`) and derive every sibling private key under that same parent (`.../0/0`, `.../0/2`, etc.).

### Practical Impact for Ethereum Vanity Wallets

- **All-Hardened (`m/44'/60'/0'/0'/0'`)** eliminates the `xpub + child private key -> parent xprv` vector completely, because every derivation step crosses a hardened boundary.
- **Standard BIP-44 (`m/44'/60'/0'/0/0`)** is equally secure in practice when you follow standard Ethereum habits (one primary address per vanity seed, never exporting or sharing an `xpub`). Its major advantage is **recovery safety**: decades later, any BIP-39 / BIP-44 wallet will find your address immediately from the seed phrase (+ optional passphrase) without needing special custom-path tooling.
- **Multi-Account Isolation**: If you derive multiple Ethereum accounts from a single seed, prefer incrementing the hardened account level (`m/44'/60'/0'/0/0`, `m/44'/60'/1'/0/0`, `m/44'/60'/2'/0/0`) rather than non-hardened address indices (`.../0/0`, `.../0/1`).

---

## Use a BIP-39 Passphrase Instead of "Secret Paths"

Do not rely on an obscure `Custom HD Path` as a password ("security through obscurity"):

- A **BIP-39 passphrase** (sometimes called a "25th word") is mixed directly into `PBKDF2-HMAC-SHA512` (2,048 rounds, UTF-8 NFKD normalized per [BIP-39](https://github.com/bitcoin/bips/blob/master/bip-0039.mediawiki)) to produce a completely different root seed.
- Passphrases provide true cryptographic protection if your written 12-word or 24-word mnemonic is ever photographed or stolen, and they work seamlessly with standard `m/44'/60'/0'/0/0` in hardware wallets such as Ledger and Trezor.
- Never forget that **losing your passphrase permanently locks access to the derived wallet**; store it securely and separately from the mnemonic words.

---

## Regex Filter Engines & EIP-55 Checksum Matching

Ecclesia Vanity supports multiple regex patterns (matched with ANY or ALL logic) across three engine modes:

| Engine Mode | Crate / Backend | Capabilities | Performance |
| :--- | :--- | :--- | :--- |
| **RE2 (Fast DFA)** | Rust `regex` (linear-time finite automaton) | Guaranteed `O(n)` matching, immune to catastrophic backtracking (ReDoS). No backreferences or lookarounds. | Fastest; best default for vanity grinding. |
| **PCRE (`\1`)** | `fancy-regex` | Supports backreferences (e.g., `^0x([0-9a-f]{4}).*\1$`), lookahead (`(?=...)`), and lookbehind (`(?<=...)`). | Fast for typical patterns; evaluated on CPU after GPU pre-filtering. |
| **Oniguruma** | `fancy-regex` (Oniguruma-compatible extensions) | Supports backreferences, lookarounds, possessive quantifiers, and atomic groups (`(?>...)`). | Evaluated on CPU after GPU pre-filtering. |

- **Case-Sensitive EIP-55 Toggle**: By default, regex matching runs on lowercase addresses (`0x...`). Enabling **Case-sensitive EIP-55 checksum regex** evaluates your patterns against the mixed-case [EIP-55](https://eips.ethereum.org/EIPS/eip-55) checksummed address (for example, matching exact uppercase letters like `^0xDEAD.*BEEF$`).

---

## Built-In Desktop Privacy Defenses

Ecclesia Vanity ships with defense-in-depth protections for local key handling:

1. **OS Privacy Shield (Prevent Screenshots & Capture)**: Enabled by default using `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` on Windows 10/11 and `NSWindowSharingNone` on macOS, hiding the window from screenshots, screen recorders, and screen-sharing tools.
2. **Sectioned Out-of-Order Secret Copying (`P1..PN`)**: Splits 12/24-word mnemonics and 64-hex private keys into `3`, `4`, `5`, or `6` labeled parts (configurable globally and overridable per wallet card). Copying sections out of order (for example `P4 -> P3 -> P1 -> P2`) prevents passive clipboard monitors from capturing the complete secret in a single clipboard event.
3. **Customizable Auto-Clear Clipboard**: Automatically wipes copied secret parts from the OS clipboard after a user-configurable delay (`1` to `3600` seconds; default `30` seconds), with live countdown and one-click **Clear Clipboard Now**.
4. **Per-Item & Global Secret Masking + Auto-Mask on Blur**: All seeds and private keys are masked by default (`Eye` icon per card or global toggle) and automatically re-mask whenever the window loses focus.
5. **Memory Zeroization & Offline Execution**: Secrets implement `Zeroize` on drop, redact in `Debug` logs, and are generated purely locally with zero network telemetry.

---

## Authoritative Standards & References

- **BIP-32 (Hierarchical Deterministic Wallets):** https://github.com/bitcoin/bips/blob/master/bip-0032.mediawiki
- **BIP-39 (Mnemonic Code & Passphrases):** https://github.com/bitcoin/bips/blob/master/bip-0039.mediawiki
- **BIP-44 (Multi-Account Hierarchy for Deterministic Wallets):** https://github.com/bitcoin/bips/blob/master/bip-0044.mediawiki
- **SLIP-0044 (Registered Coin Types for BIP-0044):** https://github.com/satoshilabs/slips/blob/master/slip-0044.md
- **EIP-55 (Mixed-Case Checksum Address Encoding):** https://eips.ethereum.org/EIPS/eip-55
