//! Quantum-resilient CSPRNG mixing via OS entropy and optional HKDF-SHA512 user entropy.
//!
//! When the user provides additional entropy (dice rolls, hex string, keyboard mash, or an
//! air-gapped seed), every random draw mixes fresh OS CSPRNG bytes with the user's entropy via
//! domain-separated **HKDF-SHA512** (512-bit hash aligned with CNSA 2.0 post-quantum preimage
//! strength). When no extra user entropy is provided, OS CSPRNG bytes are returned directly with
//! zero overhead.

use std::sync::atomic::{AtomicU64, Ordering};

use hkdf::Hkdf;
use sha2::Sha512;
use zeroize::Zeroizing;

use crate::error::CoreError;

const DOMAIN_TAG: &[u8] = b"ecclesia-vanity-hkdf-sha512-entropy-v1";
/// Maximum HKDF-SHA512 expansion chunk size (well within RFC 5869's `255 * 64 = 16,320` byte cap).
const HKDF_CHUNK_BYTES: usize = 8192;

static MIX_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Fills `out` with cryptographically secure random bytes from the OS CSPRNG, optionally mixed
/// with user-supplied `extra_entropy` via domain-separated HKDF-SHA512.
pub fn fill_csprng_mixed(out: &mut [u8], extra_entropy: Option<&[u8]>) -> Result<(), CoreError> {
    if out.is_empty() {
        return Ok(());
    }

    let Some(user_bytes) = extra_entropy.filter(|b| !b.is_empty()) else {
        return getrandom::fill(out).map_err(|e| CoreError::EntropySource(e.to_string()));
    };

    // Draw 64 bytes (512 bits) of fresh OS CSPRNG salt per call so every draw is cryptographically
    // independent even if user entropy is reused across batches.
    let mut os_salt = Zeroizing::new([0u8; 64]);
    getrandom::fill(os_salt.as_mut()).map_err(|e| CoreError::EntropySource(e.to_string()))?;

    let prk = Hkdf::<Sha512>::new(Some(os_salt.as_ref()), user_bytes);
    let base_ctr = MIX_COUNTER.fetch_add(1, Ordering::Relaxed);

    for (chunk_idx, chunk) in out.chunks_mut(HKDF_CHUNK_BYTES).enumerate() {
        let mut info = [0u8; DOMAIN_TAG.len() + 16];
        info[..DOMAIN_TAG.len()].copy_from_slice(DOMAIN_TAG);
        info[DOMAIN_TAG.len()..DOMAIN_TAG.len() + 8].copy_from_slice(&base_ctr.to_le_bytes());
        info[DOMAIN_TAG.len() + 8..].copy_from_slice(&(chunk_idx as u64).to_le_bytes());
        prk.expand(&info, chunk)
            .map_err(|e| CoreError::EntropySource(format!("HKDF-SHA512 expand failed: {e}")))?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_entropy_handles_small_and_large_gpu_buffers() {
        let mut small_a = [0u8; 32];
        let mut small_b = [0u8; 32];
        fill_csprng_mixed(&mut small_a, Some(b"dice-roll-4-6-2-5-1-3")).expect("mix a");
        fill_csprng_mixed(&mut small_b, Some(b"dice-roll-4-6-2-5-1-3")).expect("mix b");
        assert_ne!(small_a, [0u8; 32]);
        assert_ne!(
            small_a, small_b,
            "fresh OS CSPRNG salt + monotonic counter must make every draw unique"
        );

        // Exceed single RFC 5869 HKDF-SHA512 block (>16,320 bytes) to verify multi-chunk expansion.
        let mut large = vec![0u8; 24_576];
        fill_csprng_mixed(&mut large, Some(b"airgap-extra-seed")).expect("mix large");
        assert!(large.iter().any(|&b| b != 0));
        assert_ne!(&large[0..32], &large[8192..8224]);
        assert_ne!(&large[8192..8224], &large[16384..16416]);

        // Plain OS CSPRNG path when extra entropy is None or empty.
        let mut plain = [0u8; 32];
        fill_csprng_mixed(&mut plain, None).expect("plain os rng");
        assert_ne!(plain, [0u8; 32]);
    }
}
