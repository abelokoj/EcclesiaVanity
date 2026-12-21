//! Single-GPU and Multi-GPU OpenCL vanity search orchestrator with independent CPU verification.

use std::{
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use ecclesia_vanity_core::{
    CompiledFilter, ContainsMode, CpuSearchConfig, DerivationPath, EntropyBits, GenerationMode,
    PreparedPassphrase, RunMode, SearchStats, Wallet, add_u64_to_private_key,
    build_secp256k1_gtable_bytes, derive_wallet_from_entropy, derive_wallet_from_private_key,
    english_wordlist, fill_csprng_mixed, normalize_private_key_bytes, run_cpu_search,
};
use zeroize::Zeroizing;

use crate::{
    error::GpuError,
    opencl::{
        Buffer, CL_MEM_READ_ONLY, CL_MEM_READ_WRITE, CL_MEM_WRITE_ONLY, DeviceSession, list_devices,
    },
};

/// Serializes GPU run lifecycles so rapid Force-Stop -> immediate Start never causes overlapping
/// OpenCL context/VRAM contention while a previous device teardown is still flushing.
static GPU_SESSION_LOCK: Mutex<()> = Mutex::new(());

struct VramZeroizeGuard<'a> {
    session: &'a DeviceSession,
    buffers: Vec<&'a Buffer>,
}

impl<'a> VramZeroizeGuard<'a> {
    fn new(session: &'a DeviceSession, buffers: Vec<&'a Buffer>) -> Self {
        Self { session, buffers }
    }
}

impl Drop for VramZeroizeGuard<'_> {
    fn drop(&mut self) {
        let _ = self.session.finish();
        for buf in &self.buffers {
            self.session.zeroize_buffer(buf);
        }
    }
}

const SECP256K1_CL: &str = include_str!("kernels/secp256k1.cl");
const KECCAK256_CL: &str = include_str!("kernels/keccak256.cl");
const SHA2_CL: &str = include_str!("kernels/sha2.cl");
const VANITY_MATCH_CL: &str = include_str!("kernels/vanity_match.cl");
const MODE2_PRIVKEY_CL: &str = include_str!("kernels/mode2_privkey.cl");
const MODE1_MNEMONIC_CL: &str = include_str!("kernels/mode1_mnemonic.cl");

const MODE2_STEPS_PER_ROUND: u32 = 64;
const MAX_HITS_PER_LAUNCH: usize = 4096;
const GPU_SALT_STRIDE: usize = 256;
const MAX_GPU_SALT_LEN: usize = 240;
const MAX_HD_PATH_LEN: usize = 16;

static GTABLE_BYTES: LazyLock<Vec<u8>> = LazyLock::new(build_secp256k1_gtable_bytes);

static WORDLIST_BUFFERS: LazyLock<(Vec<u8>, Vec<u8>)> = LazyLock::new(|| {
    let words = english_wordlist();
    let mut chars = vec![0u8; 2048 * 8];
    let mut lens = vec![0u8; 2048];
    for (i, w) in words.iter().enumerate() {
        let bytes = w.as_bytes();
        let len = bytes.len().min(8);
        lens[i] = len as u8;
        chars[i * 8..i * 8 + len].copy_from_slice(&bytes[..len]);
    }
    (chars, lens)
});

/// GPU device selection policy.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum DeviceSelection {
    /// Automatically pick the highest-throughput OpenCL GPU (device 0).
    #[default]
    Auto,
    /// Run on a specific zero-based GPU index.
    Single(usize),
    /// Run concurrently across an explicit list of GPU indices.
    Indices(Vec<usize>),
    /// Run concurrently across every detected OpenCL GPU.
    All,
}

/// Configuration for a GPU vanity search run.
#[derive(Debug, Clone)]
pub struct GpuSearchConfig {
    /// Wallet generation mode (Mode 1 Mnemonic + Passphrase, Mode 2 PrivateKeyOnly, or Mode 3 CREATE2).
    pub mode: GenerationMode,
    /// Compiled vanity filter (GPU uses nibble hints; CPU performs exact final verification).
    pub filter: CompiledFilter,
    /// Optional match count limit (`None` = run until stopped).
    pub limit: Option<u64>,
    /// Live, MemoryOnly, or DryRun execution mode.
    pub run_mode: RunMode,
    /// Target GPU selection (Auto, Single, explicit Indices, or All GPUs).
    pub devices: DeviceSelection,
    /// Optional work-item batch size override per GPU launch (`None` = auto-tuned per device).
    pub batch_size: Option<u32>,
    /// Thermal duty cycle percentage (`25..=100`; `100` = full throttle, `75` = cool, `50` = quiet).
    pub duty_percent: u8,
    /// Optional extra user entropy mixed into OS CSPRNG via HKDF-SHA512 (never weakens OS RNG).
    pub extra_entropy: Option<Zeroizing<Vec<u8>>>,
}

/// Binary layout matching OpenCL `PairRule` in `kernels/vanity_match.cl`.
#[repr(C)]
#[derive(Clone, Copy)]
struct ClPairRule {
    prefix: [u8; 40],
    suffix: [u8; 40],
    prefix_len: u32,
    suffix_len: u32,
}

impl ClPairRule {
    const ZERO: Self = Self {
        prefix: [0u8; 40],
        suffix: [0u8; 40],
        prefix_len: 0,
        suffix_len: 0,
    };
}

/// Binary layout matching OpenCL `FilterConfig` in `kernels/vanity_match.cl`.
#[repr(C)]
#[derive(Clone, Copy)]
struct ClFilterConfig {
    pairs: [ClPairRule; 32],
    contains: [u8; 8 * 40],
    contains_lens: [u8; 8],
    pair_count: u32,
    contains_count: u32,
    contains_all: u32,
    _pad: u32,
}

impl ClFilterConfig {
    fn from_filter(filter: &CompiledFilter) -> Self {
        let hints = filter.gpu_hints();
        let mut cfg = Self {
            pairs: [ClPairRule::ZERO; 32],
            contains: [0u8; 8 * 40],
            contains_lens: [0u8; 8],
            pair_count: hints.pairs.len().min(32) as u32,
            contains_count: hints.contains.len().min(8) as u32,
            contains_all: u32::from(hints.contains_mode == ContainsMode::All),
            _pad: 0,
        };
        for (idx, pair) in hints.pairs.iter().take(32).enumerate() {
            let p_len = pair.prefix.len().min(40);
            let s_len = pair.suffix.len().min(40);
            cfg.pairs[idx].prefix[..p_len].copy_from_slice(&pair.prefix[..p_len]);
            cfg.pairs[idx].suffix[..s_len].copy_from_slice(&pair.suffix[..s_len]);
            cfg.pairs[idx].prefix_len = p_len as u32;
            cfg.pairs[idx].suffix_len = s_len as u32;
        }
        for (idx, pat) in hints.contains.iter().take(8).enumerate() {
            let len = pat.len().min(40);
            cfg.contains_lens[idx] = len as u8;
            cfg.contains[idx * 40..idx * 40 + len].copy_from_slice(&pat[..len]);
        }
        cfg
    }

