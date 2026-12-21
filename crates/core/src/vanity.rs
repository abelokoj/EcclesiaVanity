//! Multi-rule vanity pattern specification, raw-byte nibble matcher, multi-engine regex support,
//! GPU filter hints, and union difficulty estimation.

use serde::{Deserialize, Serialize};

use crate::{error::CoreError, hd::format_eip55_address};

/// Maximum number of expanded `(prefix, suffix)` pairs offloaded directly to GPU `__constant` memory.
pub const MAX_GPU_PAIR_RULES: usize = 32;

/// Matching rule when multiple `contains` substrings or multiple regex patterns are specified.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ContainsMode {
    /// Address matches if it satisfies at least one of the listed patterns (logical OR).
    #[default]
    Any,
    /// Address matches only if it satisfies every listed pattern (logical AND).
    All,
}

/// Regular expression engine and syntax dialect used to evaluate regex vanity filters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RegexEngine {
    /// Rust `regex` (RE2-style finite-automaton DFA/NFA engine). Guaranteed O(n) linear time with
    /// zero catastrophic backtracking; ideal for high-throughput grinding.
    #[default]
    RustDfa,
    /// `fancy-regex` PCRE/ECMAScript-compatible backtracking engine supporting backreferences
    /// (`\1`-`\9`, e.g. `^0x([0-9a-f]{4}).*\1$`), lookaheads (`(?=...)`, `(?!...)`), and
    /// lookbehinds (`(?<=...)`, `(?<!...)`).
    PcreBackref,
    /// `fancy-regex` running in Oniguruma syntax mode (character class intersection, POSIX classes,
    /// backreferences, and lookarounds).
    Oniguruma,
}

impl RegexEngine {
    /// All supported regex engine dialects in UI display order.
    pub const ALL: [Self; 3] = [Self::RustDfa, Self::PcreBackref, Self::Oniguruma];

    /// Compact label for segmented controls.
    #[must_use]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::RustDfa => "RE2 (Fast)",
            Self::PcreBackref => "PCRE (\\1)",
            Self::Oniguruma => "Oniguruma",
        }
    }

    /// Detailed engine version and capability summary for UI tooltips and help copy.
    #[must_use]
    pub const fn detail(self) -> &'static str {
        match self {
            Self::RustDfa => {
                "Rust regex 1.13 (RE2 linear-time DFA): fastest, ReDoS-proof; no backreferences or lookarounds."
            }
            Self::PcreBackref => {
                "fancy-regex 0.20 (PCRE/JS style): supports \\1-\\9 backreferences & lookarounds (?=...) / (?!...)."
            }
            Self::Oniguruma => {
                "fancy-regex 0.20 (Oniguruma mode): Ruby/TextMate syntax, backreferences, lookarounds, class intersections."
            }
        }
    }
}

/// One independent Prefix/Suffix rule row.
///
/// Within a single rule row, an address matches when it starts with **any** prefix in `prefixes`
/// (if non-empty) **AND** ends with **any** suffix in `suffixes` (if non-empty).
/// Across multiple rule rows in [`VanitySpec::rules`], an address matches if **any** rule row
/// matches (logical OR), enabling disjoint paired targets such as
/// `(0xcccc...cccc) OR (0xaaaa...aaaa)`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PrefixSuffixRule {
    /// Hexadecimal prefixes after `0x` (each entry may also contain comma-separated prefixes).
    #[serde(default)]
    pub prefixes: Vec<String>,
    /// Hexadecimal suffixes at the end of the 40-nibble address (may also be comma-separated).
    #[serde(default)]
    pub suffixes: Vec<String>,
}

impl PrefixSuffixRule {
    /// Builds a rule row from raw comma-separated prefix and suffix strings.
    #[must_use]
    pub fn from_csv(prefix_csv: &str, suffix_csv: &str) -> Self {
        Self {
            prefixes: split_csv(prefix_csv),
            suffixes: split_csv(suffix_csv),
        }
    }

    /// Returns `true` when neither prefixes nor suffixes are populated.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.prefixes.iter().all(|s| s.trim().is_empty())
            && self.suffixes.iter().all(|s| s.trim().is_empty())
    }
}

/// Declarative vanity filter specification (case-insensitive hexadecimal without `0x` required).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VanitySpec {
    /// Legacy / primary hexadecimal prefix field (supports comma-separated prefixes).
    pub prefix: String,
    /// Legacy / primary hexadecimal suffix field (supports comma-separated suffixes).
    pub suffix: String,
    /// Additional independent `(prefixes, suffixes)` rule rows evaluated with logical OR across rows.
    pub rules: Vec<PrefixSuffixRule>,
    /// Substrings to match anywhere within the 40-nibble address.
    pub contains: Vec<String>,
    /// Whether `contains` matches any substring or requires all substrings.
    pub contains_mode: ContainsMode,
    /// Legacy single regular expression pattern (combined with `regex_patterns`).
    pub regex_pattern: Option<String>,
    /// Multiple regular expression patterns evaluated according to `regex_mode` and `regex_engine`.
    pub regex_patterns: Vec<String>,
    /// Whether multiple regex patterns match ANY single pattern (OR) or require ALL patterns (AND).
    pub regex_mode: ContainsMode,
    /// Regular expression engine/dialect (`RustDfa`, `PcreBackref`, or `Oniguruma`).
    pub regex_engine: RegexEngine,
    /// When `true`, regex patterns match case-sensitively against the EIP-55 checksummed address.
    pub regex_case_sensitive: bool,
    /// When `true`, prefix, suffix, and contains hex rules enforce exact EIP-55 mixed casing
    /// (e.g., `0xDeadBeef` matches uppercase `D`/`B` and lowercase `e`/`a`/`d`/`e`/`e`/`f`).
    pub case_sensitive_hex: bool,
}

/// One concrete `(prefix, suffix)` nibble pair suitable for direct GPU evaluation.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GpuPairHint {
    /// Required prefix nibbles (`0..16`, length `<= 40`).
    pub prefix: Vec<u8>,
    /// Required suffix nibbles (`0..16`, length `<= 40`).
    pub suffix: Vec<u8>,
}

/// Compact nibble-level filter hints suitable for GPU kernel pre-filtering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuFilterHints {
    /// Primary/common prefix nibbles (`0..16`, length `<= 40`) kept for single-rule callers.
    pub prefix: Vec<u8>,
    /// Primary/common suffix nibbles (`0..16`, length `<= 40`) kept for single-rule callers.
    pub suffix: Vec<u8>,
    /// Up to [`MAX_GPU_PAIR_RULES`] concrete `(prefix, suffix)` pairs checked with OR on GPU.
    pub pairs: Vec<GpuPairHint>,
    /// Up to 8 `contains` nibble patterns (each length `<= 40`).
    pub contains: Vec<Vec<u8>>,
    /// Matching mode for `contains`.
    pub contains_mode: ContainsMode,
    /// Whether the GPU hints capture the complete filter (false when any regex or >32 pairs exist).
    pub exact: bool,
}

