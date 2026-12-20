# Vendored Dependencies

Ecclesia Vanity currently builds cleanly against crates.io dependencies with zero vendored forks.

If a future patch to an upstream crate is required before an upstream release lands, store the minimal patched copy here alongside a `README.md` noting the exact upstream version and diff, and wire it through `[patch.crates-io]` in the workspace `Cargo.toml`.
