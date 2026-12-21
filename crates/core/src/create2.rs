//! EIP-1014 `CREATE2` deterministic smart-contract and post-quantum-upgradable smart-account
//! vanity salt derivation.
//!
//! Under EIP-1014 (`CREATE2`), a contract's address is:
//! `keccak256(0xff || deployer_20 || salt_32 || init_code_hash_32)[12..32]`.
//!
//! Unlike standard `secp256k1` EOAs, smart accounts (ERC-4337 / Safe / upgradeable proxies)
//! deployed at a `CREATE2` vanity address have no hardcoded elliptic-curve key bound to the
//! address itself, allowing their signing verifier to migrate in-place to NIST post-quantum
//! signatures (FIPS 204 ML-DSA / FIPS 205 SLH-DSA) while keeping the exact vanity address forever.

use tiny_keccak::{Hasher, Keccak};

use crate::{
    error::CoreError,
    hd::{format_eip55_address, format_hex_address},
    wallet::Wallet,
};

/// Sentinel `Wallet.bits` value identifying a `CREATE2` salt result rather than an EOA key.
pub const CREATE2_WALLET_BITS: u16 = 2;

/// Computes the deterministic 20-byte EIP-1014 `CREATE2` contract address.
#[inline]
#[must_use]
pub fn compute_create2_address(
    deployer: &[u8; 20],
    salt: &[u8; 32],
    init_code_hash: &[u8; 32],
) -> [u8; 20] {
    let mut preimage = [0u8; 85];
    preimage[0] = 0xff;
    preimage[1..21].copy_from_slice(deployer);
    preimage[21..53].copy_from_slice(salt);
    preimage[53..85].copy_from_slice(init_code_hash);

    let mut hasher = Keccak::v256();
    hasher.update(&preimage);
    let mut digest = [0u8; 32];
    hasher.finalize(&mut digest);

    let mut addr = [0u8; 20];
    addr.copy_from_slice(&digest[12..32]);
    addr
}

/// Builds a [`Wallet`] record representing a verified `CREATE2` vanity salt match.
///
/// The 32-byte salt hex is stored in `private_key`, `bits` is set to [`CREATE2_WALLET_BITS`],
/// and `hd_path` records `create2:<checksummed_deployer>`.
#[must_use]
pub fn derive_create2_wallet(
    deployer: &[u8; 20],
    salt: &[u8; 32],
    init_code_hash: &[u8; 32],
) -> Wallet {
    let addr = compute_create2_address(deployer, salt, init_code_hash);
    Wallet {
        address: format_hex_address(&addr),
        checksum_address: format_eip55_address(&addr),
        private_key: hex::encode(salt),
        mnemonic: None,
        passphrase: None,
        hd_path: Some(format!("create2:{}", format_eip55_address(deployer))),
        bits: CREATE2_WALLET_BITS,
    }
}

/// Parses a 20-byte Ethereum deployer address (with or without `0x` prefix).
pub fn parse_hex_20(field: &'static str, raw: &str) -> Result<[u8; 20], CoreError> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    if stripped.len() != 40 {
        return Err(CoreError::InvalidHexFilter {
            field,
            value: raw.to_owned(),
        });
    }
    let mut out = [0u8; 20];
    hex::decode_to_slice(stripped, &mut out).map_err(|_| CoreError::InvalidHexFilter {
        field,
        value: raw.to_owned(),
    })?;
    Ok(out)
}

/// Parses a 32-byte hex value such as `init_code_hash` or `salt` (with or without `0x` prefix).
pub fn parse_hex_32(field: &'static str, raw: &str) -> Result<[u8; 32], CoreError> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    if stripped.len() != 64 {
        return Err(CoreError::InvalidHexFilter {
            field,
            value: raw.to_owned(),
        });
    }
    let mut out = [0u8; 32];
    hex::decode_to_slice(stripped, &mut out).map_err(|_| CoreError::InvalidHexFilter {
        field,
        value: raw.to_owned(),
    })?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eip1014_official_test_vectors_match_exactly() {
        // Official EIP-1014 Vector 1:
        // deployer = 0x0000000000000000000000000000000000000000
        // salt     = 0x0000000000000000000000000000000000000000000000000000000000000000
        // init_code = 0x00 => keccak256([0x00]) = 0xbc36789e7a1e281436464229828f817d6612f7b477d66591ff96a9e064bcc98a
        // expected = 0x4D1A2e2bB4F88F0250f26Ffff098B0b30B26BF38
        let deployer1 = parse_hex_20("deployer", "0x0000000000000000000000000000000000000000")
            .expect("deployer1");
        let salt1 = [0u8; 32];
        let mut h = Keccak::v256();
        h.update(&[0x00]);
        let mut init_hash1 = [0u8; 32];
        h.finalize(&mut init_hash1);

        let w1 = derive_create2_wallet(&deployer1, &salt1, &init_hash1);
        assert_eq!(
            w1.checksum_address,
            "0x4D1A2e2bB4F88F0250f26Ffff098B0b30B26BF38"
        );
        assert_eq!(w1.bits, CREATE2_WALLET_BITS);
        assert!(w1.is_create2());

        // Official EIP-1014 Example 1:
        // deployer = 0xdeadbeef00000000000000000000000000000000
        // salt     = 0x0000000000000000000000000000000000000000000000000000000000000000
        // init_code = 0x00
        // expected = 0xB928f69Bb1D91Cd65274e3c79d8986362984fDA3
        let deployer2 = parse_hex_20("deployer", "0xdeadbeef00000000000000000000000000000000")
            .expect("deployer2");
        let w2 = derive_create2_wallet(&deployer2, &salt1, &init_hash1);
        assert_eq!(
            w2.checksum_address,
            "0xB928f69Bb1D91Cd65274e3c79d8986362984fDA3"
        );

        // Official EIP-1014 Example (deployer 0x00..deadbeef, salt 0x00..cafebabe, init_code 0xdeadbeef):
        // expected = 0x60f3f640a8508fC6a86d45DF051962668E1e8AC7
        let deployer3 = parse_hex_20("deployer", "0x00000000000000000000000000000000deadbeef")
            .expect("deployer3");
        let salt3 = parse_hex_32(
            "salt",
            "0x00000000000000000000000000000000000000000000000000000000cafebabe",
        )
        .expect("salt3");
        let mut h3 = Keccak::v256();
        h3.update(&[0xde, 0xad, 0xbe, 0xef]);
        let mut init_hash3 = [0u8; 32];
        h3.finalize(&mut init_hash3);
        let w3 = derive_create2_wallet(&deployer3, &salt3, &init_hash3);
        assert_eq!(
            w3.checksum_address,
            "0x60f3f640a8508fC6a86d45DF051962668E1e8AC7"
        );
    }
}