/// Statistical difficulty estimate for a compiled vanity filter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DifficultyEstimate {
    /// Expected number of random addresses required for one match (`>= 1.0`).
    pub expected_attempts: f64,
    /// Effective minimum fixed hexadecimal nibbles constrained by prefix/suffix pairs.
    pub fixed_nibbles: usize,
    /// Total number of active expanded `(prefix, suffix)` rule pairs.
    pub active_pairs: usize,
    /// Whether the estimate is a lower bound because a general regex or multi-contains rule is active.
    pub is_lower_bound: bool,
}

impl DifficultyEstimate {
    /// Computes estimated seconds to find `count` matches at `keys_per_sec`.
    #[must_use]
    pub fn eta_seconds(self, keys_per_sec: f64, count: u64) -> Option<f64> {
        if !keys_per_sec.is_finite() || keys_per_sec <= 0.0 || count == 0 {
            return None;
        }
        Some((self.expected_attempts * (count as f64)) / keys_per_sec)
    }
}

#[derive(Debug, Clone)]
struct CompiledPairRule {
    prefixes: Vec<Vec<u8>>,
    suffixes: Vec<Vec<u8>>,
    /// Exact mixed-case ASCII hex strings (without `0x`) checked against EIP-55 when enabled.
    eip55_prefixes: Vec<String>,
    /// Exact mixed-case ASCII hex suffixes checked against EIP-55 when enabled.
    eip55_suffixes: Vec<String>,
}

impl CompiledPairRule {
    #[inline]
    fn matches(&self, addr: &[u8; 20]) -> bool {
        let p_ok =
            self.prefixes.is_empty() || self.prefixes.iter().any(|p| matches_prefix(addr, p));
        if !p_ok {
            return false;
        }
        self.suffixes.is_empty() || self.suffixes.iter().any(|s| matches_suffix(addr, s))
    }

    #[inline]
    fn matches_eip55(&self, eip55_body: &str) -> bool {
        let p_ok = self.eip55_prefixes.is_empty()
            || self
                .eip55_prefixes
                .iter()
                .any(|p| eip55_body.starts_with(p.as_str()));
        if !p_ok {
            return false;
        }
        self.eip55_suffixes.is_empty()
            || self
                .eip55_suffixes
                .iter()
                .any(|s| eip55_body.ends_with(s.as_str()))
    }
}

#[derive(Debug, Clone)]
enum CompiledRegexImpl {
    RustDfa(regex::Regex),
    Fancy(Box<fancy_regex::Regex>),
}

impl CompiledRegexImpl {
    fn is_match(&self, target: &str) -> bool {
        match self {
            Self::RustDfa(re) => re.is_match(target),
            Self::Fancy(re) => re.is_match(target).unwrap_or(false),
        }
    }
}

#[derive(Debug, Clone)]
struct CompiledRegexEntry {
    matcher: CompiledRegexImpl,
    expects_0x: bool,
}

/// Compiled high-speed vanity filter operating directly on raw 20-byte Ethereum addresses.
#[derive(Debug, Clone)]
pub struct CompiledFilter {
    pair_rules: Vec<CompiledPairRule>,
    contains_ascii: Vec<Vec<u8>>,
    contains_eip55: Vec<String>,
    contains_nibbles: Vec<Vec<u8>>,
    contains_mode: ContainsMode,
    regexes: Vec<CompiledRegexEntry>,
    regex_mode: ContainsMode,
    regex_case_sensitive: bool,
    case_sensitive_hex: bool,
    gpu_hints: GpuFilterHints,
    difficulty: DifficultyEstimate,
}

impl CompiledFilter {
    /// Validates and compiles a [`VanitySpec`].
    pub fn compile(spec: &VanitySpec) -> Result<Self, CoreError> {
        // 1. Collect and compile all Prefix/Suffix rule rows (legacy primary fields + extra rows).
        let mut raw_rules = Vec::new();
        let primary = PrefixSuffixRule::from_csv(&spec.prefix, &spec.suffix);
        if !primary.is_empty() {
            raw_rules.push(primary);
        }
        for rule in &spec.rules {
            if !rule.is_empty() {
                raw_rules.push(rule.clone());
            }
        }

        let mut pair_rules = Vec::with_capacity(raw_rules.len());
        let mut expanded_pairs: Vec<GpuPairHint> = Vec::new();
        let mut expanded_alpha_counts: Vec<usize> = Vec::new();
        let mut pair_expansion_overflow = false;

        for raw in &raw_rules {
            let (prefixes, eip55_prefixes) = parse_hex_list_with_case("prefix", &raw.prefixes)?;
            let (suffixes, eip55_suffixes) = parse_hex_list_with_case("suffix", &raw.suffixes)?;
            if prefixes.is_empty() && suffixes.is_empty() {
                continue;
            }

            // Validate every prefix + suffix pair fits within the 40-nibble Ethereum address.
            for p in &prefixes {
                for s in &suffixes {
                    if p.len() + s.len() > 40 {
                        return Err(CoreError::InvalidHexFilter {
                            field: "prefix+suffix",
                            value: format!("{} + {}", nibbles_to_hex(p), nibbles_to_hex(s)),
                        });
                    }
                }
            }

            // Expand Cartesian pairs for exact difficulty estimation and GPU offloading.
            let p_iter: Vec<(Vec<u8>, usize)> = if prefixes.is_empty() {
                vec![(Vec::new(), 0)]
            } else {
                prefixes
                    .iter()
                    .zip(eip55_prefixes.iter())
                    .map(|(nibs, raw_s)| (nibs.clone(), count_alpha_hex(raw_s)))
                    .collect()
            };
            let s_iter: Vec<(Vec<u8>, usize)> = if suffixes.is_empty() {
                vec![(Vec::new(), 0)]
            } else {
                suffixes
                    .iter()
                    .zip(eip55_suffixes.iter())
                    .map(|(nibs, raw_s)| (nibs.clone(), count_alpha_hex(raw_s)))
                    .collect()
            };
            for (p, p_alpha) in &p_iter {
                for (s, s_alpha) in &s_iter {
                    let candidate = GpuPairHint {
                        prefix: p.clone(),
                        suffix: s.clone(),
                    };
                    if !expanded_pairs.contains(&candidate) {
                        if expanded_pairs.len() < 1024 {
                            expanded_pairs.push(candidate);
                            expanded_alpha_counts.push(p_alpha + s_alpha);
                        } else {
                            pair_expansion_overflow = true;
                        }
                    }
                }
            }

            pair_rules.push(CompiledPairRule {
                prefixes,
                suffixes,
                eip55_prefixes,
                eip55_suffixes,
            });
        }

        // 2. Compile `contains` substrings.
        let mut contains_ascii = Vec::new();
        let mut contains_eip55 = Vec::new();
        let mut contains_nibbles = Vec::new();
        for item in &spec.contains {
            for part in item.split([',', ';']) {
                let trimmed = part.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let (nibbles, stripped_case) = parse_hex_nibbles_with_case("contains", trimmed)?;
                if nibbles.is_empty() {
                    continue;
                }
                if spec.case_sensitive_hex {
                    if !contains_eip55.contains(&stripped_case) {
                        let ascii: Vec<u8> = nibbles.iter().map(|&n| nibble_to_ascii(n)).collect();
                        contains_nibbles.push(nibbles);
                        contains_ascii.push(ascii);
                        contains_eip55.push(stripped_case);
                    }
                } else if !contains_nibbles.contains(&nibbles) {
                    let ascii: Vec<u8> = nibbles.iter().map(|&n| nibble_to_ascii(n)).collect();
                    contains_nibbles.push(nibbles);
                    contains_ascii.push(ascii);
                    contains_eip55.push(stripped_case);
                }
            }
        }

        // 3. Collect and compile all regex patterns using the chosen engine & case sensitivity.
        let mut raw_regexes: Vec<&str> = Vec::new();
        if let Some(pat) = spec.regex_pattern.as_deref().map(str::trim)
            && !pat.is_empty()
        {
            raw_regexes.push(pat);
        }
        for pat in &spec.regex_patterns {
            let trimmed = pat.trim();
            if !trimmed.is_empty() {
                raw_regexes.push(trimmed);
            }
        }

        let mut regexes = Vec::with_capacity(raw_regexes.len());
        let mut regex_hints: Vec<GpuPairHint> = Vec::new();
        for pat in &raw_regexes {
            let matcher = compile_regex(pat, spec.regex_engine, spec.regex_case_sensitive)?;
            let expects_0x = pat.contains("0x") || pat.contains("0X");
            let (p_hint, s_hint) = extract_regex_hex_hints(pat);
            regex_hints.push(GpuPairHint {
                prefix: p_hint,
                suffix: s_hint,
            });
            regexes.push(CompiledRegexEntry {
                matcher,
                expects_0x,
            });
        }

        // 4. Build sound GPU pre-filter hints (up to MAX_GPU_PAIR_RULES concrete pairs).
        let (gpu_pairs, pairs_exact) = build_gpu_pair_hints(
            &expanded_pairs,
            pair_expansion_overflow,
            &regex_hints,
            spec.regex_mode,
        );
        let (legacy_prefix, legacy_suffix) = if gpu_pairs.len() == 1 {
            (gpu_pairs[0].prefix.clone(), gpu_pairs[0].suffix.clone())
        } else if gpu_pairs.len() > 1 {
            (
                longest_common_prefix(&gpu_pairs),
                longest_common_suffix(&gpu_pairs),
            )
        } else {
            (Vec::new(), Vec::new())
        };

        let exact = pairs_exact
            && regexes.is_empty()
            && contains_nibbles.len() <= 8
            && !spec.case_sensitive_hex;
        let gpu_hints = GpuFilterHints {
            prefix: legacy_prefix,
            suffix: legacy_suffix,
            pairs: gpu_pairs,
            contains: contains_nibbles.iter().take(8).cloned().collect(),
            contains_mode: spec.contains_mode,
            exact,
        };

        let contains_alpha: Vec<usize> =
            contains_eip55.iter().map(|s| count_alpha_hex(s)).collect();
        let difficulty = compute_difficulty(
            &expanded_pairs,
            &expanded_alpha_counts,
            &contains_nibbles,
            &contains_alpha,
            spec.contains_mode,
            spec.case_sensitive_hex,
            !regexes.is_empty(),
            pair_expansion_overflow,
        );

        Ok(Self {
            pair_rules,
            contains_ascii,
            contains_eip55,
            contains_nibbles,
            contains_mode: spec.contains_mode,
            regexes,
            regex_mode: spec.regex_mode,
            regex_case_sensitive: spec.regex_case_sensitive,
            case_sensitive_hex: spec.case_sensitive_hex,
            gpu_hints,
            difficulty,
        })
    }

