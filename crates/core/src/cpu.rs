//! High-throughput multi-threaded CPU vanity search engine.
//!
//! - **Mode 2 (`PrivateKeyOnly`)**: Uses per-thread 256-bit OS CSPRNG starting scalars, incremental
//!   secp256k1 point addition (`P_{i+1} = P_i + G`), and Montgomery batch inversion
//!   (`ProjectivePoint::batch_normalize`) to amortize modular inversion across 256 points at a time.
//! - **Mode 1 (`Mnemonic`)**: Uses stack-allocated BIP-39 encoding, precomputed HMAC-SHA512 midstates
//!   for PBKDF2, and direct raw-byte nibble filtering with zero hot-loop heap allocations.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use k256::{AffinePoint, ProjectivePoint, Scalar, elliptic_curve::group::Curve};
use tiny_keccak::{Hasher, Keccak};
use zeroize::Zeroizing;

use crate::{
    bip39::{
        EntropyBits, PreparedHmacSha512, PreparedPassphrase, derive_wallet_from_entropy,
        derive_wallet_from_private_key, entropy_to_mnemonic_buf,
    },
    create2::derive_create2_wallet,
    entropy::fill_csprng_mixed,
    error::CoreError,
    hd::{
        DerivationPath, affine_point_to_address, derive_private_key, private_key_to_address,
        reduce_bytes_to_scalar,
    },
    vanity::CompiledFilter,
    wallet::{GenerationMode, RunMode, Wallet},
};

/// Batch size for Montgomery batch inversion in Mode 2 CPU search.
const MODE2_CPU_BATCH: usize = 256;

/// How many Mode 2 steps a thread advances before re-seeding a fresh 256-bit CSPRNG base scalar.
const MODE2_RESEED_INTERVAL: u64 = 1_048_576;

/// Lock-free telemetry counters shared between worker threads and CLI/UI observers.
#[derive(Debug)]
pub struct SearchStats {
    checked: AtomicU64,
    matched: AtomicU64,
    started_at: Instant,
}

impl SearchStats {
    /// Creates a new telemetry tracker starting at `Instant::now()`.
    #[must_use]
    pub fn new() -> Self {
        Self {
            checked: AtomicU64::new(0),
            matched: AtomicU64::new(0),
            started_at: Instant::now(),
        }
    }

    /// Adds `delta` checked candidate wallets using relaxed ordering.
    #[inline]
    pub fn add_checked(&self, delta: u64) {
        self.checked.fetch_add(delta, Ordering::Relaxed);
    }