    fn as_bytes(&self) -> &[u8] {
        // SAFETY: `ClFilterConfig` is `#[repr(C)]` containing only aligned integer/byte arrays.
        unsafe {
            std::slice::from_raw_parts(
                (self as *const Self).cast::<u8>(),
                std::mem::size_of::<Self>(),
            )
        }
    }
}

/// Binary layout matching OpenCL `HdPathConfig` in `kernels/mode1_mnemonic.cl`.
#[repr(C)]
#[derive(Clone, Copy)]
struct ClHdPathConfig {
    indices: [u32; MAX_HD_PATH_LEN],
    len: u32,
}

impl ClHdPathConfig {
    fn from_path(path: &DerivationPath) -> Result<Self, GpuError> {
        let parts = path.indices();
        if parts.len() > MAX_HD_PATH_LEN {
            return Err(GpuError::PathTooLong {
                len: parts.len(),
                max: MAX_HD_PATH_LEN,
            });
        }
        let mut cfg = Self {
            indices: [0u32; MAX_HD_PATH_LEN],
            len: parts.len() as u32,
        };
        for (i, &child) in parts.iter().enumerate() {
            cfg.indices[i] = u32::from_be_bytes(child.to_be_bytes());
        }
        Ok(cfg)
    }

    fn as_bytes(&self) -> &[u8] {
        // SAFETY: `ClHdPathConfig` is `#[repr(C)]` containing only `u32` fields with no padding.
        unsafe {
            std::slice::from_raw_parts(
                (self as *const Self).cast::<u8>(),
                std::mem::size_of::<Self>(),
            )
        }
    }
}

/// Resolves a [`DeviceSelection`] into concrete zero-based GPU indices.
pub fn resolve_device_indices(selection: &DeviceSelection) -> Result<Vec<usize>, GpuError> {
    let devices = list_devices()?;
    if devices.is_empty() {
        return Err(GpuError::NoDevicesAvailable);
    }
    match selection {
        DeviceSelection::Auto => Ok(vec![0]),
        DeviceSelection::Single(idx) => {
            if *idx >= devices.len() {
                return Err(GpuError::DeviceNotFound {
                    requested: *idx,
                    available: devices.len(),
                });
            }
            Ok(vec![*idx])
        }
        DeviceSelection::Indices(list) => {
            if list.is_empty() {
                return Ok(vec![0]);
            }
            let mut unique = Vec::with_capacity(list.len());
            for &idx in list {
                if idx >= devices.len() {
                    return Err(GpuError::DeviceNotFound {
                        requested: idx,
                        available: devices.len(),
                    });
                }
                if !unique.contains(&idx) {
                    unique.push(idx);
                }
            }
            Ok(unique)
        }
        DeviceSelection::All => Ok((0..devices.len()).collect()),
    }
}

