//! Sectioned secret splitting for anti-clipboard-monitor copy workflows.
//!
//! Splits BIP-39 seed phrases along word boundaries and direct 64-hex private keys along character
//! boundaries into 3, 4, 5, or 6 labeled sections (`P1`..`PN`) so users can copy parts out of
//! order (for example `P4`, then `P3`, then `P1`, then `P2`) without ever placing the complete
//! secret on the OS clipboard at once.

/// Supported global and per-item section counts (`1` = full secret, `3..=6` = split parts).
pub const ALLOWED_SPLIT_PARTS: [u8; 5] = [1, 3, 4, 5, 6];

/// Default split section count (`4` parts: `P1`..`P4`).
pub const DEFAULT_SPLIT_PARTS: u8 = 4;

/// One copyable section of a mnemonic or private key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretSection {
    /// Zero-based section index (`0..parts`).
    pub index: usize,
    /// Compact chip label (`"P1"`, `"P2"`, ..., `"P6"`, or `"Full"` when unsplit).
    pub label: String,
    /// Human-readable range detail (e.g. `"words 1-3"` or `"hex 1-16"`).
    pub range_hint: String,
    /// Plaintext segment placed on the clipboard when copied.
    pub value: String,
}

/// Normalizes an arbitrary persisted integer into a supported split count (`1`, `3`, `4`, `5`, `6`).
#[must_use]
pub const fn normalize_split_parts(parts: u8) -> u8 {
    match parts {
        1 | 3 | 4 | 5 | 6 => parts,
        _ => DEFAULT_SPLIT_PARTS,
    }
}

/// Cycles to the next split count for compact per-item overrides (`1 -> 3 -> 4 -> 5 -> 6 -> 1`).
#[must_use]
pub const fn next_split_parts(current: u8) -> u8 {
    match normalize_split_parts(current) {
        1 => 3,
        3 => 4,
        4 => 5,
        5 => 6,
        _ => 1,
    }
}

/// Short badge label for a split section count (`"Full"`, `"3p"`, `"4p"`, `"5p"`, `"6p"`).
#[must_use]
pub const fn split_parts_short_label(parts: u8) -> &'static str {
    match normalize_split_parts(parts) {
        1 => "Full",
        3 => "3 Parts",
        4 => "4 Parts",
        5 => "5 Parts",
        _ => "6 Parts",
    }
}

/// Splits a wallet's mnemonic (preferred) or private key into `parts` balanced copyable sections.
///
/// Rejoining mnemonic sections with `" "` (or private key sections with `""`) always reproduces
/// the exact original secret.
#[must_use]
pub fn split_secret(mnemonic: Option<&str>, private_key: &str, parts: u8) -> Vec<SecretSection> {
    let n = usize::from(normalize_split_parts(parts));
    if let Some(seed) = mnemonic {
        let words: Vec<&str> = seed.split_whitespace().collect();
        if n <= 1 || words.len() < n {
            return vec![SecretSection {
                index: 0,
                label: "Full".to_owned(),
                range_hint: format!("all {} words", words.len()),
                value: words.join(" "),
            }];
        }

        let base = words.len() / n;
        let rem = words.len() % n;
        let mut out = Vec::with_capacity(n);
        let mut cursor = 0usize;
        for idx in 0..n {
            let take = base + usize::from(idx < rem);
            let slice = &words[cursor..cursor + take];
            let start_1 = cursor + 1;
            let end_1 = cursor + take;
            out.push(SecretSection {
                index: idx,
                label: format!("P{}", idx + 1),
                range_hint: format!("words {start_1}-{end_1}"),
                value: slice.join(" "),
            });
            cursor += take;
        }
        out
    } else {
        let clean = private_key
            .trim()
            .strip_prefix("0x")
            .or_else(|| private_key.trim().strip_prefix("0X"))
            .unwrap_or(private_key.trim());
        let chars: Vec<char> = clean.chars().collect();
        if n <= 1 || chars.len() < n {
            return vec![SecretSection {
                index: 0,
                label: "Full".to_owned(),
                range_hint: format!("all {} hex chars", chars.len()),
                value: format!("0x{clean}"),
            }];
        }

        let base = chars.len() / n;
        let rem = chars.len() % n;
        let mut out = Vec::with_capacity(n);
        let mut cursor = 0usize;
        for idx in 0..n {
            let take = base + usize::from(idx < rem);
            let segment: String = chars[cursor..cursor + take].iter().collect();
            let start_1 = cursor + 1;
            let end_1 = cursor + take;
            out.push(SecretSection {
                index: idx,
                label: format!("P{}", idx + 1),
                range_hint: format!("hex {start_1}-{end_1}"),
                value: segment,
            });
            cursor += take;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mnemonic_splits_and_reassembles_losslessly_across_all_section_counts() {
        let seed12 =
            "abandon ability able about above absent absorb abstract absurd abuse access accident";
        let seed24 = "abandon ability able about above absent absorb abstract absurd abuse access accident account accuse achieve acid acoustic acquire across act action actor actress actual";

        for seed in [seed12, seed24] {
            for parts in ALLOWED_SPLIT_PARTS {
                let sections = split_secret(Some(seed), "", parts);
                assert_eq!(sections.len(), usize::from(parts));
                let joined = sections
                    .iter()
                    .map(|s| s.value.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                assert_eq!(joined, seed, "round-trip mismatch for {parts} parts");
                if parts > 1 {
                    assert_eq!(sections[0].label, "P1");
                    assert_eq!(sections[sections.len() - 1].label, format!("P{parts}"));
                }
            }
        }
    }

    #[test]
    fn private_key_splits_and_reassembles_losslessly_across_all_section_counts() {
        let key = "1ab42cc412b618bdea3a599e3c9bae199ebf030895b039e9db1e30dafb12b727";
        for parts in [3u8, 4, 5, 6] {
            let sections = split_secret(None, key, parts);
            assert_eq!(sections.len(), usize::from(parts));
            let joined: String = sections.iter().map(|s| s.value.as_str()).collect();
            assert_eq!(joined, key, "key round-trip mismatch for {parts} parts");
        }

        let full = split_secret(None, key, 1);
        assert_eq!(full.len(), 1);
        assert_eq!(full[0].value, format!("0x{key}"));
    }
}
