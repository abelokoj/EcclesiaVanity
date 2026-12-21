//! BIP-32/BIP-44 hierarchical deterministic derivation and Ethereum address encoding.

use std::{fmt, str::FromStr};

use hmac::{Hmac, Mac};
use k256::{
    ProjectivePoint, Scalar,
    elliptic_curve::{PrimeField, ops::Reduce, sec1::ToEncodedPoint},
};
use sha2::Sha512;
use tiny_keccak::{Hasher, Keccak};
use zeroize::{Zeroize, Zeroizing};

use crate::error::CoreError;

type HmacSha512 = Hmac<Sha512>;

const HARDENED_OFFSET: u32 = 0x8000_0000;

/// Single component in a BIP-32 derivation path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChildIndex {
    /// Non-hardened index (`0..2^31`).
    Normal(u32),
    /// Hardened index (`0..2^31`, serialized with `'` or `h`).
    Hardened(u32),
}

impl ChildIndex {
    /// Encodes the child index as the 32-bit BIP-32 big-endian index value.
    #[inline]
    #[must_use]
    pub const fn to_be_bytes(self) -> [u8; 4] {
        let raw = match self {
            Self::Normal(i) => i,
            Self::Hardened(i) => i | HARDENED_OFFSET,
        };
        raw.to_be_bytes()
    }

    /// Returns `true` if this child index is hardened.
    #[inline]
    #[must_use]
    pub const fn is_hardened(self) -> bool {
        matches!(self, Self::Hardened(_))
    }
}

/// Validated BIP-32 / BIP-44 hierarchical derivation path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerivationPath {
    indices: Vec<ChildIndex>,
}

impl DerivationPath {
    /// Returns the standard Ethereum derivation path `m/44'/60'/0'/0/0`.
    #[must_use]
    pub fn ethereum_default() -> Self {
        Self {
            indices: vec![
                ChildIndex::Hardened(44),
                ChildIndex::Hardened(60),
                ChildIndex::Hardened(0),
                ChildIndex::Normal(0),
                ChildIndex::Normal(0),
            ],
        }
    }

    /// Returns `true` when this path equals the standard Ethereum path `m/44'/60'/0'/0/0`.
    #[must_use]
    pub fn is_ethereum_default(&self) -> bool {
        self.indices.as_slice()
            == [
                ChildIndex::Hardened(44),
                ChildIndex::Hardened(60),
                ChildIndex::Hardened(0),
                ChildIndex::Normal(0),
                ChildIndex::Normal(0),
            ]
    }

    /// Returns the path components in order.
    #[must_use]
    pub fn indices(&self) -> &[ChildIndex] {
        &self.indices
    }

    /// Returns a derived path with the final segment incremented by `offset` (e.g.
    /// `m/44'/60'/0'/0/0` + `2` -> `m/44'/60'/0'/0/2`), saturating within BIP-32's 31-bit space.
    #[must_use]
    pub fn with_last_index_offset(&self, offset: u32) -> Self {
        let mut indices = self.indices.clone();
        if let Some(last) = indices.last_mut() {
            const MAX_IDX: u32 = 0x7FFF_FFFF;
            *last = match *last {
                ChildIndex::Normal(n) => ChildIndex::Normal(n.saturating_add(offset).min(MAX_IDX)),
                ChildIndex::Hardened(n) => {
                    ChildIndex::Hardened(n.saturating_add(offset).min(MAX_IDX))
                }
            };
        }
        Self { indices }
    }
}

impl Default for DerivationPath {
    fn default() -> Self {
        Self::ethereum_default()
    }
}

impl fmt::Display for DerivationPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("m")?;
        for idx in &self.indices {
            match idx {
                ChildIndex::Normal(n) => write!(f, "/{n}")?,
                ChildIndex::Hardened(n) => write!(f, "/{n}'")?,
            }
        }
        Ok(())
    }
}

