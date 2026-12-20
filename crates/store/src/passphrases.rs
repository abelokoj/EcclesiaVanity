//! Passphrase list loading and normalization helpers for CLI and desktop workflows.

use std::{collections::HashSet, fs, path::Path};

use crate::error::StoreError;

/// Reads passphrases line-by-line from a UTF-8 text file, ignoring empty lines and preserving order.
pub fn load_passphrases_from_file(path: impl AsRef<Path>) -> Result<Vec<String>, StoreError> {
    let raw = fs::read_to_string(path)?;
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for line in raw.lines() {
        let cleaned = line.trim_end_matches('\r');
        if cleaned.is_empty() {
            continue;
        }
        if seen.insert(cleaned.to_owned()) {
            out.push(cleaned.to_owned());
        }
    }
    Ok(out)
}

/// Combines inline passphrase flags (supporting comma-separated items) and an optional file
/// into an ordered, deduplicated list. Returns `[""]` when no passphrases are supplied.
pub fn collect_passphrases(
    inline_values: &[String],
    file_path: Option<&Path>,
) -> Result<Vec<String>, StoreError> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    for raw in inline_values {
        for part in raw.split(',') {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            if seen.insert(trimmed.to_owned()) {
                out.push(trimmed.to_owned());
            }
        }
    }

    if let Some(path) = file_path {
        for item in load_passphrases_from_file(path)? {
            if seen.insert(item.clone()) {
                out.push(item);
            }
        }
    }

    if out.is_empty() {
        out.push(String::new());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collects_and_deduplicates_inline_and_file_passphrases() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("phrases.txt");
        fs::write(&path, "alpha\r\nbeta\n\nalpha\ncaf\u{00e9}\n").expect("write phrases");

        let inline = vec!["gamma, alpha".to_owned(), "delta".to_owned()];
        let list = collect_passphrases(&inline, Some(&path)).expect("collect");
        assert_eq!(list, vec!["gamma", "alpha", "delta", "beta", "caf\u{00e9}"]);
    }

    #[test]
    fn empty_inputs_default_to_single_empty_passphrase() {
        let list = collect_passphrases(&[], None).expect("default");
        assert_eq!(list, vec![String::new()]);
    }
}
