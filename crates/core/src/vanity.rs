//! Vanity pattern specification, raw-byte nibble matcher, GPU filter hints, and difficulty estimation.

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::error::CoreError;

/// Matching rule when multiple `contains` substrings are specified.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ContainsMode {
    /// Address matches if it contains at least one of the listed substrings.
    #[default]
    Any,
    /// Address matches only if it contains every listed substring.
    All,
}

/// Declarative vanity filter specification (case-insensitive hexadecimal without `0x` required).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct VanitySpec {
    /// Required hexadecimal prefix after `0x`.
    pub prefix: String,
    /// Required hexadecimal suffix at the end of the 40-nibble address.
    pub suffix: String,
    /// Substrings to match anywhere within the 40-nibble address.
    pub contains: Vec<String>,
    /// Whether `contains` matches any substring or requires all substrings.
    pub contains_mode: ContainsMode,
    /// Optional regular expression tested against the 40-char lowercase hex address (or `0x`-prefixed).
    pub regex_pattern: Option<String>,
}

/// Compact nibble-level filter hints suitable for GPU kernel pre-filtering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuFilterHints {
    /// Required prefix nibbles (values `0..16`, length `<= 40`).
    pub prefix: Vec<u8>,
    /// Required suffix nibbles (values `0..16`, length `<= 40`).
    pub suffix: Vec<u8>,
    /// Up to 8 `contains` nibble patterns (each length `<= 40`).
    pub contains: Vec<Vec<u8>>,
    /// Matching mode for `contains`.
    pub contains_mode: ContainsMode,
    /// Whether the GPU hints capture the complete filter (false when a non-trivial regex is present).
    pub exact: bool,
}

/// Statistical difficulty estimate for a compiled vanity filter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DifficultyEstimate {
    /// Expected number of random addresses required for one match (`>= 1.0`).
    pub expected_attempts: f64,
    /// Number of fixed hexadecimal nibbles constrained by prefix/suffix.
    pub fixed_nibbles: usize,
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

/// Compiled high-speed vanity filter operating directly on raw 20-byte Ethereum addresses.
#[derive(Debug, Clone)]
pub struct CompiledFilter {
    prefix_nibbles: Vec<u8>,
    suffix_nibbles: Vec<u8>,
    contains_ascii: Vec<Vec<u8>>,
    contains_nibbles: Vec<Vec<u8>>,
    contains_mode: ContainsMode,
    regex: Option<Regex>,
    regex_expects_0x: bool,
    gpu_hints: GpuFilterHints,
    difficulty: DifficultyEstimate,
}

impl CompiledFilter {
    /// Validates and compiles a [`VanitySpec`].
    pub fn compile(spec: &VanitySpec) -> Result<Self, CoreError> {
        let prefix_nibbles = parse_hex_nibbles("prefix", &spec.prefix)?;
        let suffix_nibbles = parse_hex_nibbles("suffix", &spec.suffix)?;

        if prefix_nibbles.len() + suffix_nibbles.len() > 40 {
            return Err(CoreError::InvalidHexFilter {
                field: "prefix+suffix",
                value: format!("{} + {}", spec.prefix, spec.suffix),
            });
        }

        let mut contains_ascii = Vec::new();
        let mut contains_nibbles = Vec::new();
        for item in &spec.contains {
            let trimmed = item.trim();
            if trimmed.is_empty() {
                continue;
            }
            let nibbles = parse_hex_nibbles("contains", trimmed)?;
            if nibbles.is_empty() {
                continue;
            }
            let ascii: Vec<u8> = nibbles.iter().map(|&n| nibble_to_ascii(n)).collect();
            contains_nibbles.push(nibbles);
            contains_ascii.push(ascii);
        }

        let (regex, regex_expects_0x, regex_prefix_hint, regex_suffix_hint) =
            match spec.regex_pattern.as_deref().map(str::trim) {
                Some(pat) if !pat.is_empty() => {
                    let compiled = Regex::new(pat)?;
                    let expects_0x = pat.contains("0x") || pat.contains("0X");
                    let (p_hint, s_hint) = extract_regex_hex_hints(pat);
                    (Some(compiled), expects_0x, p_hint, s_hint)
                }
                _ => (None, false, Vec::new(), Vec::new()),
            };

        let gpu_prefix = if prefix_nibbles.len() >= regex_prefix_hint.len() {
            prefix_nibbles.clone()
        } else {
            regex_prefix_hint
        };
        let gpu_suffix = if suffix_nibbles.len() >= regex_suffix_hint.len() {
            suffix_nibbles.clone()
        } else {
            regex_suffix_hint
        };

        let exact = regex.is_none() && contains_nibbles.len() <= 8;
        let gpu_hints = GpuFilterHints {
            prefix: gpu_prefix,
            suffix: gpu_suffix,
            contains: contains_nibbles.iter().take(8).cloned().collect(),
            contains_mode: spec.contains_mode,
            exact,
        };

        let difficulty = compute_difficulty(
            &prefix_nibbles,
            &suffix_nibbles,
            &contains_nibbles,
            spec.contains_mode,
            regex.is_some(),
        );

        Ok(Self {
            prefix_nibbles,
            suffix_nibbles,
            contains_ascii,
            contains_nibbles,
            contains_mode: spec.contains_mode,
            regex,
            regex_expects_0x,
            gpu_hints,
            difficulty,
        })
    }

