//! Zero-allocation BIP-39 English mnemonic encoding, UTF-8 NFKD normalization,
//! and precomputed-midstate PBKDF2-HMAC-SHA512 seed derivation.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256, Sha512};
use unicode_normalization::UnicodeNormalization;
use zeroize::{Zeroize, Zeroizing};

use crate::{
    error::CoreError,
    hd::{
        DerivationPath, derive_private_key, format_eip55_address, format_hex_address,
        private_key_to_address,
    },
    wallet::Wallet,
};

const RAW_WORDLIST: &str = include_str!("bip39_english.txt");

static ENGLISH_WORDLIST: LazyLock<[&'static str; 2048]> = LazyLock::new(|| {
    let mut words = [""; 2048];
    let mut count = 0usize;
    for line in RAW_WORDLIST.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() && count < 2048 {
            words[count] = trimmed;
            count += 1;
        }
    }
    debug_assert_eq!(count, 2048, "BIP-39 English wordlist must have 2048 words");
    words
});

/// Supported BIP-39 entropy bit widths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum EntropyBits {
    /// 128-bit entropy (16 bytes -> 12 words).
    #[default]
    Bits128,
    /// 256-bit entropy (32 bytes -> 24 words).
    Bits256,
}

impl EntropyBits {
    /// Returns the number of entropy bytes (`16` or `32`).
    #[inline]
    #[must_use]
    pub const fn byte_len(self) -> usize {
        match self {
            Self::Bits128 => 16,
            Self::Bits256 => 32,
        }
    }

    /// Returns the numeric bit width (`128` or `256`).
    #[inline]
    #[must_use]
    pub const fn as_u16(self) -> u16 {
        match self {
            Self::Bits128 => 128,
            Self::Bits256 => 256,
        }
    }

    /// Returns the number of BIP-39 mnemonic words (`12` or `24`).
    #[inline]
    #[must_use]
    pub const fn word_count(self) -> usize {
        match self {
            Self::Bits128 => 12,
            Self::Bits256 => 24,
        }
    }

    /// Parses a bit width integer (`128` or `256`).
    pub const fn from_bits(bits: u16) -> Option<Self> {
        match bits {
            128 => Some(Self::Bits128),
            256 => Some(Self::Bits256),
            _ => None,
        }
    }
}

/// Returns the static 2048-word BIP-39 English wordlist.
#[inline]
#[must_use]
pub fn english_wordlist() -> &'static [&'static str; 2048] {
    &ENGLISH_WORDLIST
}

/// Normalizes a UTF-8 string into Unicode Compatibility Decomposition (NFKD) per BIP-39.
#[must_use]
pub fn normalize_nfkd(input: &str) -> String {
    if input.is_ascii() {
        return input.to_owned();
    }
    input.nfkd().collect()
}

/// Canonicalizes a BIP-39 mnemonic phrase per the BIP-39 specification: applies Unicode NFKD
/// normalization and collapses any surrounding or repeated whitespace (spaces, tabs, newlines)
/// into single ASCII spaces.
#[must_use]
pub fn canonicalize_mnemonic(mnemonic: &str) -> String {
    let norm = Zeroizing::new(normalize_nfkd(mnemonic));
    let mut canonical = String::with_capacity(norm.len());
    for (idx, word) in norm.split_whitespace().enumerate() {
        if idx > 0 {
            canonical.push(' ');
        }
        canonical.push_str(word);
    }
    canonical
}

/// Pre-normalized BIP-39 passphrase paired with its exact PBKDF2 salt bytes (`"mnemonic" + NFKD(passphrase)`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedPassphrase {
    /// Original user-supplied passphrase string (empty when none).
    pub display: String,
    /// Exact UTF-8 PBKDF2 salt bytes (`b"mnemonic"` followed by NFKD-normalized passphrase).
    pub salt: Vec<u8>,
}