impl FromStr for DerivationPath {
    type Err = CoreError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let trimmed = s.trim();
        let rest = trimmed
            .strip_prefix("m/")
            .or_else(|| trimmed.strip_prefix("M/"))
            .or_else(|| {
                if trimmed == "m" || trimmed == "M" {
                    Some("")
                } else {
                    None
                }
            })
            .ok_or_else(|| CoreError::InvalidHdPath(s.to_owned()))?;

        if rest.is_empty() {
            return Ok(Self {
                indices: Vec::new(),
            });
        }

        let mut indices = Vec::new();
        for seg in rest.split('/') {
            if seg.is_empty() {
                return Err(CoreError::InvalidHdPath(s.to_owned()));
            }
            let (digits, hardened) = if let Some(d) = seg
                .strip_suffix('\'')
                .or_else(|| seg.strip_suffix('h'))
                .or_else(|| seg.strip_suffix('H'))
            {
                (d, true)
            } else {
                (seg, false)
            };
            let value: u32 = digits
                .parse()
                .map_err(|_| CoreError::InvalidHdPath(s.to_owned()))?;
            if value >= HARDENED_OFFSET {
                return Err(CoreError::InvalidHdPath(s.to_owned()));
            }
            indices.push(if hardened {
                ChildIndex::Hardened(value)
            } else {
                ChildIndex::Normal(value)
            });
        }

        Ok(Self { indices })
    }
}

/// Derives a 32-byte secp256k1 private key from a 64-byte BIP-39 seed along `path`.
pub fn derive_private_key(seed: &[u8; 64], path: &DerivationPath) -> Result<[u8; 32], CoreError> {
    let mut mac = HmacSha512::new_from_slice(b"Bitcoin seed")
        .map_err(|e| CoreError::DerivationFailed(e.to_string()))?;
    mac.update(seed);
    let mut master = Zeroizing::new(<[u8; 64]>::from(mac.finalize().into_bytes()));

    let mut key_bytes = Zeroizing::new([0u8; 32]);
    let mut chain_code = Zeroizing::new([0u8; 32]);
    key_bytes.copy_from_slice(&master[..32]);
    chain_code.copy_from_slice(&master[32..64]);
    master.zeroize();

    let mut scalar = Zeroizing::new(bytes_to_nonzero_scalar(&key_bytes)?);

    for &index in path.indices() {
        let mut child_mac = HmacSha512::new_from_slice(&*chain_code)
            .map_err(|e| CoreError::DerivationFailed(e.to_string()))?;

        if index.is_hardened() {
            let mut data = Zeroizing::new([0u8; 37]);
            data[0] = 0x00;
            data[1..33].copy_from_slice(&*key_bytes);
            data[33..37].copy_from_slice(&index.to_be_bytes());
            child_mac.update(&*data);
        } else {
            let pubkey_point = (ProjectivePoint::GENERATOR * *scalar).to_affine();
            let encoded = pubkey_point.to_encoded_point(true);
            let mut data = Zeroizing::new([0u8; 37]);
            data[0..33].copy_from_slice(encoded.as_bytes());
            data[33..37].copy_from_slice(&index.to_be_bytes());
            child_mac.update(&*data);
        }

        let digest = Zeroizing::new(<[u8; 64]>::from(child_mac.finalize().into_bytes()));
        let mut il = Zeroizing::new([0u8; 32]);
        il.copy_from_slice(&digest[..32]);
        let il_scalar = Zeroizing::new(bytes_to_nonzero_scalar(&il)?);
        let next_scalar = *scalar + *il_scalar;
        if bool::from(next_scalar.is_zero()) {
            return Err(CoreError::InvalidPrivateKey);
        }

        *scalar = next_scalar;
        let mut scalar_bytes: [u8; 32] = scalar.to_bytes().into();
        key_bytes.copy_from_slice(&scalar_bytes);
        scalar_bytes.zeroize();
        chain_code.copy_from_slice(&digest[32..64]);
    }

    Ok(*key_bytes)
}

/// Derives a 20-byte Ethereum address from a 32-byte big-endian secp256k1 private key.
pub fn private_key_to_address(privkey: &[u8; 32]) -> Result<[u8; 20], CoreError> {
    let scalar = Zeroizing::new(bytes_to_nonzero_scalar(privkey)?);
    let affine = (ProjectivePoint::GENERATOR * *scalar).to_affine();
    Ok(affine_point_to_address(&affine))
}