    /// Returns `true` if no prefix, suffix, contains, or regex constraints are active.
    #[must_use]
    pub fn is_unconstrained(&self) -> bool {
        self.pair_rules.is_empty() && self.contains_ascii.is_empty() && self.regexes.is_empty()
    }

    /// Returns compact nibble hints for GPU kernel pre-filtering.
    #[must_use]
    pub fn gpu_hints(&self) -> &GpuFilterHints {
        &self.gpu_hints
    }

    /// Returns the statistical difficulty estimate for this filter.
    #[must_use]
    pub fn difficulty(&self) -> DifficultyEstimate {
        self.difficulty
    }

    /// Evaluates the filter directly against a raw 20-byte Ethereum address.
    #[inline]
    #[must_use]
    pub fn matches_raw_bytes(&self, addr: &[u8; 20]) -> bool {
        if !self.pair_rules.is_empty() && !self.pair_rules.iter().any(|rule| rule.matches(addr)) {
            return false;
        }
        if !self.case_sensitive_hex && self.contains_ascii.is_empty() && self.regexes.is_empty() {
            return true;
        }

        let need_eip55 =
            self.case_sensitive_hex || (!self.regexes.is_empty() && self.regex_case_sensitive);
        let eip55_owned = if need_eip55 {
            Some(format_eip55_address(addr))
        } else {
            None
        };

        if self.case_sensitive_hex
            && let Some(ref eip55) = eip55_owned
        {
            let eip55_body = eip55.strip_prefix("0x").unwrap_or(eip55.as_str());
            if !self.pair_rules.is_empty()
                && !self
                    .pair_rules
                    .iter()
                    .any(|rule| rule.matches_eip55(eip55_body))
            {
                return false;
            }
            if !self.contains_eip55.is_empty() {
                let matched = match self.contains_mode {
                    ContainsMode::Any => self
                        .contains_eip55
                        .iter()
                        .any(|needle| eip55_body.contains(needle.as_str())),
                    ContainsMode::All => self
                        .contains_eip55
                        .iter()
                        .all(|needle| eip55_body.contains(needle.as_str())),
                };
                if !matched {
                    return false;
                }
            }
            if self.regexes.is_empty() {
                return true;
            }
        }

        let mut hex_buf = [0u8; 42];
        hex_buf[0] = b'0';
        hex_buf[1] = b'x';
        encode_addr_hex(addr, &mut hex_buf[2..42]);
        let body = &hex_buf[2..42];

        if !self.case_sensitive_hex && !self.contains_ascii.is_empty() {
            let matched = match self.contains_mode {
                ContainsMode::Any => self
                    .contains_ascii
                    .iter()
                    .any(|needle| contains_subslice(body, needle)),
                ContainsMode::All => self
                    .contains_ascii
                    .iter()
                    .all(|needle| contains_subslice(body, needle)),
            };
            if !matched {
                return false;
            }
        }

        if !self.regexes.is_empty() {
            let lower_full = std::str::from_utf8(&hex_buf).unwrap_or("");
            let lower_body = std::str::from_utf8(body).unwrap_or("");

            let check_one = |entry: &CompiledRegexEntry| -> bool {
                let target = if self.regex_case_sensitive
                    && let Some(ref eip55) = eip55_owned
                {
                    if entry.expects_0x {
                        eip55.as_str()
                    } else {
                        eip55.strip_prefix("0x").unwrap_or(eip55.as_str())
                    }
                } else if entry.expects_0x {
                    lower_full
                } else {
                    lower_body
                };
                entry.matcher.is_match(target)
            };

            let regex_ok = match self.regex_mode {
                ContainsMode::Any => self.regexes.iter().any(check_one),
                ContainsMode::All => self.regexes.iter().all(check_one),
            };
            if !regex_ok {
                return false;
            }
        }

        true
    }