    /// Atomically increments the match count and returns the new total.
    #[inline]
    pub fn increment_matched(&self) -> u64 {
        self.matched.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// Atomically claims one match slot respecting an optional `limit`.
    ///
    /// Returns `(claimed, reached_limit)`: if `claimed` is `false`, the limit was already reached.
    #[inline]
    pub fn try_claim_match(&self, limit: Option<u64>) -> (bool, bool) {
        let Some(cap) = limit else {
            self.increment_matched();
            return (true, false);
        };
        loop {
            let cur = self.matched.load(Ordering::Acquire);
            if cur >= cap {
                return (false, true);
            }
            if self
                .matched
                .compare_exchange(cur, cur + 1, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return (true, cur + 1 >= cap);
            }
        }
    }

    /// Returns total candidate wallets checked so far.
    #[inline]
    #[must_use]
    pub fn checked(&self) -> u64 {
        self.checked.load(Ordering::Relaxed)
    }

    /// Returns total verified matching wallets found so far.
    #[inline]
    #[must_use]
    pub fn matched(&self) -> u64 {
        self.matched.load(Ordering::Acquire)
    }

    /// Returns wall-clock elapsed time since search start.
    #[inline]
    #[must_use]
    pub fn elapsed(&self) -> Duration {
        self.started_at.elapsed()
    }

    /// Computes average wallets checked per second since start.
    #[must_use]
    pub fn rate_per_sec(&self) -> f64 {
        let secs = self.elapsed().as_secs_f64();
        if secs <= 0.0 {
            return 0.0;
        }
        (self.checked() as f64) / secs
    }
}

impl Default for SearchStats {
    fn default() -> Self {
        Self::new()
    }
}

/// Configuration for a CPU vanity generation run.
#[derive(Debug, Clone)]
pub struct CpuSearchConfig {
    /// Generation mode (BIP-39 Mnemonic + Passphrase, Direct Private Key, or `CREATE2` Salt).
    pub mode: GenerationMode,
    /// Compiled vanity address filter.
    pub filter: CompiledFilter,
    /// Optional cap on the number of matches to find (`None` = run until stopped).
    pub limit: Option<u64>,
    /// Live, MemoryOnly, or DryRun execution mode.
    pub run_mode: RunMode,
    /// Number of CPU worker threads (`0` = use available logical CPU count).
    pub threads: usize,
    /// Optional additional user entropy mixed with OS CSPRNG via HKDF-SHA512.
    pub extra_entropy: Option<Zeroizing<Vec<u8>>>,
}

/// Runs multi-threaded CPU vanity search until `limit` is reached or `stop` is signaled.
///
/// Each verified matching [`Wallet`] is delivered to `on_match`.
pub fn run_cpu_search<F>(
    config: &CpuSearchConfig,
    stop: Arc<AtomicBool>,
    stats: Arc<SearchStats>,
    on_match: F,
) -> Result<(), CoreError>
where
    F: Fn(Wallet) + Send + Sync,
{
    let thread_count = if config.threads == 0 {
        thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(1)
    } else {
        config.threads
    };

    let matched_cap = config.limit;
    let on_match_ref = &on_match;
    let filter_ref = &config.filter;
    let mode_ref = &config.mode;
    let run_mode = config.run_mode;
    let extra_entropy_ref = config.extra_entropy.as_deref().map(Vec::as_slice);

    // Pre-normalize passphrases once before spawning threads.
    let prepared_passphrases: Vec<PreparedPassphrase> = match mode_ref {
        GenerationMode::Mnemonic { passphrases, .. } => {
            if passphrases.is_empty() {
                vec![PreparedPassphrase::new("")]
            } else {
                passphrases
                    .iter()
                    .map(|p| PreparedPassphrase::new(p))
                    .collect()
            }
        }
        GenerationMode::PrivateKeyOnly | GenerationMode::Create2 { .. } => Vec::new(),
    };
    let pass_ref = &prepared_passphrases;

    let first_err: std::sync::Mutex<Option<CoreError>> = std::sync::Mutex::new(None);
    let err_ref = &first_err;

    thread::scope(|scope| {
        for worker_idx in 0..thread_count {
            let stop_clone = Arc::clone(&stop);
            let stats_clone = Arc::clone(&stats);
            scope.spawn(move || {
                let res = match mode_ref {
                    GenerationMode::PrivateKeyOnly => run_mode2_worker(
                        filter_ref,
                        matched_cap,
                        run_mode,
                        extra_entropy_ref,
                        &stop_clone,
                        &stats_clone,
                        on_match_ref,
                    ),
                    GenerationMode::Mnemonic { bits, hd_path, .. } => run_mode1_worker(
                        worker_idx,
                        *bits,
                        pass_ref,
                        hd_path,
                        filter_ref,
                        matched_cap,
                        run_mode,
                        extra_entropy_ref,
                        &stop_clone,
                        &stats_clone,
                        on_match_ref,
                    ),
                    GenerationMode::Create2 {
                        deployer,
                        init_code_hash,
                    } => run_create2_worker(
                        deployer,
                        init_code_hash,
                        filter_ref,
                        matched_cap,
                        run_mode,
                        extra_entropy_ref,
                        &stop_clone,
                        &stats_clone,
                        on_match_ref,
                    ),
                };
                if let Err(err) = res {
                    stop_clone.store(true, Ordering::Release);
                    if let Ok(mut guard) = err_ref.lock()
                        && guard.is_none()
                    {
                        *guard = Some(err);
                    }
                }
            });
        }
    });

    if let Ok(mut guard) = first_err.lock()
        && let Some(err) = guard.take()
    {
        return Err(err);
    }
    Ok(())
}

fn claim_match_slot(limit: Option<u64>, stats: &SearchStats, stop: &AtomicBool) -> bool {
    let (claimed, reached) = stats.try_claim_match(limit);
    if reached {
        stop.store(true, Ordering::Release);
    }
    claimed
}

fn run_mode2_worker<F>(
    filter: &CompiledFilter,
    limit: Option<u64>,
    run_mode: RunMode,
    extra_entropy: Option<&[u8]>,
    stop: &AtomicBool,
    stats: &SearchStats,
    on_match: &F,
) -> Result<(), CoreError>
where
    F: Fn(Wallet) + Send + Sync,
{
    let mut seed_bytes = Zeroizing::new([0u8; 32]);
    let mut base_scalar = draw_random_scalar(&mut seed_bytes, extra_entropy)?;
    let mut current_point = ProjectivePoint::GENERATOR * base_scalar;
    let mut offset_from_base = 0u64;

    let mut proj_batch = [ProjectivePoint::IDENTITY; MODE2_CPU_BATCH];
    let mut affine_batch = [AffinePoint::IDENTITY; MODE2_CPU_BATCH];

    while !stop.load(Ordering::Relaxed) {
        if offset_from_base >= MODE2_RESEED_INTERVAL {
            base_scalar = draw_random_scalar(&mut seed_bytes, extra_entropy)?;
            current_point = ProjectivePoint::GENERATOR * base_scalar;
            offset_from_base = 0;
        }

        let batch_start_offset = offset_from_base;
        for slot in &mut proj_batch {
            *slot = current_point;
            current_point += ProjectivePoint::GENERATOR;
        }
        offset_from_base += MODE2_CPU_BATCH as u64;

        // Montgomery batch inversion: 1 modular inversion for 256 affine points.
        ProjectivePoint::batch_normalize(&proj_batch, &mut affine_batch);

        for (idx, affine) in affine_batch.iter().enumerate() {
            let addr = affine_point_to_address(affine);
            if filter.matches_raw_bytes(&addr) {
                if !claim_match_slot(limit, stats, stop) {
                    stats.add_checked((idx + 1) as u64);
                    return Ok(());
                }
                if run_mode != RunMode::DryRun || filter.is_unconstrained() || limit.is_some() {
                    let step = batch_start_offset + (idx as u64);
                    let priv_scalar = base_scalar + Scalar::from(step);
                    let mut priv_bytes = Zeroizing::new([0u8; 32]);
                    let scalar_bytes = priv_scalar.to_bytes();
                    priv_bytes.copy_from_slice(scalar_bytes.as_ref());
                    if let Ok(wallet) = derive_wallet_from_private_key(&priv_bytes) {
                        debug_assert_eq!(wallet.address, crate::hd::format_hex_address(&addr));
                        on_match(wallet);
                    }
                }
                if stop.load(Ordering::Relaxed) {
                    stats.add_checked((idx + 1) as u64);
                    return Ok(());
                }
            }
        }

        stats.add_checked(MODE2_CPU_BATCH as u64);
    }

    Ok(())
}

fn draw_random_scalar(
    buf: &mut [u8; 32],
    extra_entropy: Option<&[u8]>,
) -> Result<Scalar, CoreError> {
    fill_csprng_mixed(buf, extra_entropy)?;
    Ok(reduce_bytes_to_scalar(buf))
}

#[allow(clippy::too_many_arguments)]
fn run_create2_worker<F>(
    deployer: &[u8; 20],
    init_code_hash: &[u8; 32],
    filter: &CompiledFilter,
    limit: Option<u64>,
    run_mode: RunMode,
    extra_entropy: Option<&[u8]>,
    stop: &AtomicBool,
    stats: &SearchStats,
    on_match: &F,
) -> Result<(), CoreError>
where
    F: Fn(Wallet) + Send + Sync,
{
    let mut preimage = [0u8; 85];
    preimage[0] = 0xff;
    preimage[1..21].copy_from_slice(deployer);
    preimage[53..85].copy_from_slice(init_code_hash);
    fill_csprng_mixed(&mut preimage[21..53], extra_entropy)?;

    let mut counter = u64::from_le_bytes(preimage[45..53].try_into().unwrap_or([0u8; 8]));
    let mut local_checked = 0u64;
    let mut digest = [0u8; 32];
    let mut addr = [0u8; 20];

    while !stop.load(Ordering::Relaxed) {
        counter = counter.wrapping_add(1);
        preimage[45..53].copy_from_slice(&counter.to_le_bytes());

        let mut hasher = Keccak::v256();
        hasher.update(&preimage);
        hasher.finalize(&mut digest);
        addr.copy_from_slice(&digest[12..32]);

        if filter.matches_raw_bytes(&addr) {
            if !claim_match_slot(limit, stats, stop) {
                stats.add_checked(local_checked + 1);
                return Ok(());
            }
            if run_mode != RunMode::DryRun || limit.is_some() {
                let mut salt = [0u8; 32];
                salt.copy_from_slice(&preimage[21..53]);
                on_match(derive_create2_wallet(deployer, &salt, init_code_hash));
            }
            if stop.load(Ordering::Relaxed) {
                stats.add_checked(local_checked + 1);
                return Ok(());
            }
        }

        local_checked += 1;
        if local_checked >= 4096 {
            stats.add_checked(local_checked);
            local_checked = 0;
        }
    }

    if local_checked > 0 {
        stats.add_checked(local_checked);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn run_mode1_worker<F>(
    worker_idx: usize,
    bits: EntropyBits,
    passphrases: &[PreparedPassphrase],
    hd_path: &DerivationPath,
    filter: &CompiledFilter,
    limit: Option<u64>,
    run_mode: RunMode,
    extra_entropy: Option<&[u8]>,
    stop: &AtomicBool,
    stats: &SearchStats,
    on_match: &F,
) -> Result<(), CoreError>
where
    F: Fn(Wallet) + Send + Sync,
{
    let ent_len = bits.byte_len();
    // Draw OS CSPRNG entropy in 2048-byte chunks (64 or 128 independent wallets per syscall).
    let mut rng_pool = Zeroizing::new([0u8; 2048]);
    let mut pool_pos = rng_pool.len();
    let mut mnemonic_buf = Zeroizing::new([0u8; 256]);
    let mut pass_idx = worker_idx % passphrases.len();
    let mut local_checked = 0u64;

    while !stop.load(Ordering::Relaxed) {
        if pool_pos + ent_len > rng_pool.len() {
            fill_csprng_mixed(rng_pool.as_mut(), extra_entropy)?;
            pool_pos = 0;
        }
        let entropy = &rng_pool[pool_pos..pool_pos + ent_len];
        pool_pos += ent_len;

        let mnemonic_len = entropy_to_mnemonic_buf(entropy, &mut mnemonic_buf)?;
        let prepared_hmac = PreparedHmacSha512::new(&mnemonic_buf[..mnemonic_len]);

        let pass = &passphrases[pass_idx];
        pass_idx += 1;
        if pass_idx == passphrases.len() {
            pass_idx = 0;
        }

        let seed = Zeroizing::new(prepared_hmac.derive_pbkdf2_seed(&pass.salt));
        if let Ok(privkey) = derive_private_key(&seed, hd_path)
            && let Ok(addr) = private_key_to_address(&privkey)
            && filter.matches_raw_bytes(&addr)
        {
            if !claim_match_slot(limit, stats, stop) {
                stats.add_checked(local_checked + 1);
                return Ok(());
            }
            if (run_mode != RunMode::DryRun || limit.is_some())
                && let Ok(wallet) = derive_wallet_from_entropy(entropy, &pass.display, hd_path)
            {
                on_match(wallet);
            }
            if stop.load(Ordering::Relaxed) {
                stats.add_checked(local_checked + 1);
                return Ok(());
            }
        }

        local_checked += 1;
        if local_checked >= 16 {
            stats.add_checked(local_checked);
            local_checked = 0;
        }
    }

    if local_checked > 0 {
        stats.add_checked(local_checked);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use crate::vanity::VanitySpec;

    use super::*;

    #[test]
    fn cpu_mode2_finds_verified_vanity_addresses() {
        let filter = CompiledFilter::compile(&VanitySpec {
            prefix: "0x00".to_owned(),
            ..Default::default()
        })
        .expect("valid filter");

        let config = CpuSearchConfig {
            mode: GenerationMode::PrivateKeyOnly,
            filter: filter.clone(),
            limit: Some(3),
            run_mode: RunMode::Live,
            threads: 2,
            extra_entropy: Some(Zeroizing::new(b"test-user-dice".to_vec())),
        };

        let stop = Arc::new(AtomicBool::new(false));
        let stats = Arc::new(SearchStats::new());
        let hits: Mutex<Vec<Wallet>> = Mutex::new(Vec::new());

        run_cpu_search(&config, stop, Arc::clone(&stats), |w| {
            hits.lock().expect("hits lock").push(w);
        })
        .expect("cpu mode2 search succeeds");

        let found = hits.into_inner().expect("hits inner");
        assert_eq!(found.len(), 3);
        for w in &found {
            assert!(w.address.starts_with("0x00"), "address was {}", w.address);
            assert!(w.mnemonic.is_none());
            assert_eq!(w.bits, 0);
            let mut key = [0u8; 32];
            hex::decode_to_slice(&w.private_key, &mut key).expect("hex privkey");
            let verified = derive_wallet_from_private_key(&key).expect("verify key");
            assert_eq!(verified.address, w.address);
        }
    }

    #[test]
    fn cpu_mode1_with_multi_passphrase_finds_verified_wallets() {
        let filter = CompiledFilter::compile(&VanitySpec {
            prefix: "0x0".to_owned(),
            ..Default::default()
        })
        .expect("valid filter");

        let config = CpuSearchConfig {
            mode: GenerationMode::Mnemonic {
                bits: EntropyBits::Bits256,
                passphrases: vec!["alpha".to_owned(), "caf\u{00e9}".to_owned()],
                hd_path: DerivationPath::ethereum_default(),
            },
            filter,
            limit: Some(2),
            run_mode: RunMode::Live,
            threads: 2,
            extra_entropy: None,
        };

        let stop = Arc::new(AtomicBool::new(false));
        let stats = Arc::new(SearchStats::new());
        let hits: Mutex<Vec<Wallet>> = Mutex::new(Vec::new());

        run_cpu_search(&config, stop, stats, |w| {
            hits.lock().expect("hits lock").push(w);
        })
        .expect("cpu mode1 search succeeds");

        let found = hits.into_inner().expect("hits inner");
        assert_eq!(found.len(), 2);
        for w in &found {
            assert!(w.address.starts_with("0x0"));
            assert_eq!(w.bits, 256);
            let mnemonic = w.mnemonic.as_deref().expect("mnemonic present");
            let pass = w.passphrase.as_deref().unwrap_or("");
            let verified = crate::bip39::derive_wallet_from_mnemonic(
                mnemonic,
                pass,
                &DerivationPath::ethereum_default(),
            )
            .expect("re-derive wallet");
            assert_eq!(verified.address, w.address);
            assert_eq!(verified.private_key, w.private_key);
        }
    }

    #[test]
    fn cpu_create2_finds_verified_deterministic_salts() {
        let deployer = [0x11u8; 20];
        let init_code_hash = [0x22u8; 32];
        let filter = CompiledFilter::compile(&VanitySpec {
            prefix: "0x00".to_owned(),
            ..Default::default()
        })
        .expect("valid filter");

        let config = CpuSearchConfig {
            mode: GenerationMode::Create2 {
                deployer,
                init_code_hash,
            },
            filter,
            limit: Some(2),
            run_mode: RunMode::MemoryOnly,
            threads: 2,
            extra_entropy: Some(Zeroizing::new(b"create2-user-seed".to_vec())),
        };

        let stop = Arc::new(AtomicBool::new(false));
        let stats = Arc::new(SearchStats::new());
        let hits: Mutex<Vec<Wallet>> = Mutex::new(Vec::new());

        run_cpu_search(&config, stop, stats, |w| {
            hits.lock().expect("hits lock").push(w);
        })
        .expect("cpu create2 succeeds");

        let found = hits.into_inner().expect("hits inner");
        assert_eq!(found.len(), 2);
        for w in &found {
            assert!(w.is_create2());
            assert!(w.address.starts_with("0x00"));
            let mut salt = [0u8; 32];
            hex::decode_to_slice(&w.private_key, &mut salt).expect("salt hex");
            let verified = derive_create2_wallet(&deployer, &salt, &init_code_hash);
            assert_eq!(verified.checksum_address, w.checksum_address);
        }
    }
}