impl Drop for PreparedPassphrase {
    fn drop(&mut self) {
        self.display.zeroize();
        self.salt.zeroize();
    }
}

impl PreparedPassphrase {
    /// Builds a normalized PBKDF2 salt from a raw passphrase string.
    #[must_use]
    pub fn new(passphrase: &str) -> Self {
        let normalized = Zeroizing::new(normalize_nfkd(passphrase));
        let mut salt = Vec::with_capacity(8 + normalized.len());
        salt.extend_from_slice(b"mnemonic");
        salt.extend_from_slice(normalized.as_bytes());
        Self {
            display: passphrase.to_owned(),
            salt,
        }
    }
}

/// Encodes 16-byte (128-bit) or 32-byte (256-bit) entropy into an ASCII BIP-39 mnemonic inside `out`
/// with zero heap allocations, returning the written byte length.
pub fn entropy_to_mnemonic_buf(entropy: &[u8], out: &mut [u8; 256]) -> Result<usize, CoreError> {
    let word_count = match entropy.len() {
        16 => 12usize,
        32 => 24usize,
        other => return Err(CoreError::InvalidEntropyLength(other)),
    };

    let checksum = Sha256::digest(entropy);
    // Size 35 guarantees `byte_pos + 2` is strictly in-bounds even for word 23 (`byte_pos = 31`).
    let mut combined = Zeroizing::new([0u8; 35]);
    combined[..entropy.len()].copy_from_slice(entropy);
    combined[entropy.len()] = checksum[0];

    let words = english_wordlist();
    let mut pos = 0usize;
    for i in 0..word_count {
        let bit_pos = i * 11;
        let byte_pos = bit_pos >> 3;
        let bit_off = bit_pos & 7;
        let b0 = u32::from(combined[byte_pos]);
        let b1 = u32::from(combined[byte_pos + 1]);
        let b2 = u32::from(combined[byte_pos + 2]);
        let idx = (((b0 << 16) | (b1 << 8) | b2) >> (13 - bit_off)) & 0x7FF;

        let word = words[idx as usize].as_bytes();
        if i > 0 {
            out[pos] = b' ';
            pos += 1;
        }
        out[pos..pos + word.len()].copy_from_slice(word);
        pos += word.len();
    }
    Ok(pos)
}

/// Encodes 16-byte or 32-byte entropy into a BIP-39 English mnemonic `String`.
pub fn entropy_to_mnemonic(entropy: &[u8]) -> Result<String, CoreError> {
    let mut buf = Zeroizing::new([0u8; 256]);
    let len = entropy_to_mnemonic_buf(entropy, &mut buf)?;
    // Wordlist entries are strictly lowercase ASCII.
    let s =
        std::str::from_utf8(&buf[..len]).map_err(|e| CoreError::InvalidMnemonic(e.to_string()))?;
    Ok(s.to_owned())
}

/// Precomputed HMAC-SHA512 inner and outer compression midstates for a fixed mnemonic key.
///
/// Reusing these midstates across all 2,048 PBKDF2 iterations eliminates half of the SHA-512
/// block compressions compared to re-keying HMAC each round.
#[derive(Clone)]
pub struct PreparedHmacSha512 {
    inner: Sha512,
    outer: Sha512,
}

impl Drop for PreparedHmacSha512 {
    fn drop(&mut self) {
        self.inner.reset();
        self.outer.reset();
        std::hint::black_box(&self.inner);
        std::hint::black_box(&self.outer);
    }
}

