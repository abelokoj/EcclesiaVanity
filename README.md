# Ecclesia Vanity

Generating custom Ethereum vanity addresses and deterministic contract deployment addresses requires high-throughput elliptic-curve and cryptographic hash computation alongside disciplined key management. Existing vanity tools frequently trade away at least one of three properties, namely cryptographic entropy hygiene (exemplified by the 2022 Profanity 32-bit pseudorandom seed flaw that enabled over \$160M in wallet drains, documented in the [1inch disclosure](https://blog.1inch.io/a-vulnerability-disclosed-in-profanity-an-ethereum-vanity-address-tool/)), build portability (requiring vendor-specific compile-time graphics software development kits (SDKs)), or workstation privacy (writing plaintext keys to disk, exposing secrets to clipboard histories, or omitting independent offline verification). **Ecclesia Vanity** addresses these limitations within a single offline Rust workspace built around a [Native Shell (`nsh`)](https://nsh.dev) cross-platform desktop user interface (UI) workbench and standalone command-line interface (CLI). An important feature of this architecture is that it combines three cryptographic generation modes, zero-SDK dynamic Open Computing Language (OpenCL) graphics processing unit (GPU) acceleration, Argon2id and Advanced Encryption Standard with 256-bit keys in Galois/Counter Mode (AES-256-GCM) encrypted SQLite storage, and built-in offline wallet verification without making any network calls.

## What Is an Ethereum Vanity Address?

An Ethereum vanity address is a standard 20-byte hexadecimal address (`0x` followed by 40 hexadecimal characters) in which a chosen prefix, suffix, substring, or regular expression (regex) pattern appears at specific positions (for example, `0x0000a774F2750b297f5CA6BA284B7bD341196E12`, `0xdead...cafe`, or a mixed-case Ethereum Improvement Proposal 55 (EIP-55) checksummed prefix such as `0xDeadBeef...`). Because Ethereum addresses are derived from one-way cryptographic hashing (Keccak-256), finding a specific pattern requires testing candidate keys or deployment salts until an output matches the requested filter. Every additional fixed hexadecimal character multiplies expected search work by 16 (and case-sensitive EIP-55 matching further multiplies difficulty by 2 per alphabetic hexadecimal character).

## Interface Overview

All interface captures below were generated on Windows against an isolated, throwaway demonstration database with screen-capture protection temporarily disabled for documentation purposes. Secrets remain masked by default, and the offline verification view uses the public standard Bitcoin Improvement Proposal 39 (BIP-39) test phrase.

| Main Workbench (Graphite Dark, Design D) | Main Workbench (Quiet Light, Design D) |
| :---: | :---: |
| ![Main desktop workbench in Graphite Dark theme with Design D Slim-Caption titlebar and SQLite vault cards](docs/screenshots/01-workbench-graphite-dark.png) | ![Main desktop workbench in Quiet Light theme patterned after Quiet with vault cards](docs/screenshots/02-workbench-quiet-light.png) |
| *Graphite Dark theme with Design D slim-caption chrome, live telemetry strip, left index rail, and four-part split-copy controls.* | *Quiet Light theme patterned after [Quiet (`quiet.md`)](https://quiet.md) with high-contrast card surfaces and masked vault secrets.* |

| Full-Height Split Chrome (Parchment Light, Design B) | Active Live Search Animation (Radar Sweep) |
| :---: | :---: |
| ![Parchment Light theme using Design B Full-Height Split titlebar chrome](docs/screenshots/03-workbench-parchment-split.png) | ![Active GPU vanity search showing Radar Sweep 2D canvas animation and live throughput telemetry](docs/screenshots/04-live-search-animation.png) |
| *Design B full-height split layout in Parchment Light, bringing sidebar and workspace tabs to the top window edge.* | *Live GPU search displaying the Radar Sweep canvas animation with Before, Current, and After scan colors.* |

| Standalone Settings Window (Layout and Theme) | App Icons and Display Scaling (Quiet Dark) |
| :---: | :---: |
| ![Popped-out standalone Settings window showing four header layouts and eight themes](docs/screenshots/05-settings-layout-theme.png) | ![Quiet Dark Settings window showing eight selectable app icons and independent UI and font scaling controls](docs/screenshots/05b-settings-scale-font-quiet-dark.png) |
| *Quiet-patterned two-pane standalone Settings window supporting live docking and undocking, four titlebar styles, and eight themes.* | *Eight live-switchable application icons (updating windows, Start Menu, and pinned taskbar icons) paired with independent UI and font scale inputs (70 to 200 percent).* |

| Settings: Search Animations and Scan Colors | Settings: Privacy, Clipboard, and Encrypted Vault |
| :---: | :---: |
| ![Settings Animations page showing four selectable live search animations and color controls](docs/screenshots/06-settings-animations.png) | ![Settings Privacy page showing screen-capture shield, clipboard auto-clear, sectioned copy, and AES-256-GCM vault encryption](docs/screenshots/07-settings-privacy-vault.png) |
| *Four selectable two-dimensional canvas animations (Page Scanner, Radar Sweep, Orbital Prism, and Hex Tumbler) with customizable scan-zone colors.* | *Screen-capture Privacy Shield, window-unfocus auto-masking, configurable clipboard timer, sectioned copy defaults, and Argon2id with AES-256-GCM vault encryption.* |

| Settings: Compute Hardware and Thermal Duty | Offline Wallet Inspector and Verifier |
| :---: | :---: |
| ![Settings Hardware page showing OpenCL GPU selection and laptop thermal duty controls](docs/screenshots/07b-settings-hardware.png) | ![Offline Wallet Inspector verifying the public BIP-39 test phrase across five sequential accounts](docs/screenshots/08-offline-inspector.png) |
| *Dynamic OpenCL GPU discovery, single-device or multi-GPU targeting, and laptop cooling duty limits (100, 75, and 50 percent).* | *Air-gapped Offline Wallet Inspector validating BIP-39 checksums, derivation path presets, and five sequential accounts with zero disk writes.* |

| CREATE2 Deterministic Salt Mode | Responsive Narrow Window (860 by 640, Design B) |
| :---: | :---: |
| ![CREATE2 Salt mode sidebar for EIP-1014 deterministic contract address grinding alongside vault results](docs/screenshots/09-create2-salt-mode.png) | ![Shrunk 860 by 640 window in Design B demonstrating clean toolbar wrapping and collision-free caption controls](docs/screenshots/10-compact-narrow-responsive.png) |
| *Ethereum Improvement Proposal 1014 (EIP-1014) CREATE2 salt mode for deterministic smart contracts and post-quantum-upgradable smart accounts.* | *Narrow window layout in Design B confirming automatic tab relocation, compact icon utilities, clean toolbar wrapping, and full two-centimeter drag clearance.* |

## Download and Installation

Neither the desktop workbench (`ecclesia-vanity`) nor the standalone CLI binary (`ecclesia-vanity-cli`) requires Rust, Cargo, or a vendor GPU SDK to run. Each release distributes self-contained native executables for Windows, macOS, and Linux through [GitHub Releases](https://github.com/EccleSoftLabs/EcclesiaVanity/releases). When placed on any supported system, both binaries detect installed NVIDIA, AMD, and Intel GPUs automatically by loading the host OpenCL installable client driver (ICD) at runtime, falling back to multi-core central processing unit (CPU) execution if no OpenCL device is available.

### Prebuilt Downloads (No Rust or Cargo Required)

| Platform | Download Asset | Contents and Installation |
| :--- | :--- | :--- |
| **Windows (`x64`)** | `EcclesiaVanity-v<ver>-<date>-win-x64.exe` | Installer bundling `ecclesia-vanity.exe` and `ecclesia-vanity-cli.exe` with an optional task to add `ecclesia-vanity-cli` directly to user `PATH`. |
| **Windows Portable (`x64`)** | `EcclesiaVanity-v<ver>-<date>-win-x64-portable.zip` | Extract anywhere and run `ecclesia-vanity.exe` or `ecclesia-vanity-cli.exe` directly. |
| **macOS (`arm64` and `x64`)** | `EcclesiaVanity-v<ver>-<date>-macos-<arch>.tar.gz` | Extract and run `./ecclesia-vanity` or place `ecclesia-vanity-cli` on `PATH` (for example, `/usr/local/bin`). |
| **Linux (`x64`)** | `EcclesiaVanity-v<ver>-<date>-linux-x64.tar.gz` | Extract and run `./ecclesia-vanity` or place `ecclesia-vanity-cli` anywhere on a desktop or headless GPU server (the CLI requires no graphical user interface (GUI) libraries). |

> **Beta Binaries Notice:** Pre-release `0.1.0-beta.x` installers and portable archives are currently unsigned. Verify downloaded assets against `SHA256SUMS.txt` before execution, or compile from source below.

### Running Downloaded Binaries by Operating System

#### Windows (`x64`)

1. Download either the installer (`EcclesiaVanity-v<ver>-<date>-win-x64.exe`) or the portable archive (`EcclesiaVanity-v<ver>-<date>-win-x64-portable.zip`) together with `SHA256SUMS.txt` from [GitHub Releases](https://github.com/EccleSoftLabs/EcclesiaVanity/releases).
2. Verify the Secure Hash Algorithm 256 (SHA-256) digest in PowerShell (`Get-FileHash .\EcclesiaVanity-*.exe -Algorithm SHA256` or `Get-FileHash .\EcclesiaVanity-*-portable.zip -Algorithm SHA256`) against `SHA256SUMS.txt`.
3. For the installer, run the `.exe` and check **Add `ecclesia-vanity-cli` CLI to user PATH** so `ecclesia-vanity-cli` is available in any new terminal, then launch **Ecclesia Vanity** from the Start Menu.
4. For the portable archive, extract it to any folder and launch either binary directly without installation:

```powershell
# Extract the portable archive
Expand-Archive -Path .\EcclesiaVanity-v0.1.0-beta.1-YYYY-MM-DD-win-x64-portable.zip -DestinationPath .\EcclesiaVanity
Set-Location .\EcclesiaVanity

# Launch the desktop workbench
.\ecclesia-vanity.exe

# Or run the standalone CLI directly (detects installed NVIDIA, AMD, or Intel OpenCL GPUs automatically)
.\ecclesia-vanity-cli.exe --gpu-list
```

#### macOS (`arm64` Apple Silicon and `x64` Intel)

1. Download `EcclesiaVanity-v<ver>-<date>-macos-arm64.tar.gz` (Apple Silicon) or `EcclesiaVanity-v<ver>-<date>-macos-x64.tar.gz` (Intel) together with `SHA256SUMS.txt`.
2. Verify the archive digest, extract both standalone executables, and run them directly (or install `ecclesia-vanity-cli` onto `PATH`):

```bash
# Verify SHA-256 checksum
shasum -a 256 -c SHA256SUMS.txt --ignore-missing

# Extract and mark both binaries executable
tar -xzf EcclesiaVanity-v0.1.0-beta.1-YYYY-MM-DD-macos-arm64.tar.gz
chmod +x ./ecclesia-vanity ./ecclesia-vanity-cli

# Clear the macOS quarantine attribute for unsigned beta binaries if Gatekeeper blocks execution
xattr -dr com.apple.quarantine ./ecclesia-vanity ./ecclesia-vanity-cli

# Launch the desktop workbench
./ecclesia-vanity

# Run the standalone CLI directly (or install it onto PATH for system-wide invocation)
./ecclesia-vanity-cli --gpu-list
sudo install -m 755 ./ecclesia-vanity-cli /usr/local/bin/ecclesia-vanity-cli
```

#### Linux (`x64`)

1. Download `EcclesiaVanity-v<ver>-<date>-linux-x64.tar.gz` together with `SHA256SUMS.txt`.
2. Verify the archive digest, extract the binaries, and launch either executable. The desktop workbench (`ecclesia-vanity`) uses the host GIMP Toolkit (GTK) 4 runtime, whereas `ecclesia-vanity-cli` links no GUI libraries and runs directly on headless GPU servers:

```bash
# Verify SHA-256 checksum
sha256sum -c SHA256SUMS.txt --ignore-missing

# Extract and mark both binaries executable
tar -xzf EcclesiaVanity-v0.1.0-beta.1-YYYY-MM-DD-linux-x64.tar.gz
chmod +x ./ecclesia-vanity ./ecclesia-vanity-cli

# Launch the desktop workbench (desktop systems with GTK 4 installed)
./ecclesia-vanity

# Run the standalone CLI directly (desktop or headless GPU server)
./ecclesia-vanity-cli --gpu-list

# Optional: install the CLI onto user PATH so `ecclesia-vanity-cli` works from any directory
install -Dm755 ./ecclesia-vanity-cli "$HOME/.local/bin/ecclesia-vanity-cli"
```

Platform-specific driver notes and runtime expectations are documented further in [platforms/README.md](platforms/README.md).

### Building from Source (Optional, for Contributors and Audits)

End users do not need a Rust toolchain. Contributors or security auditors who prefer reproducible local compilation require Rust `1.100+` (edition 2024; pinned in `rust-toolchain.toml` to `1.100.1`), with no OpenCL SDK needed:

```bash
# Build standalone optimized release binaries (`target/release/ecclesia-vanity` and `target/release/ecclesia-vanity-cli`)
cargo build --release --locked -p ecclesia-vanity-cli -p ecclesia-vanity-app

# Run the full offline verification, Native Shell manifest check, and repository hygiene audit
cargo xtask verify
cargo xtask nsh-check
cargo xtask audit
```

## Generation Modes

Ecclesia Vanity provides three cryptographic generation modes in both the desktop workbench and `ecclesia-vanity-cli`:

| Mode Flag | Output Type | Compute Path | Best Use Case |
| :--- | :--- | :--- | :--- |
| **`--mode mnemonic`** *(default)* | 12-word (128-bit) or 24-word (256-bit) BIP-39 recovery phrase, optional passphrase(s), and derivation path (`m/44'/60'/0'/0/0`) | Multi-core CPU or OpenCL GPU (`--gpu`) | Everyday wallets and hardware-wallet recovery (24-word seeds provide approximately 128-bit post-quantum (PQ) entropy against Grover search). |
| **`--mode privkey`** | Direct 256-bit `secp256k1` private key (no mnemonic phrase) | Multi-core CPU or OpenCL GPU (`--gpu`) | Maximum vanity throughput (hundreds of millions of keys per second on a single GPU) when importing a raw private key or Web3 Keystore V3 file. |
| **`--mode create2`** | 32-byte EIP-1014 `CREATE2` deployment salt for a given `--deployer` and `--init-code-hash` | Stack-allocated multi-core CPU Keccak-256 engine | Deterministic smart-contract addresses and PQ-upgradable smart accounts (Ethereum Request for Comments 4337 (ERC-4337) or Ethereum Improvement Proposal 7702 (EIP-7702)) with no bound elliptic-curve key. |

Key security guarantees across modes:

- **Mode 1 (`mnemonic`):** Implements full Unicode normalization form compatibility decomposition (NFKD) passphrase handling, single or multi-passphrase rotation (`--passphrase`, `EV_PASSPHRASE`, or `--passphrase-file`), and configurable Bitcoin Improvement Proposal 32 (BIP-32) and Bitcoin Improvement Proposal 44 (BIP-44) hierarchical deterministic (HD) derivation paths.
- **Mode 2 (`privkey`):** Every GPU work-item and CPU worker thread draws an independent 256-bit base scalar directly from the host operating system (OS) cryptographically secure pseudorandom number generator (CSPRNG), optionally mixed with user-supplied entropy via hash-based message authentication code (HMAC) extract-and-expand key derivation with Secure Hash Algorithm 512 (HKDF-SHA512) and re-seeded every $2^{20}$ steps per lane. This design avoids the 32-bit seed-space collapse exploited in Profanity.
- **Mode 3 (`create2`):** Computes $\operatorname{keccak256}(\texttt{0xff} \parallel \text{deployer} \parallel \text{salt} \parallel \text{init\_code\_hash})[12..32]$ directly. Because no elliptic-curve public key is bound to the address, upgradable smart accounts can later migrate to National Institute of Standards and Technology (NIST) Federal Information Processing Standards (FIPS) [FIPS 204 Module-Lattice-Based Digital Signature Algorithm (ML-DSA)](https://csrc.nist.gov/pubs/fips/204/final) or [FIPS 205 Stateless Hash-Based Digital Signature Algorithm (SLH-DSA)](https://csrc.nist.gov/pubs/fips/205/final) signatures while keeping the exact vanity address.

## Command-Line Usage Reference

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
  --restore-backup <FILE>      Restore an Argon2id + AES-256-GCM .evault.json backup into --db and exit
  --backup-password-env <VAR>  Env var holding backup password for --restore-backup [default: EV_BACKUP_PASSWORD]
  --export-csv <FILE>          Export wallets from --db to CSV (standalone with -n 0, or after generation)
  --export-json <FILE>         Export wallets from --db to JSON (standalone with -n 0, or after generation)
  --reset-vault                Permanently delete saved wallets, clear vault encryption, scrub SQLite pages, and exit
  --no-print-secrets           Print only EIP-55 addresses to stdout (hide mnemonics, private keys, and passphrases)
  --json                       Emit verified matches and the final summary as newline-delimited JSON
  -h, --help                   Show command-line help summary
  -V, --version                Print version and ISO-8601 release date
```

### Secret-Safe Environment Variables

Passing passphrases, passwords, or extra entropy via environment variables or files keeps sensitive strings out of shell history and process listings:

| Environment Variable | Purpose |
| :--- | :--- |
| `EV_PASSPHRASE` | Supplies one or more comma-separated BIP-39 passphrases in `--mode mnemonic` without passing `--passphrase` on the command line. |
| `EV_EXTRA_ENTROPY` | Supplies extra user entropy mixed with the host OS CSPRNG via HKDF-SHA512. |
| `EV_VAULT_PASSWORD` | Unlocks an Argon2id and AES-256-GCM encrypted SQLite vault (override variable name via `--vault-password-env`). |
| `EV_BACKUP_PASSWORD` | Decrypts an `.evault.json` backup during `--restore-backup` (override variable name via `--backup-password-env`). |

On Windows PowerShell, assign variables before running the command and clear them immediately afterward (for example, `$env:EV_PASSPHRASE="alpha,beta"; .\ecclesia-vanity-cli.exe ...; Remove-Item Env:EV_PASSPHRASE`).

## Benchmarks

All throughput figures below were measured directly with the compiled release binary (`ecclesia-vanity-cli`) on an unthrottled Windows workstation equipped with an **AMD Ryzen 7 6800H** (16 logical threads) and an **NVIDIA GeForce RTX 3070 Laptop GPU** (40 compute units, 8 GiB video random access memory (VRAM), OpenCL 3.0 CUDA driver). Every GPU match emitted during live search is independently re-derived and verified on the CPU through `ecclesia-vanity-core` before output or storage.

| Generation Mode | CPU (16 Threads) | OpenCL GPU (RTX 3070 Laptop) | Observed Speedup |
| :--- | :---: | :---: | :---: |
| **Mode 1: BIP-39 Mnemonic (12-word)** | 2,680 w/s | ~160,000 w/s | ~60x |
| **Mode 1: BIP-39 Mnemonic (24-word + 3 passphrases)** | 2,391 w/s | 133,603 to 146,471 w/s | ~56x to 61x |
| **Mode 2: Direct Private Key (`secp256k1`)** | 692,016 to 780,044 w/s | 348,665,073 to 373,439,490 w/s | ~450x to 540x |
| **Mode 3: EIP-1014 `CREATE2` Salt (Keccak-256)** | 11,894,643 salts/s | Uses multi-core CPU engine automatically | Native CPU engine |

> **Benchmarking Note:** When measuring pure hardware throughput with `--dry-run --duration <seconds>`, pass a high-difficulty prefix (such as `--prefix 0x00000000`) so CPU runs do not spend time formatting millions of stdout lines. On laptops, sustained full-load runs can trigger GPU thermal throttling; use `--gpu-duty 75` (Cool) or `--gpu-duty 50` (Quiet) for quiet long-running sessions.

### Reproducible Benchmark Commands and Sample Output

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

## Command-Line Examples

All keys and phrases printed in the sample outputs below were generated during ephemeral throwaway runs for documentation purposes only and must never be funded.

### 1. Inspect Detected OpenCL GPUs

```console
$ ecclesia-vanity-cli --gpu-list
[0] NVIDIA GeForce RTX 3070 Laptop GPU (40 CUs, 8191 MiB, OpenCL 3.0 CUDA)
[1] gfx1035 (6 CUs, 6345 MiB, OpenCL 2.0 AMD-APP (3628.0))
```

### 2. Basic 12-Word BIP-39 Vanity Search (Memory-Only)

Generate two verified 12-word wallets starting with `0x00` without writing anything to disk:

```console
$ ecclesia-vanity-cli --mode mnemonic --prefix 0x00 -n 2 --memory-only
Engine: CPU (16 threads)
Difficulty: ~256 attempts/match
MATCH | 0x0066e5a06F3bbcC9487e1fbbBe5E34Fb7A4051E0 | pass=- | path=m/44'/60'/0'/0/0 | seed=relax screen typical talk rigid minimum odor announce able embody always sample
MATCH | 0x000EC3Dd3B03245E4Fe2CcCcaAccaCCE7d3aff56 | pass=- | path=m/44'/60'/0'/0/0 | seed=access barely hotel analyst enter million essay tired kiwi vocal rocket thrive
Done: checked 87 wallets, matched 2 in 0.04s (2074.94 w/s)
```

### 3. High-Throughput Direct Private Key Search on GPU

Search direct `secp256k1` keys on the primary GPU, target a specific GPU index, combine all installed GPUs, or cap thermal duty for laptop cooling:

```console
# Primary GPU at 75% thermal duty, finding 5 addresses starting with 0x000000
$ ecclesia-vanity-cli --mode privkey --prefix 0x000000 -n 5 --gpu --gpu-duty 75 --memory-only

# Target GPU device index 0 explicitly, or combine every detected GPU simultaneously
$ ecclesia-vanity-cli --mode privkey --prefix 0xdead --suffix beef -n 3 --gpu-device 0 --memory-only
$ ecclesia-vanity-cli --mode privkey --prefix 0x000000 -n 2 --all-gpus --memory-only
```

Sample CPU output (`--mode privkey --prefix 0x0000 -n 2 --memory-only`):

```console
Engine: CPU (16 threads)
Difficulty: ~65536 attempts/match
MATCH | 0x00003A3dA2BeCa1934F617d310CDea37fFd43FF3 | privkey=a5a867702084c2a86cdc57436c2a557d3c94fe4a74ea661127cae4bdc8bd2b2b
MATCH | 0x00008a76CaCbff37aABA6F9C0ba7bE2EEaA44418 | privkey=d3562ac82686e05028394040fcab4fc206d98ca1873b392c89fc438548c12414
Done: checked 131169 wallets, matched 2 in 0.16s (796451.31 w/s)
```

### 4. 24-Word BIP-39 Seed Phrase with Passphrases, Custom HD Path, and Extra Entropy

Rotate across multiple BIP-39 passphrases (from `EV_PASSPHRASE` or a plain-text Unicode Transformation Format 8-bit (UTF-8) passphrase file), mix dice-roll user entropy via HKDF-SHA512, and optionally select an alternate HD derivation path (such as Ledger Live Account 2 `m/44'/60'/1'/0/0` or all-hardened `m/44'/60'/0'/0'/0'`):

```console
$ EV_PASSPHRASE="alpha,beta,gamma" EV_EXTRA_ENTROPY="dice-415263-621435" \
  ecclesia-vanity-cli --mode mnemonic --bits 256 --prefix 0x0000 -n 10 --gpu --memory-only
Engine: OpenCL GPU ([0] NVIDIA GeForce RTX 3070 Laptop GPU (40 CUs, 8191 MiB, OpenCL 3.0 CUDA))
Difficulty: ~65536 attempts/match
MATCH | 0x00009057E0ef09027DAd896e722aeb39441DcF81 | pass=gamma | path=m/44'/60'/0'/0/0 | seed=debris weapon mercy dilemma bean portion glimpse mesh saddle solution oyster lyrics emerge mind hockey sail loan caught cradle rural nurse napkin dry trophy
MATCH | 0x0000a774F2750b297f5CA6BA284B7bD341196E12 | pass=beta | path=m/44'/60'/0'/0/0 | seed=relax three need push attack champion gallery provide social civil away garlic trouble begin dignity predict buzz term weapon wage scene power whip quote
... (8 additional matches omitted) ...
Done: checked 962560 wallets, matched 10 in 6.57s (146471.28 w/s)

# Load passphrases from a file (one per line) and use a custom HD derivation path
$ ecclesia-vanity-cli --mode mnemonic --bits 256 --passphrase-file passphrases.txt --hd-path "m/44'/60'/1'/0/0" --prefix 0x0000 -n 3 --gpu --memory-only
```

### 5. Multi-Pair Prefix and Suffix Rules, Contains, Strict Mode, and Case-Sensitive EIP-55

Combine comma-separated prefixes and suffixes, independent `--pair PREFIX:SUFFIX` clauses (GPU-accelerated up to 32 pairs), substring filters, and exact mixed-case EIP-55 checksum matching:

```bash
# Match addresses starting with 0xcccc AND ending with cccc, OR starting with 0xaaaa AND ending with aaaa
ecclesia-vanity-cli --mode privkey --pair 0xcccc:cccc --pair 0xaaaa:aaaa -n 3 --gpu --memory-only

# Require ALL substrings ("cafe" AND "babe") inside the address body
ecclesia-vanity-cli --mode privkey --prefix 0x00 --contains cafe,babe --strict -n 2 --gpu --memory-only

# Match exact EIP-55 uppercase/lowercase checksum letters ("0xDead" with capital D and lowercase ead)
ecclesia-vanity-cli --mode privkey --prefix 0xDead --case-sensitive-hex -n 2 --gpu --memory-only
```

### 6. Regular Expressions Across Three Dialects (RE2, PCRE, and Oniguruma)

Select linear-time Rust `regex` (RE2 deterministic finite automaton (DFA), resistant to regular expression denial of service (ReDoS)), Perl-compatible regular expressions (PCRE) with backreferences and lookarounds, or Oniguruma. Multiple `--regex` flags match any pattern by default, or all patterns when `--regex-all` is set:

```bash
# RE2 (default fast DFA): starts with 0x0000 and ends with cafe (anchored hex hints accelerate on GPU)
ecclesia-vanity-cli --mode privkey --regex '^0x0000.*cafe$' -n 2 --gpu --memory-only

# RE2 with --regex-eip55: exact mixed-case EIP-55 checksum prefix
ecclesia-vanity-cli --mode privkey --regex '^0xDeadBeef' --regex-eip55 -n 1 --gpu --memory-only

# PCRE (\1 backreference): matching four-character start and end bookends (pair with --prefix for GPU pre-filtering)
ecclesia-vanity-cli --mode privkey --prefix 0x00 --regex '^0x([0-9a-f]{4}).*\1$' --regex-engine pcre -n 2 --gpu --memory-only

# PCRE (negative lookahead): exactly three leading zeros (fourth hex character is not 0)
ecclesia-vanity-cli --mode privkey --prefix 0x000 --regex '^0x000(?!0)' --regex-engine pcre -n 2 --gpu --memory-only

# Oniguruma (character-class intersection and named backreferences)
ecclesia-vanity-cli --mode privkey --regex '^0x[a-f&&[^bd]]{6}' --regex-engine oniguruma -n 2 --memory-only
ecclesia-vanity-cli --mode privkey --regex '^0x(?<tag>[0-9a-f]{4}).*\k<tag>$' --regex-engine oniguruma -n 2 --memory-only
```

The complete regex dialect matrix and GPU pre-filter guidance appear in [docs/SECURITY_AND_DERIVATION_PATHS.md](docs/SECURITY_AND_DERIVATION_PATHS.md).

### 7. Mode 3: EIP-1014 `CREATE2` Deterministic Smart-Contract Salt Grinding

Grind 32-byte deployment salts for a factory address (`--deployer`) and bytecode hash (`--init-code-hash`) to obtain a vanity smart-contract or upgradable smart-account address:

```console
$ ecclesia-vanity-cli --mode create2 \
  --deployer 0x4e59b44847b379578588920ca78fbf26c0b4956c \
  --init-code-hash 0x0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
  --prefix 0x0000 -n 2 --memory-only
Engine: CPU (16 threads)
Difficulty: ~65536 attempts/match
MATCH | 0x00005E1f7ECcCfc1e408bf6aF5de4cc07F0558f9 | CREATE2 salt=0x6efe28596c47a907baa687f06ad4aedb924e3fa9e7d6d467ee1696763add7640 | deployer=create2:0x4e59b44847b379578588920cA78FbF26c0B4956C
MATCH | 0x0000a9407647128CaeEe9a44Fe5919782D8a064f | CREATE2 salt=0x5c25fdd5a06301dd971437876d8b51c0d4f22d564c789bf4044f908a3ad09e00 | deployer=create2:0x4e59b44847b379578588920cA78FbF26c0B4956C
Done: checked 107254 wallets, matched 2 in 0.02s (5753105.76 w/s)
```

### 8. Encrypted SQLite Vault, Backup Restore, Exports, Reset, and JSON Automation

Store verified matches into SQLite write-ahead logging (WAL) vaults, export comma-separated values (CSV) or JavaScript Object Notation (JSON) files, suppress secrets on terminal output, or emit structured JSON lines for scripts:

```console
# Suppress secrets on stdout while emitting machine-readable JSON lines
$ ecclesia-vanity-cli --mode privkey --prefix 0x000 -n 2 --memory-only --no-print-secrets --json
{"address":"0x000431585f00a444ec75eee1ab29f23cf26700f9","checksum_address":"0x000431585F00A444Ec75eeE1ab29F23cf26700f9","bits":0}
{"address":"0x0008725c236ba2efca4bf0f0a625a3285a778c63","checksum_address":"0x0008725C236bA2EfCA4BF0f0a625a3285a778C63","bits":0}
{"summary":true,"checked":13152,"matched":2,"elapsed_secs":0.022,"rate_per_sec":609820.56}
```

```bash
# Save verified matches into a named SQLite vault database (unlocking automatically via EV_VAULT_PASSWORD if encrypted)
EV_VAULT_PASSWORD="<master>" ecclesia-vanity-cli --db vanity_vault.db --mode mnemonic --bits 256 --prefix 0x0000 -n 5 --gpu

# Restore an Argon2id + AES-256-GCM `.evault.json` backup into `--db`
EV_VAULT_PASSWORD="<master>" EV_BACKUP_PASSWORD="<backup>" ecclesia-vanity-cli --db vanity_vault.db --restore-backup backup.evault.json

# Export all wallets from `--db` to CSV or JSON without running a search (`-n 0`)
EV_VAULT_PASSWORD="<master>" ecclesia-vanity-cli --db vanity_vault.db -n 0 --export-csv wallets.csv --export-json wallets.json

# Permanently reset an encrypted vault (deletes saved wallets, removes encryption metadata, and scrubs SQLite pages)
ecclesia-vanity-cli --db vanity_vault.db --reset-vault
```

## Security Controls and Desktop Workbench

### Encrypted Vault and Cross-Platform Hardening

At-rest storage (`ecclesia_vanity.db`) and encrypted backups (`*.evault.json`) use Argon2id (`64 MiB`, `t=3`, `p=4`) key derivation paired with AES-256-GCM authenticated encryption with associated data (AEAD), providing approximately 128-bit PQ symmetric security aligned with [National Security Agency (NSA) Commercial National Security Algorithm Suite 2.0 (CNSA 2.0)](https://media.defense.gov/2022/Sep/07/2003071834/-1/-1/0/CSA_CNSA_2.0_ALGORITHMS_.PDF). Until vault encryption is enabled, the desktop application defaults to **Memory-Only** mode, keeping verified matches strictly in random access memory (RAM) with zero disk writes. For interoperability with MetaMask, Geth, and Foundry `cast`, individual keys can also be exported in the standard [Ethereum Web3 Secret Storage V3](https://ethereum.org/developers/docs/data-structures-and-encoding/web3-secret-storage/) format (`keystore-*.json`).

Defense-in-depth protections extend across storage, memory, clipboard, and display boundaries:

- **Zero-SDK GPU memory hygiene:** The compute layer resolves host OpenCL drivers dynamically (`OpenCL.dll` loaded strictly through `LOAD_LIBRARY_SEARCH_SYSTEM32` on Windows, `libOpenCL.so.1` on Linux, and `OpenCL.framework/OpenCL` on macOS). On shutdown or interruption, the runner overwrites sensitive OpenCL VRAM buffers with zeros, and every candidate match is re-verified on the CPU before display or persistence.
- **Forensic SQLite hygiene:** Every database connection activates `PRAGMA secure_delete = ON` and executes `PRAGMA wal_checkpoint(TRUNCATE); VACUUM;` after single-wallet deletion, vault clearing, or encryption migration. Directories (`0o700`) and sensitive files (`0o600`) are pre-created with owner-only permissions on Unix platforms, and Windows files receive `FILE_ATTRIBUTE_NOT_CONTENT_INDEXED`.
- **Screen-capture Privacy Shield:** Enabled by default on Windows 10 and 11 via `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`, applied as best-effort `NSWindowSharingNone` on macOS (explicitly labeled **Shield Best-Effort** because `ScreenCaptureKit` can bypass it), and transparently marked **Shield N/A** on Linux where no universal compositor capture-exclusion mechanism exists.
- **Clipboard protection:** Copies on Windows attach Microsoft sensitive clipboard formats excluding Windows Clipboard History (`Win+V`) and Cloud Clipboard, while macOS tags pasteboard entries with `ConcealedType`, `TransientType`, and `AutoGeneratedType`. Sectioned out-of-order copying (`P1..PN`, three to six parts) and a configurable SHA-256 verified auto-clear timer (1 to 3600 seconds, default 30 seconds) further limit accidental leakage without overwriting unrelated later copies.
- **Memory and verification guards:** Best-effort process crash-dump suppression (`SetErrorMode` and `WerSetFlags` on Windows; `PR_SET_DUMPABLE=0` and `RLIMIT_CORE=0` on Linux and Android; `RLIMIT_CORE=0` and release `PT_DENY_ATTACH` on macOS and iOS) pairs with optional RAM-only **Extra User Entropy** (mixed via HKDF-SHA512), the built-in **Offline Wallet Inspector** with wallet-compatibility HD path presets, and global keyboard shortcuts (`Ctrl/Cmd+Enter`, `Ctrl/Cmd+L`, `Ctrl/Cmd+,`, `Ctrl/Cmd+=/- /0`, and `Esc`).

### Desktop Workbench and Customization

The desktop interface supports four live-switchable merged titlebar designs (Designs A, B, C, and Slim-Caption D, each reserving a fixed two-centimeter window-drag zone to the left of the native caption buttons), eight themes (four Dark and four Light, including **Quiet Dark** and **Quiet Light** patterned after [Quiet (`quiet.md`)](https://quiet.md)), and a Quiet-patterned Settings interface that opens in its own standalone OS window by default and docks or undocks on demand. Additional controls include eight selectable application icons (updating running windows, Start Menu shortcuts, and pinned taskbar icons live, with an optional theme auto-switch toggle set off by default), independent UI scale and font scale inputs (70 to 200 percent), a searchable OS system font selector for Ethereum address display with live EIP-55 confusable-glyph inspection, four selectable search animations with configurable Before, Current, and After scan colors, cursor-draggable sidebar resizing, responsive narrow-window compaction, and named **Saved Runs** for one-click reuse.

## Workspace Architecture

This repository separates cryptographic primitives, dynamic GPU execution, encrypted storage, command-line tooling, UI presentation, and build automation into six workspace crates so each layer can be audited and tested independently.

```text
EcclesiaVanity/
├── app/                # Native Shell manifest (`nsh.json`) and design tokens (`themes/`)
├── crates/
│   ├── core/           # Pure Rust cryptography (BIP-39, NFKD, PBKDF2, BIP-44, secp256k1, Keccak-256, EIP-1014 CREATE2, HKDF-SHA512) and CPU search engine
│   ├── gpu/            # Zero-SDK dynamic OpenCL 1.2+ loader, kernels, multi-GPU scheduler, VRAM zeroization, thermal duty throttle, and CPU verification
│   ├── store/          # Bundled SQLite3 WAL vault with PRAGMA secure_delete, Argon2id + AES-256-GCM encryption, `.evault.json`, Web3 V3, and CSV/JSON export
│   ├── cli/            # Headless command-line binary (`ecclesia-vanity-cli`)
│   ├── app/            # Cross-platform Native Shell desktop and mobile UI (`ecclesia-vanity`) and OS process/clipboard hardening
│   └── xtask/          # Zero-dependency workspace automation (`cargo xtask verify|audit|build-release|build-installer`)
├── docs/               # Security guide, post-quantum analysis, derivation path comparison, and release screenshots
├── platforms/          # Platform integration notes and Windows Inno Setup 6 packaging scripts
├── tests/              # Integration and verification suite documentation
├── vendor/             # Vendoring policy (zero vendored forks required)
├── SECURITY.md         # Vulnerability disclosure policy, security controls inventory, and threat-model boundaries
└── THIRD_PARTY_NOTICES.md
```

## Release and Versioning Convention

Ecclesia Vanity uses [Semantic Versioning 2.0.0 (SemVer)](https://semver.org/) paired with an International Organization for Standardization 8601 (ISO-8601) coordinated universal time (UTC) release date (`YYYY-MM-DD`) wherever builds are surfaced:

- **Git Tag:** `v0.1.0-beta.1` (pure SemVer 2.0.0, URL-safe).
- **GitHub Release Title:** `Ecclesia Vanity v0.1.0-beta.1 (YYYY-MM-DD)`.
- **Installer and Asset Filenames:** `EcclesiaVanity-v0.1.0-beta.1-YYYY-MM-DD-<platform>.<ext>` (accompanied by `SHA256SUMS.txt`).
- **In-App Settings and CLI `--version`:** `v0.1.0-beta.1 (YYYY-MM-DD)`.

## Security Documentation and Threat Boundaries

- **[SECURITY.md](SECURITY.md):** Vulnerability reporting process, security controls inventory (Argon2id and AES-256-GCM vault, HKDF-SHA512 entropy mixing, RAM and VRAM zeroization, OS crash-dump and clipboard hardening, Profanity immunity, and PQ posture), threat-model boundaries, and audit verification commands.
- **[docs/SECURITY_AND_DERIVATION_PATHS.md](docs/SECURITY_AND_DERIVATION_PATHS.md):** Detailed PQ threat analysis (Grover and Shor algorithms, the rationale for using AES-256-GCM in Ecclesia Vanity while retaining `aes-128-ctr` for legacy Web3 Keystore V3 interoperability, and `CREATE2` smart-account migration paths), Profanity 32-bit pseudorandom number generator (PRNG) immunity proof, BIP-32 and BIP-44 derivation path comparison table, cross-platform OS hardening matrix, and offline Foundry `cast` verification commands.

Production keys should be generated and stored on a trusted offline workstation. For long-horizon custody, prefer 24-word seed phrases (or `CREATE2` smart accounts), enable Argon2id and AES-256-GCM vault encryption (or operate in **Memory-Only** mode), and cross-verify high-value addresses offline before funding.

## License

MIT License. See [LICENSE](LICENSE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
