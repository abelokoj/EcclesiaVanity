//! Headless command-line interface for Ecclesia Vanity.

mod term;

use std::{
    env, fs,
    io::{self, IsTerminal, Write},
    path::PathBuf,
    process::ExitCode,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

use clap::{Parser, ValueEnum};
use ecclesia_vanity_core::{
    CompiledFilter, ContainsMode, CpuSearchConfig, DerivationPath, EntropyBits, GenerationMode,
    PrefixSuffixRule, RegexEngine, RunMode, SearchStats, VanitySpec, Wallet, parse_hex_20,
    parse_hex_32, run_cpu_search,
};
use ecclesia_vanity_gpu::{
    DeviceSelection, GpuSearchConfig, list_devices, resolve_device_indices, run_gpu_search,
};
use ecclesia_vanity_store::{VaultCipher, VaultStore, collect_passphrases};
use term::{
    BannerInfo, ColorMode, ProgressSnapshot, TermStyle, describe_filter, describe_mode,
    describe_storage,
};
use zeroize::Zeroizing;

/// Generation mode selector for the CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum CliMode {
    /// Mode 1: BIP-39 mnemonic + optional passphrases + BIP-44 HD path.
    Mnemonic,
    /// Mode 2: Direct 256-bit secp256k1 private key without BIP-39 mnemonic.
    Privkey,
    /// Mode 3: EIP-1014 CREATE2 smart-contract / PQ-upgradable smart-account salt grinding.
    Create2,
}

/// Regex engine dialect selector for the CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum CliRegexEngine {
    /// Rust `regex` linear-time RE2 finite automaton (fastest).
    Re2,
    /// `fancy-regex` PCRE/JS backtracking engine supporting `\1` backreferences and lookarounds.
    Pcre,
    /// `fancy-regex` Oniguruma syntax mode.
    Oniguruma,
}

impl From<CliRegexEngine> for RegexEngine {
    fn from(value: CliRegexEngine) -> Self {
        match value {
            CliRegexEngine::Re2 => Self::RustDfa,
            CliRegexEngine::Pcre => Self::PcreBackref,
            CliRegexEngine::Oniguruma => Self::Oniguruma,
        }
    }
}

/// Command-line arguments for `ecclesia-vanity-cli`.
#[derive(Debug, Parser)]
#[command(
    name = "ecclesia-vanity-cli",
    version = ecclesia_vanity_core::FULL_VERSION,
    about = "High-throughput Ethereum vanity wallet & CREATE2 salt generator with BIP-39 passphrases and OpenCL GPU acceleration"
)]
struct CliArgs {
    /// Wallet generation mode (`mnemonic`, `privkey`, or `create2`).
    #[arg(long, value_enum, default_value_t = CliMode::Mnemonic)]
    mode: CliMode,

    /// BIP-39 entropy bit width (`128` for 12 words, `256` for 24 words).
    #[arg(long, default_value_t = 128)]
    bits: u16,

    /// Optional BIP-39 passphrase(s); repeatable or comma-separated.
    #[arg(long = "passphrase")]
    passphrases: Vec<String>,

    /// Path to a UTF-8 file containing one BIP-39 passphrase per line.
    #[arg(long)]
    passphrase_file: Option<PathBuf>,

    /// BIP-32/BIP-44 HD derivation path (used in `mnemonic` mode).
    #[arg(long, default_value = "m/44'/60'/0'/0/0")]
    hd_path: String,

    /// Deployer/factory address (`0x` + 40 hex chars, required in `--mode create2`).
    #[arg(long, default_value = "")]
    deployer: String,

    /// Contract `keccak256(init_code)` (`0x` + 64 hex chars, required in `--mode create2`).
    #[arg(long, default_value = "")]
    init_code_hash: String,

    /// Optional extra user entropy (dice rolls, hex, or passphrase) mixed with OS CSPRNG via HKDF-SHA512.
    /// Prefer `--extra-entropy-file` or the `EV_EXTRA_ENTROPY` environment variable to keep secrets out of shell history.
    #[arg(long)]
    extra_entropy: Option<String>,

    /// Path to a file containing extra user entropy bytes mixed with OS CSPRNG via HKDF-SHA512.
    #[arg(long)]
    extra_entropy_file: Option<PathBuf>,

    /// Environment variable holding the master password to unlock an encrypted SQLite vault (default: `EV_VAULT_PASSWORD`).
    #[arg(long, default_value = "EV_VAULT_PASSWORD")]
    vault_password_env: String,

    /// Restore an Argon2id + AES-256-GCM `.evault.json` backup file into `--db` and exit.
    #[arg(long)]
    restore_backup: Option<PathBuf>,

    /// Environment variable holding the backup password for `--restore-backup` (default: `EV_BACKUP_PASSWORD`).
    #[arg(long, default_value = "EV_BACKUP_PASSWORD")]
    backup_password_env: String,

    /// Suppress printing mnemonics, private keys, and passphrases to stdout (prints only EIP-55 addresses).
    #[arg(long)]
    no_print_secrets: bool,

    /// Required hexadecimal address prefix(es), comma-separated (leading `0x` optional).
    #[arg(long, default_value = "")]
    prefix: String,

