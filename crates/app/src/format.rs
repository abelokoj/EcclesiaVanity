//! Human-readable formatting helpers for rates, counts, difficulty, ETA, and secret masking.

use std::time::Duration;

/// Formats a numeric rate (e.g. wallets/second) with compact SI suffixes.
#[must_use]
pub fn format_rate(rate: f64) -> String {
    if !rate.is_finite() || rate <= 0.0 {
        return "0 w/s".to_owned();
    }
    if rate >= 1_000_000_000.0 {
        format!("{:.2}B w/s", rate / 1_000_000_000.0)
    } else if rate >= 1_000_000.0 {
        format!("{:.2}M w/s", rate / 1_000_000.0)
    } else if rate >= 1_000.0 {
        format!("{:.1}K w/s", rate / 1_000.0)
    } else {
        format!("{rate:.0} w/s")
    }
}

/// Formats an integer count with compact suffixes (`K`, `M`, `B`, `T`).
#[must_use]
pub fn format_count(count: u64) -> String {
    let v = count as f64;
    if count >= 1_000_000_000_000 {
        format!("{:.2}T", v / 1_000_000_000_000.0)
    } else if count >= 1_000_000_000 {
        format!("{:.2}B", v / 1_000_000_000.0)
    } else if count >= 1_000_000 {
        format!("{:.2}M", v / 1_000_000.0)
    } else if count >= 10_000 {
        format!("{:.1}K", v / 1_000.0)
    } else {
        count.to_string()
    }
}

/// Formats expected difficulty attempts cleanly.
#[must_use]
pub fn format_difficulty(attempts: f64) -> String {
    if !attempts.is_finite() || attempts <= 1.0 {
        return "1 (any)".to_owned();
    }
    if attempts >= 1e12 {
        format!("{:.2}T", attempts / 1e12)
    } else if attempts >= 1e9 {
        format!("{:.2}B", attempts / 1e9)
    } else if attempts >= 1e6 {
        format!("{:.2}M", attempts / 1e6)
    } else if attempts >= 1e3 {
        format!("{:.1}K", attempts / 1e3)
    } else {
        format!("{attempts:.0}")
    }
}

/// Formats a wall-clock duration as `MM:SS.d` or `HH:MM:SS`.
#[must_use]
pub fn format_elapsed(dur: Duration) -> String {
    let total_secs = dur.as_secs();
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    let tenths = dur.subsec_millis() / 100;
    if hours > 0 {
        format!("{hours:02}:{mins:02}:{secs:02}")
    } else {
        format!("{mins:02}:{secs:02}.{tenths}")
    }
}

/// Formats an estimated remaining time in seconds into concise human text.
#[must_use]
pub fn format_eta(seconds: Option<f64>) -> String {
    let Some(secs) = seconds else {
        return "-".to_owned();
    };
    if !secs.is_finite() || secs < 0.0 {
        return "-".to_owned();
    }
    if secs < 1.0 {
        return "< 1s".to_owned();
    }
    if secs < 60.0 {
        return format!("{secs:.1}s");
    }
    if secs < 3600.0 {
        let m = (secs / 60.0).floor() as u64;
        let s = (secs % 60.0).round() as u64;
        return format!("{m}m {s:02}s");
    }
    if secs < 86_400.0 {
        let h = (secs / 3600.0).floor() as u64;
        let m = ((secs % 3600.0) / 60.0).floor() as u64;
        return format!("{h}h {m:02}m");
    }
    let days = secs / 86_400.0;
    if days > 365.0 {
        format!("{:.1}y", days / 365.25)
    } else {
        format!("{days:.1}d")
    }
}

/// Masks a sensitive mnemonic or private key unless `revealed` is `true`.
#[must_use]
pub fn format_secret_preview(mnemonic: Option<&str>, private_key: &str, revealed: bool) -> String {
    if revealed {
        if let Some(seed) = mnemonic {
            return format!("Seed: {seed}");
        }
        return format!("Key: 0x{private_key}");
    }
    if let Some(seed) = mnemonic {
        let count = seed.split_whitespace().count();
        format!("Seed: [hidden - {count} words]")
    } else if !private_key.is_empty() {
        format!("Key: [hidden - {} hex chars]", private_key.len())
    } else {
        "Key: [hidden]".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_rates_counts_and_etas_cleanly() {
        assert_eq!(format_rate(263_480_000.0), "263.48M w/s");
        assert_eq!(format_rate(165_200.0), "165.2K w/s");
        assert_eq!(format_count(1_500_000_000), "1.50B");
        assert_eq!(format_difficulty(65_536.0), "65.5K");
        assert_eq!(format_eta(Some(0.4)), "< 1s");
        assert_eq!(format_eta(Some(125.0)), "2m 05s");
        assert_eq!(format_eta(None), "-");
    }

    #[test]
    fn masks_secrets_until_revealed() {
        let seed = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
        let key = "1ab42cc412b618bdea3a599e3c9bae199ebf030895b039e9db1e30dafb12b727";

        let hidden_seed = format_secret_preview(Some(seed), key, false);
        assert!(!hidden_seed.contains("abandon"));
        assert!(hidden_seed.contains("12 words"));

        let shown_seed = format_secret_preview(Some(seed), key, true);
        assert!(shown_seed.contains("abandon"));

        let hidden_key = format_secret_preview(None, key, false);
        assert_eq!(hidden_key, "Key: [hidden - 64 hex chars]");
        assert!(!hidden_key.contains("1ab42c"));
        assert!(!hidden_key.contains("b727"));
        assert!(!hidden_key.contains("18bdea3a"));

        let shown_key = format_secret_preview(None, key, true);
        assert_eq!(shown_key, format!("Key: 0x{key}"));
    }
}
