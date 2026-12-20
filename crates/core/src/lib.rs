//! Core domain types, BIP-39/BIP-44 cryptography, vanity matching, and multi-threaded CPU engine
//! for Ecclesia Vanity.

pub mod bip39;
pub mod cpu;
pub mod error;
pub mod hd;
pub mod vanity;
pub mod wallet;

pub use bip39::{
    EntropyBits, PreparedHmacSha512, PreparedPassphrase, derive_wallet_from_entropy,
    derive_wallet_from_mnemonic, derive_wallet_from_private_key, english_wordlist,
    entropy_to_mnemonic, entropy_to_mnemonic_buf, mnemonic_to_seed, normalize_nfkd,
};
pub use cpu::{CpuSearchConfig, SearchStats, run_cpu_search};
pub use error::CoreError;
pub use hd::{
    ChildIndex, DerivationPath, add_u64_to_private_key, affine_point_to_address,
    build_secp256k1_gtable_bytes, derive_private_key, format_eip55_address, format_hex_address,
    keccak256_address, normalize_private_key_bytes, private_key_to_address,
};
pub use vanity::{
    CompiledFilter, ContainsMode, DifficultyEstimate, GpuFilterHints, GpuPairHint,
    PrefixSuffixRule, RegexEngine, VanitySpec,
};
pub use wallet::{GenerationMode, RunMode, Wallet};