    /// Required hexadecimal address suffix(es), comma-separated.
    #[arg(long, default_value = "")]
    suffix: String,

    /// Additional independent `PREFIX:SUFFIX` rule pairs (repeatable; each side may be comma-separated).
    #[arg(long = "pair")]
    pairs: Vec<String>,

    /// Hexadecimal substring(s) that must appear in the address; repeatable or comma-separated.
    #[arg(long)]
    contains: Vec<String>,

    /// Require every `--contains` substring instead of matching any single one.
    #[arg(long)]
    strict: bool,

    /// Regular expression pattern(s) matched against the Ethereum address (repeatable).
    #[arg(long)]
    regex: Vec<String>,

    /// Require every `--regex` pattern to match (AND) instead of any single pattern (OR).
    #[arg(long)]
    regex_all: bool,

    /// Regular expression engine dialect (`re2`, `pcre`, or `oniguruma`).
    #[arg(long, value_enum, default_value_t = CliRegexEngine::Re2)]
    regex_engine: CliRegexEngine,

    /// Evaluate prefix, suffix, and contains rules case-sensitively against EIP-55 checksum casing.
    #[arg(long)]
    case_sensitive_hex: bool,

    /// Evaluate regex patterns case-sensitively against the EIP-55 checksummed address.
    #[arg(long)]
    regex_eip55: bool,

    /// Stop after finding N verified wallets (`0` = unlimited until duration or stop).
    #[arg(short = 'n', long, default_value_t = 1)]
    limit: u64,

    /// Optional maximum run time in seconds (useful for dry-run benchmarks).
    #[arg(long)]
    duration: Option<u64>,

    /// Enable OpenCL GPU acceleration.
    #[arg(long)]
    gpu: bool,

    /// OpenCL GPU device index(es) to use (repeatable; implies `--gpu`).
    #[arg(long = "gpu-device")]
    gpu_devices: Vec<usize>,

    /// Use every detected OpenCL GPU simultaneously (implies `--gpu`).
    #[arg(long)]
    all_gpus: bool,

    /// List available OpenCL GPU devices and exit.
    #[arg(long)]
    gpu_list: bool,

    /// Override GPU work-item batch size per launch.
    #[arg(long)]
    gpu_batch: Option<u32>,

    /// GPU thermal duty cycle percentage (`25..=100`; `100` = full speed, `75` = cool, `50` = quiet).
    #[arg(long, default_value_t = 100)]
    gpu_duty: u8,

    /// Number of CPU worker threads when running on CPU (`0` = all logical cores).
    #[arg(long, default_value_t = 0)]
    threads: usize,

    /// Path to the SQLite vault database.
    #[arg(long, default_value = "ecclesia_vanity.db")]
    db: PathBuf,

    /// Run in ephemeral memory-only mode: output verified wallets without writing to SQLite.
    #[arg(long)]
    memory_only: bool,

    /// Run in dry-run benchmark mode without persisting wallets to SQLite.
    #[arg(long)]
    dry_run: bool,

    /// Export wallets from `--db` to a CSV file and exit (or export after generation if `--limit > 0`).
    #[arg(long)]
    export_csv: Option<PathBuf>,

    /// Export wallets from `--db` to a JSON file and exit (or export after generation if `--limit > 0`).
    #[arg(long)]
    export_json: Option<PathBuf>,

    /// Permanently delete all saved wallets from `--db`, remove vault encryption metadata, scrub
    /// freed SQLite pages/WAL frames, and exit (no old master password required). Requires typed
    /// confirmation on an interactive terminal or `--yes` for scripts.
    #[arg(long)]
    reset_vault: bool,

    /// Enable Argon2id + AES-256-GCM at-rest encryption on `--db` (migrating any existing rows and
    /// scrubbing freed pages) using the password in `--vault-password-env` (`>= 8` chars) and exit.
    #[arg(long)]
    encrypt_vault: bool,

    /// Confirm destructive actions (`--reset-vault`) or explicit plaintext backup restores
    /// (`--restore-backup` into an unencrypted database) without an interactive prompt.
    #[arg(short = 'y', long)]
    yes: bool,

    /// Emit matched wallets and final summary as JSON lines.
    #[arg(long)]
    json: bool,

    /// Control ANSI terminal color output (`auto`, `always`, or `never`; respects `NO_COLOR`).
    #[arg(long, value_enum, default_value_t = ColorMode::Auto)]
    color: ColorMode,

    /// Disable live in-place progress bar animation (logging-compatible mode for CI or dumb terminals).
    #[arg(long, alias = "compatible")]
    no_progress: bool,
}

