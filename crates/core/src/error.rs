//! Error types for core cryptographic derivation and vanity search.

use thiserror::Error;

/// Errors returned by cryptographic derivation, filter parsing, or CPU search routines.
#[derive(Debug, Error)]
pub enum CoreError {
    /// Entropy byte slice length is neither 16 bytes (128-bit) nor 32 bytes (256-bit).
    #[error("invalid entropy length {0}: expected 16 (128-bit) or 32 (256-bit) bytes")]
    InvalidEntropyLength(usize),

    /// A BIP-39 mnemonic failed validation or word lookup.
    #[error("invalid BIP-39 mnemonic: {0}")]
    InvalidMnemonic(String),

    /// A BIP-32/BIP-44 derivation path string is malformed.
    #[error("invalid HD derivation path `{0}`")]
    InvalidHdPath(String),

    /// A hexadecimal vanity filter contains non-hex characters or exceeds 40 nibbles.
    #[error("invalid hex filter for `{field}`: `{value}`")]
    InvalidHexFilter {
        /// Filter field name (`prefix`, `suffix`, or `contains`).
        field: &'static str,
        /// Rejected input string.
        value: String,
    },

    /// A regular expression filter failed to compile.
    #[error("invalid regex filter: {0}")]
    InvalidRegex(#[from] regex::Error),

    /// An extended PCRE/Oniguruma regular expression filter failed to compile.
    #[error("invalid extended regex filter: {0}")]
    InvalidExtendedRegex(#[from] Box<fancy_regex::Error>),

    /// A 32-byte secp256k1 scalar was zero or exceeded the curve order.
    #[error("invalid secp256k1 private key scalar")]
    InvalidPrivateKey,

    /// Operating system CSPRNG failed to produce random bytes.
    #[error("OS CSPRNG error: {0}")]
    EntropySource(String),

    /// BIP-32/BIP-44 key derivation failed.
    #[error("key derivation failed: {0}")]
    DerivationFailed(String),
}