impl PreparedHmacSha512 {
    /// Prepares the SHA-512 `ipad` and `opad` midstates for `key` (pre-hashing keys longer than 128 bytes).
    #[must_use]
    pub fn new(key: &[u8]) -> Self {
        let mut key_block = Zeroizing::new([0u8; 128]);
        if key.len() > 128 {
            let mut digest: [u8; 64] = Sha512::digest(key).into();
            key_block[..64].copy_from_slice(&digest);
            digest.zeroize();
        } else {
            key_block[..key.len()].copy_from_slice(key);
        }

        let mut ipad = Zeroizing::new([0x36u8; 128]);
        let mut opad = Zeroizing::new([0x5Cu8; 128]);
        for i in 0..128 {
            ipad[i] ^= key_block[i];
            opad[i] ^= key_block[i];
        }

        let mut inner = Sha512::new();
        inner.update(*ipad);
        let mut outer = Sha512::new();
        outer.update(*opad);

        Self { inner, outer }
    }

    /// Computes PBKDF2-HMAC-SHA512 (2,048 iterations, 64-byte output) for the given pre-formatted `salt`.
    #[inline]
    #[must_use]
    pub fn derive_pbkdf2_seed(&self, salt: &[u8]) -> [u8; 64] {
        // Round 1: U_1 = HMAC(key, salt || BE32(1))
        let mut h_in = self.inner.clone();
        h_in.update(salt);
        h_in.update(1u32.to_be_bytes());
        let mut d_in: [u8; 64] = h_in.finalize().into();

        let mut h_out = self.outer.clone();
        h_out.update(d_in);
        let mut u = Zeroizing::new(<[u8; 64]>::from(h_out.finalize()));
        let mut acc = *u;

        // Rounds 2..=2048: U_i = HMAC(key, U_{i-1}), acc ^= U_i
        for _ in 1..2048 {
            let mut h_in = self.inner.clone();
            h_in.update(*u);
            d_in = h_in.finalize().into();

            let mut h_out = self.outer.clone();
            h_out.update(d_in);
            *u = h_out.finalize().into();

            for j in 0..64 {
                acc[j] ^= u[j];
            }
        }
        d_in.zeroize();

        acc
    }
}

/// Derives the 64-byte BIP-39 seed from a mnemonic and passphrase using NFKD normalization.
#[must_use]
pub fn mnemonic_to_seed(mnemonic: &str, passphrase: &str) -> [u8; 64] {
    let norm_mnemonic = Zeroizing::new(normalize_nfkd(mnemonic));
    let prepared_pass = PreparedPassphrase::new(passphrase);
    PreparedHmacSha512::new(norm_mnemonic.as_bytes()).derive_pbkdf2_seed(&prepared_pass.salt)
}

/// Derives a full verified [`Wallet`] from a BIP-39 mnemonic, optional passphrase, and HD derivation path.
pub fn derive_wallet_from_mnemonic(
    mnemonic: &str,
    passphrase: &str,
    hd_path: &DerivationPath,
) -> Result<Wallet, CoreError> {
    let canonical = Zeroizing::new(canonicalize_mnemonic(mnemonic));
    let word_count = canonical.split_whitespace().count();
    let bits = match word_count {
        12 => 128u16,
        24 => 256u16,
        _ => {
            return Err(CoreError::InvalidMnemonic(format!(
                "expected 12 or 24 words, got {word_count}"
            )));
        }
    };
    let seed = Zeroizing::new(mnemonic_to_seed(&canonical, passphrase));
    let privkey = Zeroizing::new(derive_private_key(&seed, hd_path)?);
    let addr = private_key_to_address(&privkey)?;

    Ok(Wallet {
        address: format_hex_address(&addr),
        checksum_address: format_eip55_address(&addr),
        private_key: hex::encode(*privkey),
        mnemonic: Some((*canonical).clone()),
        passphrase: if passphrase.is_empty() {
            None
        } else {
            Some(passphrase.to_owned())
        },
        hd_path: Some(hd_path.to_string()),
        bits,
    })
}