fn main() -> ExitCode {
    env_logger::init();
    let args = CliArgs::parse();
    match run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: CliArgs) -> Result<(), String> {
    let style = TermStyle::detect(args.color, args.no_progress, args.json);

    if args.gpu_list {
        let devices = list_devices().map_err(|e| e.to_string())?;
        if devices.is_empty() {
            println!("{}", style.yellow("No OpenCL GPU devices detected."));
        } else {
            println!("{}", style.bold_cyan("Detected OpenCL GPU Devices:"));
            for dev in devices {
                let line = dev.summary_line();
                if let Some((prefix, rest)) = line.split_once(']') {
                    println!(
                        "{} {}",
                        style.cyan(&format!("{prefix}]")),
                        style.bold_green(rest.trim_start())
                    );
                } else {
                    println!("{}", style.bold_green(&line));
                }
            }
        }
        return Ok(());
    }

    if args.memory_only && args.no_print_secrets {
        return Err(
            "invalid flag combination: `--memory-only` with `--no-print-secrets` discards every generated key without printing or saving it; remove one of those flags"
                .to_owned(),
        );
    }

    if args.reset_vault {
        let mut store = VaultStore::open(&args.db).map_err(|e| e.to_string())?;
        let existing_count = store.count().map_err(|e| e.to_string())?;
        let encrypted = store.is_encrypted().map_err(|e| e.to_string())?;
        if !args.yes {
            let state_label = if encrypted {
                "encrypted"
            } else {
                "unencrypted"
            };
            if !io::stdin().is_terminal() {
                return Err(format!(
                    "refusing to permanently reset {state_label} vault {} ({existing_count} saved wallet(s)) without confirmation; pass `--yes` in non-interactive scripts",
                    args.db.display()
                ));
            }
            eprintln!(
                "WARNING: This will permanently delete all {existing_count} wallet(s) in {state_label} vault {} and scrub SQLite pages with no recovery.",
                args.db.display()
            );
            eprint!("Type RESET to confirm: ");
            let _ = io::stderr().flush();
            let mut reply = String::new();
            io::stdin()
                .read_line(&mut reply)
                .map_err(|e| format!("failed to read confirmation: {e}"))?;
            if reply.trim() != "RESET" {
                return Err(
                    "vault reset cancelled (typed confirmation did not match RESET)".to_owned(),
                );
            }
        }
        let removed = store.reset_vault().map_err(|e| e.to_string())?;
        println!(
            "Reset vault {}: permanently deleted {removed} wallet(s), cleared encryption, and scrubbed SQLite pages",
            args.db.display()
        );
        return Ok(());
    }

    if args.encrypt_vault {
        let mut store = VaultStore::open(&args.db).map_err(|e| e.to_string())?;
        if store.is_encrypted().map_err(|e| e.to_string())? {
            return Err(format!(
                "vault {} is already encrypted with Argon2id + AES-256-GCM",
                args.db.display()
            ));
        }
        let master_pw = Zeroizing::new(env::var(&args.vault_password_env).map_err(|_| {
            format!(
                "set environment variable `{}` (at least 8 characters) to run --encrypt-vault",
                args.vault_password_env
            )
        })?);
        if master_pw.chars().count() < 8 {
            return Err(format!(
                "master password in `{}` must be at least 8 characters",
                args.vault_password_env
            ));
        }
        let count = store.count().map_err(|e| e.to_string())?;
        let _cipher = store
            .enable_encryption(&master_pw)
            .map_err(|e| e.to_string())?;
        println!(
            "Enabled Argon2id + AES-256-GCM encryption on {} ({count} existing wallet(s) migrated and freed pages scrubbed)",
            args.db.display()
        );
        return Ok(());
    }

    // Restore encrypted `.evault.json` backup into `--db` when requested.
    if let Some(backup_path) = args.restore_backup.as_ref() {
        let mut store = VaultStore::open(&args.db).map_err(|e| e.to_string())?;
        let encrypted = store.is_encrypted().map_err(|e| e.to_string())?;
        let vault_cipher = unlock_vault_if_needed(&store, &args.vault_password_env)?;
        if !encrypted && !args.yes {
            if !io::stdin().is_terminal() {
                return Err(format!(
                    "refusing to restore encrypted backup into unencrypted vault {}; run `--encrypt-vault` first, or pass `--yes` to explicitly allow plaintext storage",
                    args.db.display()
                ));
            }
            eprintln!(
                "WARNING: Target vault {} is UNENCRYPTED. Restoring {} will write decrypted private keys in plaintext to disk.",
                args.db.display(),
                backup_path.display()
            );
            eprint!("Type PLAINTEXT to continue, or anything else to abort: ");
            let _ = io::stderr().flush();
            let mut reply = String::new();
            io::stdin()
                .read_line(&mut reply)
                .map_err(|e| format!("failed to read confirmation: {e}"))?;
            if reply.trim() != "PLAINTEXT" {
                return Err(
                    "restore cancelled; encrypt the target vault with `--encrypt-vault` first"
                        .to_owned(),
                );
            }
        }
        let backup_pw = Zeroizing::new(env::var(&args.backup_password_env).map_err(|_| {
            format!(
                "set environment variable `{}` with the `.evault.json` backup password to run --restore-backup",
                args.backup_password_env
            )
        })?);
        let report = store
            .import_encrypted_backup(backup_path, &backup_pw, vault_cipher.as_ref())
            .map_err(|e| e.to_string())?;
        println!(
            "Restored {} wallet(s) from {} ({} total in backup, {} duplicate(s) skipped)",
            report.inserted,
            backup_path.display(),
            report.total_in_backup,
            report.skipped_duplicates
        );
        if args.export_csv.is_some() || args.export_json.is_some() {
            handle_exports(
                &store,
                vault_cipher.as_ref(),
                args.export_csv.as_ref(),
                args.export_json.as_ref(),
            )?;
        }
        return Ok(());
    }

    // Export-only mode when limit == 0 and no duration specified and export requested.
    if args.limit == 0
        && args.duration.is_none()
        && (args.export_csv.is_some() || args.export_json.is_some())
    {
        let store = VaultStore::open(&args.db).map_err(|e| e.to_string())?;
        let cipher = unlock_vault_if_needed(&store, &args.vault_password_env)?;
        handle_exports(
            &store,
            cipher.as_ref(),
            args.export_csv.as_ref(),
            args.export_json.as_ref(),
        )?;
        return Ok(());
    }

    let contains: Vec<String> = args
        .contains
        .iter()
        .flat_map(|item| item.split(','))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();

    let rules: Vec<PrefixSuffixRule> = args
        .pairs
        .iter()
        .map(|entry| match entry.split_once(':') {
            Some((p, s)) => PrefixSuffixRule::from_csv(p, s),
            None => PrefixSuffixRule::from_csv(entry, ""),
        })
        .collect();

    let spec = VanitySpec {
        prefix: args.prefix.clone(),
        suffix: args.suffix.clone(),
        rules,
        contains,
        contains_mode: if args.strict {
            ContainsMode::All
        } else {
            ContainsMode::Any
        },
        regex_pattern: None,
        regex_patterns: args.regex.clone(),
        regex_mode: if args.regex_all {
            ContainsMode::All
        } else {
            ContainsMode::Any
        },
        regex_engine: args.regex_engine.into(),
        regex_case_sensitive: args.regex_eip55,
        case_sensitive_hex: args.case_sensitive_hex,
    };
    let filter = CompiledFilter::compile(&spec).map_err(|e| e.to_string())?;

    let mode = match args.mode {
        CliMode::Privkey => GenerationMode::PrivateKeyOnly,
        CliMode::Create2 => {
            let deployer = parse_hex_20("deployer", &args.deployer).map_err(|e| e.to_string())?;
            let init_code_hash =
                parse_hex_32("init_code_hash", &args.init_code_hash).map_err(|e| e.to_string())?;
            GenerationMode::Create2 {
                deployer,
                init_code_hash,
            }
        }
        CliMode::Mnemonic => {
            let bits = EntropyBits::from_bits(args.bits).ok_or_else(|| {
                format!("unsupported `--bits {}`: expected 128 or 256", args.bits)
            })?;
            let hd_path: DerivationPath = args
                .hd_path
                .parse()
                .map_err(|e: ecclesia_vanity_core::CoreError| e.to_string())?;
            let mut inline_passphrases = args.passphrases.clone();
            if let Ok(env_pass) = env::var("EV_PASSPHRASE")
                && !env_pass.is_empty()
            {
                inline_passphrases.push(env_pass);
            }
            let passphrases =
                collect_passphrases(&inline_passphrases, args.passphrase_file.as_deref())
                    .map_err(|e| e.to_string())?;
            GenerationMode::Mnemonic {
                bits,
                passphrases,
                hd_path,
            }
        }
    };

    let run_mode = if args.dry_run {
        RunMode::DryRun
    } else if args.memory_only {
        RunMode::MemoryOnly
    } else {
        RunMode::Live
    };

    let limit = if (args.dry_run && args.duration.is_some()) || args.limit == 0 {
        None
    } else {
        Some(args.limit)
    };

    let use_gpu = args.gpu || args.all_gpus || !args.gpu_devices.is_empty();
    let device_selection = if args.all_gpus {
        DeviceSelection::All
    } else if args.gpu_devices.len() == 1 {
        DeviceSelection::Single(args.gpu_devices[0])
    } else if args.gpu_devices.len() > 1 {
        DeviceSelection::Indices(args.gpu_devices.clone())
    } else {
        DeviceSelection::Auto
    };

    let (vault, vault_cipher) = if run_mode == RunMode::Live {
        let store = VaultStore::open(&args.db).map_err(|e| e.to_string())?;
        let cipher = unlock_vault_if_needed(&store, &args.vault_password_env)?;
        if cipher.is_none() && !args.json {
            eprintln!(
                "{}",
                style.yellow(&format!(
                    "WARNING: Saving matched keys in PLAINTEXT to unencrypted vault {}. Run `--encrypt-vault` (with `{}`) or pass `--memory-only` to avoid plaintext disk writes.",
                    args.db.display(),
                    args.vault_password_env
                ))
            );
        }
        (Some(Arc::new(Mutex::new(store))), cipher)
    } else {
        (None, None)
    };

    let diff = filter.difficulty();
    let engine_uses_gpu = use_gpu && !matches!(mode, GenerationMode::Create2 { .. });
    let show_passphrase_col = matches!(
        &mode,
        GenerationMode::Mnemonic { passphrases, .. } if passphrases.iter().any(|p| !p.is_empty())
    );
    if !args.json {
        let engine_desc = if engine_uses_gpu {
            let active = resolve_device_indices(&device_selection).map_err(|e| e.to_string())?;
            let all = list_devices().map_err(|e| e.to_string())?;
            let names: Vec<String> = active
                .iter()
                .filter_map(|&idx| {
                    all.get(idx)
                        .map(ecclesia_vanity_gpu::GpuDeviceInfo::summary_line)
                })
                .collect();
            let duty_note = if args.gpu_duty < 100 {
                format!(", duty {}%", args.gpu_duty.clamp(25, 100))
            } else {
                String::new()
            };
            format!("OpenCL GPU ({}{duty_note})", names.join(" + "))
        } else {
            let tc = if args.threads == 0 {
                thread::available_parallelism()
                    .map(usize::from)
                    .unwrap_or(1)
            } else {
                args.threads
            };
            if matches!(mode, GenerationMode::Create2 { .. }) {
                format!("CPU ({tc} threads, native Keccak-256 engine)")
            } else {
                format!("CPU ({tc} threads)")
            }
        };

        let db_display = args.db.display().to_string();
        let mode_desc = describe_mode(&mode);
        let filter_desc = describe_filter(&spec, limit, args.duration);
        let storage_desc = describe_storage(run_mode, &db_display, vault_cipher.is_some());
        style.print_banner(&BannerInfo {
            version: ecclesia_vanity_core::FULL_VERSION,
            mode_desc: &mode_desc,
            engine_desc: &engine_desc,
            is_gpu: engine_uses_gpu,
            filter_desc: &filter_desc,
            difficulty_attempts: diff.expected_attempts,
            difficulty_lower_bound: diff.is_lower_bound,
            storage_desc: &storage_desc,
        });
    }

    let stop = Arc::new(AtomicBool::new(false));
    let stats = Arc::new(SearchStats::new());

    // Optional timed benchmark stop trigger.
    let timer_handle = args.duration.map(|secs| {
        let stop_t = Arc::clone(&stop);
        thread::spawn(move || {
            let deadline = std::time::Instant::now() + Duration::from_secs(secs);
            while !stop_t.load(Ordering::Relaxed) && std::time::Instant::now() < deadline {
                thread::sleep(Duration::from_millis(50));
            }
            stop_t.store(true, Ordering::Release);
        })
    });

    let emit_json = args.json;
    let no_print_secrets = args.no_print_secrets;
    let is_dry_run = run_mode == RunMode::DryRun;
    let vault_cb = vault.clone();
    let cipher_cb = vault_cipher.clone();
    let stop_cb = Arc::clone(&stop);
    let save_error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let save_error_cb = Arc::clone(&save_error);
    let print_lock = Arc::new(Mutex::new(()));
    let print_lock_cb = Arc::clone(&print_lock);
    let printed_rows = Arc::new(AtomicU64::new(0));
    let printed_rows_cb = Arc::clone(&printed_rows);
    let mode_for_table = mode.clone();
    let spec_for_table = spec.clone();

    // Live interactive progress bar thread (active on TTY when not `--json` / `--no-progress`).
    let progress_done = Arc::new(AtomicBool::new(false));
    let progress_handle = if style.live_progress {
        let stats_p = Arc::clone(&stats);
        let done_p = Arc::clone(&progress_done);
        let lock_p = Arc::clone(&print_lock);
        let dur_p = args.duration;
        Some(thread::spawn(move || {
            let mut tick = 0usize;
            while !done_p.load(Ordering::Acquire) {
                if let Ok(_guard) = lock_p.lock()
                    && !done_p.load(Ordering::Acquire)
                {
                    let snap = ProgressSnapshot {
                        checked: stats_p.checked(),
                        matched: stats_p.matched(),
                        limit,
                        duration_secs: dur_p,
                        elapsed_secs: stats_p.elapsed().as_secs_f64(),
                        rate_per_sec: stats_p.rate_per_sec(),
                    };
                    style.draw_live_progress(&snap, tick);
                }
                tick = tick.wrapping_add(1);
                thread::sleep(Duration::from_millis(100));
            }
        }))
    } else {
        None
    };

    let on_match = move |wallet: Wallet| {
        if is_dry_run {
            return;
        }
        if let Some(v) = &vault_cb {
            let save_res = match v.lock() {
                Ok(guard) => guard
                    .insert_wallet_with_cipher(&wallet, cipher_cb.as_ref())
                    .map(|_| ())
                    .map_err(|e| {
                        format!("failed to save {} to vault: {e}", wallet.checksum_address)
                    }),
                Err(_) => Err("vault mutex poisoned while saving match".to_owned()),
            };
            if let Err(err_msg) = save_res {
                eprintln!("error: {err_msg}");
                if let Ok(mut slot) = save_error_cb.lock()
                    && slot.is_none()
                {
                    *slot = Some(err_msg);
                }
                stop_cb.store(true, Ordering::Release);
            }
        }
        if let Ok(_guard) = print_lock_cb.lock() {
            if emit_json {
                if no_print_secrets {
                    println!(
                        "{{\"address\":\"{}\",\"checksum_address\":\"{}\",\"bits\":{}}}",
                        wallet.address, wallet.checksum_address, wallet.bits
                    );
                } else if let Ok(line) = serde_json::to_string(&wallet) {
                    println!("{line}");
                }
            } else {
                style.clear_progress_line();
                let row_idx = printed_rows_cb.fetch_add(1, Ordering::Relaxed) + 1;
                if row_idx == 1 {
                    style.print_table_header(&mode_for_table, show_passphrase_col);
                }
                style.print_match_row(
                    row_idx,
                    &wallet,
                    &spec_for_table,
                    show_passphrase_col,
                    no_print_secrets,
                );
            }
        }
    };

    let extra_entropy = load_extra_entropy(
        args.extra_entropy.as_deref(),
        args.extra_entropy_file.as_ref(),
    )?;

    let result = if use_gpu {
        let gpu_cfg = GpuSearchConfig {
            mode,
            filter,
            limit,
            run_mode,
            devices: device_selection,
            batch_size: args.gpu_batch,
            duty_percent: args.gpu_duty.clamp(25, 100),
            extra_entropy,
        };
        run_gpu_search(&gpu_cfg, Arc::clone(&stop), Arc::clone(&stats), on_match)
            .map_err(|e| e.to_string())
    } else {
        let cpu_cfg = CpuSearchConfig {
            mode,
            filter,
            limit,
            run_mode,
            threads: args.threads,
            extra_entropy,
        };
        run_cpu_search(&cpu_cfg, Arc::clone(&stop), Arc::clone(&stats), on_match)
            .map_err(|e| e.to_string())
    };

    stop.store(true, Ordering::Release);
    progress_done.store(true, Ordering::Release);
    if let Some(handle) = progress_handle {
        let _ = handle.join();
    }
    if let Some(handle) = timer_handle {
        let _ = handle.join();
    }
    if !args.json {
        style.clear_progress_line();
    }

    result?;
    if let Ok(mut slot) = save_error.lock()
        && let Some(err_msg) = slot.take()
    {
        return Err(err_msg);
    }

    let elapsed = stats.elapsed().as_secs_f64();
    let checked = stats.checked();
    let matched = stats.matched();
    let rate = stats.rate_per_sec();

    if args.json {
        println!(
            "{{\"summary\":true,\"checked\":{checked},\"matched\":{matched},\"elapsed_secs\":{elapsed:.3},\"rate_per_sec\":{rate:.2}}}"
        );
    } else {
        let final_snap = ProgressSnapshot {
            checked,
            matched,
            limit,
            duration_secs: args.duration,
            elapsed_secs: elapsed,
            rate_per_sec: rate,
        };
        style.print_summary(&final_snap, printed_rows.load(Ordering::Relaxed) > 0);
    }

    if let Some(v) = vault
        && (args.export_csv.is_some() || args.export_json.is_some())
        && let Ok(guard) = v.lock()
    {
        handle_exports(
            &guard,
            vault_cipher.as_ref(),
            args.export_csv.as_ref(),
            args.export_json.as_ref(),
        )?;
    }

    Ok(())
}

