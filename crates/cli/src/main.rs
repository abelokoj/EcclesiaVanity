//! Headless command-line interface for Ecclesia Vanity.

use std::{
    path::PathBuf,
    process::ExitCode,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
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
use ecclesia_vanity_store::{VaultStore, collect_passphrases};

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
    /// Wallet generation mode (`mnemonic` or `privkey`).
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
    #[arg(long)]
    extra_entropy: Option<String>,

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

    /// Emit matched wallets and final summary as JSON lines.
    #[arg(long)]
    json: bool,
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
    if args.gpu_list {
        let devices = list_devices().map_err(|e| e.to_string())?;
        if devices.is_empty() {
            println!("No OpenCL GPU devices detected.");
        } else {
            for dev in devices {
                println!("{}", dev.summary_line());
            }
        }
        return Ok(());
    }

    // Export-only mode when limit == 0 and no duration specified and export requested.
    if args.limit == 0
        && args.duration.is_none()
        && (args.export_csv.is_some() || args.export_json.is_some())
    {
        let store = VaultStore::open(&args.db).map_err(|e| e.to_string())?;
        handle_exports(&store, args.export_csv.as_ref(), args.export_json.as_ref())?;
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
            let passphrases =
                collect_passphrases(&args.passphrases, args.passphrase_file.as_deref())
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

    let vault = if run_mode == RunMode::Live {
        Some(Arc::new(Mutex::new(
            VaultStore::open(&args.db).map_err(|e| e.to_string())?,
        )))
    } else {
        None
    };

    let diff = filter.difficulty();
    if !args.json {
        if use_gpu {
            let active = resolve_device_indices(&device_selection).map_err(|e| e.to_string())?;
            let all = list_devices().map_err(|e| e.to_string())?;
            let names: Vec<String> = active
                .iter()
                .filter_map(|&idx| {
                    all.get(idx)
                        .map(ecclesia_vanity_gpu::GpuDeviceInfo::summary_line)
                })
                .collect();
            println!("Engine: OpenCL GPU ({})", names.join(" + "));
        } else {
            let tc = if args.threads == 0 {
                thread::available_parallelism()
                    .map(usize::from)
                    .unwrap_or(1)
            } else {
                args.threads
            };
            println!("Engine: CPU ({tc} threads)");
        }
        println!(
            "Difficulty: ~{:.0} attempts/match{}",
            diff.expected_attempts,
            if diff.is_lower_bound {
                " (lower bound)"
            } else {
                ""
            }
        );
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
    let vault_cb = vault.clone();
    let print_lock = Mutex::new(());

    let on_match = move |wallet: Wallet| {
        if let Some(v) = &vault_cb
            && let Ok(guard) = v.lock()
        {
            let _ = guard.insert_wallet(&wallet);
        }
        if let Ok(_guard) = print_lock.lock() {
            if emit_json {
                if let Ok(line) = serde_json::to_string(&wallet) {
                    println!("{line}");
                }
            } else {
                print_wallet_line(&wallet);
            }
        }
    };

    let extra_entropy = args
        .extra_entropy
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|s| zeroize::Zeroizing::new(s.as_bytes().to_vec()));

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
    if let Some(handle) = timer_handle {
        let _ = handle.join();
    }

    result?;

    let elapsed = stats.elapsed().as_secs_f64();
    let checked = stats.checked();
    let matched = stats.matched();
    let rate = stats.rate_per_sec();

    if args.json {
        println!(
            "{{\"summary\":true,\"checked\":{checked},\"matched\":{matched},\"elapsed_secs\":{elapsed:.3},\"rate_per_sec\":{rate:.2}}}"
        );
    } else {
        println!(
            "Done: checked {} wallets, matched {} in {:.2}s ({:.2} w/s)",
            checked, matched, elapsed, rate
        );
    }

    if let Some(v) = vault
        && (args.export_csv.is_some() || args.export_json.is_some())
        && let Ok(guard) = v.lock()
    {
        handle_exports(&guard, args.export_csv.as_ref(), args.export_json.as_ref())?;
    }

    Ok(())
}

fn print_wallet_line(w: &Wallet) {
    if w.is_create2() {
        println!(
            "MATCH | {} | CREATE2 salt=0x{} | deployer={}",
            w.checksum_address,
            w.private_key,
            w.hd_path.as_deref().unwrap_or("-")
        );
        return;
    }
    let pass = w.passphrase.as_deref().unwrap_or("-");
    match &w.mnemonic {
        Some(seed) => println!(
            "MATCH | {} | pass={} | path={} | seed={}",
            w.checksum_address,
            pass,
            w.hd_path.as_deref().unwrap_or("-"),
            seed
        ),
        None => println!("MATCH | {} | privkey={}", w.checksum_address, w.private_key),
    }
}

fn handle_exports(
    store: &VaultStore,
    csv_path: Option<&PathBuf>,
    json_path: Option<&PathBuf>,
) -> Result<(), String> {
    if let Some(path) = csv_path {
        let n = store.export_csv(path).map_err(|e| e.to_string())?;
        println!("Exported {n} wallet(s) to {}", path.display());
    }
    if let Some(path) = json_path {
        let n = store.export_json(path).map_err(|e| e.to_string())?;
        println!("Exported {n} wallet(s) to {}", path.display());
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
}