/// Computes the 20-byte Ethereum address from a secp256k1 affine public key point.
#[inline]
#[must_use]
pub fn affine_point_to_address(affine: &k256::AffinePoint) -> [u8; 20] {
    let encoded = affine.to_encoded_point(false);
    let bytes = encoded.as_bytes();
    keccak256_address(&bytes[1..65])
}

/// Computes `keccak256(uncompressed_xy)[12..32]`.
#[inline]
#[must_use]
pub fn keccak256_address(uncompressed_xy: &[u8]) -> [u8; 20] {
    let mut keccak = Keccak::v256();
    let mut hash = [0u8; 32];
    keccak.update(uncompressed_xy);
    keccak.finalize(&mut hash);
    let mut addr = [0u8; 20];
    addr.copy_from_slice(&hash[12..32]);
    addr
}

/// Formats a raw 20-byte Ethereum address as lowercase `0x`-prefixed hex.
#[must_use]
pub fn format_hex_address(addr: &[u8; 20]) -> String {
    let mut out = String::with_capacity(42);
    out.push_str("0x");
    out.push_str(&hex::encode(addr));
    out
}

/// Formats a raw 20-byte Ethereum address using EIP-55 mixed-case checksum encoding.
#[must_use]
pub fn format_eip55_address(addr: &[u8; 20]) -> String {
    let lower = hex::encode(addr);
    let mut keccak = Keccak::v256();
    let mut hash = [0u8; 32];
    keccak.update(lower.as_bytes());
    keccak.finalize(&mut hash);

    let mut out = String::with_capacity(42);
    out.push_str("0x");
    for (idx, ch) in lower.bytes().enumerate() {
        if ch.is_ascii_alphabetic() {
            let hash_byte = hash[idx >> 1];
            let nibble = if (idx & 1) == 0 {
                hash_byte >> 4
            } else {
                hash_byte & 0x0F
            };
            if nibble >= 8 {
                out.push((ch - b'a' + b'A') as char);
            } else {
                out.push(ch as char);
            }
        } else {
            out.push(ch as char);
        }
    }
    out
}

/// Converts a 32-byte big-endian scalar strictly in `[1, n-1]` into a [`Scalar`].
#[inline]
pub(crate) fn bytes_to_nonzero_scalar(bytes: &[u8; 32]) -> Result<Scalar, CoreError> {
    let opt = Scalar::from_repr((*bytes).into());
    if bool::from(opt.is_some()) {
        let scalar = opt.unwrap_or(Scalar::ZERO);
        if !bool::from(scalar.is_zero()) {
            return Ok(scalar);
        }
    }
    Err(CoreError::InvalidPrivateKey)
}

/// Reduces a 32-byte big-endian value modulo the secp256k1 order, retrying if zero.
#[inline]
#[must_use]
pub(crate) fn reduce_bytes_to_scalar(bytes: &[u8; 32]) -> Scalar {
    let s = <Scalar as Reduce<k256::U256>>::reduce_bytes(bytes.into());
    if bool::from(s.is_zero()) {
        Scalar::ONE
    } else {
        s
    }
}

/// Adds a 64-bit unsigned offset to a 32-byte big-endian secp256k1 private key modulo curve order `n`.
#[must_use]
pub fn add_u64_to_private_key(base: &[u8; 32], offset: u64) -> [u8; 32] {
    let s = reduce_bytes_to_scalar(base) + Scalar::from(offset);
    let mut out = [0u8; 32];
    let bytes = s.to_bytes();
    out.copy_from_slice(bytes.as_ref());
    out
}

/// Normalizes an arbitrary 32-byte seed into a valid non-zero big-endian secp256k1 private key scalar.
#[must_use]
pub fn normalize_private_key_bytes(raw: &[u8; 32]) -> [u8; 32] {
    let s = reduce_bytes_to_scalar(raw);
    let mut out = [0u8; 32];
    let bytes = s.to_bytes();
    out.copy_from_slice(bytes.as_ref());
    out
}

