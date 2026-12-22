<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="docs/images/banner-light.svg">
  <img alt="Ecclesia Vanity" src="docs/images/banner-dark.svg" width="960">
</picture>

### Offline. Provably Random. Yours.

An offline-first Ethereum vanity wallet and EIP-1014 `CREATE2` salt address generator built in Rust with [Native Shell (`nsh`)](https://nsh.dev), zero-SDK dynamic OpenCL GPU acceleration, Argon2id + AES-256-GCM vault encryption, an opt-in Ed25519-signed desktop updater, and a zero-network standalone CLI.

<a href="https://github.com/EccleSoftLabs/EcclesiaVanity/releases"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.2-168349?style=flat-square&logo=github&logoColor=white" alt="Release v0.1.0-beta.2"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux-2563EB?style=flat-square" alt="Windows, macOS, and Linux"></a>
<a href="#benchmarks"><img src="https://img.shields.io/badge/GPU-Zero--SDK_OpenCL-F59E0B?style=flat-square&logo=opencl&logoColor=white" alt="Zero-SDK OpenCL GPU"></a>
<a href="#security"><img src="https://img.shields.io/badge/Network-Offline_by_Default-10B981?style=flat-square" alt="Offline by Default"></a>
<a href="#security"><img src="https://img.shields.io/badge/Vault-Argon2id_%2B_AES--256--GCM-6366F1?style=flat-square" alt="Argon2id + AES-256-GCM Vault"></a>
<a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-1.100%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.100+"></a>
<a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="MIT License"></a>

<br>

<a href="#why-i-built-this">Why I built this</a> · <a href="#overview">Overview</a> · <a href="#screenshots">Screenshots</a> · <a href="#download">Download</a> · <a href="#modes">Modes</a> · <a href="#cli-usage">CLI Usage</a> · <a href="#benchmarks">Benchmarks</a> · <a href="#examples">Examples</a> · <a href="#security">Security</a> · <a href="#faq">FAQ</a> · <a href="#build">Build</a>

<br>

<a href="https://github.com/EccleSoftLabs/EcclesiaVanity/releases"><img src="https://img.shields.io/badge/Download_Latest_Release-Windows_%7C_macOS_%7C_Linux-168349?style=for-the-badge&logo=github&logoColor=white" alt="Download Latest Release"></a>
<a href="SECURITY.md"><img src="https://img.shields.io/badge/Read_Security_Model-SECURITY.md-1E293B?style=for-the-badge&logo=shield&logoColor=white" alt="Read Security Model"></a>

<br>

https://github.com/user-attachments/assets/1ff43d74-8c97-4674-9eb0-479f7d1862ab

</div>

<p align="center">
  <a href="docs/screenshots/01-workbench-graphite-dark.png"><img src="docs/screenshots/01-workbench-graphite-dark.png" width="24%" alt="Graphite Dark Workbench"></a>
  <a href="docs/screenshots/02-workbench-quiet-light.png"><img src="docs/screenshots/02-workbench-quiet-light.png" width="24%" alt="Quiet Light Workbench"></a>
  <a href="docs/screenshots/04-live-search-animation.png"><img src="docs/screenshots/04-live-search-animation.png" width="24%" alt="Live GPU Search Animation"></a>
  <a href="docs/screenshots/05-settings-layout-theme.png"><img src="docs/screenshots/05-settings-layout-theme.png" width="24%" alt="Standalone Settings Window"></a>
</p>

---

<a id="why-i-built-this"></a>

## 💡 Why I built this

Generating a custom Ethereum vanity address or deterministic contract deployment address sits at the intersection of high-speed cryptography and irreversible key custody. Existing vanity tools routinely force a trade-off on at least one of three essentials, namely cryptographic entropy hygiene (illustrated by the 2022 Profanity 32-bit pseudorandom seed flaw that enabled over \$160M in wallet drains, documented in the [1inch disclosure](https://blog.1inch.io/a-vulnerability-disclosed-in-profanity-an-ethereum-vanity-address-tool/)), build and runtime portability (requiring heavy vendor CUDA or OpenCL software development kits (SDKs) or a Rust toolchain), or workstation privacy (writing plaintext keys to disk, leaking copied phrases into clipboard history, or omitting offline verification).

**Ecclesia Vanity** brings all three together inside one completely offline Rust workspace. Every GPU work-item and CPU worker draws an independent 256-bit base scalar from the host operating system (OS) cryptographically secure pseudorandom number generator (CSPRNG), every GPU candidate is independently re-derived and verified on the CPU before display or storage, and both the native desktop workbench (`ecclesia-vanity`) and standalone command-line tool (`ecclesia-vanity-cli`) ship as self-contained executables that detect installed NVIDIA, AMD, and Intel GPUs automatically without requiring Rust, Cargo, or a vendor graphics SDK.

---

<a id="overview"></a>

## 🚀 Overview

An Ethereum vanity address is a standard 20-byte hexadecimal address (`0x` followed by 40 hexadecimal characters) containing a chosen prefix, suffix, substring, or regular expression (regex) pattern (for example, `0x0000a774F2750b297f5CA6BA284B7bD341196E12`, `0xdead...cafe`, or a case-sensitive Ethereum Improvement Proposal 55 (EIP-55) checksummed prefix such as `0xDeadBeef...`). Each additional fixed hex character multiplies expected search work by 16, and exact EIP-55 casing multiplies difficulty by 2 per alphabetic hex character.

<table>
<tr>
<td width="33%" valign="top"><h3>⚡ Zero-SDK GPU Speed</h3><p>Loads host OpenCL drivers dynamically at runtime across NVIDIA, AMD, and Intel GPUs, reaching <b>373M+ keys/s</b> in Private Key mode and <b>160K+ seeds/s</b> in BIP-39 Mnemonic mode, with automatic multi-core CPU fallback.</p></td>
<td width="33%" valign="top"><h3>🔐 Provable Entropy &amp; Vault</h3><p>Independent 256-bit OS CSPRNG per lane (immune to Profanity), optional HKDF-SHA512 user entropy, Argon2id + AES-256-GCM encrypted SQLite storage, Memory-Only default, and EIP-1014 <code>CREATE2</code> post-quantum-ready salts.</p></td>
<td width="33%" valign="top"><h3>🖥️ Native Workbench &amp; CLI</h3><p>Cross-platform Native Shell desktop workbench with Privacy Shield, 4 titlebar layouts, 8 themes, undockable Settings, sectioned copy, Offline Inspector, and a standalone colored CLI with live progress bars.</p></td>
</tr>
</table>

### ✨ What Ecclesia Vanity includes

| Area | Highlights |
| :--- | :--- |
| 🔑 **3 Generation Modes** | **Mode 1:** 12-word (128-bit) or 24-word (256-bit) Bitcoin Improvement Proposal 39 (BIP-39) mnemonics with NFKD passphrases and Bitcoin Improvement Proposal 44 (BIP-44) paths · **Mode 2:** Direct 256-bit `secp256k1` keys · **Mode 3:** [EIP-1014](https://eips.ethereum.org/EIPS/eip-1014) `CREATE2` smart-contract and post-quantum-upgradable smart-account salts. |
| 🎯 **Advanced Filtering** | Comma-separated prefixes and suffixes, up to 32 GPU-accelerated disjunctive `--pair PREFIX:SUFFIX` rules, substring `--contains` (any or `--strict` all), case-sensitive EIP-55 matching, and multi-pattern regex across **RE2 (Fast DFA)**, **PCRE (`\1` and lookarounds)**, and **Oniguruma**. |
| 🚀 **Dynamic OpenCL Compute** | Zero compile-time SDK required; supports single-GPU selection, concurrent `--all-gpus`, laptop thermal duty throttling (`100% Full`, `75% Cool`, `50% Quiet`), video random access memory (VRAM) zeroization on stop, and mandatory CPU re-verification of every GPU match. |
| 🔒 **Encrypted Vault & Backups** | Memory-Only least-exposure default until encryption is enabled; SQLite write-ahead logging (WAL) vault with `PRAGMA secure_delete = ON`, Argon2id (`64 MiB`, `t=3`, `p=4`) + AES-256-GCM encryption, `.evault.json` backup/restore, [Ethereum Web3 Secret Storage V3](https://ethereum.org/developers/docs/data-structures-and-encoding/web3-secret-storage/) export, CSV/JSON export, and destructive vault reset. |
| 🛡️ **Workstation Privacy** | Screen-capture Privacy Shield (`WDA_EXCLUDEFROMCAPTURE` on Windows; best-effort `NSWindowSharingNone` on macOS; transparently labeled on Linux), Clipboard History exclusion, out-of-order sectioned copy (`P1..PN`), SHA-256 verified auto-clear timer (default 30s), crash-dump suppression, and an air-gapped **Offline Wallet Inspector**. |
| 🎨 **Desktop Customization** | Four merged titlebar layouts (Designs A, B, C, and Slim-Caption D with a fixed two-centimeter drag zone), eight themes (including **Quiet Dark** and **Quiet Light** patterned after [Quiet (`quiet.md`)](https://quiet.md)), undockable Settings window, eight live-switching app icons, independent UI/font scale (70 to 200 percent), system address font picker, four customizable canvas search animations, and named **Saved Runs**. |
| 💻 **Standalone CLI** | Self-contained `ecclesia-vanity-cli` binary with styled startup banner, live animated progress bar, ANSI color-highlighted EIP-55 addresses, aligned result tables, secret-safe environment variables, and pure `--json` output for automation. |

---

<a id="screenshots"></a>

## 🖼️ See the app in action

All captures below were taken on Windows against an isolated, throwaway demonstration database with screen-capture protection temporarily disabled for documentation purposes. Secrets stay masked by default, and the Offline Inspector demonstrates the public standard BIP-39 test phrase. Select any image to view it at full resolution.

| Main Workbench (Graphite Dark, Design D) | Main Workbench (Quiet Light, Design D) |
| :---: | :---: |
| [![Main desktop workbench in Graphite Dark theme with Design D Slim-Caption titlebar and SQLite vault cards](docs/screenshots/01-workbench-graphite-dark.png)](docs/screenshots/01-workbench-graphite-dark.png) | [![Main desktop workbench in Quiet Light theme patterned after Quiet with vault cards](docs/screenshots/02-workbench-quiet-light.png)](docs/screenshots/02-workbench-quiet-light.png) |
| *Graphite Dark theme with Design D slim-caption chrome, live telemetry strip, left index rail, and four-part split-copy controls.* | *Quiet Light theme patterned after [Quiet (`quiet.md`)](https://quiet.md) with high-contrast card surfaces and masked vault secrets.* |

| Full-Height Split Chrome (Quiet Dark, Design B) | Active Live Search Animation (Radar Sweep) |
| :---: | :---: |
| [![Quiet Dark theme using Design B Full-Height Split titlebar chrome](docs/screenshots/03-workbench-quiet-dark-split.png)](docs/screenshots/03-workbench-quiet-dark-split.png) | [![Active GPU vanity search showing Radar Sweep 2D canvas animation and live throughput telemetry](docs/screenshots/04-live-search-animation.png)](docs/screenshots/04-live-search-animation.png) |
| *Design B full-height split layout in Quiet Dark, aligning the sidebar and workspace controls directly with the top window chrome.* | *Live GPU search displaying the Radar Sweep canvas animation with configurable Before, Current, and After scan colors.* |

<details>
<summary><b>📸 View 8 more screenshots (Settings, App Icons, Animations, Privacy Vault, Hardware, Inspector, CREATE2 &amp; Narrow Window)</b></summary>

<br>

| Standalone Settings Window (Layout and Theme) | App Icons and Display Scaling (Quiet Dark) |
| :---: | :---: |
| [![Popped-out standalone Settings window showing four header layouts and eight themes](docs/screenshots/05-settings-layout-theme.png)](docs/screenshots/05-settings-layout-theme.png) | [![Quiet Dark Settings window showing eight selectable app icons and independent UI and font scaling controls](docs/screenshots/05b-settings-scale-font-quiet-dark.png)](docs/screenshots/05b-settings-scale-font-quiet-dark.png) |
| *Quiet-patterned two-pane standalone Settings window supporting live docking and undocking, four titlebar styles, and eight themes.* | *Eight live-switchable application icons (updating windows, Start Menu, and pinned taskbar icons) paired with independent UI and font scale inputs (70 to 200 percent).* |

| Settings: Search Animations and Scan Colors | Settings: Privacy, Clipboard, and Encrypted Vault |
| :---: | :---: |
| [![Settings Animations page showing four selectable live search animations and color controls](docs/screenshots/06-settings-animations.png)](docs/screenshots/06-settings-animations.png) | [![Settings Privacy page showing screen-capture shield, clipboard auto-clear, sectioned copy, and AES-256-GCM vault encryption](docs/screenshots/07-settings-privacy-vault.png)](docs/screenshots/07-settings-privacy-vault.png) |
| *Four selectable two-dimensional canvas animations (Page Scanner, Radar Sweep, Orbital Prism, and Hex Tumbler) with customizable scan-zone colors.* | *Screen-capture Privacy Shield, window-unfocus auto-masking, configurable clipboard timer, sectioned copy defaults, and Argon2id with AES-256-GCM vault encryption.* |

| Settings: Compute Hardware and Thermal Duty | Offline Wallet Inspector and Verifier |
| :---: | :---: |
| [![Settings Hardware page showing OpenCL GPU selection and laptop thermal duty controls](docs/screenshots/07b-settings-hardware.png)](docs/screenshots/07b-settings-hardware.png) | [![Offline Wallet Inspector verifying the public BIP-39 test phrase across five sequential accounts](docs/screenshots/08-offline-inspector.png)](docs/screenshots/08-offline-inspector.png) |
| *Dynamic OpenCL GPU discovery, single-device or multi-GPU targeting, and laptop cooling duty limits (100, 75, and 50 percent).* | *Air-gapped Offline Wallet Inspector validating BIP-39 checksums, derivation path presets, and five sequential accounts with zero disk writes.* |

| CREATE2 Deterministic Salt Mode | Responsive Narrow Window (860 by 640, Design B) |
| :---: | :---: |
| [![CREATE2 Salt mode sidebar for EIP-1014 deterministic contract address grinding alongside vault results](docs/screenshots/09-create2-salt-mode.png)](docs/screenshots/09-create2-salt-mode.png) | [![Shrunk 860 by 640 window in Design B demonstrating clean toolbar wrapping and collision-free caption controls](docs/screenshots/10-compact-narrow-responsive.png)](docs/screenshots/10-compact-narrow-responsive.png) |
| *Ethereum Improvement Proposal 1014 (EIP-1014) CREATE2 salt mode for deterministic smart contracts and post-quantum-upgradable smart accounts.* | *Narrow window layout in Design B confirming automatic tab relocation, compact icon utilities, clean toolbar wrapping, and full two-centimeter drag clearance.* |

</details>

---

<a id="download"></a>

## 📥 Download and install

Neither the desktop workbench (`ecclesia-vanity`) nor the standalone command-line interface (`ecclesia-vanity-cli`) requires Rust, Cargo, or a vendor graphics SDK to run. Download the prebuilt release for your operating system from [GitHub Releases](https://github.com/EccleSoftLabs/EcclesiaVanity/releases); both executables detect installed NVIDIA, AMD, and Intel GPUs automatically via the host OpenCL installable client driver (ICD) and fall back to multi-core central processing unit (CPU) execution if no GPU is present.

### 📦 Which package?

| Platform | Asset | Contents and Installation |
| :--- | :--- | :--- |
| 🪟 **Windows (`x64`)** | `EcclesiaVanity-v<ver>-<date>-win-x64.exe` | Installer bundling `ecclesia-vanity.exe` and `ecclesia-vanity-cli.exe` with an optional checkbox to add `ecclesia-vanity-cli` to user `PATH`. |
| 🪟 **Windows Portable (`x64`)** | `EcclesiaVanity-v<ver>-<date>-win-x64-portable.zip` | Extract anywhere and run `ecclesia-vanity.exe` or `ecclesia-vanity-cli.exe` directly with zero installation. |
| 🍎 **macOS (`arm64` & `x64`)** | `EcclesiaVanity-v<ver>-<date>-macos-<arch>.tar.gz` | Extract and run `./ecclesia-vanity` or place `ecclesia-vanity-cli` on `PATH` (for example, `/usr/local/bin`). |
| 🐧 **Linux (`x64`)** | `EcclesiaVanity-v<ver>-<date>-linux-x64.tar.gz` | Extract and run `./ecclesia-vanity` (desktop GIMP Toolkit (GTK) 4) or place `ecclesia-vanity-cli` anywhere on a desktop or headless GPU server (links no graphical user interface (GUI) libraries). |

> **⚠️ Beta Binaries Notice:** Pre-release `0.1.0-beta.x` installers and archives are currently unsigned. Verify downloaded files against `SHA256SUMS.txt` before execution, or compile from source below.

### 🛠️ Step-by-step setup by operating system

#### 🪟 Windows (`x64`)

1. Download the installer (`EcclesiaVanity-v<ver>-<date>-win-x64.exe`) or portable ZIP (`EcclesiaVanity-v<ver>-<date>-win-x64-portable.zip`) together with `SHA256SUMS.txt`.
2. Verify the Secure Hash Algorithm 256 (SHA-256) checksum in PowerShell (`Get-FileHash .\EcclesiaVanity-*.exe -Algorithm SHA256`) against `SHA256SUMS.txt`.
3. For the installer, run the `.exe` and check **Add `ecclesia-vanity-cli` CLI to user PATH**, then launch **Ecclesia Vanity** from the Start Menu.
4. For the portable ZIP, extract and run either binary directly:

```powershell
# Extract the portable archive (unpacks into .\EcclesiaVanity\)
Expand-Archive -Path .\EcclesiaVanity-v0.1.0-beta.1-YYYY-MM-DD-win-x64-portable.zip -DestinationPath .
Set-Location .\EcclesiaVanity

# Launch the desktop workbench
.\ecclesia-vanity.exe

# Or run the standalone CLI directly (detects installed NVIDIA, AMD, or Intel OpenCL GPUs automatically)
.\bin\ecclesia-vanity-cli.exe --gpu-list
```

#### 🍎 macOS (`arm64` Apple Silicon and `x64` Intel)

```bash
# Verify SHA-256 checksum
shasum -a 256 -c SHA256SUMS.txt --ignore-missing

# Extract (unpacks into ./EcclesiaVanity/) and mark both binaries executable
tar -xzf EcclesiaVanity-v0.1.0-beta.1-YYYY-MM-DD-macos-arm64.tar.gz
cd EcclesiaVanity
chmod +x ./ecclesia-vanity ./ecclesia-vanity-cli

# Clear the quarantine attribute for unsigned beta binaries if Gatekeeper blocks execution
xattr -dr com.apple.quarantine ./ecclesia-vanity ./ecclesia-vanity-cli

# Launch the desktop workbench, or run/install the standalone CLI
./ecclesia-vanity
./ecclesia-vanity-cli --gpu-list
sudo install -m 755 ./ecclesia-vanity-cli /usr/local/bin/ecclesia-vanity-cli
```

#### 🐧 Linux (`x64`, Desktop and Headless GPU Servers)

```bash
# Verify SHA-256 checksum
sha256sum -c SHA256SUMS.txt --ignore-missing

# Extract (unpacks into ./EcclesiaVanity/) and mark both binaries executable
tar -xzf EcclesiaVanity-v0.1.0-beta.1-YYYY-MM-DD-linux-x64.tar.gz
cd EcclesiaVanity
chmod +x ./ecclesia-vanity ./ecclesia-vanity-cli

# Launch the desktop workbench (systems with GTK 4 installed)
./ecclesia-vanity

# Run the standalone CLI directly (desktop or headless GPU server; zero GUI dependencies)
./ecclesia-vanity-cli --gpu-list

# Optional: install the CLI onto user PATH
install -Dm755 ./ecclesia-vanity-cli "$HOME/.local/bin/ecclesia-vanity-cli"
```

Platform-specific driver details and runtime notes are documented in [platforms/README.md](platforms/README.md).

---

<a id="modes"></a>

## ⚙️ Generation modes

Ecclesia Vanity supports three cryptographic generation modes in both the desktop workbench and `ecclesia-vanity-cli`:

| Mode | Output | Compute Engine | Best Use Case |
| :--- | :--- | :--- | :--- |
| 🌱 **`--mode mnemonic`** *(default)* | 12-word (128-bit) or 24-word (256-bit) BIP-39 recovery phrase, optional passphrase(s), and derivation path (`m/44'/60'/0'/0/0`) | Multi-core CPU or OpenCL GPU (`--gpu`) | Everyday wallets and hardware-wallet recovery (24-word seeds provide approximately 128-bit post-quantum (PQ) entropy against Grover search). |
| ⚡ **`--mode privkey`** | Direct 256-bit `secp256k1` private key (no mnemonic phrase) | Multi-core CPU or OpenCL GPU (`--gpu`) | Maximum vanity throughput (hundreds of millions of keys per second on one GPU) for raw private key or Web3 Keystore V3 imports. |
| 🏛️ **`--mode create2`** | 32-byte EIP-1014 `CREATE2` deployment salt for a given `--deployer` and `--init-code-hash` | Stack-allocated multi-core CPU Keccak-256 engine | Deterministic smart-contract addresses and PQ-upgradable smart accounts (Ethereum Request for Comments 4337 (ERC-4337) or Ethereum Improvement Proposal 7702 (EIP-7702)) with no bound elliptic-curve key. |

- **Mode 1 (`mnemonic`):** Implements full Unicode normalization form compatibility decomposition (NFKD) passphrase handling, single or multi-passphrase rotation (`--passphrase`, `EV_PASSPHRASE`, or `--passphrase-file`), and configurable Bitcoin Improvement Proposal 32 (BIP-32) and BIP-44 hierarchical deterministic (HD) derivation paths.
- **Mode 2 (`privkey`):** Every GPU work-item and CPU worker draws an independent 256-bit base scalar directly from the host OS CSPRNG, optionally mixed with extra user entropy via hash-based message authentication code (HMAC) extract-and-expand key derivation with Secure Hash Algorithm 512 (HKDF-SHA512) and re-seeded every $2^{20}$ steps per lane, avoiding the 32-bit seed-space collapse exploited in Profanity.
- **Mode 3 (`create2`):** Computes `keccak256(0xff || deployer || salt || init_code_hash)[12..32]` directly. Because no elliptic-curve public key is bound to the address, upgradable smart accounts can later migrate to National Institute of Standards and Technology (NIST) Federal Information Processing Standards (FIPS) [FIPS 204 Module-Lattice-Based Digital Signature Algorithm (ML-DSA)](https://csrc.nist.gov/pubs/fips/204/final) or [FIPS 205 Stateless Hash-Based Digital Signature Algorithm (SLH-DSA)](https://csrc.nist.gov/pubs/fips/205/final) signatures while keeping the exact vanity address.

---

<a id="cli-usage"></a>

## 💻 Command-line usage

Invoke `ecclesia-vanity-cli` from any directory once placed on `PATH` (or prefix with `./ecclesia-vanity-cli` on macOS and Linux, and `.\ecclesia-vanity-cli.exe` on Windows):

```text
Usage: ecclesia-vanity-cli [OPTIONS]

Generation & Derivation:
  --mode <MODE>                Generation mode: mnemonic, privkey, or create2 [default: mnemonic]
  --bits <BITS>                BIP-39 entropy width: 128 (12 words) or 256 (24 words) [default: 128]
  --hd-path <PATH>             BIP-32/BIP-44 HD derivation path (mnemonic mode) [default: m/44'/60'/0'/0/0]
  --passphrase <TEXT>          BIP-39 passphrase(s); repeatable or comma-separated (prefer EV_PASSPHRASE)
  --passphrase-file <FILE>     UTF-8 file with one BIP-39 passphrase per line
  --deployer <ADDRESS>         Deployer or factory address (0x + 40 hex chars; required for --mode create2)
  --init-code-hash <HASH>      Contract keccak256(init_code) (0x + 64 hex chars; required for --mode create2)
  --extra-entropy <TEXT>       Extra user entropy mixed with OS CSPRNG via HKDF-SHA512 (prefer env or file)
  --extra-entropy-file <FILE>  File containing extra user entropy bytes mixed via HKDF-SHA512

Vanity Filtering & Regex:
  --prefix <HEX_LIST>          Required hex prefix(es), comma-separated (leading 0x optional)
  --suffix <HEX_LIST>          Required hex suffix(es), comma-separated
  --pair <PREFIX:SUFFIX>       Additional independent PREFIX:SUFFIX rule pairs (repeatable; OR across pairs)
  --contains <HEX_LIST>        Hex substring(s) required inside the address (repeatable or comma-separated)
  --strict                     Require ALL --contains substrings instead of ANY single substring
  --case-sensitive-hex         Match prefix, suffix, and contains rules against exact EIP-55 checksum casing
  --regex <PATTERN>            Regex pattern(s) matched against the Ethereum address (repeatable)
  --regex-all                  Require ALL --regex patterns to match (AND) instead of ANY (OR)
  --regex-engine <ENGINE>      Regex dialect: re2 (fast DFA), pcre (\1 & lookarounds), or oniguruma [default: re2]
  --regex-eip55                Evaluate regex patterns case-sensitively against EIP-55 checksummed addresses

Hardware, Limits & Benchmarking:
  -n, --limit <N>              Stop after N verified matches (0 = unlimited until --duration or Ctrl+C) [default: 1]
  --duration <SECONDS>         Optional maximum run time in seconds (ideal for timed benchmarks)
  --gpu                        Enable OpenCL GPU acceleration (auto-selects primary GPU)
  --gpu-device <INDEX>         Select specific OpenCL GPU index (repeatable; implies --gpu)
  --all-gpus                   Run concurrently across every detected OpenCL GPU (implies --gpu)
  --gpu-list                   List detected OpenCL GPU devices and exit
  --gpu-batch <ITEMS>          Override GPU work-item batch size per kernel launch
  --gpu-duty <25..=100>        GPU thermal duty cycle percent: 100 = full, 75 = cool, 50 = quiet [default: 100]
  --threads <N>                CPU worker threads when running on CPU (0 = all logical cores) [default: 0]

Storage, Vault & Automation:
  --db <FILE>                  SQLite vault path [default: ecclesia_vanity.db]
  --memory-only                Output verified matches in RAM only without writing to SQLite
  --dry-run                    Benchmark throughput without persisting matches to SQLite
  --vault-password-env <VAR>   Env var holding vault master password [default: EV_VAULT_PASSWORD]
  --encrypt-vault              Enable Argon2id + AES-256-GCM encryption on --db using --vault-password-env and exit
  --restore-backup <FILE>      Restore an Argon2id + AES-256-GCM .evault.json backup into --db (chains --export-* flags)
  --backup-password-env <VAR>  Env var holding backup password for --restore-backup [default: EV_BACKUP_PASSWORD]
  --export-csv <FILE>          Export wallets from --db to CSV (standalone with -n 0, after generation, or after --restore-backup)
  --export-json <FILE>         Export wallets from --db to JSON (standalone with -n 0, after generation, or after --restore-backup)
  --reset-vault                Permanently delete saved wallets, clear vault encryption, scrub SQLite pages, and exit (prompts unless --yes)
  -y, --yes                    Skip interactive confirmation prompts for --reset-vault or plaintext --restore-backup
  --no-print-secrets           Print only EIP-55 addresses to stdout (requires vault persistence; rejected with --memory-only)
  --json                       Emit verified matches and the final summary as newline-delimited JSON
  --color <MODE>               Control ANSI terminal color output: auto, always, or never (respects NO_COLOR) [default: auto]
  --no-progress                Disable live in-place progress bar animation (alias: --compatible)
  -h, --help                   Show command-line help summary
  -V, --version                Print version and ISO-8601 release date
```

### 🔑 Secret-safe environment variables

Passing passphrases, vault passwords, or extra entropy via environment variables or files keeps sensitive strings out of shell history and process lists:

| Variable | Purpose |
| :--- | :--- |
| `EV_PASSPHRASE` | Supplies one or more comma-separated BIP-39 passphrases in `--mode mnemonic` without passing `--passphrase` on the command line. |
| `EV_EXTRA_ENTROPY` | Supplies extra user entropy mixed with the host OS CSPRNG via HKDF-SHA512. |
| `EV_VAULT_PASSWORD` | Unlocks an Argon2id and AES-256-GCM encrypted SQLite vault (override name with `--vault-password-env`). |
| `EV_BACKUP_PASSWORD` | Decrypts an `.evault.json` backup during `--restore-backup` (override name with `--backup-password-env`). |

On Windows PowerShell, set variables ahead of the command and clear them immediately afterward (for example, `$env:EV_PASSPHRASE="alpha,beta"; .\ecclesia-vanity-cli.exe ...; Remove-Item Env:EV_PASSPHRASE`).

---

<a id="benchmarks"></a>

## 📊 Benchmarks

Measured directly with the compiled release binary (`ecclesia-vanity-cli`) on an unthrottled Windows workstation equipped with an **AMD Ryzen 7 6800H** (16 logical threads) and an **NVIDIA GeForce RTX 3070 Laptop GPU** (40 compute units, 8 GiB VRAM, OpenCL 3.0 CUDA driver). Every live GPU match is independently re-derived and verified on the CPU via `ecclesia-vanity-core` before output or storage.

| Generation Mode | CPU (16 Threads) | OpenCL GPU (RTX 3070 Laptop) | Observed Speedup |
| :--- | :---: | :---: | :---: |
| 🌱 **Mode 1: BIP-39 Mnemonic (12-word)** | `2,680 w/s` | **`~160,000 w/s`** | **~60x** |
| 🌱 **Mode 1: BIP-39 Mnemonic (24-word + 3 passphrases)** | `2,391 w/s` | **`133,603 to 146,471 w/s`** | **~56x to 61x** |
| ⚡ **Mode 2: Direct Private Key (`secp256k1`)** | `692,016 to 780,044 w/s` | **`348.67M to 373.44M w/s`** | **~450x to 540x** |
| 🏛️ **Mode 3: EIP-1014 `CREATE2` Salt (Keccak-256)** | **`11.89M salts/s`** | Uses multi-core CPU engine automatically | Native CPU engine |

> **💡 Tip:** When benchmarking raw throughput with `--dry-run --duration <seconds>`, pass a high-difficulty prefix (such as `--prefix 0x00000000`) so CPU runs do not spend time constructing millions of candidate wallet structs. On laptops, use `--gpu-duty 75` (Cool) or `--gpu-duty 50` (Quiet) for quiet long-running searches.

<details>
<summary><b>📋 Reproducible benchmark commands and raw measurements</b></summary>

<br>

#### Mode 1: BIP-39 24-Word Mnemonic with 3 Passphrases (CPU vs. GPU)

```console
$ EV_PASSPHRASE="alpha,beta,gamma" ecclesia-vanity-cli --mode mnemonic --bits 256 --prefix 0x000000 --dry-run --duration 5
Engine: CPU (16 threads)
Difficulty: ~16777216 attempts/match
Done: checked 11984 wallets, matched 0 in 5.01s (2390.52 w/s)

$ EV_PASSPHRASE="alpha,beta,gamma" ecclesia-vanity-cli --mode mnemonic --bits 256 --prefix 0x000000 --gpu --gpu-device 0 --dry-run --duration 5
Engine: OpenCL GPU ([0] NVIDIA GeForce RTX 3070 Laptop GPU (40 CUs, 8191 MiB, OpenCL 3.0 CUDA))
Difficulty: ~16777216 attempts/match
Done: checked 696320 wallets, matched 0 in 5.21s (133603.10 w/s)
```

#### Mode 2: Direct Private Key (CPU vs. GPU)

```console
$ ecclesia-vanity-cli --mode privkey --prefix 0x00000000 --dry-run --duration 5
Engine: CPU (16 threads)
Difficulty: ~4294967296 attempts/match
Done: checked 3515136 wallets, matched 0 in 5.08s (692015.79 w/s)

$ ecclesia-vanity-cli --mode privkey --prefix 0x00000000 --gpu --gpu-device 0 --dry-run --duration 5
Engine: OpenCL GPU ([0] NVIDIA GeForce RTX 3070 Laptop GPU (40 CUs, 8191 MiB, OpenCL 3.0 CUDA))
Difficulty: ~4294967296 attempts/match
Done: checked 1897922560 wallets, matched 0 in 5.08s (373439490.50 w/s)
```

#### Mode 3: EIP-1014 `CREATE2` Salt Grinding (Multi-Core CPU)

```console
$ ecclesia-vanity-cli --mode create2 --deployer 0x4e59b44847b379578588920ca78fbf26c0b4956c --init-code-hash 0x0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef --prefix 0x0000000000 --dry-run --duration 8
Engine: CPU (16 threads)
Difficulty: ~1099511627776 attempts/match
Done: checked 95564357 wallets, matched 0 in 8.03s (11894643.28 w/s)
```

</details>

---

<a id="examples"></a>

## 🧪 Command-line examples

All keys and phrases printed in the sample outputs below were generated during ephemeral throwaway runs for documentation purposes only and must never be funded. In interactive terminals, `ecclesia-vanity-cli` renders a live progress bar, aligned result tables, and American National Standards Institute (ANSI) color highlighting on matched prefixes, suffixes, and throughput metrics (automatically disabled when piped, when `NO_COLOR` is set, or under `--json` or `--color never`).

### 🔍 1. Inspect detected OpenCL GPUs

```console
$ ecclesia-vanity-cli --gpu-list
Detected OpenCL GPU Devices:
[0] NVIDIA GeForce RTX 3070 Laptop GPU (40 CUs, 8191 MiB, OpenCL 3.0 CUDA)
[1] gfx1035 (6 CUs, 6345 MiB, OpenCL 2.0 AMD-APP (3628.0))
```

### 🌱 2. Basic 12-word BIP-39 vanity search (Memory-Only)

```console
$ ecclesia-vanity-cli --mode mnemonic --prefix 0x00 -n 2 --memory-only
==================== Ecclesia Vanity =======================
Version    : v0.1.0-beta.1 (2026-12-21)
Mode       : Mode 1 (BIP-39 12-word Mnemonic, m/44'/60'/0'/0/0)
Engine     : CPU (16 threads)
Filter     : prefix=0x00 | limit=2
Difficulty : ~256 attempts/match
Storage    : Memory-Only (RAM only, zero disk writes)
============================================================

#     Address                                     Path              Seed Phrase
----  ------------------------------------------  ----------------  ------------------------------------------------
1     0x005b5Ec7168941A7A4Ad1934488e220B91be1e52  m/44'/60'/0'/0/0  food ecology cereal behave truth bonus lawn traffic scatter seed cube final
2     0x00E5b533c67c3758B6E97FE3D53Bd61BfE085b12  m/44'/60'/0'/0/0  walk cool olympic harbor unfold present praise feature permit brisk sphere bracket

[████████████████████████████████████] 100.00% | 2.07K w/s | checked: 163 | matched: 2 / 2 | 0.08s

Resolved Speed : 2,072.47 w/s (2.07K w/s)
Total Duration : 0.08s
Total Checked  : 163
Total Matched  : 2
```

### ⚡ 3. High-throughput Direct Private Key mode on GPU

```console
# Primary GPU at 75% thermal duty, finding 5 addresses starting with 0x000000
$ ecclesia-vanity-cli --mode privkey --prefix 0x000000 -n 5 --gpu --gpu-duty 75 --memory-only

# Target GPU device index 0 explicitly, or combine every detected GPU simultaneously
$ ecclesia-vanity-cli --mode privkey --prefix 0xdead --suffix beef -n 3 --gpu-device 0 --memory-only
$ ecclesia-vanity-cli --mode privkey --prefix 0x000000 -n 2 --all-gpus --memory-only
```

Sample formatted output (`--mode privkey --prefix 0x0000 -n 2 --memory-only`):

```console
==================== Ecclesia Vanity =======================
Version    : v0.1.0-beta.1 (2026-12-21)
Mode       : Mode 2 (Direct 256-bit secp256k1 Private Key)
Engine     : CPU (16 threads)
Filter     : prefix=0x0000 | limit=2
Difficulty : ~65,536 attempts/match
Storage    : Memory-Only (RAM only, zero disk writes)
============================================================

#     Address                                     Private Key
----  ------------------------------------------  ----------------------------------------------------------------
1     0x000009C6b0edD28F3e81Da8128c7EA1F2ee66395  b28c43a09a47dc2a14da9af91a8a4f036828905b61fad2b3cd97703f71dc3d55
2     0x00001cc65f7Ed49b3658e6865624c5e5f9aEFC91  39706b1f9d824d86de19693dbf5fe1ae23b8e95f4ee0d34d432133eb390a339b

[████████████████████████████████████] 100.00% | 581.39K w/s | checked: 57,998 | matched: 2 / 2 | 0.10s

Resolved Speed : 581,389.29 w/s (581.39K w/s)
Total Duration : 0.10s
Total Checked  : 57,998
Total Matched  : 2
```

### 🔐 4. 24-word BIP-39 with passphrases, custom HD path, and extra entropy

```console
$ EV_PASSPHRASE="alpha,beta,gamma" EV_EXTRA_ENTROPY="dice-415263-621435" \
  ecclesia-vanity-cli --mode mnemonic --bits 256 --prefix 0x00 -n 2 --memory-only
==================== Ecclesia Vanity =======================
Version    : v0.1.0-beta.1 (2026-12-21)
Mode       : Mode 1 (BIP-39 24-word Mnemonic, m/44'/60'/0'/0/0, 3 passphrase(s))
Engine     : CPU (16 threads)
Filter     : prefix=0x00 | limit=2
Difficulty : ~256 attempts/match
Storage    : Memory-Only (RAM only, zero disk writes)
============================================================

#     Address                                     Passphrase    Path              Seed Phrase
----  ------------------------------------------  ------------  ----------------  ------------------------------------------------
1     0x00B104ff55166EbD3463c57c1f93cadEbe715154  beta          m/44'/60'/0'/0/0  bunker else truly front nuclear embark rotate panic there open topic myself mom bean asthma civil peace royal thing route crowd super symptom ring
2     0x003634d96880f3349B621dB92fB57020Cadc7846  beta          m/44'/60'/0'/0/0  battle series urge ripple travel weather vintage hole neither isolate wish device power churn abandon unique amused oven indicate charge margin demise pole scare

[████████████████████████████████████] 100.00% | 2.26K w/s | checked: 1,291 | matched: 2 / 2 | 0.57s

Resolved Speed : 2,257.75 w/s (2.26K w/s)
Total Duration : 0.57s
Total Checked  : 1,291
Total Matched  : 2

# Add --gpu for ~133K-146K w/s on RTX 3070 Laptop GPU, or load passphrases from a plain-text Unicode Transformation Format 8-bit (UTF-8) file with a custom HD path
$ ecclesia-vanity-cli --mode mnemonic --bits 256 --passphrase-file passphrases.txt --hd-path "m/44'/60'/1'/0/0" --prefix 0x0000 -n 3 --gpu --memory-only
```

### 🎯 5. Multi-pair rules, strict contains, EIP-55 case sensitivity, and 3-engine regex

```bash
# Disjunctive prefix/suffix pairs: (0xcccc...cccc) OR (0xaaaa...aaaa)
ecclesia-vanity-cli --mode privkey --pair 0xcccc:cccc --pair 0xaaaa:aaaa -n 3 --gpu --memory-only

# Require ALL substrings ("cafe" AND "babe") inside the address body
ecclesia-vanity-cli --mode privkey --prefix 0x00 --contains cafe,babe --strict -n 2 --gpu --memory-only

# Match exact mixed-case EIP-55 checksum letters ("0xDead" with capital D and lowercase ead)
ecclesia-vanity-cli --mode privkey --prefix 0xDead --case-sensitive-hex -n 2 --gpu --memory-only

# RE2 (default fast deterministic finite automaton (DFA), resistant to regular expression denial of service (ReDoS))
ecclesia-vanity-cli --mode privkey --regex '^0x0000.*cafe$' -n 2 --gpu --memory-only
ecclesia-vanity-cli --mode privkey --regex '^0xDeadBeef' --regex-eip55 -n 1 --gpu --memory-only

# Perl-compatible regular expressions (PCRE) with backreferences (\1) and negative lookahead
ecclesia-vanity-cli --mode privkey --prefix 0x00 --regex '^0x([0-9a-f]{4}).*\1$' --regex-engine pcre -n 2 --gpu --memory-only
ecclesia-vanity-cli --mode privkey --prefix 0x000 --regex '^0x000(?!0)' --regex-engine pcre -n 2 --gpu --memory-only

# Oniguruma (character-class intersection and named backreferences)
ecclesia-vanity-cli --mode privkey --regex '^0x[a-f&&[^bd]]{6}' --regex-engine oniguruma -n 2 --memory-only
ecclesia-vanity-cli --mode privkey --regex '^0x(?<tag>[0-9a-f]{4}).*\k<tag>$' --regex-engine oniguruma -n 2 --memory-only
```

### 🏛️ 6. Mode 3: EIP-1014 `CREATE2` deterministic salt grinding

```console
$ ecclesia-vanity-cli --mode create2 \
  --deployer 0x4e59b44847b379578588920ca78fbf26c0b4956c \
  --init-code-hash 0x0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
  --prefix 0x0000 -n 2 --memory-only
==================== Ecclesia Vanity =======================
Version    : v0.1.0-beta.1 (2026-12-21)
Mode       : Mode 3 (EIP-1014 CREATE2 Deterministic Salt)
Engine     : CPU (16 threads, native Keccak-256 engine)
Filter     : prefix=0x0000 | limit=2
Difficulty : ~65,536 attempts/match
Storage    : Memory-Only (RAM only, zero disk writes)
============================================================

#     Address                                     CREATE2 Salt                                                        Deployer
----  ------------------------------------------  ------------------------------------------------------------------  ------------------------------------------
1     0x000074217868f9C2b7dD213E9f8AD29c8E7AD71E  0x8cec7b1103a1898ea0f1654b2afdf3c51af6ffdba2871d8efd800dd03e28754e  0x4e59b44847b379578588920cA78FbF26c0B4956C
2     0x0000823764fe295737427d08786FD517A3F20596  0x2b2d4b1e107f32370af173e7a619ed3a20491c092671bb12a2e366c9b94e06da  0x4e59b44847b379578588920cA78FbF26c0B4956C

[████████████████████████████████████] 100.00% | 6.20M w/s | checked: 69,120 | matched: 2 / 2 | 0.01s

Resolved Speed : 6,202,051.20 w/s (6.20M w/s)
Total Duration : 0.01s
Total Checked  : 69,120
Total Matched  : 2
```

### 🗄️ 7. Encrypted SQLite vault, backups, exports, reset, and JSON automation

```console
# Suppress secrets on stdout while persisting verified matches to an encrypted vault and emitting JSON lines
$ EV_VAULT_PASSWORD="<master>" ecclesia-vanity-cli --db vanity_vault.db --mode privkey --prefix 0x000 -n 2 --no-print-secrets --json
{"address":"0x000431585f00a444ec75eee1ab29f23cf26700f9","checksum_address":"0x000431585F00A444Ec75eeE1ab29F23cf26700f9","bits":0}
{"address":"0x0008725c236ba2efca4bf0f0a625a3285a778c63","checksum_address":"0x0008725C236bA2EfCA4BF0f0a625a3285a778C63","bits":0}
{"summary":true,"checked":13152,"matched":2,"elapsed_secs":0.022,"rate_per_sec":609820.56}
```

```bash
# Enable Argon2id + AES-256-GCM encryption on a vault from the CLI (migrates existing rows & scrubs freed pages)
EV_VAULT_PASSWORD="<master>" ecclesia-vanity-cli --db vanity_vault.db --encrypt-vault

# Save verified matches into an encrypted SQLite vault (unlocks automatically via EV_VAULT_PASSWORD)
EV_VAULT_PASSWORD="<master>" ecclesia-vanity-cli --db vanity_vault.db --mode mnemonic --bits 256 --prefix 0x0000 -n 5 --gpu

# Restore an Argon2id + AES-256-GCM `.evault.json` backup into `--db` (optionally chaining `--export-json` / `--export-csv`)
EV_VAULT_PASSWORD="<master>" EV_BACKUP_PASSWORD="<backup>" ecclesia-vanity-cli --db vanity_vault.db --restore-backup backup.evault.json --export-json restored.json

# Export all wallets from `--db` to comma-separated values (CSV) or JSON without running a search (`-n 0`)
EV_VAULT_PASSWORD="<master>" ecclesia-vanity-cli --db vanity_vault.db -n 0 --export-csv wallets.csv --export-json wallets.json

# Permanently reset a vault (prompts to type RESET interactively; pass --yes for non-interactive scripts)
ecclesia-vanity-cli --db vanity_vault.db --reset-vault
```

---

<a id="security"></a>

## 🛡️ Security and hardening

At-rest vaults (`ecclesia_vanity.db`) and encrypted backups (`*.evault.json`) use Argon2id (`64 MiB`, `t=3`, `p=4`) key derivation paired with AES-256-GCM authenticated encryption with associated data (AEAD), providing approximately 128-bit PQ symmetric security aligned with [National Security Agency (NSA) Commercial National Security Algorithm Suite 2.0 (CNSA 2.0)](https://media.defense.gov/2022/Sep/07/2003071834/-1/-1/0/CSA_CNSA_2.0_ALGORITHMS_.PDF). Until encryption is enabled, the desktop application defaults to **Memory-Only** mode, keeping verified matches strictly in random access memory (RAM) with zero disk writes.

- **Zero-SDK GPU hygiene:** Loads `OpenCL.dll` strictly through `LOAD_LIBRARY_SEARCH_SYSTEM32` on Windows (`libOpenCL.so.1` on Linux, `OpenCL.framework/OpenCL` on macOS), overwrites sensitive OpenCL VRAM buffers with zeros on stop, and re-verifies every candidate match independently on the CPU.
- **Forensic SQLite hygiene:** Activates `PRAGMA secure_delete = ON` on every connection, runs `PRAGMA wal_checkpoint(TRUNCATE); VACUUM;` after deletion or reset, applies `0o700` / `0o600` Unix permissions, and sets `FILE_ATTRIBUTE_NOT_CONTENT_INDEXED` on Windows.
- **Clipboard & display protection:** Windows copies exclude Clipboard History (`Win+V`) and Cloud Clipboard; macOS sets `ConcealedType`, `TransientType`, and `AutoGeneratedType`; sectioned out-of-order copying (`P1..PN`) and a SHA-256 verified auto-clear timer (1 to 3600 seconds, default 30s) limit accidental exposure.
- **Memory & crash-dump guards:** Applies best-effort crash-dump suppression (`SetErrorMode` and `WerSetFlags` on Windows; `PR_SET_DUMPABLE=0` and `RLIMIT_CORE=0` on Linux and Android; `RLIMIT_CORE=0` and release `PT_DENY_ATTACH` on macOS and iOS) alongside the air-gapped **Offline Wallet Inspector**.
- **Opt-in Ed25519-signed updates:** Built on `nsh-updater` with zero background network calls by default (manual **Check for Updates** in **Settings -> About**, optional startup check toggle, Stable and Beta channels, pinned Ed25519 manifest signature, HTTPS-only transport, SHA-256 archive verification, and Install & Relaunch / Install on Quit with active-search and unsaved-key guards). Compile with `--no-default-features` to strip the updater and all HTTP/TLS crates entirely for strictly air-gapped deployments.

Full security documentation and threat boundaries:

- 📜 **[SECURITY.md](SECURITY.md):** Vulnerability disclosure policy, security controls inventory, threat-model boundaries, and audit commands.
- 🧭 **[docs/SECURITY_AND_DERIVATION_PATHS.md](docs/SECURITY_AND_DERIVATION_PATHS.md):** Post-quantum analysis (Grover and Shor), AES-256-GCM versus legacy Web3 Keystore V3 (`aes-128-ctr`) rationale, Profanity immunity proof, BIP-32/BIP-44 path comparison table, complete regex matrix, and offline Foundry `cast` verification commands.

> Production keys should always be generated and stored on a trusted offline workstation. For long-horizon custody, prefer 24-word seed phrases (or `CREATE2` smart accounts), enable Argon2id + AES-256-GCM vault encryption (or stay in **Memory-Only** mode), and cross-verify high-value addresses offline before funding.

---

<a id="faq"></a>

## ❓ FAQ

<details>
<summary><b>Does Ecclesia Vanity ever connect to the internet?</b></summary>
<br>
Not by default. <code>ecclesia-vanity-cli</code> compiles zero network code, and the desktop workbench sends zero telemetry or background requests on startup. The desktop app includes an opt-in Ed25519-signed updater under <b>Settings -&gt; About -&gt; Software Updates</b> that only reaches GitHub Releases when you click <b>Check for Updates</b> (or opt into startup checks). For strict air-gapped environments, build with <code>cargo build --release --locked -p ecclesia-vanity-app --no-default-features</code> to compile out all HTTP, TLS, and updater code completely.
</details>

<details>
<summary><b>Is it immune to the 2022 Profanity private-key recovery vulnerability?</b></summary>
<br>
Yes. Profanity seeded a single 64-bit Mersenne Twister pseudorandom number generator (PRNG) with only 32 bits of entropy, allowing attackers to invert public keys in seconds. In Ecclesia Vanity Mode 2, every OpenCL GPU work-item and every CPU worker draws an independent 256-bit base scalar directly from the host OS CSPRNG (optionally mixed with user entropy via HKDF-SHA512) and re-seeds every 2<sup>20</sup> steps per lane. See the full proof in <a href="docs/SECURITY_AND_DERIVATION_PATHS.md">docs/SECURITY_AND_DERIVATION_PATHS.md</a>.
</details>

<details>
<summary><b>Do I need Rust, Cargo, or the CUDA/OpenCL SDK installed to run it?</b></summary>
<br>
No. Prebuilt Windows, macOS, and Linux binaries ship as self-contained executables that load the host GPU driver's OpenCL runtime dynamically at runtime. Rust is only needed if you choose to compile from source.
</details>

<details>
<summary><b>Can I run the CLI on a headless Linux GPU server without GTK or a desktop?</b></summary>
<br>
Yes. <code>ecclesia-vanity-cli</code> links zero GUI or GTK libraries and runs directly over SSH on headless NVIDIA, AMD ROCm, or Intel OpenCL servers.
</details>

<details>
<summary><b>Why does Web3 Keystore V3 export use AES-128-CTR while the vault uses AES-256-GCM?</b></summary>
<br>
Mainstream Ethereum tools (MetaMask, Geth, Foundry <code>cast</code>) strictly require <code>"cipher": "aes-128-ctr"</code> under the legacy Web3 Secret Storage V3 specification and reject non-standard cipher strings. Ecclesia Vanity uses Argon2id + AES-256-GCM (~128-bit PQ symmetric security) for primary SQLite vaults and <code>.evault.json</code> backups, while offering optional Web3 Keystore V3 exports strictly for interoperability.
</details>

<details>
<summary><b>Why do Windows SmartScreen or macOS Gatekeeper show a warning on beta releases?</b></summary>
<br>
Pre-release <code>0.1.0-beta.x</code> binaries are currently unsigned. Always verify the SHA-256 digest against <code>SHA256SUMS.txt</code> from the release page, or build reproducibly from source using <code>cargo build --release --locked</code>.
</details>

---

<a id="build"></a>

## 🏗️ Architecture and building from source

End users do not need a Rust toolchain. Contributors or auditors compiling locally require Rust `1.100+` (edition 2024; pinned in `rust-toolchain.toml` to `1.100.1`), with no vendor OpenCL SDK required:

```bash
# Build standalone optimized release binaries (`target/release/ecclesia-vanity` and `target/release/ecclesia-vanity-cli`)
cargo build --release --locked -p ecclesia-vanity-cli -p ecclesia-vanity-app

# Optional: build a strictly air-gapped zero-network desktop binary (compiles out updater, HTTP, and TLS)
cargo build --release --locked -p ecclesia-vanity-app --no-default-features

# Run the full offline verification, Native Shell manifest check, and repository hygiene audit
cargo xtask verify
cargo xtask nsh-check
cargo xtask audit
```

<details>
<summary><b>📂 Workspace layout &amp; release versioning convention</b></summary>

<br>

```text
EcclesiaVanity/
├── app/                # Native Shell manifest (`nsh.json`) and design tokens (`themes/`)
├── crates/
│   ├── core/           # Pure Rust cryptography (BIP-39, NFKD, PBKDF2, BIP-44, secp256k1, Keccak-256, EIP-1014 CREATE2, HKDF-SHA512) and CPU engine
│   ├── gpu/            # Zero-SDK dynamic OpenCL 1.2+ loader, kernels, multi-GPU scheduler, VRAM zeroization, thermal throttle, and CPU verification
│   ├── store/          # Bundled SQLite3 WAL vault with PRAGMA secure_delete, Argon2id + AES-256-GCM encryption, `.evault.json`, Web3 V3, CSV/JSON export
│   ├── cli/            # Standalone headless CLI (`ecclesia-vanity-cli`) with live progress bar, ANSI styling, and JSONL output
│   ├── app/            # Cross-platform Native Shell desktop & mobile UI (`ecclesia-vanity`) and OS process/clipboard hardening
│   └── xtask/          # Zero-dependency workspace automation (`cargo xtask verify|audit|build-release|build-installer`)
├── docs/               # Hero banners, release screenshots, security guide, post-quantum analysis, and derivation path comparison
├── platforms/          # Platform integration notes and Windows Inno Setup 6 packaging scripts
├── tests/              # Integration and verification suite documentation
├── vendor/             # Vendoring policy (zero vendored forks required)
├── SECURITY.md         # Vulnerability disclosure policy, security controls inventory, and threat-model boundaries
└── THIRD_PARTY_NOTICES.md
```

Ecclesia Vanity follows [Semantic Versioning 2.0.0 (SemVer)](https://semver.org/) paired with an International Organization for Standardization 8601 (ISO-8601) coordinated universal time (UTC) release date (`YYYY-MM-DD`):

- **Git Tag:** `v0.1.0-beta.1`
- **GitHub Release Title:** `Ecclesia Vanity v0.1.0-beta.1 (YYYY-MM-DD)`
- **Asset Filenames:** `EcclesiaVanity-v0.1.0-beta.1-YYYY-MM-DD-<platform>.<ext>` + `SHA256SUMS.txt`
- **In-App Settings & CLI `--version`:** `v0.1.0-beta.1 (YYYY-MM-DD)`

</details>

---

<a id="license"></a>

## 📜 Credits and license

Built in Rust with [Native Shell (`nsh`)](https://nsh.dev), with Settings architecture and Quiet Light / Quiet Dark theme inspiration from [Quiet (`quiet.md`)](https://quiet.md) and CLI walkthrough inspiration from [Planxnx/ethereum-wallet-generator](https://github.com/Planxnx/ethereum-wallet-generator).

Licensed under the **MIT License**. See [LICENSE](LICENSE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
