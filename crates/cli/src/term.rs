//! Terminal styling, live progress bar, and formatted table output for `ecclesia-vanity-cli`.

use std::{
    env,
    io::{self, IsTerminal, Write},
};

use clap::ValueEnum;
use ecclesia_vanity_core::{GenerationMode, RunMode, VanitySpec, Wallet};

/// Terminal ANSI color output policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum ColorMode {
    /// Enable ANSI colors automatically when stdout is a terminal and `NO_COLOR` is unset.
    Auto,
    /// Always emit ANSI color escape codes.
    Always,
    /// Never emit ANSI color escape codes.
    Never,
}

/// Snapshot of live or final search metrics rendered in the progress bar and summary.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ProgressSnapshot {
    /// Total wallets or salts evaluated so far.
    pub(crate) checked: u64,
    /// Total verified matches found so far.
    pub(crate) matched: u64,
    /// Optional target match count (`None` = unlimited).
    pub(crate) limit: Option<u64>,
    /// Optional timed run limit in seconds (`None` = untimed).
    pub(crate) duration_secs: Option<u64>,
    /// Elapsed wall-clock seconds.
    pub(crate) elapsed_secs: f64,
    /// Average evaluated wallets or salts per second.
    pub(crate) rate_per_sec: f64,
}

/// Metadata displayed in the startup header banner.
pub(crate) struct BannerInfo<'a> {
    /// Application version and ISO-8601 release date.
    pub(crate) version: &'a str,
    /// Active generation mode description.
    pub(crate) mode_desc: &'a str,
    /// Active compute engine description.
    pub(crate) engine_desc: &'a str,
    /// Whether an OpenCL GPU backend is active.
    pub(crate) is_gpu: bool,
    /// Compact filter, limit, and duration summary.
    pub(crate) filter_desc: &'a str,
    /// Estimated expected attempts per match.
    pub(crate) difficulty_attempts: f64,
    /// Whether the difficulty estimate is a lower bound.
    pub(crate) difficulty_lower_bound: bool,
    /// Active persistence/vault policy description.
    pub(crate) storage_desc: &'a str,
}

/// Terminal rendering configuration resolved from CLI flags and environment.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TermStyle {
    /// Whether ANSI SGR color sequences are active.
    pub(crate) color: bool,
    /// Whether interactive `\r` live progress bar animation should run.
    pub(crate) live_progress: bool,
}

impl TermStyle {
    /// Resolves terminal styling and enables Windows virtual terminal processing when needed.
    pub(crate) fn detect(color_mode: ColorMode, no_progress: bool, json_mode: bool) -> Self {
        if json_mode {
            return Self {
                color: false,
                live_progress: false,
            };
        }

        let is_tty = io::stdout().is_terminal();
        let dumb_term = env::var("TERM")
            .map(|t| t.eq_ignore_ascii_case("dumb"))
            .unwrap_or(false);
        let no_color_env = env::var_os("NO_COLOR").is_some();

        let color = match color_mode {
            ColorMode::Always => true,
            ColorMode::Never => false,
            ColorMode::Auto => is_tty && !dumb_term && !no_color_env,
        };

        if color {
            enable_windows_ansi();
        }

        let live_progress = is_tty && !dumb_term && !no_progress;
        Self {
            color,
            live_progress,
        }
    }

