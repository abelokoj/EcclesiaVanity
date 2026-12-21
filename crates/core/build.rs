//! Stamps the ISO-8601 UTC release date (`YYYY-MM-DD`) into `ECCLESIA_BUILD_DATE` at compile time.
//!
//! Set `ECCLESIA_RELEASE_DATE=YYYY-MM-DD` in CI release workflows for byte-identical reproducible
//! release metadata across Windows, macOS, and Linux.

use std::{
    env,
    time::{SystemTime, UNIX_EPOCH},
};

fn main() {
    println!("cargo:rerun-if-env-changed=ECCLESIA_RELEASE_DATE");

    let date = env::var("ECCLESIA_RELEASE_DATE")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| is_valid_iso_date(s))
        .unwrap_or_else(utc_iso_date_today);

    println!("cargo:rustc-env=ECCLESIA_BUILD_DATE={date}");
}

fn is_valid_iso_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b[0..4].iter().all(u8::is_ascii_digit)
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[8..10].iter().all(u8::is_ascii_digit)
}

/// Converts current UTC epoch seconds to `YYYY-MM-DD` using Howard Hinnant's civil-from-days algorithm.
fn utc_iso_date_today() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}