fn unlock_vault_if_needed(
    store: &VaultStore,
    password_env: &str,
) -> Result<Option<VaultCipher>, String> {
    if !store.is_encrypted().map_err(|e| e.to_string())? {
        return Ok(None);
    }
    let password = Zeroizing::new(env::var(password_env).map_err(|_| {
        format!(
            "vault database is encrypted - set `{password_env}` with your vault password, or use `--memory-only` / `--dry-run`"
        )
    })?);
    let cipher = store.unlock(&password).map_err(|e| e.to_string())?;
    Ok(Some(cipher))
}

fn load_extra_entropy(
    inline: Option<&str>,
    file: Option<&PathBuf>,
) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
    let mut combined = Zeroizing::new(Vec::new());
    if let Some(path) = file {
        let bytes = Zeroizing::new(fs::read(path).map_err(|e| {
            format!(
                "failed to read --extra-entropy-file {}: {e}",
                path.display()
            )
        })?);
        combined.extend_from_slice(&bytes);
    }
    if let Ok(env_ent) = env::var("EV_EXTRA_ENTROPY")
        && !env_ent.is_empty()
    {
        combined.extend_from_slice(env_ent.as_bytes());
    }
    if let Some(raw) = inline
        && !raw.is_empty()
    {
        combined.extend_from_slice(raw.as_bytes());
    }
    if combined.is_empty() {
        Ok(None)
    } else {
        Ok(Some(combined))
    }
}