/// Builds the 8-bit windowed secp256k1 generator table (`32 * 256` affine points, 512 KiB)
/// laid out as `struct { ulong x[4]; ulong y[4]; }` in little-endian 64-bit limbs for GPU kernels.
#[must_use]
pub fn build_secp256k1_gtable_bytes() -> Vec<u8> {
    use k256::elliptic_curve::group::Curve;

    let total_points = 32usize * 256usize;
    let mut out = vec![0u8; total_points * 64];

    let mut base_window = ProjectivePoint::GENERATOR;
    let mut proj_row = [ProjectivePoint::IDENTITY; 255];
    let mut affine_row = [k256::AffinePoint::IDENTITY; 255];

    for w in 0..32usize {
        let mut acc = base_window;
        for slot in &mut proj_row {
            *slot = acc;
            acc += base_window;
        }
        ProjectivePoint::batch_normalize(&proj_row, &mut affine_row);

        for (b_minus_1, pt) in affine_row.iter().enumerate() {
            let b = b_minus_1 + 1;
            let encoded = pt.to_encoded_point(false);
            let bytes = encoded.as_bytes(); // 0x04 || X(32 BE) || Y(32 BE)
            let slot = (w * 256 + b) * 64;

            // X: 4 little-endian u64 limbs (limb 0 = least-significant 8 bytes of big-endian X).
            for limb in 0..4usize {
                let be_off = 1 + (3 - limb) * 8;
                let val = u64::from_be_bytes([
                    bytes[be_off],
                    bytes[be_off + 1],
                    bytes[be_off + 2],
                    bytes[be_off + 3],
                    bytes[be_off + 4],
                    bytes[be_off + 5],
                    bytes[be_off + 6],
                    bytes[be_off + 7],
                ]);
                out[slot + limb * 8..slot + (limb + 1) * 8].copy_from_slice(&val.to_le_bytes());
            }
            // Y: 4 little-endian u64 limbs.
            for limb in 0..4usize {
                let be_off = 33 + (3 - limb) * 8;
                let val = u64::from_be_bytes([
                    bytes[be_off],
                    bytes[be_off + 1],
                    bytes[be_off + 2],
                    bytes[be_off + 3],
                    bytes[be_off + 4],
                    bytes[be_off + 5],
                    bytes[be_off + 6],
                    bytes[be_off + 7],
                ]);
                out[slot + 32 + limb * 8..slot + 32 + (limb + 1) * 8]
                    .copy_from_slice(&val.to_le_bytes());
            }
        }

        // Advance base_window by 2^8 = 256x (8 doublings).
        for _ in 0..8 {
            base_window = base_window.double();
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_formats_ethereum_path() {
        let parsed: DerivationPath = "m/44'/60'/0'/0/0".parse().expect("valid path");
        assert!(parsed.is_ethereum_default());
        assert_eq!(parsed.to_string(), "m/44'/60'/0'/0/0");

        let custom: DerivationPath = "m/44h/60h/0h/0/5".parse().expect("valid h path");
        assert_eq!(custom.to_string(), "m/44'/60'/0'/0/5");

        assert!("44'/60'".parse::<DerivationPath>().is_err());
        assert!("m/44'//0".parse::<DerivationPath>().is_err());
    }

    #[test]
    fn eip55_checksum_matches_standard_vectors() {
        let raw_bytes = hex::decode("9858effd232b4033e47d90003d41ec34ecaeda94").expect("valid hex");
        let mut addr = [0u8; 20];
        addr.copy_from_slice(&raw_bytes);
        assert_eq!(
            format_eip55_address(&addr),
            "0x9858EfFD232B4033E47d90003D41EC34EcaEda94"
        );
    }

    #[test]
    fn derives_generator_point_address() {
        let mut privkey = [0u8; 32];
        privkey[31] = 1;
        let addr = private_key_to_address(&privkey).expect("valid privkey 1");
        assert_eq!(
            format_hex_address(&addr),
            "0x7e5f4552091a69125d5dfcb7b8c2659029395bdf"
        );
    }
}