    /// Wraps text in an ANSI SGR code when color output is enabled.
    pub(crate) fn paint(&self, code: &str, text: &str) -> String {
        if self.color {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    }

    /// Bold cyan accent (banner titles, primary headers).
    pub(crate) fn bold_cyan(&self, text: &str) -> String {
        self.paint("1;36", text)
    }

    /// Bold green accent (success counts, GPU hardware, completed bar).
    pub(crate) fn bold_green(&self, text: &str) -> String {
        self.paint("1;32", text)
    }

    /// Green accent (Ethereum address body).
    pub(crate) fn green(&self, text: &str) -> String {
        self.paint("32", text)
    }

    /// Bold bright yellow accent (matched vanity prefix/suffix highlights and rates).
    pub(crate) fn bold_yellow(&self, text: &str) -> String {
        self.paint("1;93", text)
    }

    /// Cyan accent (metadata columns such as derivation path and passphrases).
    pub(crate) fn cyan(&self, text: &str) -> String {
        self.paint("36", text)
    }

    /// Dim gray accent (table rules, secondary labels, row indices).
    pub(crate) fn dim(&self, text: &str) -> String {
        self.paint("2", text)
    }

    /// Bold white text.
    pub(crate) fn bold(&self, text: &str) -> String {
        self.paint("1", text)
    }

    /// Yellow warning/masked notice text.
    pub(crate) fn yellow(&self, text: &str) -> String {
        self.paint("33", text)
    }

    /// Prints the run header banner with mode, hardware, filter, difficulty, and storage policy.
    pub(crate) fn print_banner(&self, info: &BannerInfo<'_>) {
        let rule = "============================================================";
        let title = "==================== Ecclesia Vanity =======================";
        println!("{}", self.bold_cyan(title));
        println!("{} {}", self.dim("Version    :"), self.bold(info.version));
        println!("{} {}", self.dim("Mode       :"), info.mode_desc);
        let painted_engine = if info.is_gpu {
            self.bold_green(info.engine_desc)
        } else {
            self.cyan(info.engine_desc)
        };
        println!("{} {}", self.dim("Engine     :"), painted_engine);
        println!(
            "{} {}",
            self.dim("Filter     :"),
            self.cyan(info.filter_desc)
        );
        let diff_str = format!(
            "~{} attempts/match{}",
            format_u64_commas(info.difficulty_attempts.round().max(1.0) as u64),
            if info.difficulty_lower_bound {
                " (lower bound)"
            } else {
                ""
            }
        );
        println!(
            "{} {}",
            self.dim("Difficulty :"),
            self.bold_yellow(&diff_str)
        );
        println!("{} {}", self.dim("Storage    :"), info.storage_desc);
        println!("{}", self.bold_cyan(rule));
        println!();
    }

    /// Formats a single progress bar line (without trailing newline).
    pub(crate) fn format_progress_line(
        &self,
        snap: &ProgressSnapshot,
        finished: bool,
        tick: usize,
    ) -> String {
        const BAR_WIDTH: usize = 36;

        let fraction: Option<f64> = if finished {
            Some(1.0)
        } else if let Some(dur) = snap.duration_secs.filter(|&d| d > 0) {
            Some((snap.elapsed_secs / dur as f64).clamp(0.0, 1.0))
        } else {
            snap.limit
                .filter(|&l| l > 0)
                .map(|lim| (snap.matched as f64 / lim as f64).clamp(0.0, 1.0))
        };

        let (bar_str, pct_str) = match fraction {
            Some(frac) => {
                let filled = ((frac * BAR_WIDTH as f64).round() as usize).min(BAR_WIDTH);
                let empty = BAR_WIDTH.saturating_sub(filled);
                let filled_part = "█".repeat(filled);
                let empty_part = "░".repeat(empty);
                let bar = if finished {
                    format!("[{}]", self.bold_green(&filled_part))
                } else {
                    format!(
                        "[{}{}]",
                        self.bold_cyan(&filled_part),
                        self.dim(&empty_part)
                    )
                };
                let pct = format!("{:6.2}%", frac * 100.0);
                (bar, pct)
            }
            None => {
                const PULSE: usize = 6;
                let span = BAR_WIDTH.saturating_sub(PULSE).max(1);
                let cycle = span * 2;
                let step = tick % cycle;
                let pos = if step <= span { step } else { cycle - step };
                let left = "░".repeat(pos);
                let mid = "█".repeat(PULSE.min(BAR_WIDTH));
                let right = "░".repeat(BAR_WIDTH.saturating_sub(pos + mid.len()));
                let bar = format!(
                    "[{}{}{}]",
                    self.dim(&left),
                    self.bold_cyan(&mid),
                    self.dim(&right)
                );
                (bar, "  LIVE ".to_owned())
            }
        };

        let matched_str = match snap.limit {
            Some(lim) if lim > 0 => format!(
                "{} / {}",
                format_u64_commas(snap.matched),
                format_u64_commas(lim)
            ),
            _ => format_u64_commas(snap.matched),
        };

        format!(
            "{bar_str} {} {} {} {} {} {} {} {}",
            self.bold(&pct_str),
            self.dim("|"),
            self.bold_yellow(&format_rate_compact(snap.rate_per_sec)),
            self.dim("| checked:"),
            format_u64_commas(snap.checked),
            self.dim("| matched:"),
            self.bold_green(&matched_str),
            self.dim(&format!("| {}", format_elapsed(snap.elapsed_secs))),
        )
    }

    /// Clears the active live progress line on stdout so a match row or summary prints cleanly.
    pub(crate) fn clear_progress_line(&self) {
        if self.live_progress {
            let mut out = io::stdout().lock();
            let _ = write!(out, "\r\x1b[2K");
            let _ = out.flush();
        }
    }

    /// Draws the live progress bar in-place on the current terminal line.
    pub(crate) fn draw_live_progress(&self, snap: &ProgressSnapshot, tick: usize) {
        if !self.live_progress {
            return;
        }
        let line = self.format_progress_line(snap, false, tick);
        let mut out = io::stdout().lock();
        let _ = write!(out, "\r\x1b[2K{line}");
        let _ = out.flush();
    }

    /// Prints the table header tailored to the active generation mode.
    pub(crate) fn print_table_header(&self, mode: &GenerationMode, show_passphrase: bool) {
        match mode {
            GenerationMode::Mnemonic { .. } => {
                if show_passphrase {
                    println!(
                        "{}  {}  {}  {}  {}",
                        self.bold(&format!("{:<4}", "#")),
                        self.bold(&format!("{:<42}", "Address")),
                        self.bold(&format!("{:<12}", "Passphrase")),
                        self.bold(&format!("{:<16}", "Path")),
                        self.bold("Seed Phrase"),
                    );
                    println!(
                        "{}",
                        self.dim(&format!(
                            "{}  {}  {}  {}  {}",
                            "-".repeat(4),
                            "-".repeat(42),
                            "-".repeat(12),
                            "-".repeat(16),
                            "-".repeat(48),
                        ))
                    );
                } else {
                    println!(
                        "{}  {}  {}  {}",
                        self.bold(&format!("{:<4}", "#")),
                        self.bold(&format!("{:<42}", "Address")),
                        self.bold(&format!("{:<16}", "Path")),
                        self.bold("Seed Phrase"),
                    );
                    println!(
                        "{}",
                        self.dim(&format!(
                            "{}  {}  {}  {}",
                            "-".repeat(4),
                            "-".repeat(42),
                            "-".repeat(16),
                            "-".repeat(48),
                        ))
                    );
                }
            }
            GenerationMode::PrivateKeyOnly => {
                println!(
                    "{}  {}  {}",
                    self.bold(&format!("{:<4}", "#")),
                    self.bold(&format!("{:<42}", "Address")),
                    self.bold("Private Key"),
                );
                println!(
                    "{}",
                    self.dim(&format!(
                        "{}  {}  {}",
                        "-".repeat(4),
                        "-".repeat(42),
                        "-".repeat(64),
                    ))
                );
            }
            GenerationMode::Create2 { .. } => {
                println!(
                    "{}  {}  {}  {}",
                    self.bold(&format!("{:<4}", "#")),
                    self.bold(&format!("{:<42}", "Address")),
                    self.bold(&format!("{:<66}", "CREATE2 Salt")),
                    self.bold("Deployer"),
                );
                println!(
                    "{}",
                    self.dim(&format!(
                        "{}  {}  {}  {}",
                        "-".repeat(4),
                        "-".repeat(42),
                        "-".repeat(66),
                        "-".repeat(42),
                    ))
                );
            }
        }
    }

    /// Prints a single verified wallet match as an aligned, color-highlighted table row.
    pub(crate) fn print_match_row(
        &self,
        index: u64,
        wallet: &Wallet,
        spec: &VanitySpec,
        show_passphrase: bool,
        no_print_secrets: bool,
    ) {
        let idx_col = self.dim(&format!("{index:<4}"));
        let addr_col = self.highlight_address(&wallet.checksum_address, spec);

        if wallet.is_create2() {
            let salt_col = if no_print_secrets {
                self.yellow(&format!("{:<66}", "[secrets hidden]"))
            } else {
                format!("0x{:<64}", wallet.private_key)
            };
            let deployer_raw = wallet
                .hd_path
                .as_deref()
                .map(|s| s.strip_prefix("create2:").unwrap_or(s))
                .unwrap_or("-");
            println!(
                "{idx_col}  {addr_col}  {salt_col}  {}",
                self.cyan(deployer_raw)
            );
            return;
        }

        match &wallet.mnemonic {
            Some(seed) => {
                let path = wallet.hd_path.as_deref().unwrap_or("-");
                let secret_col = if no_print_secrets {
                    self.yellow("[secrets hidden]")
                } else {
                    seed.clone()
                };
                if show_passphrase {
                    let pass = if no_print_secrets {
                        "[hidden]"
                    } else {
                        wallet.passphrase.as_deref().unwrap_or("-")
                    };
                    println!(
                        "{idx_col}  {addr_col}  {}  {}  {secret_col}",
                        self.cyan(&format!("{pass:<12}")),
                        self.dim(&format!("{path:<16}")),
                    );
                } else {
                    println!(
                        "{idx_col}  {addr_col}  {}  {secret_col}",
                        self.dim(&format!("{path:<16}")),
                    );
                }
            }
            None => {
                let secret_col = if no_print_secrets {
                    self.yellow("[secrets hidden]")
                } else {
                    wallet.private_key.clone()
                };
                println!("{idx_col}  {addr_col}  {secret_col}");
            }
        }
    }

    /// Highlights matched prefix and suffix spans inside an EIP-55 address when colors are enabled.
    pub(crate) fn highlight_address(&self, checksum_addr: &str, spec: &VanitySpec) -> String {
        if !self.color {
            return format!("{checksum_addr:<42}");
        }
        let body = checksum_addr.strip_prefix("0x").unwrap_or(checksum_addr);
        if body.len() != 40 {
            return self.green(checksum_addr);
        }

        let (prefix_len, suffix_len) = matched_affix_lengths(body, spec);
        let p_end = prefix_len.min(40);
        let s_start = 40usize.saturating_sub(suffix_len).max(p_end);

        let mut out = String::with_capacity(72);
        out.push_str(&self.dim("0x"));
        if p_end > 0 {
            out.push_str(&self.bold_yellow(&body[..p_end]));
        }
        if s_start > p_end {
            out.push_str(&self.green(&body[p_end..s_start]));
        }
        if s_start < 40 {
            out.push_str(&self.bold_yellow(&body[s_start..]));
        }
        out
    }

    /// Prints the final completed progress bar and aligned throughput summary block.
    pub(crate) fn print_summary(&self, snap: &ProgressSnapshot, had_table_rows: bool) {
        if had_table_rows {
            println!();
        }
        let final_bar = self.format_progress_line(snap, true, 0);
        println!("{final_bar}");
        println!();

        let rate_exact = format!(
            "{} w/s ({})",
            format_f64_commas(snap.rate_per_sec),
            format_rate_compact(snap.rate_per_sec)
        );
        println!(
            "{} {}",
            self.dim("Resolved Speed :"),
            self.bold_yellow(&rate_exact)
        );
        println!(
            "{} {}",
            self.dim("Total Duration :"),
            self.bold(&format_elapsed(snap.elapsed_secs))
        );
        println!(
            "{} {}",
            self.dim("Total Checked  :"),
            self.bold(&format_u64_commas(snap.checked))
        );
        println!(
            "{} {}",
            self.dim("Total Matched  :"),
            self.bold_green(&format_u64_commas(snap.matched))
        );
    }
}

/// Builds a concise human-readable description of the active generation mode.
pub(crate) fn describe_mode(mode: &GenerationMode) -> String {
    match mode {
        GenerationMode::Mnemonic {
            bits,
            passphrases,
            hd_path,
        } => {
            let words = bits.word_count();
            let non_empty_count = passphrases.iter().filter(|p| !p.is_empty()).count();
            let pass_note = if non_empty_count == 0 {
                String::new()
            } else {
                format!(", {non_empty_count} passphrase(s)")
            };
            format!("Mode 1 (BIP-39 {words}-word Mnemonic, {hd_path}{pass_note})")
        }
        GenerationMode::PrivateKeyOnly => {
            "Mode 2 (Direct 256-bit secp256k1 Private Key)".to_owned()
        }
        GenerationMode::Create2 { .. } => "Mode 3 (EIP-1014 CREATE2 Deterministic Salt)".to_owned(),
    }
}

/// Builds a concise description of the active vanity filter rules and limit/duration.
pub(crate) fn describe_filter(
    spec: &VanitySpec,
    limit: Option<u64>,
    duration: Option<u64>,
) -> String {
    let mut parts = Vec::new();
    if !spec.prefix.trim().is_empty() {
        parts.push(format!("prefix={}", spec.prefix.trim()));
    }
    if !spec.suffix.trim().is_empty() {
        parts.push(format!("suffix={}", spec.suffix.trim()));
    }
    if !spec.rules.is_empty() {
        parts.push(format!("pairs={}", spec.rules.len()));
    }
    if !spec.contains.is_empty() {
        let mode = if spec.contains_mode == ecclesia_vanity_core::ContainsMode::All {
            "strict"
        } else {
            "any"
        };
        parts.push(format!("contains={} ({mode})", spec.contains.join(",")));
    }
    if !spec.regex_patterns.is_empty() {
        parts.push(format!(
            "regex={} ({})",
            spec.regex_patterns.len(),
            spec.regex_engine.short_label()
        ));
    }
    if spec.case_sensitive_hex || spec.regex_case_sensitive {
        parts.push("EIP-55 case-sensitive".to_owned());
    }
    if parts.is_empty() {
        parts.push("any address".to_owned());
    }
    if let Some(lim) = limit {
        parts.push(format!("limit={}", format_u64_commas(lim)));
    } else {
        parts.push("limit=unlimited".to_owned());
    }
    if let Some(dur) = duration {
        parts.push(format!("duration={dur}s"));
    }
    parts.join(" | ")
}

/// Builds a concise description of the storage policy.
pub(crate) fn describe_storage(run_mode: RunMode, db_display: &str, encrypted: bool) -> String {
    match run_mode {
        RunMode::DryRun => "Dry-Run Benchmark (no matches printed or persisted)".to_owned(),
        RunMode::MemoryOnly => "Memory-Only (RAM only, zero disk writes)".to_owned(),
        RunMode::Live => {
            if encrypted {
                format!("Encrypted SQLite Vault ({db_display}, Argon2id + AES-256-GCM)")
            } else {
                format!("SQLite Vault ({db_display})")
            }
        }
    }
}

/// Formats an unsigned integer with thousands commas (for example, `1897922560` -> `1,897,922,560`).
pub(crate) fn format_u64_commas(value: u64) -> String {
    let digits = value.to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Formats a floating-point number with two decimals and thousands commas.
pub(crate) fn format_f64_commas(value: f64) -> String {
    let safe = if value.is_finite() && value >= 0.0 {
        value
    } else {
        0.0
    };
    let fixed = format!("{safe:.2}");
    match fixed.split_once('.') {
        Some((int_part, frac_part)) => {
            let int_val = int_part.parse::<u64>().unwrap_or(0);
            format!("{}.{frac_part}", format_u64_commas(int_val))
        }
        None => fixed,
    }
}

/// Formats wallets-per-second concisely (`373.44M w/s`, `146.47K w/s`, `2,680.3 w/s`).
pub(crate) fn format_rate_compact(rate: f64) -> String {
    if !rate.is_finite() || rate <= 0.0 {
        return "0.0 w/s".to_owned();
    }
    if rate >= 1_000_000_000.0 {
        format!("{:.2}B w/s", rate / 1_000_000_000.0)
    } else if rate >= 1_000_000.0 {
        format!("{:.2}M w/s", rate / 1_000_000.0)
    } else if rate >= 1_000.0 {
        format!("{:.2}K w/s", rate / 1_000.0)
    } else {
        format!("{rate:.1} w/s")
    }
}

/// Formats elapsed seconds concisely (`0.16s`, `12.64s`, `02m 15.4s`, `1h 04m 12s`).
pub(crate) fn format_elapsed(secs: f64) -> String {
    let s = if secs.is_finite() && secs >= 0.0 {
        secs
    } else {
        0.0
    };
    if s < 60.0 {
        format!("{s:.2}s")
    } else if s < 3600.0 {
        let mins = (s / 60.0).floor() as u64;
        let rem = s - (mins as f64 * 60.0);
        format!("{mins:02}m {rem:04.1}s")
    } else {
        let total = s.floor() as u64;
        let hrs = total / 3600;
        let mins = (total % 3600) / 60;
        let rem = total % 60;
        format!("{hrs}h {mins:02}m {rem:02}s")
    }
}

/// Returns the longest matching `(prefix_len, suffix_len)` in the 40-char address body for
/// terminal highlighting.
fn matched_affix_lengths(body: &str, spec: &VanitySpec) -> (usize, usize) {
    let mut best_p = 0usize;
    let mut best_s = 0usize;

    let mut check_pair = |prefixes_csv: &str, suffixes_csv: &str| {
        let p_items: Vec<&str> = prefixes_csv
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        let s_items: Vec<&str> = suffixes_csv
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();

        let matched_p = if p_items.is_empty() {
            Some(0)
        } else {
            p_items
                .iter()
                .filter_map(|raw| {
                    let norm = raw
                        .strip_prefix("0x")
                        .or_else(|| raw.strip_prefix("0X"))
                        .unwrap_or(raw);
                    if matches_prefix(body, norm, spec.case_sensitive_hex) {
                        Some(norm.len())
                    } else {
                        None
                    }
                })
                .max()
        };

        let matched_s = if s_items.is_empty() {
            Some(0)
        } else {
            s_items
                .iter()
                .filter_map(|raw| {
                    let norm = raw
                        .strip_prefix("0x")
                        .or_else(|| raw.strip_prefix("0X"))
                        .unwrap_or(raw);
                    if matches_suffix(body, norm, spec.case_sensitive_hex) {
                        Some(norm.len())
                    } else {
                        None
                    }
                })
                .max()
        };

        if let (Some(p), Some(s)) = (matched_p, matched_s) {
            best_p = best_p.max(p);
            best_s = best_s.max(s);
        }
    };

    if !spec.prefix.trim().is_empty() || !spec.suffix.trim().is_empty() {
        check_pair(&spec.prefix, &spec.suffix);
    }
    for rule in &spec.rules {
        check_pair(&rule.prefixes.join(","), &rule.suffixes.join(","));
    }

    (best_p, best_s)
}

fn matches_prefix(body: &str, needle: &str, case_sensitive: bool) -> bool {
    if body.len() < needle.len() {
        return false;
    }
    let slice = &body[..needle.len()];
    if case_sensitive {
        slice == needle
    } else {
        slice.eq_ignore_ascii_case(needle)
    }
}

fn matches_suffix(body: &str, needle: &str, case_sensitive: bool) -> bool {
    if body.len() < needle.len() {
        return false;
    }
    let slice = &body[body.len() - needle.len()..];
    if case_sensitive {
        slice == needle
    } else {
        slice.eq_ignore_ascii_case(needle)
    }
}

/// Enables `ENABLE_VIRTUAL_TERMINAL_PROCESSING` on Windows stdout so classic `cmd.exe` and
/// PowerShell consoles render ANSI escape codes and `\x1b[2K` progress bar clears natively.
#[cfg(windows)]
fn enable_windows_ansi() {
    const STD_OUTPUT_HANDLE: u32 = (-11i32) as u32;
    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;

    unsafe extern "system" {
        fn GetStdHandle(n_std_handle: u32) -> isize;
        fn GetConsoleMode(h_console_handle: isize, lp_mode: *mut u32) -> i32;
        fn SetConsoleMode(h_console_handle: isize, dw_mode: u32) -> i32;
    }

    // SAFETY: Standard Win32 console handle queries on `STD_OUTPUT_HANDLE`; invalid handles
    // return `GetConsoleMode == 0` and are ignored safely.
    unsafe {
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        if handle == 0 || handle == -1 {
            return;
        }
        let mut mode: u32 = 0;
        if GetConsoleMode(handle, &mut mode) != 0 {
            let _ = SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
        }
    }
}

#[cfg(not(windows))]
fn enable_windows_ansi() {}