fn handle_exports(
    store: &VaultStore,
    cipher: Option<&VaultCipher>,
    csv_path: Option<&PathBuf>,
    json_path: Option<&PathBuf>,
) -> Result<(), String> {
    if let Some(path) = csv_path {
        let report = store
            .export_csv_resilient(path, cipher)
            .map_err(|e| e.to_string())?;
        println!(
            "Exported {} wallet(s) to {}",
            report.exported,
            path.display()
        );
        if !report.corrupted.is_empty() {
            let ids: Vec<String> = report
                .corrupted
                .iter()
                .map(|c| format!("#{}", c.id))
                .collect();
            eprintln!(
                "WARNING: skipped {} damaged encrypted row(s) during CSV export: {}",
                report.corrupted.len(),
                ids.join(", ")
            );
        }
    }
    if let Some(path) = json_path {
        let report = store
            .export_json_resilient(path, cipher)
            .map_err(|e| e.to_string())?;
        println!(
            "Exported {} wallet(s) to {}",
            report.exported,
            path.display()
        );
        if !report.corrupted.is_empty() {
            let ids: Vec<String> = report
                .corrupted
                .iter()
                .map(|c| format!("#{}", c.id))
                .collect();
            eprintln!(
                "WARNING: skipped {} damaged encrypted row(s) during JSON export: {}",
                report.corrupted.len(),
                ids.join(", ")
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cli_flags_for_mnemonic_gpu_and_passphrases() {
        let parsed = CliArgs::try_parse_from([
            "ecclesia-vanity-cli",
            "--mode",
            "mnemonic",
            "--bits",
            "256",
            "--passphrase",
            "alpha,beta",
            "--prefix",
            "0x000",
            "--limit",
            "5",
            "--all-gpus",
        ])
        .expect("valid cli args");

        assert_eq!(parsed.mode, CliMode::Mnemonic);
        assert_eq!(parsed.bits, 256);
        assert_eq!(parsed.passphrases, vec!["alpha,beta"]);
        assert_eq!(parsed.prefix, "0x000");
        assert_eq!(parsed.limit, 5);
        assert!(parsed.all_gpus);
    }

    #[test]
    fn runs_end_to_end_cpu_generation_and_exports_vault() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = dir.path().join("vault.db");
        let csv = dir.path().join("out.csv");

        let args = CliArgs::try_parse_from([
            "ecclesia-vanity-cli",
            "--mode",
            "privkey",
            "--prefix",
            "0x00",
            "--limit",
            "2",
            "--threads",
            "2",
            "--db",
            db.to_str().expect("utf8 path"),
            "--export-csv",
            csv.to_str().expect("utf8 csv"),
            "--json",
        ])
        .expect("valid args");

        run(args).expect("cli run succeeds");

        let store = VaultStore::open(&db).expect("open vault");
        assert_eq!(store.count().expect("count"), 2);
        assert!(csv.exists());
    }

    #[test]
    fn refuses_locked_encrypted_vault_instead_of_silently_dropping_matches() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = dir.path().join("encrypted.db");
        {
            let mut store = VaultStore::open(&db).expect("open vault");
            let _ = store
                .enable_encryption_with_params(
                    "cli-test-master-pw",
                    ecclesia_vanity_store::KdfParams::FAST_TEST,
                )
                .expect("encrypt vault");
        }

        let args = CliArgs::try_parse_from([
            "ecclesia-vanity-cli",
            "--mode",
            "privkey",
            "--prefix",
            "0x0",
            "--limit",
            "1",
            "--threads",
            "1",
            "--db",
            db.to_str().expect("utf8 path"),
            "--vault-password-env",
            "EV_NONEXISTENT_TEST_PW_VAR",
            "--no-print-secrets",
        ])
        .expect("valid args");

        let err = run(args).expect_err("CLI must fail fast when encrypted vault is locked");
        assert!(err.contains("encrypted"));
    }

    #[test]
    fn formats_numbers_rates_progress_bar_and_address_highlights() {
        assert_eq!(term::format_u64_commas(0), "0");
        assert_eq!(term::format_u64_commas(1_897_922_560), "1,897,922,560");
        assert_eq!(term::format_f64_commas(373_439_490.5), "373,439,490.50");
        assert_eq!(term::format_rate_compact(373_439_490.5), "373.44M w/s");
        assert_eq!(term::format_rate_compact(146_471.28), "146.47K w/s");
        assert_eq!(term::format_elapsed(0.16), "0.16s");
        assert_eq!(term::format_elapsed(135.4), "02m 15.4s");

        let plain = TermStyle {
            color: false,
            live_progress: false,
        };
        let bar = plain.format_progress_line(
            &ProgressSnapshot {
                checked: 5000,
                matched: 2,
                limit: Some(4),
                duration_secs: None,
                elapsed_secs: 2.5,
                rate_per_sec: 2000.0,
            },
            false,
            0,
        );
        assert!(bar.contains("50.00%"));
        assert!(bar.contains("2.00K w/s"));
        assert!(bar.contains("checked: 5,000"));
        assert!(bar.contains("matched: 2 / 4"));

        let live_bar = plain.format_progress_line(
            &ProgressSnapshot {
                checked: 5000,
                matched: 1,
                limit: None,
                duration_secs: None,
                elapsed_secs: 2.5,
                rate_per_sec: 2000.0,
            },
            false,
            3,
        );
        assert!(live_bar.contains("LIVE"));

        let colored = TermStyle {
            color: true,
            live_progress: false,
        };
        let spec = VanitySpec {
            prefix: "0x0000".to_owned(),
            suffix: "cafe".to_owned(),
            ..VanitySpec::default()
        };
        let addr = "0x00003A3dA2BeCa1934F617d310CDea37fFd4cafe";
        let styled = colored.highlight_address(addr, &spec);
        assert!(styled.contains("\x1b[1;93m0000\x1b[0m"));
        assert!(styled.contains("\x1b[1;93mcafe\x1b[0m"));
    }

    #[test]
    fn parses_color_and_compatible_flags() {
        let parsed = CliArgs::try_parse_from([
            "ecclesia-vanity-cli",
            "--color",
            "always",
            "--compatible",
            "--dry-run",
            "--duration",
            "1",
        ])
        .expect("valid color/compatible args");
        assert_eq!(parsed.color, ColorMode::Always);
        assert!(parsed.no_progress);
        assert!(parsed.dry_run);
    }

    #[test]
    fn rejects_memory_only_combined_with_no_print_secrets() {
        let args = CliArgs::try_parse_from([
            "ecclesia-vanity-cli",
            "--memory-only",
            "--no-print-secrets",
            "--prefix",
            "0x00",
        ])
        .expect("parses args");
        let err = run(args).expect_err("must reject --memory-only + --no-print-secrets (N8)");
        assert!(err.contains("discards every generated key"));
    }

    #[test]
    fn reset_vault_requires_yes_when_non_interactive_and_wipes_with_yes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = dir.path().join("reset_guard.db");
        {
            let store = VaultStore::open(&db).expect("open");
            let w = ecclesia_vanity_core::derive_wallet_from_entropy(
                &[42u8; 16],
                "",
                &DerivationPath::ethereum_default(),
            )
            .expect("wallet");
            store.insert_wallet(&w).expect("insert");
        }

        // Without `--yes`, non-interactive reset must refuse (N3).
        let unconfirmed = CliArgs::try_parse_from([
            "ecclesia-vanity-cli",
            "--db",
            db.to_str().expect("utf8"),
            "--reset-vault",
        ])
        .expect("parse");
        let err = run(unconfirmed).expect_err("reset without --yes must fail non-interactively");
        assert!(err.contains("--yes"));
        assert_eq!(
            VaultStore::open(&db)
                .expect("reopen")
                .count()
                .expect("count"),
            1,
            "wallet must remain intact when reset is unconfirmed"
        );

        // With `--yes`, reset succeeds cleanly.
        let confirmed = CliArgs::try_parse_from([
            "ecclesia-vanity-cli",
            "--db",
            db.to_str().expect("utf8"),
            "--reset-vault",
            "--yes",
        ])
        .expect("parse");
        run(confirmed).expect("reset with --yes succeeds");
        assert_eq!(
            VaultStore::open(&db)
                .expect("reopen")
                .count()
                .expect("count"),
            0
        );
    }

    #[test]
    fn restore_backup_guards_unencrypted_target_and_chains_export_json() {
        let dir = tempfile::tempdir().expect("tempdir");
        let src_db = dir.path().join("src.db");
        let dst_db = dir.path().join("dst.db");
        let bak_path = dir.path().join("bak.evault.json");
        let json_out = dir.path().join("restored.json");

        {
            let store = VaultStore::open(&src_db).expect("open src");
            let w = ecclesia_vanity_core::derive_wallet_from_entropy(
                &[7u8; 16],
                "",
                &DerivationPath::ethereum_default(),
            )
            .expect("wallet");
            store.insert_wallet(&w).expect("insert");
            store
                .export_encrypted_backup_with_params(
                    &bak_path,
                    "bak-test-pw",
                    None,
                    ecclesia_vanity_store::KdfParams::FAST_TEST,
                )
                .expect("export backup");
        }

        // Refuses restoring encrypted backup into unencrypted DB without `--yes` (N6).
        let env_bak = "EV_TEST_BAK_PW_N6N9";
        // SAFETY: Test-scoped unique environment variable name.
        unsafe {
            env::set_var(env_bak, "bak-test-pw");
        }
        let unconfirmed = CliArgs::try_parse_from([
            "ecclesia-vanity-cli",
            "--db",
            dst_db.to_str().expect("utf8"),
            "--restore-backup",
            bak_path.to_str().expect("utf8"),
            "--backup-password-env",
            env_bak,
            "-n",
            "0",
            "--export-json",
            json_out.to_str().expect("utf8"),
        ])
        .expect("parse");
        let err = run(unconfirmed).expect_err("must guard plaintext restore without --yes");
        assert!(err.contains("unencrypted"));
        assert!(!json_out.exists());

        // With `--yes`, restores AND chains `--export-json` cleanly (N9).
        let confirmed = CliArgs::try_parse_from([
            "ecclesia-vanity-cli",
            "--db",
            dst_db.to_str().expect("utf8"),
            "--restore-backup",
            bak_path.to_str().expect("utf8"),
            "--backup-password-env",
            env_bak,
            "-n",
            "0",
            "--export-json",
            json_out.to_str().expect("utf8"),
            "--yes",
        ])
        .expect("parse");
        run(confirmed).expect("restore + chained export succeeds");
        assert!(
            json_out.exists(),
            "--restore-backup must also execute --export-json (N9)"
        );
        assert_eq!(
            VaultStore::open(&dst_db)
                .expect("open dst")
                .count()
                .expect("count"),
            1
        );
    }
}