    /// Evaluates the filter against a hex address string (with or without leading `0x`).
    #[must_use]
    pub fn matches_hex_str(&self, hex_addr: &str) -> bool {
        let stripped = hex_addr
            .trim()
            .strip_prefix("0x")
            .or_else(|| hex_addr.trim().strip_prefix("0X"))
            .unwrap_or(hex_addr.trim());
        let mut raw = [0u8; 20];
        if hex::decode_to_slice(stripped, &mut raw).is_err() {
            return false;
        }
        self.matches_raw_bytes(&raw)
    }

    /// Returns the compiled contains nibble slices.
    #[must_use]
    pub fn contains_nibbles(&self) -> &[Vec<u8>] {
        &self.contains_nibbles
    }
}

fn split_csv(raw: &str) -> Vec<String> {
    raw.split([',', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

fn compile_regex(
    pat: &str,
    engine: RegexEngine,
    case_sensitive: bool,
) -> Result<CompiledRegexImpl, CoreError> {
    match engine {
        RegexEngine::RustDfa => {
            let re = regex::RegexBuilder::new(pat)
                .case_insensitive(!case_sensitive)
                .build()?;
            Ok(CompiledRegexImpl::RustDfa(re))
        }
        RegexEngine::PcreBackref => {
            let re = fancy_regex::RegexBuilder::new(pat)
                .case_insensitive(!case_sensitive)
                .backtrack_limit(100_000)
                .build()
                .map_err(Box::new)?;
            Ok(CompiledRegexImpl::Fancy(Box::new(re)))
        }
        RegexEngine::Oniguruma => {
            let re = fancy_regex::RegexBuilder::new(pat)
                .case_insensitive(!case_sensitive)
                .oniguruma_mode(true)
                .backtrack_limit(100_000)
                .build()
                .map_err(Box::new)?;
            Ok(CompiledRegexImpl::Fancy(Box::new(re)))
        }
    }
}

fn build_gpu_pair_hints(
    expanded_pairs: &[GpuPairHint],
    pair_overflow: bool,
    regex_hints: &[GpuPairHint],
    regex_mode: ContainsMode,
) -> (Vec<GpuPairHint>, bool) {
    // 1. Explicit prefix/suffix rule pairs take precedence when present.
    if !expanded_pairs.is_empty() {
        if !pair_overflow && expanded_pairs.len() <= MAX_GPU_PAIR_RULES {
            // If there is exactly 1 pair and a single regex (or ALL regexes) gives an even tighter
            // prefix/suffix hint, refine that pair conservatively.
            if expanded_pairs.len() == 1
                && !regex_hints.is_empty()
                && (regex_hints.len() == 1 || regex_mode == ContainsMode::All)
            {
                let mut refined = expanded_pairs[0].clone();
                for rh in regex_hints {
                    if rh.prefix.len() > refined.prefix.len() {
                        refined.prefix = rh.prefix.clone();
                    }
                    if rh.suffix.len() > refined.suffix.len() {
                        refined.suffix = rh.suffix.clone();
                    }
                }
                if refined.prefix.len() + refined.suffix.len() <= 40 {
                    return (vec![refined], true);
                }
            }
            return (expanded_pairs.to_vec(), true);
        }
        // More than MAX_GPU_PAIR_RULES expanded pairs: keep longest common prefix/suffix on GPU
        // and let CPU run exact verification over all rules.
        let lcp = longest_common_prefix(expanded_pairs);
        let lcs = longest_common_suffix(expanded_pairs);
        if lcp.is_empty() && lcs.is_empty() {
            return (Vec::new(), false);
        }
        return (
            vec![GpuPairHint {
                prefix: lcp,
                suffix: lcs,
            }],
            false,
        );
    }

    // 2. No explicit prefix/suffix rules: extract sound literal hints from regex patterns.
    if regex_hints.is_empty() {
        return (Vec::new(), true);
    }

    match regex_mode {
        ContainsMode::All => {
            let mut best_p = Vec::new();
            let mut best_s = Vec::new();
            for h in regex_hints {
                if h.prefix.len() > best_p.len() {
                    best_p = h.prefix.clone();
                }
                if h.suffix.len() > best_s.len() {
                    best_s = h.suffix.clone();
                }
            }
            if best_p.len() + best_s.len() > 40 {
                best_s.clear();
            }
            if best_p.is_empty() && best_s.is_empty() {
                (Vec::new(), false)
            } else {
                (
                    vec![GpuPairHint {
                        prefix: best_p,
                        suffix: best_s,
                    }],
                    false,
                )
            }
        }
        ContainsMode::Any => {
            // In OR mode, we can only filter on GPU if EVERY regex produced a non-empty literal
            // prefix or suffix hint; otherwise an unconstrained regex could match anything.
            if regex_hints.len() <= MAX_GPU_PAIR_RULES
                && regex_hints
                    .iter()
                    .all(|h| !h.prefix.is_empty() || !h.suffix.is_empty())
            {
                (regex_hints.to_vec(), false)
            } else {
                (Vec::new(), false)
            }
        }
    }
}

fn longest_common_prefix(pairs: &[GpuPairHint]) -> Vec<u8> {
    let Some(first) = pairs.first() else {
        return Vec::new();
    };
    let mut len = first.prefix.len();
    for pair in &pairs[1..] {
        len = len.min(pair.prefix.len());
        let mut i = 0;
        while i < len && first.prefix[i] == pair.prefix[i] {
            i += 1;
        }
        len = i;
        if len == 0 {
            break;
        }
    }
    first.prefix[..len].to_vec()
}

fn longest_common_suffix(pairs: &[GpuPairHint]) -> Vec<u8> {
    let Some(first) = pairs.first() else {
        return Vec::new();
    };
    let mut len = first.suffix.len();
    for pair in &pairs[1..] {
        len = len.min(pair.suffix.len());
        let mut matched = 0;
        while matched < len
            && first.suffix[first.suffix.len() - 1 - matched]
                == pair.suffix[pair.suffix.len() - 1 - matched]
        {
            matched += 1;
        }
        len = matched;
        if len == 0 {
            break;
        }
    }
    first.suffix[first.suffix.len() - len..].to_vec()
}

fn count_alpha_hex(s: &str) -> usize {
    s.bytes()
        .filter(|b| matches!(b, b'a'..=b'f' | b'A'..=b'F'))
        .count()
}

fn parse_hex_list_with_case(
    field: &'static str,
    raw_items: &[String],
) -> Result<(Vec<Vec<u8>>, Vec<String>), CoreError> {
    let mut nibbles_out = Vec::new();
    let mut case_out = Vec::new();
    for item in raw_items {
        for part in item.split([',', ';']) {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            let (nibbles, cased) = parse_hex_nibbles_with_case(field, trimmed)?;
            if !nibbles.is_empty() && !case_out.contains(&cased) {
                nibbles_out.push(nibbles);
                case_out.push(cased);
            }
        }
    }
    Ok((nibbles_out, case_out))
}

fn parse_hex_nibbles_with_case(
    field: &'static str,
    raw: &str,
) -> Result<(Vec<u8>, String), CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok((Vec::new(), String::new()));
    }
    let stripped = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    let nibbles = parse_hex_nibbles(field, raw)?;
    Ok((nibbles, stripped.to_owned()))
}

/// Parses an optional-`0x` hex string into nibbles `0..16`, validating length `<= 40`.
pub(crate) fn parse_hex_nibbles(field: &'static str, raw: &str) -> Result<Vec<u8>, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let stripped = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    if stripped.len() > 40 {
        return Err(CoreError::InvalidHexFilter {
            field,
            value: raw.to_owned(),
        });
    }
    let mut out = Vec::with_capacity(stripped.len());
    for byte in stripped.bytes() {
        let nibble = match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            b'A'..=b'F' => byte - b'A' + 10,
            _ => {
                return Err(CoreError::InvalidHexFilter {
                    field,
                    value: raw.to_owned(),
                });
            }
        };
        out.push(nibble);
    }
    Ok(out)
}