/// Validates a 12-word or 24-word English BIP-39 mnemonic phrase including word membership and
/// exact SHA-256 checksum verification.
pub fn validate_mnemonic(mnemonic: &str) -> Result<EntropyBits, CoreError> {
    let norm = normalize_nfkd(mnemonic);
    let words: Vec<&str> = norm.split_whitespace().collect();
    let bits = match words.len() {
        12 => EntropyBits::Bits128,
        24 => EntropyBits::Bits256,
        n => {
            return Err(CoreError::InvalidMnemonic(format!(
                "expected 12 or 24 BIP-39 words, got {n}"
            )));
        }
    };

    let list = english_wordlist();
    let mut indices = Vec::with_capacity(words.len());
    for (pos, word) in words.iter().enumerate() {
        let idx = list.binary_search(word).map_err(|_| {
            CoreError::InvalidMnemonic(format!(
                "word #{} `{word}` is not in BIP-39 English wordlist",
                pos + 1
            ))
        })?;
        indices.push(idx as u16);
    }

    // Reconstruct raw entropy bytes + checksum bits (128+4=132 bits or 256+8=264 bits).
    let ent_len = bits.byte_len();
    let cs_bits = ent_len / 4; // 4 bits for 128-bit, 8 bits for 256-bit
    let mut raw = zeroize::Zeroizing::new(vec![0u8; ent_len + 1]);
    let mut bit_pos = 0usize;
    for idx in indices {
        for shift in (0..11).rev() {
            let bit = ((idx >> shift) & 1) as u8;
            raw[bit_pos / 8] |= bit << (7 - (bit_pos % 8));
            bit_pos += 1;
        }
    }

    let hash = Sha256::digest(&raw[..ent_len]);
    let expected_cs = hash[0] >> (8 - cs_bits);
    let actual_cs = raw[ent_len] >> (8 - cs_bits);
    if expected_cs != actual_cs {
        return Err(CoreError::InvalidMnemonic(
            "BIP-39 checksum mismatch (check word order or spelling)".to_owned(),
        ));
    }
    Ok(bits)
}

/// Offline wallet inspector: validates a BIP-39 mnemonic (word list + SHA-256 checksum) and
/// derives `count` (`1..=20`) sequential accounts starting from `base_path`.
pub fn inspect_mnemonic_accounts(
    mnemonic: &str,
    passphrase: &str,
    base_path: &DerivationPath,
    count: usize,
) -> Result<Vec<Wallet>, CoreError> {
    let bits = validate_mnemonic(mnemonic)?;
    let n = count.clamp(1, 20);
    let canonical = Zeroizing::new(canonicalize_mnemonic(mnemonic));
    let seed = Zeroizing::new(mnemonic_to_seed(&canonical, passphrase));
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let path = base_path.with_last_index_offset(i as u32);
        let privkey = Zeroizing::new(derive_private_key(&seed, &path)?);
        let addr = private_key_to_address(&privkey)?;
        out.push(Wallet {
            address: format_hex_address(&addr),
            checksum_address: format_eip55_address(&addr),
            private_key: hex::encode(*privkey),
            mnemonic: Some((*canonical).clone()),
            passphrase: if passphrase.is_empty() {
                None
            } else {
                Some(passphrase.to_owned())
            },
            hd_path: Some(path.to_string()),
            bits: match bits {
                EntropyBits::Bits128 => 128,
                EntropyBits::Bits256 => 256,
            },
        });
    }
    Ok(out)
}

/// Offline private-key inspector: validates a 64-hex secp256k1 private key (optional `0x`) and
/// returns its verified Ethereum wallet with EIP-55 checksummed address.
pub fn inspect_private_key_hex(raw_hex: &str) -> Result<Wallet, CoreError> {
    let trimmed = raw_hex.trim();
    let stripped = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    if stripped.len() != 64 {
        return Err(CoreError::InvalidPrivateKey);
    }
    let mut key = zeroize::Zeroizing::new([0u8; 32]);
    hex::decode_to_slice(stripped, key.as_mut()).map_err(|_| CoreError::InvalidPrivateKey)?;
    derive_wallet_from_private_key(&key)
}