    /// Returns `true` if no prefix, suffix, contains, or regex constraints are active.
    #[must_use]
    pub fn is_unconstrained(&self) -> bool {
        self.prefix_nibbles.is_empty()
            && self.suffix_nibbles.is_empty()
            && self.contains_ascii.is_empty()
            && self.regex.is_none()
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

    /// Evaluates the filter directly against a raw 20-byte Ethereum address with zero heap allocation.
    #[inline]
    #[must_use]
    pub fn matches_raw_bytes(&self, addr: &[u8; 20]) -> bool {
        if !matches_prefix(addr, &self.prefix_nibbles) {
            return false;
        }
        if !matches_suffix(addr, &self.suffix_nibbles) {
            return false;
        }
        if self.contains_ascii.is_empty() && self.regex.is_none() {
            return true;
        }

        let mut hex_buf = [0u8; 42];
        hex_buf[0] = b'0';
        hex_buf[1] = b'x';
        encode_addr_hex(addr, &mut hex_buf[2..42]);
        let body = &hex_buf[2..42];

        if !self.contains_ascii.is_empty() {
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

        if let Some(re) = &self.regex {
            // `hex_buf` contains only ASCII digits and lowercase a-f, so UTF-8 conversion is infallible.
            let target = if self.regex_expects_0x {
                std::str::from_utf8(&hex_buf).unwrap_or("")
            } else {
                std::str::from_utf8(body).unwrap_or("")
            };
            if !re.is_match(target) {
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
/// (e.g. `^0xdead.*beef$`), skipping alternation patterns (`|`) to remain sound.
fn extract_regex_hex_hints(pattern: &str) -> (Vec<u8>, Vec<u8>) {
    if pattern.contains('|') {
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
                // Skip if immediately followed by a quantifier that allows zero occurrences (`?` or `*`).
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

    let mut suffix = Vec::new();
    if let Some(rest) = pattern.strip_suffix('$') {
        let bytes = rest.as_bytes();
        let mut rev = Vec::new();
        let mut i = bytes.len();
        while i > 0 && rev.len() < 40 {
            let b = bytes[i - 1];
            if let Some(n) = ascii_hex_nibble(b) {
                if i >= 2 && bytes[i - 2] == b'\\' {
                    break;
                }
                rev.push(n);
                i -= 1;
            } else {
                break;
            }
        }
        rev.reverse();
        suffix = rev;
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

fn compute_difficulty(
    prefix: &[u8],
    suffix: &[u8],
    contains: &[Vec<u8>],
    contains_mode: ContainsMode,
    has_regex: bool,
) -> DifficultyEstimate {
    let fixed_nibbles = prefix.len() + suffix.len();
    let mut expected = 16.0_f64.powi(fixed_nibbles as i32);

    let free_len = 40usize.saturating_sub(fixed_nibbles);
    if !contains.is_empty() && free_len > 0 {
        let single_prob = |pat_len: usize| -> f64 {
            if pat_len == 0 {
                return 1.0;
            }
            if pat_len > free_len {
                return 16.0_f64.powi(-(pat_len as i32));
            }
            let positions = (free_len - pat_len + 1) as f64;
            let p_at_pos = 16.0_f64.powi(-(pat_len as i32));
            (1.0 - (1.0 - p_at_pos).powf(positions)).clamp(p_at_pos, 1.0)
        };

        let contains_prob = match contains_mode {
            ContainsMode::Any => {
                let mut miss = 1.0_f64;
                for pat in contains {
                    miss *= 1.0 - single_prob(pat.len());
                }
                (1.0 - miss).max(1e-30)
            }
            ContainsMode::All => {
                let mut hit = 1.0_f64;
                for pat in contains {
                    hit *= single_prob(pat.len());
                }
                hit.max(1e-30)
            }
        };
        expected /= contains_prob;
    }

    DifficultyEstimate {
        expected_attempts: expected.max(1.0),
        fixed_nibbles,
        is_lower_bound: has_regex || contains.len() > 1,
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
}