fn nibbles_to_hex(nibbles: &[u8]) -> String {
    nibbles
        .iter()
        .map(|&n| nibble_to_ascii(n) as char)
        .collect()
}

#[inline]
fn matches_prefix(addr: &[u8; 20], prefix: &[u8]) -> bool {
    for (idx, &expected) in prefix.iter().enumerate() {
        let byte = addr[idx >> 1];
        let actual = if (idx & 1) == 0 {
            byte >> 4
        } else {
            byte & 0x0F
        };
        if actual != expected {
            return false;
        }
    }
    true
}

#[inline]
fn matches_suffix(addr: &[u8; 20], suffix: &[u8]) -> bool {
    let start = 40 - suffix.len();
    for (offset, &expected) in suffix.iter().enumerate() {
        let pos = start + offset;
        let byte = addr[pos >> 1];
        let actual = if (pos & 1) == 0 {
            byte >> 4
        } else {
            byte & 0x0F
        };
        if actual != expected {
            return false;
        }
    }
    true
}

#[inline]
fn nibble_to_ascii(n: u8) -> u8 {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    HEX[(n & 0x0F) as usize]
}

#[inline]
fn encode_addr_hex(addr: &[u8; 20], out: &mut [u8]) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for (idx, &byte) in addr.iter().enumerate() {
        out[idx * 2] = HEX[(byte >> 4) as usize];
        out[idx * 2 + 1] = HEX[(byte & 0x0F) as usize];
    }
}

#[inline]
fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    if needle.len() > haystack.len() {
        return false;
    }
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// Extracts literal anchored hex prefix/suffix hints from simple regular expressions
/// (e.g. `^0xdead.*beef$`), skipping alternation (`|`), lookarounds (`(?`), escapes (`\x41`,
/// `\u0041`, `\10`), character classes, and quantified tails so GPU pre-filtering is strictly
/// sound and never drops valid matches.
fn extract_regex_hex_hints(pattern: &str) -> (Vec<u8>, Vec<u8>) {
    if pattern.contains('|') || pattern.contains("(?") {
        return (Vec::new(), Vec::new());
    }

    let mut prefix = Vec::new();
    if let Some(mut rest) = pattern.strip_prefix('^') {
        if let Some(after_0x) = rest
            .strip_prefix("0x")
            .or_else(|| rest.strip_prefix("0X"))
            .or_else(|| rest.strip_prefix("(?:0x)"))
        {
            rest = after_0x;
        }
        let bytes = rest.as_bytes();
        let mut i = 0;
        while i < bytes.len() && prefix.len() < 40 {
            if let Some(n) = ascii_hex_nibble(bytes[i]) {
                if matches!(bytes.get(i + 1), Some(b'?' | b'*' | b'{')) {
                    break;
                }
                prefix.push(n);
                i += 1;
            } else {
                break;
            }
        }
    }

    // Forward token scan for trailing anchored hex literals before `$` so escapes like `\x41$`,
    // `\u0041$`, `\10$`, character classes `[a-f]$`, and quantified groups `(cafe)?$` are never
    // misinterpreted as literal hex suffix nibbles.
    let mut suffix = Vec::new();
    if let Some(rest) = pattern.strip_suffix('$') {
        let bytes = rest.as_bytes();
        let mut i = 0usize;
        let mut bracket_depth = 0usize;
        let mut paren_depth = 0usize;
        let mut brace_depth = 0usize;
        let mut trailing = Vec::new();

        while i < bytes.len() {
            let b = bytes[i];
            if b == b'\\' {
                trailing.clear();
                i += 1;
                if i >= bytes.len() {
                    break;
                }
                match bytes[i] {
                    b'x' => {
                        i += 1;
                        if i < bytes.len() && bytes[i] == b'{' {
                            while i < bytes.len() && bytes[i] != b'}' {
                                i += 1;
                            }
                            i = (i + 1).min(bytes.len());
                        } else {
                            i = (i + 2).min(bytes.len());
                        }
                    }
                    b'u' | b'U' => {
                        let esc = bytes[i];
                        i += 1;
                        if i < bytes.len() && bytes[i] == b'{' {
                            while i < bytes.len() && bytes[i] != b'}' {
                                i += 1;
                            }
                            i = (i + 1).min(bytes.len());
                        } else {
                            let width = if esc == b'U' { 8 } else { 4 };
                            i = (i + width).min(bytes.len());
                        }
                    }
                    b'p' | b'P' | b'k' | b'g' => {
                        i += 1;
                        if i < bytes.len() && bytes[i] == b'{' {
                            while i < bytes.len() && bytes[i] != b'}' {
                                i += 1;
                            }
                            i = (i + 1).min(bytes.len());
                        } else {
                            i = (i + 1).min(bytes.len());
                        }
                    }
                    b'0'..=b'9' => {
                        while i < bytes.len() && bytes[i].is_ascii_digit() {
                            i += 1;
                        }
                    }
                    _ => {
                        i += 1;
                    }
                }
                continue;
            }

            if bracket_depth > 0 {
                if b == b'[' && bytes.get(i + 1) == Some(&b':') {
                    // POSIX character class `[:xdigit:]` inside `[...]`.
                    i += 2;
                    while i + 1 < bytes.len() && !(bytes[i] == b':' && bytes[i + 1] == b']') {
                        i += 1;
                    }
                    i = (i + 2).min(bytes.len());
                    continue;
                }
                if b == b']' {
                    bracket_depth -= 1;
                }
                trailing.clear();
                i += 1;
                continue;
            }

            match b {
                b'[' => {
                    bracket_depth += 1;
                    trailing.clear();
                    i += 1;
                }
                b'(' => {
                    paren_depth += 1;
                    trailing.clear();
                    i += 1;
                }
                b')' => {
                    paren_depth = paren_depth.saturating_sub(1);
                    trailing.clear();
                    i += 1;
                }
                b'{' => {
                    brace_depth += 1;
                    trailing.clear();
                    i += 1;
                }
                b'}' => {
                    brace_depth = brace_depth.saturating_sub(1);
                    trailing.clear();
                    i += 1;
                }
                _ if paren_depth > 0 || brace_depth > 0 => {
                    trailing.clear();
                    i += 1;
                }
                b'?' | b'*' | b'+' => {
                    trailing.clear();
                    i += 1;
                }
                _ => {
                    if let Some(n) = ascii_hex_nibble(b)
                        && !matches!(bytes.get(i + 1), Some(b'?' | b'*' | b'{'))
                    {
                        trailing.push(n);
                    } else {
                        trailing.clear();
                    }
                    i += 1;
                }
            }
        }

        if trailing.len() > 40 {
            let drain = trailing.len() - 40;
            trailing.drain(..drain);
        }
        suffix = trailing;
    }

    if prefix.len() + suffix.len() > 40 {
        suffix.clear();
    }

    (prefix, suffix)
}