/// Derives a full verified [`Wallet`] from raw 16-byte or 32-byte BIP-39 entropy.
pub fn derive_wallet_from_entropy(
    entropy: &[u8],
    passphrase: &str,
    hd_path: &DerivationPath,
) -> Result<Wallet, CoreError> {
    let mnemonic = entropy_to_mnemonic(entropy)?;
    derive_wallet_from_mnemonic(&mnemonic, passphrase, hd_path)
}

/// Derives a full verified [`Wallet`] directly from a 32-byte secp256k1 private key (Mode 2).
pub fn derive_wallet_from_private_key(privkey: &[u8; 32]) -> Result<Wallet, CoreError> {
    let addr = private_key_to_address(privkey)?;
    Ok(Wallet {
        address: format_hex_address(&addr),
        checksum_address: format_eip55_address(&addr),
        private_key: hex::encode(privkey),
        mnemonic: None,
        passphrase: None,
        hd_path: None,
        bits: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wordlist_has_exact_2048_entries() {
        let words = english_wordlist();
        assert_eq!(words[0], "abandon");
        assert_eq!(words[2047], "zoo");
    }

    #[test]
    fn all_zero_128bit_entropy_matches_ethereum_bip44_vector() {
        let entropy = [0u8; 16];
        let mnemonic = entropy_to_mnemonic(&entropy).expect("valid 128-bit entropy");
        assert_eq!(
            mnemonic,
            "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about"
        );

        let seed = mnemonic_to_seed(&mnemonic, "");
        assert_eq!(
            hex::encode(seed),
            "5eb00bbddcf069084889a8ab9155568165f5c453ccb85e70811aaed6f6da5fc19a5ac40b389cd370d086206dec8aa6c43daea6690f20ad3d8d48b2d2ce9e38e4"
        );

        let wallet = derive_wallet_from_entropy(&entropy, "", &DerivationPath::ethereum_default())
            .expect("valid wallet");
        assert_eq!(
            wallet.private_key,
            "1ab42cc412b618bdea3a599e3c9bae199ebf030895b039e9db1e30dafb12b727"
        );
        assert_eq!(wallet.address, "0x9858effd232b4033e47d90003d41ec34ecaeda94");
        assert_eq!(
            wallet.checksum_address,
            "0x9858EfFD232B4033E47d90003D41EC34EcaEda94"
        );
        assert!(wallet.passphrase.is_none());
    }

    #[test]
    fn nfkd_normalizes_composed_and_decomposed_passphrases_identically() {
        let entropy = [0u8; 16];
        let path = DerivationPath::ethereum_default();
        let w_nfc = derive_wallet_from_entropy(&entropy, "caf\u{00e9}", &path).expect("nfc wallet");
        let w_nfd =
            derive_wallet_from_entropy(&entropy, "cafe\u{0301}", &path).expect("nfd wallet");

        assert_eq!(w_nfc.address, w_nfd.address);
        assert_eq!(w_nfc.private_key, w_nfd.private_key);
        assert_ne!(w_nfc.address, "0x9858effd232b4033e47d90003d41ec34ecaeda94");
    }

    #[test]
    fn handles_24_word_mnemonic_exceeding_128_bytes_and_long_passphrase() {
        let entropy: [u8; 32] = [
            6, 137, 161, 26, 237, 39, 33, 110, 228, 193, 105, 245, 181, 108, 133, 38, 168, 102,
            174, 148, 240, 219, 81, 74, 194, 162, 228, 218, 16, 148, 57, 156,
        ];
        let mnemonic = entropy_to_mnemonic(&entropy).expect("valid 256-bit entropy");
        assert!(
            mnemonic.len() > 128,
            "mnemonic length was {}",
            mnemonic.len()
        );

        let long_pass = "ecclesia-long-passphrase-".repeat(6);
        assert!(long_pass.len() > 128);
        let wallet =
            derive_wallet_from_entropy(&entropy, &long_pass, &DerivationPath::ethereum_default())
                .expect("valid 24w wallet with long passphrase");
        assert_eq!(wallet.bits, 256);
        assert_eq!(wallet.passphrase.as_deref(), Some(long_pass.as_str()));
        assert_eq!(wallet.address.len(), 42);
    }

    #[test]
    fn debug_redacts_secrets() {
        let wallet = derive_wallet_from_entropy(
            &[0u8; 16],
            "top-secret-passphrase",
            &DerivationPath::ethereum_default(),
        )
        .expect("wallet");
        let dbg = format!("{wallet:?}");
        assert!(dbg.contains("<redacted>"));
        assert!(!dbg.contains(&wallet.private_key));
        assert!(!dbg.contains("top-secret-passphrase"));
        assert!(!dbg.contains("abandon"));
    }

    #[test]
    fn offline_inspector_validates_mnemonics_derives_sequential_accounts_and_verifies_privkeys() {
        let valid_12 = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
        assert_eq!(
            validate_mnemonic(valid_12).expect("valid 12w"),
            EntropyBits::Bits128
        );

        // Wrong checksum (last word changed to another valid BIP-39 word) must fail.
        let bad_checksum = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon";
        assert!(validate_mnemonic(bad_checksum).is_err());

        // Non-wordlist word must fail.
        let bad_word = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon notaword";
        assert!(validate_mnemonic(bad_word).is_err());

        // Derive 5 sequential accounts from m/44'/60'/0'/0/0 .. m/44'/60'/0'/0/4.
        let accounts =
            inspect_mnemonic_accounts(valid_12, "", &DerivationPath::ethereum_default(), 5)
                .expect("inspect 5 accounts");
        assert_eq!(accounts.len(), 5);
        assert_eq!(
            accounts[0].checksum_address,
            "0x9858EfFD232B4033E47d90003D41EC34EcaEda94"
        );
        assert_eq!(accounts[0].hd_path.as_deref(), Some("m/44'/60'/0'/0/0"));
        assert_eq!(accounts[4].hd_path.as_deref(), Some("m/44'/60'/0'/0/4"));
        assert_ne!(accounts[0].address, accounts[1].address);

        // Private key inspector matches index 0 exactly (with and without 0x prefix).
        let pk_wallet = inspect_private_key_hex(&format!("0x{}", accounts[0].private_key))
            .expect("valid 0x privkey");
        assert_eq!(pk_wallet.checksum_address, accounts[0].checksum_address);
        assert!(inspect_private_key_hex("0x1234").is_err());
        assert!(inspect_private_key_hex(&"0".repeat(64)).is_err());

        // Regression test (H1): extra spaces, tabs, and newlines MUST produce the exact same
        // canonical BIP-39 seed and Ethereum address as a single-spaced phrase!
        let messy_12 = "  abandon  abandon\tabandon\nabandon abandon\r\nabandon  abandon abandon abandon abandon abandon   about  ";
        let messy_accounts =
            inspect_mnemonic_accounts(messy_12, "", &DerivationPath::ethereum_default(), 2)
                .expect("messy whitespace phrase validates and canonicalizes");
        assert_eq!(
            messy_accounts[0].checksum_address,
            "0x9858EfFD232B4033E47d90003D41EC34EcaEda94"
        );
        assert_eq!(messy_accounts[0].private_key, accounts[0].private_key);
        assert_eq!(messy_accounts[0].mnemonic.as_deref(), Some(valid_12));
        let messy_derived =
            derive_wallet_from_mnemonic(messy_12, "", &DerivationPath::ethereum_default())
                .expect("derive_wallet_from_mnemonic canonicalizes whitespace");
        assert_eq!(
            messy_derived.checksum_address,
            "0x9858EfFD232B4033E47d90003D41EC34EcaEda94"
        );
        assert_eq!(messy_derived.mnemonic.as_deref(), Some(valid_12));
    }
}
