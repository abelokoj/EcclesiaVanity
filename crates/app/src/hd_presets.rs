//! Popular Ethereum and EVM BIP-32/BIP-44 HD derivation path presets with wallet compatibility
//! metadata and hover descriptions.

/// Value sentinel representing a user-entered custom derivation path.
pub const CUSTOM_HD_PRESET_ID: &str = "custom";

/// One selectable HD derivation path preset displayed in the derivation dropdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HdPathPreset {
    /// Stable dropdown option value (matches `path`, or `"custom"` for free-form input).
    pub id: &'static str,
    /// Concrete derivation path string (`""` for the custom option).
    pub path: &'static str,
    /// Concise dropdown title.
    pub title: &'static str,
    /// Popular wallets known to derive addresses with this path.
    pub wallets: &'static str,
    /// Detailed explanation shown on hover tooltip.
    pub description: &'static str,
}

/// Curated HD derivation presets ordered from widest Ethereum compatibility to specialized paths.
pub const HD_PATH_PRESETS: &[HdPathPreset] = &[
    HdPathPreset {
        id: "m/44'/60'/0'/0/0",
        path: "m/44'/60'/0'/0/0",
        title: "Standard BIP-44 (ETH)",
        wallets: "MetaMask, Rabby, Trust Wallet, Coinbase Wallet, Trezor, Phantom, Rainbow, Frame, Exodus",
        description: "Default Ethereum BIP-44 account 0, index 0 path. Universal compatibility across modern browser, mobile, and hardware wallets.",
    },
    HdPathPreset {
        id: "m/44'/60'/0'/0/1",
        path: "m/44'/60'/0'/0/1",
        title: "BIP-44 Index #2 (ETH)",
        wallets: "MetaMask, Rabby, Trezor, Rainbow (2nd derived account)",
        description: "Standard BIP-44 path at address index 1 on account 0'. Useful when deriving secondary addresses under one seed.",
    },
    HdPathPreset {
        id: "m/44'/60'/0'/0",
        path: "m/44'/60'/0'/0",
        title: "Ledger Legacy / MEW",
        wallets: "Ledger (Legacy), MyEtherWallet (MEW), MyCrypto, KeepKey",
        description: "Four-level legacy Ethereum derivation path without the trailing /0 index, used by early Ledger apps, MEW, and MyCrypto.",
    },
    HdPathPreset {
        id: "m/44'/60'/1'/0/0",
        path: "m/44'/60'/1'/0/0",
        title: "Ledger Live Account #2",
        wallets: "Ledger Live (hardened account increments)",
        description: "Ledger Live increments the hardened account index (0', 1', 2', ...) rather than the trailing address index.",
    },
    HdPathPreset {
        id: "m/44'/60'/0'/0'/0'",
        path: "m/44'/60'/0'/0'/0'",
        title: "All-Hardened Vault",
        wallets: "Air-gapped vaults, hardened custom signers",
        description: "Every derivation level is hardened so an exposed extended public key (xpub) cannot leak sibling private keys.",
    },
    HdPathPreset {
        id: "m/44'/61'/0'/0/0",
        path: "m/44'/61'/0'/0/0",
        title: "Ethereum Classic (ETC)",
        wallets: "Trezor (ETC), Ledger (ETC), Emerald Wallet",
        description: "SLIP-44 coin type 61' for Ethereum Classic while keeping the identical secp256k1/Keccak-256 EVM address format.",
    },
    HdPathPreset {
        id: "m/44'/1'/0'/0/0",
        path: "m/44'/1'/0'/0/0",
        title: "Testnet (SLIP-44 Coin 1)",
        wallets: "Foundry / Cast, Hardhat, Anvil, Trezor Testnet",
        description: "SLIP-44 coin type 1' reserved for EVM testnets (Sepolia, Holesky, and local Foundry/Hardhat dev networks).",
    },
    HdPathPreset {
        id: CUSTOM_HD_PRESET_ID,
        path: "",
        title: "Custom HD Path...",
        wallets: "Any custom BIP-32 / BIP-44 path",
        description: "Enter any custom derivation path manually (up to 16 levels on GPU, supporting ' or h hardened markers).",
    },
];

/// Looks up a preset by its exact `id` (or matching `path`).
#[must_use]
pub fn find_preset(id_or_path: &str) -> Option<&'static HdPathPreset> {
    let trimmed = id_or_path.trim();
    HD_PATH_PRESETS
        .iter()
        .find(|p| p.id == trimmed || (!p.path.is_empty() && p.path == trimmed))
}

/// Resolves the dropdown selection id for a concrete derivation path string.
#[must_use]
pub fn preset_id_for_path(path: &str) -> &'static str {
    let trimmed = path.trim();
    HD_PATH_PRESETS
        .iter()
        .find(|p| !p.path.is_empty() && p.path == trimmed)
        .map_or(CUSTOM_HD_PRESET_ID, |p| p.id)
}

#[cfg(test)]
mod tests {
    use ecclesia_vanity_core::DerivationPath;

    use super::*;

    #[test]
    fn all_concrete_hd_presets_parse_cleanly_and_have_descriptions() {
        for preset in HD_PATH_PRESETS {
            assert!(!preset.title.is_empty());
            assert!(!preset.wallets.is_empty());
            assert!(!preset.description.is_empty());
            if !preset.path.is_empty() {
                let parsed: DerivationPath = preset
                    .path
                    .parse()
                    .unwrap_or_else(|e| panic!("preset {} failed to parse: {e}", preset.path));
                assert!(!parsed.indices().is_empty());
                assert_eq!(preset_id_for_path(preset.path), preset.id);
            }
        }
        assert_eq!(preset_id_for_path("m/44'/60'/9'/0/42"), CUSTOM_HD_PRESET_ID);
    }
}