#[inline]
fn ascii_hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_difficulty(
    pairs: &[GpuPairHint],
    pair_alpha_counts: &[usize],
    contains: &[Vec<u8>],
    contains_alpha: &[usize],
    contains_mode: ContainsMode,
    case_sensitive_hex: bool,
    has_regex: bool,
    pair_overflow: bool,
) -> DifficultyEstimate {
    let (mut expected, fixed_nibbles) = if pairs.is_empty() {
        (1.0_f64, 0usize)
    } else {
        let mut min_fixed = usize::MAX;
        let mut prob_sum = 0.0_f64;
        for (idx, pair) in pairs.iter().enumerate() {
            let nibs = pair.prefix.len() + pair.suffix.len();
            min_fixed = min_fixed.min(nibs);
            let case_bits = if case_sensitive_hex {
                pair_alpha_counts.get(idx).copied().unwrap_or(0)
            } else {
                0
            };
            prob_sum += 16.0_f64.powi(-(nibs as i32)) * 2.0_f64.powi(-(case_bits as i32));
        }
        let prob = prob_sum.clamp(1e-48, 1.0);
        (
            1.0 / prob,
            if min_fixed == usize::MAX {
                0
            } else {
                min_fixed
            },
        )
    };

    let free_len = 40usize.saturating_sub(fixed_nibbles);
    if !contains.is_empty() && free_len > 0 {
        let single_prob = |pat_len: usize, alpha_cnt: usize| -> f64 {
            if pat_len == 0 {
                return 1.0;
            }
            let case_bits = if case_sensitive_hex { alpha_cnt } else { 0 };
            let p_at_pos = 16.0_f64.powi(-(pat_len as i32)) * 2.0_f64.powi(-(case_bits as i32));
            if pat_len > free_len {
                return p_at_pos;
            }
            let positions = (free_len - pat_len + 1) as f64;
            (1.0 - (1.0 - p_at_pos).powf(positions)).clamp(p_at_pos, 1.0)
        };

        let contains_prob = match contains_mode {
            ContainsMode::Any => {
                let mut miss = 1.0_f64;
                for (i, pat) in contains.iter().enumerate() {
                    let a = contains_alpha.get(i).copied().unwrap_or(0);
                    miss *= 1.0 - single_prob(pat.len(), a);
                }
                (1.0 - miss).max(1e-30)
            }
            ContainsMode::All => {
                let mut hit = 1.0_f64;
                for (i, pat) in contains.iter().enumerate() {
                    let a = contains_alpha.get(i).copied().unwrap_or(0);
                    hit *= single_prob(pat.len(), a);
                }
                hit.max(1e-30)
            }
        };
        expected /= contains_prob;
    }

    DifficultyEstimate {
        expected_attempts: expected.max(1.0),
        fixed_nibbles,
        active_pairs: pairs.len(),
        is_lower_bound: has_regex || contains.len() > 1 || pair_overflow,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_prefix_and_suffix_directly_on_raw_bytes() {
        let spec = VanitySpec {
            prefix: "0xdead".to_owned(),
            suffix: "beef".to_owned(),
            ..Default::default()
        };
        let filter = CompiledFilter::compile(&spec).expect("valid filter");
        let matching = "0xdead0123456789abcdef0123456789abcdefbeef";
        let wrong_prefix = "0xdeae0123456789abcdef0123456789abcdefbeef";
        let wrong_suffix = "0xdead0123456789abcdef0123456789abcdefbeee";

        assert!(filter.matches_hex_str(matching));
        assert!(!filter.matches_hex_str(wrong_prefix));
        assert!(!filter.matches_hex_str(wrong_suffix));
        assert_eq!(filter.difficulty().fixed_nibbles, 8);
        assert!((filter.difficulty().expected_attempts - 4_294_967_296.0).abs() < 1.0);
    }

    #[test]
    fn matches_odd_length_prefix_and_suffix() {
        let spec = VanitySpec {
            prefix: "abc".to_owned(),
            suffix: "def".to_owned(),
            ..Default::default()
        };
        let filter = CompiledFilter::compile(&spec).expect("valid filter");
        assert!(filter.matches_hex_str("0xabc0000000000000000000000000000000000def"));
        assert!(!filter.matches_hex_str("0xabd0000000000000000000000000000000000def"));
        assert!(!filter.matches_hex_str("0xabc0000000000000000000000000000000000dee"));
    }

    #[test]
    fn supports_comma_separated_cartesian_and_disjoint_multi_pair_rules() {
        // 1. Comma-separated within a single box: any prefix pairs with any suffix.
        let csv_filter = CompiledFilter::compile(&VanitySpec {
            prefix: "0x000, 0xdead".to_owned(),
            suffix: "beef, cafe".to_owned(),
            ..Default::default()
        })
        .expect("csv filter");
        assert_eq!(csv_filter.gpu_hints().pairs.len(), 4);
        assert!(csv_filter.gpu_hints().exact);
        assert!(csv_filter.matches_hex_str("0x00001234567890abcdef1234567890abcdefbeef"));
        assert!(csv_filter.matches_hex_str("0x00001234567890abcdef1234567890abcdefcafe"));
        assert!(csv_filter.matches_hex_str("0xdead1234567890abcdef1234567890abcdefbeef"));
        assert!(csv_filter.matches_hex_str("0xdead1234567890abcdef1234567890abcdefcafe"));
        assert!(!csv_filter.matches_hex_str("0xaaaa1234567890abcdef1234567890abcdefbeef"));

        // 2. Disjoint pair rows: (0xcccc...cccc) OR (0xaaaa...aaaa), never cross-matched!
        let multi_pair = CompiledFilter::compile(&VanitySpec {
            rules: vec![
                PrefixSuffixRule::from_csv("0xcccc", "cccc"),
                PrefixSuffixRule::from_csv("0xaaaa", "aaaa"),
            ],
            ..Default::default()
        })
        .expect("disjoint multi-pair");
        assert_eq!(multi_pair.gpu_hints().pairs.len(), 2);
        assert!(multi_pair.gpu_hints().exact);
        assert!(multi_pair.matches_hex_str("0xcccc1234567890abcdef1234567890abcdefcccc"));
        assert!(multi_pair.matches_hex_str("0xaaaa1234567890abcdef1234567890abcdefaaaa"));
        assert!(!multi_pair.matches_hex_str("0xcccc1234567890abcdef1234567890abcdefaaaa"));
        assert!(!multi_pair.matches_hex_str("0xaaaa1234567890abcdef1234567890abcdefcccc"));
        // Two independent 8-nibble targets halve expected attempts (~2.147B).
        assert!((multi_pair.difficulty().expected_attempts - 2_147_483_648.0).abs() < 1.0);
    }

    #[test]
    fn supports_contains_any_and_all() {
        let addr = "0x0000cafe0000000000000000000000000000babe";
        let any_filter = CompiledFilter::compile(&VanitySpec {
            contains: vec!["cafe".to_owned(), "dead".to_owned()],
            contains_mode: ContainsMode::Any,
            ..Default::default()
        })
        .expect("valid any filter");
        assert!(any_filter.matches_hex_str(addr));

        let all_filter = CompiledFilter::compile(&VanitySpec {
            contains: vec!["cafe".to_owned(), "dead".to_owned()],
            contains_mode: ContainsMode::All,
            ..Default::default()
        })
        .expect("valid all filter");
        assert!(!all_filter.matches_hex_str(addr));

        let all_match = CompiledFilter::compile(&VanitySpec {
            contains: vec!["cafe".to_owned(), "babe".to_owned()],
            contains_mode: ContainsMode::All,
            ..Default::default()
        })
        .expect("valid all filter");
        assert!(all_match.matches_hex_str(addr));
    }

    #[test]
    fn supports_multi_regex_and_all_three_engines_plus_eip55_case_sensitivity() {
        // 1. PCRE backreference: starts and ends with the exact same 4 hex chars (`\1`).
        let backref = CompiledFilter::compile(&VanitySpec {
            regex_patterns: vec![r"^0x([0-9a-f]{4}).*\1$".to_owned()],
            regex_engine: RegexEngine::PcreBackref,
            ..Default::default()
        })
        .expect("pcre backref regex");
        assert!(backref.matches_hex_str("0xbeef1234567890abcdef1234567890abcdefbeef"));
        assert!(!backref.matches_hex_str("0xbeef1234567890abcdef1234567890abcdefcafe"));

        // 2. Oniguruma lookahead requiring both `dead` and `beef` in any order.
        let onig = CompiledFilter::compile(&VanitySpec {
            regex_patterns: vec![r"^(?=.*dead)(?=.*beef)".to_owned()],
            regex_engine: RegexEngine::Oniguruma,
            ..Default::default()
        })
        .expect("oniguruma lookahead");
        assert!(onig.matches_hex_str("0x00beef0000000000000000000000000000dead00"));
        assert!(!onig.matches_hex_str("0x00beef0000000000000000000000000000cafe00"));

        // 3. Multiple regex patterns in ANY vs ALL mode.
        let any_re = CompiledFilter::compile(&VanitySpec {
            regex_patterns: vec!["^0x0000".to_owned(), "cafe$".to_owned()],
            regex_mode: ContainsMode::Any,
            ..Default::default()
        })
        .expect("multi regex any");
        assert!(any_re.matches_hex_str("0x11111234567890abcdef1234567890abcdefcafe"));

        let all_re = CompiledFilter::compile(&VanitySpec {
            regex_patterns: vec!["^0x0000".to_owned(), "cafe$".to_owned()],
            regex_mode: ContainsMode::All,
            ..Default::default()
        })
        .expect("multi regex all");
        assert!(!all_re.matches_hex_str("0x11111234567890abcdef1234567890abcdefcafe"));
        assert!(all_re.matches_hex_str("0x00001234567890abcdef1234567890abcdefcafe"));

        // 4. Case-sensitive EIP-55 checksum matching (`0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed`).
        let eip55_re = CompiledFilter::compile(&VanitySpec {
            regex_patterns: vec!["^0x5aAeb.*BeAed$".to_owned()],
            regex_case_sensitive: true,
            ..Default::default()
        })
        .expect("eip55 regex");
        assert!(eip55_re.matches_hex_str("0x5aaeb6053f3e94c9b9a09f33669435e7ef1beaed"));

        let eip55_wrong_case = CompiledFilter::compile(&VanitySpec {
            regex_patterns: vec!["^0x5AAEB".to_owned()],
            regex_case_sensitive: true,
            ..Default::default()
        })
        .expect("eip55 wrong case");
        assert!(!eip55_wrong_case.matches_hex_str("0x5aaeb6053f3e94c9b9a09f33669435e7ef1beaed"));
    }

    #[test]
    fn extracts_regex_hints_safely() {
        let filter = CompiledFilter::compile(&VanitySpec {
            regex_pattern: Some("^0x00ff.*cafe$".to_owned()),
            ..Default::default()
        })
        .expect("valid regex");
        assert_eq!(filter.gpu_hints().prefix, vec![0, 0, 15, 15]);
        assert_eq!(filter.gpu_hints().suffix, vec![12, 10, 15, 14]);
        assert!(!filter.gpu_hints().exact);
        assert!(filter.matches_hex_str("0x00ff1234567890abcdef1234567890abcdefcafe"));
        assert!(!filter.matches_hex_str("0x00fe1234567890abcdef1234567890abcdefcafe"));

        // Regression tests (L8): regex escapes, character classes, and quantified tails MUST NOT
        // be misinterpreted as literal hex suffixes.
        assert_eq!(
            extract_regex_hex_hints(r"^0xdead.*\x41$"),
            (vec![13, 14, 10, 13], vec![])
        );
        assert_eq!(
            extract_regex_hex_hints(r"^0xdead.*\u0041$"),
            (vec![13, 14, 10, 13], vec![])
        );
        assert_eq!(
            extract_regex_hex_hints(r"^0xdead.*\u{0041}$"),
            (vec![13, 14, 10, 13], vec![])
        );
        assert_eq!(
            extract_regex_hex_hints(r"^0xdead.*\10$"),
            (vec![13, 14, 10, 13], vec![])
        );
        assert_eq!(
            extract_regex_hex_hints(r"^0xdead.*(cafe)?$"),
            (vec![13, 14, 10, 13], vec![])
        );
        assert_eq!(
            extract_regex_hex_hints(r"^0xdead.*[0-9a-f]{4}$"),
            (vec![13, 14, 10, 13], vec![])
        );
        assert_eq!(
            extract_regex_hex_hints(r"^0xdead.*[a-f]beef$"),
            (vec![13, 14, 10, 13], vec![11, 14, 14, 15])
        );
    }

    #[test]
    fn rejects_invalid_hex_and_overflow_length() {
        let bad = CompiledFilter::compile(&VanitySpec {
            prefix: "0xzzzz".to_owned(),
            ..Default::default()
        });
        assert!(bad.is_err());

        let too_long = CompiledFilter::compile(&VanitySpec {
            prefix: "a".repeat(25),
            suffix: "b".repeat(20),
            ..Default::default()
        });
        assert!(too_long.is_err());
    }

    #[test]
    fn case_sensitive_eip55_prefix_suffix_and_contains_scale_difficulty_and_match_exact_case() {
        // EIP-55 checksum for 0x5aaeb6053f3e94c9b9a09f33669435e7ef1beaed is
        // 0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed
        let exact = CompiledFilter::compile(&VanitySpec {
            prefix: "0x5aAeb".to_owned(),
            suffix: "BeAed".to_owned(),
            contains: vec!["3F3E".to_owned()],
            case_sensitive_hex: true,
            ..Default::default()
        })
        .expect("valid eip55 hex filter");
        assert!(!exact.gpu_hints().exact);
        assert!(exact.matches_hex_str("0x5aaeb6053f3e94c9b9a09f33669435e7ef1beaed"));

        let wrong_prefix_case = CompiledFilter::compile(&VanitySpec {
            prefix: "0x5AAEB".to_owned(),
            suffix: "BeAed".to_owned(),
            case_sensitive_hex: true,
            ..Default::default()
        })
        .expect("wrong prefix case");
        assert!(!wrong_prefix_case.matches_hex_str("0x5aaeb6053f3e94c9b9a09f33669435e7ef1beaed"));

        let wrong_contains_case = CompiledFilter::compile(&VanitySpec {
            contains: vec!["3f3e".to_owned()],
            case_sensitive_hex: true,
            ..Default::default()
        })
        .expect("wrong contains case");
        assert!(!wrong_contains_case.matches_hex_str("0x5aaeb6053f3e94c9b9a09f33669435e7ef1beaed"));

        // Difficulty check: "DeAd" has 4 nibbles (16^4 = 65536) and 4 alpha hex chars (2^4 = 16)
        // -> 65536 * 16 = 1,048,576 expected attempts.
        let diff_ci = CompiledFilter::compile(&VanitySpec {
            prefix: "0xDeAd".to_owned(),
            case_sensitive_hex: false,
            ..Default::default()
        })
        .expect("ci filter");
        let diff_cs = CompiledFilter::compile(&VanitySpec {
            prefix: "0xDeAd".to_owned(),
            case_sensitive_hex: true,
            ..Default::default()
        })
        .expect("cs filter");
        assert!((diff_ci.difficulty().expected_attempts - 65_536.0).abs() < 1.0);
        assert!((diff_cs.difficulty().expected_attempts - 1_048_576.0).abs() < 1.0);
    }

    #[test]
    fn documented_regex_examples_all_compile_and_match() {
        let cases: &[(RegexEngine, bool, &str, &str, Option<&str>)] = &[
            // RE2 (Fast)
            (
                RegexEngine::RustDfa,
                false,
                r"^0x0000.*cafe$",
                "0x0000a1b2c3d4e5f60718293a4b5c6d7e8f90cafe",
                Some("0x0001a1b2c3d4e5f60718293a4b5c6d7e8f90cafe"),
            ),
            (
                RegexEngine::RustDfa,
                false,
                r"^0x(dead|beef|cafe|c0de)",
                "0xdead1234567890abcdef1234567890abcdef1234",
                Some("0x1234567890abcdef1234567890abcdef12345678"),
            ),
            (
                RegexEngine::RustDfa,
                false,
                r"^0x0{5,}",
                "0x000008a9b0c1d2e3f4a5b6c7d8e9f0123456789a",
                Some("0x00008a9b0c1d2e3f4a5b6c7d8e9f0123456789ab"),
            ),
            (
                RegexEngine::RustDfa,
                false,
                r"^0x[0-9]{6}",
                "0x420690abcdef1234567890abcdef1234567890ab",
                Some("0x42069aabcdef1234567890abcdef1234567890ab"),
            ),
            (
                RegexEngine::RustDfa,
                true,
                r"^0x5aAeb",
                "0x5aaeb6053f3e94c9b9a09f33669435e7ef1beaed",
                None,
            ),
            // PCRE (\1)
            (
                RegexEngine::PcreBackref,
                false,
                r"^0x([0-9a-f]{4}).*\1$",
                "0x1337aabbccddeeff001122334455667788991337",
                Some("0x1337aabbccddeeff00112233445566778899beef"),
            ),
            (
                RegexEngine::PcreBackref,
                false,
                r"([0-9a-f])\1{5}",
                "0x1234567890aaaaaa1234567890abcdef12345678",
                Some("0x1234567890aaaaab1234567890abcdef12345678"),
            ),
            (
                RegexEngine::PcreBackref,
                false,
                r"^0x([0-9a-f])([0-9a-f])([0-9a-f])\3\2\1",
                "0xabccba1234567890abcdef1234567890abcdef12",
                Some("0xabcabc1234567890abcdef1234567890abcdef12"),
            ),
            (
                RegexEngine::PcreBackref,
                false,
                r"^0x000(?!0)",
                "0x000f1234567890abcdef1234567890abcdef1234",
                Some("0x00001234567890abcdef1234567890abcdef1234"),
            ),
            (
                RegexEngine::PcreBackref,
                false,
                r"^(?=.*dead)(?=.*cafe)",
                "0x1111cafe22223333444455556666dead77778888",
                Some("0x1111cafe22223333444455556666beef77778888"),
            ),
            (
                RegexEngine::PcreBackref,
                false,
                r"(?<=00)cafe$",
                "0x1234567890abcdef1234567890abcdef1200cafe",
                Some("0x1234567890abcdef1234567890abcdef1211cafe"),
            ),
            // Oniguruma
            (
                RegexEngine::Oniguruma,
                false,
                r"^0x[a-f&&[^bd]]{6}",
                "0xacefae1234567890abcdef1234567890abcdef12",
                Some("0xabcdef1234567890abcdef1234567890abcdef12"),
            ),
            (
                RegexEngine::Oniguruma,
                false,
                r"^0x(?<tag>[0-9a-f]{4}).*\k<tag>$",
                "0xc0de11223344556677889900aabbccddeeffc0de",
                Some("0xc0de11223344556677889900aabbccddeeffbeef"),
            ),
            (
                RegexEngine::Oniguruma,
                false,
                r"^0x(?>0{4,})[a-f]{2}",
                "0x0000af1234567890abcdef1234567890abcdef12",
                Some("0x0000121234567890abcdef1234567890abcdef12"),
            ),
            (
                RegexEngine::Oniguruma,
                false,
                r"^0x([[:digit:]]{4}).*\1$",
                "0x2026aabbccddeeff001122334455667788992026",
                Some("0x2026aabbccddeeff001122334455667788992025"),
            ),
            (
                RegexEngine::Oniguruma,
                false,
                r"^0x([a-f]{2})\1(?=[0-9]{4})",
                "0xabab1234cdef0123456789abcdef0123456789ab",
                Some("0xabab123acdef0123456789abcdef0123456789ab"),
            ),
        ];

        for &(engine, cs, pat, yes_addr, no_addr) in cases {
            let compiled = CompiledFilter::compile(&VanitySpec {
                regex_patterns: vec![pat.to_owned()],
                regex_engine: engine,
                regex_case_sensitive: cs,
                ..Default::default()
            })
            .unwrap_or_else(|e| panic!("doc example `{pat}` ({engine:?}) failed to compile: {e}"));
            assert!(
                compiled.matches_hex_str(yes_addr),
                "doc example `{pat}` ({engine:?}) should match {yes_addr}"
            );
            if let Some(bad) = no_addr {
                assert!(
                    !compiled.matches_hex_str(bad),
                    "doc example `{pat}` ({engine:?}) should reject {bad}"
                );
            }
        }
    }
}