/// Runs vanity address search on one or more OpenCL GPUs until `limit` is reached or `stop` is set.
///
/// Every candidate match reported by the GPU is independently re-derived and verified on the CPU
/// through `ecclesia-vanity-core` before `on_match` is invoked.
pub fn run_gpu_search<F>(
    config: &GpuSearchConfig,
    stop: Arc<AtomicBool>,
    stats: Arc<SearchStats>,
    on_match: F,
) -> Result<(), GpuError>
where
    F: Fn(Wallet) + Send + Sync,
{
    // Mode 3 (CREATE2) is pure 85-byte Keccak-256 with no secp256k1 point arithmetic; the
    // multi-core stack-allocated CPU engine runs at tens of millions of salts/s across all OSes.
    if matches!(config.mode, GenerationMode::Create2 { .. }) {
        let cpu_cfg = CpuSearchConfig {
            mode: config.mode.clone(),
            filter: config.filter.clone(),
            limit: config.limit,
            run_mode: config.run_mode,
            threads: 0,
            extra_entropy: config.extra_entropy.clone(),
        };
        return run_cpu_search(&cpu_cfg, stop, stats, on_match).map_err(GpuError::Core);
    }

    // Acquire process-wide GPU lifecycle guard without blocking Force-Stop responsiveness.
    let _gpu_guard = loop {
        if stop.load(Ordering::Acquire) {
            return Ok(());
        }
        match GPU_SESSION_LOCK.try_lock() {
            Ok(guard) => break guard,
            Err(std::sync::TryLockError::Poisoned(p)) => break p.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => {
                thread::sleep(Duration::from_millis(5));
            }
        }
    };

    let target_indices = resolve_device_indices(&config.devices)?;
    let filter_ref = &config.filter;
    let mode_ref = &config.mode;
    let limit = config.limit;
    let run_mode = config.run_mode;
    let batch_override = config.batch_size;
    let duty_percent = config.duty_percent.clamp(25, 100);
    let extra_entropy_ref = config.extra_entropy.as_deref().map(Vec::as_slice);
    let on_match_ref = &on_match;

    // Validate mode-specific limits before spawning device threads.
    let prepared_salts: Vec<PreparedPassphrase> = match mode_ref {
        GenerationMode::Mnemonic {
            passphrases,
            hd_path,
            ..
        } => {
            let _ = ClHdPathConfig::from_path(hd_path)?;
            let list = if passphrases.is_empty() {
                vec![PreparedPassphrase::new("")]
            } else {
                passphrases
                    .iter()
                    .map(|p| PreparedPassphrase::new(p))
                    .collect()
            };
            for item in &list {
                if item.salt.len() > MAX_GPU_SALT_LEN {
                    return Err(GpuError::SaltTooLong {
                        len: item.salt.len(),
                        max: MAX_GPU_SALT_LEN,
                    });
                }
            }
            list
        }
        GenerationMode::PrivateKeyOnly | GenerationMode::Create2 { .. } => Vec::new(),
    };
    let salts_ref = &prepared_salts;

    let first_err: Mutex<Option<GpuError>> = Mutex::new(None);
    let err_ref = &first_err;

    thread::scope(|scope| {
        for (worker_ordinal, &dev_idx) in target_indices.iter().enumerate() {
            let stop_clone = Arc::clone(&stop);
            let stats_clone = Arc::clone(&stats);
            scope.spawn(move || {
                let res = match mode_ref {
                    GenerationMode::PrivateKeyOnly => run_mode2_on_device(
                        dev_idx,
                        filter_ref,
                        limit,
                        run_mode,
                        batch_override,
                        duty_percent,
                        extra_entropy_ref,
                        &stop_clone,
                        &stats_clone,
                        on_match_ref,
                    ),
                    GenerationMode::Mnemonic { bits, hd_path, .. } => run_mode1_on_device(
                        dev_idx,
                        worker_ordinal,
                        *bits,
                        salts_ref,
                        hd_path,
                        filter_ref,
                        limit,
                        run_mode,
                        batch_override,
                        duty_percent,
                        extra_entropy_ref,
                        &stop_clone,
                        &stats_clone,
                        on_match_ref,
                    ),
                    GenerationMode::Create2 { .. } => Ok(()),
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

fn default_mode2_items(compute_units: u32) -> u32 {
    let cu = compute_units.max(4);
    let raw = cu.saturating_mul(2048);
    align_up_u32(raw.clamp(16_384, 262_144), 256)
}

fn default_mode1_items(compute_units: u32) -> u32 {
    let cu = compute_units.max(4);
    let raw = cu.saturating_mul(512);
    align_up_u32(raw.clamp(4_096, 65_536), 128)
}

fn align_up_u32(val: u32, align: u32) -> u32 {
    let rem = val % align;
    if rem == 0 { val } else { val + (align - rem) }
}

fn fill_csprng(buf: &mut [u8], extra_entropy: Option<&[u8]>) -> Result<(), GpuError> {
    fill_csprng_mixed(buf, extra_entropy).map_err(GpuError::Core)
}

/// Inserts a responsive thermal cool-down pause after each GPU batch when `duty_percent < 100`.
fn throttle_gpu_batch(batch_elapsed: Duration, duty_percent: u8, stop: &AtomicBool) {
    if duty_percent >= 100 || stop.load(Ordering::Acquire) {
        return;
    }
    let duty = f64::from(duty_percent.clamp(25, 99));
    let idle_ratio = (100.0 - duty) / duty;
    let sleep_secs = (batch_elapsed.as_secs_f64() * idle_ratio).clamp(0.002, 0.400);
    let deadline = Instant::now() + Duration::from_secs_f64(sleep_secs);
    while !stop.load(Ordering::Acquire) && Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(Instant::now());
        thread::sleep(remaining.min(Duration::from_millis(5)));
    }
}

fn claim_match_slot(limit: Option<u64>, stats: &SearchStats, stop: &AtomicBool) -> bool {
    let (claimed, reached) = stats.try_claim_match(limit);
    if reached {
        stop.store(true, Ordering::Release);
    }
    claimed
}

#[allow(clippy::too_many_arguments)]
fn run_mode2_on_device<F>(
    dev_idx: usize,
    filter: &CompiledFilter,
    limit: Option<u64>,
    run_mode: RunMode,
    batch_override: Option<u32>,
    duty_percent: u8,
    extra_entropy: Option<&[u8]>,
    stop: &AtomicBool,
    stats: &SearchStats,
    on_match: &F,
) -> Result<(), GpuError>
where
    F: Fn(Wallet) + Send + Sync,
{
    if stop.load(Ordering::Acquire) {
        return Ok(());
    }
    let session = DeviceSession::open(dev_idx)?;
    let num_items = match batch_override {
        Some(v) if v > 0 => align_up_u32(v.max(256), 64),
        _ => default_mode2_items(session.info.compute_units),
    };

    let source = format!("{SECP256K1_CL}\n{KECCAK256_CL}\n{VANITY_MATCH_CL}\n{MODE2_PRIVKEY_CL}");
    let program = session.build_program(&source)?;
    if stop.load(Ordering::Acquire) {
        return Ok(());
    }
    let init_kernel = program.create_kernel("init_privkey_points")?;
    let search_kernel = program.create_kernel("search_privkey_batch")?;

    let gtable_buf = session.create_buffer_from_bytes(CL_MEM_READ_ONLY, &GTABLE_BYTES)?;
    let filter_cfg = ClFilterConfig::from_filter(filter);
    let filter_buf = session.create_buffer_from_bytes(CL_MEM_READ_ONLY, filter_cfg.as_bytes())?;

    // Draw independent 256-bit OS CSPRNG (+ optional HKDF-SHA512 user entropy) base private keys.
    let mut base_keys_raw = Zeroizing::new(vec![0u8; (num_items as usize) * 32]);
    fill_csprng(&mut base_keys_raw, extra_entropy)?;
    for chunk in base_keys_raw.as_chunks_mut::<32>().0 {
        *chunk = normalize_private_key_bytes(chunk);
    }

    let base_keys_buf = session.create_buffer_from_bytes(CL_MEM_READ_ONLY, &base_keys_raw)?;
    let points_buf = session.create_buffer(CL_MEM_READ_WRITE, (num_items as usize) * 64)?;
    let hits_buf = session.create_buffer(CL_MEM_WRITE_ONLY, MAX_HITS_PER_LAUNCH * 8)?;
    let hit_count_buf = session.create_buffer(CL_MEM_READ_WRITE, 4)?;
    let _vram_guard = VramZeroizeGuard::new(&session, vec![&base_keys_buf, &points_buf]);

    // Initialize P_0 = k_0 * G on GPU once; subsequent rounds advance P -> P + 64*G in VRAM.
    init_kernel.set_arg_buffer(0, &base_keys_buf)?;
    init_kernel.set_arg_buffer(1, &gtable_buf)?;
    init_kernel.set_arg_buffer(2, &points_buf)?;
    init_kernel.set_arg_u32(3, num_items)?;
    session.enqueue_nd_range(&init_kernel, num_items as usize, None)?;
    session.finish()?;
    if stop.load(Ordering::Acquire) {
        return Ok(());
    }

    let dry_run_flag = u32::from(run_mode == RunMode::DryRun);
    search_kernel.set_arg_buffer(0, &points_buf)?;
    search_kernel.set_arg_buffer(1, &gtable_buf)?;
    search_kernel.set_arg_buffer(2, &filter_buf)?;
    search_kernel.set_arg_buffer(3, &hits_buf)?;
    search_kernel.set_arg_buffer(4, &hit_count_buf)?;
    search_kernel.set_arg_u32(5, MAX_HITS_PER_LAUNCH as u32)?;
    search_kernel.set_arg_u32(6, num_items)?;
    search_kernel.set_arg_u32(7, MODE2_STEPS_PER_ROUND)?;
    search_kernel.set_arg_u32(8, dry_run_flag)?;

    let zero_u32 = 0u32.to_le_bytes();
    let mut count_bytes = [0u8; 4];
    let mut hit_bytes = vec![0u8; MAX_HITS_PER_LAUNCH * 8];
    // Re-seed every GPU lane with fresh 256-bit OS CSPRNG base keys every 2^20 steps per lane
    // (`16_384 * 64 = 1_048_576`), matching CPU's `MODE2_RESEED_INTERVAL` so long runs never keep
    // unbounded consecutive key walks on a single lane.
    const MODE2_RESEED_ROUNDS: u64 = 16_384;
    let mut round_in_epoch: u64 = 0;

    while !stop.load(Ordering::Acquire) {
        if round_in_epoch >= MODE2_RESEED_ROUNDS {
            fill_csprng(&mut base_keys_raw, extra_entropy)?;
            for chunk in base_keys_raw.as_chunks_mut::<32>().0 {
                *chunk = normalize_private_key_bytes(chunk);
            }
            session.write_buffer(&base_keys_buf, &base_keys_raw)?;
            session.enqueue_nd_range(&init_kernel, num_items as usize, None)?;
            session.finish()?;
            if stop.load(Ordering::Acquire) {
                break;
            }
            round_in_epoch = 0;
        }

        let batch_start = Instant::now();
        if dry_run_flag == 0 {
            session.write_buffer(&hit_count_buf, &zero_u32)?;
        }
        session.enqueue_nd_range(&search_kernel, num_items as usize, None)?;
        session.flush()?;

        if dry_run_flag != 0 {
            session.finish()?;
            if stop.load(Ordering::Acquire) {
                break;
            }
            stats.add_checked(u64::from(num_items) * u64::from(MODE2_STEPS_PER_ROUND));
            round_in_epoch += 1;
            throttle_gpu_batch(batch_start.elapsed(), duty_percent, stop);
            continue;
        }

        session.read_buffer(&hit_count_buf, &mut count_bytes)?;
        if stop.load(Ordering::Acquire) {
            break;
        }
        let raw_hits = u32::from_le_bytes(count_bytes) as usize;
        let to_read = raw_hits.min(MAX_HITS_PER_LAUNCH);

        if to_read > 0 {
            let byte_len = to_read * 8;
            session.read_buffer(&hits_buf, &mut hit_bytes[..byte_len])?;
            let round_base_offset = round_in_epoch.saturating_mul(u64::from(MODE2_STEPS_PER_ROUND));

            for i in 0..to_read {
                if stop.load(Ordering::Acquire) {
                    break;
                }
                let off = i * 8;
                let work_item = u32::from_le_bytes([
                    hit_bytes[off],
                    hit_bytes[off + 1],
                    hit_bytes[off + 2],
                    hit_bytes[off + 3],
                ]) as usize;
                let step_in_round = u32::from_le_bytes([
                    hit_bytes[off + 4],
                    hit_bytes[off + 5],
                    hit_bytes[off + 6],
                    hit_bytes[off + 7],
                ]);

                if work_item >= num_items as usize {
                    continue;
                }
                let mut base_key = Zeroizing::new([0u8; 32]);
                base_key.copy_from_slice(&base_keys_raw[work_item * 32..(work_item + 1) * 32]);
                let total_offset = round_base_offset + u64::from(step_in_round);
                let privkey = Zeroizing::new(add_u64_to_private_key(&base_key, total_offset));

                // Independent CPU verification before accepting any hit.
                if let Ok(wallet) = derive_wallet_from_private_key(&privkey)
                    && filter.matches_hex_str(&wallet.address)
                {
                    if !claim_match_slot(limit, stats, stop) {
                        break;
                    }
                    on_match(wallet);
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                }
            }
        }

        stats.add_checked(u64::from(num_items) * u64::from(MODE2_STEPS_PER_ROUND));
        round_in_epoch += 1;
        throttle_gpu_batch(batch_start.elapsed(), duty_percent, stop);
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn run_mode1_on_device<F>(
    dev_idx: usize,
    worker_ordinal: usize,
    bits: EntropyBits,
    salts: &[PreparedPassphrase],
    hd_path: &DerivationPath,
    filter: &CompiledFilter,
    limit: Option<u64>,
    run_mode: RunMode,
    batch_override: Option<u32>,
    duty_percent: u8,
    extra_entropy: Option<&[u8]>,
    stop: &AtomicBool,
    stats: &SearchStats,
    on_match: &F,
) -> Result<(), GpuError>
where
    F: Fn(Wallet) + Send + Sync,
{
    if stop.load(Ordering::Acquire) {
        return Ok(());
    }
    let session = DeviceSession::open(dev_idx)?;
    let num_items = match batch_override {
        Some(v) if v > 0 => align_up_u32(v.max(128), 64),
        _ => default_mode1_items(session.info.compute_units),
    };

    let source = format!(
        "{SECP256K1_CL}\n{KECCAK256_CL}\n{SHA2_CL}\n{VANITY_MATCH_CL}\n{MODE1_MNEMONIC_CL}"
    );
    let program = session.build_program(&source)?;
    if stop.load(Ordering::Acquire) {
        return Ok(());
    }
    let kernel = program.create_kernel("search_mnemonic_batch")?;

    let gtable_buf = session.create_buffer_from_bytes(CL_MEM_READ_ONLY, &GTABLE_BYTES)?;
    let (wl_chars, wl_lens) = &*WORDLIST_BUFFERS;
    let wl_chars_buf = session.create_buffer_from_bytes(CL_MEM_READ_ONLY, wl_chars)?;
    let wl_lens_buf = session.create_buffer_from_bytes(CL_MEM_READ_ONLY, wl_lens)?;

    let filter_cfg = ClFilterConfig::from_filter(filter);
    let filter_buf = session.create_buffer_from_bytes(CL_MEM_READ_ONLY, filter_cfg.as_bytes())?;
    let path_cfg = ClHdPathConfig::from_path(hd_path)?;
    let path_buf = session.create_buffer_from_bytes(CL_MEM_READ_ONLY, path_cfg.as_bytes())?;

    let num_salts = salts.len() as u32;
    let mut salt_data = Zeroizing::new(vec![0u8; salts.len() * GPU_SALT_STRIDE]);
    let mut salt_lens_bytes = Vec::with_capacity(salts.len() * 4);
    for (idx, item) in salts.iter().enumerate() {
        let len = item.salt.len();
        salt_data[idx * GPU_SALT_STRIDE..idx * GPU_SALT_STRIDE + len].copy_from_slice(&item.salt);
        salt_lens_bytes.extend_from_slice(&(len as u32).to_le_bytes());
    }
    let salt_data_buf = session.create_buffer_from_bytes(CL_MEM_READ_ONLY, &salt_data)?;
    let salt_lens_buf = session.create_buffer_from_bytes(CL_MEM_READ_ONLY, &salt_lens_bytes)?;

    let entropy_bytes = bits.byte_len();
    let batch_ent_len = (num_items as usize) * entropy_bytes;
    let entropies_buf = session.create_buffer(CL_MEM_READ_ONLY, batch_ent_len)?;
    let hits_buf = session.create_buffer(CL_MEM_WRITE_ONLY, MAX_HITS_PER_LAUNCH * 4)?;
    let hit_count_buf = session.create_buffer(CL_MEM_READ_WRITE, 4)?;
    let _vram_guard = VramZeroizeGuard::new(&session, vec![&entropies_buf, &salt_data_buf]);

    let dry_run_flag = u32::from(run_mode == RunMode::DryRun);
    kernel.set_arg_buffer(0, &entropies_buf)?;
    kernel.set_arg_buffer(1, &wl_chars_buf)?;
    kernel.set_arg_buffer(2, &wl_lens_buf)?;
    kernel.set_arg_buffer(3, &gtable_buf)?;
    kernel.set_arg_buffer(4, &filter_buf)?;
    kernel.set_arg_buffer(5, &path_buf)?;
    kernel.set_arg_buffer(6, &salt_data_buf)?;
    kernel.set_arg_buffer(7, &salt_lens_buf)?;
    kernel.set_arg_buffer(8, &hits_buf)?;
    kernel.set_arg_buffer(9, &hit_count_buf)?;
    kernel.set_arg_u32(10, MAX_HITS_PER_LAUNCH as u32)?;
    kernel.set_arg_u32(11, num_items)?;
    kernel.set_arg_u32(12, entropy_bytes as u32)?;
    kernel.set_arg_u32(13, num_salts)?;
    kernel.set_arg_u32(15, dry_run_flag)?;

    // Double-buffered host CSPRNG: fill next entropy buffer while GPU executes the current batch.
    let mut cur_ent = Zeroizing::new(vec![0u8; batch_ent_len]);
    let mut next_ent = Zeroizing::new(vec![0u8; batch_ent_len]);
    fill_csprng(&mut cur_ent, extra_entropy)?;

    let zero_u32 = 0u32.to_le_bytes();
    let mut count_bytes = [0u8; 4];
    let mut hit_bytes = vec![0u8; MAX_HITS_PER_LAUNCH * 4];
    let mut salt_offset: u32 = (worker_ordinal as u32) % num_salts;

    while !stop.load(Ordering::Acquire) {
        let batch_start = Instant::now();
        session.write_buffer(&entropies_buf, &cur_ent)?;
        if dry_run_flag == 0 {
            session.write_buffer(&hit_count_buf, &zero_u32)?;
        }
        kernel.set_arg_u32(14, salt_offset)?;
        session.enqueue_nd_range(&kernel, num_items as usize, None)?;
        session.flush()?;

        if stop.load(Ordering::Acquire) {
            break;
        }
        // Overlap next batch's OS CSPRNG fill with GPU execution!
        fill_csprng(&mut next_ent, extra_entropy)?;
        if stop.load(Ordering::Acquire) {
            break;
        }

        if dry_run_flag != 0 {
            session.finish()?;
            if stop.load(Ordering::Acquire) {
                break;
            }
            stats.add_checked(u64::from(num_items));
            salt_offset = salt_offset.wrapping_add(num_items) % num_salts;
            std::mem::swap(&mut cur_ent, &mut next_ent);
            throttle_gpu_batch(batch_start.elapsed(), duty_percent, stop);
            continue;
        }

        session.read_buffer(&hit_count_buf, &mut count_bytes)?;
        if stop.load(Ordering::Acquire) {
            break;
        }
        let raw_hits = u32::from_le_bytes(count_bytes) as usize;
        let to_read = raw_hits.min(MAX_HITS_PER_LAUNCH);

        if to_read > 0 {
            let byte_len = to_read * 4;
            session.read_buffer(&hits_buf, &mut hit_bytes[..byte_len])?;

            for i in 0..to_read {
                if stop.load(Ordering::Acquire) {
                    break;
                }
                let off = i * 4;
                let gid = u32::from_le_bytes([
                    hit_bytes[off],
                    hit_bytes[off + 1],
                    hit_bytes[off + 2],
                    hit_bytes[off + 3],
                ]) as usize;
                if gid >= num_items as usize {
                    continue;
                }
                let ent_slice = &cur_ent[gid * entropy_bytes..(gid + 1) * entropy_bytes];
                let s_idx = if num_salts > 1 {
                    (salt_offset.wrapping_add(gid as u32) % num_salts) as usize
                } else {
                    0
                };
                let pass_display = &salts[s_idx].display;

                // Independent CPU verification before accepting any hit.
                if let Ok(wallet) = derive_wallet_from_entropy(ent_slice, pass_display, hd_path)
                    && filter.matches_hex_str(&wallet.address)
                {
                    if !claim_match_slot(limit, stats, stop) {
                        break;
                    }
                    on_match(wallet);
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                }
            }
        }

        stats.add_checked(u64::from(num_items));
        salt_offset = salt_offset.wrapping_add(num_items) % num_salts;
        std::mem::swap(&mut cur_ent, &mut next_ent);
        throttle_gpu_batch(batch_start.elapsed(), duty_percent, stop);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use ecclesia_vanity_core::VanitySpec;

    use super::*;

    /// Enumerates OpenCL devices for GPU kernel tests. When `EV_REQUIRE_GPU=1` is set (e.g. on
    /// GPU dev machines or PoCL-enabled CI runners), missing OpenCL devices fail the test loudly
    /// instead of skipping silently.
    fn test_opencl_devices(test_name: &str) -> Option<Vec<crate::opencl::GpuDeviceInfo>> {
        let required = std::env::var("EV_REQUIRE_GPU")
            .ok()
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        match list_devices() {
            Ok(devices) if !devices.is_empty() => Some(devices),
            Ok(_) => {
                assert!(
                    !required,
                    "{test_name}: EV_REQUIRE_GPU=1 is set but no OpenCL device was detected"
                );
                eprintln!(
                    "[SKIP] {test_name}: no OpenCL device detected (set EV_REQUIRE_GPU=1 to fail on missing OpenCL)"
                );
                None
            }
            Err(err) => {
                assert!(
                    !required,
                    "{test_name}: EV_REQUIRE_GPU=1 is set but OpenCL enumeration failed: {err}"
                );
                eprintln!(
                    "[SKIP] {test_name}: OpenCL unavailable ({err}) (set EV_REQUIRE_GPU=1 to fail on missing OpenCL)"
                );
                None
            }
        }
    }

    #[test]
    fn gpu_mode2_deterministic_known_answer_vector_exact_40char_match() {
        let Some(devices) =
            test_opencl_devices("gpu_mode2_deterministic_known_answer_vector_exact_40char_match")
        else {
            return;
        };

        // Test known private key: 1ab42cc412b618bdea3a599e3c9bae199ebf030895b039e9db1e30dafb12b727
        // Expected address: 0x9858effd232b4033e47d90003d41ec34ecaeda94
        let mut privkey = [0u8; 32];
        hex::decode_to_slice(
            "1ab42cc412b618bdea3a599e3c9bae199ebf030895b039e9db1e30dafb12b727",
            &mut privkey,
        )
        .expect("hex");
        let expected_w = derive_wallet_from_private_key(&privkey).expect("cpu");
        let filter = CompiledFilter::compile(&VanitySpec {
            prefix: expected_w.address.clone(),
            ..Default::default()
        })
        .expect("exact 40-char filter");
        let filter_cfg = ClFilterConfig::from_filter(&filter);
        let source =
            format!("{SECP256K1_CL}\n{KECCAK256_CL}\n{VANITY_MATCH_CL}\n{MODE2_PRIVKEY_CL}");

        // Exercise every detected OpenCL device (NVIDIA, AMD, Intel, or PoCL CPU) so secondary
        // vendor compilers are always verified alongside device 0.
        for dev in &devices {
            let session = DeviceSession::open(dev.index).expect("open opencl device");
            let program = session.build_program(&source).expect("build mode2");
            let init_kernel = program.create_kernel("init_privkey_points").expect("init");
            let search_kernel = program
                .create_kernel("search_privkey_batch")
                .expect("search");

            let gtable_buf = session
                .create_buffer_from_bytes(CL_MEM_READ_ONLY, &GTABLE_BYTES)
                .expect("gtable");
            let filter_buf = session
                .create_buffer_from_bytes(CL_MEM_READ_ONLY, filter_cfg.as_bytes())
                .expect("filter");
            let base_buf = session
                .create_buffer_from_bytes(CL_MEM_READ_ONLY, &privkey)
                .expect("base");
            let points_buf = session
                .create_buffer(CL_MEM_READ_WRITE, 64)
                .expect("points");
            let hits_buf = session.create_buffer(CL_MEM_WRITE_ONLY, 32).expect("hits");
            let hit_count_buf = session
                .create_buffer_from_bytes(CL_MEM_READ_WRITE, &0u32.to_le_bytes())
                .expect("count");

            init_kernel.set_arg_buffer(0, &base_buf).expect("i0");
            init_kernel.set_arg_buffer(1, &gtable_buf).expect("i1");
            init_kernel.set_arg_buffer(2, &points_buf).expect("i2");
            init_kernel.set_arg_u32(3, 1).expect("i3");
            session
                .enqueue_nd_range(&init_kernel, 1, None)
                .expect("init run");

            search_kernel.set_arg_buffer(0, &points_buf).expect("s0");
            search_kernel.set_arg_buffer(1, &gtable_buf).expect("s1");
            search_kernel.set_arg_buffer(2, &filter_buf).expect("s2");
            search_kernel.set_arg_buffer(3, &hits_buf).expect("s3");
            search_kernel.set_arg_buffer(4, &hit_count_buf).expect("s4");
            search_kernel.set_arg_u32(5, 4).expect("s5");
            search_kernel.set_arg_u32(6, 1).expect("s6");
            search_kernel.set_arg_u32(7, 64).expect("s7");
            search_kernel.set_arg_u32(8, 0).expect("s8");
            session
                .enqueue_nd_range(&search_kernel, 1, None)
                .expect("search run");

            let mut count_bytes = [0u8; 4];
            session
                .read_buffer(&hit_count_buf, &mut count_bytes)
                .expect("read");
            assert_eq!(
                u32::from_le_bytes(count_bytes),
                1,
                "Mode 2 GPU kernel failed exact 40-char match on device [{}] {} for {}",
                dev.index,
                dev.name,
                expected_w.address
            );
        }
    }

    #[test]
    fn gpu_mode1_deterministic_known_answer_vectors_exact_40char_match() {
        let Some(devices) =
            test_opencl_devices("gpu_mode1_deterministic_known_answer_vectors_exact_40char_match")
        else {
            return;
        };

        let source = format!(
            "{SECP256K1_CL}\n{KECCAK256_CL}\n{SHA2_CL}\n{VANITY_MATCH_CL}\n{MODE1_MNEMONIC_CL}"
        );
        let (wl_chars, wl_lens) = &*WORDLIST_BUFFERS;

        // Test vector 1: 12-word all-zero entropy, empty passphrase, m/44'/60'/0'/0/0
        let ent12 = [0u8; 16];
        let path_default = DerivationPath::ethereum_default();
        let expected_w = derive_wallet_from_entropy(&ent12, "", &path_default).expect("cpu w12");
        let filter12 = CompiledFilter::compile(&VanitySpec {
            prefix: expected_w.address.clone(),
            ..Default::default()
        })
        .expect("exact 40-char filter");
        let filter_cfg = ClFilterConfig::from_filter(&filter12);
        let path_cfg = ClHdPathConfig::from_path(&path_default).expect("path cfg");
        let prep = PreparedPassphrase::new("");
        let mut salt_data = vec![0u8; GPU_SALT_STRIDE];
        salt_data[..prep.salt.len()].copy_from_slice(&prep.salt);
        let salt_lens = (prep.salt.len() as u32).to_le_bytes();

        // Test vector 2: 24-word (>128-byte mnemonic) + NFKD passphrase + custom HD path m/44'/60'/0'/0/2
        let ent24: [u8; 32] = [
            6, 137, 161, 26, 237, 39, 33, 110, 228, 193, 105, 245, 181, 108, 133, 38, 168, 102,
            174, 148, 240, 219, 81, 74, 194, 162, 228, 218, 16, 148, 57, 156,
        ];
        let custom_path: DerivationPath = "m/44'/60'/0'/0/2".parse().expect("custom path");
        let expected_w24 =
            derive_wallet_from_entropy(&ent24, "caf\u{00e9}", &custom_path).expect("cpu w24");
        let filter24 = CompiledFilter::compile(&VanitySpec {
            prefix: expected_w24.address.clone(),
            ..Default::default()
        })
        .expect("exact 40-char filter 24");
        let filter_cfg24 = ClFilterConfig::from_filter(&filter24);
        let path_cfg24 = ClHdPathConfig::from_path(&custom_path).expect("path24");
        let prep24 = PreparedPassphrase::new("cafe\u{0301}");
        let mut salt_data24 = vec![0u8; GPU_SALT_STRIDE];
        salt_data24[..prep24.salt.len()].copy_from_slice(&prep24.salt);
        let salt_lens24 = (prep24.salt.len() as u32).to_le_bytes();

        for dev in &devices {
            let session = DeviceSession::open(dev.index).expect("open opencl device");
            let program = session.build_program(&source).expect("build mode1");
            let kernel = program
                .create_kernel("search_mnemonic_batch")
                .expect("kernel");

            let gtable_buf = session
                .create_buffer_from_bytes(CL_MEM_READ_ONLY, &GTABLE_BYTES)
                .expect("gtable");
            let wl_chars_buf = session
                .create_buffer_from_bytes(CL_MEM_READ_ONLY, wl_chars)
                .expect("wl_chars");
            let wl_lens_buf = session
                .create_buffer_from_bytes(CL_MEM_READ_ONLY, wl_lens)
                .expect("wl_lens");
            let filter_buf = session
                .create_buffer_from_bytes(CL_MEM_READ_ONLY, filter_cfg.as_bytes())
                .expect("filter");
            let path_buf = session
                .create_buffer_from_bytes(CL_MEM_READ_ONLY, path_cfg.as_bytes())
                .expect("path");
            let salt_data_buf = session
                .create_buffer_from_bytes(CL_MEM_READ_ONLY, &salt_data)
                .expect("salt_data");
            let salt_lens_buf = session
                .create_buffer_from_bytes(CL_MEM_READ_ONLY, &salt_lens)
                .expect("salt_lens");
            let ent_buf = session
                .create_buffer_from_bytes(CL_MEM_READ_ONLY, &ent12)
                .expect("ent");
            let hits_buf = session.create_buffer(CL_MEM_WRITE_ONLY, 16).expect("hits");
            let hit_count_buf = session
                .create_buffer_from_bytes(CL_MEM_READ_WRITE, &0u32.to_le_bytes())
                .expect("hit_count");

            kernel.set_arg_buffer(0, &ent_buf).expect("arg0");
            kernel.set_arg_buffer(1, &wl_chars_buf).expect("arg1");
            kernel.set_arg_buffer(2, &wl_lens_buf).expect("arg2");
            kernel.set_arg_buffer(3, &gtable_buf).expect("arg3");
            kernel.set_arg_buffer(4, &filter_buf).expect("arg4");
            kernel.set_arg_buffer(5, &path_buf).expect("arg5");
            kernel.set_arg_buffer(6, &salt_data_buf).expect("arg6");
            kernel.set_arg_buffer(7, &salt_lens_buf).expect("arg7");
            kernel.set_arg_buffer(8, &hits_buf).expect("arg8");
            kernel.set_arg_buffer(9, &hit_count_buf).expect("arg9");
            kernel.set_arg_u32(10, 4).expect("arg10");
            kernel.set_arg_u32(11, 1).expect("arg11");
            kernel.set_arg_u32(12, 16).expect("arg12");
            kernel.set_arg_u32(13, 1).expect("arg13");
            kernel.set_arg_u32(14, 0).expect("arg14");
            kernel.set_arg_u32(15, 0).expect("arg15");

            session.enqueue_nd_range(&kernel, 1, None).expect("enqueue");
            let mut count_bytes = [0u8; 4];
            session
                .read_buffer(&hit_count_buf, &mut count_bytes)
                .expect("read count");
            let count = u32::from_le_bytes(count_bytes);
            assert_eq!(
                count, 1,
                "12-word GPU kernel failed exact 40-char match on device [{}] {} for {}",
                dev.index, dev.name, expected_w.address
            );

            let filter_buf24 = session
                .create_buffer_from_bytes(CL_MEM_READ_ONLY, filter_cfg24.as_bytes())
                .expect("filter24");
            let path_buf24 = session
                .create_buffer_from_bytes(CL_MEM_READ_ONLY, path_cfg24.as_bytes())
                .expect("path24");
            let salt_data_buf24 = session
                .create_buffer_from_bytes(CL_MEM_READ_ONLY, &salt_data24)
                .expect("salt24");
            let salt_lens_buf24 = session
                .create_buffer_from_bytes(CL_MEM_READ_ONLY, &salt_lens24)
                .expect("saltlen24");
            let ent_buf24 = session
                .create_buffer_from_bytes(CL_MEM_READ_ONLY, &ent24)
                .expect("ent24");
            session
                .write_buffer(&hit_count_buf, &0u32.to_le_bytes())
                .expect("zero count");

            kernel.set_arg_buffer(0, &ent_buf24).expect("arg0");
            kernel.set_arg_buffer(4, &filter_buf24).expect("arg4");
            kernel.set_arg_buffer(5, &path_buf24).expect("arg5");
            kernel.set_arg_buffer(6, &salt_data_buf24).expect("arg6");
            kernel.set_arg_buffer(7, &salt_lens_buf24).expect("arg7");
            kernel.set_arg_u32(12, 32).expect("arg12");

            session
                .enqueue_nd_range(&kernel, 1, None)
                .expect("enqueue 24");
            session
                .read_buffer(&hit_count_buf, &mut count_bytes)
                .expect("read count 24");
            let count24 = u32::from_le_bytes(count_bytes);
            assert_eq!(
                count24, 1,
                "24-word NFKD custom-path GPU kernel failed exact 40-char match on device [{}] {} for {}",
                dev.index, dev.name, expected_w24.address
            );
        }
    }

    #[test]
    fn gpu_mode2_matches_cpu_verification_when_opencl_present() {
        let Some(_devices) =
            test_opencl_devices("gpu_mode2_matches_cpu_verification_when_opencl_present")
        else {
            return;
        };

        let filter = CompiledFilter::compile(&VanitySpec {
            prefix: "0x000".to_owned(),
            ..Default::default()
        })
        .expect("valid filter");

        let config = GpuSearchConfig {
            mode: GenerationMode::PrivateKeyOnly,
            filter: filter.clone(),
            limit: Some(5),
            run_mode: RunMode::Live,
            devices: DeviceSelection::Single(0),
            batch_size: Some(4096),
            duty_percent: 100,
            extra_entropy: Some(Zeroizing::new(b"gpu-diceware-test".to_vec())),
        };

        let stop = Arc::new(AtomicBool::new(false));
        let stats = Arc::new(SearchStats::new());
        let hits: Mutex<Vec<Wallet>> = Mutex::new(Vec::new());

        run_gpu_search(&config, stop, Arc::clone(&stats), |w| {
            hits.lock().expect("hits lock").push(w);
        })
        .expect("gpu mode2 search succeeds");

        let found = hits.into_inner().expect("hits inner");
        assert_eq!(found.len(), 5);
        for w in &found {
            assert!(w.address.starts_with("0x000"), "address was {}", w.address);
            let mut key = [0u8; 32];
            hex::decode_to_slice(&w.private_key, &mut key).expect("valid hex key");
            let rederived = derive_wallet_from_private_key(&key).expect("re-derive");
            assert_eq!(rederived.address, w.address);
        }
    }

    #[test]
    fn gpu_mode1_24word_multi_passphrase_and_custom_path_verified() {
        let Some(_devices) =
            test_opencl_devices("gpu_mode1_24word_multi_passphrase_and_custom_path_verified")
        else {
            return;
        };

        let custom_path: DerivationPath = "m/44'/60'/0'/0/2".parse().expect("valid hd path");
        let filter = CompiledFilter::compile(&VanitySpec {
            prefix: "0x00".to_owned(),
            ..Default::default()
        })
        .expect("valid filter");

        let config = GpuSearchConfig {
            mode: GenerationMode::Mnemonic {
                bits: EntropyBits::Bits256,
                passphrases: vec![
                    "alpha".to_owned(),
                    "caf\u{00e9}".to_owned(),
                    "ecclesia-vault-phrase".to_owned(),
                ],
                hd_path: custom_path.clone(),
            },
            filter,
            limit: Some(3),
            run_mode: RunMode::Live,
            devices: DeviceSelection::Single(0),
            batch_size: Some(2048),
            duty_percent: 75,
            extra_entropy: None,
        };

        let stop = Arc::new(AtomicBool::new(false));
        let stats = Arc::new(SearchStats::new());
        let hits: Mutex<Vec<Wallet>> = Mutex::new(Vec::new());

        run_gpu_search(&config, stop, stats, |w| {
            hits.lock().expect("hits lock").push(w);
        })
        .expect("gpu mode1 search succeeds");

        let found = hits.into_inner().expect("hits inner");
        assert_eq!(found.len(), 3);
        for w in &found {
            assert!(w.address.starts_with("0x00"), "address was {}", w.address);
            assert_eq!(w.bits, 256);
            assert_eq!(w.hd_path.as_deref(), Some("m/44'/60'/0'/0/2"));
            let mnemonic = w.mnemonic.as_deref().expect("mnemonic");
            let pass = w.passphrase.as_deref().unwrap_or("");
            let verified =
                ecclesia_vanity_core::derive_wallet_from_mnemonic(mnemonic, pass, &custom_path)
                    .expect("cpu verify");
            assert_eq!(verified.address, w.address);
            assert_eq!(verified.private_key, w.private_key);
        }
    }

    #[test]
    fn gpu_multi_device_all_gpus_verified() {
        let Some(_devices) = test_opencl_devices("gpu_multi_device_all_gpus_verified") else {
            return;
        };

        let filter = CompiledFilter::compile(&VanitySpec {
            prefix: "0x00".to_owned(),
            ..Default::default()
        })
        .expect("valid filter");

        let config = GpuSearchConfig {
            mode: GenerationMode::PrivateKeyOnly,
            filter,
            limit: Some(4),
            run_mode: RunMode::Live,
            devices: DeviceSelection::All,
            batch_size: Some(2048),
            duty_percent: 100,
            extra_entropy: None,
        };

        let stop = Arc::new(AtomicBool::new(false));
        let stats = Arc::new(SearchStats::new());
        let hits: Mutex<Vec<Wallet>> = Mutex::new(Vec::new());

        run_gpu_search(&config, stop, stats, |w| {
            hits.lock().expect("hits lock").push(w);
        })
        .expect("multi-gpu search succeeds");

        let found = hits.into_inner().expect("hits inner");
        assert_eq!(found.len(), 4);
        for w in &found {
            assert!(w.address.starts_with("0x00"));
        }
    }

    #[test]
    fn cl_filter_config_binary_layout_matches_opencl_kernel() {
        assert_eq!(std::mem::size_of::<ClPairRule>(), 88);
        assert_eq!(std::mem::size_of::<ClFilterConfig>(), 3160);
    }

    #[test]
    fn gpu_mode2_disjoint_multi_pair_rules_never_cross_match() {
        let Some(_devices) =
            test_opencl_devices("gpu_mode2_disjoint_multi_pair_rules_never_cross_match")
        else {
            return;
        };

        let spec = VanitySpec {
            rules: vec![
                ecclesia_vanity_core::PrefixSuffixRule::from_csv("0x00", "0"),
                ecclesia_vanity_core::PrefixSuffixRule::from_csv("0x11", "1"),
            ],
            ..Default::default()
        };
        let filter = CompiledFilter::compile(&spec).expect("valid disjoint multi-pair filter");
        assert_eq!(filter.gpu_hints().pairs.len(), 2);

        let config = GpuSearchConfig {
            mode: GenerationMode::PrivateKeyOnly,
            filter,
            limit: Some(6),
            run_mode: RunMode::Live,
            devices: DeviceSelection::Single(0),
            batch_size: Some(4096),
            duty_percent: 100,
            extra_entropy: None,
        };

        let stop = Arc::new(AtomicBool::new(false));
        let stats = Arc::new(SearchStats::new());
        let hits: Mutex<Vec<Wallet>> = Mutex::new(Vec::new());

        run_gpu_search(&config, stop, stats, |w| {
            hits.lock().expect("hits lock").push(w);
        })
        .expect("gpu multi-pair search succeeds");

        let found = hits.into_inner().expect("hits inner");
        assert_eq!(found.len(), 6);
        for w in &found {
            let pair1 = w.address.starts_with("0x00") && w.address.ends_with('0');
            let pair2 = w.address.starts_with("0x11") && w.address.ends_with('1');
            assert!(
                pair1 || pair2,
                "disjoint pair filter produced cross-match or invalid address: {}",
                w.address
            );
        }
    }
}
